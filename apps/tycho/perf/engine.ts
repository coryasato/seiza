// The engine end to end on the page, in Chromium, Firefox, and WebKit
// (`engines/duckdb/CLAUDE.md`, "Tests"): its self-test, the two ways it goes
// down, and Retry after each; and its start gone silent. Every run has `?selftest`, which runs once the
// engine's lockdown settles, after each Ready: so the self-test runs again
// after every Retry. Twelve runs a browser:
//
// 1. Self-test: `__tychoSelftest` passes (SELECT 42, every type the table
//    shows, cancel within 200 ms and a query after it), after the lock.
// 2. Failed load: the engine's chunk (the dynamic import that loads
//    DuckDB-Wasm) is refused. The status bar says the engine didn't load and
//    shows Retry; nothing is locked. Let through, the status bar's Retry
//    loads it: the lock is reported, the self-test passes, and the sample
//    opens. Then the same with the chunk of Tycho's plugins refused in its
//    place (`web/src/engine/plugins.ts`, which the bridge asks for beside
//    the engine's): the engine is never ready without them, and Retry asks
//    for the chunk again.
// 3. Stopped worker: with the sample open, DuckDB's worker throws, and
//    nothing is pressed. The bridge tells the app when it happens, and the
//    sample, quick to open, is recovered by itself (`crate/src/recovery.rs`;
//    each step of it is `perf/recovery.ts`'): one new engine starts, the
//    lock is reported again, the self-test passes again, the file is open,
//    and End reads to its last row.
// 4. Stop asked: with the sample open and nothing pressed, the engine's own
//    stop (`?bench`'s `__tychoStopEngine`: `Engine::stop`, as Restart calls
//    it), twice at once. They report one stop: the file is recovered as in
//    run 3, where a second stop while it recovers would close it. Asked
//    once more when it is back, it is recovered again, and the new engine
//    stays up: a second report of a stop would land on it.
// 5. Stop while loading: the engine's own stop as it starts loading, before
//    its lock, with no file to recover. The status bar says it stopped (not
//    that it didn't load) and shows Retry, nothing starts an engine until
//    it's pressed, and Retry loads, locks, passes the self-test, and opens
//    the sample.
// 6. A silent start (`crate/src/recovery.rs`, `Event::Silent`; the wait
//    lowered by `?silent_start_ms`), the page served through a proxy of the
//    script's own that holds an extension's answer. Five runs:
//    `silent`, Parquet's held: the status bar says DuckDB is taking long,
//    with Retry, and nothing is stopped or started by itself; Retry stops
//    that worker and starts one more, which goes silent in its turn; once
//    the server answers, Retry locks, the status bar says "DuckDB ready"
//    and the first screen nothing, and the sample opens. `held`, JSON's
//    held and the sample chosen meanwhile: it waits through Retry and opens
//    by itself. `slow`, Parquet's held, then answered with nothing pressed:
//    the answer is taken, the line and Retry go, and one engine started.
//    `kept`, JSON's held, the sample chosen, and the start Retry makes cut:
//    the sample waits on and opens at the next Retry. `unlisted`, no answer
//    held: DuckDB's first call after opening never sent, its wasm missing
//    from the worker's timeline, and the line is said all the same.
// 7. Unable: a browser without wasm exceptions, which no DuckDB-Wasm bundle
//    runs in (the feature taken away before the page loads). The status bar
//    says the engine's words, and neither it nor the first screen offers a
//    Retry, which can't help.
//
// A check never stops the engine through `__tychoBridge.stop()`: the bridge
// forgets a stopped engine at the refusal its caller hears, so Rust would
// hear nothing and its next call would start an engine unseen.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/engine.ts [url] [--only chromium,firefox,webkit]
// [--runs silent,held,…] (or --only=…; any other flag is refused)

import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page, type Worker } from '@playwright/test';
import { createServer, request as httpRequest } from 'node:http';
import { request as httpsRequest } from 'node:https';
import type { AddressInfo } from 'node:net';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
url.searchParams.set('selftest', '');
const TIMEOUT = 60_000;
const LOCKED_MARK = 'tycho:engine-locked';
const FILE_SHOWN_MARK = 'tycho:file-shown';
const ENGINE_START_MARK = 'duckdb:engine-start';
/** The engine's chunk: built, `assets/engine-<hash>.js`; on the dev
 *  server, the engine package's `engine.ts`. A retry asks for it again
 *  under `?retry=<n>`, which matches too. */
const ENGINE_CHUNK = /\/(assets\/engine-[\w-]+\.js|engines\/duckdb\/web\/src\/engine\.ts)(\?|$)/;
/** The chunk of Tycho's plugins of the engine, asked for again the same way. */
const PLUGINS_CHUNK = /\/(assets\/plugins-[\w-]+\.js|src\/engine\/plugins\.ts)(\?|$)/;
/** What the page logs because the check broke something on purpose. */
const EXPECTED_ERRORS = /engine-[\w-]+\.js|engine\.ts|plugins-[\w-]+\.js|plugins\.ts|dynamically imported module|Importing a module script failed|error loading dynamically imported|test: the worker stopped|DuckDB's worker was stopped|^ErrorEvent$|Failed to load resource|net::ERR_FAILED|access control checks/;

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

interface Selftest {
  ok: boolean;
  checks: { name: string; ok: boolean; detail: string; ms: number | null }[];
}

type CheckGlobal = {
  __tychoWorkbench?: { state: string; name: string | null; rows: number | null; engine: string; message: string | null; status: string | null; recovery: string };
  __tychoSelftest?: Selftest;
  __tychoTable?: { rows: number; first: number; end: number; loaded: number; pending: number; failed: number };
  /** Error events the page's workers have dispatched, counted by `countWorkerErrors`. */
  __checkWorkerErrors?: number;
};

/** Counts the error events every worker the page makes dispatches to the
 *  page, so the stopped run presses End once the page has heard the throw,
 *  not after a fixed wait. */
function countWorkerErrors() {
  const g = globalThis as CheckGlobal;
  g.__checkWorkerErrors = 0;
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(...args: ConstructorParameters<typeof Worker>) {
      super(...args);
      this.addEventListener('error', () => {
        g.__checkWorkerErrors = (g.__checkWorkerErrors ?? 0) + 1;
      });
    }
  };
}

const workbench = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench ?? null);

const waitWorkbench = (page: Page, test: string, timeout = TIMEOUT) =>
  page.waitForFunction(
    // A predicate over the probe, as text (Playwright can't pass a
    // closure), made a function here and sent as its source: the page's
    // policy refuses a string the page would evaluate itself.
    new Function(`const w = globalThis.__tychoWorkbench; return w ? (${test}) : false;`) as () => boolean,
    undefined,
    { timeout },
  );

const marks = (page: Page, name: string) => page.evaluate((name) => performance.getEntriesByName(name, 'mark').map((mark) => mark.startTime), name);

/** Waits for a self-test report, then reads it. `retry` deletes the last
 *  one before its press, so after a Retry this is the new engine's. */
async function selftest(page: Page): Promise<Outcome> {
  await page.waitForFunction(() => !!(globalThis as CheckGlobal).__tychoSelftest, null, { timeout: TIMEOUT });
  const report = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoSelftest!)) as Selftest;
  return {
    what: 'the self-test passes',
    ok: report.ok,
    detail: report.checks.map((check) => `${check.ok ? '' : 'FAIL '}${check.name}: ${check.detail}`).join('; '),
  };
}

/** The status bar shows Retry, and the engine's state is `state`. */
async function retryShown(page: Page, state: string): Promise<Outcome> {
  await waitWorkbench(page, `w.engine === ${JSON.stringify(state)}`);
  const retry = page.locator('footer [data-action=retry]');
  await retry.waitFor({ state: 'visible', timeout: TIMEOUT });
  const shown = await workbench(page);
  const footer = (await page.locator('footer').innerText()).replace(/\s+/g, ' ').trim();
  return { what: `the status bar shows the engine ${state}, with Retry`, ok: shown?.engine === state, detail: `"${footer}"; ${shown?.message ?? shown?.status ?? ''}` };
}

/** Presses the first screen's sample row and waits for this open's end: a
 *  new `tycho:file-shown` mark, or a failure other than the one shown
 *  before the press (after a stop, the state is already `failed`). */
async function openSample(page: Page): Promise<Outcome> {
  const before = { shown: (await marks(page, FILE_SHOWN_MARK)).length, message: (await workbench(page))?.message ?? null };
  await page.click('#first [data-action=sample]');
  await page.waitForFunction(
    ({ name, before }) => {
      const w = (globalThis as CheckGlobal).__tychoWorkbench;
      return performance.getEntriesByName(name, 'mark').length > before.shown || (w?.state === 'failed' && w.message !== before.message);
    },
    { name: FILE_SHOWN_MARK, before },
    { timeout: TIMEOUT },
  );
  const shown = await workbench(page);
  return { what: 'the sample opens', ok: shown?.state === 'open' && (shown.rows ?? 0) > 0, detail: `${shown?.state}, ${shown?.rows} rows${shown?.message ? `: ${shown.message}` : ''}` };
}

/** Presses the status bar's Retry and waits for the lock it reports. The
 *  last self-test report is deleted first, so the next one read is the new
 *  engine's (it runs at the lock, which may come before this returns), and
 *  console errors are expected only until the press. */
async function retry(page: Page, locksBefore: number): Promise<Outcome> {
  expectedErrorsEnd = pageErrors.length;
  const pressed = await page.evaluate(() => {
    delete (globalThis as CheckGlobal).__tychoSelftest;
    return performance.now();
  });
  await page.click('footer [data-action=retry]');
  await page.waitForFunction(({ name, before }) => performance.getEntriesByName(name, 'mark').length > before, { name: LOCKED_MARK, before: locksBefore }, { timeout: TIMEOUT });
  const locked = (await marks(page, LOCKED_MARK)).at(-1)!;
  await waitWorkbench(page, "w.engine === 'ready'");
  return { what: 'Retry: the lock is reported again', ok: locked > pressed, detail: `locked ${(locked - pressed).toFixed(0)} ms after the press` };
}

async function selftestRun(page: Page): Promise<Outcome[]> {
  await waitMark(page, LOCKED_MARK);
  return [await selftest(page)];
}

/** The run's console and page errors, and how many of the first are the
 *  check's doing: those before Retry's press (`retry` sets it), which may
 *  match `EXPECTED_ERRORS`. Any error after it fails the run. */
const pageErrors: string[] = [];
let expectedErrorsEnd = 0;

/** Paths of the chunk refused in a failed run. */
const refused: string[] = [];

/** Before a failed run's page loads: the engine starts after the first
 *  frame, which may come before `goto` returns. */
const refuseChunk = (chunk: RegExp) => async (context: BrowserContext): Promise<void> => {
  refused.length = 0;
  await context.route(chunk, (route) => {
    refused.push(new URL(route.request().url()).pathname);
    return route.abort('failed');
  });
};

const failedLoadRun = (chunk: RegExp) => async (page: Page): Promise<Outcome[]> => {
  const outcomes: Outcome[] = [];
  outcomes.push(await retryShown(page, 'failed'));
  const locks = (await marks(page, LOCKED_MARK)).length;
  outcomes.push({ what: 'the chunk was refused, and nothing locked', ok: refused.length > 0 && locks === 0, detail: `refused ${refused.join(', ')}; ${locks} lock marks` });
  await page.context().unroute(chunk);
  outcomes.push(await retry(page, locks));
  outcomes.push(await selftest(page));
  outcomes.push(await openSample(page));
  return outcomes;
};

/** DuckDB's worker: the engine's blob: wrapper. */
function duckdbWorker(page: Page): Worker | undefined {
  return page.workers().find((worker) => worker.url().startsWith('blob:'));
}

/** After a stop under the open sample: DuckDB starts again and the file is
 *  opened again with no press (`crate/src/recovery.rs`: a file quick to
 *  open is recovered by itself), the lock reported again and the self-test
 *  passing on the new engine. Console errors are expected only until it is
 *  back. Call `forgetSelftest` before the stop. */
async function recoveredAlone(page: Page, locksBefore: number, since: number): Promise<Outcome[]> {
  const back = await page
    .waitForFunction(({ name, before }) => performance.getEntriesByName(name, 'mark').length > before, { name: LOCKED_MARK, before: locksBefore }, { timeout: TIMEOUT })
    .then(() => waitWorkbench(page, "w.engine === 'ready' && w.state === 'open' && w.recovery === 'running'"))
    .then(() => true)
    .catch(() => false);
  expectedErrorsEnd = pageErrors.length;
  const shown = await workbench(page);
  const started = (await marks(page, ENGINE_START_MARK)).filter((at) => at >= since).length;
  return [
    { what: 'the stop is recovered with no press: DuckDB ready, the file open', ok: back, detail: `${shown?.engine}, ${shown?.state}, recovery ${shown?.recovery}${shown?.status ? `: ${shown.status}` : ''}` },
    { what: 'one engine started for it', ok: started === 1, detail: `${started} started` },
    await selftest(page),
  ];
}

const forgetSelftest = (page: Page) =>
  page.evaluate(() => {
    delete (globalThis as CheckGlobal).__tychoSelftest;
    return performance.now();
  });

async function endReads(page: Page): Promise<Outcome> {
  await page.keyboard.press('End');
  const atEnd = await page
    .waitForFunction(() => {
      const table = (globalThis as CheckGlobal).__tychoTable;
      return !!table && table.pending === 0 && table.failed === 0 && table.loaded > 0 && table.end === table.rows;
    }, null, { timeout: TIMEOUT })
    .then(() => true)
    .catch(() => false);
  const table = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
  return { what: 'End reads the new engine to the last row', ok: atEnd, detail: table ? `rows ${table.first}–${table.end} of ${table.rows}, ${table.pending} pending, ${table.failed} failed` : 'no table' };
}

async function stoppedRun(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitMark(page, LOCKED_MARK);
  outcomes.push(await selftest(page));
  outcomes.push(await openSample(page));
  const worker = duckdbWorker(page);
  if (!worker) throw new Error(`no DuckDB worker found among ${page.workers().length}: ${page.workers().map((w) => w.url()).join(', ')}`);
  const locks = (await marks(page, LOCKED_MARK)).length;
  const thrownAt = await forgetSelftest(page);
  await worker.evaluate(() => {
    // wait: fixed, thrown in a later task, outside the evaluate
    setTimeout(() => {
      throw new Error('test: the worker stopped');
    });
  });
  // Nothing is pressed: the bridge tells the app when it happens, and the
  // sample, quick to open, is opened again by itself.
  outcomes.push(...(await recoveredAlone(page, locks, thrownAt)));
  outcomes.push(await endReads(page));
  return outcomes;
}

/** `--only firefox,webkit` (those browsers alone) and `--runs silent,held`
 *  (those runs alone), or with `=`. Any other flag is refused, so a
 *  misspelled one never runs everything. */
function listed(flag: string): { at: number; given: boolean; names?: string[] } {
  const at = process.argv.findIndex((arg) => arg === flag || arg.startsWith(`${flag}=`));
  const arg = at < 0 ? undefined : process.argv[at]!.startsWith(`${flag}=`) ? process.argv[at]!.slice(flag.length + 1) : process.argv[at + 1];
  return { at, given: at >= 0, names: arg && !arg.startsWith('-') ? arg.split(',').filter(Boolean) : undefined };
}
const { at: onlyAt, given: onlyGiven, names: only } = listed('--only');
const { at: runsAt, given: runsGiven, names: runs } = listed('--runs');
const stray = process.argv.slice(2).filter((arg, at) => arg.startsWith('-') && at + 2 !== onlyAt && at + 2 !== runsAt);
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only chromium,firefox,webkit] [--runs <names>]`);
  process.exit(2);
}
type StopGlobal = { __tychoStopEngine?: () => void };

/** The engine's own stop asked `times` at once, once `?bench`'s hook is in. */
async function askStop(page: Page, times: number): Promise<void> {
  await page.waitForFunction(() => typeof (globalThis as StopGlobal).__tychoStopEngine === 'function', null, { timeout: TIMEOUT });
  await page.evaluate((times) => {
    for (let n = 0; n < times; n++) (globalThis as StopGlobal).__tychoStopEngine!();
  }, times);
}

/** After a stop with no file open, which the app heard: Retry shown, no
 *  engine started since `since` until Retry, then the new engine. */
async function afterStop(page: Page, since: number): Promise<Outcome[]> {
  const outcomes: Outcome[] = [await retryShown(page, 'stopped')];
  // wait: fixed, no engine may start in this span
  await page.waitForTimeout(1_000);
  const unasked = (await marks(page, ENGINE_START_MARK)).filter((at) => at >= since).length;
  outcomes.push({ what: 'no engine starts before Retry', ok: unasked === 0, detail: `${unasked} started` });
  const locks = (await marks(page, LOCKED_MARK)).length;
  outcomes.push(await retry(page, locks));
  outcomes.push(await selftest(page));
  outcomes.push(await openSample(page));
  return outcomes;
}

async function askedRun(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitMark(page, LOCKED_MARK);
  outcomes.push(await selftest(page));
  outcomes.push(await openSample(page));
  // Two stops asked at once report one stop: the file is recovered, where
  // a second stop while it recovers would close it.
  let locks = (await marks(page, LOCKED_MARK)).length;
  let askedAt = await forgetSelftest(page);
  await askStop(page, 2);
  outcomes.push(...(await recoveredAlone(page, locks, askedAt)));
  // And again, once it is back: each stop its own recovery.
  locks = (await marks(page, LOCKED_MARK)).length;
  askedAt = await forgetSelftest(page);
  await askStop(page, 1);
  outcomes.push(...(await recoveredAlone(page, locks, askedAt)));
  outcomes.push(await endReads(page));
  outcomes.push(await stillUp(page));
  return outcomes;
}

/** The new engine stays up past a second: no late report of the old stop. */
async function stillUp(page: Page): Promise<Outcome> {
  // wait: fixed, no late report may arrive in this span
  await page.waitForTimeout(1_000);
  const w = await workbench(page);
  return { what: 'the new engine stays up', ok: w?.engine === 'ready' && w.state === 'open', detail: `${w?.engine}, ${w?.state}` };
}

async function loadingRun(page: Page): Promise<Outcome[]> {
  await waitMark(page, ENGINE_START_MARK);
  const askedAt = await page.evaluate(() => performance.now());
  await askStop(page, 1);
  const locks = (await marks(page, LOCKED_MARK)).filter((at) => at < askedAt).length;
  const outcomes: Outcome[] = [{ what: 'stopped while it loads, before any lock', ok: locks === 0, detail: `${locks} lock marks before it` }];
  outcomes.push(...(await afterStop(page, askedAt)));
  outcomes.push(await stillUp(page));
  return outcomes;
}

/** The page's origin for a silent run: `url`'s server, forwarded, but for
 *  the addresses `held` matches, whose requests wait until `release`. */
interface Holding {
  url: URL;
  /** Requests held so far, answered since or not. */
  held: number;
  /** From here on what is held, and asked for since, is cut, as by a
   *  network gone; until `release`. */
  cut(): void;
  release(): void;
  close(): void;
}
async function holdAnswers(matching: RegExp): Promise<Holding> {
  let waiting: (() => void)[] | null = [];
  let cutting = false;
  const server = createServer((req, res) => {
    const forward = () => {
      // Its worker was stopped meanwhile: no one to answer.
      if (res.destroyed) return;
      const sent = (url.protocol === 'https:' ? httpsRequest : httpRequest)({ host: url.hostname, port: url.port, path: req.url, method: req.method, headers: { ...req.headers, host: url.host } }, (answer) => {
        res.writeHead(answer.statusCode ?? 502, answer.headers);
        answer.pipe(res);
      });
      sent.on('error', (error) => (res.headersSent ? res.destroy() : res.writeHead(502).end(String(error))));
      req.pipe(sent);
    };
    if (!waiting || !matching.test(req.url ?? '')) return forward();
    if (cutting) return void res.destroy();
    holding.held += 1;
    waiting.push(forward);
  });
  await new Promise<void>((done, failed) => server.once('error', failed).listen(0, 'localhost', done));
  // The script's own address, whatever `url`'s is (a deployed one's https).
  const at = new URL(url.pathname + url.search, 'http://localhost');
  at.port = String((server.address() as AddressInfo).port);
  at.searchParams.set('silent_start_ms', String(SILENT_MS));
  const holding: Holding = {
    url: at,
    held: 0,
    cut() {
      cutting = true;
    },
    release() {
      cutting = false;
      const all = waiting ?? [];
      waiting = null;
      for (const forward of all) forward();
    },
    close() {
      server.close();
      server.closeAllConnections();
    },
  };
  return holding;
}
/** The silence lowered to this, over an honest step's time on a busy
 *  machine: a step this slow with nothing held would fail a run. */
const SILENT_MS = 3_000;
const SILENT_WORDS = 'DuckDB is taking long to start';
const footerText = async (page: Page) => (await page.locator('footer [role=status]').innerText()).replace(/\s+/g, ' ').trim();
const enginesStarted = async (page: Page) => (await marks(page, ENGINE_START_MARK)).length;

/** The status bar says the start is silent, beside Retry, with nothing
 *  locked, `engines` started, and, given `holding`, a request held. */
async function saidSilent(page: Page, holding: Holding | null, engines: number): Promise<Outcome> {
  const said = await page
    .waitForFunction((words) => document.querySelector('footer [role=status]')?.textContent?.includes(words), SILENT_WORDS, { timeout: TIMEOUT })
    .then(() => true)
    .catch(() => false);
  const retry = await page.locator('footer [data-action=retry]').isVisible();
  const [w, started, locks] = [await workbench(page), await enginesStarted(page), (await marks(page, LOCKED_MARK)).length];
  return {
    what: `start ${engines} goes silent: the status bar says so, with Retry`,
    ok: said && retry && w?.engine === 'loading' && started === engines && locks === 0 && (!holding || holding.held >= engines),
    detail: `"${await footerText(page)}"; ${w?.engine}, ${started} started, ${locks} locks${holding ? `, ${holding.held} held` : ''}`,
  };
}

/** Presses the silent start's Retry: the status bar says DuckDB starts
 *  again, with no Retry, so the line read next is the new start's. */
async function startedOver(page: Page): Promise<Outcome> {
  await page.click('footer [data-action=retry]');
  const starting = await page
    .waitForFunction(() => /Starting DuckDB again/.test(document.querySelector('footer [role=status]')?.textContent ?? ''), null, { timeout: TIMEOUT })
    .then(() => true)
    .catch(() => false);
  const during = await page.locator('footer [data-action=retry]').count();
  return { what: 'Retry: "Starting DuckDB again…", with no Retry', ok: starting && during === 0, detail: `"${await footerText(page)}", ${during} Retry` };
}

/** DuckDB is ready, said by the status bar alone. */
async function readyAlone(page: Page): Promise<Outcome> {
  await waitWorkbench(page, "w.engine === 'ready'");
  await page.waitForFunction(() => /DuckDB ready/.test(document.querySelector('footer [role=status]')?.textContent ?? ''), null, { timeout: TIMEOUT });
  const line = await page.locator('#first [data-first-line]').count();
  const retry = await page.locator('footer [data-action=retry]').count();
  const said = await footerText(page);
  return { what: 'then only "DuckDB ready": no line on the first screen, no Retry', ok: said === 'DuckDB ready' && line === 0 && retry === 0, detail: `"${said}", ${line} lines, ${retry} Retry` };
}

async function silentRun(page: Page, holding?: Holding): Promise<Outcome[]> {
  const outcomes: Outcome[] = [await saidSilent(page, holding!, 1)];
  // wait: fixed, nothing may stop or start by itself in this span
  await page.waitForTimeout(1_500);
  outcomes.push({ what: 'nothing is stopped or started by itself', ok: (await enginesStarted(page)) === 1 && (await footerText(page)).startsWith(SILENT_WORDS), detail: `${await enginesStarted(page)} started` });
  // The first press, the server still holding: one more engine.
  outcomes.push(await startedOver(page));
  outcomes.push(await saidSilent(page, holding!, 2));
  holding!.release();
  // The held answer may land before the press; either way it ends ready.
  outcomes.push(await retry(page, 0));
  outcomes.push(await readyAlone(page));
  // A start stopped before its lock leaves a self-test of its own, which
  // the next stop fails: this engine's replaces it.
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoSelftest?.ok === true, null, { timeout: 10_000 }).catch(() => {});
  outcomes.push(await selftest(page));
  outcomes.push(await openSample(page));
  outcomes.push(await stillUp(page));
  return outcomes;
}

async function heldRun(page: Page, holding?: Holding): Promise<Outcome[]> {
  await page.click('#first [data-action=sample]');
  const outcomes: Outcome[] = [await saidSilent(page, holding!, 1)];
  // The sample is downloaded and waits for DuckDB.
  await waitWorkbench(page, "w.state === 'opening' && /Waiting for the engine/.test(w.status ?? '')");
  outcomes.push(await startedOver(page));
  outcomes.push(await saidSilent(page, holding!, 2));
  const waits = await workbench(page);
  outcomes.push({ what: 'the file chosen still waits', ok: waits?.state === 'opening', detail: `${waits?.state}, ${waits?.status}` });
  await page.click('footer [data-action=retry]');
  holding!.release();
  const open = await waitWorkbench(page, "w.engine === 'ready' && w.state === 'open' && w.rows > 0")
    .then(() => true)
    .catch(() => false);
  expectedErrorsEnd = pageErrors.length;
  const w = await workbench(page);
  outcomes.push({ what: 'and opens by itself once DuckDB is up', ok: open && (await enginesStarted(page)) === 3, detail: `${w?.state}, ${w?.rows} rows, ${await enginesStarted(page)} started` });
  outcomes.push(await stillUp(page));
  return outcomes;
}

async function slowRun(page: Page, holding?: Holding): Promise<Outcome[]> {
  const outcomes: Outcome[] = [await saidSilent(page, holding!, 1)];
  holding!.release();
  outcomes.push(await readyAlone(page));
  outcomes.push({ what: 'the slow answer is taken: no engine but the first', ok: (await enginesStarted(page)) === 1, detail: `${await enginesStarted(page)} started` });
  outcomes.push(await selftest(page));
  outcomes.push(await openSample(page));
  return outcomes;
}

/** Stuck before DuckDB's first answer, its wasm not in the worker's
 *  timeline (a browser may leave a cached one out, or list it at 0 bytes):
 *  the start is said to be silent all the same. The page drops what the
 *  watch says of the wasm, and never sends DuckDB its first call after
 *  opening (both undone by `__stuck` false). */
function unlisted() {
  const at = globalThis as { __stuck?: boolean };
  at.__stuck = true;
  const heard = Object.getOwnPropertyDescriptor(MessagePort.prototype, 'onmessage')!;
  Object.defineProperty(MessagePort.prototype, 'onmessage', {
    ...heard,
    set(this: MessagePort, hear: ((event: MessageEvent) => void) | null) {
      const some = (event: MessageEvent) => {
        const report = event.data as { kind?: string; url?: string } | null;
        if (report?.kind !== 'fetched' || !report.url?.endsWith('.wasm')) hear?.(event);
      };
      heard.set!.call(this, hear && some);
    },
  });
  const send = Worker.prototype.postMessage as (this: Worker, ...args: unknown[]) => void;
  Worker.prototype.postMessage = function (this: Worker, ...args: unknown[]) {
    if (at.__stuck && (args[0] as { type?: string } | null)?.type === 'CONNECT') return;
    send.apply(this, args);
  } as typeof Worker.prototype.postMessage;
}

async function unlistedRun(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [await saidSilent(page, null, 1)];
  await page.evaluate(() => ((globalThis as { __stuck?: boolean }).__stuck = false));
  outcomes.push(await retry(page, 0));
  outcomes.push(await readyAlone(page));
  outcomes.push(await openSample(page));
  return outcomes;
}

/** A file chosen while DuckDB starts, the start silent, and the one Retry
 *  makes failing: the file waits on, and opens at the next Retry. */
async function keptRun(page: Page, holding?: Holding): Promise<Outcome[]> {
  await page.click('#first [data-action=sample]');
  const outcomes: Outcome[] = [await saidSilent(page, holding!, 1)];
  await waitWorkbench(page, "w.state === 'opening' && /Waiting for the engine/.test(w.status ?? '')");
  holding!.cut();
  await page.click('footer [data-action=retry]');
  const failed = await waitWorkbench(page, "w.engine === 'failed'")
    .then(() => true)
    .catch(() => false);
  const w = await workbench(page);
  outcomes.push({ what: "Retry's start fails: the file chosen still waits", ok: failed && w?.state === 'opening', detail: `${w?.engine}, ${w?.state}` });
  holding!.release();
  await page.click('footer [data-action=retry]');
  const open = await waitWorkbench(page, "w.engine === 'ready' && w.state === 'open' && w.rows > 0")
    .then(() => true)
    .catch(() => false);
  expectedErrorsEnd = pageErrors.length;
  const then = await workbench(page);
  outcomes.push({ what: 'and opens by itself at the next Retry', ok: open, detail: `${then?.engine}, ${then?.state}, ${then?.rows} rows` });
  outcomes.push(await stillUp(page));
  return outcomes;
}

/** The engine's words in a browser without wasm exceptions
 *  (`engines/duckdb/web/src/engine.ts`), which the app tells from every
 *  other failed load's (`crate/src/frame.rs`, `unable`). */
const UNABLE = "This browser can't run DuckDB: it has no WebAssembly exception handling";
/** The module DuckDB-Wasm tries wasm exceptions with, no longer valid;
 *  every other is as it was. The engine's own gate takes them away so too
 *  (`engines/duckdb/checks/engine.ts`, `takeExceptions`). */
function withoutExceptions() {
  const g = globalThis as { __checkExceptionsAsked?: number };
  const probe = [0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 3, 2, 1, 0, 10, 8, 1, 6, 0, 6, 64, 25, 11, 11];
  g.__checkExceptionsAsked = 0;
  const validate = WebAssembly.validate.bind(WebAssembly);
  WebAssembly.validate = (source, ...rest) => {
    const bytes = ArrayBuffer.isView(source) ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength) : new Uint8Array(source);
    if (bytes.length !== probe.length || !probe.every((byte, at) => bytes[at] === byte)) return validate(source, ...rest);
    g.__checkExceptionsAsked = (g.__checkExceptionsAsked ?? 0) + 1;
    return false;
  };
}

async function unableRun(page: Page): Promise<Outcome[]> {
  await waitWorkbench(page, "w.engine === 'failed'");
  const line = page.locator('#first [data-first-line]');
  await line.waitFor({ state: 'visible', timeout: TIMEOUT });
  const asked = await page.evaluate(() => (globalThis as { __checkExceptionsAsked?: number }).__checkExceptionsAsked ?? 0);
  const footer = await footerText(page);
  const said = (await line.innerText()).replace(/\s+/g, ' ').trim();
  const retries = await page.locator('[data-action=retry]').count();
  return [
    { what: "the status bar says the engine's words", ok: asked > 0 && footer === UNABLE, detail: `asked ${asked} time(s); "${footer}"` },
    { what: 'the first screen says a newer browser can', ok: said === `${UNABLE}. A newer browser can.`, detail: `"${said}"` },
    { what: 'no Retry is offered', ok: retries === 0, detail: `${retries} Retry` },
  ];
}

/** A run that holds no answer, for the lowered wait alone. */
const NOTHING = /^$/;
const PARQUET = /\/parquet\.duckdb_extension\.wasm/;
const JSON_EXTENSION = /\/json\.duckdb_extension\.wasm/;

const ENGINES_ALL: { name: string; type: BrowserType }[] = [
  { name: 'chromium', type: chromium },
  { name: 'firefox', type: firefox },
  { name: 'webkit', type: webkit },
];

const RUNS: { name: string; run: (page: Page, holding?: Holding) => Promise<Outcome[]>; before?: (context: BrowserContext) => Promise<void>; hold?: RegExp }[] = [
  { name: 'selftest', run: selftestRun },
  { name: 'failed', run: failedLoadRun(ENGINE_CHUNK), before: refuseChunk(ENGINE_CHUNK) },
  { name: 'plugins', run: failedLoadRun(PLUGINS_CHUNK), before: refuseChunk(PLUGINS_CHUNK) },
  { name: 'stopped', run: stoppedRun },
  { name: 'asked', run: askedRun },
  { name: 'loading', run: loadingRun },
  { name: 'silent', run: silentRun, hold: PARQUET },
  { name: 'held', run: heldRun, hold: JSON_EXTENSION },
  { name: 'slow', run: slowRun, hold: PARQUET },
  { name: 'kept', run: keptRun, hold: JSON_EXTENSION },
  { name: 'unlisted', run: unlistedRun, hold: NOTHING, before: async (context) => void (await context.addInitScript(unlisted)) },
  { name: 'unable', run: unableRun, before: async (context) => void (await context.addInitScript(withoutExceptions)) },
];

let failures = 0;
const print = (browser: string, part: string, outcome: Outcome) => {
  if (!outcome.ok) failures += 1;
  console.log(`${browser.padEnd(9)}${part.padEnd(9)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
};

const unknownRuns = runsGiven ? (runs ?? ['(none)']).filter((name) => !RUNS.some((run) => run.name === name)) : [];
if (unknownRuns.length) {
  console.error(`--runs takes ${RUNS.map((run) => run.name).join(', ')}; got ${unknownRuns.join(', ')}`);
  process.exit(2);
}
const ENGINES = ENGINES_ALL.filter(({ name }) => !onlyGiven || only?.includes(name));
const unknown = onlyGiven ? (only ?? ['(none)']).filter((name) => !ENGINES_ALL.some((engine) => engine.name === name)) : [];
if (unknown.length || !ENGINES.length) {
  console.error(`--only takes chromium, firefox, webkit; got ${unknown.join(', ') || 'none'}`);
  process.exit(2);
}

for (const { name, type } of ENGINES) {
  const browser = await type.launch();
  try {
    for (const { name: part, run, before, hold } of RUNS.filter((run) => !runsGiven || runs!.includes(run.name))) {
      pageErrors.length = 0;
      expectedErrorsEnd = 0;
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      const holding = hold && (await holdAnswers(hold));
      try {
        const page = await context.newPage();
        page.on('pageerror', (error) => pageErrors.push(error.message));
        page.on('console', (message) => {
          if (message.type() !== 'error') return;
          const where = message.location().url;
          pageErrors.push(`${message.text()}${where ? ` (${where.split('/').pop()}:${message.location().lineNumber})` : ''}`);
        });
        await context.addInitScript(countWorkerErrors);
        await before?.(context);
        await page.goto((holding?.url ?? url).href);
        for (const outcome of await run(page, holding)) print(name, part, outcome);
        // Before Retry the run broke the engine on purpose; after it, nothing may err.
        const unexpected = pageErrors.filter((error, at) => !(at < expectedErrorsEnd && EXPECTED_ERRORS.test(error)));
        for (const error of unexpected) print(name, part, { what: 'no console error', ok: false, detail: error.split('\n')[0]! });
      } catch (error) {
        print(name, part, { what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n')[0]! : String(error) });
      } finally {
        await context.close();
        holding?.close();
      }
    }
  } finally {
    await browser.close();
  }
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
