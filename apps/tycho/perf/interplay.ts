// Builds under every interplay: every way a build starts and stops, at
// random and in the owner's steps, checked from DuckDB's side. By hand, in
// Chromium, on `data/drop/asteroids-x3.parquet` (`just tycho drop-files
// x3.parquet x6.csv`; the `csv` scenario reads the ~1 GB CSV and the CSV
// fixture, the `replace` scenario `data/gcat.parquet`). Each scenario runs
// in a fresh page, so a fresh engine.
//
// The invariants (PLAN.md, "Builds under every interplay"), read through a
// run (I1, I2, I7) and once it settles (the rest):
// I1. No `CREATE` in `tycho_view` sent before the one before it answered
//     (the build log: an init script wrapping `__tychoBridge`).
// I2. Every `CREATE` in flight has a task listed running or stopping, a
//     canceled one until DuckDB answers its cancel; each parked view's
//     sort listed while it builds or waits.
// I3. Every table in `tycho_view` is one a view names, every one named is
//     there, and each view of rows with a sort names its copy.
// I4. Every table stored compressed (each segment `persistent`, read
//     before any checkpoint but the app's), at each reading once its view
//     has no task, and `CHECKPOINT tycho_view` runs; on ×3, the in-memory
//     tables no more than the views' tables (a copy 160 MiB, another 16).
// I5. No refusal but an admission's own, in Tycho's words: none in DuckDB's
//     words in a notice or the log, no page or console error, and DuckDB's
//     counted memory never past the peak's line (polled every 250 ms).
// I6. Every copy and index has a size, said once.
// I7. A view's rows kept while a sort's copy or a filter's index builds:
//     from the ask to its landing or its stop, every frame of the shown
//     view drawn whole (`?cells`), where nothing else moved it.
// I8. Close all, and All rows cleared, leave `tycho_view` empty and the
//     counted memory within 32 MiB of where the file opened.
//
// The scenarios (`--only a,b`; all by default):
// - burst: a grouping started with a sort, then with a filter, each pair
//   one running and one waiting; then All rows and five views each sorted
//   in a row, and each sorted again four times while the others build.
// - chips: a sort typed, the sort chip's other direction, a sort asked
//   while another view's copy builds, and one waiting on its own filter's
//   index, each stopped by its × mid-build, the sort on screen given back;
//   then that filter stopped from its row in the filters' list; then two
//   sorts landed, `undo`, and the chip's × while the first's copy builds
//   again: the rows keep their sort, one step says the going back
//   stopped, the first sort's step as it was.
// - filters: a filter added while another's index builds, the first's ×
//   and then the second's, on the shown view, then again while another
//   view's copy builds (so both wait); the first's takes that filter and
//   its step alone, the second's step kept (read in the log); then the
//   second's Stop first, the first's step counted once its index is in,
//   and again with a `hide` typed between the two (the `hide` current
//   again, the first's own step counted all the same, no step saying a
//   going back stopped);
//   then a filter added and the landed one cleared while its index waits,
//   and its Stop: no filter left, the clear's step answered, on a view
//   unsorted, sorted, and sorted with the clear first (the step stopped
//   the current one); then two filters landed, `undo`, a third typed and
//   stopped from its row, and the index `undo` asked, asked again, stopped
//   from the list: the rows on screen stay, a step says the going back
//   stopped, the first's step keeps its count; each copy the filters wait
//   behind read building.
// - stops: Stop from the top bar's list on each kind waiting (a sort, a
//   filter's index, a grouping, `duplicates`, "Show all rows") behind a
//   running sort, then the running sort, then each kind but the sort
//   running alone (said and skipped where it ends before its Stop shows);
//   then a parked view's rows waiting for their sort's copy, stopped while
//   another is shown: shown again, its filter and no sort, nothing built;
//   then a parked view's index that `undo` alone asked, a step taken after
//   it, stopped the same way: the rows on screen stay, a step says so, the
//   later step counted over them, and shown again nothing is built.
// - refusals: under a peak's line lowered so a sort's copy of every row
//   fits alone and not beside another view's, the two steps a refusal adds
//   to the log, read on the page: `undo` whose copy is refused ("Couldn't
//   go back to …: …. The rows stayed as they were"), `undo` from it going
//   to the entry before; and a filter cleared under a sort whose copy of
//   every row is refused ("Couldn't keep the sort by …: …. The rows are
//   unsorted"), `undo` from it asking the rows before the clear; then the
//   invariants read once a run settles, I5's line the lowered one. (A
//   view's opening whose sort can't be kept isn't reached: a duplicate
//   reads its original's copy. The log's native test reads it.)
// - closes: a view closed while its sort builds, while it waits, and while
//   its shared copy builds for a duplicate; a sorted view's duplicate
//   parked while its own index builds, holding it with no copy, then shown:
//   its rows land with their copy; Close all with builds running and
//   waiting.
// - order: a sort running and two waiting, each another view's: the shown
//   view's copy is built before the one asked first; the same with the view
//   asked first shown again before the turn; and with the shown view
//   reading a copy whose task is a parked view's.
// - replace: another file opened from the bar while a sort builds and two
//   builds wait: nothing of the first file sent after, nothing left of it.
// - csv: the CSV fixture replaced while it loads; then the ~1 GB CSV, a
//   sort, a filter, a grouping, a new view, and an arrow asked while it
//   loads, each refused in Tycho's words with nothing sent; then the same
//   asked once it's in, together.
//
// `--random [seed]` (`--rounds n`, 40; `--pace ms`, 2500) is the owner's
// session instead: All rows and five views, then turns at random of a view
// shown and sorted (typed, by a header's arrow, or by its chip's other
// direction), filtered, cleared, jumped in, grouped, `duplicates`, "Show
// all rows", a chip's × or a task's Stop pressed, or duplicated with
// another closed; every table a view names read compressed after each
// turn, and I7 read on each sort asked on the shown view.
//
// Every step not taken (a build that ended before its press) is said as
// it's skipped and listed again at its scenario's end, since a pass is
// evidence only of the steps taken. `--no-skip` fails a skip of a step
// that is a fault's reproduction (the filters' Stops in `filters`, the
// parked view's Stop in `stops`, a filter's row's Stop in `chips`, and a
// filter's index stopped running alone in `stops`).
//
// Usage: node apps/tycho/perf/interplay.ts [url] [--only scenarios] [--random [seed] [--rounds n] [--pace ms]] [--no-skip]

import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Browser, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import {
  HOLD_MS,
  LIST,
  LOADING,
  LONG,
  PEAK_LINE_MIB,
  TIMEOUT,
  type Check,
  type CheckGlobal,
  type Skip,
  type Task,
  arrows,
  buildLog,
  builtViews,
  checkHeld,
  landHeld,
  checkListed,
  checkOneAtATime,
  checkSizes,
  checkWords,
  closeAll,
  closeView,
  command,
  counted,
  createsSince,
  idle,
  logBuilds,
  makeCheck,
  openBar,
  namedLoose,
  newView,
  notice,
  notices,
  openTables,
  pageNow,
  printBuilds,
  read,
  rng,
  sampleTasks,
  settle,
  show,
  stopTask,
  tasks,
  views,
  watchMemory,
} from './duckdb-side.ts';
import { panel } from './panels.ts';

const DATA = join(import.meta.dirname, '../data');
const X3 = join(DATA, 'drop/asteroids-x3.parquet');
const CSV = join(DATA, 'drop/asteroids-x6.csv');
const SMALL_CSV = join(DATA, 'fixtures/asteroids.csv');
const OTHER = join(DATA, 'gcat.parquet');

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
url.searchParams.set('cells', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(name);
  return at < 0 ? undefined : process.argv[at + 1];
};
const random = process.argv.includes('--random');
const seed = random ? Number(flag('--random')) || 1 : 1;
const rounds = Number(flag('--rounds') ?? 40);
const pace = Number(flag('--pace') ?? 2500);
const noSkip = process.argv.includes('--no-skip');
const SCENARIOS = ['burst', 'chips', 'filters', 'stops', 'refusals', 'closes', 'order', 'replace', 'csv'] as const;
type Scenario = (typeof SCENARIOS)[number];
const only = (flag('--only')?.split(',').filter(Boolean) ?? [...SCENARIOS]) as Scenario[];
const unknown = only.filter((name) => !SCENARIOS.includes(name));
if (unknown.length) {
  console.error(`--only takes ${SCENARIOS.join(', ')}; got ${unknown.join(', ')}`);
  process.exit(2);
}

/** A turn of the random session that takes this long hung the page: a
 *  minute, or more where `--pace` makes its own waits longer. */
const TURN_LIMIT_MS = Math.max(60_000, 2 * pace + 30_000);

/** Where a page that stopped answering is stuck: its main thread paused
 *  through the debugger (an interrupt, so it lands inside a busy loop), the
 *  top of its stack by function name (the debug wasm's are Rust's). */
async function stuckStack(page: Page): Promise<string> {
  const read = async () => {
    const cdp = await page.context().newCDPSession(page);
    const paused = new Promise<{ callFrames: { functionName: string; url: string; location: { lineNumber: number } }[] }>((done) => cdp.once('Debugger.paused', done));
    await cdp.send('Debugger.enable');
    await cdp.send('Debugger.pause');
    const { callFrames } = await paused;
    const frames = callFrames.slice(0, 40).map((frame) => `      ${frame.functionName || '(anonymous)'} ${basename(frame.url)}:${frame.location.lineNumber}`);
    await cdp.send('Debugger.resume').catch(() => {});
    return `    stuck at:\n${frames.join('\n')}`;
  };
  // wait: deadline
  return Promise.race([read(), new Promise<string>((done) => setTimeout(() => done('    stuck at: the debugger never paused it'), 20_000))]).catch((error: unknown) => `    stuck at: ${String(error)}`);
}

/** Where DuckDB's worker is (its `blob:` one): paused through the debugger
 *  `times` times a second apart, each pause's top frames, so a slice that
 *  never returns shows the function it loops in. Playwright's sessions
 *  don't route a child target's messages, so the worker is reached through
 *  `Target.sendMessageToTarget`. */
async function workerStacks(page: Page, times = 3): Promise<string> {
  const lines: string[] = [];
  let detach = async () => {};
  // Set once the read is given up, so its loop pauses the worker no more.
  let stopped = false;
  const read = async () => {
    const cdp = await page.context().newCDPSession(page);
    const { targetInfos } = (await cdp.send('Target.getTargets')) as { targetInfos: { targetId: string; type: string; url: string }[] };
    const worker = targetInfos.find((target) => target.type === 'worker' && target.url.startsWith('blob:'));
    if (!worker) {
      lines.push('    the worker: none found');
      return;
    }
    const { sessionId } = (await cdp.send('Target.attachToTarget', { targetId: worker.targetId, flatten: false })) as { sessionId: string };
    let next = 1;
    const waiting = new Map<number, (result: unknown) => void>();
    const events: ((method: string, params: unknown) => void)[] = [];
    cdp.on('Target.receivedMessageFromTarget', (event: { sessionId: string; message: string }) => {
      if (event.sessionId !== sessionId) return;
      const message = JSON.parse(event.message) as { id?: number; result?: unknown; method?: string; params?: unknown };
      if (message.id !== undefined) waiting.get(message.id)?.(message.result);
      else if (message.method) for (const listen of events) listen(message.method, message.params);
    });
    // Each message given 5 s: a reply that never comes ends the read, not the run.
    const send = (method: string, params: object = {}) =>
      Promise.race([
        new Promise<unknown>((done) => {
          const id = next++;
          waiting.set(id, done);
          void cdp.send('Target.sendMessageToTarget', { sessionId, message: JSON.stringify({ id, method, params }) }).catch(() => done(null));
        }),
        // wait: deadline
        new Promise<null>((done) => setTimeout(() => done(null), 5_000)),
      ]);
    // Whatever happens, the worker is left running and the debugger gone.
    detach = async () => {
      await send('Debugger.resume');
      await send('Debugger.disable');
      await cdp.send('Target.detachFromTarget', { sessionId }).catch(() => {});
      await cdp.detach().catch(() => {});
    };
    // Given up before it attached: detached at once.
    if (stopped) return void (await detach());
    type Frame = { functionName: string; url: string; location: { lineNumber: number; columnNumber?: number } };
    await send('Debugger.enable');
    for (let time = 0; time < times && !stopped; time++) {
      const paused = new Promise<Frame[]>((done) => events.push((method, params) => method === 'Debugger.paused' && done((params as { callFrames: Frame[] }).callFrames)));
      void send('Debugger.pause');
      // wait: deadline
      const frames = await Promise.race([paused, new Promise<null>((done) => setTimeout(() => done(null), 5_000))]);
      lines.push(`    the worker, pause ${time + 1}:`);
      if (!frames) lines.push('      never paused');
      else for (const frame of frames.slice(0, 30)) lines.push(`      ${frame.functionName || '(anonymous)'} ${basename(frame.url).slice(0, 40)}:${frame.location.lineNumber}:${frame.location.columnNumber ?? 0}`);
      await send('Debugger.resume');
      // wait: fixed, a gap between stack samples
      await new Promise((done) => setTimeout(done, 1000));
    }
  };
  try {
    // wait: deadline
    await Promise.race([read(), new Promise<void>((done) => setTimeout(() => (lines.push('    the worker: its stack stopped coming'), done()), 40_000))]);
  } catch (error) {
    lines.push(`    the worker: ${String(error)}`);
  } finally {
    stopped = true;
    await detach().catch(() => {});
  }
  return lines.join('\n');
}

/** One scenario's page, and what its verdict reads. */
interface Run {
  page: Page;
  check: Check;
  /** A step not taken, kept for the verdict (`--no-skip` fails a fault's). */
  skip: Skip;
  errors: string[];
  columns: string[];
  /** DuckDB's counted memory (MiB) once the file opened and settled. */
  base: number;
  /** Stops the memory's polling: its highest and when. */
  watched: () => Promise<{ most: number; at: number; readings: number; pageAt: number }>;
  /** The polling's highest before the file was replaced. */
  earlier: { most: number; at: number; readings: number; pageAt: number };
  /** Tables seen stored uncompressed at a reading during the run. */
  loose: string[];
}

/** Each frame's drawn cells (`?cells`: the frame sets `__tychoCells`), with
 *  when it drew them, into `__samples` (an init script). */
function sampleCells(): void {
  const g = globalThis as unknown as { __samples: [number, number][] };
  g.__samples = [];
  let cells: unknown[] | undefined;
  Object.defineProperty(globalThis, '__tychoCells', {
    configurable: true,
    get: () => cells,
    set: (value: unknown[]) => {
      cells = value;
      g.__samples.push([performance.now(), value?.length ?? 0]);
      if (g.__samples.length > 400_000) g.__samples.splice(0, 200_000);
    },
  });
}

/** Until the page rests (no frame drawn for 300 ms): a frame drawn short
 *  while pages load is followed by more as they land, so the last frame at
 *  rest is the viewport whole, whatever a panel or a view did to it. Its
 *  cells, as the frame wrote them (`__tychoCells` read later can hold more
 *  than the frame drew); 0 if the page doesn't rest within `timeout`. */
async function filled(page: Page, timeout = 5000): Promise<number> {
  const rested = await page
    .waitForFunction(
      () => {
        const last = (globalThis as unknown as { __samples: [number, number][] }).__samples.at(-1);
        return !!last && last[1] > 0 && performance.now() - last[0] > 300;
      },
      null,
      { timeout, polling: 50 },
    )
    .then(
      () => true,
      () => false,
    );
  if (!rested) return 0;
  return page.evaluate(() => (globalThis as unknown as { __samples: [number, number][] }).__samples.at(-1)![1]);
}
/** Until a frame is drawn after the table's canvas has kept one width for
 *  300 ms (a panel opened or closed moves it): the mouse moved over the
 *  table if GPUI draws none of its own within a second. */
async function drawnAtSize(page: Page): Promise<void> {
  const width = () => page.evaluate(() => document.querySelector('#table-slot canvas')?.clientWidth ?? 0);
  for (let tries = 0, last = -1; tries < 20; tries++) {
    const now = await width();
    if (now === last) break;
    last = now;
    // wait: poll
    await page.waitForTimeout(300);
  }
  const since = await pageNow(page);
  const drawn = () => page.waitForFunction((since) => (globalThis as unknown as { __samples: [number, number][] }).__samples.some(([t]) => t > since), since, { timeout: 1000 }).then(() => true, () => false);
  if (await drawn()) return;
  const box = await page.locator('#table-slot canvas').first().boundingBox();
  if (box) await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  if (!(await drawn())) console.log('  no frame drawn at the table\'s width after its panel moved: its cells read from the last');
}
/** I7: every frame drawn between `from` and `to` (the page's clock) whole. */
async function kept(run: Run, what: string, full: number, from: number, to?: number): Promise<void> {
  const drawn = await run.page.evaluate(
    ({ from, to }) => {
      const samples = (globalThis as unknown as { __samples: [number, number][] }).__samples.filter(([t]) => t > from && t <= to);
      const fewest = Math.min(...samples.map(([, n]) => n));
      return { frames: samples.length, fewest, at: Math.round((samples.find(([, n]) => n === fewest)?.[0] ?? from) - from) };
    },
    { from, to: to ?? Number.MAX_VALUE },
  );
  if (!full) {
    const tail = await run.page.evaluate(() => (globalThis as unknown as { __samples: [number, number][] }).__samples.slice(-6).map(([t, n]) => `${n}@${Math.round(t)}`).join(' '));
    run.skip(`I7 ${what}`, `the viewport wasn't drawn whole before the ask (last frames: ${tail})`);
    return;
  }
  run.check(`I7 ${what}: the rows kept while it built`, drawn.frames > 0 && drawn.fewest >= full * 0.9, `${drawn.fewest} of ${full} cells (at ${drawn.at} ms), ${drawn.frames} frames`);
}
const marksSince = (page: Page, name: string, from: number) =>
  page.evaluate(({ name, from }) => performance.getEntriesByName(name).filter((e) => e.startTime > from).map((e) => e.startTime), { name, from });
const viewSort = (page: Page) =>
  page.evaluate(() => {
    const sort = (globalThis as CheckGlobal).__tychoView?.sort;
    return sort ? `${sort.column} ${sort.direction ?? ''}`.trim() : 'none';
  });
const filterCount = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.filters?.length ?? 0);
const shownId = async (page: Page) => (await views(page)).find((view) => view.current)!.id;
/** Until `test` holds, or `timeout`: whether it did. */
async function until(page: Page, test: () => Promise<boolean>, timeout = TIMEOUT): Promise<boolean> {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    if (await test()) return true;
    // wait: poll
    await page.waitForTimeout(100);
  }
  return false;
}
/** Whether the sort's chip waits (its × is "Stop the sort"). */
const sortWaits = (page: Page) => page.$('#toolbar [aria-label="Stop the sort"]').then((el) => !!el);
/** The filters' list opened from the toolbar, its row's Stop pressed for
 *  the filter on `column`: false if no row of it says Stop, `'removed'` if
 *  its index landed between finding the row and the click, which then
 *  pressed the same button saying "Remove the filter: …" (read in the log,
 *  open: the click's `clear filter`). */
async function stopFilterRow(page: Page, column: string, pressed?: (at: number) => void): Promise<boolean | 'removed'> {
  const clears = () => page.$$eval('#log li[data-entry] [data-command]', (commands, line) => commands.filter((command) => command.textContent === line).length, `clear filter ${column}`);
  const before = await clears();
  await page.click('#toolbar [data-tool=filter]');
  await page.waitForSelector('[data-menu]', { timeout: TIMEOUT });
  const stop = page.locator(`[data-menu] [aria-label^="Stop the filter: ${column} "]`);
  if ((await stop.count()) !== 1) {
    await page.keyboard.press('Escape');
    return false;
  }
  await stop.click();
  pressed?.(await pageNow(page));
  // wait: to convert (the menu closed, the filter row gone)
  await page.waitForTimeout(300);
  if (await page.$('[data-menu]')) await page.keyboard.press('Escape');
  return (await clears()) > before ? 'removed' : true;
}
/** The sort's chip's editor: its other direction chosen. */
async function otherDirection(page: Page): Promise<void> {
  await page.click('#toolbar [data-tool=sort]');
  await page.locator('[data-menu] [role=radio][aria-checked=false]').first().click();
  await page.keyboard.press('Escape');
}
/** Another file from the command bar's pick. */
async function pick(page: Page, file: string): Promise<void> {
  await openBar(page, 'the pick');
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#command-bar [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
}
/** The task of `kind` for view `view`, once listed (`timeout`). */
async function taskOf(page: Page, kind: Task['kind'], view?: number, timeout = 5000): Promise<Task | null> {
  let found: Task | null = null;
  await until(
    page,
    async () => {
      found = (await tasks(page)).find((task) => task.kind === kind && (view === undefined || task.view === view)) ?? null;
      return !!found;
    },
    timeout,
  );
  return found;
}
const loading = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest === 'loading');

async function open(browser: Browser, check: Check, skip: Skip, file: string, wait = true, params: Record<string, string> = {}): Promise<Run> {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  await page.addInitScript(logBuilds);
  await page.addInitScript(sampleTasks);
  await page.addInitScript(sampleCells);
  const at = new URL(url.href);
  for (const [key, value] of Object.entries(params)) at.searchParams.set(key, value);
  await page.goto(at.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  if (!(await page.$(LIST))) await page.click('header [data-action=columns]');
  await page.waitForSelector(LIST, { timeout: TIMEOUT });
  const run: Run = { page, check, skip, errors, columns: [], base: 0, watched: async () => ({ most: 0, at: 0, readings: 0, pageAt: 0 }), earlier: { most: 0, at: 0, readings: 0, pageAt: 0 }, loose: [] };
  if (wait) await opened(run);
  return run;
}
/** The file's columns and its memory at rest, and the memory's polling
 *  started: once it's open and nothing builds. */
async function opened(run: Run): Promise<void> {
  await run.page.waitForFunction(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG, polling: 500 });
  await idle(run.page);
  run.columns = await run.page.evaluate(() => (globalThis as CheckGlobal).__tychoView!.columns.map((column) => column.name));
  const before = await run.watched();
  // Every reading counts; the highest is whichever file's was.
  const readings = before.readings + run.earlier.readings;
  run.earlier = before.most >= run.earlier.most ? { ...before, readings } : { ...run.earlier, readings };
  run.base = await counted(run.page);
  run.watched = watchMemory(run.page);
}

/** The invariants read once a run settles, then Close all and I8. */
/** `parked`: I2's parked sorts required, said and skipped where none was
 *  seen, or not read. `least`: the builds a run must have queued for I1 to
 *  compare. `line`: the peak's line the run's builds were admitted under
 *  (MiB), a lowered one where `?peak_line_mib=` set it. */
async function verdict(run: Run, parked: boolean | 'if-seen' = false, least = 1, line = PEAK_LINE_MIB): Promise<void> {
  const { page, check } = run;
  await settle(page);
  const refusals = await landHeld(page);
  await checkOneAtATime(page, check, least);
  await checkListed(page, check, parked, run.skip);
  await checkHeld(page, check, refusals);
  check('I4 every table a view named was compressed at each reading', run.loose.length === 0, run.loose.slice(0, 4).join('; '));
  await checkSizes(page, check);
  const now = await run.watched();
  const peak = now.most >= run.earlier.most ? { ...now, readings: now.readings + run.earlier.readings } : { ...run.earlier, readings: now.readings + run.earlier.readings };
  check(`I5 DuckDB's counted memory never passed the peak's line (${line} MiB)`, peak.readings > 0 && peak.most <= line, `at most ${peak.most} MiB, at ${peak.at.toFixed(1)} s, over ${peak.readings} readings`);
  if (peak.most > line) {
    // What ran then: each build in flight at the highest, or ended within
    // two seconds before it, with the statement's start.
    for (const call of (await buildLog(page)).filter((call) => call.what.startsWith('CREATE') && call.at <= peak.pageAt && (call.done ?? Infinity) >= peak.pageAt - 2000)) {
      console.log(`    ${(call.at / 1000).toFixed(2)} s  ${call.what}${call.done ? ` → ${call.outcome} at ${(call.done / 1000).toFixed(2)} s` : ' (no answer yet)'} · the highest at ${(peak.pageAt / 1000).toFixed(2)} s\n      ${(call.sql ?? '').replace(/\s+/g, ' ')}`);
    }
  }
  await checkWords(page, check, run.errors);
  // I8: every view closed, All rows cleared.
  await closeAll(page);
  await show(page, 0);
  await command(page, 'clear all');
  await settle(page);
  const left = await openTables(page);
  const memory = await counted(page);
  check('I8 Close all and All rows cleared leave tycho_view empty', left.length === 0, left.join(', ') || 'no table');
  check('I8 the counted memory back within 32 MiB of the open', memory - run.base <= 32, `${memory} MiB, ${run.base} at the open`);
}

/** Ask by `ask`, then press the sort chip's × while it waits: the sort on
 *  screen (`back`) given back, the table never taking it, the rows kept. */
async function stopSort(run: Run, what: string, ask: () => Promise<void>): Promise<void> {
  const { page, check } = run;
  const full = await filled(page);
  const back = await viewSort(page);
  const from = await pageNow(page);
  await ask();
  const waiting = await until(page, () => sortWaits(page), 3000);
  // wait: to convert (the sort's task still waiting past its hold)
  await page.waitForTimeout(1200);
  if (!waiting || !(await sortWaits(page))) {
    const sorted = (await marksSince(page, 'tycho:sorted', from)).map((t) => Math.round(t - from));
    const chip = await page.evaluate(() => document.querySelector('#toolbar [data-tool=sort]')?.getAttribute('aria-label') ?? '');
    run.skip(what, `its sort ${waiting ? 'landed before its ×' : 'never waited'} (view ${await viewSort(page)}, was ${back}; chip "${chip}"; tycho:sorted at ${sorted.join(', ') || 'none'} ms; tasks ${(await tasks(page)).map((task) => task.label).join('; ') || 'none'})`);
    await settle(page);
    return;
  }
  await page.click('#toolbar [aria-label="Stop the sort"]');
  const stopped = await pageNow(page);
  await until(page, async () => !(await sortWaits(page)), TIMEOUT);
  const sort = await viewSort(page);
  check(`${what}: × gives back the sort on screen`, sort === back, `sort ${sort}, was ${back}`);
  await kept(run, what, full, from, stopped);
  const taken = (await marksSince(page, 'tycho:sorted', from)).length;
  check(`${what}: the table never took it`, taken === 0, `${taken} tycho:sorted marks`);
}

async function burstScenario(run: Run): Promise<void> {
  const { page, check, columns } = run;
  const next = rng(seed);
  const pickOne = <T,>(list: T[]): T => list[Math.floor(next() * list.length)]!;
  const pair = async (what: string, kinds: Task['kind'][], first: string, second: string) => {
    const count = (await views(page)).length;
    await command(page, first);
    // A sort is held before it's queued: the second asked once it's listed.
    // wait: to convert (the sort listed in the tasks)
    if (first.startsWith('sort')) await page.waitForTimeout(HOLD_MS + 300);
    await command(page, second);
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count + 1, { timeout: TIMEOUT });
    const all = await tasks(page);
    const both = all.filter((task) => kinds.includes(task.kind));
    const words = all.map((task) => `${task.label}${task.running ? ' (running)' : ' (waiting)'}`).join('; ');
    if (both.length < 2) run.skip(what, `only ${words || 'nothing'} was queued when the second was asked`);
    else check(what, both.filter((task) => task.running).length === 1, words);
    await idle(page);
    await command(page, 'undo');
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count, { timeout: TIMEOUT });
  };
  await pair('a grouping and a sort started together: one running, one waiting', ['sort', 'group'], 'sort spkid', 'group class count');
  await pair("a filter's index and a grouping started together: one running, one waiting", ['filter', 'group'], 'filter H > 15', 'group class count');
  await command(page, 'clear all');
  await idle(page);
  for (let n = 1; n <= 5; n++) await newView(page, next() < 0.5 ? 'duplicate' : 'all rows');
  const list = await views(page);
  for (const view of list) {
    await show(page, view.id);
    await command(page, `sort ${pickOne(columns)}`);
  }
  for (const view of list) {
    await show(page, view.id);
    for (let n = 0; n < 4; n++) {
      const line = `sort ${pickOne(columns)}${next() < 0.5 ? ' desc' : ''}`;
      await command(page, line);
      // wait: fixed, a random gap in the fuzz
      await page.waitForTimeout(Math.floor(next() * pace));
      const loose = await namedLoose(page);
      run.loose.push(...loose);
      const said = await notice(page);
      console.log(`  ${view.name}: ${line} · ${await counted(page)} MiB counted, ${(await openTables(page)).length} table(s)${loose.length ? ` · not compressed: ${loose.join(', ')}` : ''}${said ? ` · notice: ${said.slice(0, 100)}` : ''}`);
    }
  }
  await settle(page);
  await printBuilds(page);
  await verdict(run, true, 2);
}

async function chipsScenario(run: Run): Promise<void> {
  const { page, check } = run;
  // On the shown view, nothing before it.
  await stopSort(run, 'sort H desc typed', () => command(page, 'sort H desc'));
  const entry = await page.evaluate(() => document.querySelector('#log li[data-entry]:last-of-type')?.textContent ?? '');
  console.log(`  the log's last entry: ${entry.slice(0, 120) || '(the log is closed)'}`);
  // The chip's other direction, over a sort landed.
  const from = await pageNow(page);
  // A bare sort takes the column's first direction: a number's is desc.
  await command(page, 'sort H asc');
  await until(page, async () => (await marksSince(page, 'tycho:sorted', from)).length > 0, LONG);
  await idle(page);
  await stopSort(run, "the sort chip's other direction", () => otherDirection(page));
  // Asked while another view's copy builds: it waits its turn.
  const other = await newView(page, 'all rows');
  await command(page, 'sort spkid');
  const running = await taskOf(page, 'sort', other.id, 5000);
  check("another view's copy builds", !!running, running ? `${running.label}${running.running ? ' (running)' : ' (waiting)'}` : 'no task');
  await show(page, 0);
  const asked = await pageNow(page);
  await stopSort(run, "a sort waiting on another view's copy", async () => {
    // The other direction of the sort on screen: never a sort it already has.
    await command(page, (await viewSort(page)) === 'H desc' ? 'sort H asc' : 'sort H desc');
  });
  const sent = (await createsSince(page, asked)).filter((table) => /^f\d+_v/.test(table));
  check("the waiting sort sent nothing of All rows'", sent.length === 0, sent.join(', '));
  await settle(page);
  // Waiting on its own filter's index: the sort's × keeps the filter, the
  // filter's Stop gives back none.
  await newView(page, 'all rows');
  const full = await filled(page);
  const start = await pageNow(page);
  // A text filter: a number's index is in before the sort is typed, and
  // lands by itself.
  await command(page, 'filter pdes contains 1');
  await command(page, 'sort spkid desc');
  const sortAsked = await pageNow(page);
  // wait: to convert (the sort waiting on its filter's index)
  await page.waitForTimeout(800);
  let stoppedAt = await pageNow(page);
  if (await sortWaits(page)) {
    stoppedAt = await pageNow(page);
    await page.click('#toolbar [aria-label="Stop the sort"]');
    await until(page, async () => !(await sortWaits(page)), TIMEOUT);
    const [sort, filters] = [await viewSort(page), await filterCount(page)];
    check("a sort waiting on its filter's index: × keeps the filter", sort === 'none' && filters === 1, `sort ${sort}, ${filters} filter(s)`);
  } else run.skip("a sort waiting on its filter's index", 'it landed before its ×');
  // Then a filter's row's Stop, over the one landed: a text filter, which
  // reads long enough to be stopped. A skip of it fails under `--no-skip`.
  await settle(page);
  const landedFilters = await filterColumns(page);
  await command(page, 'filter full_name contains a');
  // wait: to convert (the filter's row listed with its Stop)
  await page.waitForTimeout(400);
  const stoppedFilter = await stopFilterRow(page, 'full_name');
  if (stoppedFilter === true) {
    await until(page, async () => (await filterColumns(page)) === landedFilters, TIMEOUT);
    check("a filter's row's Stop gives back the filters on screen", (await filterColumns(page)) === landedFilters, `filters ${(await filterColumns(page)) || 'none'}, were ${landedFilters || 'none'}`);
  } else run.skip("a filter's row's Stop", `its index was in before it${stoppedFilter === 'removed' ? ', the click removing it' : ''}`, true);
  // To the sort's ×: the filter may land after it, its first page drawn short.
  // An index in before the sort was asked landed alone, its first page
  // drawn short by design: nothing waited on it.
  const index = (await buildLog(page)).find((call) => call.at >= start && call.what.startsWith('CREATE'));
  if (index?.done && index.done < sortAsked) run.skip('I7 a filter and the sort waiting on it', 'the index was in before the sort was asked');
  else await kept(run, 'a filter and the sort waiting on it', full, start, stoppedAt);
  // A sort's Stop over `undo`'s build: two sorts landed, `undo` (the
  // first's copy, dropped when the second landed, asked again), and the
  // chip's × while it builds. The build is the going back's, not the first
  // sort's own step's: the rows keep the second sort, one step says the
  // going back stopped, and the first's step, landed long before, is as it
  // was. Columns no other view here sorts by, so each copy is built.
  const undone = "a sort's Stop over `undo`'s build";
  await settle(page);
  await newView(page, 'all rows');
  await panel(page, 'log', true);
  await page.waitForSelector('#log li[data-entry]', { timeout: TIMEOUT });
  await command(page, 'sort diameter desc');
  await settle(page);
  await command(page, 'sort full_name asc');
  await settle(page);
  const [second, landed] = [await viewSort(page), await replyOf(page, 'sort diameter desc')];
  const saidBack = () => page.$$eval('#log li[data-entry]', (items) => items.filter((item) => (item.textContent ?? '').includes('Stopped going back')).length);
  const backBefore = await saidBack();
  await command(page, 'undo');
  const waits = await until(page, () => sortWaits(page), 3000);
  // wait: to convert (the sort's task still waiting past its hold)
  await page.waitForTimeout(600);
  if (!waits || !(await sortWaits(page))) run.skip(undone, `the first sort's copy, asked again, ${waits ? 'landed before its ×' : 'never waited'}`, true);
  else {
    await page.click('#toolbar [aria-label="Stop the sort"]');
    await until(page, async () => !(await sortWaits(page)), TIMEOUT);
    // wait: to convert (the first sort's step and the going-back step written)
    await page.waitForTimeout(500);
    const [sort, first, back] = [await viewSort(page), await replyOf(page, 'sort diameter desc'), (await saidBack()) - backBefore];
    check(`${undone}: the rows keep their sort, a step says the going back stopped, the first sort's step as it was`, sort === second && first === landed && back === 1, `sort ${sort}, was ${second}; the first sort's step ${JSON.stringify(first)}, was ${JSON.stringify(landed)}; ${back} step(s) saying the going back stopped`);
  }
  await verdict(run);
}

/** The reply drawn on the log's newest entry for `line`, its command. */
const replyOf = (page: Page, line: string) =>
  page.$$eval(
    '#log li[data-entry]',
    (items, line) =>
      items
        .filter((item) => item.querySelector('[data-command]')?.textContent === line)
        .map((item) => item.children[1]?.textContent ?? '')
        .at(-1) ?? null,
    line,
  );
const filterColumns = (page: Page) => page.evaluate(() => (((globalThis as CheckGlobal).__tychoView?.filters ?? []) as { column: string }[]).map((filter) => filter.column).join(', '));
const STOPPED = 'Stopped before it was built';

async function filtersScenario(run: Run): Promise<void> {
  const { page, check } = run;
  // The copy the filters wait behind: a setup that queued nothing would
  // read as a race (each Stop skipped, its index in first).
  const behind = async (what: string, view: number) => {
    const task = await taskOf(page, 'sort', view, 5000);
    // Not listed in 5 s is a slow machine's or a copy built between two
    // readings as well as a setup that queued nothing: said, a skip that
    // `--no-skip` fails, not a failure of its own.
    if (task) check(`${what}: another view's copy builds`, true, `${task.label}${task.running ? ' (running)' : ' (waiting)'}`);
    else run.skip(`${what}: another view's copy builds`, 'no sort listed for it in 5 s', true);
  };
  // The log open before any frame is read, so its panel moves no viewport
  // mid-check: each step's reply is read there.
  await panel(page, 'log', true);
  await page.waitForSelector('#log li[data-entry]', { timeout: TIMEOUT });
  // The panel narrows the table, but GPUI may draw nothing at its new
  // width until something moves it: a frame drawn after the canvas has
  // settled, so the viewport's cells are read at that width.
  await drawnAtSize(page);
  const twoFilters = async (what: string) => {
    const full = await filled(page);
    const from = await pageNow(page);
    await command(page, 'filter H > 15');
    await command(page, 'filter class = MBA');
    // Pressed at once: the row says Stop as soon as its filter waits, and
    // on the shown view, with nothing else building, the shared index of
    // both lands in about a second.
    let last = 0;
    let pressed = 0;
    const first = await stopFilterRow(page, 'H', (at) => (pressed = at));
    if (first === true) last = await pageNow(page);
    // Its index landed first: the click removed it (its own step's reply
    // kept), and the landing's first page, drawn short by design, is in
    // I7's window, which nothing here marks the end of.
    if (first === 'removed') run.skip(`${what}: the first's Stop`, "its index landed before it, the click removing it; I7 not read", true);
    if (first === true) {
      // The second is kept, its index asked again on its own: read until
      // it's the one filter.
      const trail: number[] = [];
      await until(page, async () => (trail.push(await filterCount(page)), trail.at(-1) === 1), 10_000);
      const filters = await filterCount(page);
      check(`${what}: the first's Stop leaves the second`, filters === 1, `${filters} filter(s); read ${[...new Set(trail)].join(' → ')}`);
      // That filter alone (docs/DECISIONS.md, "Scope", 2026-12-02): its step
      // said stopped, the second's kept.
      const [columns, first, second] = [await filterColumns(page), await replyOf(page, 'filter H > 15'), await replyOf(page, 'filter class = MBA')];
      check(`${what}: the first's Stop takes its own step alone`, columns === 'class' && !!first?.startsWith(STOPPED) && second !== null && !second.startsWith(STOPPED), `filters ${columns || 'none'}; H's step ${JSON.stringify(first)}, class's ${JSON.stringify(second)}`);
    } else if (!first) run.skip(`${what}: the first's Stop`, 'its index was in before it', true);
    const second = await stopFilterRow(page, 'class');
    if (second === true) last = await pageNow(page);
    if (second === true) {
      await until(page, async () => (await filterCount(page)) === (first ? 0 : 1), TIMEOUT);
      const filters = await filterCount(page);
      check(`${what}: the second's Stop gives back the filters on screen`, filters === (first ? 0 : 1), `${filters} filter(s)`);
    }
    // After the first's skip (the shared index in before either Stop) the
    // second's is its consequence: one race, one failure under `--no-skip`.
    else if (second === 'removed') run.skip(`${what}: the second's Stop`, 'its index landed before it, the click removing it', first === true);
    else run.skip(`${what}: the second's Stop`, `no row of it says Stop (${await filterCount(page)} filter(s) on the view)${first === true ? '' : ", as the first's skip left it"}`, first === true);
    // To the last Stop: a filter left to land draws its first page short.
    // The second in before its own Stop may have landed any time after the
    // first's press, so the frames are read to that press.
    if (first === true && !second) last = pressed;
    if (last && first !== 'removed' && second !== 'removed') await kept(run, what, full, from, last);
    await idle(page);
    await command(page, 'clear all');
    await idle(page);
  };
  await twoFilters('two filters on the shown view');
  const other = await newView(page, 'all rows');
  await command(page, 'sort spkid');
  await behind('two filters', other.id);
  await show(page, 0);
  await twoFilters("two filters while another view's copy builds");
  // The later's Stop first: the earlier's step is current again, and is
  // counted once its index is in (its build was replaced by the one
  // stopped, which said it not counted). Behind another view's copy, so
  // the filters' index still waits at the press.
  await show(page, other.id);
  await command(page, 'sort name');
  await behind("the later's Stop", other.id);
  await show(page, 0);
  await command(page, 'filter H > 15');
  await command(page, 'filter class = MBA');
  // wait: to convert (the filter's row listed with its Stop)
  await page.waitForTimeout(600);
  const later = await stopFilterRow(page, 'class');
  if (later === true) {
    await idle(page);
    const [columns, first] = [await filterColumns(page), await replyOf(page, 'filter H > 15')];
    check("the later's Stop: the earlier's step current again, counted", columns === 'H' && !!first && / of [\d,]+ rows/.test(first), `filters ${columns || 'none'}; H's step ${JSON.stringify(first)}`);
  } else run.skip("the later's Stop", `its index was in before it${later === 'removed' ? ', the click removing it' : ''}`, true);
  await command(page, 'clear all');
  await idle(page);
  // The same with a step taken between the two (a `hide`): the later's
  // Stop leaves that step current, and the earlier filter's own step, said
  // not counted when the later replaced its build, is counted with the
  // rest's index all the same, the `hide`'s with it; and no step says a
  // going back stopped, none having been asked.
  await show(page, other.id);
  await command(page, 'sort neo');
  await behind("the later's Stop past a step between", other.id);
  await show(page, 0);
  await command(page, 'filter H > 15');
  await command(page, 'hide pdes');
  await command(page, 'filter class = MBA');
  // wait: to convert (the filter's row listed with its Stop)
  await page.waitForTimeout(600);
  const between = await stopFilterRow(page, 'class');
  if (between === true) {
    await idle(page);
    const [columns, first, hidden] = [await filterColumns(page), await replyOf(page, 'filter H > 15'), await replyOf(page, 'hide pdes')];
    const wentBack = await page.$$eval('#log li[data-entry]', (items) => items.some((item) => (item.textContent ?? '').includes('Stopped going back')));
    const counted = (reply: string | null) => !!reply && / of [\d,]+ rows/.test(reply);
    check("the later's Stop past a step between: the earlier's step counted, and the step between", columns === 'H' && counted(first) && counted(hidden) && !wentBack, `filters ${columns || 'none'}; H's step ${JSON.stringify(first)}, the hide's ${JSON.stringify(hidden)}${wentBack ? '; a step says a going back stopped' : ''}`);
  } else run.skip("the later's Stop past a step between", `its index was in before it${between === 'removed' ? ', the click removing it' : ''}`, true);
  await command(page, 'show pdes');
  await command(page, 'clear all');
  await idle(page);
  // A Stop that leaves no filter over rows that keep one: `class` landed,
  // then behind another view's copy `H` added and `class` cleared (one
  // build of H alone, the clear's step waiting on it), then H's Stop. No
  // filter is left, and the clear's step is answered with every row, as a
  // clear at rest is, never left counting: at once, or with a sort once
  // every row's copy lands.
  // `current`: the clear first (under a sort its copy of every row waits,
  // the rows keeping `class` meanwhile), then `H` added, so the step
  // stopped is the current one and the view goes back to the clear's.
  const noneLeft = async (what: string, otherSort: string, sort?: string, current = false) => {
    if (sort) await command(page, `sort ${sort}`);
    await command(page, 'filter class = MBA');
    await idle(page);
    await show(page, other.id);
    await command(page, `sort ${otherSort}`);
    await behind(what, other.id);
    await show(page, 0);
    for (const line of current ? ['clear filter class', 'filter H > 15'] : ['filter H > 15', 'clear filter class']) await command(page, line);
    // wait: to convert (the filter's row listed with its Stop)
    await page.waitForTimeout(600);
    const alone = await stopFilterRow(page, 'H');
    if (alone === true) {
      // The clear's step, current again and waiting for its copy of every
      // row: counting meanwhile, never left "Not counted" (said when H's
      // build replaced the one it waited for).
      if (current) {
        const [meanwhile, waits] = [await replyOf(page, 'clear filter class'), (await builtViews(page)).find((view) => view.id === 0)?.sorting ?? false];
        if (waits) check(`${what}: the clear's step counting while its copy waits`, !!meanwhile && /^Counting/.test(meanwhile), `the clear's ${JSON.stringify(meanwhile)}`);
        else run.skip(`${what}: the clear's step while its copy waits`, 'its copy of every row was in before the reply was read');
      }
      await idle(page);
      const [columns, sorted, added, cleared] = [await filterColumns(page), await viewSort(page), await replyOf(page, 'filter H > 15'), await replyOf(page, 'clear filter class')];
      check(`${what}: no filter left, the clear's step answered`, columns === '' && sorted === (sort ?? 'none') && !!added?.startsWith(STOPPED) && !!cleared && /^[\d,]+ rows/.test(cleared), `filters ${columns || 'none'}, sort ${sorted}; H's step ${JSON.stringify(added)}, the clear's ${JSON.stringify(cleared)}`);
    } else run.skip(what, `H's index was in before its Stop${alone === 'removed' ? ', the click removing it' : ''}`, true);
    await command(page, 'clear all');
    await idle(page);
  };
  await noneLeft('a Stop leaving no filter over rows that keep one', 'class');
  await noneLeft('the same on a sorted view', 'pdes', 'spkid asc');
  await noneLeft('the same, the step stopped the current one', 'H', 'spkid asc', true);
  // A filter's Stop that leaves the index `undo` asked: two filters landed,
  // `undo` (the first's index asked again, waiting behind another view's
  // copy), a third typed and stopped from its row, which asks the first's
  // again for the entry `undo` gave back. That build is still `undo`'s:
  // stopped from the list, the rows on screen stay (both filters), a step
  // says the going back stopped, and the first's step, landed long ago,
  // keeps its count, never said stopped.
  const undone = "a filter's Stop over `undo`'s build, then that build's";
  await command(page, 'clear all');
  await idle(page);
  await command(page, 'filter class = MBA');
  await idle(page);
  await command(page, 'filter H > 15');
  await idle(page);
  await show(page, other.id);
  await command(page, 'sort diameter');
  await behind(undone, other.id);
  await show(page, 0);
  const saidBack = () => page.$$eval('#log li[data-entry]', (items) => items.filter((item) => (item.textContent ?? '').includes('Stopped going back')).length);
  const backBefore = await saidBack();
  await command(page, 'undo');
  await command(page, 'filter spkid > 15335');
  const third = await stopFilterRow(page, 'spkid');
  const again = third === true ? await taskOf(page, 'filter', 0, 5000) : null;
  if (third !== true || !again || again.running || !(await stopTask(page, again.id))) {
    run.skip(undone, third !== true ? `the third's index was in before its Stop${third === 'removed' ? ', the click removing it' : ''}` : "the first's index, asked again, didn't wait to be stopped", true);
  } else {
    await idle(page);
    const [columns, first, back] = [await filterColumns(page), await replyOf(page, 'filter class = MBA'), (await saidBack()) - backBefore];
    check(`${undone}: the rows on screen stay, a step says so, the first's step keeps its count`, columns === 'class, H' && !!first && / of [\d,]+ rows/.test(first) && back === 1, `filters ${columns || 'none'}; class's step ${JSON.stringify(first)}; ${back} step(s) saying the going back stopped`);
  }
  await verdict(run);
}

async function stopsScenario(run: Run): Promise<void> {
  const { page, check } = run;
  // A grouping built first, whose "Show all rows" can be asked later.
  await command(page, 'group class count');
  await idle(page);
  const grouping = await shownId(page);
  await show(page, 0);
  await command(page, 'sort H');
  const sort = await taskOf(page, 'sort', 0, 5000);
  // Each kind queued behind it.
  await show(page, grouping);
  await command(page, 'rows all');
  const allRows = await taskOf(page, 'allRows');
  const filtered = await newView(page, 'all rows');
  await command(page, 'filter H > 15');
  const filter = await taskOf(page, 'filter', filtered.id);
  await command(page, 'group class count');
  const group = await taskOf(page, 'group');
  await show(page, 0);
  await command(page, 'duplicates class');
  const duplicates = await taskOf(page, 'duplicates');
  const sorted = await newView(page, 'all rows');
  await command(page, 'sort spkid');
  const waitingSort = await taskOf(page, 'sort', sorted.id, 5000);
  const queued = await tasks(page);
  console.log(`  queued: ${queued.map((task) => `${task.label} (${task.kind}, ${task.running ? 'running' : 'waiting'})`).join('; ')}`);
  const kinds = { '"Show all rows"': allRows, 'the filter': filter, 'the grouping': group, '`duplicates`': duplicates, 'the sort': waitingSort };
  const missing = Object.entries(kinds).filter(([, task]) => !task).map(([kind]) => kind);
  check('every kind queued behind a running sort', !!sort && missing.length === 0, `${5 - missing.length} of 5 queued${missing.length ? `; not queued: ${missing.join(', ')}` : ''}${sort ? '' : '; no sort running'}`);
  /** Stop `task` from the list; then what it leaves, read by `after`.
   *  `reproduction`: the step is a fault's (`--no-skip` fails its skip). */
  const stop = async (task: Task | null, what: string, after: () => Promise<[boolean, string]>, reproduction = false) => {
    if (!task) return run.skip(what, 'its task was never listed', reproduction);
    const from = await pageNow(page);
    const pressed = await stopTask(page, task.id);
    const to = await pageNow(page);
    if (!pressed) {
      run.skip(what, 'it left the list before its Stop', reproduction);
      return;
    }
    const gone = await until(page, async () => !(await tasks(page)).some((other) => other.id === task.id), TIMEOUT);
    const [ok, detail] = await after();
    // A filter's index stays listed a moment past its answer (its settle):
    // a Stop pressed then has nothing left to stop. Read from the build
    // log: that view's last index sent before the press (All rows' tables
    // `f<n>_v<k>`, another view's `f<n>_w<id>_v<k>`) answered by it, and no
    // cancel of it sent from the press on.
    const log = await buildLog(page);
    const own = task.view === 0 ? /^CREATE TABLE f\d+_v\d+$/ : new RegExp(`^CREATE TABLE f\\d+_w${task.view}_v\\d+$`);
    const last = task.kind === 'filter' ? log.filter((call) => own.test(call.what) && call.at < from).at(-1) : undefined;
    const canceled = !!last && log.some((call) => call.what === `cancel ${last.id}` && call.at >= from);
    if (!ok && last?.outcome === 'ok' && last.done !== undefined && last.done <= to && !canceled) {
      run.skip(what, `its build answered at ${(last.done / 1000).toFixed(2)} s, before its Stop landed (pressed ${(from / 1000).toFixed(2)}–${(to / 1000).toFixed(2)} s)`, reproduction);
      return;
    }
    check(`${what}: its Stop ends it`, gone && ok, detail);
  };
  const closed = (id: number) => async (): Promise<[boolean, string]> => {
    const left = (await views(page)).some((view) => view.id === id);
    return [!left, left ? 'its view is still open' : 'its view closed'];
  };
  // A Stop publishes the task list at once, and `__tychoBuilt` at the
  // workbench's next render: read until it has caught up, 5 s at most.
  const unsorted = (id: number) => async (): Promise<[boolean, string]> => {
    const sortOf = async () => (await builtViews(page)).find((view) => view.id === id)?.sort ?? null;
    await until(page, async () => !(await sortOf()), 5000);
    const sort = await sortOf();
    return [!sort, `sort ${sort ?? 'none'}`];
  };
  await stop(allRows, '"Show all rows" waiting', closed(allRows?.view ?? -1));
  await stop(group, 'a grouping waiting', closed(group?.view ?? -1));
  await stop(duplicates, '`duplicates` waiting', closed(duplicates?.view ?? -1));
  await stop(waitingSort, 'a sort waiting', unsorted(sorted.id));
  await stop(filter, "a filter's index waiting", async () => {
    await show(page, filtered.id);
    const filters = await filterCount(page);
    return [filters === 0, `${filters} filter(s)`];
  });
  await stop(sort, 'the running sort', unsorted(0));
  await settle(page);
  // Each kind but the sort running alone, stopped once the list shows it.
  const running = async (what: string, kind: Task['kind'], ask: () => Promise<void>, after: (task: Task) => () => Promise<[boolean, string]>, reproduction = false) => {
    await ask();
    const task = await taskOf(page, kind, undefined, 3000);
    const shown = task && (await page.waitForSelector(`header [data-tasks]`, { timeout: 2000 }).catch(() => null));
    if (!task || !shown) {
      run.skip(what, 'it ended before its Stop showed', reproduction);
      await settle(page);
      return;
    }
    await stop(task, what, after(task), reproduction);
    await settle(page);
  };
  await show(page, 0);
  // A text filter, which reads long enough to be stopped (`H > 15`'s index
  // left the list before its Stop, so the step never ran): a skip of it
  // fails under `--no-skip`.
  await running("a filter's index running", 'filter', () => command(page, 'filter full_name contains a'), () => async () => {
    const filters = await filterCount(page);
    return [filters === 0, `${filters} filter(s)`];
  }, true);
  await running('a grouping running', 'group', () => command(page, 'group class, H count'), (task) => closed(task.view));
  await show(page, 0);
  await running('`duplicates` running', 'duplicates', () => command(page, 'duplicates class, H'), (task) => closed(task.view));
  await show(page, grouping);
  await running('"Show all rows" running', 'allRows', () => command(page, 'rows all'), (task) => closed(task.view));
  // A parked view's rows waiting for their copy, its Stop pressed from the
  // list while another is shown: shown again, the filter with no sort, as
  // the same Stop gives a shown view ("rows waiting with it go on waiting
  // with the sort before, or with none if it was the same sort";
  // docs/DECISIONS.md, "Scope", 2026-12-01), and no copy built again.
  const waiting = await newView(page, 'all rows');
  await command(page, 'sort name');
  await settle(page);
  await command(page, 'filter class = MBA');
  const rowsCopy = await taskOf(page, 'sort', waiting.id, 30_000);
  await show(page, 0);
  await stop(rowsCopy, "a parked view's rows' copy", async () => {
    const from = await pageNow(page);
    await show(page, waiting.id);
    // Read once it settles: a copy asked again is built by then.
    await settle(page);
    const [filters, sort] = [await filterColumns(page), await viewSort(page)];
    const sent = (await buildLog(page)).filter((call) => call.at >= from && /^CREATE TABLE /.test(call.what)).map((call) => call.what);
    return [filters === 'class' && sort === 'none' && sent.length === 0, `filters ${filters || 'none'}, sort ${sort}; since it was shown: ${sent.join(', ') || 'no CREATE'}`];
  }, true);
  await settle(page);
  // A parked view's index that `undo` alone asked, a step taken after it
  // (counting meanwhile), stopped from the list while another view is
  // shown: as the same Stop gives a shown view, the rows on screen stay,
  // a step says so, the later step keeps its own over them with their
  // count, and shown again nothing is built ("A Stop of a build that
  // `undo` or the way back alone asked…", docs/DECISIONS.md, "Scope",
  // 2026-12-01). The log is read, so it's open from here.
  await panel(page, 'log', true);
  await page.waitForSelector('#log li[data-entry]', { timeout: TIMEOUT });
  const back = await newView(page, 'all rows');
  await command(page, 'filter class = MBA');
  await settle(page);
  await command(page, 'filter H > 15');
  await settle(page);
  await show(page, 0);
  await command(page, 'sort full_name');
  const ahead = await taskOf(page, 'sort', 0, 5000);
  await show(page, back.id);
  await command(page, 'undo');
  await command(page, 'hide pdes');
  const given = await taskOf(page, 'filter', back.id, 5000);
  const counting = await replyOf(page, 'hide pdes');
  await show(page, 0);
  // Not through `stop`: its guard reads the view's last index sent before
  // the press, here an earlier one that landed, and this one, waiting its
  // turn behind the sort, was never sent.
  const undoStop = "a parked view's index `undo` asked";
  const goingBack = () => page.$$eval('#log li[data-entry]', (items) => items.filter((item) => (item.textContent ?? '').includes('Stopped going back')).length);
  const wentBack = await goingBack();
  const waits = !!given && !given.running && (await tasks(page)).some((task) => task.id === ahead?.id && task.running);
  if (!ahead || !given) run.skip(undoStop, `${ahead ? 'its index' : 'the sort ahead of it'} wasn't listed in 5 s`, true);
  else if (!waits || !(await stopTask(page, given.id))) run.skip(undoStop, 'the sort ahead of it ended before its Stop', true);
  else {
    await until(page, async () => !(await tasks(page)).some((task) => task.id === given.id), TIMEOUT);
    // One more than before the Stop: never an earlier step's words. The
    // log is drawn from the frame, published at the next render, after the
    // task list: read until it's there, 5 s at most.
    await until(page, async () => (await goingBack()) - wentBack >= 1, 5000);
    const said = (await goingBack()) - wentBack === 1;
    const from = await pageNow(page);
    await show(page, back.id);
    // Read once it settles: an index asked again is built by then.
    await settle(page);
    const [filters, reply] = [await filterColumns(page), await replyOf(page, 'hide pdes')];
    const sent = (await buildLog(page)).filter((call) => call.at >= from && new RegExp(`^CREATE TABLE f\\d+_w${back.id}_`).test(call.what)).map((call) => call.what);
    const ok = said && filters === 'class, H' && sent.length === 0 && !!reply && !/Counting/.test(reply) && /rows/.test(reply);
    check(`${undoStop}: its Stop keeps the rows on screen, the step after it counted`, ok, `the step after it "${counting}", then "${reply}"; ${said ? 'a step says the rows stayed' : 'no step says the rows stayed'}; shown: filters ${filters || 'none'}, ${sent.join(', ') || 'no CREATE'}`);
  }
  await settle(page);
  await verdict(run, true, 2);
}

/** The two steps a refusal adds to the log, each read on the page, under a
 *  peak's line lowered so a sort's copy of every row fits alone and not
 *  beside another (`?peak_line_mib=`, `crate/src/peak.rs`' `line`): the
 *  sort's estimate is read from its task on the page opened first, the
 *  line set 75 MiB over it on a second, where a copy held is ~143 MiB. */
async function refusalsScenario(run: Run): Promise<void> {
  const { check } = run;
  await command(run.page, 'sort spkid desc');
  const first = await taskOf(run.page, 'sort', 0, 5000);
  const estimate = first ? await run.page.evaluate((id) => ((globalThis as CheckGlobal).__tychoViews!.tasks as unknown as { id: number; estimate: number }[]).find((task) => task.id === id)?.estimate ?? 0, first.id) : 0;
  await run.page.context().close();
  if (!estimate) {
    check("a sort's estimate read from its task", false, first ? 'its task has none' : 'no task listed');
    return;
  }
  const line = Math.ceil(estimate / 2 ** 20) + 75;
  console.log(`  a sort's copy of every row: about ${Math.round(estimate / 2 ** 20)} MiB estimated; the peak's line at ${line} MiB`);
  const low = await open(browser, check, run.skip, X3, true, { peak_line_mib: String(line) });
  const page = low.page;
  try {
    await panel(page, 'log', true);
    await page.waitForSelector('#log li[data-entry]', { timeout: TIMEOUT });
    const entries = () => page.$$eval('#log li[data-entry]', (items) => items.map((item) => item.textContent ?? ''));
    const said = async (words: RegExp, timeout = 60_000) => {
      let found: string | undefined;
      await until(page, async () => !!(found = (await entries()).find((entry) => words.test(entry))), timeout);
      return found;
    };
    const state = async () => `filters ${(await filterColumns(page)) || 'none'}, sort ${await viewSort(page)}`;
    const SORTED = 'filters neo, sort spkid desc';
    /** A step's reply is its rows' count. */
    const isCount = (reply: string | null) => !!reply && / rows · \d+ columns?$/.test(reply);
    // A sort of every row alone fits; a filter that keeps few rows, whose
    // copy is small; another view's copy held beside them.
    await command(page, 'sort spkid desc');
    await settle(page);
    await command(page, 'filter neo = true');
    await settle(page);
    const kept = await replyOf(page, 'filter neo = true');
    check('a sort, then a filter keeping few rows, land under the lowered line', (await state()) === SORTED && isCount(kept), `${await state()}; the filter's step ${JSON.stringify(kept)}`);
    const other = await newView(page, 'all rows');
    await command(page, 'sort full_name asc');
    await settle(page);
    check("another view's copy of every row fits beside them", (await viewSort(page)) === 'full_name asc', `view ${other.id}: sort ${await viewSort(page)}`);
    await show(page, 0);
    // A going back refused: `undo` asks the sort's copy of every row again,
    // which no longer fits beside the other view's.
    const before = await replyOf(page, 'sort spkid desc');
    await command(page, 'undo');
    const back = await said(/Couldn't go back to /);
    check(
      'a going back refused is a step, in its words',
      !!back && /Couldn't go back to sort by "spkid"[^:]*: .*needs about [\d,]+ MiB.*\. The rows stayed as they were/.test(back),
      back ?? 'no such step',
    );
    await settle(page);
    check('…the rows stay as they were, the step gone back to as it was', (await state()) === SORTED && (await replyOf(page, 'sort spkid desc')) === before, `${await state()}; the sort's step ${JSON.stringify(await replyOf(page, 'sort spkid desc'))}, was ${JSON.stringify(before)}`);
    check('…and the notice says why', /Couldn't sort: /.test(await notice(page)), await notice(page));
    // `undo` from it passes the entry that couldn't be had.
    await command(page, 'undo');
    await until(page, async () => (await state()) === 'filters none, sort none', TIMEOUT);
    await settle(page);
    check('`undo` from that step goes to the entry before the one refused', (await state()) === 'filters none, sort none', await state());
    // A sort that can't be kept: the filter and its sort again, then the
    // filter cleared, whose rows' copy doesn't fit.
    await command(page, 'filter neo = true');
    await settle(page);
    await command(page, 'sort spkid desc');
    await settle(page);
    check('the filter and its sort land again', (await state()) === SORTED, await state());
    await command(page, 'clear filter neo');
    const lost = await said(/Couldn't keep the sort by /);
    check(
      "a sort that can't be kept is a step, in its words",
      !!lost && /Couldn't keep the sort by "spkid": .*needs about [\d,]+ MiB.*\. The rows are unsorted/.test(lost),
      lost ?? 'no such step',
    );
    await settle(page);
    const cleared = await replyOf(page, 'clear filter neo');
    check('…the rows come without it, the clear\'s step counted', (await state()) === 'filters none, sort none' && isCount(cleared), `${await state()}; the clear's step ${JSON.stringify(cleared)}`);
    await command(page, 'undo');
    await until(page, async () => (await state()) === SORTED, 60_000);
    await settle(page);
    check('`undo` from that step asks the rows before the clear, their sort with them', (await state()) === SORTED, await state());
    check('no page or console errors under the lowered line', low.errors.length === 0, low.errors.slice(0, 3).join(' | '));
    // What every scenario's builds leave, read from DuckDB's side: a
    // refused going back or a sort that couldn't be kept leaves no table.
    await verdict(low, false, 1, line);
  } finally {
    await page.context().close().catch(() => {});
  }
}

async function closesScenario(run: Run): Promise<void> {
  const { page, check } = run;
  const prefixOf = (id: number) => new RegExp(`^f\\d+_w${id}_`);
  // Closed while its sort builds.
  const a = await newView(page, 'all rows');
  await command(page, 'sort spkid');
  const building = await taskOf(page, 'sort', a.id, 5000);
  // wait: to convert (the sort's CREATE in the build log)
  await page.waitForTimeout(1500);
  await closeView(page, a.id);
  await settle(page);
  const log = await buildLog(page);
  const its = log.find((call) => call.what.startsWith('CREATE') && prefixOf(a.id).test(call.what.replace('CREATE TABLE ', '')));
  const canceled = !!its && log.some((call) => call.what.startsWith('cancel') && call.id === its.id);
  check('a view closed while its sort builds: its build canceled', !!building && canceled && !(await openTables(page)).some((table) => prefixOf(a.id).test(table)), `its CREATE ${its ? `${its.what}${canceled ? ', canceled' : ', not canceled'}` : 'never sent'}; tycho_view ${(await openTables(page)).join(', ') || 'empty'}`);
  // Closed while it waits: nothing ever sent for it.
  await show(page, 0);
  await command(page, 'sort H');
  await taskOf(page, 'sort', 0, 5000);
  const b = await newView(page, 'all rows');
  const asked = await pageNow(page);
  await command(page, 'sort spkid desc');
  await taskOf(page, 'sort', b.id, 5000);
  await closeView(page, b.id);
  await settle(page);
  const sent = (await createsSince(page, asked)).filter((table) => prefixOf(b.id).test(table));
  check('a view closed while its sort waits sent nothing', sent.length === 0, sent.join(', ') || 'no CREATE of its own');
  // Its shared copy building for a duplicate: built once, for it.
  const c = await newView(page, 'all rows');
  const shared = await pageNow(page);
  await command(page, 'sort spkid');
  await taskOf(page, 'sort', c.id, 5000);
  const d = await newView(page, 'duplicate');
  await closeView(page, c.id);
  await settle(page);
  const once = await createsSince(page, shared);
  const copy = (await builtViews(page)).find((view) => view.id === d.id)?.copy ?? null;
  check('a shared copy building, its first view closed: built once, for the duplicate', once.length === 1 && !!copy, `${once.length} CREATE(s), ${d.name}'s copy ${copy ?? 'none'}`);
  // A sorted view's duplicate parked while its own index builds: the index
  // is held parked (`finished`), its rows and their copy given only once
  // it's shown. A text's index on ×3 takes
  // about 1.4 s, long enough to switch away inside it.
  await newView(page, 'all rows');
  await command(page, 'filter full_name contains a');
  await command(page, 'sort spkid');
  await settle(page);
  const e = await newView(page, 'duplicate');
  await show(page, 0);
  await settle(page);
  const parked = (await builtViews(page)).find((view) => view.id === e.id);
  if (!parked?.finished) {
    // Not a fault's reproduction: a guard on reaching the state, which a
    // switch slower than the index (each switch waits up to 2 s for GPUI's
    // focus) misses.
    const why = !parked ? 'the duplicate isn\'t in __tychoBuilt' : parked.index ? `its index was in before the switch (${parked.index})` : `it built no index of its own (copy ${parked.copy ?? 'none'})`;
    run.skip('a sorted duplicate parked while its index builds', why);
  } else {
    check('a sorted duplicate parked while its index builds: holds it, no copy yet', !parked.copy, `held ${parked.finished}, copy ${parked.copy ?? 'none'}`);
    await show(page, e.id);
    await settle(page);
    const landed = (await builtViews(page)).find((view) => view.id === e.id);
    check('…shown, its rows land with their sort\'s copy', !!landed?.copy && !!landed.index && !landed.finished && landed.sort === 'spkid', `sort ${landed?.sort ?? 'none'}, index ${landed?.index ?? 'none'}, copy ${landed?.copy ?? 'none'}`);
  }
  // Close all with builds running and waiting.
  for (const by of ['class', 'full_name', 'H desc']) {
    await newView(page, 'all rows');
    await command(page, `sort ${by}`);
  }
  await command(page, 'group class count');
  // wait: to convert (each sort and the grouping listed in the tasks)
  await page.waitForTimeout(1500);
  const before = await tasks(page);
  console.log(`  before Close all: ${before.map((task) => `${task.label} (${task.running ? 'running' : 'waiting'})`).join('; ')}`);
  await closeAll(page);
  await settle(page);
  const left = (await openTables(page)).filter((table) => /_w\d+_/.test(table));
  check('Close all mid-build: no view\'s table left', left.length === 0 && (await tasks(page)).length === 0, left.join(', ') || 'none');
  await verdict(run, 'if-seen', 2);
}

/** The order builds start in: the shown view's first among those waiting. */
async function orderScenario(run: Run): Promise<void> {
  const { page, check } = run;
  /** All rows sorted, then `sort spkid` and `sort H` each asked in a view of
   *  its own while that builds; then `last` shows a view. The next `count`
   *  tables built are named for view `next` of the two. */
  const turn = async (what: string, last: (asked: number[]) => Promise<void>, next: number, count = 1) => {
    const asked: number[] = [];
    for (let n = 0; n < 2; n++) asked.push((await newView(page, 'all rows')).id);
    await show(page, 0);
    const from = await pageNow(page);
    await command(page, 'sort full_name');
    const first = await taskOf(page, 'sort', 0);
    for (const [at, sort] of ['sort spkid', 'sort H'].entries()) {
      await show(page, asked[at]!);
      await command(page, sort);
      await taskOf(page, 'sort', asked[at]);
    }
    await last(asked);
    const queue = await tasks(page);
    const words = queue.map((task) => `${task.label} (view ${task.view}, ${task.running ? 'running' : 'waiting'})`).join('; ');
    // The tables built for the two views, by the view each is named for
    // (All rows' copy names none).
    const built = async () => (await createsSince(page, from)).map((table) => Number(/^f\d+_w(\d+)_/.exec(table)?.[1] ?? 0)).filter((view) => view !== 0);
    const waited = !!first && queue.some((task) => task.id === first.id && task.running) && queue.length === 3;
    if (!waited) run.skip(what, `the first sort didn't outlast the asks: ${words || 'nothing queued'}`);
    else {
      await until(page, async () => (await built()).length >= count);
      const ahead = (await built()).slice(0, count);
      check(what, ahead.length === count && ahead.every((view) => view === asked[next]), `built next: ${ahead.map((view) => `view ${view}'s`).join(', ') || 'none'}, of ${words}`);
    }
    await closeAll(page);
    await command(page, 'clear sort');
    await settle(page);
  };
  await turn("the shown view's sort is built before one asked first", async () => {}, 1);
  await turn('…and the view asked first, shown again before its turn, is first', async ([first]) => {
    // Shown with no wait for the table's focus, which would outlast the sort.
    await page.click(`#views li[data-view="${first}"] button`);
    await until(page, async () => (await shownId(page)) === first, 5000);
  }, 0);
  // The duplicate reads the copy of the view it's made from, whose task it is.
  await turn("…and a copy the shown view reads, its task a parked view's", async () => void (await newView(page, 'duplicate')), 1);
  // Its index lands first; its copy is then asked, held half a second before
  // it's queued, and the other view's waits for it.
  await turn("…and the shown view's filter, then the sort's copy it asks as that lands", async () => command(page, 'filter H > 15'), 1, 2);
  await verdict(run, 'if-seen', 2);
}

async function replaceScenario(run: Run): Promise<void> {
  const { page, check } = run;
  if (!existsSync(OTHER)) {
    run.skip('replace', `${OTHER} isn't built (just tycho data)`);
    await run.page.context().close();
    return;
  }
  await command(page, 'sort H');
  await taskOf(page, 'sort', 0, 5000);
  await newView(page, 'all rows');
  await command(page, 'filter H > 15');
  await command(page, 'group class count');
  // wait: to convert (the CREATE awaited on the next lines)
  await page.waitForTimeout(800);
  // A build of the first file sent before the replace, so its tables'
  // prefix is known: else nothing here could fail.
  const sentOne = await until(page, async () => (await buildLog(page)).some((call) => call.what.startsWith('CREATE')), 15_000);
  check('a build of the first file was sent before the replace', sentOne, sentOne ? '' : 'no CREATE logged');
  const before = await tasks(page);
  const first = (await buildLog(page)).find((call) => call.what.startsWith('CREATE'))?.what.match(/^CREATE TABLE (f\d+)_/)?.[1] ?? null;
  console.log(`  before the replace (${first ?? 'no table yet'}): ${before.map((task) => `${task.label} (${task.running ? 'running' : 'waiting'})`).join('; ')}`);
  const replaced = await pageNow(page);
  await pick(page, OTHER);
  await opened(run);
  const old = (await buildLog(page)).filter((call) => call.at >= replaced && call.what.startsWith('CREATE') && first && call.what.startsWith(`CREATE TABLE ${first}_`));
  check('nothing of the first file sent after the replace', old.length === 0, old.map((call) => call.what).join(', ') || `none of ${first}`);
  const unanswered = (await buildLog(page)).filter((call) => call.what.startsWith('CREATE') && call.done === undefined);
  check("the first file's builds all answered", unanswered.length === 0, unanswered.map((call) => call.what).join(', '));
  const left = (await openTables(page)).filter((table) => first && table.startsWith(`${first}_`));
  check("nothing of the first file left in tycho_view", left.length === 0, left.join(', ') || 'none');
  const listed = await views(page);
  check('the new file opens with All rows alone', listed.length === 1 && !(await tasks(page)).length, `${listed.length} view(s)`);
  // The new file sorted and filtered, to show the engine still builds.
  await command(page, 'sort launch_date desc');
  await command(page, 'filter object_type = Payload');
  await settle(page);
  check('the new file sorts and filters', (await builtViews(page))[0]?.sort === 'launch_date' && (await filterCount(page)) === 1, `sort ${await viewSort(page)}, ${await filterCount(page)} filter(s)`);
  await verdict(run);
}

async function csvScenario(run: Run): Promise<void> {
  const { page, check } = run;
  // The fixture replaced while it loads: its tables gone.
  await until(page, () => loading(page), 5000);
  const wasLoading = await loading(page);
  const schemas = (await read(page, "SELECT string_agg(DISTINCT schema_name, ',') FROM duckdb_tables() WHERE regexp_matches(schema_name, '^f\\d+$')")).split(',').filter(Boolean);
  await pick(page, CSV);
  // wait: to convert (the CSV shown, the fixture's schemas dropped)
  await page.waitForTimeout(2000);
  const listing = schemas.map((schema) => `'${schema}'`).join(',') || "''";
  const fixtureLeft = Number(await read(page, `SELECT count(*) FROM duckdb_tables() WHERE schema_name IN (${listing})`));
  check('the CSV fixture replaced while it loaded leaves none of its tables', schemas.length > 0 && fixtureLeft === 0, `${fixtureLeft} table(s) left in ${schemas.join(', ') || 'no schema found'}${wasLoading ? '' : ' (it had loaded before the replace)'}`);
  // The ~1 GB CSV asked everything while it loads.
  await until(page, () => loading(page), 10_000);
  if (!(await loading(page))) {
    check('the ~1 GB CSV loads long enough to ask it things', false, 'it loaded before the first ask');
  } else {
    const asked = await pageNow(page);
    const said: string[] = [];
    const refused: [string, boolean][] = [];
    // Each step is named, in one pattern: what they all start with.
    const words = LOADING.slice(0, LOADING.indexOf('can ') + 4);
    for (const line of ['sort H', 'filter H > 18', 'group class count']) {
      // Refused in the bar, which stays open on its answer.
      await openBar(page, `"${line}"`);
      await page.keyboard.type(line);
      await page.keyboard.press('Enter');
      // wait: to convert (the bar's answer)
      await page.waitForTimeout(400);
      const answer = await page.evaluate(() => document.querySelector('#command-bar')?.textContent ?? '');
      if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
      refused.push([line, answer.includes(words)]);
      said.push(`${line}: ${answer.slice(0, 120)}`);
    }
    const before = (await views(page)).length;
    await page.click(`${LIST} [data-new-view]`);
    // wait: to convert (the plus menu open)
    await page.waitForTimeout(300);
    await page.locator('[data-plus-menu] [role=menuitem]').nth(3).click({ timeout: 2000 }).catch(() => {});
    if (await page.$('[data-plus-menu]')) await page.keyboard.press('Escape');
    // wait: to convert (the notice)
    await page.waitForTimeout(400);
    const viewSaid = await notice(page);
    refused.push(['New view of all rows', viewSaid.includes(words)]);
    said.push(`New view of all rows: ${viewSaid.slice(0, 80)}`);
    if (await page.$('[data-notice] [aria-label=Dismiss]')) await page.click('[data-notice] [aria-label=Dismiss]');
    const arrow = (await arrows(page))[0];
    if (arrow) {
      await page.mouse.move(arrow.x, arrow.y);
      // wait: to convert (the arrow's hover drawn)
      await page.waitForTimeout(50);
      await page.mouse.click(arrow.x, arrow.y);
      // wait: to convert (the notice)
      await page.waitForTimeout(400);
      const arrowSaid = await notice(page);
      refused.push([`${arrow.name}'s arrow`, arrowSaid.includes(words)]);
      said.push(`${arrow.name}'s arrow: ${arrowSaid.slice(0, 80)}`);
    } else refused.push(['an arrow', false]);
    const stillLoading = await loading(page);
    const sent = await createsSince(page, asked);
    const [sort, filters, count] = [await viewSort(page), await filterCount(page), (await views(page)).length];
    console.log(`  while it loaded: ${said.join(' | ')}`);
    check('asked while it loads: nothing sent, nothing changed', stillLoading && sent.length === 0 && sort === 'none' && filters === 0 && count === before, `${stillLoading ? 'still loading' : 'loaded before the last ask'}; ${sent.length} CREATE(s); sort ${sort}, ${filters} filter(s), ${count} view(s)`);
    for (const [what, ok] of refused) check(`${what} asked while it loads: refused in Tycho's words`, ok, ok ? '' : said.find((line) => line.startsWith(what)) ?? 'nothing said');
  }
  // Once it's in, asked together.
  await opened(run);
  const full = await filled(page);
  const from = await pageNow(page);
  await command(page, 'filter H > 18');
  await command(page, 'sort H desc');
  // The rows kept until the sort lands over the filter's rows, read before
  // the grouping opens its own view.
  const landed = await until(page, async () => (await marksSince(page, 'tycho:sorted', from)).length > 0, LONG);
  const sorted = (await marksSince(page, 'tycho:sorted', from))[0];
  if (landed) await kept(run, 'a filter and a sort over the loaded CSV', full, from, sorted);
  else check('the sort over the loaded CSV lands', false, 'no tycho:sorted');
  await command(page, 'filter class = MBA');
  await command(page, 'group class count');
  await settle(page);
  const grouped = (await views(page)).length;
  await show(page, 0);
  check('once loaded, filters, a sort, and a grouping asked one on another all land', (await viewSort(page)) === 'H desc' && (await filterCount(page)) === 2 && grouped === 2, `sort ${await viewSort(page)}, ${await filterCount(page)} filter(s), ${grouped} view(s)`);
  await verdict(run);
}

async function randomSession(run: Run): Promise<void> {
  const { page, check, columns } = run;
  const next = rng(seed);
  const pickOne = <T,>(list: T[]): T => list[Math.floor(next() * list.length)]!;
  const numeric = ['H', 'spkid'].filter((name) => columns.includes(name));
  console.log(`at random (seed ${seed}): All rows and five views, ${rounds} turns`);
  for (let n = 1; n <= 5; n++) await newView(page, next() < 0.5 ? 'duplicate' : 'all rows');
  let whole = 0;
  let measured = 0;
  const short: string[] = [];
  for (let turn = 0; turn < rounds; turn++) {
    const at = await pageNow(page);
    // Said as it starts, so a turn that never ends is named.
    let line = 'choosing';
    let name = '';
    const body = async () => {
      const all = await views(page);
      const view = pickOne(all);
      name = view.name;
      if (!view.current) await show(page, view.id);
      // wait: fixed, a random gap in the fuzz
      await page.waitForTimeout(Math.floor(next() * Math.min(800, pace)));
      const grouped = view.kind === 'group';
      const roll = next();
      /** I7 on a sort asked on the shown view: until it lands or the turn ends. */
      let watch: { full: number; from: number } | null = null;
      const measure = async () => {
        const full = await filled(page, 2000);
        watch = full ? { full, from: await pageNow(page) } : null;
      };
      if (roll < 0.1) {
        // A duplicate of the shown view, and another closed (past six views,
        // two closed).
        const before = await views(page);
        await newView(page, 'duplicate');
        const closing = before.filter((other) => !other.fixed && other.id !== view.id);
        const shut = closing.length ? [pickOne(closing)] : [];
        if (before.length > 6 && closing.length > 1) shut.push(closing.find((other) => other.id !== shut[0]!.id)!);
        for (const other of shut) await closeView(page, other.id);
        line = `duplicated, ${shut.map((other) => other.name).join(' and ') || 'none'} closed`;
      } else if (roll < 0.4) {
        const at = await arrows(page);
        const target = at.length ? pickOne(at) : null;
        const presses = 1 + Math.floor(next() * 3);
        line = target ? `${target.name}'s arrow ×${presses}` : 'no arrow drawn';
        if (target) {
          await page.mouse.move(target.x, target.y);
          // wait: to convert (the arrow's hover drawn)
          await page.waitForTimeout(50);
          if (!grouped) await measure();
          for (let n = 0; n < presses; n++) {
            await page.mouse.click(target.x, target.y);
            // wait: fixed, past the double press's window plus a fuzz gap
            await page.waitForTimeout(450 + Math.floor(next() * Math.min(600, pace)));
          }
        }
      } else if (roll < 0.48 && !grouped && (await sortWaits(page))) {
        line = "the sort chip's ×";
        await page.click('#toolbar [aria-label="Stop the sort"]');
      } else if (roll < 0.52 && !grouped && (await page.$('#toolbar [data-tool=filter] svg.animate-spin'))) {
        line = "a filter's Stop in its row";
        await page.click('#toolbar [data-tool=filter]');
        const stop = page.locator('[data-menu] [aria-label^="Stop the filter: "]').first();
        if (await stop.count()) await stop.click();
        else line += ' (none still building)';
        if (await page.$('[data-menu]')) await page.keyboard.press('Escape');
      } else if (roll < 0.56) {
        const listed = await tasks(page);
        const task = listed.length ? pickOne(listed) : null;
        line = task ? `Stop ${task.label} (${task.kind}${task.running ? ', running' : ', waiting'}) from the list` : 'no task to stop';
        if (task && !(await stopTask(page, task.id))) line += ' (gone first)';
        if (await page.$('#tasks')) await page.keyboard.press('Escape');
      } else if (roll < 0.6 && !grouped && (await page.$('#toolbar [aria-label="Remove the sort"]'))) {
        line = "the sort chip's other direction";
        await measure();
        await otherDirection(page);
      } else if (grouped) {
        line = roll < 0.75 ? 'rows all' : 'clear all';
        await command(page, line);
      } else if (roll < 0.66) {
        line = `jump ${Math.floor(next() * 4_000_000) + 1}`;
        await command(page, line);
      } else if (roll < 0.7) {
        line = pickOne(['clear sort', 'clear filters', 'clear all']);
        await command(page, line);
      } else if (roll < 0.8) {
        const column = pickOne(numeric);
        line = next() < 0.3 ? 'filter class = MBA' : `filter ${column} > ${column === 'spkid' ? Math.floor(next() * 4_000_000) : (10 + next() * 10).toFixed(1)}`;
        await command(page, line);
      } else if (roll < 0.86) {
        line = 'group class count';
        if ((await views(page)).length < 9) await command(page, line);
        else line += ' (skipped: nine views)';
      } else if (roll < 0.88) {
        line = 'duplicates class';
        if ((await views(page)).length < 9) await command(page, line);
        else line += ' (skipped: nine views)';
      } else {
        line = `sort ${pickOne(columns)}${next() < 0.5 ? ' desc' : ''}`;
        await measure();
        await command(page, line);
      }
      // wait: fixed, a random gap in the fuzz
      await page.waitForTimeout(Math.floor(next() * pace));
      if (watch) {
        const w = watch as { full: number; from: number };
        measured++;
        const landed = (await marksSince(page, 'tycho:sorted', w.from))[0];
        const end = landed ?? (await pageNow(page));
        const drawn = await page.evaluate(
          ({ from, to }) => {
            const samples = (globalThis as unknown as { __samples: [number, number][] }).__samples.filter(([t]) => t > from && t <= to);
            return { frames: samples.length, fewest: Math.min(...samples.map(([, n]) => n)) };
          },
          { from: w.from, to: end },
        );
        if (drawn.frames === 0 || drawn.fewest >= w.full * 0.9) whole++;
        else short.push(`turn ${turn + 1} (${line}): ${drawn.fewest} of ${w.full} cells`);
      }
      const loose = await namedLoose(page);
      run.loose.push(...loose);
      const said = await notice(page);
      console.log(`  ${turn + 1}. ${view.name}: ${line}${said ? ` · notice: ${said.slice(0, 100)}` : ''}${loose.length ? ` · not compressed: ${loose.join(', ')}` : ''} (at ${(at / 1000).toFixed(2)} s)`);
    };
    // A turn takes seconds: one that takes a minute is a page that stopped
    // answering, whose stack is read before the run gives up on it.
    let timer: ReturnType<typeof setTimeout> | undefined;
    // wait: deadline
    const ended = await Promise.race([body().then(() => true), new Promise<false>((done) => (timer = setTimeout(() => done(false), TURN_LIMIT_MS)))]);
    clearTimeout(timer);
    if (!ended) {
      console.log(`  ${turn + 1}. ${name || 'a view'}: ${line} (at ${(at / 1000).toFixed(2)} s) · no answer in ${TURN_LIMIT_MS / 1000} s`);
      console.log(await stuckStack(page));
      console.log(await workerStacks(page));
      // A page waiting on DuckDB: the queries it has out, oldest first.
      const out = await Promise.race([
        page.evaluate(() => [...(globalThis as unknown as { __inflight: Map<number, { at: number; sql: string }> }).__inflight].map(([id, call]) => ({ id, ...call, now: performance.now() }))),
        // wait: deadline
        new Promise<null>((done) => setTimeout(() => done(null), 10_000)),
      ]).catch(() => null);
      if (!out) console.log('    queries out: the page never answered');
      for (const call of out ?? []) console.log(`    query #${call.id} out for ${((call.now - call.at) / 1000).toFixed(1)} s: ${call.sql.replace(/\s+/g, ' ')}`);
      // And the builds, drops, and cancels that led to it.
      // wait: deadline
      const builds = await Promise.race([buildLog(page), new Promise<null>((done) => setTimeout(() => done(null), 10_000))]).catch(() => null);
      for (const call of (builds ?? []).slice(-16)) console.log(`    ${(call.at / 1000).toFixed(2)} s  ${call.what}${call.id !== undefined && !call.what.startsWith('cancel') ? ` #${call.id}` : ''}${call.done ? ` → ${call.outcome} at ${(call.done / 1000).toFixed(2)} s` : ' (no answer)'}`);
      throw new Error(`turn ${turn + 1} (${line}) never ended: the page stopped answering`);
    }
  }
  check('I7 every sort asked on the shown view kept its rows until it landed', short.length === 0, `${whole} of ${measured} whole${short.length ? `; ${short.slice(0, 3).join('; ')}` : ''}`);
  await settle(page);
  if (run.errors.length || (await notices(page)).some((text) => /Out of Memory/.test(text))) await printBuilds(page);
  await verdict(run, 'if-seen', 2);
}

const missing = [X3, ...(only.includes('csv') && !random ? [CSV, SMALL_CSV] : [])].filter((file) => !existsSync(file));
if (missing.length) {
  console.error(`not built: ${missing.join(', ')}. Run \`just tycho drop-files x3.parquet x6.csv\`.`);
  process.exit(1);
}
const browser = await chromium.launch();
const { check, failures, skip, skipped } = makeCheck({ noSkip });
const scenarios: Record<Scenario, { file: string; wait?: boolean; drive: (run: Run) => Promise<void> }> = {
  burst: { file: X3, drive: burstScenario },
  chips: { file: X3, drive: chipsScenario },
  filters: { file: X3, drive: filtersScenario },
  stops: { file: X3, drive: stopsScenario },
  refusals: { file: X3, drive: refusalsScenario },
  closes: { file: X3, drive: closesScenario },
  order: { file: X3, drive: orderScenario },
  replace: { file: X3, drive: replaceScenario },
  csv: { file: SMALL_CSV, wait: false, drive: csvScenario },
};
const outcomes: string[] = [];
// An error's first line, and for Playwright's a timeout's locator (its
// call log's first entry), so a failure names what it waited for.
const firstLines = (error: unknown): string => {
  // Its call log is colored: the codes go first.
  const lines = String((error as Error)?.message ?? error)
    .replace(/\x1b\[[0-9;]*m/g, '')
    .split('\n');
  const waited = lines.find((line) => /^\s*- waiting for /.test(line));
  return lines[0]! + (waited ? ` (${waited.trim().slice(2)})` : '');
};
try {
  for (const name of random ? ['random'] : only) {
    const before = failures();
    const skippedBefore = skipped().length;
    const started = Date.now();
    console.log(`\n== ${name} ==`);
    try {
      if (name === 'random') {
        const run = await open(browser, check, skip, X3);
        await randomSession(run);
        await run.page.context().close();
      } else {
        const { file, wait, drive } = scenarios[name as Scenario];
        const run = await open(browser, check, skip, file, wait ?? true);
        try {
          await drive(run);
        } catch (error) {
          check(`${name} ran to its end`, false, firstLines(error));
          await printBuilds(run.page).catch(() => {});
        }
        await run.page.context().close().catch(() => {});
      }
    } catch (error) {
      check(`${name} ran to its end`, false, firstLines(error));
    }
    // What it didn't take: a pass is evidence only of the steps it took.
    const its = skipped().slice(skippedBefore);
    if (its.length) console.log(`  ${name} skipped ${its.length} step(s):\n${its.map((line) => `    ${line}`).join('\n')}`);
    outcomes.push(`${name}: ${failures() - before ? `FAIL (${failures() - before})` : 'pass'} in ${((Date.now() - started) / 1000).toFixed(0)} s${its.length ? `, ${its.length} step(s) skipped` : ''}`);
  }
} finally {
  await browser.close();
}
console.log(`\n${outcomes.join('\n')}`);
console.log(failures() ? `\nFAIL: ${failures()} check(s)` : '\nPASS');
process.exit(failures() ? 1 : 0);
