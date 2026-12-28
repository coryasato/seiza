// What a build in `tycho_view` leaves behind when it's canceled, or when a
// `DROP TABLE` lands while it runs: below the UI, each case in a fresh
// page (a fresh engine), on `asteroids-x3.parquet`, the engine's few acts
// (a `CREATE`, a cancel, a `DROP`, reads on other connections) timed by
// the script through `?bench`'s `__tychoBridge`, not by chance. By hand, in
// Chromium, since it needs the ~100 MB file (`just tycho drop-files
// x3.parquet`).
//
// Every case builds a sorted copy first (`base`, the app's own
// `CREATE TABLE … AS SELECT * FROM (…) ORDER BY …`, sent raw), then:
// - **A cancel** (`none`, `at-once`, `sorting`, `writing`, each alone and
//   `+reader`): a copy's `CREATE` canceled at a set point (never; in the
//   task that sends it, before its first slice; a third of the way into an
//   uncanceled build, while it sorts; nine tenths in, while it writes),
//   with or without another connection reading `base`'s pages meanwhile (a
//   page every 100 ms, to after the next build); the canceled table
//   dropped, as a replaced sort's is; one more copy built (`after`). Then
//   `after` is stored compressed, the tables hold no more than `base` and
//   `after`, and `CHECKPOINT tycho_view` runs (an open write transaction
//   refuses it). Raw, through the engine's cancel path (`engine.ts`).
// - **A drop while the app sorts** (`drop-during-sort`): All rows sorted
//   by the command bar, and `base` dropped a third of the way into its
//   copy's build, as a view re-sorted while another view's copy builds
//   drops its old one. Once the sort's task has ended: its copy is stored
//   compressed and `base`'s memory given back (the tables hold one copy),
//   with no `CHECKPOINT` from the script.
// - **A build beside an index's page reads** (`reader-join`): a filtered
//   copy built while another connection reads an index's pages as the app
//   does (its slice's bounds, then the slice joined to the file's rows), one
//   after another. Each read spans several of DuckDB's slices; the copy's
//   commit checkpoints `tycho_view`, which waits for every reader of its
//   tables, and in DuckDB-Wasm's one thread a reader paused between slices
//   never ends: the worker spun for good (`docs/DECISIONS.md`,
//   "The engine's plugins", 2026-12-02). Two copies, one after another,
//   DuckDB's memory read every 250 ms too, each sent just after a read of
//   the index in the background lane, which then waits for it: paused at
//   the commit every time. Each must answer within a minute, and the
//   background read too, reads landing beside them, the last stored
//   compressed.
// - **A drop held for a build** (`drop-waits`): the same drop sent during
//   a raw `CREATE`. A write to a database
//   waits for its other queries there (Tycho's lanes, `web/src/engine/lanes.ts`), so the drop
//   answers only after the `CREATE`, and the table comes out compressed: a
//   drop committing mid-build, which left it uncompressed (the engine's
//   `CLAUDE.md`, "DuckDB-Wasm gotchas"), can't happen through the
//   lanes.
// Compressed means every segment `persistent` (`pragma_storage_info`). A raw
// `CREATE` is followed by a `CHECKPOINT tycho_view`, as the app's builds are
// (`view_rows::checkpoint`): from DuckDB 2.0 on nothing else compresses a
// table for certain. The app's own sort is read with none of the script's
// after it. No console errors.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build, and another file's path to use it instead.
// `--only <case>[,<case>]` runs those cases.
// Usage: node apps/tycho/perf/builds.ts [url] [file.parquet] [--only names]

import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const file = process.argv.slice(2).find((arg) => arg.endsWith('.parquet')) ?? join(import.meta.dirname, '../data/drop/asteroids-x3.parquet');
const only = process.argv.includes('--only') ? process.argv[process.argv.indexOf('--only') + 1]!.split(',') : null;
const TIMEOUT = 60_000;
const LONG = 300_000;
const MOD = 'ControlOrMeta';
const MIB = 2 ** 20;
/** A whole sorted copy of ×3, compressed, is ~150 MiB. */
const COPY_MIB = 160;
/** The column every copy is sorted by. */
const COLUMN = 'full_name';

type Bridge = { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>; cancel(id: number): void };
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: { tasks: unknown[] };
  __tychoBuilt?: { views: { id: number; copy: string | null; sorting: boolean }[] };
  __tychoSql?: string[];
};

type Kind = 'cancel' | 'drop-during-sort' | 'reader-join' | 'drop-waits';
interface Case {
  name: string;
  kind: Kind;
  /** A cancel's point: null for never, else a share of an uncanceled
   *  build's time (0 is in the task that sends it). */
  at?: number | null;
  reader?: boolean;
}

/** When a drop lands, as a share of a build's time. */
const DROP_AT = 1 / 3;

const CASES: Case[] = [
  ...[null, 0, 1 / 3, 0.9].flatMap((at) =>
    [false, true].map((reader) => ({
      name: `${at === null ? 'none' : at === 0 ? 'at-once' : at < 0.5 ? 'sorting' : 'writing'}${reader ? '+reader' : ''}`,
      kind: 'cancel' as const,
      at,
      reader,
    })),
  ),
  { name: 'drop-during-sort', kind: 'drop-during-sort' },
  { name: 'reader-join', kind: 'reader-join' },
  { name: 'drop-waits', kind: 'drop-waits' },
];

let nextId = 950_000;

/** Sends `sql` through the app's bridge: null, or the error's message. */
const send = (page: Page, sql: string): Promise<string | null> =>
  page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++] as const,
  );

/** The one value `sql` selects, as text (out of the message of an
 *  `error()` DuckDB raises with it: nothing here decodes Arrow). */
async function read(page: Page, sql: string): Promise<string> {
  const message = await send(page, `SELECT error('tycho-read:' || coalesce((${sql})::VARCHAR, '') || ':tycho-end')`);
  const value = message?.match(/tycho-read:([\s\S]*?):tycho-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read "${sql}": ${message}`);
  return value;
}

/** Every SQL the app sends, so the check can name the file as the app does
 *  (an init script). */
function logSql(): void {
  const g = globalThis as unknown as CheckGlobal;
  g.__tychoSql = [];
  let bridge: unknown;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        const [sql] = args;
        if (g.__tychoSql!.length < 200) g.__tychoSql!.push(sql);
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}

/** Waits until no task is queued. */
const idle = (page: Page) => page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.tasks.length === 0, null, { timeout: LONG });

/** Opens the file from the first screen's pick row; the source the app
 *  reads it by, numbered as a view numbers it. */
async function open(page: Page): Promise<string> {
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  await idle(page);
  // wait: to convert (the read_parquet SQL in __tychoSql)
  await page.waitForTimeout(1500);
  const sent = await page.evaluate(() => (globalThis as CheckGlobal).__tychoSql!);
  const name = sent.map((sql) => /read_parquet\(('(?:[^']|'')+')/.exec(sql)?.[1]).find(Boolean);
  if (!name) throw new Error("couldn't find the file's name in the app's SQL");
  return `SELECT file_row_number AS __seiza_row, * EXCLUDE (file_row_number) FROM read_parquet(${name}, file_row_number = true)`;
}

/** Types `line` into the command bar and runs it. */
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
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}

/** A sorted copy's `CREATE`, as `view.rs` writes it. */
const copySql = (table: string, source: string, direction: 'ASC' | 'DESC') =>
  `CREATE TABLE tycho_view.${table} AS SELECT * FROM (${source}) ORDER BY "${COLUMN}" ${direction} NULLS LAST, __seiza_row`;

/** Runs `sql`, canceled after `cancelMs` (null: never; 0: in the same task
 *  as it's sent). Its answer and how long it took. */
const timed = (page: Page, sql: string, cancelMs: number | null) =>
  page.evaluate(
    ([sql, id, cancelMs]) => {
      const bridge = (globalThis as CheckGlobal).__tychoBridge!;
      const start = performance.now();
      const answer = bridge.query(sql as string, id as number).then(
        () => 'ok',
        (error: unknown) => (error instanceof Error ? `${error.name}: ${error.message}` : String(error)),
      );
      if (cancelMs === 0) bridge.cancel(id as number);
      // wait: fixed, the cancel sent cancelMs into the query
      else if (cancelMs !== null) setTimeout(() => bridge.cancel(id as number), cancelMs as number);
      return answer.then((outcome) => ({ outcome, ms: performance.now() - start }));
    },
    [sql, nextId++, cancelMs] as const,
  );

/** Runs a copy's `CREATE` to its end, then the checkpoint the app sends
 *  after its own (`ms` is the `CREATE`'s alone). */
async function build(page: Page, sql: string): Promise<{ outcome: string; ms: number }> {
  const built = await timed(page, sql, null);
  if (built.outcome !== 'ok') return built;
  const failed = await send(page, 'CHECKPOINT tycho_view');
  return failed ? { outcome: `its checkpoint: ${failed}`, ms: built.ms } : built;
}

/** `base` dropped `ms` from now, timed. */
// wait: fixed, the drop sent ms into the build
const dropBaseIn = (page: Page, ms: number) => page.waitForTimeout(ms).then(() => timed(page, 'DROP TABLE IF EXISTS tycho_view.base', null));

/** Reads `base`'s pages on connections of their own, one every 100 ms,
 *  until `stopReader`. */
const startReader = (page: Page) =>
  page.evaluate((first) => {
    const g = globalThis as CheckGlobal & { __reader?: { on: boolean; reads: number; failed: string[] } };
    const state = { on: true, reads: 0, failed: [] as string[] };
    g.__reader = state;
    let id = first;
    let offset = 0;
    void (async () => {
      while (state.on) {
        offset = (offset + 104_729) % 4_000_000;
        await g.__tychoBridge!.query(`SELECT * FROM tycho_view.base LIMIT 512 OFFSET ${offset}`, id++).then(
          () => state.reads++,
          (error: unknown) => state.failed.push(String((error as Error)?.message ?? error).slice(0, 80)),
        );
        // wait: fixed, the reader's pace, a read every 100 ms
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
    })();
  }, 990_000);
const stopReader = (page: Page) =>
  page.evaluate(() => {
    const reader = (globalThis as { __reader?: { on: boolean; reads: number; failed: string[] } }).__reader!;
    reader.on = false;
    return { reads: reader.reads, failed: reader.failed };
  });

/** A table's segments not persistent, of all of them: "0/n" is compressed. */
const loose = (page: Page, table: string) =>
  read(page, `SELECT count(*) FILTER (WHERE NOT persistent) || '/' || count(*) FROM pragma_storage_info('tycho_view.${table}')`);
const tablesMib = async (page: Page) =>
  Math.round(Number(await read(page, "SELECT coalesce(sum(memory_usage_bytes) FILTER (WHERE tag = 'IN_MEMORY_TABLE'), 0)::BIGINT FROM duckdb_memory()")) / MIB);
const countedMib = async (page: Page) =>
  Math.round(Number(await read(page, "SELECT coalesce(sum(memory_usage_bytes) FILTER (WHERE tag <> 'EXTERNAL_FILE_CACHE'), 0)::BIGINT FROM duckdb_memory()")) / MIB);
const seconds = (ms: number) => `${(ms / 1000).toFixed(1)} s`;

type Check = (what: string, ok: boolean, detail: string) => void;

async function cancelCase(page: Page, which: Case, source: string, buildMs: number, check: Check): Promise<void> {
  const notes: string[] = [];
  if (which.reader) await startReader(page);
  const cancelMs = which.at == null ? null : Math.round(which.at * buildMs);
  const canceled = await timed(page, copySql('canceled', source, 'DESC'), cancelMs);
  notes.push(`canceled at ${cancelMs ?? 'never'} ms: ${canceled.outcome.slice(0, 40)} after ${seconds(canceled.ms)}`);
  // As a replaced sort does: its table dropped, the budget read, the next built.
  const dropped = await send(page, 'DROP TABLE IF EXISTS tycho_view.canceled');
  if (dropped) notes.push(`drop: ${dropped}`);
  notes.push(`${await countedMib(page)} MiB counted`);
  const after = await build(page, copySql('after', source, 'DESC'));
  const reader = which.reader ? await stopReader(page) : null;
  if (reader) notes.push(`${reader.reads} reads${reader.failed.length ? `, failed: ${reader.failed[0]}` : ''}`);
  notes.push(`after: ${after.outcome} in ${seconds(after.ms)}`);
  const afterLoose = after.outcome === 'ok' ? await loose(page, 'after') : 'not built';
  const tables = await tablesMib(page);
  check(`${which.name}: the next copy is stored compressed`, afterLoose.startsWith('0/'), `${afterLoose} segments not persistent; ${notes.join('; ')}`);
  check(`${which.name}: the tables hold base and the next copy`, tables <= 2 * COPY_MIB, `${tables} MiB in tables`);
  const checkpoint = await send(page, 'CHECKPOINT tycho_view');
  check(`${which.name}: no write transaction is left open`, checkpoint === null, checkpoint ?? 'CHECKPOINT tycho_view ran');
}

async function dropDuringSort(page: Page, which: Case, buildMs: number, check: Check): Promise<void> {
  const dropMs = Math.round(DROP_AT * buildMs);
  const started = Date.now();
  await command(page, `sort ${COLUMN} desc`);
  const drop = await dropBaseIn(page, Math.max(0, dropMs - (Date.now() - started)));
  await page.waitForFunction(
    () => {
      const shown = (globalThis as CheckGlobal).__tychoBuilt!.views.find((view) => view.id === 0);
      return !!shown?.copy && !shown.sorting && (globalThis as CheckGlobal).__tychoViews!.tasks.length === 0;
    },
    null,
    { timeout: LONG, polling: 100 },
  );
  const built = Date.now() - started;
  const copy = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views.find((view) => view.id === 0)!.copy!)).replace(/^tycho_view\./, '');
  const stored = await loose(page, copy);
  const tables = await tablesMib(page);
  const said = `base dropped ${seconds(dropMs)} in (${drop.outcome} in ${seconds(drop.ms)}); the sort's task ended at ${seconds(built)}`;
  check(`${which.name}: the sort's copy is stored compressed`, stored.startsWith('0/'), `${stored} segments not persistent; ${said}`);
  check(`${which.name}: base's memory is given back (the tables hold one copy)`, tables <= COPY_MIB, `${tables} MiB in tables`);
}

/** How many copies `reader-join` builds beside the reads. */
const READER_BUILDS = 2;
/** The filter `reader-join`'s index and copy keep: most of the file's rows. */
const KEEP = `CASE WHEN ("class" = 'MBA') THEN true ELSE false END`;
const kept = (source: string) => `SELECT * EXCLUDE (__seiza_keep) FROM (SELECT *, ${KEEP} AS __seiza_keep FROM (${source})) WHERE __seiza_keep`;

async function readerJoin(page: Page, which: Case, source: string, check: Check): Promise<void> {
  const index = await timed(page, `CREATE TABLE tycho_view.idx AS SELECT __seiza_row FROM (${kept(source)}) ORDER BY __seiza_row`, null);
  if (index.outcome !== 'ok') throw new Error(`the index: ${index.outcome}`);
  // As the engine does after every build (`view::checkpoint`).
  await send(page, 'CHECKPOINT tycho_view');
  // The app's page read of an index (`view.rs`' `rows_relation`): the
  // slice's bounds, then the slice joined to the file's rows between them
  // (not decoded here: a margin around its place reads them).
  await page.evaluate((source) => {
    const g = globalThis as CheckGlobal & { __reader?: { on: boolean; reads: number; failed: string[] } };
    const state = { on: true, reads: 0, failed: [] as string[] };
    g.__reader = state;
    let id = 990_000;
    let at = 0;
    void (async () => {
      while (state.on) {
        at = (at + 104_729 * 1024) % 4_000_000;
        const from = at - (at % 1024);
        const lo = Math.max(0, Math.floor(from * 1.1) - 4096);
        const slice = `FROM tycho_view.idx WHERE rowid >= ${from} AND rowid < ${from + 1024}`;
        try {
          await g.__tychoBridge!.query(`SELECT min(__seiza_row) AS lo, max(__seiza_row) AS hi ${slice}`, id++);
          await g.__tychoBridge!.query(
            `SELECT * EXCLUDE (__seiza_at, __seiza_row) FROM (SELECT i.__seiza_at, s.* FROM (SELECT __seiza_row, rowid AS __seiza_at ${slice}) i ` +
              `JOIN (${source} WHERE file_row_number >= ${lo} AND file_row_number < ${lo + 16_384}) s ON s.__seiza_row = i.__seiza_row) ORDER BY __seiza_at`,
            id++,
          );
          state.reads++;
        } catch (error) {
          state.failed.push(String((error as Error)?.message ?? error).slice(0, 80));
        }
        // wait: fixed, the reader's pace between slices
        await new Promise((resolve) => setTimeout(resolve, 30));
      }
    })();
  }, source);
  // And DuckDB's memory read every 250 ms, as the app's poll and the
  // checks' readings do.
  await page.evaluate(() => {
    const g = globalThis as CheckGlobal & { __polling?: { on: boolean } };
    g.__polling = { on: true };
    let id = 985_000;
    void (async () => {
      while (g.__polling!.on) {
        await g.__tychoBridge!.query("SELECT sum(memory_usage_bytes) FROM duckdb_memory() WHERE tag <> 'EXTERNAL_FILE_CACHE'", id++).catch(() => {});
        // wait: fixed, the 250 ms memory poll's pace
        await new Promise((resolve) => setTimeout(resolve, 250));
      }
    })();
  });
  // Each copy sent just after a page's read of the index in the background
  // lane, which spans several slices: its first slice takes the
  // index's lock, then it waits for the foreground build, so it's paused at
  // the commit every time, not by chance (the reads above meet it by
  // chance, run to run from 1 build in 9 to 2 in 3 before the fix).
  const builds: string[] = [];
  for (let n = 1; n <= READER_BUILDS; n++) {
    const paused = page.evaluate(
      ([source, id]) =>
        (globalThis as CheckGlobal).__tychoBridge!.query(
          `SELECT * EXCLUDE (__seiza_at, __seiza_row) FROM (SELECT i.__seiza_at, s.* FROM (SELECT __seiza_row, rowid AS __seiza_at FROM tycho_view.idx ` +
            `WHERE rowid >= 1048576 AND rowid < 1049600) i JOIN (${source} WHERE file_row_number >= 1000000 AND file_row_number < 1400000) s ON s.__seiza_row = i.__seiza_row) ORDER BY __seiza_at`,
          id as number,
          { background: true },
        ).then(
          () => 'ok',
          (error: unknown) => String((error as Error)?.message ?? error).slice(0, 80),
        ),
      [source, 980_000 + n] as const,
    );
    // wait: fixed, the background read's first slice takes the index's lock
    await page.waitForTimeout(50);
    const copy = `CREATE TABLE tycho_view.after AS SELECT * FROM (${kept(source)}) ORDER BY "neo" ${n % 2 ? 'DESC' : 'ASC'} NULLS LAST, __seiza_row`;
    const built = await Promise.race([
      build(page, copy),
      // wait: deadline
      new Promise<{ outcome: string; ms: number }>((done) => setTimeout(() => done({ outcome: 'no answer', ms: 60_000 }), 60_000)),
    ]);
    if (built.outcome === 'no answer') {
      check(`${which.name}: each copy answers beside the reads`, false, `copy ${n}: no answer in 60 s, DuckDB's worker stuck in a checkpoint (${builds.join('; ') || 'none before it'})`);
      // The loops stopped, so nothing more is sent to a stuck worker.
      await page.evaluate(() => {
        const g = globalThis as { __polling?: { on: boolean }; __reader?: { on: boolean } };
        g.__polling!.on = false;
        g.__reader!.on = false;
      });
      return;
    }
    const read = await paused;
    const stored = built.outcome === 'ok' ? await loose(page, 'after') : `not built: ${built.outcome}`;
    builds.push(`copy ${n} ${built.outcome} in ${seconds(built.ms)}, ${stored} not persistent, the background read ${read}`);
    if (read !== 'ok') check(`${which.name}: the background read answers`, false, `copy ${n}: ${read}`);
    if (n < READER_BUILDS) await send(page, 'DROP TABLE tycho_view.after');
    else check(`${which.name}: the last copy is stored compressed`, stored.startsWith('0/'), `${stored} segments not persistent`);
  }
  await page.evaluate(() => ((globalThis as { __polling?: { on: boolean } }).__polling!.on = false));
  const reader = await stopReader(page);
  check(
    `${which.name}: each copy answers beside the reads`,
    reader.reads > 0 && reader.failed.length === 0,
    `${builds.join('; ')}; ${reader.reads} reads landing meanwhile${reader.failed.length ? `, failed: ${reader.failed[0]}` : ''}`,
  );
}

async function dropWaits(page: Page, which: Case, source: string, buildMs: number, check: Check): Promise<void> {
  const dropMs = Math.round(DROP_AT * buildMs);
  const started = Date.now();
  const [built, drop] = await Promise.all([
    timed(page, copySql('meanwhile', source, 'DESC'), null).then((built) => ({ ...built, at: Date.now() - started })),
    dropBaseIn(page, dropMs).then((drop) => ({ ...drop, at: Date.now() - started })),
  ]);
  await send(page, 'CHECKPOINT tycho_view');
  const stored = built.outcome === 'ok' ? await loose(page, 'meanwhile') : `not built: ${built.outcome}`;
  const said = `base's drop sent ${seconds(dropMs)} in, answered at ${seconds(drop.at)} (${drop.outcome}); the CREATE answered at ${seconds(built.at)}`;
  check(`${which.name}: the drop answers after the build`, drop.outcome === 'ok' && drop.at >= built.at, said);
  check(`${which.name}: the build is stored compressed`, stored.startsWith('0/'), `${stored} segments not persistent`);
}

if (!existsSync(file)) {
  console.error(`${file} isn't built: run \`just tycho drop-files x3.parquet\`, or pass a Parquet file's path.`);
  process.exit(1);
}

const browser = await chromium.launch();
const outcomes: { what: string; ok: boolean; detail: string }[] = [];
const check: Check = (what, ok, detail) => {
  outcomes.push({ what, ok, detail });
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${what}: ${detail}`);
};
/** The first case's own `base` build times the rest's cancels and drops. */
let buildMs = 0;
for (const which of CASES.filter((one) => !only || only.includes(one.name))) {
  const errors: string[] = [];
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  try {
    await context.addInitScript(logSql);
    const page = await context.newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(message.text());
    });
    const source = await open(page);
    const base = await build(page, copySql('base', source, 'ASC'));
    if (base.outcome !== 'ok') throw new Error(`base: ${base.outcome}`);
    const baseLoose = await loose(page, 'base');
    if (!baseLoose.startsWith('0/')) throw new Error(`base isn't stored compressed: ${baseLoose} segments not persistent`);
    buildMs ||= base.ms;
    console.log(`  ${which.name}: base built in ${seconds(base.ms)}`);
    if (which.kind === 'cancel') await cancelCase(page, which, source, buildMs, check);
    else if (which.kind === 'drop-during-sort') await dropDuringSort(page, which, buildMs, check);
    else if (which.kind === 'reader-join') await readerJoin(page, which, source, check);
    else await dropWaits(page, which, source, buildMs, check);
  } catch (error) {
    check(`${which.name}: the case finished`, false, error instanceof Error ? error.message.split('\n')[0]! : String(error));
  } finally {
    await context.close();
  }
  if (errors.length) check(`${which.name}: no console error`, false, errors.join(' | ').slice(0, 300));
}
await browser.close();
const failures = outcomes.filter((outcome) => !outcome.ok).length;
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
