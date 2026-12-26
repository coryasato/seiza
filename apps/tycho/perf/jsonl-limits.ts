// A JSON Lines file's limits, tried below the app: what DuckDB holds of a
// file read in chunks as Tycho reads a CSV, how long the first rows and the
// last take, what a chunk costs against a CSV's of the same rows, what
// finding a chunk's end costs, and what one more pass of the whole file for
// its keys would cost before the first chunk. The measurement the JSON
// Lines size limit is decided from (the notes, `docs/research/tycho-jsonl.md`
// at the repo root). By hand, on the release build, through `?bench`'s
// bridge, in Chromium, Firefox, and WebKit. It judges nothing: it prints
// each figure, and the verdict is read from them.
//
// The JSON extension is no part of the build: `json-extension.ts` serves
// and loads it (a proxy of the script's own, an init script before the lock).
//
// The load is the script's own stand-in for the crate's (`crate/src/chunked.rs`),
// written in the page: a file handed over as a visitor's is, cut where a
// line ends (the last line end in the 64 KiB before the size aimed at, read
// alone; a line longer than that is followed to its end), each chunk a
// slice registered under its own name and copied into its own table in
// `tycho_csv` (`CREATE TABLE … AS SELECT * FROM read_json(…)`, its columns
// fixed from the first chunk's sniff with the options the notes arrived at),
// the next chunk's size aimed at 200 ms as `chunked::Sizer` aims it (1 to
// 8 MiB), DuckDB's counted memory (`MEMORY_SQL`) asked after every chunk. A
// `.csv` file is read the same way by `read_csv`, its columns fixed from a
// `DESCRIBE` of its first chunk: a CSV's cost in this harness, without the
// crate's guard against zeros (which reads its number columns as text and
// casts them), so the app's own CSV load is a little slower than this one;
// a CSV's misfit widens its column to text and the chunk is read again, as
// the crate's does, and a JSON Lines chunk that fails stops the load there.
//
// Its passes (`--only`, all by default), each file in a context of its own:
// - `load`: the load above: the first rows (the first chunk's sniff, its
//   table, and a page of 1,024 rows read from it), every chunk's time (its
//   end found, its registration, its table), the whole, the rows against
//   the manifest's, DuckDB's memory at the end and at its highest, the
//   tables' own bytes, and the page's own heap where a browser tells it;
//   then the tables dropped and the memory read again. It stops where the
//   crate's load would, at `chunked::MEMORY_BUDGET`, and says how much of the
//   file it had read. `--checkpoint n` sends `CHECKPOINT tycho_csv` after
//   every `n`th chunk (the crate's load of a JSON Lines file sends one
//   after every chunk, a CSV's after every fourth, `csv::CHECKPOINT_EVERY`;
//   DuckDB compacts the tables on a schedule of its own).
// - `keys`: the whole file registered once and read for its keys before any
//   chunk: DuckDB's sniff of every line (`sample_size = -1`), every key by
//   `json_keys` over `read_ndjson_objects`, and the file's bytes read in the
//   page for its line ends alone (what a scanner that reads every byte
//   costs), and a count of its lines by DuckDB; each with DuckDB's memory at
//   its end, and the sniff's and the keys' answers printed, to read against
//   the load's columns by eye.
//
// - `ways`: one chunk of each 100 MB file (`--chunk-mib`, 8 by default,
//   from 16 MiB into the file) read each way a late key or a later misfit
//   could be caught, `--runs` times each (5): its columns fixed (what the
//   load does); sniffed whole and read, so every chunk has its own types,
//   and sniffed at the default sample; the sniff alone, whole and one level
//   deep; every key of every line; its
//   nested columns fixed as JSON; its integer columns read as their JSON
//   text and guarded against a decimal; every column as JSON.
//
// Each line is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/jsonl-limits.ts [url] [--only load,keys,ways]
//        [--files flat-100m,flat-100m.csv,…] [--browsers chromium,firefox,webkit]
//        [--runs n] [--chunk-mib n] [--checkpoint n] [--port n] [--out file]
// `url` is the release build's (`just tycho preview`, the default). Needs
// `just tycho jsonl-files`.

import { appendFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, firefox, webkit, type Browser, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { ensureExtension, loadBeforeLock, startProxy, type CheckGlobal, type Proxy } from './json-extension.ts';
import { MEMORY_SQL, TABLES_BYTES } from './duckdb-side.ts';

const upstream = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const RAW = join(import.meta.dirname, 'results/raw');
const TIMEOUT = 120_000;
const MIB = 1 << 20;
const PORT = Number(flag('port') ?? 4393);
const passes = list('only') ?? ['load', 'keys', 'ways'];
const runs = Number(flag('runs') ?? 5);
const chunkMib = Number(flag('chunk-mib') ?? 8);
const checkpoint = Number(flag('checkpoint') ?? 0);
/** `chunked::MEMORY_BUDGET`. */
const BUDGET = (() => {
  const mibs = Number(readFileSync(join(import.meta.dirname, '../crate/src/chunked.rs'), 'utf8').match(/pub const MEMORY_BUDGET: u64 = (\d+) << 20;/)?.[1]);
  if (!mibs) throw new Error("couldn't read MEMORY_BUDGET from crate/src/chunked.rs");
  return mibs * MIB;
})();
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
const browsers = list('browsers') ?? ['chromium', 'firefox', 'webkit'];
const FILES = ['flat-100m.jsonl', 'flat-100m.csv', 'text-100m.jsonl', 'embeddings-100m.jsonl', 'flat-1g.jsonl', 'flat-1g.csv', 'text-1g.jsonl', 'embeddings-1g.jsonl'];
const files = (list('files') ?? FILES).map((name) => (/\.(jsonl|csv)$/.test(name) ? name : `${name}.jsonl`));
const manifest = JSON.parse(readFileSync(join(DATA, 'MANIFEST.json'), 'utf8')) as Record<string, { rows?: number; bytes?: number }>;
const out = flag('out') ?? join(RAW, `jsonl-limits-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);

async function fresh(browser: Browser, proxy: Proxy): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(loadBeforeLock);
  const page = await context.newPage();
  page.setDefaultTimeout(0);
  const url = new URL(proxy.url);
  url.searchParams.set('bench', '');
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  return { context, page };
}
/** The file at `path` handed to the page as a visitor's is (an input of
 *  the script's own): no byte crosses here. */
async function hand(page: Page, path: string): Promise<void> {
  await page.evaluate(() => {
    const input = document.createElement('input');
    input.type = 'file';
    input.id = 'bench-file';
    input.style.display = 'none';
    document.body.append(input);
  });
  await page.setInputFiles('#bench-file', path);
}

interface Chunk {
  bytes: number;
  cut: number;
  register: number;
  create: number;
  /** A `CHECKPOINT` of the script's own after it (`--checkpoint`), else 0. */
  checkpoint: number;
  memory: number;
}
interface Loaded {
  error: string | null;
  /** A CSV's columns widened to text, and the chunk each was widened at. */
  widened: string[];
  /** The bytes read when DuckDB's memory reached the budget, if it did. */
  stopped: number | null;
  columns: string;
  sniff: number;
  firstRows: number;
  total: number;
  chunks: Chunk[];
  rows: number;
  memory: number;
  peak: number;
  tables: number;
  heap: number | null;
  dropped: number;
}
/** The load, in the page: see the header. */
function loadInPage({ csv, memorySql, tablesSql, checkpoint, budget }: { csv: boolean; memorySql: string; tablesSql: string; checkpoint: number; budget: number }): Promise<Loaded> {
  const g = globalThis as unknown as CheckGlobal;
  const bridge = g.__tychoBridge!;
  const file = (document.getElementById('bench-file') as HTMLInputElement).files![0]!;
  let id = 981_000;
  const query = (sql: string) => bridge.query(sql, id++);
  const read = async (sql: string): Promise<string> => {
    try {
      await query(`SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`);
    } catch (error) {
      const value = (error instanceof Error ? error.message : String(error)).match(/read-value:([\s\S]*?):read-end/)?.[1];
      if (value !== undefined) return value;
      throw error;
    }
    throw new Error('it answered');
  };
  const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;
  const MIB = 1 << 20;
  const BACK = 64 << 10;
  /** Where the chunk that starts at `from` and aims at `aim` bytes ends. */
  const cut = async (from: number, aim: number): Promise<number> => {
    const want = from + aim;
    if (want >= file.size) return file.size;
    const start = Math.max(from, want - BACK);
    const tail = new Uint8Array(await file.slice(start, want).arrayBuffer());
    const at = tail.lastIndexOf(10);
    if (at >= 0) return start + at + 1;
    // A line longer than the look back: followed to its end.
    for (let pos = want; pos < file.size; pos += MIB) {
      const more = new Uint8Array(await file.slice(pos, pos + MIB).arrayBuffer());
      const next = more.indexOf(10);
      if (next >= 0) return pos + next + 1;
    }
    return file.size;
  };
  const answer: Loaded = { error: null, widened: [], stopped: null, columns: '', sniff: 0, firstRows: 0, total: 0, chunks: [], rows: 0, memory: 0, peak: 0, tables: 0, heap: null, dropped: 0 };
  const run = async () => {
    const started = performance.now();
    await query('CREATE SCHEMA IF NOT EXISTS tycho_csv.limits');
    let from = 0;
    let aim = MIB;
    let fixed = '';
    for (let index = 0; from < file.size; index++) {
      const cutStart = performance.now();
      const end = await cut(from, aim);
      const cutMs = performance.now() - cutStart;
      const name = `tycho/limits-${index}.${csv ? 'csv' : 'jsonl'}`;
      const registerStart = performance.now();
      await bridge.registerFile(name, new File([file.slice(from, end)], `chunk-${index}`));
      const registerMs = performance.now() - registerStart;
      const createStart = performance.now();
      if (index === 0) {
        const reader = csv ? `read_csv(${literal(name)}, header = true, delim = ',', quote = '"', escape = '"', sample_size = -1)` : `read_json(${literal(name)}, format = 'newline_delimited', records = true, map_inference_threshold = -1, sample_size = -1)`;
        const described = await read(`SELECT array_to_string(list(column_name || chr(29) || column_type), chr(30)) FROM (DESCRIBE SELECT * FROM ${reader})`);
        const columns = described.split('\u001e').map((pair) => pair.split('\u001d') as [string, string]);
        answer.columns = columns.map(([name, type]) => `${name} ${type}`).join(', ');
        fixed = `columns = {${columns.map(([name, type]) => `${literal(name)}: ${literal(type)}`).join(', ')}}`;
        answer.sniff = performance.now() - createStart;
      }
      const reader = csv ? `read_csv(${literal(name)}, auto_detect = false, header = ${index === 0}, delim = ',', quote = '"', escape = '"', ${fixed})` : `read_json(${literal(name)}, format = 'newline_delimited', records = true, ${fixed})`;
      try {
        await query(`CREATE TABLE tycho_csv.limits.c${index} AS SELECT * FROM ${reader}`);
      } catch (error) {
        // A CSV's misfit names its column: widened to text, and the chunk read again, as `read::widen` does.
        const column = csv ? (error instanceof Error ? error.message : String(error)).match(/Error when converting column "([^"]+)"/)?.[1] : undefined;
        if (!column || !fixed.includes(`${literal(column)}: `)) throw error;
        fixed = fixed.replace(new RegExp(`(${literal(column).replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}: )'[^']*'`), "$1'VARCHAR'");
        answer.widened.push(`${column} at chunk ${index}`);
        await query(`CREATE TABLE tycho_csv.limits.c${index} AS SELECT * FROM ${reader.replace(/columns = \{.*\}/, fixed)}`);
      }
      const createMs = performance.now() - createStart;
      if (index === 0) {
        await query('SELECT * FROM tycho_csv.limits.c0 LIMIT 1024');
        answer.firstRows = performance.now() - started;
      }
      let checkpointMs = 0;
      if (checkpoint && index % checkpoint === checkpoint - 1) {
        const checkpointStart = performance.now();
        await query('CHECKPOINT tycho_csv');
        checkpointMs = performance.now() - checkpointStart;
      }
      const memory = Number(await read(memorySql));
      answer.chunks.push({ bytes: end - from, cut: cutMs, register: registerMs, create: createMs, checkpoint: checkpointMs, memory });
      // `chunked::check_chunk`: the load stops at the budget.
      if (memory >= budget) {
        answer.stopped = end;
        break;
      }
      answer.peak = Math.max(answer.peak, memory);
      // `chunked::Sizer::record`: the geometric mean of where it was and where this chunk says.
      const ideal = ((end - from) / Math.max(cutMs + registerMs + createMs + checkpointMs, 1)) * 200;
      aim = Math.min(Math.max(Math.floor(Math.sqrt(aim * ideal)), MIB), 8 * MIB);
      from = end;
    }
    answer.total = performance.now() - started;
    answer.memory = answer.chunks.at(-1)?.memory ?? 0;
    answer.tables = Number(await read(tablesSql.replace(/^SELECT /, 'SELECT ').replace(/;$/, '')));
    answer.rows = Number(await read("SELECT sum(estimated_size) FROM duckdb_tables() WHERE database_name = 'tycho_csv' AND schema_name = 'limits'"));
    answer.heap = (performance as unknown as { memory?: { usedJSHeapSize: number } }).memory?.usedJSHeapSize ?? null;
  };
  return run()
    .catch((error: unknown) => void (answer.error = `chunk ${answer.chunks.length}: ${error instanceof Error ? error.message : String(error)}`))
    .then(async () => {
      await query('DROP SCHEMA IF EXISTS tycho_csv.limits CASCADE').catch(() => {});
      await query('CHECKPOINT tycho_csv').catch(() => {});
      answer.dropped = Number(await read(memorySql).catch(() => 'NaN'));
      return answer;
    });
}

interface Keys {
  ways: { label: string; ms: number; memory: number; answer: string }[];
}
/** The whole file read for its keys, in the page: see the header. */
async function keysInPage({ memorySql }: { memorySql: string }): Promise<Keys> {
  const g = globalThis as unknown as CheckGlobal;
  const bridge = g.__tychoBridge!;
  const file = (document.getElementById('bench-file') as HTMLInputElement).files![0]!;
  let id = 985_000;
  const read = async (sql: string): Promise<string> => {
    try {
      await bridge.query(`SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`, id++);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      return message.match(/read-value:([\s\S]*?):read-end/)?.[1] ?? `ERROR ${message.split('\n')[0]}`;
    }
    return 'ERROR it answered';
  };
  const ways: Keys['ways'] = [];
  const timed = async (label: string, work: () => Promise<string>) => {
    const start = performance.now();
    const answer = await work();
    ways.push({ label, ms: performance.now() - start, memory: Number(await read(memorySql)), answer });
  };
  await timed('every line end, read in the page (8 MiB reads)', async () => {
    let lines = 0;
    for (let pos = 0; pos < file.size; pos += 8 << 20) {
      const bytes = new Uint8Array(await file.slice(pos, pos + (8 << 20)).arrayBuffer());
      for (let at = bytes.indexOf(10); at >= 0; at = bytes.indexOf(10, at + 1)) lines++;
    }
    return `${lines} line ends`;
  });
  await bridge.registerFile('tycho/limits-whole.jsonl', file);
  const whole = "'tycho/limits-whole.jsonl'";
  await timed("DuckDB's sniff of every line (sample_size = -1)", () =>
    read(`SELECT array_to_string(list(column_name || ' ' || column_type), ', ') FROM (DESCRIBE SELECT * FROM read_json(${whole}, format = 'newline_delimited', records = true, map_inference_threshold = -1, sample_size = -1))`),
  );
  await timed('every key, by json_keys over read_ndjson_objects', () => read(`SELECT array_to_string(list(DISTINCT k), ', ') FROM (SELECT unnest(json_keys(json)) AS k FROM read_ndjson_objects(${whole}))`));
  await timed('count(*) over read_ndjson_objects', () => read(`SELECT count(*) FROM read_ndjson_objects(${whole})`));
  return { ways };
}

interface Ways {
  bytes: number;
  rows: number;
  columns: string;
  ways: { label: string; ms: number[]; error: string | null }[];
}
/** One chunk read each way a late key or a later misfit could be caught, in the page: see the header. */
async function waysInPage({ runs, chunkBytes }: { runs: number; chunkBytes: number }): Promise<Ways> {
  const g = globalThis as unknown as CheckGlobal;
  const bridge = g.__tychoBridge!;
  const file = (document.getElementById('bench-file') as HTMLInputElement).files![0]!;
  let id = 988_000;
  const query = (sql: string) => bridge.query(sql, id++);
  const read = async (sql: string): Promise<string> => {
    try {
      await query(`SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`);
    } catch (error) {
      const value = (error instanceof Error ? error.message : String(error)).match(/read-value:([\s\S]*?):read-end/)?.[1];
      if (value !== undefined) return value;
      throw error;
    }
    throw new Error('it answered');
  };
  const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;
  // A chunk from inside the file: from the first line end past 16 MiB (or
  // the file's start) to the last one in the bytes after it.
  const from0 = Math.min(16 << 20, Math.max(0, file.size - chunkBytes));
  const head = new Uint8Array(await file.slice(from0, from0 + (1 << 20)).arrayBuffer());
  const from = from0 === 0 ? 0 : from0 + head.indexOf(10) + 1;
  const body = new Uint8Array(await file.slice(from, from + chunkBytes).arrayBuffer());
  const end = from + body.lastIndexOf(10) + 1;
  const name = 'tycho/limits-way.jsonl';
  await bridge.registerFile(name, new File([file.slice(from, end)], 'chunk'));
  await query('CREATE SCHEMA IF NOT EXISTS tycho_csv.limits');
  const BASE = `${literal(name)}, format = 'newline_delimited', records = true`;
  const SNIFF = `${BASE}, map_inference_threshold = -1`;
  const described = await read(`SELECT array_to_string(list(column_name || chr(29) || column_type), chr(30)) FROM (DESCRIBE SELECT * FROM read_json(${SNIFF}, sample_size = -1))`);
  const columns = described.split('\u001e').map((pair) => pair.split('\u001d') as [string, string]);
  const fixed = (retype: (type: string) => string) => `columns = {${columns.map(([name, type]) => `${literal(name)}: ${literal(retype(type))}`).join(', ')}}`;
  const nested = (type: string) => /^(STRUCT|MAP|UNION)\(|\]$/.test(type);
  const integer = (type: string) => /^(BIGINT|UBIGINT|HUGEINT|INTEGER)$/.test(type);
  const ident = (name: string) => `"${name.replaceAll('"', '""')}"`;
  const table = 'tycho_csv.limits.way';
  const create = (select: string) => `CREATE OR REPLACE TABLE ${table} AS ${select}`;
  // The guard: each integer column read as its JSON text, a value holding a
  // point or an exponent an error, the rest cast.
  const guarded = columns.map(([name, type]) => (integer(type) ? `CASE WHEN CAST(${ident(name)} AS VARCHAR) SIMILAR TO '.*[.eE].*' THEN error('not an integer in ' || ${literal(name)}) ELSE CAST(${ident(name)} AS ${type}) END AS ${ident(name)}` : ident(name))).join(', ');
  const cases: [string, string][] = [
    ['its columns fixed, into a table (what the load does)', create(`SELECT * FROM read_json(${BASE}, ${fixed((t) => t)})`)],
    ['sniffed whole and read, into a table (every chunk its own types)', create(`SELECT * FROM read_json(${SNIFF}, sample_size = -1)`)],
    ["sniffed at the default sample and read, into a table", create(`SELECT * FROM read_json(${SNIFF})`)],
    ['the sniff alone, whole', `DESCRIBE SELECT * FROM read_json(${SNIFF}, sample_size = -1)`],
    ['the sniff alone, whole, one level deep (maximum_depth = 1)', `DESCRIBE SELECT * FROM read_json(${SNIFF}, sample_size = -1, maximum_depth = 1)`],
    ['every key of every line (json_keys over read_ndjson_objects)', `SELECT DISTINCT unnest(json_keys(json)) FROM read_ndjson_objects(${literal(name)})`],
    ['fixed, its nested columns as JSON, into a table', create(`SELECT * FROM read_json(${BASE}, ${fixed((t) => (nested(t) ? 'JSON' : t))})`)],
    ['fixed, its integer columns as JSON and guarded, into a table', create(`SELECT ${guarded} FROM read_json(${BASE}, ${fixed((t) => (integer(t) ? 'JSON' : t))})`)],
    ['fixed, every column as JSON, into a table', create(`SELECT * FROM read_json(${BASE}, ${fixed(() => 'JSON')})`)],
  ];
  const ways: Ways['ways'] = [];
  for (const [label, sql] of cases) {
    const way: Ways['ways'][number] = { label, ms: [], error: null };
    ways.push(way);
    for (let run = 0; run < runs && !way.error; run++) {
      const start = performance.now();
      await query(sql).then(
        () => void way.ms.push(performance.now() - start),
        (error: unknown) => void (way.error = (error instanceof Error ? error.message : String(error)).split('\n')[0]!),
      );
    }
  }
  const rows = Number(await read(`SELECT count(*) FROM read_ndjson_objects(${literal(name)})`));
  await query('DROP SCHEMA IF EXISTS tycho_csv.limits CASCADE').catch(() => {});
  return { bytes: end - from, rows, columns: columns.map(([name, type]) => `${name} ${type}`).join(', '), ways };
}

const mib = (bytes: number) => `${(bytes / MIB).toFixed(0)} MiB`;
const seconds = (ms: number) => (ms < 1000 ? `${ms.toFixed(0)} ms` : `${(ms / 1000).toFixed(1)} s`);
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;
const quantile = (values: number[], q: number) => [...values].sort((a, b) => a - b)[Math.min(values.length - 1, Math.floor(values.length * q))]!;
const shorten = (text: string, most: number) => (text.length > most ? `${text.slice(0, most)}… (${text.length} characters)` : text);

await ensureExtension();
const proxy = await startProxy(upstream, PORT);
console.log(`the page: ${proxy.url.href} (${upstream.href} and the JSON extension); results: ${out}`);
try {
  for (const name of browsers) {
    const browser = await BROWSERS[name]!.launch();
    console.log(`\n${name} ${browser.version()}`);
    for (const fileName of files) {
      const path = join(DATA, 'drop', fileName);
      if (!existsSync(path)) throw new Error(`${path} isn't there: run \`just tycho jsonl-files\` first`);
      const entry = manifest[`drop/${fileName}`];
      const bytes = entry?.bytes ?? 0;
      const csv = fileName.endsWith('.csv');
      if (passes.includes('load')) {
        const { context, page } = await fresh(browser, proxy);
        try {
          await hand(page, path);
          const start = Number(await page.evaluate((sql) => (globalThis as CheckGlobal).__tychoBridge!.query(`SELECT error('m:' || (${sql})::VARCHAR || ':m')`, 980_999).then(() => '0', (error: unknown) => String((error as Error).message).match(/m:(\d+):m/)?.[1] ?? '0'), MEMORY_SQL));
          const loaded = await page.evaluate(loadInPage, { csv, memorySql: MEMORY_SQL, tablesSql: TABLES_BYTES, checkpoint, budget: BUDGET });
          record({ pass: 'load', browser: name, file: fileName, bytes, start, ...loaded });
          const work = loaded.chunks.map((chunk) => chunk.cut + chunk.register + chunk.create + chunk.checkpoint);
          const read = loaded.stopped ?? bytes;
          const later = loaded.chunks.slice(1);
          const full = later.filter((chunk) => chunk.bytes > 7 * MIB);
          const rate = (chunks: Chunk[]) => (chunks.length ? chunks.reduce((sum, c) => sum + c.bytes, 0) / MIB / (chunks.reduce((sum, c) => sum + c.create, 0) / 1000) : NaN);
          console.log(`  ${fileName} (${(bytes / 1e6).toFixed(0)} MB, ${(entry?.rows ?? 0).toLocaleString('en-US')} rows)${loaded.error ? `\n    STOPPED at ${loaded.error.split('\n').slice(0, 3).join(' | ').slice(0, 500)}` : ''}`);
          console.log(`    first rows ${seconds(loaded.firstRows)} (the sniff and the first table ${seconds(loaded.chunks[0]?.create ?? NaN)}, the sniff ${seconds(loaded.sniff)}); the last ${seconds(loaded.total)}; ${loaded.chunks.length} chunks, ${loaded.rows.toLocaleString('en-US')} rows${entry?.rows && loaded.rows !== entry.rows ? ` (THE FILE HAS ${entry.rows.toLocaleString('en-US')})` : ''}`);
          console.log(`    a chunk: p50 ${seconds(quantile(work, 0.5))}, p95 ${seconds(quantile(work, 0.95))}, the longest ${seconds(Math.max(...work))} (chunk ${work.indexOf(Math.max(...work))}, DuckDB at ${mib(loaded.chunks[Math.max(0, work.indexOf(Math.max(...work)) - 1)]?.memory ?? 0)}); of 8 MiB (${full.length}): p50 ${full.length ? seconds(quantile(full.map((c) => c.create), 0.5)) : 'none'}; ${rate(later).toFixed(0)} MiB/s in DuckDB; its end found in ${seconds(loaded.chunks.reduce((sum, c) => sum + c.cut, 0))} over the file, registered in ${seconds(loaded.chunks.reduce((sum, c) => sum + c.register, 0))}`);
          console.log(`    DuckDB holds ${mib(loaded.memory)} at the end (${mib(start)} before), ${mib(loaded.peak)} at its highest: ${((loaded.memory - start) / read).toFixed(2)} of the bytes read; its tables ${mib(loaded.tables)}; ${mib(loaded.dropped)} once dropped${loaded.heap === null ? '' : `; the page's heap ${mib(loaded.heap)}`}`);
          if (loaded.stopped !== null) console.log(`    STOPPED AT THE BUDGET (${mib(BUDGET)}) after ${(loaded.stopped / 1e9).toFixed(2)} GB of the file, ${seconds(loaded.total)} in`);
          if (checkpoint) console.log(`    a CHECKPOINT every ${checkpoint} chunk${checkpoint === 1 ? '' : 's'}: ${seconds(loaded.chunks.reduce((sum, c) => sum + c.checkpoint, 0))} in all, the longest ${seconds(Math.max(...loaded.chunks.map((c) => c.checkpoint)))}`);
          console.log(`    columns: ${shorten(loaded.columns, 500)}${loaded.widened.length ? `; widened to text: ${loaded.widened.join(', ')}` : ''}`);
        } finally {
          await context.close();
        }
      }
      if (passes.includes('keys') && !csv) {
        const { context, page } = await fresh(browser, proxy);
        try {
          await hand(page, path);
          const keys = await page.evaluate(keysInPage, { memorySql: MEMORY_SQL });
          record({ pass: 'keys', browser: name, file: fileName, bytes, ...keys });
          console.log(`  ${fileName}, read whole for its keys before any chunk:`);
          for (const way of keys.ways) console.log(`    ${seconds(way.ms).padStart(8)}  ${mib(way.memory).padStart(9)} held after  ${way.label}: ${shorten(way.answer, 400)}`);
        } finally {
          await context.close();
        }
      }
      if (passes.includes('ways') && !csv && /-100m\./.test(fileName)) {
        const { context, page } = await fresh(browser, proxy);
        try {
          await hand(page, path);
          const tried = await page.evaluate(waysInPage, { runs, chunkBytes: chunkMib * MIB });
          record({ pass: 'ways', browser: name, file: fileName, ...tried });
          console.log(`  ${fileName}, one chunk of ${(tried.bytes / MIB).toFixed(1)} MiB (${tried.rows.toLocaleString('en-US')} lines) read each way, the median of ${runs}:`);
          for (const way of tried.ways) console.log(`    ${(way.error ? 'ERROR' : seconds(median(way.ms))).padStart(8)}  ${way.label}${way.error ? `: ${way.error.slice(0, 200)}` : ` (${Math.min(...way.ms).toFixed(0)}–${Math.max(...way.ms).toFixed(0)})`}`);
        } finally {
          await context.close();
        }
      }
    }
    await browser.close();
  }
} finally {
  proxy.close();
}
