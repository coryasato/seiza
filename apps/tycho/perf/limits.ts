// DuckDB at its memory's limits, tried below the app: whether a row is lost
// past 2 GiB, what a refusal says and leaves, and what the spill costs. The
// measurement the memory budget, the peak's line, and the spill are decided
// from (the notes, `docs/research/tycho-memory.md` at the repo root). By
// hand, on the release build, through `?bench`'s bridge. It fails on a lost
// row, a wrong answer, or an engine that doesn't answer after a refusal, a
// database ended among them (a checkpoint that runs out of memory
// invalidates it, and every table in it is gone, aloud: `DATABASE ENDED`);
// the rest it prints. A grouping's own runs are `groupings.ts`'.
//
// Its passes (`--only`, all by default), each case in a page of its own:
// - `load`: a CSV and a JSON Lines file (`data/drop/text-1g.*`) read as the
//   crate's load does (8 MiB cut at a line's end, a table a chunk in
//   `tycho_csv`, a `CHECKPOINT` after every fourth of a CSV's and each of a
//   JSON Lines file's), with no budget, over `--held` MiB of tables already
//   in `tycho_view` (2,100 by default, so each chunk's file is opened and
//   stored past 2 GiB; 0 for a load that gets there by itself), until DuckDB
//   refuses or the file has been read `--times` over (2). Then every chunk's
//   rows are read back: each chunk's count against the lines handed over in
//   it, and all their ids' sum and a hash of every value against native
//   DuckDB's of the same rows.
// - `build`: `CREATE TABLE … AS` in `tycho_view` of every row of a Parquet
//   file (`asteroids-x3.parquet`) over the same held tables, again and
//   again until refused, each read back the same way.
// - `sort`, `sort-twice`, `medians`, `medians-five`: a sort's copy of that
//   file, of it twice over (about 3.4 GiB of peak), and three medians and
//   five by 1.57 million keys over `asteroids-x27.parquet`, each at every
//   setting of `--at`, a page of the file read once a second beside it.
// - `kept`: tables that don't compress (64 MiB each, checkpointed) made
//   until DuckDB refuses, at every setting of `--at`: how much is kept, what
//   `sql::MEMORY_SQL` counts of it, every table read back, and what is given
//   back once they're dropped.
//
// `--at limit:spill,…`: DuckDB's own limit (MiB, or `own`) and the spill's
// cap (MiB, 0 for none), set before the lock (`limits-side.ts`).
//
// Usage: node apps/tycho/perf/limits.ts [url] [--only passes] [--at own:0,own:2048]
//        [--browsers chromium,firefox,webkit] [--files text-1g.csv,text-1g.jsonl]
//        [--held MiB] [--times n] [--out file]
// Needs `just tycho drop-files x3.parquet x27.parquet` and `just tycho
// jsonl-files text`. A case holds up to 4 GiB of the machine's memory, and
// the spill's cap on top: run one at a time.

import { appendFileSync, existsSync, mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { chromium, firefox, webkit, type Browser, type BrowserType, type Page, type Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { MEMORY_SQL } from './duckdb-side.ts';
import { ANSWER_MS, MIB, heldIn, sendBeforeLock, settled, statements, tabFootprint, watchWorker, within, type Settings } from './limits-side.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const PASSES = ['load', 'build', 'sort', 'sort-twice', 'medians', 'medians-five', 'kept'];
const passes = flag('only')?.split(',') ?? PASSES;
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
const browsers = flag('browsers')?.split(',') ?? ['chromium'];
const files = flag('files')?.split(',') ?? ['text-1g.csv', 'text-1g.jsonl'];
const heldMib = Number(flag('held') ?? 2100);
const times = Number(flag('times') ?? 2);
const at: Settings[] = (flag('at') ?? 'own:0').split(',').map((text) => {
  const [limit, spill] = text.split(':');
  return { limit: limit === 'own' ? null : Number(limit), spill: Number(spill) };
});
if (passes.some((pass) => !PASSES.includes(pass)) || browsers.some((name) => !(name in BROWSERS)) || at.some(({ limit, spill }) => Number.isNaN(limit) || Number.isNaN(spill))) {
  console.error(`--only takes ${PASSES.join(', ')}; --browsers ${Object.keys(BROWSERS).join(', ')}; --at limit:spill,…`);
  process.exit(2);
}
const DROP = join(import.meta.dirname, '../data/drop');
const RAW = join(import.meta.dirname, 'results/raw');
mkdirSync(RAW, { recursive: true });
const out = flag('out') ?? join(RAW, `limits-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
const LONG = 600_000;
const X3 = 'asteroids-x3.parquet';
const X27 = 'asteroids-x27.parquet';
const COUNTED = `coalesce((${MEMORY_SQL}), 0)`;

type Bridge = {
  registerFile(name: string, source: File): Promise<unknown>;
  query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
};
type CheckGlobal = { __tychoBridge?: Bridge };
interface Side {
  page: Page;
  worker: Worker;
  footprint: () => Promise<number | null>;
}

let nextId = 975_000;
/** `sql`'s rejection's message, or null when it answers; thrown where it
 *  does neither in `ms` (`LONG` for a build). */
const send = (page: Page, sql: string, background = false, ms = ANSWER_MS): Promise<string | null> =>
  within(ms, 'DuckDB', page.evaluate(
    ([sql, id, background]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number, { background: background as boolean }).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++, background] as const,
  ));
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow). */
async function read(page: Page, sql: string): Promise<string> {
  const message = await send(page, `SELECT error('limits-read:' || coalesce((${sql})::VARCHAR, '') || ':limits-end')`);
  const value = message?.match(/limits-read:([\s\S]*?):limits-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read: ${message?.split('\n')[0] ?? 'it answered'}`);
  return value;
}
const counted = async (page: Page) => Number(await read(page, COUNTED)) / MIB;
const words = (message: string) => message.split('\n').filter(Boolean).slice(0, 2).join(' | ').slice(0, 260);
/** DuckDB's words once a failed checkpoint ended a database. */
const ENDED = /has been invalidated/;

/** Native DuckDB, for what an answer must be. */
async function native(sql: string): Promise<string> {
  const { DuckDBInstance } = createRequire(join(import.meta.dirname, '../data/package.json'))('@duckdb/node-api') as typeof import('../data/node_modules/@duckdb/node-api');
  const instance = await DuckDBInstance.create(':memory:', { memory_limit: '4GB', threads: '4', temp_directory: process.env.TMPDIR ?? '', max_temp_directory_size: '20GB' });
  const connection = await instance.connect();
  try {
    return String((await connection.runAndReadAll(sql)).getRows()[0]![0]);
  } finally {
    connection.closeSync();
    instance.closeSync();
  }
}
const digest = (relation: string) => `(SELECT count(*) || ' ' || coalesce(sum(hash(t)), 0) FROM ${relation} t)`;

let failures = 0;
function report(browser: string, pass: string, settings: Settings, ok: boolean, text: string, line: Record<string, unknown>): void {
  if (!ok) failures += 1;
  console.log(`${ok ? 'ok  ' : 'FAIL'}  ${browser.padEnd(8)} ${pass.padEnd(22)} ${settings.limit ?? 'own'}:${settings.spill}  ${text}`);
  appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), browser, pass, settings, ok, ...line })}\n`);
}

/** A page with the engine locked under `settings`, `path` handed over as
 *  `name` (registered whole) or left in the script's own input. */
async function open(browser: Browser, settings: Settings, path?: string, name?: string): Promise<Side> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(sendBeforeLock, statements(settings));
  const page = await context.newPage();
  page.setDefaultTimeout(0);
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, LONG);
  await settled(page);
  const worker = await watchWorker(page);
  // A call that reaches the runtime, so the worker's heap is known.
  await read(page, "(SELECT count(*) FROM glob('tycho/none'))");
  if (path) {
    if (!existsSync(path)) throw new Error(`${path} isn't there (the header says what builds it)`);
    await page.evaluate(() => {
      const input = document.createElement('input');
      input.type = 'file';
      input.id = 'limits-file';
      input.hidden = true;
      document.body.append(input);
    });
    await page.setInputFiles('#limits-file', path);
    if (name) {
      await page.evaluate((name) => {
        const input = document.getElementById('limits-file') as HTMLInputElement;
        return (globalThis as CheckGlobal).__tychoBridge!.registerFile(name, input.files![0]!).then(() => {});
      }, name);
    }
  }
  return { page, worker, footprint: tabFootprint(browser) };
}

/** A table of 64 MiB no compression shrinks: a hash of each number from
 *  `at` × 8 Mi on. */
const TABLE_ROWS = 8 * MIB;
const fill = (at: number) => `SELECT hash(i) AS h FROM range(${at * TABLE_ROWS}, ${(at + 1) * TABLE_ROWS}) r(i)`;
/** `mib` of them in `tycho_view.held<n>`. */
async function hold(page: Page, mib: number): Promise<number> {
  const count = Math.ceil(mib / 64);
  for (let i = 0; i < count; i++) {
    const made = (await send(page, `CREATE TABLE tycho_view.held${i} AS ${fill(i)}`)) ?? (await send(page, 'CHECKPOINT tycho_view'));
    if (made) throw new Error(`holding ${mib} MiB, table ${i}: ${words(made)}`);
  }
  return count;
}
/** Whether every held table still holds its rows: null, or which don't. */
async function heldWhole(page: Page, count: number, prefix = 'held'): Promise<string | null> {
  const wrong: string[] = [];
  for (let i = 0; i < count; i++) {
    const sum = (relation: string) => `(SELECT count(*) || ' ' || sum(h) FROM ${relation})`;
    const same = await read(page, `${sum(`tycho_view.${prefix}${i}`)} = ${sum(`(${fill(i)})`)}`).catch((error: Error) => error.message);
    if (ENDED.test(same)) return 'DATABASE ENDED, every table in it gone';
    if (same !== 'true') wrong.push(`${prefix}${i} (${same})`);
  }
  return wrong.length ? wrong.join(', ') : null;
}
/** After a refusal: whether DuckDB reads, checkpoints, and writes again. */
async function answersAfter(page: Page, database: string, drop: string[]): Promise<{ ok: boolean; said: string }> {
  return asksAfter(page, database, drop).catch((error: Error) => ({ ok: false, said: `NO ANSWER (${words(error.message)})` }));
}
async function asksAfter(page: Page, database: string, drop: string[]): Promise<{ ok: boolean; said: string }> {
  const checkpointed = await send(page, `CHECKPOINT ${database}`);
  const reads = await read(page, '42').catch((error: Error) => error.message);
  for (const sql of drop) await send(page, sql);
  const writes = (await send(page, `CREATE OR REPLACE TABLE ${database}.after_refusal AS SELECT 1 AS x`)) ?? 'writes';
  const ok = reads === '42' && writes === 'writes';
  if (ENDED.test(checkpointed ?? '') || ENDED.test(writes)) return { ok: false, said: `DATABASE ENDED (${database}), ${reads === '42' ? 'the engine up' : `the engine doesn't read (${reads})`}` };
  return { ok, said: `${checkpointed ? `its checkpoint refused (${words(checkpointed)})` : 'checkpoints'}, ${reads === '42' ? 'reads' : `doesn't read (${reads})`}, ${writes === 'writes' ? 'writes' : `doesn't write (${words(writes)})`}` };
}

const TEXT_COLUMNS = "{'id': 'BIGINT', 'model': 'VARCHAR', 'prompt': 'VARCHAR', 'reply': 'VARCHAR', 'score': 'DOUBLE', 'latency_ms': 'BIGINT', 'at': 'VARCHAR'}";
const textReader = (csv: boolean, name: string, header: boolean) =>
  csv ? `read_csv('${name}', auto_detect = false, header = ${header}, delim = ',', quote = '"', escape = '"', columns = ${TEXT_COLUMNS})` : `read_json('${name}', format = 'newline_delimited', records = true, columns = ${TEXT_COLUMNS})`;

interface Loaded {
  chunks: number;
  /** The rows handed over in each chunk stored: its lines, less a header. */
  lines: number[];
  bytes: number;
  refused: string | null;
  seconds: number;
}
/** The load, in the page: chunks cut, registered, and stored until refused. */
async function loadInPage({ csv, columns, times }: { csv: boolean; columns: string; times: number }): Promise<Loaded> {
  const bridge = (globalThis as CheckGlobal).__tychoBridge!;
  const file = (document.getElementById('limits-file') as HTMLInputElement).files![0]!;
  let id = 976_000;
  const started = performance.now();
  const loaded: Loaded = { chunks: 0, lines: [], bytes: 0, refused: null, seconds: 0 };
  const CHUNK = 8 << 20;
  try {
    for (let pass = 0; pass < times; pass++) {
      for (let from = 0; from < file.size; ) {
        let end = Math.min(from + CHUNK, file.size);
        if (end < file.size) {
          const back = new Uint8Array(await file.slice(end - (64 << 10), end).arrayBuffer());
          end -= back.length - 1 - back.lastIndexOf(10);
        }
        const text = new Uint8Array(await file.slice(from, end).arrayBuffer());
        let lines = text.at(-1) === 10 ? 0 : 1;
        for (let at = text.indexOf(10); at >= 0; at = text.indexOf(10, at + 1)) lines += 1;
        const name = `tycho/limits-${loaded.chunks}`;
        await bridge.registerFile(name, new File([file.slice(from, end)], 'chunk'));
        const reader = csv ? `read_csv('${name}', auto_detect = false, header = ${from === 0}, delim = ',', quote = '"', escape = '"', columns = ${columns})` : `read_json('${name}', format = 'newline_delimited', records = true, columns = ${columns})`;
        await bridge.query(`CREATE TABLE tycho_csv.chunk${loaded.chunks} AS SELECT * FROM ${reader}`, id++);
        loaded.chunks += 1;
        loaded.lines.push(lines - (csv && from === 0 ? 1 : 0));
        loaded.bytes += end - from;
        from = end;
        if (!csv || loaded.chunks % 4 === 0) await bridge.query('CHECKPOINT tycho_csv', id++);
      }
    }
  } catch (error) {
    loaded.refused = error instanceof Error ? error.message : String(error);
  }
  loaded.seconds = (performance.now() - started) / 1000;
  return loaded;
}

async function load(browser: Browser, name: string, settings: Settings, file: string): Promise<void> {
  const csv = file.endsWith('.csv');
  const { page, worker, footprint } = await open(browser, settings, join(DROP, file));
  try {
    const held = await hold(page, heldMib);
    const before = await counted(page);
    const loaded = await within(LONG, 'the load', page.evaluate(loadInPage, { csv, columns: TEXT_COLUMNS, times }));
    const [memory, holds, tab] = [await counted(page).catch(() => NaN), await heldIn(worker), await footprint()];
    // Each chunk's rows, sixteen tables a query.
    let [rows, ids, hashed] = [0n, 0n, 0n];
    let unread: string | null = null;
    const short: string[] = [];
    for (let i = 0; i < loaded.chunks && !unread; i += 16) {
      const parts = Array.from({ length: Math.min(16, loaded.chunks - i) }, (_, at) => `SELECT ${i + at} AS chunk, count(*) AS n, coalesce(sum(id), 0) AS ids, coalesce(sum(hash(t)), 0) AS h FROM tycho_csv.chunk${i + at} t`);
      try {
        const [counts, s, h] = (await read(page, `SELECT string_agg(n::VARCHAR, ',' ORDER BY chunk) || ' ' || sum(ids) || ' ' || sum(h) FROM (${parts.join(' UNION ALL ')})`)).split(' ');
        const each = counts!.split(',').map(Number);
        if (each.length !== parts.length) throw new Error(`${each.length} counts for ${parts.length} chunks`);
        for (const [at, n] of each.entries()) if (n !== loaded.lines[i + at]) short.push(`chunk ${i + at} holds ${n} of ${loaded.lines[i + at]}`);
        [rows, ids, hashed] = [rows + BigInt(each.reduce((sum, n) => sum + n, 0)), ids + BigInt(s!), hashed + BigInt(h!)];
      } catch (error) {
        unread = error instanceof Error ? error.message : String(error);
      }
    }
    // The same rows natively: the file read `whole` times, and `rest` of it.
    const path = join(DROP, file).replaceAll("'", "''");
    const all = BigInt(await native(`SELECT count(*) FROM ${textReader(csv, path, true)}`));
    const [whole, rest] = [rows / all, rows % all];
    const sums = async (some: string) => (await native(`SELECT coalesce(sum(id), 0) || ' ' || coalesce(sum(hash(t)), 0) FROM (SELECT * FROM ${textReader(csv, path, true)} ${some}) t`)).split(' ').map(BigInt) as [bigint, bigint];
    const [[allIds, allHash], [restIds, restHash]] = [whole ? await sums('') : [0n, 0n], await sums(`WHERE id < ${rest}`)];
    const same = !unread && !short.length && ids === whole * allIds + restIds && hashed === whole * allHash + restHash && (loaded.refused !== null || rows === all * BigInt(times));
    const heldStill = await heldWhole(page, held);
    const after = await answersAfter(page, 'tycho_csv', Array.from({ length: Math.min(8, loaded.chunks) }, (_, i) => `DROP TABLE tycho_csv.chunk${i}`));
    report(
      name,
      `load ${file}`,
      settings,
      same && !heldStill && after.ok,
      `${loaded.chunks} chunks, ${(loaded.bytes / 1e9).toFixed(2)} GB, ${rows} rows in ${loaded.seconds.toFixed(0)} s, ${unread ? `UNREAD (${unread})` : same ? 'every row handed over, every value the file’s' : `NOT THE FILE’S${short.length ? ` (${short.length} chunks short: ${short.slice(0, 5).join(', ')})` : ''}`}; ` +
        `counted ${before.toFixed(0)} → ${memory.toFixed(0)} MiB, heap ${(holds.heap / MIB).toFixed(0)}, spill ${(holds.mostBuffers / MIB).toFixed(0)}, tab ${tab?.toFixed(0) ?? '–'}${heldStill ? `; HELD LOST: ${heldStill}` : ''}\n        ${loaded.refused ? `refused: ${words(loaded.refused)}` : 'never refused'}; after: ${after.said}`,
      { file, held: heldMib, ...loaded, lines: loaded.lines.reduce((sum, n) => sum + n, 0), short, rows: String(rows), same, before, memory, holds, tab, heldStill, after },
    );
  } finally {
    await page.context().close();
  }
}

async function build(browser: Browser, name: string, settings: Settings): Promise<void> {
  const source = `tycho/${X3}`;
  const { page, worker } = await open(browser, settings, join(DROP, X3), source);
  try {
    const held = await hold(page, heldMib);
    const truth = await native(`SELECT ${digest(`read_parquet('${join(DROP, X3)}')`)}`);
    const sizes: string[] = [];
    let refused: string | null = null;
    let wrong = 0;
    for (let i = 0; i < 40 && !refused; i++) {
      refused = (await send(page, `CREATE TABLE tycho_view.build${i} AS SELECT * FROM read_parquet('${source}')`)) ?? (await send(page, 'CHECKPOINT tycho_view'));
      if (refused) break;
      const here = await read(page, digest(`tycho_view.build${i}`)).catch((error: Error) => error.message);
      if (here !== truth) wrong += 1;
      sizes.push((await counted(page)).toFixed(0));
    }
    const heldStill = await heldWhole(page, held);
    const holds = await heldIn(worker);
    const after = await answersAfter(page, 'tycho_view', ['DROP TABLE tycho_view.held0', 'DROP TABLE tycho_view.held1']);
    report(
      name,
      'build x3',
      settings,
      wrong === 0 && !heldStill && after.ok,
      `${sizes.length} copies of 4.7 M rows, ${wrong ? `${wrong} WRONG` : 'each whole'}; counted after each: ${sizes.join(', ')} MiB; heap ${(holds.heap / MIB).toFixed(0)}${heldStill ? `; HELD LOST: ${heldStill}` : ''}\n        ${refused ? `refused: ${words(refused)}` : 'never refused'}; after: ${after.said}`,
      { held: heldMib, sizes, wrong, refused, holds, heldStill, after },
    );
  } finally {
    await page.context().close();
  }
}

const medians = (columns: string[]) => (file: string) => `SELECT pdes, count(*) AS n, ${columns.map((column) => `median(${column}) AS m_${column}`).join(', ')} FROM read_parquet('${file}') GROUP BY pdes`;
const every = (file: string) => `SELECT * FROM read_parquet('${file}')`;
/** A build's file, its rows, the order they're stored in, and whether it
 *  runs in the background, as the app sends each. */
const BUILDS: Record<string, { file: string; rows: (file: string) => string; order: string; background: boolean }> = {
  sort: { file: X3, rows: every, order: 'ORDER BY H NULLS LAST', background: false },
  'sort-twice': { file: X3, rows: (file) => `SELECT * FROM (${every(file)} UNION ALL ${every(file)})`, order: 'ORDER BY H NULLS LAST', background: false },
  medians: { file: X27, rows: medians(['H', 'a', 'e']), order: 'ORDER BY n DESC, pdes NULLS LAST', background: true },
  'medians-five': { file: X27, rows: medians(['H', 'a', 'e', 'i', 'q']), order: 'ORDER BY n DESC, pdes NULLS LAST', background: true },
};
const truths = new Map<string, string>();
/** A build's digest on native DuckDB, once a pass: a grouping's a sixteenth
 *  of its keys at a time (a digest is made of sums), since the medians whole
 *  spill past 20 GB. */
async function truthOf(pass: string): Promise<string> {
  const { file, rows } = BUILDS[pass]!;
  const known = truths.get(pass);
  if (known) return known;
  const all = rows(join(DROP, file));
  const grouped = / GROUP BY pdes$/;
  const parts = grouped.test(all) ? Array.from({ length: 16 }, (_, part) => all.replace(grouped, ` WHERE hash(pdes) % 16 = ${part} GROUP BY pdes`)) : [all];
  let [count, hash] = [0n, 0n];
  for (const part of parts) {
    const [n, h] = (await native(`SELECT ${digest(`(${part})`)}`)).split(' ').map(BigInt);
    [count, hash] = [count + n!, hash + h!];
  }
  truths.set(pass, `${count} ${hash}`);
  return `${count} ${hash}`;
}

async function buildAt(browser: Browser, name: string, settings: Settings, pass: string): Promise<void> {
  const { file, rows, order, background } = BUILDS[pass]!;
  const source = `tycho/${file}`;
  const { page, worker, footprint } = await open(browser, settings, join(DROP, file), source);
  try {
    const total = Number(await read(page, `(SELECT count(*) FROM read_parquet('${source}'))`));
    const middle = Math.floor(total / 2);
    let building = true;
    let [peak, tab] = [0, 0];
    const pages: number[] = [];
    const refusedPages: string[] = [];
    const watch = Promise.all([
      (async () => {
        while (building) {
          peak = Math.max(peak, await counted(page).catch(() => 0));
          tab = Math.max(tab, (await footprint().catch(() => null)) ?? 0);
          // wait: poll
          await new Promise((done) => setTimeout(done, 250));
        }
      })(),
      (async () => {
        while (building) {
          const sent = Date.now();
          const failed = await send(page, `SELECT * FROM read_parquet('${source}') WHERE file_row_number >= ${middle} AND file_row_number < ${middle + 1024}`).catch((error: Error) => error.message);
          if (failed) refusedPages.push(failed);
          else pages.push(Date.now() - sent);
          // wait: fixed, a page asked once a second, as a slow scroll does
          await new Promise((done) => setTimeout(done, 1000));
        }
      })(),
    ]);
    const start = Date.now();
    let refused: string | null;
    let seconds: number;
    try {
      refused = (await send(page, `CREATE TABLE tycho_view.built AS ${rows(source)} ${order}`, background, LONG)) ?? (await send(page, 'CHECKPOINT tycho_view'));
    } finally {
      seconds = (Date.now() - start) / 1000;
      building = false;
      await watch;
    }
    const holds = await heldIn(worker);
    let answer = 'refused';
    let ok = true;
    if (!refused) {
      const here = await read(page, digest('tycho_view.built')).catch((error: Error) => error.message);
      // The run is kept where the check itself fails.
      const truth = await truthOf(pass).catch((error: Error) => `none: ${words(error.message)}`);
      ok = here === truth;
      answer = ok ? 'right' : truth.startsWith('none') ? `UNCHECKED (${truth})` : `WRONG (${here}, native ${truth})`;
    }
    const after = await answersAfter(page, 'tycho_view', ['DROP TABLE IF EXISTS tycho_view.built']);
    const freed = await heldIn(worker);
    const slowest = Math.max(0, ...pages);
    report(
      name,
      pass,
      settings,
      ok && after.ok,
      `${answer} in ${seconds.toFixed(1)} s; counted at most ${peak.toFixed(0)} MiB, heap ${(holds.heap / MIB).toFixed(0)}, spill ${(holds.mostBuffers / MIB).toFixed(0)}, both ${(holds.most / MIB).toFixed(0)}, tab ${tab.toFixed(0) || '–'}; spill once dropped ${(freed.buffers / MIB).toFixed(0)}; ${pages.length} pages beside it, the slowest ${slowest} ms${refusedPages.length ? `, and ${refusedPages.length} REFUSED (${words(refusedPages[0]!)})` : ''}` +
        (refused ? `\n        refused: ${words(refused)}; after: ${after.said}` : ''),
      { seconds, peak, tab, holds, freed, pages, refusedPages, refused, answer, after },
    );
  } finally {
    await page.context().close();
  }
}

async function kept(browser: Browser, name: string, settings: Settings): Promise<void> {
  const { page, worker, footprint } = await open(browser, settings);
  try {
    let refused: string | null = null;
    let count = 0;
    let last = 0;
    const start = Date.now();
    for (; count < 120; count++) {
      refused = (await send(page, `CREATE TABLE tycho_view.kept${count} AS ${fill(count)}`)) ?? (await send(page, 'CHECKPOINT tycho_view'));
      if (refused) break;
      last = await counted(page);
    }
    const seconds = (Date.now() - start) / 1000;
    const [holds, tab, says] = [await heldIn(worker), await footprint(), await counted(page).catch(() => NaN)];
    const readStart = Date.now();
    const lost = await heldWhole(page, count, 'kept');
    const readSeconds = (Date.now() - readStart) / 1000;
    const after = await answersAfter(page, 'tycho_view', Array.from({ length: count }, (_, i) => `DROP TABLE tycho_view.kept${i}`));
    const freed = await heldIn(worker);
    report(
      name,
      'kept',
      settings,
      !lost && after.ok,
      `${count} tables, ${count * 64} MiB, in ${seconds.toFixed(0)} s, ${lost ? `${lost.startsWith('DATABASE') ? lost : `LOST: ${lost.slice(0, 300)}`}` : `each whole, read back in ${readSeconds.toFixed(0)} s`}; MEMORY_SQL said ${last.toFixed(0)} MiB after the last and ${says.toFixed(0)} after the refusal, heap ${(holds.heap / MIB).toFixed(0)}, spill ${(holds.buffers / MIB).toFixed(0)}, tab ${tab?.toFixed(0) ?? '–'}; spill once dropped ${(freed.buffers / MIB).toFixed(0)}\n        ${refused ? `refused: ${words(refused)}` : 'never refused'}; after: ${after.said}`,
      { count, last, seconds, readSeconds, holds, tab, says, lost, refused, after, freed },
    );
  } finally {
    await page.context().close();
  }
}

console.log(`into ${out}`);
for (const name of browsers) {
  const browser = await BROWSERS[name]!.launch();
  try {
    for (const settings of at) {
      for (const pass of passes) {
        const cases: [string, () => Promise<void>][] =
          pass === 'load' ? files.map((file) => [`load ${file}`, () => load(browser, name, settings, file)]) : [[pass, () => (pass === 'build' ? build(browser, name, settings) : pass === 'kept' ? kept(browser, name, settings) : buildAt(browser, name, settings, pass))]];
        for (const [label, run] of cases) {
          await run().catch((error: unknown) => report(name, label, settings, false, `the run itself failed: ${words(error instanceof Error ? error.message : String(error))}`, { failed: String(error) }));
        }
      }
    }
  } finally {
    await browser.close();
  }
}
console.log(failures ? `\nFAIL: ${failures} case(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
