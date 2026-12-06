// When DuckDB stops under an open file: the recovery, end to end
// (`crate/src/recovery.rs`, carried out by `crate/src/workbench/recovering.rs`).
// DuckDB's worker is stopped on demand, at a step the scenario names, so
// every step of the recovery runs every time and none may skip.
//
// How a stop is landed (`docs/DECISIONS.md`, "Perf tooling and budgets",
// 2026-12-04 and 2026-12-05):
//
// - **At rest:** a synthetic `error` event on DuckDB's `Worker`, which runs
//   the engine's own listener; nothing is pressed after it, so the app
//   hears it only through the bridge's `stopped`.
// - **At a named step:** the workbench calls `globalThis.__tychoGate(step)`
//   as it carries out each of the recovery's effects, and as a build's
//   turn is given, while measuring. The gate here asks for the engine's
//   own stop (`__tychoStopEngine`, `?bench`), which lands on GPUI's next
//   turn, the step still under way. The steps: `build` (a build's query is
//   sent), `retry:sent` (a new engine loads: Starting), `open-file:sent`
//   (the file is registered again: Opening), `restore:sent` (the views
//   are told, the shown view's rows being built: Restoring).
//
// The scenarios, each a fresh page on the sample with a filter on the
// shown view (so its rows need a build of their own):
//
// 1. `rest`: a stop at rest is recovered by itself: the file, its view's
//    filter, its rows' count, and the log are as they were; the log gains
//    its entry, and the notice says what happened.
// 2. `build`: a sort's copy is the build running: its step fails in the
//    stop's words, once, and is not run again; the rest is as it was.
// 3. `starting`, `opening`, `restoring`: a second stop at that step closes
//    the file, with the first screen's line and Retry, which starts DuckDB
//    and opens nothing.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/recovery.ts [url] [--only rest,build,starting,opening,restoring] [--browsers chromium,firefox,webkit]

import { chromium, firefox, webkit, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.findIndex((arg) => arg === `--${name}` || arg.startsWith(`--${name}=`));
  if (at < 0) return undefined;
  const value = process.argv[at]!.includes('=') ? process.argv[at]!.split('=')[1] : process.argv[at + 1];
  return value?.split(',').filter(Boolean);
};
const only = flag('only');
const browsers = flag('browsers') ?? ['chromium'];
const stray = process.argv.slice(2).filter((arg) => arg.startsWith('--') && !/^--(only|browsers)(=|$)/.test(arg));
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only …] [--browsers …]`);
  process.exit(2);
}

const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
/** What the page logs because the check stopped the engine on purpose. */
const EXPECTED_ERRORS = /test: the worker stopped|DuckDB's worker was stopped|^ErrorEvent$|EngineStopped|the engine stopped/;

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}
type Check = (what: string, ok: boolean, detail: string) => void;

interface Probe {
  state: string;
  name: string | null;
  rows: number | null;
  engine: string;
  message: string | null;
  status: string | null;
  notice: string | null;
  recovery: string;
}

type CheckGlobal = {
  __tychoWorkbench?: Probe;
  __tychoView?: { source: { name: string }; filters?: unknown[]; sort?: unknown } | null;
  __tychoViews?: { views: { id: number; name: string; waiting: boolean }[]; tasks: unknown[]; current: number };
  __tychoTable?: { rows: number; loaded: number; pending: number; failed: number };
  __tychoStopEngine?: () => void;
  __tychoGate?: (step: string) => void;
  /** DuckDB's worker, kept as it's made; the steps the gate was called
   *  with; and the step to stop at, once. */
  __checkWorkers?: Worker[];
  __checkSteps?: string[];
  __checkStopAt?: string | null;
};

/** Before the page's scripts: keeps each `Worker`, and sets the gate. */
function instrument() {
  const g = globalThis as CheckGlobal;
  g.__checkWorkers = [];
  g.__checkSteps = [];
  g.__checkStopAt = null;
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(...args: ConstructorParameters<typeof Worker>) {
      super(...args);
      g.__checkWorkers!.push(this);
    }
  };
  g.__tychoGate = (step) => {
    g.__checkSteps!.push(step);
    if (step === g.__checkStopAt) {
      g.__checkStopAt = null;
      g.__tychoStopEngine!();
    }
  };
}

const probe = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench ?? null);
const steps = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__checkSteps ?? []);
const waitProbe = (page: Page, test: string, timeout = TIMEOUT) =>
  page.waitForFunction(
    (test) => {
      const w = (globalThis as CheckGlobal).__tychoWorkbench;
      return w ? (new Function('w', `return ${test}`) as (w: unknown) => boolean)(w) : false;
    },
    test,
    { timeout },
  );

/** The log's entries, oldest first, each as its text. */
const entries = async (page: Page) => (await page.locator('#log li[data-entry]').allTextContents()).map((entry) => entry.replace(/\s+/g, ' ').trim());

async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(250);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  await page.waitForSelector('#command-bar [role=combobox]', { state: 'detached', timeout: STEP }).catch(() => null);
}

/** Waits until no task runs, nothing is counted, and the table has its
 *  viewport. */
async function idle(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      const table = g.__tychoTable;
      return g.__tychoViews!.tasks.length === 0 && !/Counting|Filtering/.test(count) && !/Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '') && !!table && table.pending === 0;
    },
    null,
    { timeout: TIMEOUT },
  );
  await page.waitForTimeout(300);
}

/** The sample open, with a filter on its view: the rows on screen need an
 *  index of their own, so a rebuild is a build. */
async function openFiltered(page: Page): Promise<{ rows: number; entries: string[] }> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await page.click('#first [data-action=sample]');
  await page.waitForFunction(() => !!(globalThis as CheckGlobal).__tychoView?.source, null, { timeout: TIMEOUT });
  await waitMark(page, 'tycho:first-rows', 0, TIMEOUT);
  await command(page, 'filter object_type = Payload');
  await idle(page);
  // The log's panel, open: its entries are read from the page.
  if (!(await page.$('#log li[data-entry]'))) await page.click('[data-action=log]');
  await page.waitForSelector('#log li[data-entry]', { timeout: STEP });
  const rows = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows);
  return { rows, entries: await entries(page) };
}

/** Stops DuckDB's worker with a synthetic error on it: the engine's own
 *  listener runs, and nothing else is told. */
const stopWorker = (page: Page) =>
  page.evaluate(() => {
    const worker = (globalThis as CheckGlobal).__checkWorkers!.at(-1)!;
    worker.dispatchEvent(new ErrorEvent('error', { message: 'test: the worker stopped' }));
  });

const stopAt = (page: Page, step: string) =>
  page.evaluate((step) => {
    (globalThis as CheckGlobal).__checkStopAt = step;
  }, step);

/** The recovery is over and the page at rest again. */
async function recovered(page: Page): Promise<void> {
  await waitProbe(page, "w.recovery === 'running' && w.engine === 'ready' && w.state === 'open'");
  await idle(page);
}

/** What holds of a view recovered: the file, the filter, the rows. */
async function asItWas(page: Page, check: Check, before: { rows: number }): Promise<void> {
  const w = await probe(page);
  const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
  const table = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
  check('the file is open, DuckDB ready', w?.state === 'open' && w.engine === 'ready', `${w?.state}, ${w?.engine}, ${w?.name}`);
  check("the view's filter is kept", view?.filters?.length === 1, JSON.stringify(view?.filters ?? null));
  check('its rows are back, as many', table?.rows === before.rows && (table?.loaded ?? 0) > 0 && table?.failed === 0, `${table?.rows} of ${before.rows} rows, ${table?.loaded} loaded, ${table?.failed} failed`);
  const waiting = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.filter((view) => view.waiting).map((view) => view.name));
  check('no view says it waits', waiting.length === 0, waiting.join(', ') || 'none');
}

async function rest(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  await stopWorker(page);
  // Nothing pressed: the bridge's `stopped` is how the app hears it.
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
  const carried = await steps(page);
  const path = carried.slice(carried.indexOf('lose'));
  check('a stop at rest is heard at rest, and every step runs', ['lose', 'mark', 'retry:sent', 'open-file:sent', 'restore:sent', 'recovered'].every((step) => path.includes(step)), path.join(' → '));
  await asItWas(page, check, before);
  const after = await entries(page);
  const mark = after.at(-1) ?? '';
  check('the log gains one entry, the rest as they were', after.length === before.entries.length + 1 && before.entries.every((entry, at) => after[at] === entry), `${before.entries.length} → ${after.length}`);
  check("the entry says what happened, and that the file is back", /DuckDB stopped and was started again/.test(mark) && /opened again/.test(mark), mark);
  const w = await probe(page);
  check('the notice says it', w?.notice === 'DuckDB stopped, and was started again.', String(w?.notice));
  // The filter's step still has its way back: `undo` clears it.
  await command(page, 'undo');
  await idle(page);
  const table = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
  const file = (await probe(page))?.rows;
  check('undo still goes back past the stop', table?.rows === file, `${table?.rows} of ${file} rows`);
}

async function build(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  await stopAt(page, 'build');
  await command(page, 'sort launch_date desc');
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
  await asItWas(page, check, before);
  const after = await entries(page);
  const sorted = after.find((entry) => /sort launch_date desc/.test(entry)) ?? '';
  check("the step that was running says it failed, in the stop's words", /Couldn't sort: DuckDB stopped while it was built\./.test(sorted), sorted);
  const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
  check('it is not run again: the view has no sort', !view?.sort, JSON.stringify(view?.sort ?? null));
  const carried = await steps(page);
  const rebuilt = carried.slice(carried.indexOf('lose')).filter((step) => step === 'build').length;
  // The rows' index, built again: never the copy.
  check('one build after the stop, the filter\'s index: no copy again', rebuilt === 1, `${rebuilt} build(s) after it`);
  const w = await probe(page);
  check('the notice names what was running', /^DuckDB stopped while the sort by launch_date was running, and was started again\.$/.test(w?.notice ?? ''), String(w?.notice));
  const marks = after.filter((entry) => /DuckDB stopped and was started again/.test(entry)).length;
  check('the log marks the stop once', marks === 1, `${marks}`);
}

/** `step`: where the second stop is asked. `never`: the step the recovery
 *  would carry out next, had the stop not landed while this one was under
 *  way. (The probe is published a render at a time, and misses a state
 *  that comes and goes within one; the gate's steps miss none.) */
const second = (step: string, state: string, never: string) => async (page: Page, check: Check) => {
  await openFiltered(page);
  await stopAt(page, step);
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'closed'");
  const carried = await steps(page);
  const after = carried.slice(carried.indexOf(step) + 1);
  check(`the second stop lands in ${state}`, carried.includes(step) && after.includes('close') && !after.includes(never), carried.slice(carried.indexOf('lose')).join(' → '));
  const w = await probe(page);
  check('the file closes', w?.state === 'idle' && w.engine === 'stopped', `${w?.state}, ${w?.engine}`);
  check("the first screen's line says it stopped twice", /^DuckDB stopped twice while .+ was open, and the file closed with it\. Retry starts DuckDB again; then open the file again\.$/.test(w?.status ?? ''), String(w?.status));
  const retry = page.locator('footer [data-action=retry]');
  check('Retry is offered', await retry.isVisible(), 'the status bar');
  await retry.click();
  await waitProbe(page, "w.engine === 'ready' && w.recovery === 'running'");
  await page.waitForTimeout(500);
  const up = await probe(page);
  check('Retry starts DuckDB and opens nothing', up?.state === 'idle' && up.engine === 'ready', `${up?.state}, ${up?.engine}`);
};

const SCENARIOS: { name: string; run: (page: Page, check: Check) => Promise<void> }[] = [
  { name: 'rest', run: rest },
  { name: 'build', run: build },
  { name: 'starting', run: second('retry:sent', 'Starting', 'open-file') },
  { name: 'opening', run: second('open-file:sent', 'Opening', 'restore') },
  { name: 'restoring', run: second('restore:sent', 'Restoring', 'recovered') },
];
const unknown = (only ?? []).filter((name) => !SCENARIOS.some((scenario) => scenario.name === name));
if (unknown.length) {
  console.error(`--only takes ${SCENARIOS.map((scenario) => scenario.name).join(', ')}; got ${unknown.join(', ')}`);
  process.exit(2);
}

const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
let failures = 0;
for (const name of browsers) {
  const type = TYPES[name];
  if (!type) {
    console.error(`--browsers takes chromium, firefox, webkit; got ${name}`);
    process.exit(2);
  }
  const browser = await type.launch();
  try {
    for (const scenario of SCENARIOS.filter((scenario) => !only || only.includes(scenario.name))) {
      const outcomes: Outcome[] = [];
      const errors: string[] = [];
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      try {
        const page = await context.newPage();
        page.on('pageerror', (error) => errors.push(error.message));
        page.on('console', (message) => {
          if (message.type() === 'error') errors.push(message.text());
        });
        await context.addInitScript(instrument);
        await page.goto(url.href);
        await scenario.run(page, (what, ok, detail) => outcomes.push({ what, ok, detail }));
      } catch (error) {
        outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error) });
      } finally {
        await context.close();
      }
      for (const error of errors.filter((error) => !EXPECTED_ERRORS.test(error))) outcomes.push({ what: 'no console error', ok: false, detail: error.split('\n')[0]! });
      for (const outcome of outcomes) {
        if (!outcome.ok) failures += 1;
        console.log(`${name.padEnd(9)}${scenario.name.padEnd(10)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
      }
    }
  } finally {
    await browser.close();
  }
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
