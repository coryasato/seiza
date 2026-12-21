// How DuckDB-Wasm reads JSON Lines, tried below the app: whether the locked
// engine has a JSON reader at all, what its extension costs to fetch and
// load before the lock, what reading the lines without it costs, and what
// `read_json` answers of each case a file can hold, read as Tycho would read
// a chunk (the first chunk sniffed, then every chunk with the columns
// fixed). The measurement the JSONL reading is decided from (the notes,
// `docs/research/tycho-jsonl.md` at the repo root). By hand, on the release build, through
// `?bench`'s bridge, in Chromium, Firefox, and WebKit. It judges nothing: it
// prints each answer, and the verdict is read from them.
//
// Written before the build loaded the JSON extension (Tycho's own lockdown
// step, `crate/src/engine.rs`): `json-extension.ts` puts the extension in
// place without touching the app (a proxy of the script's own serves it, an
// init script loads it before the lock), so a build from before reads as it
// did. On a build with the step, the engine "as it stands" and the `engine`
// pass have JSON already (what they found without it is the notes', at
// `6f85dba9`), the bench's own `LOAD` answers at once, and the extension
// missing fails the lock.
//
// Its passes (`--only`, all by default):
// - `engine`: the engine as it stands, no extension loaded: `read_json`,
//   the JSON functions, a cast to `JSON`, `LOAD json` after the lock, and
//   what DuckDB writes a nested value as with no extension.
// - `load`: fresh contexts, a cold cache each, `--runs` of each: the engine
//   locked with no extension loaded and with `LOAD json` before the lock
//   (its own time, what the proxy served for it, the lock's mark); the
//   `LOAD` sent twice; the extension missing (a 404); and the engine
//   stopped and started again from a locked page, the price of loading it
//   only for a JSONL file.
// - `without`: a chunk of flat JSONL written here (`--chunk-mib`, 8 by
//   default) read four ways, each timed `--runs` times: `read_json` with
//   its columns fixed; the sniff alone, at the default sample and whole;
//   each line as one text column by `read_csv`; and the lines parsed in the
//   page and written as a CSV for `read_csv` (a stand-in for a parser of
//   Tycho's own: the page's `JSON.parse`, not `serde_json` in wasm).
// - `cases`: each test file in `data/fixtures-src/jsonl/` (written by hand,
//   a few lines each, one case a file) and each case that is about bytes or
//   size, written here (line ends, byte-order marks, encodings, a 20 MB
//   line, long and many keys, the sample's edge, 768 floats): what the
//   sniff answers (`DESCRIBE` of the read), the rows, the rows read again
//   with the columns fixed, a later chunk read with them, and each option
//   tried over it.
//
// Each line is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/jsonl-read.ts [url] [--only engine,load,without,cases]
//        [--browsers chromium,firefox,webkit] [--case <regex>] [--runs n]
//        [--chunk-mib n] [--port n] [--out file]
// `url` is the release build's (`just tycho preview`, the default).

import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, firefox, webkit, type Browser, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { EXT_DIR, JSON_EXTENSION, PINS, ensureExtension, loadBeforeLock, startProxy, type Bridge, type CheckGlobal, type Proxy } from './json-extension.ts';

const upstream = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const CASES_DIR = join(DATA, 'fixtures-src/jsonl');
const RAW = join(import.meta.dirname, 'results/raw');
const TIMEOUT = 120_000;
const MIB = 1 << 20;
const PORT = Number(flag('port') ?? 4391);
const runs = Number(flag('runs') ?? 5);
const chunkMib = Number(flag('chunk-mib') ?? 8);
const passes = list('only') ?? ['engine', 'load', 'without', 'cases'];
const only = flag('case') ? new RegExp(flag('case')!) : null;
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
const browsers = list('browsers') ?? ['chromium', 'firefox', 'webkit'];
const out = flag('out') ?? join(RAW, `jsonl-read-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);

let nextId = 960_000;
interface Sent {
  ms: number;
  error: string | null;
}
const send = (page: Page, sql: string): Promise<Sent> =>
  page.evaluate(
    ([sql, id]) => {
      const start = performance.now();
      return (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => ({ ms: performance.now() - start, error: null }),
        (error: unknown) => ({ ms: performance.now() - start, error: error instanceof Error ? error.message : String(error) }),
      );
    },
    [sql, nextId++] as const,
  );
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow); else the query's own error. */
async function read(page: Page, sql: string): Promise<{ value: string } | { error: string }> {
  const { error } = await send(page, `SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`);
  const value = error?.match(/read-value:([\s\S]*?):read-end/)?.[1];
  return value === undefined ? { error: error ?? 'it answered' } : { value };
}
/** DuckDB's error, its hints and blank lines dropped. */
const errorLines = (error: string) =>
  error
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line && !/^(Please try installing|INSTALL |LOAD |Alternatively|SET auto)/.test(line))
    .slice(0, 6)
    .map((line) => (line.length > 400 ? `${line.slice(0, 400)}… (${line.length} characters)` : line));
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;
const spread = (values: number[]) => `${median(values).toFixed(0)} ms (of ${values.length}: ${Math.min(...values).toFixed(0)}–${Math.max(...values).toFixed(0)})`;

/** A fresh context on the page, the bench's `LOAD json` in place if
 *  `load`, waited on until the engine is locked; or, with `settled`, until
 *  it is locked or has failed (the extension missing fails the lock on a
 *  build whose own lockdown loads it). */
async function fresh(browser: Browser, proxy: Proxy, load: boolean, settled = false): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  if (load) await context.addInitScript(loadBeforeLock);
  const page = await context.newPage();
  const url = new URL(proxy.url);
  url.searchParams.set('bench', '');
  await page.goto(url.href);
  if (settled) {
    await page.waitForFunction(
      () => performance.getEntriesByName('tycho:engine-locked').length > 0 || (globalThis as { __tychoWorkbench?: { engine?: string } }).__tychoWorkbench?.engine === 'failed',
      null,
      { timeout: TIMEOUT },
    );
  } else {
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  }
  return { context, page };
}
const marks = (page: Page) =>
  page.evaluate(() => {
    const last = (name: string) => performance.getEntriesByName(name).at(-1)?.startTime ?? null;
    return { first: last('gpui:first-frame'), start: last('duckdb:engine-start'), ready: last('duckdb:engine-ready'), parquet: last('tycho:parquet-ready'), locked: last('tycho:engine-locked'), locks: performance.getEntriesByName('tycho:engine-locked').length };
  });

let fileNumber = 0;
/** Registers `bytes` under a name of its own inside the lockdown's directory. */
async function register(page: Page, bytes: Uint8Array, extension = 'jsonl'): Promise<string> {
  const name = `tycho/jsonl-${++fileNumber}.${extension}`;
  // In pieces: a 20 MB file as one array of numbers is past what a browser takes as an argument.
  const PIECE = 4 * MIB;
  await page.evaluate(() => void ((globalThis as { __parts?: Uint8Array[] }).__parts = []));
  for (let at = 0; at < bytes.length || at === 0; at += PIECE) {
    const piece = Buffer.from(bytes.subarray(at, at + PIECE)).toString('base64');
    await page.evaluate((piece) => {
      const binary = atob(piece);
      const part = new Uint8Array(binary.length);
      for (let i = 0; i < binary.length; i++) part[i] = binary.charCodeAt(i);
      (globalThis as unknown as { __parts: Uint8Array[] }).__parts.push(part);
    }, piece);
    if (bytes.length === 0) break;
  }
  await page.evaluate((name) => {
    const g = globalThis as unknown as CheckGlobal & { __parts: Uint8Array[]; __files?: Record<string, File> };
    const file = new File(g.__parts as BlobPart[], name.split('/').at(-1)!);
    (g.__files ??= {})[name] = file;
    g.__parts = [];
    return g.__tychoBridge!.registerFile(name, file);
  }, name);
  return name;
}

// ───────────────────────── engine ─────────────────────────

const PROBES: [string, string][] = [
  ['DuckDB', 'SELECT version()'],
  ['the extensions loaded', "SELECT string_agg(extension_name || ' (' || install_mode || ')', ', ') FROM duckdb_extensions() WHERE loaded"],
  ['read_json', "SELECT count(*) FROM read_json('tycho/jsonl-probe.jsonl')"],
  ['read_ndjson_objects', "SELECT count(*) FROM read_ndjson_objects('tycho/jsonl-probe.jsonl')"],
  ['json_extract', `SELECT json_extract('{"a":1}', '$.a')`],
  ['the ->> operator', `SELECT '{"a":1}'->>'a'`],
  ['to_json', 'SELECT to_json([1, 2, 3])'],
  ['a cast to JSON', "SELECT CAST({'a': [1, 2], 'b': 'x'} AS JSON)"],
  ['json_valid', `SELECT json_valid('{"a":1}')`],
  ["a nested value's own text (no extension asked)", "SELECT CAST({'source': 'support-queue', 'tags': ['a b', 'c,d'], 'n': NULL, 'when': DATE '2026-01-05'} AS VARCHAR)"],
  ['a JSON function count', "SELECT count(DISTINCT function_name) FROM duckdb_functions() WHERE function_name LIKE '%json%'"],
];
async function probes(page: Page, what: Record<string, unknown>): Promise<void> {
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoBridge!.registerFile('tycho/jsonl-probe.jsonl', new File(['{"a":1,"b":[1,2]}\n{"a":2,"b":[3]}\n'], 'probe.jsonl')));
  for (const [label, sql] of PROBES) {
    const answer = await read(page, sql);
    const text = 'error' in answer ? `ERROR ${errorLines(answer.error)[0]}` : answer.value;
    console.log(`    ${label.padEnd(46)} ${text}`);
    record({ ...what, label, sql, ...answer });
  }
  const load = await send(page, 'LOAD json');
  console.log(`    ${'LOAD json, sent now'.padEnd(46)} ${load.error ? `ERROR ${errorLines(load.error)[0]}` : `loaded in ${load.ms.toFixed(0)} ms`}`);
  record({ ...what, label: 'LOAD json after the lock', ...load });
}
async function engine(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  console.log(`\nengine (${name}): the locked engine as it stands`);
  const { context, page } = await fresh(browser, proxy, false);
  try {
    await probes(page, { pass: 'engine', browser: name, loaded: false });
  } finally {
    await context.close();
  }
}

// ───────────────────────── load ─────────────────────────

async function load(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  console.log(`\nload (${name}): ${runs} cold contexts of each`);
  const sizes = Object.keys(JSON_EXTENSION[PINS.duckdbVersion]!).map((platform) => `${platform} ${(readFileSync(join(EXT_DIR, PINS.duckdbVersion, platform, 'json.duckdb_extension.wasm')).length / 1024).toFixed(0)} KiB`);
  console.log(`  the extension as fetched: ${sizes.join(', ')}`);
  const without: number[] = [];
  const withLoad: number[] = [];
  const loads: number[] = [];
  const steps: number[] = [];
  for (let run = 0; run < runs; run++) {
    for (const loaded of [false, true]) {
      proxy.extensions.length = 0;
      const { context, page } = await fresh(browser, proxy, loaded);
      try {
        const at = await marks(page);
        const log = loaded ? await page.evaluate(() => (globalThis as CheckGlobal).__jsonLoad!) : [];
        const served = proxy.extensions.map((r) => `${r.method} ${r.path.split('/').slice(1).join('/')} ${r.status} ${(r.bytes / 1024).toFixed(0)} KiB`);
        const lock = at.locked! - at.parquet!;
        (loaded ? withLoad : without).push(at.locked! - at.start!);
        if (loaded && log[0]?.ms != null) loads.push(log[0].ms);
        if (loaded) steps.push(lock);
        console.log(`  run ${run + 1} ${loaded ? 'LOAD json before the lock' : 'as it stands            '}: engine start ${at.start!.toFixed(0)}, ready +${(at.ready! - at.start!).toFixed(0)}, Parquet +${(at.parquet! - at.ready!).toFixed(0)}, locked +${lock.toFixed(0)} (first frame at ${at.first!.toFixed(0)})${loaded ? `; LOAD json ${log[0]?.error ? `ERROR ${errorLines(log[0].error)[0]}` : `${log[0]?.ms?.toFixed(0)} ms`}` : ''}; served: ${served.join(' | ')}`);
        record({ pass: 'load', browser: name, run, loaded, marks: at, log, served: [...proxy.extensions] });
        if (loaded && run === 0) {
          console.log('  with it loaded, under the lock:');
          await probes(page, { pass: 'load', browser: name, loaded: true });
        }
      } finally {
        await context.close();
      }
    }
  }
  console.log(`  engine start to locked, as it stands: ${spread(without)}`);
  console.log(`  engine start to locked, LOAD json before the lock: ${spread(withLoad)}`);
  if (loads.length) console.log(`  LOAD json alone: ${spread(loads)}`);
  record({ pass: 'load', browser: name, label: 'summary', without, withLoad, loads });

  // The extension missing: rule 7's 404. On a build whose own lockdown
  // loads it, that step fails the lock first and the bench's never runs:
  // the engine's words are what's printed.
  proxy.json = 'missing';
  proxy.extensions.length = 0;
  {
    const { context, page } = await fresh(browser, proxy, true, true);
    try {
      const log = await page.evaluate(() => (globalThis as CheckGlobal).__jsonLoad!);
      const engine = await page.evaluate(() => {
        const w = (globalThis as { __tychoWorkbench?: { engine?: string; status?: string | null } }).__tychoWorkbench;
        return { state: w?.engine ?? null, status: w?.status ?? null, locked: performance.getEntriesByName('tycho:engine-locked').length > 0 };
      });
      const said = log[0] ? (log[0].error ? `the bench's LOAD json ERROR ${errorLines(log[0].error).join(' / ')}` : `the bench's LOAD json answered in ${log[0].ms?.toFixed(0)} ms`) : "the build's own LOAD json failed first";
      console.log(`  the extension a 404: ${said}; the engine ${engine.locked ? 'locked' : engine.state}${engine.status ? `: ${engine.status}` : ''}; served: ${proxy.extensions.filter((r) => /json/.test(r.path)).map((r) => `${r.method} ${r.status}`).join(', ')}`);
      record({ pass: 'load', browser: name, label: 'missing', log, engine, served: [...proxy.extensions] });
    } finally {
      proxy.json = 'served';
      await context.close();
    }
  }

  // The engine started again from a locked page: what loading the
  // extension only for a JSONL file would cost (the lock refuses `LOAD`, so
  // a new worker is the one way), the extension loaded before its lock.
  {
    const { context, page } = await fresh(browser, proxy, true);
    try {
      const again: number[] = [];
      for (let run = 0; run < Math.min(runs, 3); run++) {
        const before = await marks(page);
        await page.waitForFunction(() => typeof (globalThis as CheckGlobal).__tychoStopEngine === 'function', null, { timeout: TIMEOUT });
        const start = await page.evaluate(() => {
          (globalThis as CheckGlobal).__tychoStopEngine!();
          return performance.now();
        });
        const retry = page.locator('footer [data-action=retry]');
        await retry.waitFor({ state: 'visible', timeout: TIMEOUT });
        const shown = await page.evaluate(() => performance.now());
        await retry.click();
        await page.waitForFunction((locks) => performance.getEntriesByName('tycho:engine-locked').length > locks, before.locks, { timeout: TIMEOUT });
        const after = await marks(page);
        const log = await page.evaluate(() => (globalThis as CheckGlobal).__jsonLoad!);
        again.push(after.locked! - shown);
        console.log(`  stopped and started again ${run + 1}: Retry shown ${(shown - start).toFixed(0)} ms after the stop, locked ${(after.locked! - shown).toFixed(0)} ms after it was shown (the press included); LOAD json ${log.at(-1)?.ms?.toFixed(0) ?? log.at(-1)?.error} ms`);
      }
      record({ pass: 'load', browser: name, label: 'restart', again });
      const twice = await send(page, 'LOAD json');
      console.log(`  LOAD json sent again under the lock: ${twice.error ? `ERROR ${errorLines(twice.error)[0]}` : `answered in ${twice.ms.toFixed(0)} ms`}`);
    } finally {
      await context.close();
    }
  }
  // `LOAD json` twice before the lock (a Retry runs a failed step's `before` again).
  {
    const context = await browser.newContext();
    await context.addInitScript(loadBeforeLock);
    await context.addInitScript(() => {
      const g = globalThis as unknown as { __twice?: string };
      let seen: Bridge | undefined;
      const inner = Object.getOwnPropertyDescriptor(globalThis, '__tychoBridge')!;
      Object.defineProperty(globalThis, '__tychoBridge', {
        configurable: true,
        get: () => seen,
        set(given: Bridge) {
          inner.set!.call(globalThis, given);
          const wrapped = given.query;
          const raw = wrapped;
          given.query = (...args) => {
            if (!/^ATTACH IF NOT EXISTS ':memory:' AS tycho_view/.test(args[0])) return wrapped.apply(given, args);
            const start = performance.now();
            return raw
              .call(given, 'LOAD json', 898_000)
              .then(
                () => void (g.__twice = `answered in ${(performance.now() - start).toFixed(0)} ms`),
                (error: unknown) => void (g.__twice = `ERROR ${String(error)}`),
              )
              .then(() => wrapped.apply(given, args));
          };
          seen = given;
        },
      });
    });
    const page = await context.newPage();
    const url = new URL(proxy.url);
    url.searchParams.set('bench', '');
    proxy.extensions.length = 0;
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
    console.log(`  LOAD json a second time before the lock: ${await page.evaluate(() => (globalThis as unknown as { __twice?: string }).__twice)}; the extension served ${proxy.extensions.filter((r) => /json/.test(r.path)).length} time(s)`);
    await context.close();
  }
}

// ───────────────────────── without ─────────────────────────

/** A chunk of flat JSON Lines, the same bytes each run: twelve keys of the
 *  kinds a log holds. */
function flatChunk(bytes: number): Uint8Array {
  const lines: string[] = [];
  let size = 0;
  let seed = 42;
  const next = () => (seed = (seed * 1_103_515_245 + 12_345) & 0x7fffffff);
  const words = ['alpha', 'bravo', 'charlie', 'delta', 'echo', 'foxtrot', 'golf', 'hotel'];
  for (let id = 0; size < bytes; id++) {
    const line = JSON.stringify({
      id,
      run: `run-${next() % 40}`,
      model: words[next() % 8],
      split: next() % 3 === 0 ? 'test' : 'train',
      score: (next() % 100_000) / 100_000,
      tokens: next() % 4096,
      correct: next() % 2 === 0,
      latency_ms: (next() % 900_000) / 1000,
      label: words[next() % 8],
      at: `2026-0${1 + (next() % 9)}-1${next() % 9} 0${next() % 9}:${10 + (next() % 49)}:${10 + (next() % 49)}`,
      prompt: `${words[next() % 8]} "${words[next() % 8]}", ${words[next() % 8]} ${words[next() % 8]}`,
      note: next() % 5 === 0 ? null : words[next() % 8],
    });
    lines.push(line);
    size += line.length + 1;
  }
  return new TextEncoder().encode(`${lines.join('\n')}\n`);
}
const FLAT_COLUMNS = "{'id': 'BIGINT', 'run': 'VARCHAR', 'model': 'VARCHAR', 'split': 'VARCHAR', 'score': 'DOUBLE', 'tokens': 'BIGINT', 'correct': 'BOOLEAN', 'latency_ms': 'DOUBLE', 'label': 'VARCHAR', 'at': 'TIMESTAMP', 'prompt': 'VARCHAR', 'note': 'VARCHAR'}";
/** `read_csv`'s options for a file read as one text column a line: a
 *  delimiter no JSON line can hold raw (U+0001), no quote, no escape. */
const LINES = `auto_detect = false, header = false, delim = '\u0001', quote = '', escape = '', new_line = '\\n', columns = {'line': 'VARCHAR'}`;

async function without(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  const bytes = flatChunk(chunkMib * MIB);
  console.log(`\nwithout (${name}): a chunk of ${(bytes.length / MIB).toFixed(2)} MiB, ${runs} runs of each`);
  const { context, page } = await fresh(browser, proxy, true);
  try {
    const file = await register(page, bytes);
    const rows = await read(page, `SELECT count(*) FROM read_json(${literal(file)}, format = 'newline_delimited', columns = ${FLAT_COLUMNS})`);
    console.log(`  its rows: ${'value' in rows ? rows.value : `ERROR ${errorLines(rows.error)[0]}`}`);
    const time = async (label: string, sql: string, after?: string) => {
      const ms: number[] = [];
      for (let n = 0; n < runs; n++) {
        const answer = await send(page, sql);
        if (answer.error) {
          console.log(`  ${label}: ERROR ${errorLines(answer.error).join(' / ')}`);
          record({ pass: 'without', browser: name, label, error: answer.error });
          return;
        }
        ms.push(answer.ms);
        if (after) await send(page, after);
      }
      console.log(`  ${spread(ms).padEnd(34)} ${label}`);
      record({ pass: 'without', browser: name, label, ms, sql: sql.slice(0, 400) });
    };
    const scratch = 'tycho_csv.f9200';
    await send(page, `CREATE SCHEMA IF NOT EXISTS ${scratch}`);
    const drop = `DROP TABLE IF EXISTS ${scratch}.c0`;
    await time("read_json's sniff, its default sample (DESCRIBE)", `DESCRIBE SELECT * FROM read_json(${literal(file)}, format = 'newline_delimited')`);
    await time("read_json's sniff, the whole chunk (sample_size = -1)", `DESCRIBE SELECT * FROM read_json(${literal(file)}, format = 'newline_delimited', sample_size = -1)`);
    await time('read_json, columns fixed, into a table', `CREATE TABLE ${scratch}.c0 AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_json(${literal(file)}, format = 'newline_delimited', columns = ${FLAT_COLUMNS})`, drop);
    await time('read_json, sniffed as it reads, into a table', `CREATE TABLE ${scratch}.c0 AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_json(${literal(file)}, format = 'newline_delimited')`, drop);
    await time('read_csv, each line one text column, into a table', `CREATE TABLE ${scratch}.c0 AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_csv(${literal(file)}, ${LINES})`, drop);
    await time('the lines counted alone (read_csv, one text column)', `SELECT count(*) FROM read_csv(${literal(file)}, ${LINES})`);
    await time('the lines as text, then taken apart by the extension (json_transform)', `CREATE TABLE ${scratch}.c0 AS SELECT unnest(json_transform(line, ${literal(JSON.stringify(Object.fromEntries([...FLAT_COLUMNS.matchAll(/'(\w+)': '(\w+)'/g)].map((pair) => [pair[1], pair[2]]))))})) FROM read_csv(${literal(file)}, ${LINES})`, drop);
    // A parser of Tycho's own, stood in for by the page's: the lines parsed,
    // written as a CSV, registered, and read by `read_csv` with its columns fixed.
    const parsed: { parse: number; write: number; register: number; bytes: number }[] = [];
    const creates: number[] = [];
    for (let n = 0; n < runs; n++) {
      const step = await page.evaluate(async (file) => {
        const g = globalThis as unknown as CheckGlobal & { __files: Record<string, File> };
        const text = new TextDecoder().decode(await g.__files[file]!.arrayBuffer());
        let start = performance.now();
        const rows = text.split('\n').filter(Boolean).map((line) => JSON.parse(line) as Record<string, unknown>);
        const parse = performance.now() - start;
        start = performance.now();
        const keys = Object.keys(rows[0]!);
        const cell = (value: unknown) => (value === null || value === undefined ? '' : typeof value === 'string' ? `"${value.replaceAll('"', '""')}"` : String(value));
        const csv = rows.map((row) => keys.map((key) => cell(row[key])).join(',')).join('\n');
        const write = performance.now() - start;
        start = performance.now();
        const written = new File([csv], 'parsed.csv');
        await g.__tychoBridge!.registerFile('tycho/jsonl-parsed.csv', written);
        return { parse, write, register: performance.now() - start, bytes: written.size };
      }, file);
      parsed.push(step);
      const answer = await send(page, `CREATE TABLE ${scratch}.c0 AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_csv('tycho/jsonl-parsed.csv', auto_detect = false, header = false, delim = ',', quote = '"', escape = '"', new_line = '\\n', columns = ${FLAT_COLUMNS})`);
      if (answer.error) console.log(`  the written CSV: ERROR ${errorLines(answer.error).join(' / ')}`);
      creates.push(answer.ms);
      await send(page, drop);
    }
    console.log(`  parsed in the page: JSON.parse ${spread(parsed.map((p) => p.parse))}, written as CSV ${spread(parsed.map((p) => p.write))} (${(parsed[0]!.bytes / MIB).toFixed(2)} MiB), read_csv into a table ${spread(creates)}`);
    record({ pass: 'without', browser: name, label: 'parsed in the page', parsed, creates });
    await send(page, `DROP SCHEMA IF EXISTS ${scratch} CASCADE`);
  } finally {
    await context.close();
  }
}

// ───────────────────────── cases ─────────────────────────

const text = (value: string) => new TextEncoder().encode(value);
const utf16 = (value: string, big: boolean) => {
  const bytes: number[] = big ? [0xfe, 0xff] : [0xff, 0xfe];
  for (const char of value) {
    const code = char.charCodeAt(0);
    bytes.push(...(big ? [code >> 8, code & 255] : [code & 255, code >> 8]));
  }
  return Uint8Array.from(bytes);
};
interface Try {
  label: string;
  /** `read_json` options after the format. */
  options: string;
}
interface Case {
  name: string;
  /** A file in `fixtures-src/jsonl/`, or bytes written here. */
  bytes?: () => Uint8Array;
  later?: { name: string; bytes?: () => Uint8Array }[];
  tries?: Try[];
  /** The file's rows are counted, not shown (a large file). */
  counted?: true;
  /** Each row's text is cut at this many characters (600 by default). */
  cut?: number;
  /** More to read of the file: SQL over `{file}` and `{columns}` (the fixed read's options). */
  also?: [string, string][];
}
const lines = (count: number, line: (index: number) => unknown) => text(`${Array.from({ length: count }, (_, i) => JSON.stringify(line(i))).join('\n')}\n`);
const embedding = (seed: number) => Array.from({ length: 768 }, (_, i) => Math.round(Math.sin(seed * 131 + i) * 1e7) / 1e7);
const CASES: Case[] = [
  // The sniff.
  {
    name: 'sniff.jsonl',
    tries: [
      { label: 'text that reads as integers taken as integers', options: 'convert_strings_to_integers = true' },
      { label: "timestampformat = '%Y-%m-%dT%H:%M:%S'", options: "timestampformat = '%Y-%m-%dT%H:%M:%S'" },
      { label: "timestampformat = '%Y-%m-%dT%H:%M:%SZ'", options: "timestampformat = '%Y-%m-%dT%H:%M:%SZ'" },
      { label: "timestampformat = '%Y-%m-%dT%H:%M:%S%z'", options: "timestampformat = '%Y-%m-%dT%H:%M:%S%z'" },
    ],
    also: [['at_t, at_z, and at_offset cast after the read', "SELECT string_agg(concat_ws(' | ', TRY_CAST(at_t AS TIMESTAMP), TRY_CAST(at_z AS TIMESTAMP), TRY_CAST(at_z AS TIMESTAMPTZ), TRY_CAST(at_offset AS TIMESTAMPTZ)), chr(10)) FROM read_json({file}, format = 'newline_delimited')"]],
  },
  // Integers past 64 bits: the sniff's type against what the read can hold.
  {
    name: 'sniff-big.jsonl',
    also: [
      ['each column read alone, sniffed', "SELECT concat_ws(' | ', (SELECT 'u64 ' || string_agg(u64::VARCHAR, ',') FROM read_json({file}, format = 'newline_delimited', columns = {'u64': 'UBIGINT'})), (SELECT 'past_i64 as HUGEINT ' || string_agg(past_i64::VARCHAR, ',') FROM read_json({file}, format = 'newline_delimited', columns = {'past_i64': 'HUGEINT'})), (SELECT 'huge as DOUBLE ' || string_agg(huge::VARCHAR, ',') FROM read_json({file}, format = 'newline_delimited', columns = {'huge': 'DOUBLE'})), (SELECT 'huge as HUGEINT ' || string_agg(huge::VARCHAR, ',') FROM read_json({file}, format = 'newline_delimited', columns = {'huge': 'HUGEINT'})), (SELECT 'huge as VARCHAR ' || string_agg(huge::VARCHAR, ',') FROM read_json({file}, format = 'newline_delimited', columns = {'huge': 'VARCHAR'})))"],
      ['with errors ignored', "SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM read_json({file}, format = 'newline_delimited', ignore_errors = true) t"],
    ],
  },
  {
    name: "the sample's edge: 100,000 lines, `n` text from line 20,481, `m` text from line 60,001, `late` from line 80,001",
    bytes: () => lines(100_000, (i) => ({ id: i, n: i < 20_480 ? i : `text ${i}`, m: i < 60_000 ? i : `text ${i}`, ...(i >= 80_000 ? { late: i } : {}) })),
    counted: true,
    tries: [
      { label: 'the whole file sampled', options: 'sample_size = -1' },
      { label: 'a sample of 1,000 lines', options: 'sample_size = 1000' },
    ],
    also: [['typeof(n) and the rows that hold `late`', "SELECT string_agg(DISTINCT typeof(n), ', ') || '; late in ' || count(late) FROM read_json({file}, format = 'newline_delimited', sample_size = -1)"]],
  },
  // The sample counts down only while the lines sampled hold a text key: a
  // file of numbers alone is sampled past `sample_size`, a vector of 2,048
  // lines at a time, until text appears.
  {
    name: "the sample's edge, numbers alone: 3,000 lines, `n` text from line 2,049",
    bytes: () => lines(3000, (i) => ({ id: i, n: i < 2048 ? i : `text ${i}` })),
    counted: true,
    tries: [{ label: 'a sample of 10 lines', options: 'sample_size = 10' }],
  },
  {
    name: "the sample's edge, a text key beside them: 3,000 lines, `n` text from line 2,049",
    bytes: () => lines(3000, (i) => ({ id: i, word: 'x', n: i < 2048 ? i : `text ${i}` })),
    counted: true,
    tries: [{ label: 'a sample of 10 lines', options: 'sample_size = 10' }, { label: 'the whole file sampled', options: 'sample_size = -1' }],
  },
  {
    name: "the sample's edge, in bytes: 400,000 lines (about 40 MB), `n` text from line 300,001, `late` from line 350,001",
    bytes: () => lines(400_000, (i) => ({ id: i, pad: 'x'.repeat(64), n: i < 300_000 ? i : `text ${i}`, ...(i >= 350_000 ? { late: i } : {}) })),
    counted: true,
    tries: [
      { label: 'the whole file sampled', options: 'sample_size = -1' },
      { label: 'a sample of 1,000 lines', options: 'sample_size = 1000' },
    ],
  },
  // Keys that come and go.
  { name: 'keys.jsonl', later: [{ name: 'keys-later.jsonl' }], tries: [{ label: 'the later chunk beside it, by name (two files, union_by_name)', options: 'union_by_name = true' }] },
  {
    name: 'type-changes.jsonl',
    later: [{ name: 'type-changes-later.jsonl' }, { name: 'type-changes-later-float.jsonl' }, { name: 'type-changes-later-object.jsonl' }, { name: 'type-changes-later-big.jsonl' }],
    also: [['a later chunk with errors ignored', "SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM read_json({later}, format = 'newline_delimited', ignore_errors = true, {columns}) t"]],
  },
  // Names.
  {
    name: 'names-case.jsonl',
    also: [
      ["read with the file's own keys as the columns", "SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM read_json({file}, format = 'newline_delimited', columns = {'Name': 'VARCHAR', 'name': 'VARCHAR', 'NAME': 'VARCHAR', 'x': 'BIGINT'}) t"],
      ['read with one column, named in lower case', "SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM read_json({file}, format = 'newline_delimited', columns = {'name': 'VARCHAR'}) t"],
      ['read with one column, named in upper case', "SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM read_json({file}, format = 'newline_delimited', columns = {'NAME': 'VARCHAR'}) t"],
      ['each line whole as JSON, then each key by its exact name', "SELECT string_agg(concat_ws(' | ', json->>'Name', json->>'name', json->>'NAME'), chr(10)) FROM read_json({file}, format = 'newline_delimited', records = false, columns = {'json': 'JSON'})"],
    ],
  },
  { name: 'names-repeated.jsonl' },
  {
    name: 'names-empty.jsonl',
    also: [["read with the empty key as a column's name", "SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM read_json({file}, format = 'newline_delimited', columns = {'': 'BIGINT', 'b': 'BIGINT'}) t"]],
  },
  { name: 'names-reserved.jsonl', also: [['into a table, numbered as a CSV chunk is, then its rowid', 'CREATE-NUMBERED']] },
  { name: 'names-nul.jsonl', also: [["each column's name as bytes", "SELECT string_agg(hex(column_name), ', ') FROM (DESCRIBE SELECT * FROM read_json({file}, format = 'newline_delimited'))"], ['the second value as bytes', "SELECT string_agg(hex(x), ', ') FROM read_json({file}, format = 'newline_delimited')"]] },
  { name: 'a key of 1,000 characters', bytes: () => lines(2, (i) => ({ ['k'.repeat(1000)]: i, x: 1 })), cut: 120 },
  {
    name: '2,000 distinct keys, every line holding all of them',
    bytes: () => lines(3, (i) => Object.fromEntries(Array.from({ length: 2000 }, (_, k) => [`k${String(k).padStart(4, '0')}`, i + k]))),
    counted: true,
    tries: [
      { label: 'records = true', options: 'records = true' },
      { label: 'no map inferred', options: 'map_inference_threshold = -1' },
      { label: 'records = true and no map inferred (the options proposed)', options: 'records = true, map_inference_threshold = -1' },
    ],
  },
  { name: '250 distinct keys of one type, every line holding all of them', bytes: () => lines(3, (i) => Object.fromEntries(Array.from({ length: 250 }, (_, k) => [`k${String(k).padStart(4, '0')}`, i + k]))), counted: true, tries: [{ label: 'no map inferred', options: 'map_inference_threshold = -1' }] },
  { name: '150 distinct keys of one type, every line holding all of them', bytes: () => lines(3, (i) => Object.fromEntries(Array.from({ length: 150 }, (_, k) => [`k${String(k).padStart(4, '0')}`, i + k]))), counted: true },
  {
    name: '2,000 distinct keys, one a line (2,000 lines)',
    bytes: () => lines(2000, (i) => ({ id: i, [`k${String(i).padStart(4, '0')}`]: i })),
    counted: true,
    tries: [
      { label: 'every key kept whatever its share of lines', options: 'field_appearance_threshold = 0' },
      { label: 'no map inferred', options: 'map_inference_threshold = -1' },
    ],
  },
  {
    name: '40 distinct keys, one a line (40 lines), and an id',
    bytes: () => lines(40, (i) => ({ id: i, [`k${String(i).padStart(2, '0')}`]: i })),
    counted: true,
    tries: [{ label: 'no map inferred', options: 'map_inference_threshold = -1' }, { label: 'records = true and no map inferred (the options proposed)', options: 'records = true, map_inference_threshold = -1' }],
  },
  // Lines.
  { name: 'lines-blank.jsonl' },
  { name: 'a last line with no line end', bytes: () => text('{"a":1}\n{"a":2}') },
  { name: 'lines ended \\r\\n', bytes: () => text('{"a":1,"b":"x"}\r\n{"a":2,"b":"y"}\r\n'), also: [['b as bytes', "SELECT string_agg(hex(b), ', ') FROM read_json({file}, format = 'newline_delimited')"]] },
  { name: 'lines ended \\r alone', bytes: () => text('{"a":1}\r{"a":2}\r') },
  { name: 'a UTF-8 byte-order mark', bytes: () => Uint8Array.from([0xef, 0xbb, 0xbf, ...text('{"a":1,"b":"é"}\n{"a":2,"b":"ü"}\n')]), also: [["the first column's name as bytes", "SELECT hex(column_name) FROM (DESCRIBE SELECT * FROM read_json({file}, format = 'newline_delimited')) LIMIT 1"]] },
  { name: 'UTF-16 LE with its mark', bytes: () => utf16('{"a":1,"b":"é"}\n{"a":2,"b":"ü"}\n', false) },
  { name: 'UTF-16 BE with its mark', bytes: () => utf16('{"a":1,"b":"é"}\n{"a":2,"b":"ü"}\n', true) },
  { name: 'Latin-1 (é as the byte 0xe9) in a value', bytes: () => Uint8Array.from([...'{"a":1,"b":"Ren\u00e9"}\n{"a":2,"b":"Ana"}\n'].map((char) => char.charCodeAt(0))), also: [['b as bytes', "SELECT string_agg(hex(b), ', ') FROM read_json({file}, format = 'newline_delimited')"]] },
  { name: 'lines-not-json.jsonl', tries: [{ label: 'errors ignored', options: 'ignore_errors = true' }] },
  { name: 'lines-not-objects.jsonl', tries: [{ label: 'errors ignored', options: 'ignore_errors = true' }, { label: 'records = false (each line one value)', options: 'records = false' }, { label: 'records = true', options: 'records = true' }] },
  { name: 'lines-lists-only.jsonl', tries: [{ label: 'records = true', options: 'records = true' }] },
  { name: 'lines-two-objects.jsonl' },
  {
    name: 'a line of 20 MB, then a short one',
    bytes: () => text(`{"id":1,"text":"${'a'.repeat(20 * MIB)}"}\n{"id":2,"text":"b"}\n`),
    cut: 80,
    tries: [
      { label: 'maximum_object_size = 32 MiB', options: `maximum_object_size = ${32 * MIB}` },
      { label: 'maximum_object_size = 1 GiB', options: `maximum_object_size = ${1024 * MIB}` },
    ],
  },
  {
    name: 'a line of 64 MB, then a short one',
    bytes: () => text(`{"id":1,"text":"${'a'.repeat(64 * MIB)}"}\n{"id":2,"text":"b"}\n`),
    cut: 80,
    tries: [{ label: 'maximum_object_size = 128 MiB', options: `maximum_object_size = ${128 * MIB}` }],
  },
  { name: 'a line of 15 MB (under the default limit on one object)', bytes: () => text(`{"id":1,"text":"${'a'.repeat(15 * MIB)}"}\n{"id":2,"text":"b"}\n`), cut: 80 },
  // A file that is one array or one object.
  { name: 'one-array.json', tries: [{ label: "format = 'auto'", options: '' }, { label: "format = 'array'", options: '' }] },
  { name: 'one-array-one-line.json', tries: [{ label: "format = 'auto'", options: '' }] },
  { name: 'one-object-pretty.json', tries: [{ label: "format = 'auto'", options: '' }, { label: "format = 'unstructured'", options: '' }] },
  // Nesting.
  {
    name: 'nested-deep.jsonl',
    tries: [
      { label: 'maximum_depth = 1 (top-level keys typed, what is under them JSON)', options: 'maximum_depth = 1' },
      { label: 'maximum_depth = 2', options: 'maximum_depth = 2' },
      { label: 'maximum_depth = 3', options: 'maximum_depth = 3' },
    ],
    also: [["each column's text: DuckDB's own, and as JSON", "SELECT string_agg(CAST(meta AS VARCHAR) || '  |  ' || CAST(to_json(meta) AS VARCHAR), chr(10)) FROM read_json({file}, format = 'newline_delimited')"]],
  },
  { name: 'nested-lists.jsonl', tries: [{ label: 'maximum_depth = 1', options: 'maximum_depth = 1' }] },
  { name: 'nested-empty.jsonl', tries: [{ label: 'maximum_depth = 1', options: 'maximum_depth = 1' }] },
  {
    name: 'nested-text.jsonl',
    tries: [{ label: 'maximum_depth = 1', options: 'maximum_depth = 1' }],
    also: [
      ["each nested column's text, DuckDB's own", "SELECT string_agg(concat_ws('  |  ', CAST(tags AS VARCHAR), CAST(meta AS VARCHAR), CAST(pairs AS VARCHAR)), chr(10)) FROM read_json({file}, format = 'newline_delimited')"],
      ["each nested column's text, as JSON", "SELECT string_agg(concat_ws('  |  ', CAST(to_json(tags) AS VARCHAR), CAST(to_json(meta) AS VARCHAR), CAST(to_json(pairs) AS VARCHAR)), chr(10)) FROM read_json({file}, format = 'newline_delimited')"],
    ],
  },
  {
    name: 'objects whose keys differ in every line: 150 lines',
    bytes: () => lines(150, (i) => ({ id: i, m: { [`user_${i}`]: i, shared: 'x' } })),
    counted: true,
    tries: [
      { label: 'no map inferred', options: 'map_inference_threshold = -1' },
      { label: 'every key kept', options: 'field_appearance_threshold = 0' },
    ],
  },
  {
    name: 'objects whose keys differ in every line: 300 lines',
    bytes: () => lines(300, (i) => ({ id: i, m: { [`user_${i}`]: i } })),
    counted: true,
    tries: [
      { label: 'no map inferred', options: 'map_inference_threshold = -1' },
      { label: 'maximum_depth = 1', options: 'maximum_depth = 1' },
    ],
    also: [['the first row', "SELECT left(CAST(t AS VARCHAR), 200) FROM read_json({file}, format = 'newline_delimited') t LIMIT 1"]],
  },
  {
    name: 'a list of 768 floats',
    bytes: () => lines(3, (i) => ({ id: i, label: `row ${i}`, embedding: embedding(i) })),
    cut: 160,
    tries: [{ label: 'maximum_depth = 1', options: 'maximum_depth = 1' }],
    also: [
      ["the list's length, and its text's (DuckDB's own, and as JSON)", "SELECT string_agg(concat_ws(' ', len(embedding), length(CAST(embedding AS VARCHAR)), length(CAST(to_json(embedding) AS VARCHAR))), '; ') FROM read_json({file}, format = 'newline_delimited')"],
      ['read as FLOAT[768], a fixed-size array', "SELECT string_agg(typeof(embedding) || ' ' || CAST(embedding[1] AS VARCHAR), '; ') FROM read_json({file}, format = 'newline_delimited', columns = {'id': 'BIGINT', 'label': 'VARCHAR', 'embedding': 'FLOAT[768]'})"],
      ['read as FLOAT[]', "SELECT string_agg(typeof(embedding) || ' ' || CAST(embedding[1] AS VARCHAR), '; ') FROM read_json({file}, format = 'newline_delimited', columns = {'id': 'BIGINT', 'label': 'VARCHAR', 'embedding': 'FLOAT[]'})"],
    ],
  },
  {
    name: 'a list of floats whose length differs by line, and integers among them',
    bytes: () => text('{"id":1,"v":[1,2,3]}\n{"id":2,"v":[0.5]}\n{"id":3,"v":[]}\n{"id":4,"v":null}\n'),
  },
];

interface Column {
  name: string;
  type: string;
}
/** What the sniff answers: `DESCRIBE` of the read. */
async function describe(page: Page, from: string): Promise<Column[] | { error: string }> {
  const answer = await read(page, `SELECT array_to_string(list(column_name || chr(29) || column_type), chr(30)) FROM (DESCRIBE SELECT * FROM ${from})`);
  if ('error' in answer) return answer;
  return answer.value.split('\u001e').map((pair) => {
    const [name, type] = pair.split('\u001d');
    return { name: name!, type: type! };
  });
}
const NESTED = /^(STRUCT|MAP|UNION)\(|\[\d*\]$/;
const shorten = (value: string, most: number) => (value.length > most ? `${value.slice(0, most)}… (${value.length} characters)` : value);
const columnsLine = (columns: Column[]) => `${columns.length} column${columns.length === 1 ? '' : 's'}: ${shorten(columns.map((c) => `${JSON.stringify(c.name).slice(1, -1)} ${c.type}`).join(', '), 700)}`;
const fixed = (columns: Column[]) => `columns = {${columns.map((c) => `${literal(c.name)}: ${literal(c.type)}`).join(', ')}}`;
/** Prints `from`'s rows, each as DuckDB writes a row as text, or its error. */
async function show(page: Page, label: string, from: string, test: Case, what: Record<string, unknown>): Promise<void> {
  const cut = test.cut ?? 600;
  const sql = test.counted ? `SELECT 'rows: ' || count(*) FROM ${from}` : `SELECT string_agg(left(CAST(t AS VARCHAR), ${cut}) || CASE WHEN length(CAST(t AS VARCHAR)) > ${cut} THEN '… (' || length(CAST(t AS VARCHAR)) || ' characters)' ELSE '' END, chr(10)) FROM ${from} t`;
  const answer = await read(page, sql);
  const rows = 'error' in answer ? errorLines(answer.error).map((line) => `ERROR ${line}`) : answer.value === '' ? ['(no rows)'] : answer.value.split('\n');
  console.log(`    ${label}`);
  for (const row of rows) console.log(`      ${row}`);
  record({ ...what, label, from: shorten(from, 2000), ...('error' in answer ? { error: answer.error } : { rows }) });
}

async function cases(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  const { context, page } = await fresh(browser, proxy, true);
  const version = await read(page, 'SELECT version()');
  console.log(`\ncases (${name}): DuckDB ${'value' in version ? version.value : '?'}, the JSON extension loaded before the lock; into ${out}`);
  try {
    for (const test of CASES.filter((test) => !only || only.test(test.name))) {
      console.log(`\n  ${test.name}`);
      const what = { pass: 'cases', browser: name, file: test.name };
      const bytes = test.bytes ? test.bytes() : readFileSync(join(CASES_DIR, test.name));
      const file = await register(page, bytes, test.name.endsWith('.json') ? 'json' : 'jsonl');
      const base = `format = 'newline_delimited'`;
      const sniffed = await describe(page, `read_json(${literal(file)}, ${base})`);
      let columns: string | null = null;
      if ('error' in sniffed) {
        for (const line of errorLines(sniffed.error)) console.log(`    the sniff: ERROR ${line}`);
        record({ ...what, label: 'sniff', error: sniffed.error });
      } else {
        console.log(`    the sniff: ${columnsLine(sniffed)}`);
        record({ ...what, label: 'sniff', columns: sniffed });
        await show(page, 'its rows, sniffed', `read_json(${literal(file)}, ${base})`, test, what);
        columns = fixed(sniffed);
        await show(page, 'read again with the columns fixed', `read_json(${literal(file)}, ${base}, ${columns})`, test, what);
        // No option types the top-level keys and leaves what is under them
        // as JSON (`maximum_depth = 1` makes every column JSON): the sniff's
        // columns with each nested one written as JSON does.
        if (/^nested|^a list|^objects/.test(test.name) && sniffed.some((c) => NESTED.test(c.type))) {
          const asJson = sniffed.map((c) => (NESTED.test(c.type) ? { ...c, type: 'JSON' } : c));
          await show(page, `read again with each nested column fixed as JSON (${asJson.filter((c) => c.type === 'JSON').map((c) => c.name).join(', ')})`, `read_json(${literal(file)}, ${base}, ${fixed(asJson)})`, test, what);
        }
      }
      const laters: string[] = [];
      for (const later of test.later ?? []) {
        const chunk = await register(page, later.bytes ? later.bytes() : readFileSync(join(CASES_DIR, later.name)));
        laters.push(chunk);
        if (columns) await show(page, `a later chunk (${later.name}) read with them`, `read_json(${literal(chunk)}, ${base}, ${columns})`, test, what);
        const own = await describe(page, `read_json(${literal(chunk)}, ${base})`);
        console.log(`    the later chunk sniffed alone: ${'error' in own ? `ERROR ${errorLines(own.error)[0]}` : columnsLine(own)}`);
      }
      for (const attempt of test.tries ?? []) {
        const format = attempt.label.match(/^format = ('\w+')$/)?.[1];
        const options = format ? `format = ${format}` : `${base}, ${attempt.options}`;
        const files = /union_by_name/.test(attempt.options) ? `[${[file, ...laters].map(literal).join(', ')}]` : literal(file);
        const from = `read_json(${files}, ${options})`;
        const asked = await describe(page, from);
        if ('error' in asked) {
          for (const line of errorLines(asked.error)) console.log(`    ${attempt.label}: ERROR ${line}`);
          record({ ...what, try: attempt.label, error: asked.error });
          continue;
        }
        console.log(`    ${attempt.label}: ${columnsLine(asked)}`);
        record({ ...what, try: attempt.label, columns: asked });
        await show(page, 'its rows', from, test, { ...what, try: attempt.label });
      }
      for (const [label, sql] of test.also ?? []) {
        if (sql === 'CREATE-NUMBERED') {
          const table = 'tycho_csv.f9300';
          await send(page, `CREATE SCHEMA IF NOT EXISTS ${table}`);
          const made = await send(page, `CREATE TABLE ${table}.c0 AS SELECT row_number() OVER () - 1 AS __tycho_row_2, * FROM read_json(${literal(file)}, ${base}, ${columns})`);
          const rows = made.error ? null : await read(page, `SELECT string_agg(CAST(t AS VARCHAR), chr(10)) FROM (SELECT rowid AS "the rowid read", * FROM ${table}.c0) t`);
          const own = made.error ? null : await send(page, `CREATE TABLE ${table}.c1 AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_json(${literal(file)}, ${base}, ${columns})`);
          console.log(`    ${label}`);
          console.log(`      ${made.error ? `ERROR ${errorLines(made.error)[0]}` : rows && 'value' in rows ? rows.value.replaceAll('\n', '\n      ') : `ERROR ${errorLines(rows!.error)[0]}`}`);
          console.log(`      numbered under the file's own name (__tycho_row): ${own?.error ? `ERROR ${errorLines(own.error)[0]}` : 'made'}`);
          await send(page, `DROP SCHEMA IF EXISTS ${table} CASCADE`);
          continue;
        }
        const filled = sql.replaceAll('{file}', literal(file)).replaceAll('{later}', literal(laters[0] ?? file)).replaceAll('{columns}', columns ?? '');
        const answer = await read(page, filled);
        console.log(`    ${label}`);
        for (const line of 'error' in answer ? errorLines(answer.error).map((line) => `ERROR ${line}`) : answer.value.split('\n')) console.log(`      ${shorten(line, 900)}`);
        record({ ...what, label, sql: shorten(filled, 2000), ...answer });
      }
    }
  } finally {
    await context.close();
  }
}

await ensureExtension();
const proxy = await startProxy(upstream, PORT);
console.log(`the release build at ${upstream.href}, through ${proxy.url.href}`);
let failures = 0;
try {
  for (const name of browsers) {
    const type = BROWSERS[name];
    if (!type) throw new Error(`no browser named ${name}`);
    const browser = await type.launch();
    try {
      for (const [pass, run] of [['engine', engine], ['load', load], ['without', without], ['cases', cases]] as const) {
        if (!passes.includes(pass)) continue;
        try {
          await run(browser, name, proxy);
        } catch (error) {
          failures++;
          console.log(`  FAIL ${pass} (${name}): its run ended: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`);
        }
      }
    } finally {
      await browser.close();
    }
  }
} finally {
  proxy.close();
}
console.log(failures ? `\nFAIL: ${failures} runs ended early` : '\ndone');
process.exit(failures ? 1 : 0);
