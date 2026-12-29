// What the checks of DuckDB's builds share (`sorts.ts`, `interplay.ts`):
// reading DuckDB through the app's bridge, the build log and the queue's
// samples (init scripts, in place before the app), the counted memory
// polled through a run, the command bar and the views list as a visitor
// presses them, and the invariants read once a run settles. Checked from
// DuckDB's side: the list marks only its first task running, so it can't
// show two builds overlapping (`docs/LESSONS.md`: a check read from the
// list couldn't fail).

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { Page } from '@playwright/test';
import { uncompressed } from './compressed.ts';
import { panel } from './panels.ts';

export const TIMEOUT = 60_000;
export const LONG = 300_000;
export const MOD = 'ControlOrMeta';
export const LIST = 'section[aria-label=Views]';
export const MIB = 2 ** 20;

/** A build's held plus its peak must fit under it: read from the app. */
export const PEAK_LINE_MIB = (() => {
  const source = readFileSync(join(import.meta.dirname, '../crate/src/peak.rs'), 'utf8');
  const limit = Number(source.match(/pub const DUCKDB_LIMIT: u64 = (\d+) \* MIB;/)?.[1]);
  const room = Number(source.match(/pub const PEAK_LINE: u64 = DUCKDB_LIMIT - (\d+) \* MIB;/)?.[1]);
  if (!limit || !room) throw new Error("couldn't read the peak's line from crate/src/peak.rs");
  return limit - room;
})();

/** How long the app holds a sort before it takes its turn. */
export const HOLD_MS = (() => {
  const source = readFileSync(join(import.meta.dirname, '../crate/src/workbench.rs'), 'utf8');
  const ms = Number(source.match(/const SORT_HOLD: std::time::Duration = std::time::Duration::from_millis\((\d+)\);/)?.[1]);
  if (!ms) throw new Error("couldn't read the sort's hold from crate/src/workbench.rs");
  return ms;
})();

/** What the load, an admission, and the meter count (`crate/src/holds.rs`'
 *  `HELD_SQL`): every block DuckDB holds, in its memory or spilled. */
export const HELD_SQL = (() => {
  const sql = readFileSync(join(import.meta.dirname, '../crate/src/holds.rs'), 'utf8').match(/pub const HELD_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read HELD_SQL from crate/src/holds.rs");
  return sql;
})();

/** What DuckDB holds in its own memory alone, nothing spilled (the engine's
 *  `seiza_duckdb::sql::MEMORY_SQL`). */
export const MEMORY_SQL = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return sql;
})();

/** Why a CSV still loading is neither filtered nor sorted (`table::still_loading`). */
export const LOADING = (() => {
  const source = readFileSync(join(import.meta.dirname, '../crate/src/table.rs'), 'utf8');
  const said = source.match(/pub fn still_loading\(step: &str\) -> String \{\s*format!\("([^"]+)"\)/)?.[1];
  const step = source.match(/pub const SORT_AND_FILTER: &str = "([^"]+)";/)?.[1];
  if (!said || !step) throw new Error("couldn't read still_loading and SORT_AND_FILTER from crate/src/table.rs");
  return said.replace('{step}', step);
})();

export const TABLES_BYTES = "SELECT coalesce(sum(memory_usage_bytes + temporary_storage_bytes) FILTER (WHERE tag = 'IN_MEMORY_TABLE'), 0)::BIGINT FROM duckdb_memory()";
export const OPEN_TABLES = "SELECT string_agg(table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_view'";
/** Words only DuckDB uses: a refusal in them isn't Tycho's. */
export const DUCKDB_WORDS = /Out of Memory|Error:|Exception|INTERNAL|TransactionContext|Catalog Error|Binder Error|Conflict|Invalid Input/;

export interface Task {
  id: number;
  kind: 'group' | 'allRows' | 'duplicates' | 'sort' | 'filter';
  view: number;
  label: string;
  running: boolean;
  stopping?: boolean;
  stoppable?: boolean;
  making?: boolean;
}
export interface Built {
  id: number;
  index: string | null;
  /** A parked view's filter's index, built and held until it's shown. */
  finished: string | null;
  /** Rows asked with a sort: their index, held until they land with its copy. */
  waiting: string[];
  /** Its sort's copy once built: two views reading one name it alike. */
  copy: string | null;
  /** Its sort's copy while it builds or waits its turn. */
  building: string | null;
  groups: string | null;
  sorting: boolean;
  sort: string | null;
}
export interface Listed {
  id: number;
  name: string;
  kind?: 'rows' | 'group';
  current: boolean;
  fixed?: boolean;
  size?: string | null;
}
export type CheckGlobal = {
  __tychoBridge?: { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array> };
  __tychoView?: { source: { name: string }; columns: { name: string }[]; sort?: { column: string; direction?: string } | null; filters?: unknown[] } | null;
  __tychoViews?: { views: Listed[]; tasks: Task[] };
  __tychoWorkbench?: { status?: string | null; notice?: { text?: string } | string | null; ingest?: string | null };
  __tychoBuilt?: { views: Built[] };
};
/** What the queue held at one moment, and each parked view whose sort
 *  builds or waits. */
interface Sample {
  at: number;
  tasks: Task[];
  parkedSorting: number[];
  /** Each sorting view's copy, by view: views sharing one name it alike. */
  copies: Record<number, string | null>;
}
export interface Call {
  at: number;
  what: string;
  id?: number;
  done?: number;
  outcome?: string;
  /** The statement's start, for a table no view names. */
  sql?: string;
}

export type Check = (what: string, ok: boolean, detail: string) => void;
/** A step not taken, `why` said: a build ended before its press. A guard
 *  that skips hides the fault it guards, so each is kept for the run's
 *  verdict, and a fault's `reproduction` skipped fails under `noSkip`. */
export type Skip = (what: string, why: string, reproduction?: boolean) => void;
/** A check that counts its failures, and the steps it skipped. */
export function makeCheck({ noSkip = false } = {}): { check: Check; failures: () => number; skip: Skip; skipped: () => string[] } {
  let failed = 0;
  const skips: string[] = [];
  const check: Check = (what, ok, detail) => {
    if (!ok) failed++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  };
  return {
    check,
    failures: () => failed,
    skip: (what, why, reproduction = false) => {
      skips.push(`${what}: ${why}${reproduction ? " (a fault's reproduction)" : ''}`);
      if (reproduction && noSkip) check(`${what} (--no-skip)`, false, `skipped: ${why}`);
      else console.log(`skip ${what}: ${why}`);
    },
    skipped: () => [...skips],
  };
}

/** Ids the app's own queries never use. */
let nextId = 900_000;
/** Sends `sql` through the app's bridge: null, or the error's message. */
export async function send(page: Page, sql: string): Promise<string | null> {
  return page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++] as const,
  );
}
/** The one value `sql` selects, as text: it comes back in the message of
 *  an `error()` DuckDB raises with it (nothing here decodes Arrow). */
export async function read(page: Page, sql: string): Promise<string> {
  const message = await send(page, `SELECT error('tycho-read:' || coalesce((${sql})::VARCHAR, '') || ':tycho-end')`);
  const value = message?.match(/tycho-read:([\s\S]*?):tycho-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read "${sql}": ${message}`);
  return value;
}
export const counted = async (page: Page): Promise<number> => Math.round(Number(await read(page, HELD_SQL)) / MIB);
export const openTables = async (page: Page): Promise<string[]> => (await read(page, OPEN_TABLES)).split(',').filter(Boolean);

/** Opens the command bar. A press while a menu or the bar is still
 *  closing opens nothing: pressed again. */
export async function openBar(page: Page, what: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) return;
    if (tries === 5) throw new Error(`the command bar didn't open for ${what}`);
  }
}
/** Types `line` into the command bar and runs it. */
export async function command(page: Page, line: string): Promise<void> {
  await openBar(page, `"${line}"`);
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar closed or its answer shown)
  await page.waitForTimeout(200);
  // An answer keeps the bar open.
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}
/** Until no task runs, no index is counted, and nothing filters or sorts. */
export async function idle(page: Page): Promise<void> {
  // wait: to convert (the step's work begun: a task queued or a status)
  await page.waitForTimeout(500);
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      return g.__tychoViews!.tasks.length === 0 && !/Counting|Filtering/.test(count) && !/Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
    },
    null,
    { timeout: LONG },
  );
  // wait: to convert (the drops after a task sent: the log quiet)
  await page.waitForTimeout(1500);
}
/** Idle, and every view's sort settled, parked ones too. */
export async function settle(page: Page): Promise<void> {
  await idle(page);
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoBuilt!.views.every((view) => !view.sorting), null, { timeout: LONG, polling: 500 });
  // wait: to convert (the drops after a sort sent: the log quiet)
  await page.waitForTimeout(2000);
}
export const notice = (page: Page) => page.evaluate(() => document.querySelector('[data-notice-text]')?.textContent ?? '');
export const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
export const tasks = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks);
export const builtViews = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
export const shownSort = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.sort?.column ?? null);
export const pageNow = (page: Page) => page.evaluate(() => performance.now());

/** Until GPUI has the keys again after a view switch: the switch focuses
 *  the shown table, but its hidden input takes the page's focus only at
 *  GPUI's next frame, which builds answering can hold back past 100 ms. A
 *  command bar opened before it closes under its typing, the line going to
 *  the canvas. Given up after 2 s:
 *  a switch that focuses nothing goes on. */
export async function switched(page: Page): Promise<void> {
  await page.waitForFunction(() => document.activeElement?.matches('body > textarea') ?? false, null, { timeout: 2000 }).catch(() => {});
}
export async function show(page: Page, id: number): Promise<void> {
  const shown = (await views(page)).find((view) => view.current)?.id === id;
  await page.click(`#views li[data-view="${id}"] button`);
  await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, id, { timeout: TIMEOUT });
  if (!shown) await switched(page);
}
/** A view from the list's New view: a duplicate of the shown one, or a new
 *  view of all rows. Shown once it's made. */
export async function newView(page: Page, which: 'duplicate' | 'all rows'): Promise<Listed> {
  const before = (await views(page)).length;
  await page.click(`${LIST} [data-new-view]`);
  await page.locator('[data-plus-menu] [role=menuitem]').nth(which === 'duplicate' ? 2 : 3).click();
  await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, before + 1, { timeout: TIMEOUT });
  await switched(page);
  return (await views(page)).find((view) => view.current)!;
}
/** Closes a view from its row's menu: Close, or for a view a task is
 *  making, its one item, "Stop reading …". */
export async function closeView(page: Page, id: number): Promise<void> {
  const shown = (await views(page)).find((view) => view.current)?.id === id;
  await page.click(`#views li[data-view="${id}"] [data-view-menu]`);
  await page.waitForSelector('[data-row-menu]', { timeout: TIMEOUT });
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: /^(Close|Stop reading)/ }).first().click();
  await page.waitForSelector('[data-row-menu]', { state: 'detached', timeout: TIMEOUT });
  await page.waitForFunction((id) => !(globalThis as CheckGlobal).__tychoViews!.views.some((view) => view.id === id), id, { timeout: TIMEOUT });
  if (shown) await switched(page);
}
/** Close all, from the Engine tab, asked and answered. Nothing to close:
 *  nothing pressed. */
export async function closeAll(page: Page): Promise<void> {
  if ((await views(page)).length < 2) return;
  if (!(await page.$('#engine'))) await page.click(`${LIST} [data-memory]`);
  await page.waitForSelector('#engine [data-close-all]', { timeout: TIMEOUT });
  await page.click('#engine [data-close-all]');
  await page.locator('#engine [data-close-all-ask] button', { hasText: /^Close/ }).click();
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 1, null, { timeout: TIMEOUT });
}
/** A task stopped from the top bar's list, by its id. False if it left the
 *  list before its Stop could be pressed. */
export async function stopTask(page: Page, id: number): Promise<boolean> {
  if (!(await page.locator('#tasks').isVisible().catch(() => false))) {
    // A locator, not a handle: the top bar draws the button again as the
    // queue moves.
    const opened = await page.locator('header [data-tasks]').click({ timeout: 3000 }).then(
      () => true,
      () => false,
    );
    if (!opened) return false;
  }
  const stop = page.locator(`#tasks [data-task="${id}"] [data-task-stop]`);
  const there = await stop.waitFor({ timeout: 3000 }).then(
    () => true,
    () => false,
  );
  if (!there) return false;
  // The task can leave the list between its Stop's drawing and the press;
  // a Stop still drawn that can't be pressed (covered, disabled) is a
  // fault, not a skip. (One listed stopping draws none.)
  const pressed = await stop.click({ timeout: 3000 }).then(
    () => true,
    () => false,
  );
  if (!pressed && (await stop.count()) > 0) {
    throw new Error(`task ${id}'s Stop is drawn and can't be pressed`);
  }
  return pressed;
}
/** A header's arrow drawn whole on the canvas, at the page's pixels, read
 *  from the shown view's layout. Every table publishes to the one layout
 *  probe, and the table shown publishes it again at its next frame: one
 *  that isn't the shown view's (its columns, their order, widths, or hidden
 *  flags, as `__tychoView` has them) past 10 s fails: the switch's frame
 *  waits on builds answering, though `switched` waits for it first. */
export async function arrows(page: Page): Promise<{ name: string; x: number; y: number }[]> {
  const read = () =>
    page.evaluate(() => {
      type Column = { name: string; x: number; width: number; hidden?: boolean; arrow?: { x: number; width: number } | null };
      const probe = (globalThis as unknown as { __tychoTableLayout?: { left: number; top: number; rowHeight: number; pinned?: number; columns: Column[] } }).__tychoTableLayout;
      const view = (globalThis as unknown as { __tychoView?: { pinned?: number; columns: { name: string; width?: number; hidden?: boolean }[] } | null }).__tychoView;
      const canvas = document.querySelector('#table-slot canvas')?.getBoundingClientRect();
      // No file open: no arrow to press.
      if (!view) return { mine: true, at: [], seen: '' };
      if (!probe || !canvas) return { mine: false, at: [], seen: 'no layout' };
      const columns = view.columns;
      // Views of one file name the same columns: their widths, hidden
      // flags, and pinned count tell them apart. (No check here scrolls
      // sideways, so a column's place is its `x`.)
      const mine =
        (probe.pinned ?? 0) === (view.pinned ?? 0) &&
        probe.columns.length === columns.length &&
        probe.columns.every((column, place) => {
          const shown = columns[place]!;
          return (
            column.name === shown.name &&
            !!column.hidden === !!shown.hidden &&
            (shown.width === undefined || shown.hidden || Math.abs(column.width - shown.width) < 0.5)
          );
        });
      const seen = `${probe.pinned ?? 0} pinned: ` + probe.columns.map((column) => `${column.name}${column.hidden ? ' (hidden)' : ''} ${column.width}`).join(', ');
      const at = probe.columns
        .filter((c) => !c.hidden && c.arrow && c.x + c.arrow.x + c.arrow.width < canvas.width - 40)
        .map((c) => ({ name: c.name, x: canvas.left + probe.left + c.x + c.arrow!.x + c.arrow!.width / 2, y: canvas.top + probe.top - probe.rowHeight / 2 }));
      return { mine, at, seen };
    });
  const until = Date.now() + 10_000;
  for (;;) {
    const { mine, at, seen } = await read();
    if (mine) return at;
    if (Date.now() > until) throw new Error(`the layout probe isn't the shown view's 10 s on: ${seen}`);
    // wait: poll
    await page.waitForTimeout(100);
  }
}

export function rng(seed: number): () => number {
  let state = seed >>> 0 || 1;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 2 ** 32;
  };
}

/** What DuckDB holds, as an admission counts it, read every 250 ms until
 *  stopped: its highest, and when. A reading sent during a build waits for
 *  one of its slices; a build's commit holds every reading for a moment. */
export function watchMemory(page: Page): () => Promise<{ most: number; at: number; readings: number; pageAt: number }> {
  let going = true;
  let most = 0;
  let at = 0;
  // The page's clock as the highest was sent, to match the build log's.
  let pageAt = 0;
  let readings = 0;
  const start = Date.now();
  const loop = (async () => {
    while (going) {
      const sent = Date.now();
      // The page's clock as it's sent: a reading during a build waits for
      // one of its slices, and its answer can come seconds later.
      const sentAt = await page.evaluate(() => performance.now()).catch(() => 0);
      const counted = Number(await read(page, `SELECT (${HELD_SQL}) // 1048576`).catch(() => 'NaN'));
      if (Number.isFinite(counted)) {
        readings++;
        if (counted > most) {
          [most, at] = [counted, (Date.now() - start) / 1000];
          pageAt = sentAt;
        }
      }
      const wait = 250 - (Date.now() - sent);
      // wait: fixed, a reading every 250 ms, as the app polls
      if (wait > 0) await new Promise((done) => setTimeout(done, wait));
    }
  })();
  return async () => {
    going = false;
    await loop;
    return { most, at, readings, pageAt };
  };
}

/** Every `CREATE`, `DROP`, and cancel the app sends, with when it answered
 *  and how, into `__builds` (an init script). */
export function logBuilds(): void {
  type Call = { at: number; what: string; id?: number; done?: number; outcome?: string; sql?: string };
  const g = globalThis as unknown as { __tychoBridge?: { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>; cancel(id: number): void }; __builds: Call[]; __inflight: Map<number, { at: number; sql: string }> };
  g.__builds = [];
  // Every query out, built or not: a page waiting on DuckDB names it.
  g.__inflight = new Map();
  let bridge: unknown;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<typeof g.__tychoBridge>) {
      const { query, cancel } = given;
      given.query = (...args) => {
        const [sql, id] = args;
        const out = { at: performance.now(), sql: sql.slice(0, 300) };
        g.__inflight.set(id, out);
        const settled = (answer: Promise<Uint8Array>) => {
          const gone = () => g.__inflight.get(id) === out && g.__inflight.delete(id);
          answer.then(gone, gone);
          return answer;
        };
        const built = /^(CREATE TABLE tycho_view\.\S+|DROP TABLE IF EXISTS tycho_view\.\S+)/.exec(sql)?.[1];
        if (!built) return settled(query.apply(given, args));
        const call: Call = { at: performance.now(), what: built.replace(' IF EXISTS', '').replace('tycho_view.', ''), id, sql: sql.slice(0, 240) };
        g.__builds.push(call);
        const answer = settled(query.apply(given, args));
        answer.then(
          () => ((call.done = performance.now()), (call.outcome = 'ok')),
          (error: unknown) => ((call.done = performance.now()), (call.outcome = String((error as Error)?.message ?? error).slice(0, 80))),
        );
        return answer;
      };
      given.cancel = (id) => {
        g.__builds.push({ at: performance.now(), what: `cancel ${id}`, id });
        return cancel.call(given, id);
      };
      bridge = given;
    },
  });
}
export const buildLog = (page: Page) => page.evaluate(() => (globalThis as unknown as { __builds: Call[] }).__builds);
/** The `CREATE`s the build log holds since `at` (the page's clock). */
export async function createsSince(page: Page, at: number): Promise<string[]> {
  return (await buildLog(page)).filter((call) => call.at >= at && call.what.startsWith('CREATE')).map((call) => call.what.replace('CREATE TABLE ', ''));
}
export async function printBuilds(page: Page): Promise<void> {
  for (const call of await buildLog(page)) {
    console.log(`    ${(call.at / 1000).toFixed(2).padStart(7)} s  ${call.what}${call.id !== undefined && !call.what.startsWith('cancel') ? ` #${call.id}` : ''}${call.done ? ` → ${call.outcome} at ${(call.done / 1000).toFixed(2)} s` : ''}`);
  }
}

/** Samples the queue every 100 ms into `__taskSamples`, and each notice
 *  shown into `__notices` (an init script). */
export function sampleTasks(): void {
  type G = { __tychoViews?: { views: { id: number; current: boolean }[]; tasks: { id: number; kind: string; view: number; label: string; running: boolean; stopping?: boolean }[] }; __tychoBuilt?: { views: { id: number; sorting: boolean; building?: string | null }[] }; __taskSamples: unknown[]; __notices: string[] };
  const g = globalThis as unknown as G;
  g.__taskSamples = [];
  g.__notices = [];
  let last = '';
  setInterval(() => {
    const said = document.querySelector('[data-notice-text]')?.textContent ?? '';
    if (said && said !== last) g.__notices.push(said);
    last = said;
    const listed = g.__tychoViews;
    const built = g.__tychoBuilt;
    if (!listed || !built) return;
    const current = listed.views.find((view) => view.current)?.id;
    g.__taskSamples.push({
      at: performance.now(),
      tasks: listed.tasks.map(({ id, kind, view, label, running, stopping }) => ({ id, kind, view, label, running, stopping })),
      parkedSorting: built.views.filter((view) => view.sorting && view.id !== current).map((view) => view.id),
      copies: Object.fromEntries(built.views.filter((view) => view.sorting).map((view) => [view.id, view.building ?? null])),
    });
    if (g.__taskSamples.length > 200_000) g.__taskSamples.splice(0, 100_000);
  }, 100);
}
export const notices = (page: Page) => page.evaluate(() => (globalThis as unknown as { __notices: string[] }).__notices);

/** I1: no `CREATE` in `tycho_view` sent before the one before it answered,
 *  a canceled one's answer included. */
export async function checkOneAtATime(page: Page, check: Check, least = 1): Promise<void> {
  const creates = (await buildLog(page)).filter((call) => call.what.startsWith('CREATE')).sort((a, b) => a.at - b.at);
  const overlaps: string[] = [];
  for (let n = 1; n < creates.length; n++) {
    const [before, next] = [creates[n - 1]!, creates[n]!];
    if (before.done === undefined || next.at < before.done) overlaps.push(`${next.what} at ${(next.at / 1000).toFixed(2)} s, ${before.what} ${before.done === undefined ? 'unanswered' : `answered at ${(before.done / 1000).toFixed(2)} s`}`);
  }
  const samples = await page.evaluate(() => (globalThis as unknown as { __taskSamples?: Sample[] }).__taskSamples ?? []);
  const kinds = new Set(samples.flatMap((sample) => sample.tasks.map((task) => task.kind)));
  check('I1 one build at a time in DuckDB', creates.length >= least && overlaps.length === 0, `${creates.length} CREATEs, ${overlaps.length} overlapping${overlaps.length ? `: ${overlaps.slice(0, 3).join('; ')}` : ''}; kinds queued: ${[...kinds].join(', ') || 'none'}`);
}

/** I2: the list against the builds. Every `CREATE` in flight has a task
 *  listed running or stopping, a canceled one until DuckDB answers its
 *  cancel (the samples 200 ms inside each end, so a publish's lag isn't
 *  read as a gap); and each parked view whose sort builds or waits has its
 *  sort's task listed, or another view reading its copy has (missing past
 *  the sort's hold plus 300 ms fails). `parked` false skips the second;
 *  `'if-seen'` says and skips it where no view was sorted while parked
 *  (a short or unlucky random session), through `skip` where one is kept. */
export async function checkListed(page: Page, check: Check, parked: boolean | 'if-seen', skip: Skip = (what, why) => console.log(`skip ${what}: ${why}`)): Promise<void> {
  const samples = await page.evaluate(() => (globalThis as unknown as { __taskSamples: Sample[] }).__taskSamples);
  const calls = await buildLog(page);
  const end = samples.at(-1)?.at ?? 0;
  const gaps: string[] = [];
  let read = 0;
  for (const call of calls.filter((call) => call.what.startsWith('CREATE'))) {
    const canceled = calls.find((other) => other.what.startsWith('cancel') && other.id === call.id);
    const inside = samples.filter((sample) => sample.at > call.at + 200 && sample.at < (call.done ?? end) - 200);
    read += inside.length;
    const bare = inside.filter((sample) => !sample.tasks.some((task) => task.running || task.stopping));
    if (bare.length) gaps.push(`${call.what}${canceled ? ` (canceled at ${(canceled.at / 1000).toFixed(2)} s)` : ''}: none listed at ${(bare[0]!.at / 1000).toFixed(2)} s, ${bare.length} sample(s)`);
  }
  check('I2 every build in flight has its task listed, a canceled one until DuckDB answers', gaps.length === 0, `${read} samples inside builds${gaps.length ? `; ${gaps.slice(0, 3).join('; ')}` : ''}`);
  if (!parked) return;
  let missed = 0;
  let seen = 0;
  const since = new Map<number, number>();
  for (const sample of samples) {
    const listed = (view: number) => sample.tasks.some((task) => task.kind === 'sort' && task.view === view);
    const copy = (view: number) => sample.copies[view];
    const now = sample.parkedSorting.filter((view) => !listed(view) && !Object.keys(sample.copies).some((other) => Number(other) !== view && copy(view) !== null && copy(Number(other)) === copy(view) && listed(Number(other))));
    seen += sample.parkedSorting.length;
    for (const view of [...since.keys()]) if (!now.includes(view)) since.delete(view);
    for (const view of now) {
      if (!since.has(view)) since.set(view, sample.at);
      else if (sample.at - since.get(view)! > HOLD_MS + 300) {
        missed++;
        since.set(view, Infinity);
      }
    }
  }
  if (parked === 'if-seen' && seen === 0) {
    skip("I2 a parked view's sort is in the tasks' list", 'no view was sorted while parked');
    return;
  }
  check("I2 a parked view's sort is in the tasks' list while it builds or waits", seen > 0 && missed === 0, `${seen} parked sorts sampled, ${missed} missing past the hold`);
}

/** Each table a view names whose segments aren't all persistent, as
 *  `name n/m`, once no task of its view is listed (a build's turn ends
 *  after the checkpoint that compresses it). One dropped meanwhile is
 *  passed over. */
export async function namedLoose(page: Page): Promise<string[]> {
  const named = await page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const busy = new Set(g.__tychoViews!.tasks.map((task) => task.view));
    return g.__tychoBuilt!.views.filter((view) => !busy.has(view.id)).flatMap((view) => [view.copy, view.index, view.finished, ...view.waiting, view.groups]).filter((name): name is string => !!name);
  });
  const found: string[] = [];
  for (const table of new Set(named)) {
    const kept = await read(page, `SELECT count(*) FILTER (WHERE NOT persistent) || '/' || count(*) FROM pragma_storage_info('${table}')`).catch(() => null);
    if (kept && !kept.startsWith('0/')) found.push(`${table.replace(/^tycho_view\./, '')} ${kept}`);
  }
  return found;
}

/** I6: every copy and index has a size, said once: on the first view in
 *  the list that holds it (`__tychoViews`' `size`, from the tables' gain
 *  over its build), and not on a later reader of a shared copy with no
 *  index of its own. */
export async function checkSizes(page: Page, check: Check, least = 0): Promise<void> {
  const [built, listed] = await page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    return [g.__tychoBuilt!.views, g.__tychoViews!.views] as const;
  });
  const of = (id: number) => built.find((view) => view.id === id);
  const copies = [...new Set(built.map((view) => view.copy).filter((copy): copy is string => !!copy))];
  const said = copies.map((copy) => {
    const readers = listed.filter((view) => of(view.id)?.copy === copy);
    // A reader with a table of its own says its size, not the copy's.
    const others = readers.slice(1).filter((view) => !of(view.id)?.index && !of(view.id)?.finished && !of(view.id)?.waiting?.length && view.size);
    return { table: copy.replace(/^tycho_view\./, ''), sizes: readers.map((view) => view.size ?? null), first: readers[0]?.size ?? null, others: others.length };
  });
  // Every other table a view holds: its index, one finished while parked,
  // rows waiting to land. Each one's view says a size.
  const indexes = listed.flatMap((view) => {
    const held = of(view.id);
    return [held?.index, held?.finished, ...(held?.waiting ?? [])]
      .filter((name): name is string => !!name && name !== held?.copy)
      .map((name) => ({ table: name.replace(/^tycho_view\./, ''), sizes: [view.size ?? null], first: view.size ?? null, others: 0 }));
  });
  const all = [...said, ...indexes];
  // The list says a size from 1 MiB: a table under it (its blocks, 256 KiB
  // each, counted) has none to say.
  const small = new Set<string>();
  for (const table of all.filter((table) => !table.first)) {
    const blocks = Number(await read(page, `SELECT count(DISTINCT block_id) FROM pragma_storage_info('tycho_view.${table.table}')`).catch(() => 'NaN'));
    if (blocks * 256 * 1024 < MIB) small.add(table.table);
  }
  const wrong = all.filter((table) => (!table.first && !small.has(table.table)) || table.others > 0);
  check('I6 every copy and index has a size, said once', copies.length >= least && wrong.length === 0, all.map((table) => `${table.table} ${table.sizes.map((size) => size ?? 'none').join('/')}${small.has(table.table) ? ' (under 1 MiB)' : ''}`).join(', ') || 'nothing held');
}

/** I3 and I4, once a run settles: every table in `tycho_view` is one a
 *  view names and every one named is there; each view of rows with a sort
 *  names its copy (a parked view holding an index built while parked
 *  shown first, `landHeld`, since its rows and copy land only then); each
 *  table, and each of a file's chunks, stored compressed, read before the
 *  checkpoint, which then runs. */
/** A copy of ×3, compressed, is ~150 MiB; an index of it under 16. */
const X3_COPY_MIB = 160;
const X3_OTHER_MIB = 16;
/** Before a run's invariants are read: a parked view whose index was built
 *  while it was parked holds it (`finished`) and gets its rows, and its
 *  sort's copy with them, only when it's shown again; shown here, so I3
 *  reads its copy and never passes over it, then the view shown before, so what follows reads the
 *  same page. Ahead of I1 and I2, which judge the builds this starts too.
 *  A refusal said meanwhile is the check's own doing: each view's, for
 *  I3's line (`checkHeld`), told by the notices said since (`__notices`),
 *  never by its words, which may be those of one already up. */
export async function landHeld(page: Page): Promise<Map<number, string>> {
  const refusals = new Map<number, string>();
  const before = await views(page);
  const rowsOf = new Set(before.filter((view) => view.kind !== 'group').map((view) => view.id));
  const held = (await builtViews(page)).filter((view) => rowsOf.has(view.id) && view.sort && !view.copy && view.finished);
  for (const view of held) {
    console.log(`  view ${view.id}: sort ${view.sort}, its index held parked (${view.finished}): shown, for its copy`);
    const said = (await notices(page)).length;
    await show(page, view.id);
    await settle(page);
    const since = (await notices(page)).slice(said);
    if (since.length) refusals.set(view.id, since.join(' / '));
  }
  const wasShown = before.find((view) => view.current)?.id;
  if (held.length && wasShown !== undefined) {
    await show(page, wasShown);
    await settle(page);
  }
  return refusals;
}
export async function checkHeld(page: Page, check: Check, refusals = new Map<number, string>()): Promise<void> {
  const open = await openTables(page);
  const built = await builtViews(page);
  const listed = await views(page);
  const named = new Set(built.flatMap((view) => [view.index, view.finished, ...view.waiting, view.copy, view.groups]).filter((name): name is string => !!name).map((name) => name.replace(/^tycho_view\./, '')));
  for (const view of built) console.log(`  view ${view.id}: sort ${view.sort ?? 'none'}, copy ${view.copy ?? 'none'}, index ${view.index ?? 'none'}${view.finished ? `, held parked ${view.finished}` : ''}${view.waiting.length ? `, rows waiting ${view.waiting.join(' and ')}` : ''}, groups ${view.groups ?? 'none'}`);
  console.log(`  tycho_view: ${open.join(', ') || 'none'}`);
  const strays = open.filter((table) => !named.has(table));
  const missing = [...named].filter((table) => !open.includes(table));
  if (strays.length) {
    // Where each came from: the views by name, and its builds and drops.
    console.log(`  views: ${listed.map((view) => `${view.id} ${view.name}`).join('; ')}`);
    const log = await buildLog(page);
    for (const table of strays) {
      for (const call of log.filter((call) => call.what.endsWith(` ${table}`) || (call.what.startsWith('cancel') && log.some((other) => other.id === call.id && other.what.endsWith(` ${table}`))))) {
        console.log(`    ${(call.at / 1000).toFixed(2)} s  ${call.what}${call.done ? ` → ${call.outcome} at ${(call.done / 1000).toFixed(2)} s` : ''}${call.sql ? `\n      ${call.sql.replace(/\s+/g, ' ')}` : ''}`);
      }
    }
  }
  check('I3 every table in tycho_view is one a view names, and every one named is there', strays.length === 0 && missing.length === 0, `${strays.length ? `strays ${strays.join(', ')}` : ''}${missing.length ? ` missing ${missing.join(', ')}` : ''}`.trim());
  const rows = new Set(listed.filter((view) => view.kind !== 'group').map((view) => view.id));
  const uncopied = built.filter((view) => rows.has(view.id) && view.sort && !view.copy);
  check('I3 every view of rows with a sort names its copy', uncopied.length === 0, uncopied.map((view) => `view ${view.id} by ${view.sort}${refusals.has(view.id) ? ` (shown by the check for its copy, which said: ${refusals.get(view.id)})` : ''}`).join(', '));
  const { loose } = await uncompressed((sql) => read(page, sql));
  check("I4 every table is stored compressed, the file's own among them", loose.length === 0, loose.join(', '));
  // On ×3, what the tables hold is no more than what they are.
  const source = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.source.name ?? '');
  if (source === 'asteroids-x3.parquet') {
    const copied = new Set(built.map((view) => view.copy).filter((name): name is string => !!name));
    const other = new Set(built.flatMap((view) => [view.index, view.finished, view.groups]).filter((name): name is string => !!name));
    // Rows waiting to land hold an index (one column, its rows' numbers)
    // and, once built, their copy (every column).
    for (const table of new Set(built.flatMap((view) => view.waiting))) {
      const name = table.replace(/^tycho_view\./, '');
      const columns = Number(await read(page, `SELECT count(*) FROM duckdb_columns() WHERE database_name = 'tycho_view' AND table_name = '${name}'`));
      (columns > 1 ? copied : other).add(table);
    }
    const [copies, others] = [copied.size, other.size];
    const tables = Number(await read(page, TABLES_BYTES));
    const most = (copies * X3_COPY_MIB + others * X3_OTHER_MIB + 16) * MIB;
    check("I4 the in-memory tables are no more than the views' tables", tables <= most, `${Math.round(tables / MIB)} MiB for ${copies} cop${copies === 1 ? 'y' : 'ies'} and ${others} other table(s), at most ${Math.round(most / MIB)}`);
  }
  const checkpoint = await send(page, 'CHECKPOINT tycho_view');
  check('I4 CHECKPOINT tycho_view runs (no write transaction left open)', checkpoint === null, checkpoint ?? '');
}

/** I5's words: no notice and no log entry in DuckDB's words. The log's
 *  entries are read from its panel, opened for it. */
export async function checkWords(page: Page, check: Check, errors: string[]): Promise<void> {
  const said = await notices(page);
  const duckdbs = said.filter((text) => DUCKDB_WORDS.test(text));
  const admitted = said.filter((text) => /while it builds/.test(text));
  check("I5 no refusal in DuckDB's words in a notice", duckdbs.length === 0, duckdbs[0]?.slice(0, 160) ?? `${said.length} notice(s)${admitted.length ? `, ${admitted.length} at a build's admission` : ''}`);
  if (said.length) console.log(`  notices: ${[...new Set(said)].map((text) => text.slice(0, 100)).join(' | ')}`);
  await panel(page, 'log', true);
  await page.waitForSelector('#log', { timeout: TIMEOUT }).catch(() => {});
  // wait: to convert (the log's entries listed)
  await page.waitForTimeout(500);
  const entries = await page.evaluate(() => [...document.querySelectorAll('#log li[data-entry]')].map((entry) => entry.textContent ?? ''));
  const raw = entries.filter((text) => DUCKDB_WORDS.test(text));
  check("I5 no log entry in DuckDB's words", raw.length === 0, raw[0]?.slice(0, 160) ?? `${entries.length} entries`);
  check('I5 no page or console errors', errors.length === 0, errors.slice(0, 3).join(' | '));
}
