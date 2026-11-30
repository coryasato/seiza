// Whether the Engine tab says what each view holds once sorts pile up
// (found on `asteroids-x3.parquet`: five views made by sorting and
// duplicating, the tab listed three). By hand, in Chromium,
// since it needs the ~100 MB file (`just tycho drop-files x3.parquet`).
//
// All rows sorted, then New view → Duplicate and the copy sorted by
// another column, again and again: with `--wait`, each sort's copy built
// before the next duplicate; without it (the default), the duplicate made
// while the sort before it is still building. Sorts go on until DuckDB's
// budget refuses one, or `--views n` views (12 by default) are made. Then,
// once nothing builds:
// 1. Every table in `tycho_view` is a view's, and every view the tab
//    lists with a sort's copy has its copy there.
// 2. Every view with a copy in `tycho_view` is in the tab.
// 3. Each view, shown in turn: one whose sort is still in its controller
//    has its copy (else its pages would fail), and one with no copy has
//    no sort, or says why.
// 4. The tab lists every view the list has, in its order, and its Close
//    all asks about every view but All rows.
// 5. No sort is refused by DuckDB's own memory limit ("Out of Memory
//    Error"): sorts take turns, each admitted only if its estimated peak
//    fits beside what's held (`crate/src/peak.rs`), so about six copies
//    of ×3 are built where ten started, the rest refused in Tycho's words.
//    DuckDB's counted memory, polled every 250 ms throughout, never passes
//    the peak's line, and every view holding a copy has a size.
// 6. A sort refused while its view is parked holds nothing, a duplicate
//    of its view starts with no sort, and its view, shown, has no sort
//    and says why. Only where memory filled: the
//    default, past ten copies of ×3.
// Every sort settles once the shown view is idle, parked ones too
// (`globalThis.__tychoBuilt`).
//
// Every build is a task in one queue (`crate/src/task.rs`): every
// `--random` run logs each build and samples the tasks every 100 ms, and
// no `CREATE` in `tycho_view` is sent before the one before it answered,
// across sorts, indexes, and groupings. With `--burst`, too, a parked
// view whose sort builds or waits has its sort's task in the list
// (missing from two samples in a row fails), and a grouping started
// together with a sort, then with a filter, is one running and one
// waiting (said and skipped where the first was done before the second
// was asked).
//
// Usage: node apps/tycho/perf/sorts.ts [url] [file.parquet] [--wait] [--views n] [--random [seed] [--rounds n] [--pace ms] [--burst]]

import { existsSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const file = process.argv.slice(2).find((arg) => arg.endsWith('.parquet')) ?? join(import.meta.dirname, '../data/drop/asteroids-x3.parquet');
const wait = process.argv.includes('--wait');
const most = process.argv.includes('--views') ? Number(process.argv[process.argv.indexOf('--views') + 1]) : 12;
const random = process.argv.includes('--random');
const seed = random ? Number(process.argv[process.argv.indexOf('--random') + 1]) || 1 : 0;
const burst = process.argv.includes('--burst');
const pace = process.argv.includes('--pace') ? Number(process.argv[process.argv.indexOf('--pace') + 1]) : 2500;
const rounds = process.argv.includes('--rounds') ? Number(process.argv[process.argv.indexOf('--rounds') + 1]) : 40;
const TIMEOUT = 60_000;
const LONG = 300_000;
const MOD = 'ControlOrMeta';
const LIST = 'section[aria-label=Views]';
/** A build's held plus its peak must fit under it: read from the app. */
const PEAK_LINE_MIB = (() => {
  const source = readFileSync(join(import.meta.dirname, '../crate/src/peak.rs'), 'utf8');
  const limit = Number(source.match(/pub const DUCKDB_LIMIT: u64 = (\d+) \* MIB;/)?.[1]);
  const room = Number(source.match(/pub const PEAK_LINE: u64 = DUCKDB_LIMIT - (\d+) \* MIB;/)?.[1]);
  if (!limit || !room) throw new Error("couldn't read the peak's line from crate/src/peak.rs");
  return limit - room;
})();

type CheckGlobal = {
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array> };
  __tychoView?: { source: { name: string }; columns: { name: string }[]; sort?: { column: string } | null } | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean; fixed?: boolean; size?: string | null }[]; tasks: Task[] };
  __tychoWorkbench?: { status?: string | null; notice?: { text?: string } | string | null };
  __tychoBuilt?: { views: Built[] };
};
interface Task {
  id: number;
  kind: 'group' | 'allRows' | 'duplicates' | 'sort' | 'filter';
  view: number;
  label: string;
  running: boolean;
}
/** What the queue held at one moment, and each parked view whose sort
 *  builds or waits. */
interface Sample {
  at: number;
  tasks: Task[];
  parkedSorting: number[];
}
interface Built {
  id: number;
  index: string | null;
  copy: string | null;
  groups: string | null;
  sorting: boolean;
  sort: string | null;
}

let nextId = 900_000;
async function read(page: Page, sql: string): Promise<string> {
  const message = await page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [`SELECT error('tycho-read:' || coalesce((${sql})::VARCHAR, '') || ':tycho-end')`, nextId++] as const,
  );
  const value = message?.match(/tycho-read:([\s\S]*?):tycho-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read "${sql}": ${message}`);
  return value;
}
async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}
async function idle(page: Page): Promise<void> {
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
  await page.waitForTimeout(1500);
}
const notice = (page: Page) => page.evaluate(() => document.querySelector('[data-notice-text]')?.textContent ?? '');

/** DuckDB's counted memory (the budget's figure) read every 250 ms until
 *  stopped: its highest, and when. A reading sent during a build waits for
 *  one of its slices; a build's commit holds every reading for a moment. */
function watchMemory(page: Page): () => Promise<{ most: number; at: number; readings: number }> {
  let going = true;
  let most = 0;
  let at = 0;
  let readings = 0;
  const start = Date.now();
  const loop = (async () => {
    while (going) {
      const sent = Date.now();
      const counted = Number(await read(page, "SELECT sum(memory_usage_bytes) FILTER (WHERE tag <> 'EXTERNAL_FILE_CACHE') // 1048576 FROM duckdb_memory()").catch(() => 'NaN'));
      if (Number.isFinite(counted)) {
        readings++;
        if (counted > most) [most, at] = [counted, (Date.now() - start) / 1000];
      }
      const wait = 250 - (Date.now() - sent);
      if (wait > 0) await new Promise((done) => setTimeout(done, wait));
    }
  })();
  return async () => {
    going = false;
    await loop;
    return { most, at, readings };
  };
}

/** Every view holding a copy has a size (`__tychoViews`' `size`, from the
 *  tables' gain over its build). */
async function checkSizes(page: Page): Promise<void> {
  const [built, listed] = await page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    return [g.__tychoBuilt!.views, g.__tychoViews!.views] as const;
  });
  const copies = built.filter((view) => view.copy);
  const sized = copies.map((view) => ({ id: view.id, size: listed.find((other) => other.id === view.id)?.size ?? null }));
  const unsized = sized.filter((view) => !view.size);
  check('every view holding a copy has a size', copies.length > 0 && unsized.length === 0, `${sized.map((view) => `${view.id} ${view.size ?? 'none'}`).join(', ')}`);
}
const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const shownSort = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.sort?.column ?? null);

// `--random [seed]`, as the owner found it: All rows and five views, each
// made from the list's New view (a duplicate or a new view of all rows),
// then `--rounds n` (40) turns of a view shown and sorted by a column at
// random, each at a random pace, so a sort is often replaced or parked
// while it builds or waits its turn. Then, once nothing builds:
// 1. Every table in `tycho_view` is one a view names as built.
// 2. Every table is stored compressed (its segments persistent), read
//    before the checkpoint, which would compress it.
// 3. `CHECKPOINT tycho_view` runs: no write transaction left open.
// 4. DuckDB's in-memory tables hold no more than the copies the views
//    name (each at most a whole copy's size, 160 MiB on ×3).
// 5. No sort was refused in DuckDB's own words ("Out of Memory Error"),
//    and DuckDB's counted memory, polled every 250 ms, never passed the
//    peak's line. One refused at its admission, its peak not fitting, is
//    said, not failed: it's Tycho's to refuse.
// 6. Every view holding a copy has a size.
// With `--burst`, too, every copy a view names is stored compressed at
// each reading after a sort, once its sort's task has left the list.
// Then Close all leaves no table, and the tables' memory back near none.
function rng(seed: number): () => number {
  let state = seed >>> 0 || 1;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 2 ** 32;
  };
}
const TABLES_BYTES = "SELECT coalesce(sum(memory_usage_bytes) FILTER (WHERE tag = 'IN_MEMORY_TABLE'), 0)::BIGINT FROM duckdb_memory()";
const OPEN_TABLES = "SELECT string_agg(table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_view'";
const MIB = 2 ** 20;
async function send(page: Page, sql: string): Promise<string | null> {
  return page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++] as const,
  );
}
async function settle(page: Page): Promise<void> {
  await idle(page);
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoBuilt!.views.every((view) => !view.sorting), null, { timeout: LONG, polling: 500 });
  await page.waitForTimeout(2000);
}
async function show(page: Page, id: number): Promise<void> {
  await page.click(`#views li[data-view="${id}"] button`);
  await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, id, { timeout: TIMEOUT });
}
/** Every `CREATE`, `DROP`, and cancel the app sends, with when it answered
 *  and how: what a sort did, read after the run. */
function logBuilds(): void {
  type Call = { at: number; what: string; id?: number; done?: number; outcome?: string };
  const g = globalThis as unknown as { __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array>; cancel(id: number): void }; __builds: Call[] };
  g.__builds = [];
  let bridge: unknown;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<typeof g.__tychoBridge>) {
      const { query, cancel } = given;
      given.query = (sql, id) => {
        const built = /^(CREATE TABLE tycho_view\.\S+|DROP TABLE IF EXISTS tycho_view\.\S+)/.exec(sql)?.[1];
        if (!built) return query.call(given, sql, id);
        const call: Call = { at: performance.now(), what: built.replace(' IF EXISTS', '').replace('tycho_view.', ''), id };
        g.__builds.push(call);
        const answer = query.call(given, sql, id);
        answer.then(
          () => ((call.done = performance.now()), (call.outcome = 'ok')),
          (error: unknown) => ((call.done = performance.now()), (call.outcome = String((error as Error)?.message ?? error).slice(0, 80))),
        );
        return answer;
      };
      given.cancel = (id) => {
        g.__builds.push({ at: performance.now(), what: `cancel ${id}` });
        return cancel.call(given, id);
      };
      bridge = given;
    },
  });
}

/** Each copy a view names whose segments aren't all persistent, as
 *  `name n/m`, once its sort's task has left the list (its build's turn
 *  ends after the checkpoint that compresses it; its rows are read before).
 *  One dropped meanwhile is passed over. */
async function namedLoose(page: Page): Promise<string[]> {
  const copies = await page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const sorting = new Set(g.__tychoViews!.tasks.filter((task) => task.kind === 'sort').map((task) => task.view));
    return g.__tychoBuilt!.views.filter((view) => !sorting.has(view.id)).map((view) => view.copy).filter((copy): copy is string => !!copy);
  });
  const found: string[] = [];
  for (const copy of copies) {
    const kept = await read(page, `SELECT count(*) FILTER (WHERE NOT persistent) || '/' || count(*) FROM pragma_storage_info('${copy}')`).catch(() => null);
    if (kept && !kept.startsWith('0/')) found.push(`${copy.replace(/^tycho_view\./, '')} ${kept}`);
  }
  return found;
}

/** Samples the queue every 100 ms into `__taskSamples` (an init script). */
function sampleTasks(): void {
  type G = { __tychoViews?: { views: { id: number; current: boolean }[]; tasks: { id: number; kind: string; view: number; label: string; running: boolean }[] }; __tychoBuilt?: { views: { id: number; sorting: boolean }[] }; __taskSamples: unknown[] };
  const g = globalThis as unknown as G;
  g.__taskSamples = [];
  setInterval(() => {
    const listed = g.__tychoViews;
    const built = g.__tychoBuilt;
    if (!listed || !built) return;
    const current = listed.views.find((view) => view.current)?.id;
    g.__taskSamples.push({
      at: performance.now(),
      tasks: listed.tasks.map(({ id, kind, view, label, running }) => ({ id, kind, view, label, running })),
      parkedSorting: built.views.filter((view) => view.sorting && view.id !== current).map((view) => view.id),
    });
  }, 100);
}

/** One build at a time, read from DuckDB's side (the build log: no
 *  `CREATE` in `tycho_view` sent before the one before it answered, a
 *  canceled one's answer included), and each parked view's sort in the
 *  queue's samples. The list alone can't show an overlap: the queue marks
 *  only its first task running. `parked` false skips the parked check
 *  where no view may have been sorted while parked (a short session). */
async function checkSamples(page: Page, parked: boolean): Promise<void> {
  const samples = await page.evaluate(() => (globalThis as unknown as { __taskSamples: Sample[] }).__taskSamples);
  const calls = await page.evaluate(() => (globalThis as unknown as { __builds: { at: number; what: string; done?: number }[] }).__builds);
  const creates = calls.filter((call) => call.what.startsWith('CREATE')).sort((a, b) => a.at - b.at);
  const overlaps: string[] = [];
  for (let n = 1; n < creates.length; n++) {
    const [before, next] = [creates[n - 1]!, creates[n]!];
    if (before.done === undefined || next.at < before.done) overlaps.push(`${next.what} at ${(next.at / 1000).toFixed(2)} s, ${before.what} ${before.done === undefined ? 'unanswered' : `answered at ${(before.done / 1000).toFixed(2)} s`}`);
  }
  const kinds = new Set(samples.flatMap((sample) => sample.tasks.map((task) => task.kind)));
  check('one build at a time in DuckDB, across sorts, indexes, and groupings', creates.length > 1 && overlaps.length === 0, `${creates.length} CREATEs, ${overlaps.length} overlapping${overlaps.length ? `: ${overlaps.slice(0, 3).join('; ')}` : ''}; kinds queued: ${[...kinds].join(', ')}`);
  if (!parked) return;
  let missed = 0;
  let seen = 0;
  let last = new Set<number>();
  for (const sample of samples) {
    const now = new Set(sample.parkedSorting.filter((view) => !sample.tasks.some((task) => task.kind === 'sort' && task.view === view)));
    seen += sample.parkedSorting.length;
    for (const view of now) if (last.has(view)) missed++;
    last = now;
  }
  check("a parked view's sort is in the tasks' list while it builds or waits", seen > 0 && missed === 0, `${seen} parked sorts sampled, ${missed} missing twice in a row`);
}

/** Two builds asked together: one running, one waiting. Where the first
 *  was done before the second was asked (a fast file), there's no pair to
 *  read, said and not failed: the build log's check covers the overlap. */
function pairCheck(what: string, pair: Task[], all: Task[]): void {
  const words = all.map((task) => `${task.label}${task.running ? ' (running)' : ' (waiting)'}`).join('; ');
  if (pair.length < 2) {
    console.log(`skip ${what}: only ${words || 'nothing'} was queued when the second was asked`);
    return;
  }
  check(what, pair.filter((task) => task.running).length === 1 && pair.some((task) => !task.running), words);
}

async function randomSession(page: Page, columns: string[], errors: string[]): Promise<void> {
  const next = rng(seed);
  const pick = <T,>(list: T[]): T => list[Math.floor(next() * list.length)]!;
  console.log(`at random (seed ${seed}): All rows and five views, ${rounds} turns`);
  const watched = watchMemory(page);
  for (let n = 1; n <= 5; n++) {
    await page.click(`${LIST} [data-new-view]`);
    await page.locator('[data-plus-menu] [role=menuitem]').nth(next() < 0.5 ? 2 : 3).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, n + 1, { timeout: TIMEOUT });
    await page.waitForTimeout(300);
  }
  const refused: string[] = [];
  /** Copies a view named while stored uncompressed, at the burst's readings. */
  const loosely: string[] = [];
  if (burst) {
    // A grouping and a sort started together: one runs, one waits.
    const first = (await views(page))[0]!;
    await show(page, first.id);
    const count = (await views(page)).length;
    await command(page, `sort ${columns[1]}`);
    await command(page, `group ${columns.find((name) => name === 'class') ?? columns[0]} count`);
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count + 1, { timeout: TIMEOUT });
    const together = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks);
    const pair = together.filter((task) => task.kind === 'sort' || task.kind === 'group');
    pairCheck('a grouping and a sort started together: one running, one waiting', pair, together);
    // Its view closed again, by undoing the step that opened it.
    await idle(page);
    await command(page, 'undo');
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count, { timeout: TIMEOUT });
    // A filter's index and a grouping started together: the same.
    const numeric = columns.includes('H') ? 'H' : columns[0];
    await command(page, `filter ${numeric} > 15`);
    await command(page, `group ${columns.find((name) => name === 'class') ?? columns[0]} count`);
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count + 1, { timeout: TIMEOUT });
    const indexed = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks);
    const both = indexed.filter((task) => task.kind === 'filter' || task.kind === 'group');
    pairCheck("a filter's index and a grouping started together: one running, one waiting", both, indexed);
    await idle(page);
    await command(page, 'undo');
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count, { timeout: TIMEOUT });
    await command(page, 'clear all');
    await idle(page);
    // As the owner found it: every view sorted in a row, so they queue,
    // then the shown one sorted by column after column while the others
    // build, again in each view.
    const list = await views(page);
    for (const view of list) {
      await show(page, view.id);
      await command(page, `sort ${pick(columns)}`);
    }
    for (const view of list) {
      await show(page, view.id);
      for (let n = 0; n < 4; n++) {
        const line = `sort ${pick(columns)}${next() < 0.5 ? ' desc' : ''}`;
        await command(page, line);
        await page.waitForTimeout(Math.floor(next() * pace));
        const said = await notice(page);
        if (said && !refused.includes(said)) refused.push(said);
        const [counted, tables] = (await read(page, "SELECT (sum(memory_usage_bytes) FILTER (WHERE tag <> 'EXTERNAL_FILE_CACHE') // 1048576) || ' ' || (coalesce(sum(memory_usage_bytes) FILTER (WHERE tag = 'IN_MEMORY_TABLE'), 0) // 1048576) FROM duckdb_memory()").catch(() => '0 0')).split(' ');
        const held = (await read(page, OPEN_TABLES).catch(() => '')).split(',').filter(Boolean).length;
        const named = await namedLoose(page);
        loosely.push(...named);
        console.log(`  ${view.name}: ${line} · ${counted} MiB counted, ${tables} in ${held} table(s)${named.length ? ` · not compressed: ${named.join(', ')}` : ''}${said ? ` · notice: ${said.slice(0, 100)}` : ''}`);
      }
    }
  }
  if (burst) {
    await settle(page);
    check('every copy a view names is stored compressed, at every reading', loosely.length === 0, loosely.slice(0, 4).join('; '));
    await checkSamples(page, true);
    await printBuilds(page);
  }
  async function printBuilds(page: Page): Promise<void> {
    const calls = await page.evaluate(() => (globalThis as unknown as { __builds: { at: number; what: string; id?: number; done?: number; outcome?: string }[] }).__builds);
    const t0 = 0;
    for (const call of calls) console.log(`    ${((call.at - t0) / 1000).toFixed(2).padStart(6)} s  ${call.what}${call.id !== undefined ? ` #${call.id}` : ''}${call.done ? ` → ${call.outcome} at ${((call.done - t0) / 1000).toFixed(2)} s` : ''}`);
  }
  for (let turn = 0; turn < (burst ? 0 : rounds); turn++) {
    const at = await page.evaluate(() => performance.now());
    const view = pick(await views(page));
    if (!view.current) await show(page, view.id);
    await page.waitForTimeout(Math.floor(next() * Math.min(800, pace)));
    const roll = next();
    let line: string;
    if (roll < 0.15) {
      // A duplicate of the shown view (its sort with it), and another closed.
      const before = await views(page);
      await page.click(`${LIST} [data-new-view]`);
      await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
      await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, before.length + 1, { timeout: TIMEOUT });
      const shut = pick(before.filter((other) => !other.fixed && other.id !== view.id));
      line = `duplicated, ${shut ? `${shut.name} closed` : 'none closed'}`;
      if (shut) {
        await page.click(`#views li[data-view="${shut.id}"] [data-view-menu]`);
        await page.waitForSelector('[data-row-menu]', { timeout: TIMEOUT });
        await page.locator('[data-row-menu] [role=menuitem]', { hasText: /^Close/ }).click();
        await page.waitForSelector('[data-row-menu]', { state: 'detached', timeout: TIMEOUT });
      }
    } else if (roll < 0.6) {
      // A header's arrow, pressed one to three times in a row, as a
      // visitor does to get the direction they want.
      const at = await page.evaluate(() => {
        const probe = (globalThis as unknown as { __tychoTableLayout?: { left: number; top: number; rowHeight: number; columns: { name: string; x: number; width: number; arrow?: { x: number; width: number } | null }[] } }).__tychoTableLayout;
        const canvas = document.querySelector('#table-slot canvas')?.getBoundingClientRect();
        if (!probe || !canvas) return [];
        return probe.columns
          .filter((c) => c.arrow && c.x + c.arrow.x + c.arrow.width < canvas.width - 40)
          .map((c) => ({ name: c.name, x: canvas.left + probe.left + c.x + c.arrow!.x + c.arrow!.width / 2, y: canvas.top + probe.top - probe.rowHeight / 2 }));
      });
      const target = at.length ? pick(at) : null;
      const presses = 1 + Math.floor(next() * 3);
      line = target ? `${target.name}'s arrow ×${presses}` : 'no arrow drawn';
      if (target) {
        await page.mouse.move(target.x, target.y);
        await page.waitForTimeout(50);
        for (let n = 0; n < presses; n++) {
          await page.mouse.click(target.x, target.y);
          await page.waitForTimeout(450 + Math.floor(next() * Math.min(600, pace)));
        }
      }
    } else {
      line = roll < 0.25 ? `jump ${Math.floor(next() * 4_700_000) + 1}` : roll < 0.42 ? 'clear sort' : `sort ${pick(columns)}${next() < 0.5 ? ' desc' : ''}`;
      await command(page, line);
    }
    await page.waitForTimeout(Math.floor(next() * pace));
    const said = await notice(page);
    if (said && !refused.includes(said)) refused.push(said);
    console.log(`  ${turn + 1}. ${view.name}: ${line}${said ? ` · notice: ${said.slice(0, 100)}` : ''} (at ${(at / 1000).toFixed(2)} s)`);
  }
  await settle(page);
  if (!burst) {
    await checkSamples(page, false);
    if (refused.some((said) => /memory|full|budget|Out of Memory/i.test(said))) await printBuilds(page);
  }

  const open = (await read(page, OPEN_TABLES)).split(',').filter(Boolean);
  const built = await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
  const named = new Set(built.flatMap((view) => [view.index, view.copy, view.groups]).filter((name): name is string => !!name).map((name) => name.replace(/^tycho_view\./, '')));
  for (const view of built) console.log(`  view ${view.id}: sort ${view.sort ?? 'none'}, copy ${view.copy ?? 'none'}, index ${view.index ?? 'none'}`);
  console.log(`  tycho_view: ${open.join(', ') || 'none'}`);
  const strays = open.filter((table) => !named.has(table));
  check('every table in tycho_view is one a view names', strays.length === 0, strays.join(', '));
  // Compressed at its checkpoint, a table's segments are persistent; one
  // stored while a write transaction stayed open isn't (~3× the memory).
  const loose: string[] = [];
  for (const table of open) {
    const kept = await read(page, `SELECT count(*) FILTER (WHERE NOT persistent) || '/' || count(*) FROM pragma_storage_info('tycho_view.${table}')`);
    if (!kept.startsWith('0/')) loose.push(`${table} ${kept}`);
  }
  check('every table is stored compressed', loose.length === 0, loose.join(', '));
  const checkpoint = await send(page, 'CHECKPOINT tycho_view');
  check('no write transaction is left open', checkpoint === null, checkpoint ?? 'CHECKPOINT tycho_view ran');
  const copies = built.filter((view) => view.copy).length;
  const tables = Number(await read(page, TABLES_BYTES));
  check(
    "the in-memory tables are the views' copies",
    tables <= copies * 160 * MIB + 16 * MIB,
    `${Math.round(tables / MIB)} MiB for ${copies} cop${copies === 1 ? 'y' : 'ies'}`,
  );
  await page.click(`${LIST} [data-memory]`);
  await page.waitForSelector('#engine', { timeout: TIMEOUT });
  await page.waitForTimeout(1000);
  const rest = await page.evaluate(() => [...document.querySelectorAll('#engine [data-engine-row]')].map((row) => row.textContent ?? ''));
  console.log(`  the tab's other rows: ${rest.join(' | ') || 'none'}`);
  const memory = refused.filter((said) => /memory|full|budget|Out of Memory/i.test(said));
  const duckdbs = memory.filter((said) => /Out of Memory/i.test(said));
  check('no sort is refused in DuckDB\'s own words ("Out of Memory Error")', duckdbs.length === 0, duckdbs[0]?.slice(0, 140) ?? '');
  // Tycho's own refusal at a build's admission is said, not failed.
  console.log(`${memory.length ? 'note' : 'ok  '} sorts refused at their admission: ${memory.length}${memory.length ? `: ${memory[0]!.slice(0, 140)}` : ''}`);
  const peak = await watched();
  check(`DuckDB's counted memory never passed the peak's line (${PEAK_LINE_MIB} MiB)`, peak.readings > 0 && peak.most <= PEAK_LINE_MIB, `at most ${peak.most} MiB, at ${peak.at.toFixed(1)} s, over ${peak.readings} readings`);
  if (copies > 0) await checkSizes(page);

  await page.click('#engine [data-close-all]');
  await page.locator('#engine [data-close-all-ask] button', { hasText: /^Close/ }).click();
  await settle(page);
  const left = (await read(page, OPEN_TABLES)).split(',').filter(Boolean);
  const leftViews = (await views(page)).length;
  const leftBuilt = await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
  const allRows = leftBuilt.filter((view) => view.copy || view.index).length;
  check('after Close all, only All rows\' tables are left', leftViews === 1 && left.length <= allRows * 2, `${leftViews} view(s); ${left.join(', ') || 'no table'}`);
  check('no page errors', errors.length === 0, errors.join(' | '));
}

if (!existsSync(file)) {
  console.error(`${file} isn't built: run \`just tycho drop-files x3.parquet\`, or pass a Parquet file's path.`);
  process.exit(1);
}
const browser = await chromium.launch();
let failures = 0;
const check = (what: string, ok: boolean, detail: string) => {
  if (!ok) failures++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
};
try {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  const errors: string[] = [];
  const notices: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  if (random) await page.addInitScript(logBuilds);
  if (random) await page.addInitScript(sampleTasks);
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  await idle(page);
  const columns = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoView!.columns.map((column) => column.name))).slice(0, most);
  if (!(await page.$(LIST))) await page.click('header [data-action=columns]');
  await page.waitForSelector(LIST, { timeout: TIMEOUT });

  if (random) {
    await randomSession(page, columns, errors);
    await browser.close();
    console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
    process.exit(failures ? 1 : 0);
  }

  // The sorts, as the owner made them.
  console.log(`${wait ? 'each copy built before the next duplicate' : 'each duplicate made while the sort before it builds'}, up to ${most} views`);
  const watched = watchMemory(page);
  await command(page, `sort ${columns[0]}`);
  if (wait) await idle(page);
  for (let n = 1; n < columns.length; n++) {
    await page.click(`${LIST} [data-new-view]`);
    await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, n + 1, { timeout: TIMEOUT });
    await page.waitForTimeout(300);
    await command(page, `sort ${columns[n]}`);
    if (wait) await idle(page);
    const said = await notice(page);
    notices.push(said);
    console.log(`  view ${n + 1} sorted by ${columns[n]}${said ? ` · notice: ${said}` : ''}`);
    if (/memory|full|budget/i.test(said)) break;
  }
  await idle(page);
  // Every view's sort settled, parked ones too: how long it takes, or
  // that it never does.
  const settling = Date.now();
  const settled = await page
    .waitForFunction(() => (globalThis as CheckGlobal).__tychoBuilt!.views.every((view) => !view.sorting), null, { timeout: LONG, polling: 500 })
    .then(() => true, () => false);
  check('every parked view\'s sort settles', settled, `${((Date.now() - settling) / 1000).toFixed(1)} s after the shown view went idle`);

  // What DuckDB holds, against what the tab lists.
  await page.click(`${LIST} [data-memory]`);
  await page.waitForSelector('#engine', { timeout: TIMEOUT });
  await page.waitForTimeout(2000);
  const open = (await read(page, "SELECT string_agg(table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_view'")).split(',').filter(Boolean);
  const byView = new Map<number, string[]>();
  for (const table of open) {
    const id = Number(table.match(/^f\d+_w(\d+)_/)?.[1] ?? 0);
    byView.set(id, [...(byView.get(id) ?? []), table]);
  }
  const listed = await page.evaluate(() =>
    [...document.querySelectorAll('#engine [data-engine-view]')].map((row) => ({
      id: Number(row.getAttribute('data-engine-view')),
      what: row.textContent ?? '',
    })),
  );
  const all = await views(page);
  const built = await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
  for (const view of built) console.log(`  view ${view.id}: sort ${view.sort ?? 'none'}${view.sorting ? ' (building)' : ''}, copy ${view.copy ?? 'none'}, index ${view.index ?? 'none'}`);
  check('no sort is still building once the page is idle', built.every((view) => !view.sorting), built.filter((view) => view.sorting).map((view) => view.id).join(', '));
  const peak = await watched();
  check(`DuckDB's counted memory never passed the peak's line (${PEAK_LINE_MIB} MiB)`, peak.readings > 0 && peak.most <= PEAK_LINE_MIB, `at most ${peak.most} MiB, at ${peak.at.toFixed(1)} s, over ${peak.readings} readings`);
  const copies = built.filter((view) => view.copy).length;
  // ×3: each copy ~151 MiB, each sort's estimated peak ~2,041.
  if (basename(file) === 'asteroids-x3.parquet' && all.length >= 8) {
    check('about six copies of ×3 are built where ten started', copies >= 5 && copies <= 7, `${copies} copies in ${all.length} views`);
  }
  await checkSizes(page);
  const unheld = built.filter((view) => view.copy && !open.includes(view.copy.replace(/^tycho_view\./, '')));
  check("every copy a view counts as built is in tycho_view", unheld.length === 0, unheld.map((view) => `${view.id} ${view.copy}`).join(', '));
  console.log(`\n${all.length} views; DuckDB's tycho_view: ${open.length} tables (${open.join(', ') || 'none'})`);
  console.log(`the tab lists: ${listed.map((row) => `${row.id} "${row.what}"`).join('; ') || 'none'}`);
  const known = new Set(all.map((view) => view.id));
  const strays = open.filter((table) => !known.has(Number(table.match(/^f\d+_w(\d+)_/)?.[1] ?? 0)));
  check('every table in tycho_view is an open view\'s', strays.length === 0, strays.join(', '));
  const ids = (list: { id: number }[]) => list.map((view) => view.id).join(', ');
  check('the tab lists every view, in the list\'s order', ids(listed) === ids(all), `${ids(listed)} of ${ids(all)}`);
  if (all.length > 1) {
    await page.click('#engine [data-close-all]');
    const ask = (await page.locator('#engine [data-close-all-ask]').getAttribute('aria-label', { timeout: TIMEOUT })) ?? '';
    check("Close all's count is every view but All rows", ask.startsWith(`Close all ${all.length - 1} views?`), ask);
    await page.locator('#engine [data-close-all-ask] button', { hasText: 'Keep' }).click();
  }
  const phantom = listed.filter((row) => /sort's copy(?!, building)/.test(row.what) && !(byView.get(row.id) ?? []).length);
  check('every view the tab lists with a copy has a table', phantom.length === 0, phantom.map((row) => row.id).join(', '));
  const missing = [...byView.keys()].filter((id) => !listed.some((row) => row.id === id));
  check('every view with a table is in the tab', missing.length === 0, missing.join(', '));

  // Each view shown: its sort and its copy agree.
  for (const view of all) {
    await page.click(`#views li[data-view="${view.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, view.id, { timeout: TIMEOUT });
    await page.waitForTimeout(1500);
    const sort = await shownSort(page);
    const tables = byView.get(view.id) ?? [];
    const said = await notice(page);
    notices.push(said);
    const ok = sort ? tables.length > 0 : true;
    check(`${view.name} (view ${view.id}) sorted${sort ? ` by ${sort}` : ' by nothing'} holds ${tables.length} table(s)`, ok, said ? `notice: ${said}` : '');
  }
  // 6. A sort refused while its view is parked: room for one more copy
  // made, a view sorted and duplicated at once (the copy's sort waits its
  // turn behind it), All rows shown; the first fits, the second is
  // refused parked, holds nothing, and says so when it's shown.
  if (all.length > 2) {
    const last = all[all.length - 1]!;
    await page.click(`#engine [aria-label="Close ${all[1]!.name}"]`);
    await idle(page);
    await page.click(`#views li[data-view="${last.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, last.id, { timeout: TIMEOUT });
    await command(page, `sort ${columns[1]}`);
    const before = (await views(page)).length;
    await page.click(`${LIST} [data-new-view]`);
    await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, before + 1, { timeout: TIMEOUT });
    const copy = (await views(page)).find((view) => view.current)!;
    await page.click('#views li[data-view="0"] button');
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === 0, null, { timeout: TIMEOUT });
    await idle(page);
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoBuilt!.views.every((view) => !view.sorting), null, { timeout: LONG, polling: 500 });
    await page.waitForTimeout(1500);
    const built = await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
    const first = built.find((view) => view.id === last.id);
    const second = built.find((view) => view.id === copy.id);
    const row = await page.locator(`#engine [data-engine-view="${copy.id}"]`).textContent({ timeout: TIMEOUT });
    check(`the first of two queued sorts builds (${last.name})`, !!first?.copy, `copy ${first?.copy ?? 'none'}`);
    check(`the second, refused while parked, holds nothing (${copy.name})`, !second?.copy && /Nothing built/.test(row ?? ''), `copy ${second?.copy ?? 'none'}; the tab: "${row}"`);
    // Duplicated before it's shown, the copy starts without that sort.
    const count = (await views(page)).length;
    await page.click(`#views li[data-view="${copy.id}"] [data-view-menu]`);
    await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Duplicate' }).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count + 1, { timeout: TIMEOUT });
    await page.waitForTimeout(1000);
    const twin = await shownSort(page);
    check('a duplicate of it starts with no sort', twin === null, `sort ${twin ?? 'none'}`);
    // An earlier refusal dismissed, so the one read is the show's.
    if (await page.$('[data-notice] [aria-label=Dismiss]')) await page.click('[data-notice] [aria-label=Dismiss]');
    await page.waitForSelector('[data-notice]', { state: 'detached', timeout: TIMEOUT });
    await page.click(`#views li[data-view="${copy.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, copy.id, { timeout: TIMEOUT });
    await page.waitForTimeout(1000);
    const sort = await shownSort(page);
    const said = await notice(page);
    notices.push(said);
    check('shown, it has no sort, and says why', sort === null && /^Couldn't sort: /.test(said), `sort ${sort ?? 'none'}; notice: ${said}`);
  }
  const raw = notices.filter((said) => /Out of Memory Error/.test(said));
  check("no sort is refused by DuckDB's own limit, past the budget", raw.length === 0, raw[0]?.slice(0, 120) ?? '');
  // Only where the line is reached: ×3 with enough views sorted.
  if (basename(file) === 'asteroids-x3.parquet' && all.length >= 8) {
    const admitted = notices.filter((said) => /while it builds/.test(said));
    check('a sort past the peak\'s line is refused in Tycho\'s words', admitted.length > 0, admitted[0]?.slice(0, 160) ?? notices.filter(Boolean)[0]?.slice(0, 160) ?? 'no refusal said');
  }
  check('no page errors', errors.length === 0, errors.join(' | '));
} finally {
  await browser.close();
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
