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
//    Its rows stand where they stood, and so do a sorted view's and, once
//    shown, a grouping's (`stands`).
// 3. `starting`, `opening`, `restoring`: a second stop at that step closes
//    the file, with the first screen's line and Retry, which starts DuckDB
//    and opens nothing.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// 4. What the page draws (the Frame page's "When DuckDB runs out" 1 to 15):
//    `drawn` (the quick path's haze, the disabled toolbar and a chip's
//    focus given to the table, the list's "not rebuilt", the Engine tab's
//    lines, the notice, a view built again when shown), `slow` (the offer on the CSV fixture, slow to open: its
//    focus, a step refused before and after the press, the read's bar),
//    `close` (the offer's Close the file), `rests` (a rebuild stopped, Try
//    again), `restart` (asked once in place, Cancel, the visitor's entry),
//    `restarted` (Restart pressed by the gate as a build is sent: nothing
//    failed, the build asked again), `wedge` (DuckDB's worker spun
//    forever: the silence line, and Restart cures it), `rewedge` (the
//    same as a view is built again after a stop, said on its haze),
//    `refused` (a
//    rebuild refused at its admission, `?peak_line_mib` lowered mid-run:
//    it rests saying why, and Try again builds it once there's room),
//    `typing` (a rebuild refused while the command bar is typed in: the
//    typing stays in the bar), `pivot` (a pivot among the views, built
//    again after a stop, shown and not shown, with its columns, groups,
//    and totals row and no second read of its values; and a grouping by a
//    median, its totals read from the rows again after a stop),
//    `silence` (a task long unanswered, the line lowered by
//    `?unanswered_ms`), `firstread` (a CSV stopped in its first read),
//    `changed` (a file rewritten on disk, chosen again in the dialog), and
//    `reading` (a correction to how a CSV is read, `read spkid as text`:
//    a stop landed during its read, at the gate's `read:sent`, recovers
//    with the correction asked; a stop at rest after it reads the file as
//    corrected; and a stop after a read the visitor stopped part way
//    closes the file, which was never read whole that way).
// 5. The views' database ended by a checkpoint, DuckDB up: `ended` (a
//    grouping whose table it was rests, the others are built again when
//    shown, Try again, then a sort's, then a grouping's again), `admitted`
//    (an admission's checkpoint, which names no build and lets its build go
//    on), `exported` (an export waiting behind the build that ends it), `givenup` (a build stopped as
//    its checkpoint ends it),
//    `rebuilds` (a view shown again since, and one built again after a
//    stop, each resting alone, the file open), `whole` and `limit` (a CSV
//    read whole, and one stopped at its limit: never read again, every row
//    there after), `unkept` (the detach refused, then the attach: the
//    notice's "Restart DuckDB", its ask, and the views back after it),
//    `regrouped` (a grouping with nowhere to be kept rests, and that restart
//    makes it with no press on it), and `behind` (an export of the file's
//    own rows, a sort asked after it, written though the end comes between).
//    **How one is ended:** for real. DuckDB's own limit is lowered ahead of
//    the lock, its spill off, and the bridge, armed, fills `tycho_view` at
//    the app's next checkpoint until one fails, whose own error the app is
//    given. The load's limit is reached by the answer of its reading of
//    DuckDB's memory; a refused detach or attach is the bridge's.
//    Every statement is kept: none names a table that went.
//
// `--time file,…` times instead, in Chromium: each file's first open and
// how long it is back after a stop (from the offer's press where it asks),
// for the line between quick and slow. Printed, never judged.
//
// Usage: node apps/tycho/perf/recovery.ts [url] [--only rest,build,stands,starting,opening,restoring,drawn,slow,close,rests,restart,restarted,wedge,rewedge,refused,typing,pivot,silence,firstread,changed,reading,ended,admitted,exported,givenup,rebuilds,whole,limit,unkept,regrouped,behind] [--browsers chromium,firefox,webkit] [--time file,…]

import { copyFileSync, existsSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium, firefox, webkit, type BrowserType, type ConsoleMessage, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { panel } from './panels.ts';

const DATA = join(import.meta.dirname, '../data');
/** Slow to open, so recovery asks before reading it again: 5 to 30 s in
 *  Chromium, but about 3 s in Firefox and WebKit, at the line, so a check
 *  that needs it slow opens it with `openSlow`. Gitignored: `just tycho
 *  drop-files fixtures/asteroids.csv` builds it. */
const SLOW_CSV = join(DATA, 'fixtures/asteroids.csv');
const NEEDS_SLOW_CSV = ['slow', 'close', 'rests', 'silence', 'firstread', 'reading', 'whole', 'limit'];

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
const time = flag('time');
const stray = process.argv.slice(2).filter((arg) => arg.startsWith('--') && !/^--(only|browsers|time)(=|$)/.test(arg));
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only …] [--browsers …] [--time file,…]`);
  process.exit(2);
}

const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
/** What the page logs because the check stopped the engine on purpose.
 *  DuckDB-Wasm logs the worker's `ErrorEvent` itself: Chromium's text for
 *  it is "ErrorEvent", Firefox's "JSHandle@object", which `said` names by
 *  its constructor. WebKit logs its refusal of a file changed on disk
 *  (`changed`) as a resource that failed to load. */
const EXPECTED_ERRORS = /test: the worker stopped|DuckDB's worker was stopped|^ErrorEvent$|EngineStopped|the engine stopped|WebKitBlobResource error 1/;

/** A console error's text; an object Firefox prints as "JSHandle@…" is
 *  named by its constructor, read while the page is still there. */
function said(message: ConsoleMessage): string | Promise<string> {
  const text = message.text();
  if (!text.startsWith('JSHandle@')) return text;
  return Promise.all(message.args().map((arg) => arg.evaluate((value) => (value as object | null)?.constructor?.name ?? String(value))))
    .then((names) => names.join(' '))
    .catch(() => text);
}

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
  __tychoView?: { source: { name: string; read?: { as_text?: string[] } }; filters?: unknown[]; sort?: unknown } | null;
  __tychoViews?: { views: { id: number; name: string; waiting: boolean }[]; tasks: unknown[]; current: number };
  __tychoTable?: { rows: number; top: number; loaded: number; pending: number; failed: number; selection?: unknown };
  __tychoStopEngine?: () => void;
  __tychoGate?: (step: string) => void;
  /** DuckDB's worker, kept as it's made; the steps the gate was called
   *  with; and the step to stop at, once. */
  __checkWorkers?: Worker[];
  __checkSteps?: string[];
  __checkStopAt?: string | null;
  /** The step at which the gate presses the Restart ask's Restart, once. */
  __checkPressAt?: string | null;
  /** Set by `openSlow`: the next file registration is held back. */
  __checkHoldRegister?: boolean;
  /** The kinds of task every publish of `__tychoViews` held since the
   *  check last cleared it: a task that comes and goes between two polls
   *  is still caught. */
  __checkTaskKinds?: string[];
  __tychoBridge?: { registerFile: (name: string, source: File | string) => Promise<unknown>; query: Query };
  /** Every statement the app sent, in order. */
  __checkSent?: string[];
  /** Set, DuckDB's limit is lowered ahead of the lock (`LIMIT_MIB`). */
  __checkLimit?: number;
  /** Which of the app's checkpoints ends the views' database, once: the
   *  next one (an admission's), or the next after a build's `CREATE`. */
  __checkEndAt?: 'any' | 'build' | null;
  /** The end is held back until this is false. */
  __checkHoldEnd?: boolean;
  /** Where in `__checkSent` each end landed, and DuckDB's words for it. */
  __checkEnds?: { at: number; why: string; ms: number; back?: number }[];
  /** A statement refused once, by how it starts. */
  __checkRefuse?: string | null;
  /** The load's reading of DuckDB's memory answers its limit once this
   *  many chunks are in. */
  __checkFullAfter?: number | null;
};
type Query = (sql: string, id: number, options?: unknown) => Promise<Uint8Array>;

/** DuckDB's limit where a scenario ends the views' database, its spill
 *  off: some 2 s to fill, and over what the CSV fixture's load holds. */
const LIMIT_MIB = 1024;

/** Before the page's scripts: keeps each `Worker`, and sets the gate. */
function instrument() {
  const g = globalThis as CheckGlobal;
  g.__checkWorkers = [];
  g.__checkSteps = [];
  g.__checkStopAt = null;
  g.__checkSent = [];
  g.__checkEnds = [];
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(...args: ConstructorParameters<typeof Worker>) {
      super(...args);
      g.__checkWorkers!.push(this);
    }
  };
  // `?bench`'s bridge, wrapped as it's set: `openSlow` holds one
  // registration back, so a first open is past the line between quick and
  // slow in every browser.
  let bridge: CheckGlobal['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<CheckGlobal['__tychoBridge']>) {
      const { registerFile } = given;
      given.registerFile = async (name, source) => {
        if (g.__checkHoldRegister) {
          g.__checkHoldRegister = false;
          // Past `recovery::SLOW_OPEN_MS` (3 s) by itself.
          // wait: fixed, past the slow open line
          await new Promise((resolve) => setTimeout(resolve, 3_500));
        }
        return registerFile.call(given, name, source);
      };
      const query: Query = given.query.bind(given);
      let id = 870_000;
      let created = false;
      let chunks = 0;
      /** `tycho_view` filled with tables no compression shrinks, each
       *  checkpointed as the app's are, until a checkpoint ends it. */
      const end = async (): Promise<unknown> => {
        // wait: poll
        while (g.__checkHoldEnd) await new Promise((resolve) => setTimeout(resolve, 50));
        let rows = 8 << 20;
        for (let made = 0; made < 200; made++) {
          const refused = await query(`CREATE TABLE tycho_view.check_fill${made} AS SELECT hash(i + ${made * rows}) AS h FROM range(${rows}) r(i)`, id++).then(() => null, (error: unknown) => error);
          // Refused whole, it ends nothing: a smaller one.
          if (refused && !/has been invalidated/.test(String(refused))) rows = Math.max(rows >> 1, 1 << 14);
          const ended = await query('CHECKPOINT tycho_view', id++).then(() => null, (error: unknown) => error);
          if (ended && /has been invalidated/.test(String(ended))) return ended;
        }
        return null;
      };
      given.query = async (sql, ...rest) => {
        if (g.__checkLimit && /^SET allowed_directories/.test(sql)) {
          await query(`SET GLOBAL memory_limit = '${g.__checkLimit}MiB'`, id++);
          await query("SET GLOBAL temp_directory = ''", id++);
        }
        const at = g.__checkSent!.push(sql) - 1;
        if (g.__checkRefuse && sql.startsWith(g.__checkRefuse)) {
          g.__checkRefuse = null;
          throw new Error(`Binder Error: refused by the check: ${sql}`);
        }
        if (/^CREATE TABLE tycho_csv\./.test(sql)) chunks++;
        if (g.__checkFullAfter && chunks >= g.__checkFullAfter && /FROM duckdb_memory\(\)/.test(sql) && /tycho_csv|EXTERNAL_FILE_CACHE/.test(sql)) return query('SELECT 2147483648::BIGINT AS bytes', rest[0]);
        if (/^CREATE TABLE tycho_view\./.test(sql)) created = true;
        if (sql === 'CHECKPOINT tycho_view' && g.__checkEndAt && (g.__checkEndAt === 'any' || created)) {
          g.__checkEndAt = null;
          const from = performance.now();
          const ended = await end();
          if (!ended) throw new Error('the check could not end tycho_view');
          g.__checkEnds!.push({ at, why: String(ended), ms: performance.now() - from });
          throw ended;
        }
        const ended = g.__checkEnds!.at(-1);
        if (ended && /^(DETACH|ATTACH)/.test(sql)) {
          // How long the two statements take, the detach's start to the attach's end.
          const from = performance.now() - (ended.back ?? 0);
          return query(sql, ...rest).finally(() => (ended.back = performance.now() - from));
        }
        return query(sql, ...rest);
      };
      // Armed, a `CREATE` before it no longer counts.
      let endAt: CheckGlobal['__checkEndAt'] = null;
      Object.defineProperty(g, '__checkEndAt', {
        configurable: true,
        get: () => endAt,
        set(when: CheckGlobal['__checkEndAt']) {
          created = false;
          endAt = when;
        },
      });
      bridge = given;
    },
  });
  // Every publish of the views and tasks, heard as it's set (the crate sets
  // the global whole each time), so a task shorter than a poll is seen.
  g.__checkTaskKinds = [];
  let views: CheckGlobal['__tychoViews'];
  Object.defineProperty(globalThis, '__tychoViews', {
    configurable: true,
    get: () => views,
    set(given: CheckGlobal['__tychoViews']) {
      for (const task of (given?.tasks ?? []) as { kind: string }[]) g.__checkTaskKinds!.push(task.kind);
      views = given;
    },
  });
  g.__tychoGate = (step) => {
    g.__checkSteps!.push(step);
    if (step === g.__checkPressAt) {
      g.__checkPressAt = null;
      g.__checkSteps!.push('press');
      document.querySelector<HTMLElement>('[data-restart-ask] [data-action=restart-engine]')?.click();
    }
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
    // A predicate over the probe, as text (Playwright can't pass a
    // closure), made a function here and sent as its source: the page's
    // policy refuses a string the page would evaluate itself.
    new Function(`const w = globalThis.__tychoWorkbench; return w ? (${test}) : false;`) as () => boolean,
    undefined,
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
  // wait: to convert (the bar closed or its answer shown)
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
  // wait: to convert (the table drawn with the settled view)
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
  await panel(page, 'log', true);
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

/** Where the shown table stands: its top row and its selection. */
const place = (page: Page) =>
  page.evaluate(() => {
    const table = (globalThis as CheckGlobal).__tychoTable!;
    return { top: Math.round(table.top), selection: JSON.stringify(table.selection ?? null) };
  });

/** The shown table brought to `row`, which it selects. */
async function standAt(page: Page, row: number): Promise<{ top: number; selection: string }> {
  await command(page, `jump ${row}`);
  await idle(page);
  const stands = await place(page);
  if (stands.top === 0 || stands.selection === 'null') throw new Error(`jump ${row} left the table at ${JSON.stringify(stands)}`);
  return stands;
}

/** The running task's own line, in the top bar's list, says its silence. */
async function saysSilence(page: Page, check: Check): Promise<void> {
  await page.click('header [data-tasks]');
  const line = await page.waitForSelector('#tasks [data-task]', { timeout: STEP }).then((at) => at.innerText()).catch(() => '');
  check('the task says it on its own line', /No answer from DuckDB for \d+ s\. A long build can take that long; if it never answers, restart DuckDB in the Engine tab\./.test(line), line.replace(/\s+/g, ' ') || 'no line');
  await page.keyboard.press('Escape');
}

const samePlace = (a: { top: number; selection: string }, b: { top: number; selection: string }) => a.top === b.top && a.selection === b.selection;

async function rest(page: Page, check: Check): Promise<void> {
  const opened = await openFiltered(page);
  const stood = await standAt(page, 5000);
  const before = { rows: opened.rows, entries: await entries(page) };
  await stopWorker(page);
  // Nothing pressed: the bridge's `stopped` is how the app hears it.
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
  const carried = await steps(page);
  const path = carried.slice(carried.indexOf('lose'));
  check('a stop at rest is heard at rest, and every step runs', ['lose', 'mark', 'retry:sent', 'open-file:sent', 'restore:sent', 'recovered'].every((step) => path.includes(step)), path.join(' → '));
  await asItWas(page, check, before);
  const stands = await place(page);
  check('the view stands where it stood, its selection kept', samePlace(stands, stood), `${JSON.stringify(stood)} → ${JSON.stringify(stands)}`);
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
  const other = await place(page);
  check('and other rows start at their top, nothing selected', other.top === 0 && other.selection === 'null', JSON.stringify(other));
}

/** A sorted view shown as DuckDB stops and a grouping's parked: each stands
 *  where it stood once its rows are built again. */
async function stands(page: Page, check: Check): Promise<void> {
  await openFiltered(page);
  await command(page, 'group country');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 2, null, { timeout: STEP });
  await idle(page);
  const grouped = await standAt(page, 60);
  if (!(await page.$('section[aria-label=Views] li'))) await page.click('[data-action=columns]');
  await showView(page, 0);
  await idle(page);
  await command(page, 'sort mass_kg desc');
  await idle(page);
  const sorted = await standAt(page, 7000);
  await stopWorker(page);
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
  const back = await place(page);
  check('a sorted view stands where it stood', samePlace(back, sorted), `${JSON.stringify(sorted)} → ${JSON.stringify(back)}`);
  await showView(page, 1);
  await idle(page);
  const groups = await place(page);
  check("a grouping's, built again as it is shown, does too", samePlace(groups, grouped), `${JSON.stringify(grouped)} → ${JSON.stringify(groups)}`);
}

async function build(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  const stood = await standAt(page, 5000);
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
  const back = await place(page);
  check('the rows it had stand where they stood', samePlace(back, stood), `${JSON.stringify(stood)} → ${JSON.stringify(back)}`);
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
  // wait: fixed, nothing may open in this span
  await page.waitForTimeout(500);
  const up = await probe(page);
  check('Retry starts DuckDB and opens nothing', up?.state === 'idle' && up.engine === 'ready', `${up?.state}, ${up?.engine}`);
};


// What the page draws (the Frame page's "When DuckDB runs out" 1 to 15):
// the haze's role and words, the presses it offers, and where focus goes
// after each.

/** The shown view's haze: which content it holds, its role, and its text. */
const haze = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector<HTMLElement>('[data-task-haze]');
    const line = at?.querySelector<HTMLElement>('[data-haze-line]');
    return at ? { kind: at.dataset.taskHaze ?? '', role: line?.getAttribute('role') ?? '', text: at.innerText.replace(/\s+/g, ' ').trim() } : null;
  });

/** Where focus is: a `data-action`, the table's keys, or the body. */
const focus = (page: Page) =>
  page.evaluate(() => {
    const at = document.activeElement as HTMLElement | null;
    if (!at || at === document.body) return 'body';
    if (at.matches('body > textarea')) return 'table';
    return at.dataset.action ?? at.dataset.taskStop ?? at.textContent?.trim() ?? at.tagName;
  });

const statusText = (page: Page) => page.locator('footer [role=status]').first().innerText();

/** The slow CSV, opened past the line between quick and slow whatever the
 *  browser: its first registration held back (`instrument`). */
async function openSlow(page: Page): Promise<number> {
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkHoldRegister = true));
  return openFile(page, SLOW_CSV);
}

async function openFile(page: Page, file: string): Promise<number> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const at = Date.now();
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await waitProbe(page, "w.state === 'open' && w.ingest !== 'loading'", 4 * TIMEOUT);
  const took = Date.now() - at;
  await idle(page);
  return took;
}

/** The left panel open, a second view made as a duplicate of the shown
 *  one (`sort` given it, so its rows are its own), then the first shown
 *  again. */
async function twoViews(page: Page, sort?: string): Promise<void> {
  const LIST = 'section[aria-label=Views]';
  if (!(await page.$(`${LIST} [data-new-view]`))) await page.click('[data-action=columns]');
  await page.click(`${LIST} [data-new-view]`);
  await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
  await idle(page);
  if (sort) {
    await command(page, sort);
    await idle(page);
  }
  await showView(page, 0);
  await idle(page);
}

const showView = async (page: Page, at: number) => {
  await page.locator('section[aria-label=Views] li').nth(at).locator('button').first().click();
  // wait: to convert (the view shown: current in __tychoViews)
  await page.waitForTimeout(150);
};

/** The list's rows: each name, its icon, and its size's words. */
const listRows = (page: Page) =>
  page.evaluate(() =>
    [...document.querySelectorAll('section[aria-label=Views] li')].filter((row) => !row.closest('#engine')).map((row) => ({
      text: (row as HTMLElement).innerText.replace(/\s+/g, ' ').trim(),
      size: row.querySelector('[data-view-size]')?.textContent ?? '',
    })),
  );

/** A stop at rest, the quick path: the haze while it mends, the toolbar
 *  disabled, the list's clock, the Engine tab's lines, and the notice
 *  after (1, 2, 4, 5, 12). */
async function drawn(page: Page, check: Check): Promise<void> {
  await openFiltered(page);
  await twoViews(page);
  await page.getByRole('tab', { name: 'Engine' }).click();
  // A chip holds the focus as the toolbar is disabled.
  const chip = page.locator('#toolbar [data-clip] button').first();
  await chip.focus();
  const held = await chip.evaluate((at) => at === document.activeElement);
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'starting'", STEP);
  const mending = await haze(page);
  check('the haze says DuckDB starts again, as a status', mending?.kind === 'starting' && mending.role === 'status' && /^Starting DuckDB again It stopped(?: while .+ was running)?\. gcat\.parquet is opened again and this view's rows are built again\. Your 2 views and the log are kept\.$/.test(mending.text), JSON.stringify(mending));
  check('the status bar says it', /Starting DuckDB again…/.test(await statusText(page)), await statusText(page));
  const disabled = await page.evaluate(() => (document.querySelector('[data-clip]') as HTMLFieldSetElement | null)?.disabled ?? null);
  check("the toolbar's controls are disabled", disabled === true, String(disabled));
  const rows = await listRows(page);
  check('the view not shown carries "not rebuilt"', rows[1]?.size === 'not rebuilt' && rows[0]?.size !== 'not rebuilt', JSON.stringify(rows));
  const tab = await page.locator('#engine [data-engine-view]').allInnerTexts();
  check('the Engine tab says what each view keeps', tab.length === 2 && tab.every((line) => /Not rebuilt · its filter is kept/.test(line)), tab.join(' | ').replace(/\s+/g, ' '));
  check('the tab says DuckDB starts again', await page.locator('#engine [data-restart] [role=status]').isVisible(), 'beside Restart DuckDB');
  // Read after what needs the recovery under way: a wait here outlasts it.
  const given = await page.waitForFunction(() => document.activeElement?.matches('body > textarea'), null, { timeout: 2000 }).then(() => true).catch(() => false);
  check('a chip that held the focus gives it to the table as the toolbar is disabled', held && given, `${held ? 'held' : 'never held'}, then ${await focus(page)}`);
  await recovered(page);
  const w = await probe(page);
  check('the notice says what happened', /^DuckDB stopped(?: while .+ was running)?, and was started again\.$/.test(w?.notice ?? ''), String(w?.notice));
  check('no haze once the rows are back', (await haze(page)) === null, JSON.stringify(await haze(page)));
  const after = await listRows(page);
  check('the other view still says "not rebuilt"', after[1]?.size === 'not rebuilt', JSON.stringify(after));
  // Shown: built again (under its haze, which `rests` reads on a file
  // slow enough to see it).
  await showView(page, 1);
  await idle(page);
  const rebuilt = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.filter((view) => view.waiting).map((view) => view.name));
  check('and its rows are back', rebuilt.length === 0 && (await haze(page)) === null, rebuilt.join(', ') || 'none waits');
}

/** A file slow to open: the offer, a step refused while it waits, the
 *  press, the read with its bar, a step refused while it reads, and the
 *  notice after (3, 4, 2). */
async function slow(page: Page, check: Check): Promise<void> {
  await openSlow(page);
  await command(page, 'filter diameter > 10');
  await idle(page);
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'stopped'", STEP);
  // wait: to convert (the offer's haze drawn)
  await page.waitForTimeout(300);
  const offer = await haze(page);
  check('the page asks, as an alert, with the estimate', offer?.kind === 'asked' && offer.role === 'alert' && /^DuckDB stopped It stopped\. Reading asteroids\.csv again takes about \d+ s, as it did the first time\. Your view and the log are kept\. Read it again Close the file$/.test(offer.text), JSON.stringify(offer));
  check('"Read it again" takes the focus', (await focus(page)) === 'read-again', await focus(page));
  check('the status bar says DuckDB stopped, with no Retry', /DuckDB stopped/.test(await statusText(page)) && !(await page.locator('footer [data-action=retry]').count()), await statusText(page));
  await command(page, 'sort name');
  const offered = (await probe(page))?.notice ?? '';
  check('a step meanwhile is refused, pointing at the press', offered === "DuckDB stopped. Read the file again first; this view takes no step until its rows are back.", offered);
  await page.click('[data-action=read-again]');
  await waitProbe(page, "w.recovery !== 'stopped'", STEP);
  const after = await probe(page);
  check("the refusal goes with the offer's answer", after?.notice === null, String(after?.notice));
  await page.waitForFunction(() => /of [\d,]+ rows/.test(document.querySelector('[data-task-haze]')?.textContent ?? ''), null, { timeout: STEP });
  const reading = await haze(page);
  check('the read says how far, with Close the file', reading?.kind === 'reading' && /^Reading asteroids\.csv again Close the file [\d,]+ of 1,567,531 rows DuckDB stopped, and was started again\. This view's rows come back when the file is read\.$/.test(reading.text), JSON.stringify(reading));
  check('focus goes to the table as the press goes', (await focus(page)) === 'table', await focus(page));
  await command(page, 'sort name');
  const refused = (await probe(page))?.notice ?? '';
  check('a step while it reads is refused', refused === "DuckDB is starting again. Try that when this view's rows are back.", refused);
  await waitProbe(page, "w.recovery === 'running'", 2 * TIMEOUT);
  await idle(page);
  const w = await probe(page);
  check('the notice after says what happened', w?.notice === 'DuckDB stopped, and was started again.', String(w?.notice));
  check('the rows are back as they were', w?.state === 'open' && (await page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.filters?.length)) === 1, `${w?.state}`);
}

/** The offer's "Close the file": the first screen, DuckDB started. */
async function closeOffered(page: Page, check: Check): Promise<void> {
  await openSlow(page);
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'stopped'", STEP);
  await page.click('[data-task-haze] [data-action=close-file]');
  await waitProbe(page, "w.state === 'idle' && w.engine === 'ready'", TIMEOUT);
  const w = await probe(page);
  check('"Close the file" closes it and DuckDB starts', w?.state === 'idle' && w.engine === 'ready' && w.recovery === 'running', `${w?.state}, ${w?.engine}, ${w?.recovery}`);
}

/** A view whose rebuild is stopped: it rests, says so, and Try again
 *  builds it (6, 7). */
async function rests(page: Page, check: Check): Promise<void> {
  await openSlow(page);
  // Most of its 1.5 million rows, sorted by text in the second view: a
  // rebuild long enough to stop.
  await command(page, 'filter H > 0');
  await idle(page);
  await twoViews(page, 'sort full_name');
  await stopWorker(page);
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  await waitProbe(page, "w.recovery === 'stopped'", STEP);
  await page.click('[data-action=read-again]');
  await recovered(page);
  await showView(page, 1);
  // The sort's Stop: the rebuild is the filter's index, quick enough in
  // Firefox to end under a press, then the sort's copy, held half a second
  // between, when the haze has no Stop.
  const sortStop = () => {
    const sort = (globalThis as CheckGlobal).__tychoViews!.tasks.find((task) => (task as { kind: string }).kind === 'sort') as { id: number } | undefined;
    return (sort && document.querySelector<HTMLElement>(`[data-task-haze=rebuild] [data-task-stop="${sort.id}"]`)) || null;
  };
  await page.waitForFunction(sortStop, null, { timeout: STEP, polling: 50 });
  const rebuilding = await haze(page);
  check('a view shown since is built again under the haze, with Stop', rebuilding?.kind === 'rebuild' && /^Building All rows 2 again Stop Its filter and its sort, as they were before DuckDB stopped\.$/.test(rebuilding.text), JSON.stringify(rebuilding));
  await page.evaluate(`(${sortStop})()?.click()`);
  await page.waitForSelector('[data-task-haze=rest]', { timeout: STEP }).catch(async () => console.log('rests:', JSON.stringify(await haze(page)), JSON.stringify(await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews))));
  const rest = await haze(page);
  check('a stopped rebuild rests, as an alert, with Try again', rest?.role === 'alert' && /^All rows 2 wasn't built again Try again Its build was stopped\. Its filter and its sort are kept\.$/.test(rest.text), JSON.stringify(rest));
  check('Try again takes the focus', (await focus(page)) === 'try-again', await focus(page));
  const count = await page.locator('#toolbar [data-count]').innerText();
  check('the count says "Not rebuilt"', count === 'Not rebuilt', count);
  check('nothing says it is still filtering', !/Filtering/.test((await probe(page))?.status ?? ''), String((await probe(page))?.status));
  await page.click('[data-action=try-again]');
  // A sort is held half a second before it's queued: wait for the rows.
  await page
    .waitForFunction(() => !(globalThis as CheckGlobal).__tychoViews!.views.some((view) => view.waiting), null, { timeout: TIMEOUT })
    .catch(() => null);
  await idle(page);
  const waiting = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.filter((view) => view.waiting).map((view) => view.name));
  check('Try again builds it', !waiting.includes('All rows 2') && (await haze(page)) === null, waiting.join(', ') || 'none waits');
}

/** "Restart DuckDB": asked once in place, Cancel leaves it, Restart
 *  says the visitor did it (11, 15). */
async function restart(page: Page, check: Check): Promise<void> {
  await openFiltered(page);
  await page.getByRole('tab', { name: 'Engine' }).click();
  await page.click('[data-restart-button]');
  const ask = page.locator('[data-restart-ask]');
  check('Restart asks once, in place', (await ask.getAttribute('aria-label')) === "Restart DuckDB? Each view is built again as it's shown. DuckDB loads again, which may need the network: with none, the open file closes.", String(await ask.getAttribute('aria-label')));
  check('the ask takes the focus on Restart', (await focus(page)) === 'restart-engine', await focus(page));
  await ask.getByRole('button', { name: 'Cancel' }).click();
  check('Cancel leaves it', (await ask.count()) === 0 && (await probe(page))?.recovery === 'running', 'asked no more');
  await page.click('[data-restart-button]');
  await ask.locator('[data-action=restart-engine]').click();
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  await recovered(page);
  const w = await probe(page);
  check('the notice says it started again', w?.notice === 'DuckDB started again.', String(w?.notice));
  await page.getByRole('tab', { name: 'Log' }).click();
  const mark = (await entries(page)).at(-1) ?? '';
  check("the log's entry is the visitor's", /^Restarted DuckDB\s*gcat\.parquet opened again\s*click/.test(mark), mark);
}

/** "Restart DuckDB" pressed with a build out (15): the gate presses the
 *  ask's Restart as the sort's build is sent. Nothing is blamed: the sort
 *  is asked again as its view is built, and the log says the visitor
 *  restarted. */
async function restarted(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  await page.getByRole('tab', { name: 'Engine' }).click();
  await page.click('[data-restart-button]');
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkPressAt = 'build'));
  await command(page, 'sort launch_date desc');
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  await recovered(page);
  const carried = await steps(page);
  check('Restart was pressed with the build out', carried.includes('press') && carried.indexOf('press') < carried.indexOf('recovered'), carried.join(' → '));
  await asItWas(page, check, before);
  const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
  check('the sort is asked again, not failed: the view is sorted', !!view?.sort, JSON.stringify(view?.sort ?? null));
  await page.getByRole('tab', { name: 'Log' }).click();
  const after = await entries(page);
  const failed = after.filter((entry) => /Couldn't/.test(entry));
  check('no step failed for it', failed.length === 0, failed.join(' | ') || 'none');
  check("the log's entry is the visitor's", /^Restarted DuckDB/.test(after.at(-1) ?? ''), after.at(-1) ?? '');
  const w = await probe(page);
  check('the notice says it started again', w?.notice === 'DuckDB started again.', String(w?.notice));
}

/** DuckDB's worker answers nothing from here on: the evaluation is left
 *  pending, and ends with the worker. */
function hang(page: Page): void {
  const worker = page.workers().find((worker) => worker.url().startsWith('blob:'));
  if (!worker) throw new Error(`no DuckDB worker among ${page.workers().length}`);
  void worker.evaluate(() => {
    for (;;) {
      /* spin */
    }
  }).catch(() => null);
}

/** DuckDB hangs as a view is built again after a stop: the haze over it
 *  says the silence, in place of what it kept, and Restart cures it. */
async function rewedge(page: Page, check: Check): Promise<void> {
  await refusable(page);
  hang(page);
  await showView(page, 1);
  const says = /No answer from DuckDB for \d+ s\..*restart DuckDB in the Engine tab\./;
  await page.waitForFunction((says) => new RegExp(says).test(document.querySelector('[data-task-haze=rebuild]')?.textContent ?? ''), says.source, { timeout: STEP }).catch(() => null);
  const said = await haze(page);
  check('the haze of a rebuild says the silence', said?.kind === 'rebuild' && /^Building All rows 2 again/.test(said.text) && says.test(said.text), JSON.stringify(said));
  await panel(page, 'log', true);
  await page.getByRole('tab', { name: 'Engine' }).click();
  await page.click('[data-restart-button]');
  await page.locator('[data-restart-ask] [data-action=restart-engine]').click();
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  await recovered(page);
  check('and Restart builds it', (await haze(page)) === null, JSON.stringify(await haze(page)));
}

/** A wedge (13): DuckDB's worker spins and never answers. Nothing restarts
 *  by itself; the Engine tab says the task has gone unanswered (the line
 *  lowered to a second by `?unanswered_ms`), and Restart cures it. */
async function wedge(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  await page.getByRole('tab', { name: 'Engine' }).click();
  hang(page);
  await command(page, 'sort launch_date desc');
  const line = await page.waitForSelector('[data-unanswered]', { timeout: STEP }).then((at) => at.innerText()).catch(() => '');
  check('the tab says the task has gone unanswered', /^The sort by launch_date has had no answer for \d+ s\./.test(line.trim()), line.trim() || 'no line');
  await saysSilence(page, check);
  check('nothing restarts by itself', (await probe(page))?.recovery === 'running', String((await probe(page))?.recovery));
  await page.click('[data-restart-button]');
  await page.locator('[data-restart-ask] [data-action=restart-engine]').click();
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  await recovered(page);
  await asItWas(page, check, before);
  const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
  check('the sort that never answered is asked again: the view is sorted', !!view?.sort, JSON.stringify(view?.sort ?? null));
  check('the silence line goes', (await page.locator('[data-unanswered]').count()) === 0, 'gone');
}

/** A rebuild refused at its admission (7): after the restart the peak's
 *  line is lowered under any build (`?peak_line_mib`, read at each
 *  admission), so a view shown since can't be built again. It rests,
 *  saying why, with Try again, which builds it once the line is back. */
/** `?peak_line_mib`, set (lowered to `mib`) or taken away mid-run. */
const peakLine = (page: Page, mib: string | null) =>
  page.evaluate((mib) => {
    const at = new URL(location.href);
    if (mib) at.searchParams.set('peak_line_mib', mib);
    else at.searchParams.delete('peak_line_mib');
    history.replaceState(null, '', at);
  }, mib);

/** Two views after a stop, the second's rows not built again since. */
async function refusable(page: Page): Promise<void> {
  await openFiltered(page);
  await twoViews(page, 'sort launch_date');
  await stopWorker(page);
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
}

async function refused(page: Page, check: Check): Promise<void> {
  await refusable(page);
  const line = (mib: string | null) => peakLine(page, mib);
  await line('1');
  await showView(page, 1);
  await page.waitForSelector('[data-task-haze=rest]', { timeout: STEP }).catch(() => null);
  const rest = await haze(page);
  check("a refused rebuild rests, as an alert, saying why, with Try again", rest?.role === 'alert' && /^All rows 2 couldn't be built again Try again [A-Z].+\. Its filter and its sort are kept\.$/.test(rest.text), JSON.stringify(rest));
  check('Try again takes the focus', (await focus(page)) === 'try-again', await focus(page));
  const count = await page.locator('#toolbar [data-count]').innerText();
  check('the count says "Not rebuilt"', count === 'Not rebuilt', count);
  await line(null);
  await page.click('[data-action=try-again]');
  await page
    .waitForFunction(() => !(globalThis as CheckGlobal).__tychoViews!.views.some((view) => view.waiting), null, { timeout: TIMEOUT })
    .catch(() => null);
  await idle(page);
  const waiting = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.filter((view) => view.waiting).map((view) => view.name));
  check('Try again builds it once there is room', !waiting.includes('All rows 2') && (await haze(page)) === null, waiting.join(', ') || 'none waits');
}

/** A rebuild refused while the visitor types in the command bar: the haze
 *  takes the focus only from the table, the body, a button, or itself, so
 *  the typing stays in the bar and never lands on Try again. The view is
 *  shown by a scripted click on its row, which moves no focus. */
async function typing(page: Page, check: Check): Promise<void> {
  await refusable(page);
  await peakLine(page, '1');
  await page.keyboard.press(`${MOD}+K`);
  const bar = page.locator('#command-bar [role=combobox]');
  await bar.waitFor({ timeout: STEP });
  await page.keyboard.type('sort na');
  await page.evaluate(() => document.querySelectorAll<HTMLElement>('section[aria-label=Views] li')[1]?.querySelector<HTMLElement>('button')?.click());
  const rested = await page.waitForSelector('[data-task-haze=rest]', { timeout: STEP }).then(() => true).catch(() => false);
  check('the rebuild is refused while the bar is open', rested, JSON.stringify(await haze(page)));
  // wait: fixed, a focus move would land in this span
  await page.waitForTimeout(200);
  await page.keyboard.type('me');
  const kept = await page.evaluate(() => {
    const at = document.activeElement as HTMLInputElement | null;
    return { bar: !!at?.matches('#command-bar [role=combobox]'), value: at?.value ?? null };
  });
  check("the typing stays in the bar: Try again doesn't take the focus", kept.bar && kept.value === 'sort name', JSON.stringify(kept));
  await page.keyboard.press('Escape');
  await peakLine(page, null);
}

/** A pivot among the views: built again from its state after a stop, shown
 *  and not shown, with its columns and its groups as they were and its
 *  values never read again (no gate `values` after the stop). */
async function pivot(page: Page, check: Check): Promise<void> {
  await openFiltered(page);
  if (!(await page.$('section[aria-label=Views] li'))) await page.click('[data-action=columns]');
  await command(page, 'group country across orbit');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 2, null, { timeout: STEP });
  await idle(page);
  type Pivot = { columns: { name: string }[]; of?: { grouping?: { across?: { values: unknown[] } } } };
  const read = () =>
    page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      const view = g.__tychoView as unknown as Pivot | null;
      return {
        name: g.__tychoViews!.views.find((each) => each.id === g.__tychoViews!.current)?.name ?? null,
        columns: (view?.columns ?? []).map((column) => column.name).join(', '),
        values: JSON.stringify(view?.of?.grouping?.across?.values ?? null),
        rows: g.__tychoTable?.rows ?? null,
        // The totals row as the page draws it (`web/src/frame/totals.tsx`).
        totals: [...document.querySelectorAll<HTMLElement>('#totals [data-total]')].map((cell) => cell.dataset.total).join(' | '),
      };
    });
  const before = await read();
  if (before.name !== 'by country across orbit' || before.rows !== 122) throw new Error(`the pivot didn't open: ${JSON.stringify(before)}`);
  const since = async () => {
    const carried = await steps(page);
    return carried.slice(carried.lastIndexOf('lose'));
  };
  if (!/^All 122 groups \| 29,118 \| /.test(before.totals)) throw new Error(`the pivot's totals didn't land: ${before.totals}`);
  const same = (after: Awaited<ReturnType<typeof read>>) => after.name === before.name && after.columns === before.columns && after.values === before.values && after.rows === before.rows && after.totals === before.totals;

  // Shown as DuckDB stops.
  await stopWorker(page);
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
  const shownBack = await read();
  const shownSteps = await since();
  check('a pivot shown as DuckDB stops is built again with its columns, groups, and totals, its values not read again', same(shownBack) && shownSteps.includes('build') && !shownSteps.includes('values'), `${JSON.stringify(shownBack)}; steps ${shownSteps.join(' → ')}`);

  // A grouping whose totals are read from the rows (a median), shown as
  // DuckDB stops: its totals read again, the same.
  await showView(page, 0);
  await idle(page);
  await command(page, 'group orbit median(mass_kg)');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 3, null, { timeout: STEP });
  await idle(page);
  const median = await read();
  if (median.name !== 'by orbit' || !/^All 10 groups \| 29,118 \| [\d.%]+ \| [\d.]+$/.test(median.totals)) throw new Error(`the median's totals didn't land: ${JSON.stringify(median)}`);
  await page.evaluate(() => void ((globalThis as CheckGlobal).__checkTaskKinds = []));
  await stopWorker(page);
  // Its totals' task, queued again once its rows are built again: nothing
  // of them is kept across a stop. Read from every publish, not polled: on
  // GCAT the read can start and end between two polls.
  const readAgain = page
    .waitForFunction(() => (globalThis as CheckGlobal).__checkTaskKinds!.includes('totals'), null, { timeout: TIMEOUT })
    .then(() => true)
    .catch(() => false);
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
  const medianBack = await read();
  check("a grouping whose totals are read from the rows (a median) has them read again after a stop, the same", (await readAgain) && medianBack.name === median.name && medianBack.totals === median.totals, `${median.totals} → ${medianBack.totals}; its totals' task seen again: ${await readAgain}`);

  // Not shown: built again when it is.
  await showView(page, 0);
  await idle(page);
  await stopWorker(page);
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await recovered(page);
  const rows = await listRows(page);
  await showView(page, 1);
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.current !== 0, null, { timeout: STEP });
  await idle(page);
  const hiddenBack = await read();
  const hiddenSteps = await since();
  check(
    'a pivot not shown says "not rebuilt", and is built again as it was when shown, its totals too, its values not read again',
    rows[1]?.size === 'not rebuilt' && same(hiddenBack) && hiddenSteps.includes('build') && !hiddenSteps.includes('values'),
    `${JSON.stringify(rows)}; ${JSON.stringify(hiddenBack)}; steps ${hiddenSteps.join(' → ')}`,
  );
}

/** A task long unanswered is said over Restart DuckDB (13): the line
 *  lowered to a second by `?unanswered_ms`. */
async function silence(page: Page, check: Check): Promise<void> {
  await openFile(page, SLOW_CSV);
  await panel(page, 'log', true).catch(() => {});
  await page.getByRole('tab', { name: 'Engine' }).click();
  await command(page, 'sort full_name');
  const line = await page.waitForSelector('[data-unanswered]', { timeout: STEP }).then((at) => at.innerText()).catch(() => '');
  check('the tab says how long the task has gone unanswered', /^The sort by full_name has had no answer for \d+ s\. A long build can take that long; if it never answers, restart DuckDB\.$/.test(line.trim()), line.trim() || 'no line');
  await saysSilence(page, check);
  await idle(page);
  check('and goes when it answers', (await page.locator('[data-unanswered]').count()) === 0, 'gone');
}

/** A CSV stopped in its first read closes, with the line and Retry (9). */
async function firstRead(page: Page, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(SLOW_CSV);
  await waitProbe(page, "w.ingest === 'loading'", STEP);
  // Restart offered meanwhile says the file is opened afresh: its views
  // and the log don't survive a new open.
  await panel(page, 'log', true);
  await page.getByRole('tab', { name: 'Engine' }).click();
  await page.click('[data-restart-button]');
  const asks = (await page.locator('[data-restart-ask]').getAttribute('aria-label')) ?? '';
  check('Restart during the first read says it opens the file afresh', asks === "Restart DuckDB? asteroids.csv isn't read whole yet, so it is opened again from the start, as a new open: its views and the log start over. DuckDB loads again, which may need the network: with none, the open file closes.", asks);
  await page.locator('[data-restart-ask]').getByRole('button', { name: 'Cancel' }).click();
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'closed'", STEP);
  const line = (await probe(page))?.status ?? '';
  check('the first screen says it stopped in the first read', /^DuckDB stopped while asteroids\.csv was being read, at \d+%, and the file closed\. It may be too large for this browser's memory\. Retry starts DuckDB again\.$/.test(line), line);
  check('with Retry', await page.locator('#first [data-action=retry]').isVisible(), 'on the line');
}

/** A file changed on disk closes, offered again in the dialog (10). */
async function changed(page: Page, check: Check): Promise<void> {
  const file = join(mkdtempSync(join(tmpdir(), 'tycho-recovery-')), 'changing.parquet');
  copyFileSync(join(DATA, 'gcat.parquet'), file);
  await openFile(page, file);
  // Other bytes in its place: its two ends no longer hash as at its open.
  writeFileSync(file, 'PAR1 not the file it was PAR1');
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'closed'", TIMEOUT);
  const line = (await probe(page))?.status ?? '';
  check('the first screen says it changed', line === "DuckDB stopped, and changing.parquet has changed since it was opened, so its views weren't built again over it.", line);
  const offer = page.locator('#first [data-reopen]');
  check('and offers it as it is now, in the dialog', (await offer.getAttribute('data-action')) === 'pick' && (await offer.innerText()) === 'Choose it again…', `${await offer.getAttribute('data-action')}: ${await offer.innerText()}`);
  // As it is now: a Parquet file again.
  copyFileSync(join(DATA, 'gcat.parquet'), file);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), offer.click()]);
  await chooser.setFiles(file);
  await waitProbe(page, "w.state === 'open'", TIMEOUT);
  check('choosing it opens it as it is now', (await probe(page))?.name === 'changing.parquet', String((await probe(page))?.name));
}

/** A correction to how a CSV is read, and DuckDB stopping around it. */
async function reading(page: Page, check: Check): Promise<void> {
  await openSlow(page);
  await command(page, 'filter diameter > 10');
  await idle(page);
  await panel(page, 'log', true);
  const before = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows);
  const view = () => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);

  // The stop lands as the correction's read is sent.
  await stopAt(page, 'read:sent');
  await command(page, 'read spkid as text');
  await waitProbe(page, "w.recovery === 'stopped'", STEP);
  check('the read was under way when DuckDB stopped', (await steps(page)).join(' ').includes('give-up read read:sent'), (await steps(page)).join(' '));
  check('a slow file is offered, as after any stop', (await haze(page))?.kind === 'asked', JSON.stringify(await haze(page)));
  await page.click('[data-action=read-again]');
  await waitProbe(page, "w.recovery === 'running'", 4 * TIMEOUT);
  await idle(page);
  let state = await view();
  let table = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
  check('the file came back read with the correction', JSON.stringify(state?.source.read) === '{"as_text":["spkid"]}', JSON.stringify(state?.source));
  check("the view's filter is kept, its rows as many", state?.filters?.length === 1 && table?.rows === before && table.failed === 0, `${state?.filters?.length} filter(s), ${table?.rows} of ${before} rows`);
  check('the notice says what happened', (await probe(page))?.notice === 'DuckDB stopped, and was started again.', String((await probe(page))?.notice));
  const log = await entries(page);
  check("the log has the read's step and the stop's entry", log.some((entry) => /^read spkid as text/.test(entry)) && log.some((entry) => /DuckDB stopped/.test(entry)), log.slice(-3).join(' | '));

  // A stop at rest after it: the file is read as corrected.
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'stopped'", STEP);
  await page.click('[data-action=read-again]');
  await waitProbe(page, "w.recovery === 'running'", 4 * TIMEOUT);
  await idle(page);
  state = await view();
  table = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
  check('a stop after a correction reads the file as corrected', JSON.stringify(state?.source.read) === '{"as_text":["spkid"]}' && table?.rows === before, `${JSON.stringify(state?.source.read)}, ${table?.rows} rows`);

  // A read the visitor stops keeps the rows read so far; never read whole
  // that way, the file closes on a stop of DuckDB.
  await command(page, 'read spkid as found');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await page.waitForFunction(() => /of [\d,]+ rows/.test(document.querySelector('[data-task-haze]')?.textContent ?? ''), null, { timeout: STEP });
  const correcting = await haze(page);
  check('the read says how far', correcting?.kind === 'correcting' && /^Reading "asteroids\.csv" again… Stop [\d,]+ of 1,567,531 rows · "spkid" as found The rows come back when it ends\. Stop keeps the rows read so far\.$/.test(correcting.text), JSON.stringify(correcting));
  await page.click('[data-task-haze] [data-action=stop-read]');
  await waitProbe(page, "w.recovery === 'running'", TIMEOUT);
  await idle(page);
  const stopped = await probe(page);
  const all = await page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench as unknown as { rows: number; ingest: string });
  check('Stop keeps the rows read so far', all.ingest === 'stopped' && all.rows > 0 && all.rows < 1_567_531, `${all.ingest}, ${all.rows} rows`);
  check('the notice offers the whole file', (await page.locator('[data-notice-button]').getAttribute('data-action')) === 'read-whole' && (await page.locator('[data-notice-button]').innerText()) === 'Read the whole file', await page.locator('[data-notice-button]').innerText());
  check('and says so, with the way to the rest', /^Stopped reading after row [\d,]+\. The rows before it are shown, "spkid" as numbers(, "\w+" as numbers)*\.$/.test(stopped?.notice ?? ''), String(stopped?.notice));
  await stopWorker(page);
  await waitProbe(page, "w.recovery === 'closed'", STEP);
  const line = (await probe(page))?.status ?? '';
  check('a stop of DuckDB then closes the file, saying why', line === "DuckDB stopped, and asteroids.csv closed with it. Its last read was stopped part way, so it can't be read again as it was. Retry starts DuckDB again.", line);
}

// The views' database ended by a checkpoint, DuckDB up.

/** The app's next checkpoint, or the next after a build's `CREATE`, ends
 *  the views' database. */
const endAt = (page: Page, when: 'any' | 'build') =>
  page.evaluate((when) => {
    (globalThis as CheckGlobal).__checkEndAt = when;
  }, when);

/** The `count`th end landed, the views told what came of it (the gate's
 *  `restore:sent` after its `empty`), and the shown view's rows back or
 *  resting. */
async function put(page: Page, count = 1): Promise<void> {
  await page.waitForFunction(
    (count) => {
      const steps = (globalThis as CheckGlobal).__checkSteps!;
      return steps.filter((step) => step === 'empty').length >= count && steps.lastIndexOf('restore:sent') > steps.lastIndexOf('empty');
    },
    count,
    { timeout: TIMEOUT },
  );
  await waitProbe(page, "w.recovery === 'running'");
  await page.waitForFunction(
    () => {
      const views = (globalThis as CheckGlobal).__tychoViews!;
      return !!document.querySelector('[data-task-haze=rest]') || !views.views.find((view) => view.id === views.current)?.waiting;
    },
    null,
    { timeout: TIMEOUT },
  );
  await idle(page);
}

/** Try again pressed, and the shown view's rows back: its index and its
 *  copy are two tasks, with a moment between them that holds none. */
async function tryAgain(page: Page): Promise<void> {
  await page.click('[data-action=try-again]');
  await page.waitForFunction(() => {
    const views = (globalThis as CheckGlobal).__tychoViews!;
    return !views.views.find((view) => view.id === views.current)?.waiting;
  }, null, { timeout: TIMEOUT }).catch(() => null);
  await idle(page);
}

const notice = async (page: Page) => (await probe(page))?.notice ?? null;
const waits = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.filter((view) => view.waiting).map((view) => view.name));
const shownRows = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows);

/** What holds of every end: DuckDB up, never stopped, the file open and
 *  never opened or read again; and nothing sent since names a table that
 *  went with the database. */
async function stayed(page: Page, check: Check): Promise<void> {
  const w = await probe(page);
  check('DuckDB is up and the file open', w?.engine === 'ready' && w.state === 'open' && w.recovery === 'running', `${w?.engine}, ${w?.state}, ${w?.recovery}`);
  const { again, named, tables, ends } = await page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const [sent, ends] = [g.__checkSent!, g.__checkEnds!];
    const named: string[] = [];
    let tables = 0;
    for (const { at } of ends) {
      const gone = new Set(sent.slice(0, at).flatMap((sql) => /^CREATE TABLE (tycho_view\.[\w".]+)/.exec(sql)?.[1] ?? []));
      tables = Math.max(tables, gone.size);
      // From the detach on: what was on its way before it is DuckDB's to refuse.
      const from = sent.findIndex((sql, i) => i > at && sql.startsWith('DETACH'));
      for (const sql of from < 0 ? [] : sent.slice(from)) for (const table of gone) if (new RegExp(`${table.replaceAll('.', '\\.')}(?![\\w])`).test(sql)) named.push(sql.slice(0, 120));
    }
    const first = ends[0]?.at ?? sent.length;
    return { again: sent.slice(first).filter((sql) => /^CREATE (TABLE|SCHEMA) tycho_csv\./.test(sql)).length + g.__checkSteps!.filter((step) => /open-file|lose/.test(step)).length, named, tables, ends: ends.map(({ ms, back }) => `${(ms / 1000).toFixed(1)} s to end, ${back?.toFixed(0) ?? '–'} ms to put back`) };
  });
  check('the file is neither opened nor read again', again === 0, `${again} time(s); ${ends.join(', ')}`);
  check('nothing names a table that went', named.length === 0 && tables > 0, named.slice(0, 3).join(' | ') || `${tables} table(s) went`);
}

const KEEPS = 'The file is still open, with every row\\. Closing a view may make room for this one\\.';

async function ended(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  await twoViews(page, 'sort launch_date desc');
  await standAt(page, 5000);
  const stood = await place(page);
  await endAt(page, 'build');
  await command(page, 'group country');
  await put(page);
  const rests = await haze(page);
  check('the view whose table ran out rests, saying so, with Try again', rests?.kind === 'rest' && rests.role === 'alert' && new RegExp(`^DuckDB ran out of memory storing the grouping by country Try again ${KEEPS}$`).test(rests.text), JSON.stringify(rests));
  const cut = await page.evaluate(() => [...document.querySelectorAll<HTMLElement>('[data-haze-line] span')].filter((at) => at.scrollWidth > at.clientWidth + 1 && getComputedStyle(at).overflow === 'hidden').map((at) => at.textContent));
  const counts = await page.locator('#toolbar [data-count]').innerText();
  check('none of its words are cut, and the count says "Not rebuilt"', cut.length === 0 && counts === 'Not rebuilt', `${cut.join(', ') || 'none cut'}; "${counts}"`);
  check('the notice says whose, and what becomes of the others', (await notice(page)) === 'DuckDB ran out of memory storing the grouping by country. The other views are built again when you open them.', String(await notice(page)));
  const others = await waits(page);
  check('the other views wait, none built unasked', others.length === 3, others.join(', '));
  const said = (await entries(page)).filter((entry) => /group country/.test(entry));
  check("its entry says it, in the same words", said.length === 1 && /DuckDB ran out of memory storing the grouping by country\./.test(said[0]!), said.join(' | '));
  await stayed(page, check);
  await showView(page, 0);
  await idle(page);
  const back = await place(page);
  check('a view shown is built again, as many rows, where it stood', (await shownRows(page)) === before.rows && samePlace(back, stood) && (await haze(page)) === null, `${await shownRows(page)} of ${before.rows} rows, ${JSON.stringify(stood)} → ${JSON.stringify(back)}`);
  await showView(page, 2);
  await idle(page);
  check('the one that ran out still waits for its press', (await haze(page))?.kind === 'rest', JSON.stringify(await haze(page)));
  await tryAgain(page);
  check('Try again makes it', (await haze(page)) === null && (await shownRows(page)) > 10, `${await shownRows(page)} groups`);
  const after = (await entries(page)).filter((entry) => /group country/.test(entry));
  check('and its entry has its answer', after.length === 1 && !/ran out/.test(after[0]!), after.join(' | '));
  // A sort's copy: given to its view, then its checkpoint ends it.
  await showView(page, 0);
  await idle(page);
  await endAt(page, 'build');
  await command(page, 'sort mass_kg desc');
  await put(page, 2);
  const sorted = await haze(page);
  check("a sort's view rests with its filter and its sort", sorted?.kind === 'rest' && new RegExp(`^DuckDB ran out of memory storing the sort by mass_kg Try again Its filter and its sort are kept\\. ${KEEPS}$`).test(sorted.text), JSON.stringify(sorted));
  await tryAgain(page);
  const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
  check('Try again builds it, sorted', (await haze(page)) === null && !!view?.sort && (await shownRows(page)) === before.rows, `${await shownRows(page)} rows, ${JSON.stringify(view?.sort ?? null)}`);
  await stayed(page, check);
}

async function admitted(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  await endAt(page, 'any');
  await command(page, 'group country');
  await put(page);
  check("the build waiting goes on, its own table stored", (await haze(page)) === null && (await shownRows(page)) > 10, `${await shownRows(page)} groups, ${JSON.stringify(await haze(page))}`);
  check('the notice names no build', (await notice(page)) === "DuckDB ran out of memory storing the views' tables. The views are built again when you open them.", String(await notice(page)));
  await stayed(page, check);
  await panel(page, 'columns', true);
  await showView(page, 0);
  await idle(page);
  check('the view before it is built again as it is shown', (await shownRows(page)) === before.rows && (await haze(page)) === null, `${await shownRows(page)} of ${before.rows} rows`);
}

/** An export waiting its turn behind the build that ends the database: of
 *  a view whose rows went with it, it fails and the notice says so. */
async function exported(page: Page, check: Check): Promise<void> {
  await openFiltered(page);
  await panel(page, 'columns', true);
  await endAt(page, 'build');
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkHoldEnd = true));
  await command(page, 'group country');
  await showView(page, 0);
  // No save dialog, which a headless browser cancels: a download.
  await page.evaluate(() => void Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => undefined }));
  await command(page, 'export csv');
  const queued = await page
    .waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.tasks.length === 2, null, { timeout: STEP })
    .then(() => true)
    .catch(() => false);
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkHoldEnd = false));
  await put(page);
  const said = await notice(page);
  check('an export of rows that went fails, the notice saying so', queued && /^DuckDB ran out of memory storing the grouping by country\. .*Couldn't write .+\.csv\. Nothing was saved\.$/.test(said ?? ''), `${queued ? 'queued' : 'never queued'}; ${said}`);
  const entry = (await entries(page)).filter((entry) => /^export csv/.test(entry));
  check('its entry says why', entry.length === 1 && /ran out of memory/.test(entry[0]!), entry.join(' | '));
  await stayed(page, check);
  // Once its rows are built again, it writes.
  const view = await waits(page);
  check('the shown view is built again at once', !view.includes('All rows') && (await haze(page)) === null, view.join(', ') || 'none waits');
}

/** A build stopped as its checkpoint is out, which then ends the database:
 *  heard all the same, naming no build, and nothing it stored is named
 *  after. A grouping's Stop closes its view; a sort's leaves the rows. */
async function givenUp(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  for (const [round, line] of ['group country', 'sort mass_kg desc'].entries()) {
    await endAt(page, 'build');
    await page.evaluate(() => ((globalThis as CheckGlobal).__checkHoldEnd = true));
    await command(page, line);
    // Held: the end is under way once its arm is taken.
    await page.waitForFunction(() => !(globalThis as CheckGlobal).__checkEndAt, null, { timeout: STEP });
    await page.click('header [data-tasks]');
    await page.locator('#tasks [data-task-stop]').first().click();
    await page.keyboard.press('Escape');
    await page.evaluate(() => ((globalThis as CheckGlobal).__checkHoldEnd = false));
    await put(page, round + 1);
    const said = await notice(page);
    check(`"${line}" stopped as it ends: heard, and it isn't named`, !!said && /^DuckDB ran out of memory storing the views' tables\./.test(said), String(said));
    check('the view shown has its rows back', (await shownRows(page)) === before.rows && (await haze(page)) === null, `${await shownRows(page)} of ${before.rows} rows, ${JSON.stringify(await haze(page))}`);
    await stayed(page, check);
  }
}

async function rebuilds(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  await twoViews(page, 'sort launch_date desc');
  await endAt(page, 'build');
  await command(page, 'sort mass_kg desc');
  await put(page);
  // The second view's rows, built again as it is shown, end it too.
  await endAt(page, 'build');
  await showView(page, 1);
  await put(page, 2);
  const second = await haze(page);
  check('a rebuild that ends it rests its view alone', second?.kind === 'rest' && /^DuckDB ran out of memory storing .+ Try again /.test(second.text), JSON.stringify(second));
  await stayed(page, check);
  await tryAgain(page);
  check('Try again builds it', (await haze(page)) === null && (await shownRows(page)) === before.rows, `${await shownRows(page)} of ${before.rows} rows`);
  // A stop of DuckDB, and the shown view's rebuild ends the new database.
  await endAt(page, 'build');
  await stopWorker(page);
  await put(page, 3);
  const stopped = await haze(page);
  const w = await probe(page);
  check("a recovery's rebuild that ends it closes nothing", w?.state === 'open' && w.engine === 'ready' && stopped?.kind === 'rest', `${w?.state}, ${w?.engine}, ${JSON.stringify(stopped)}`);
  await tryAgain(page);
  check('and Try again builds it', (await haze(page)) === null && (await shownRows(page)) === before.rows, `${await shownRows(page)} of ${before.rows} rows`);
}

/** The CSV fixture, read `whole` or stopped at its limit: its rows are
 *  DuckDB's own tables, beside the database that ended. */
const loaded = (whole: boolean) => async (page: Page, check: Check) => {
  if (!whole) await page.evaluate(() => ((globalThis as CheckGlobal).__checkFullAfter = 6));
  await openFile(page, SLOW_CSV);
  const all = await shownRows(page);
  const ingest = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench as unknown as { ingest: string })).ingest;
  check(whole ? 'the CSV is read whole' : 'the CSV is stopped at its limit', whole ? all === 1_567_531 : all > 0 && all < 1_567_531, `${ingest}, ${all} rows`);
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkFullAfter = null));
  await command(page, 'filter diameter > 10');
  await idle(page);
  const kept = await shownRows(page);
  await endAt(page, 'build');
  await command(page, 'group class');
  await put(page);
  const rests = await haze(page);
  check('the grouping rests, every row still there', rests?.kind === 'rest' && new RegExp(`${KEEPS}$`).test(rests.text), JSON.stringify(rests));
  await stayed(page, check);
  await panel(page, 'columns', true);
  await showView(page, 0);
  await idle(page);
  check('the filtered view is built again', (await shownRows(page)) === kept && (await haze(page)) === null, `${await shownRows(page)} of ${kept} rows`);
  await command(page, 'clear filters');
  await idle(page);
  const table = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!);
  check('every row is there after', table.rows === all && table.loaded > 0 && table.failed === 0, `${table.rows} of ${all} rows, ${table.failed} failed`);
};

async function unkept(page: Page, check: Check): Promise<void> {
  const before = await openFiltered(page);
  for (const [round, refuse] of ['DETACH tycho_view', 'ATTACH'].entries()) {
    await page.evaluate((refuse) => ((globalThis as CheckGlobal).__checkRefuse = refuse), refuse);
    await endAt(page, 'build');
    await command(page, 'sort mass_kg desc');
    await put(page, round + 1);
    const said = await notice(page);
    check(`the ${refuse.split(' ')[0]} refused, the notice says so`, said === "DuckDB ran out of memory storing the sort by mass_kg. DuckDB can't keep what a view builds until it's restarted.", String(said));
    const w = await probe(page);
    check('the file stays open', w?.state === 'open' && w.engine === 'ready', `${w?.state}, ${w?.engine}`);
    await page.click('[data-action=try-again]');
    await idle(page);
    const again = await haze(page);
    check('Try again is refused, saying why', again?.kind === 'rest' && /until it's restarted/.test(again.text), JSON.stringify(again));
    const button = page.locator('[data-notice-button]');
    check('the notice offers the restart', (await button.innerText()) === 'Restart DuckDB', await button.innerText());
    await button.click();
    const ask = page.locator('[data-restart-ask]');
    await ask.waitFor({ timeout: STEP });
    // wait: to convert (the ask's focus landed)
    await page.waitForTimeout(100);
    check('its press opens the ask in the Engine tab, on Restart', (await ask.isVisible()) && (await focus(page)) === 'restart-engine', await focus(page));
    await ask.locator('[data-action=restart-engine]').click();
    await waitProbe(page, "w.recovery !== 'running'", STEP);
    await recovered(page);
    const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
    check('and the restart builds the view, sorted', (await haze(page)) === null && !!view?.sort && (await shownRows(page)) === before.rows, `${await shownRows(page)} of ${before.rows} rows, ${JSON.stringify(view?.sort ?? null)}`);
    check('the notice goes', !/can't keep/.test((await notice(page)) ?? ''), String(await notice(page)));
    await command(page, 'clear sort');
    await idle(page);
  }
}

/** A grouping made before the database ended with nowhere to put it back:
 *  its task is refused, it rests, and the restart makes it, shown, with no
 *  press on the view. */
async function regrouped(page: Page, check: Check): Promise<void> {
  await openFiltered(page);
  await command(page, 'group country');
  await idle(page);
  const groups = await shownRows(page);
  await panel(page, 'columns', true);
  await showView(page, 0);
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkRefuse = 'ATTACH'));
  await endAt(page, 'build');
  await command(page, 'sort mass_kg desc');
  await put(page);
  await showView(page, 1);
  await page.waitForSelector('[data-task-haze=rest]', { timeout: STEP }).catch(() => null);
  const rests = await haze(page);
  check('the grouping rests, saying what is needed', rests?.kind === 'rest' && /until it's restarted Try again The file is still open, with every row\.$/.test(rests.text), JSON.stringify(rests));
  // Its table went, so an assistant is told no count, never an empty view.
  await page.evaluate(() => {
    const kept = globalThis as unknown as { __checkClip?: string };
    const writeText = (text: string) => ((kept.__checkClip = text), Promise.resolve());
    if (navigator.clipboard) navigator.clipboard.writeText = writeText;
    else Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
  });
  await page.click('[data-share-open]');
  await page.click('#share [data-share=context]');
  await page.waitForFunction(() => !!(globalThis as unknown as { __checkClip?: string }).__checkClip, null, { timeout: STEP }).catch(() => null);
  const context = await page.evaluate(() => (globalThis as unknown as { __checkClip?: string }).__checkClip ?? '');
  const counted = /"rows": *(null|\d+)/g;
  check('Copy context gives it no count', /"rows": *null/.test(context) && !/"rows": *0\b/.test(context), [...context.matchAll(counted)].map((at) => at[0]).join(', ') || 'none copied');
  await page.keyboard.press('Escape');
  await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
  await tryAgain(page);
  check('Try again rests it again', (await haze(page))?.kind === 'rest', JSON.stringify(await haze(page)));
  await page.locator('[data-notice-button]').click();
  await page.locator('[data-restart-ask] [data-action=restart-engine]').click();
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  await recovered(page);
  await page.waitForFunction(() => !document.querySelector('[data-task-haze]'), null, { timeout: TIMEOUT }).catch(() => null);
  await idle(page);
  check('the restart makes it, with no press on it', groups > 10 && (await haze(page)) === null && (await shownRows(page)) === groups, `${await shownRows(page)} of ${groups} groups, ${JSON.stringify(await haze(page))}`);
}

/** An export of the file's own rows at its admission, whose checkpoint ends
 *  the database, a sort of its view asked after it: the export needs no
 *  table, so it's written, and the sort is built after. */
async function behind(page: Page, check: Check): Promise<void> {
  await openFiltered(page);
  await command(page, 'clear filters');
  await idle(page);
  const all = await shownRows(page);
  await page.evaluate(() => void Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => undefined }));
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkHoldEnd = true));
  await endAt(page, 'any');
  const download = page.waitForEvent('download', { timeout: TIMEOUT }).then(() => true, () => false);
  await command(page, 'export csv');
  // Held: the end is under way once its arm is taken.
  await page.waitForFunction(() => !(globalThis as CheckGlobal).__checkEndAt, null, { timeout: STEP });
  await command(page, 'sort mass_kg desc');
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkHoldEnd = false));
  await put(page);
  const saved = await download;
  const entry = (await entries(page)).filter((entry) => /^export csv/.test(entry));
  check('the export is written', saved && entry.length === 1 && !/Couldn't|ran out/.test(entry[0]!), `${saved ? 'downloaded' : 'no download'}; ${entry.join(' | ')}`);
  check('and nothing says it was lost', !/Couldn't write/.test((await notice(page)) ?? ''), String(await notice(page)));
  await page.waitForFunction(() => !!(globalThis as CheckGlobal).__tychoView?.sort, null, { timeout: TIMEOUT }).catch(() => null);
  await idle(page);
  const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
  check('the sort asked after it is built', !!view?.sort && (await haze(page)) === null && (await shownRows(page)) === all, `${await shownRows(page)} of ${all} rows, ${JSON.stringify(view?.sort ?? null)}`);
  await stayed(page, check);
}

/** The line between quick and slow, measured: each file's first open and
 *  its reload after a stop, the offer pressed where it asks. Printed,
 *  never judged (`--time file,…`). */
async function timeReloads(page: Page, file: string): Promise<string> {
  const first = await openFile(page, file);
  await stopWorker(page);
  const at = Date.now();
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  const asked = await waitProbe(page, "w.recovery === 'stopped'", 1500).then(() => true).catch(() => false);
  if (asked) await page.click('[data-action=read-again]');
  const pressed = Date.now();
  await waitProbe(page, "w.recovery === 'running' && w.engine === 'ready'", 10 * TIMEOUT);
  await idle(page);
  const back = Date.now() - (asked ? pressed : at);
  return `${file.split('/').at(-1)}: first open ${(first / 1000).toFixed(1)} s, back after the stop${asked ? ' (asked, from the press)' : ''} ${(back / 1000).toFixed(1)} s`;
}

/** Each scenario, whether DuckDB's limit is lowered for it, and what its
 *  page's URL adds (one load: a second, while
 *  the first page's engine loads, logs its aborted fetches in WebKit). */
const SCENARIOS: { name: string; run: (page: Page, check: Check) => Promise<void>; params?: Record<string, string>; limited?: boolean }[] = [
  { name: 'rest', run: rest },
  { name: 'build', run: build },
  { name: 'stands', run: stands },
  { name: 'starting', run: second('retry:sent', 'Starting', 'open-file') },
  { name: 'opening', run: second('open-file:sent', 'Opening', 'restore') },
  { name: 'restoring', run: second('restore:sent', 'Restoring', 'recovered') },
  { name: 'drawn', run: drawn },
  { name: 'slow', run: slow },
  { name: 'close', run: closeOffered },
  { name: 'rests', run: rests },
  { name: 'restart', run: restart },
  { name: 'restarted', run: restarted },
  { name: 'wedge', run: wedge, params: { unanswered_ms: '1000' } },
  { name: 'rewedge', run: rewedge, params: { unanswered_ms: '1000' } },
  { name: 'refused', run: refused },
  { name: 'typing', run: typing },
  { name: 'pivot', run: pivot },
  { name: 'silence', run: silence, params: { unanswered_ms: '1000' } },
  { name: 'firstread', run: firstRead },
  { name: 'changed', run: changed },
  { name: 'reading', run: reading },
  { name: 'ended', run: ended, limited: true },
  { name: 'admitted', run: admitted, limited: true },
  { name: 'exported', run: exported, limited: true },
  { name: 'givenup', run: givenUp, limited: true },
  { name: 'rebuilds', run: rebuilds, limited: true },
  { name: 'whole', run: loaded(true), limited: true },
  { name: 'limit', run: loaded(false), limited: true },
  { name: 'unkept', run: unkept, limited: true },
  { name: 'regrouped', run: regrouped, limited: true },
  { name: 'behind', run: behind, limited: true },
];
const unknown = (only ?? []).filter((name) => !SCENARIOS.some((scenario) => scenario.name === name));
if (unknown.length) {
  console.error(`--only takes ${SCENARIOS.map((scenario) => scenario.name).join(', ')}; got ${unknown.join(', ')}`);
  process.exit(2);
}

const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
if (time) {
  // Each file opened, stopped, and recovered, in Chromium: timings alone.
  const browser = await chromium.launch();
  for (const file of time) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    await context.addInitScript(instrument);
    const page = await context.newPage();
    await page.goto(url.href);
    console.log(await timeReloads(page, file).catch((error: Error) => `${file}: ${error.message.split('\n')[0]}`));
    await context.close();
  }
  await browser.close();
  process.exit(0);
}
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
      const errors: Array<string | Promise<string>> = [];
      if (NEEDS_SLOW_CSV.includes(scenario.name) && !existsSync(SLOW_CSV)) {
        failures += 1;
        console.log(`${name.padEnd(9)}${scenario.name.padEnd(10)}FAIL  its file: data/fixtures/asteroids.csv is missing; build it with \`just tycho drop-files fixtures/asteroids.csv\``);
        continue;
      }
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      try {
        const page = await context.newPage();
        page.on('pageerror', (error) => errors.push(error.message));
        page.on('console', (message) => {
          if (message.type() === 'error') errors.push(said(message));
        });
        await context.addInitScript(instrument);
        if (scenario.limited) await context.addInitScript((mib) => void ((globalThis as CheckGlobal).__checkLimit = mib), LIMIT_MIB);
        const at = new URL(url.href);
        for (const [key, value] of Object.entries(scenario.params ?? {})) at.searchParams.set(key, value);
        await page.goto(at.href);
        await scenario.run(page, (what, ok, detail) => outcomes.push({ what, ok, detail }));
      } catch (error) {
        outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error) });
      } finally {
        await context.close();
      }
      for (const error of (await Promise.all(errors)).filter((error) => !EXPECTED_ERRORS.test(error))) outcomes.push({ what: 'no console error', ok: false, detail: error.split('\n')[0]! });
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
