// A nested value read whole for the Row tab's tree, and what a nested
// column's own answer in a feature would cost, each tried and priced below
// the app: the measurement both are decided from (the notes,
// `docs/research/tycho-nested.md` at the repo root). By hand, on the
// release build, through `?bench`'s bridge. It judges nothing: it prints
// each figure, and the verdict is read from them.
//
// The files are `data/drop/`'s (`just tycho nested-files`): `nested-typed`
// (values JSON has no form for), `nested-wide` (101 columns, ten nested), and
// `embeddings` (an id, a label, a list of 768 floats), and
// `embeddings-random` (the same shape, its floats as incompressible as a
// model's, Parquet alone, for `value` and `remote`).
//
// Its passes (`--only`, all by default):
// - `typed`: each column of `nested-typed`, its value three ways: DuckDB's
//   own text (what its cell shows), written as JSON (`to_json`), and written
//   as JSON with every leaf cast to text first (`textType`), so a leaf keeps
//   DuckDB's own digits and its column's type says what it was.
// - `value`: on each of `--files`, one value read whole, and a row's nested
//   values at once, in those two forms: from the Parquet file, through a
//   filter's index, from a sort's copy, and from a JSON Lines file's chunk
//   table (its nested keys as JSON); each the median of five rows. Then
//   `held`: twenty rows asked 33 ms apart, as Next row held down asks them,
//   each ask canceling the one before: the last one's answer.
// - `caps`: one JSON value of a size (lists of numbers, lists of objects, one
//   long text) read from a table, its answer's bytes, the page's
//   `JSON.parse` of as much; a Parquet file's types read as text by the leaf,
//   an image's bytes among them; each again with the proposed cap (`CAP`),
//   past which only its length crosses; and lines of a tree drawn and laid out, by
//   how many and how long.
// - `features`: a grouping by a nested column's value and by its text, the
//   profile's common values as today, a list's lengths, an object's
//   first-level keys, and a sort's copy with DuckDB's memory; from the
//   Parquet file and from a table holding the JSON.
// - `memory`: a grouping by each list built into a table as the app builds
//   one (`crate/src/group.rs`'s SQL, written out here), by its value and by
//   its text: the memory DuckDB counts, polled while it builds, its peak and
//   what stays, against what the app's admission reserves for it.
// - `remote`: in Chromium, from a host of the script's own: what a value read
//   whole fetches after the page that holds its row was read.
//
// Each line is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/nested-tree.ts [url] [--only typed,value,caps,features,memory,remote]
//        [--files wide,embeddings,random] [--browsers chromium,firefox,webkit] [--port n] [--out file]
// `url` is the release build's (`just tycho preview`, the default).

import { appendFileSync, createReadStream, existsSync, mkdirSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { chromium, firefox, webkit, type Browser, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { turnSwitchOn } from './switch-on.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DROP = join(import.meta.dirname, '../data/drop');
const RAW = join(import.meta.dirname, 'results/raw');
const MIB = 1 << 20;
/** The most characters of a value the tree is proposed to read. */
const CAP = 4_000_000;
const PORT = Number(flag('port') ?? 4394);
const passes = list('only') ?? ['typed', 'value', 'caps', 'features', 'memory', 'remote'];
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
const browsers = list('browsers') ?? ['chromium', 'firefox', 'webkit'];
const out = flag('out') ?? join(RAW, `nested-tree-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();

interface Bridge {
  query(sql: string, id: number): Promise<Uint8Array>;
  cancel(id: number): void;
  registerFile(name: string, source: File | string): Promise<unknown>;
}
type CheckGlobal = { __tychoBridge?: Bridge };

interface Dataset {
  name: string;
  rows: number;
  /** The one column a tree is opened on. */
  probe: string;
  /** Its nested columns that are lists, and that are objects. */
  lists: string[];
  objects: string[];
  /** Rows in 8 MiB of its JSON Lines, a chunk at its largest. */
  chunk: number;
}
const DATASETS: Record<string, Dataset> = {
  wide: { name: 'nested-wide', rows: 50_000, probe: 'meta', lists: ['tags', 'messages'], objects: ['usage', 'by_user'], chunk: 4_300 },
  embeddings: { name: 'embeddings', rows: 20_000, probe: 'embedding', lists: ['embedding'], objects: [], chunk: 550 },
  random: { name: 'embeddings-random', rows: 20_000, probe: 'embedding', lists: [], objects: [], chunk: 0 },
};
const datasets = (list('files') ?? ['wide', 'embeddings', 'random']).map((name) => {
  const dataset = DATASETS[name];
  if (!dataset) throw new Error(`no file named ${name}`);
  return dataset;
});

let nextId = 980_000;
interface Sent {
  ms: number;
  bytes: number;
  error: string | null;
}
const send = (page: Page, sql: string): Promise<Sent> =>
  page.evaluate(
    ([sql, id]) => {
      const start = performance.now();
      return (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        (answer) => ({ ms: performance.now() - start, bytes: answer.byteLength, error: null }),
        (error: unknown) => ({ ms: performance.now() - start, bytes: 0, error: error instanceof Error ? error.message : String(error) }),
      );
    },
    [sql, nextId++] as const,
  );
async function did(page: Page, sql: string): Promise<Sent> {
  const answer = await send(page, sql);
  if (answer.error) throw new Error(`${answer.error.split('\n')[0]!.slice(0, 240)} [${sql.slice(0, 200)}]`);
  return answer;
}
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow); else the query's own error. */
async function read(page: Page, sql: string): Promise<string> {
  return (await timed(page, sql)).said;
}
async function timed(page: Page, sql: string): Promise<{ said: string; ms: number }> {
  const { error, ms } = await send(page, `SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '(NULL)') || ':read-end')`);
  const value = error?.match(/read-value:([\s\S]*?):read-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read: ${(error ?? 'it answered').split('\n')[0]!.slice(0, 300)}`);
  return { said: value, ms };
}
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;
const ident = (name: string) => `"${name.replaceAll('"', '""')}"`;
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;
const counted = async (page: Page) => Number(await read(page, `SELECT ${COUNTED}`)) / MIB;
const NESTED = /^(STRUCT|MAP|UNION)\(|\[\d*\]$/;
interface Column {
  name: string;
  type: string;
}
async function describe(page: Page, from: string): Promise<Column[]> {
  const answer = await read(page, `SELECT array_to_string(list(column_name || chr(29) || column_type), chr(30)) FROM (DESCRIBE SELECT * FROM ${from})`);
  return answer.split('\u001e').map((pair) => {
    const [name, type] = pair.split('\u001d');
    return { name: name!, type: type! };
  });
}

/** `type`, a nested DuckDB type's name, with every leaf `VARCHAR`: what a
 *  value is cast to so each leaf is DuckDB's own text. A prototype of the
 *  crate's: a name is bare or quoted with its quotes doubled. */
function textType(type: string): string {
  let at = 0;
  const name = (): string => {
    const start = at;
    if (type[at] === '"') {
      for (at++; at < type.length; at++) {
        if (type[at] !== '"') continue;
        if (type[at + 1] === '"') at++;
        else break;
      }
      at++;
    } else while (at < type.length && type[at] !== ' ') at++;
    return type.slice(start, at);
  };
  const one = (): string => {
    let inner: string;
    const head = /^(STRUCT|UNION|MAP)\(/.exec(type.slice(at))?.[1];
    if (head) {
      at += head.length + 1;
      const parts: string[] = [];
      for (;;) {
        if (head === 'MAP') parts.push(one());
        else {
          const field = name();
          at++;
          parts.push(`${field} ${one()}`);
        }
        if (type[at] !== ',') break;
        at += 2;
      }
      at++;
      inner = `${head}(${parts.join(', ')})`;
    } else {
      // A leaf: to a comma, a bracket, or a list's `[`, past its own
      // parentheses (`DECIMAL(9,2)`).
      for (let depth = 0; at < type.length; at++) {
        const c = type[at]!;
        if (depth === 0 && (c === ',' || c === ')' || c === '[')) break;
        if (c === '(') depth++;
        if (c === ')') depth--;
      }
      inner = 'VARCHAR';
    }
    for (let suffix = /^\[\d*\]/.exec(type.slice(at)); suffix; suffix = /^\[\d*\]/.exec(type.slice(at))) {
      at += suffix[0].length;
      inner += suffix[0];
    }
    return inner;
  };
  const text = one();
  if (at !== type.length) throw new Error(`read ${at} of ${type.length} characters of ${type}`);
  return text;
}
const asJson = (c: Column) => `CAST(to_json(${ident(c.name)}) AS VARCHAR)`;
const asLeaves = (c: Column) => `CAST(to_json(CAST(${ident(c.name)} AS ${textType(c.type)})) AS VARCHAR)`;

async function fresh(browser: Browser, remote = false): Promise<{ context: BrowserContext; page: Page }> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  if (remote) {
    const switcher = await context.newPage();
    await turnSwitchOn(switcher, url.origin);
    await switcher.close();
  }
  const page = await context.newPage();
  const address = new URL(url);
  address.searchParams.set('bench', '');
  await page.goto(address.href);
  await waitMark(page, 'tycho:engine-locked', 0, 120_000);
  return { context, page };
}
/** Registers the file at `path` under `name`, handed to the page as a
 *  visitor's file is (an input of the script's own): no byte crosses here. */
async function registerPath(page: Page, path: string, name: string): Promise<void> {
  await page.evaluate(() => {
    if (document.getElementById('bench-file')) return;
    const input = document.createElement('input');
    input.type = 'file';
    input.id = 'bench-file';
    input.style.display = 'none';
    document.body.append(input);
  });
  await page.setInputFiles('#bench-file', path);
  await page.evaluate((name) => (globalThis as CheckGlobal).__tychoBridge!.registerFile(name, (document.getElementById('bench-file') as HTMLInputElement).files![0]!), name);
}
const there = (name: string) => {
  if (existsSync(join(DROP, name))) return true;
  console.log(`  skip: ${name} isn't there (just tycho nested-files)`);
  return false;
};

// ───────────────────────── typed ─────────────────────────

async function typed(browser: Browser, name: string): Promise<void> {
  console.log(`\ntyped (${name}): a value JSON has no form for, three ways`);
  if (!there('nested-typed.parquet')) return;
  const { context, page } = await fresh(browser);
  try {
    await registerPath(page, join(DROP, 'nested-typed.parquet'), 'tycho/typed.parquet');
    const from = "read_parquet('tycho/typed.parquet')";
    for (const column of (await describe(page, from)).filter((c) => NESTED.test(c.type))) {
      console.log(`  ${column.name}: ${column.type}`);
      for (const [label, sql] of [["DuckDB's text", `CAST(${ident(column.name)} AS VARCHAR)`], ['as JSON', asJson(column)], ['as JSON, each leaf as text', asLeaves(column)]] as const) {
        const rows: string[] = [];
        for (const row of [0, 1, 2]) rows.push(await read(page, `SELECT ${sql} FROM ${from} WHERE id = ${row}`).catch((error: unknown) => `ERROR ${error instanceof Error ? error.message : String(error)}`));
        let parses = '';
        if (label !== "DuckDB's text" && !rows[0]!.startsWith('ERROR')) {
          try {
            JSON.parse(rows[0]!);
          } catch {
            parses = "   ← JSON.parse can't read it";
          }
        }
        console.log(`    ${label.padEnd(28)} ${JSON.stringify(rows[0]).slice(1, -1)}${parses}   | empty: ${rows[1]} | NULL: ${rows[2]}`);
        record({ pass: 'typed', browser: name, column: column.name, type: column.type, label, rows });
      }
    }
  } finally {
    await context.close();
  }
}

// ───────────────────────── value ─────────────────────────

const SCHEMA = 'tycho_csv.f9500';
/** The Parquet file of `dataset` registered, and its JSON in one table
 *  (`json`) and in one of a chunk's rows (`chunk`), as a JSON Lines load
 *  leaves its rows. */
async function sources(page: Page, dataset: Dataset, whole: boolean): Promise<{ parquet: string; columns: Column[]; nested: Column[] }> {
  const parquet = `tycho/${dataset.name}.parquet`;
  const jsonl = `tycho/${dataset.name}.jsonl`;
  await registerPath(page, join(DROP, `${dataset.name}.parquet`), parquet);
  const columns = await describe(page, `read_parquet(${literal(parquet)})`);
  const nested = columns.filter((c) => NESTED.test(c.type));
  const fixed = `columns = {${columns.map((c) => `${literal(c.name)}: ${literal(NESTED.test(c.type) ? 'JSON' : c.type)}`).join(', ')}}`;
  await did(page, `CREATE SCHEMA IF NOT EXISTS ${SCHEMA}`);
  if (!dataset.chunk) return { parquet, columns, nested };
  await registerPath(page, join(DROP, `${dataset.name}.jsonl`), jsonl);
  const rows = `SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_json(${literal(jsonl)}, format = 'newline_delimited', ${fixed})`;
  await did(page, `CREATE TABLE ${SCHEMA}.chunk AS ${rows} LIMIT ${dataset.chunk}`);
  if (whole) await did(page, `CREATE TABLE ${SCHEMA}.json AS ${rows}`);
  await did(page, 'CHECKPOINT tycho_csv');
  return { parquet, columns, nested };
}

async function value(browser: Browser, name: string, dataset: Dataset): Promise<void> {
  console.log(`\nvalue (${name}): ${dataset.name}, one row's nested values read whole`);
  if (!there(`${dataset.name}.parquet`) || (dataset.chunk && !there(`${dataset.name}.jsonl`))) return;
  const { context, page } = await fresh(browser);
  try {
    const { parquet, nested } = await sources(page, dataset, false);
    await did(page, `CREATE TABLE ${SCHEMA}.copy AS SELECT * FROM read_parquet(${literal(parquet)}) ORDER BY id DESC`);
    // A filter's index: every third row's number, in the file's order.
    await did(page, `CREATE TABLE ${SCHEMA}.idx AS SELECT file_row_number AS r FROM read_parquet(${literal(parquet)}, file_row_number = true) WHERE id % 3 = 0 ORDER BY 1`);
    await did(page, 'CHECKPOINT tycho_csv');
    const probe = nested.find((c) => c.name === dataset.probe)!;
    const starts = Array.from({ length: 5 }, (_, k) => k);
    const inFile = (select: string, row: number) => `SELECT ${select} FROM read_parquet(${literal(parquet)}, file_row_number = true) WHERE file_row_number >= ${row} AND file_row_number < ${row + 1}`;
    const at = (rows: number) => (k: number) => Math.floor(((k + 0.5) * rows) / 5) + 7;
    interface Source {
      label: string;
      row: (k: number) => number;
      sql: (select: string, row: number) => string;
      json: boolean;
      /** A query before it, its answer read first (an index's slice). */
      first?: (row: number) => string;
    }
    const from: Source[] = [
      { label: 'the Parquet file', row: at(dataset.rows), sql: inFile, json: false },
      { label: "a filter's index over it", row: at(dataset.rows / 3 - 10), sql: (select, row) => inFile(select, row * 3), json: false, first: (row) => `SELECT min(r) AS lo, max(r) AS hi FROM ${SCHEMA}.idx WHERE rowid >= ${row} AND rowid < ${row + 1}` },
      { label: "a sort's copy of it", row: at(dataset.rows), sql: (select, row) => `SELECT ${select} FROM ${SCHEMA}.copy WHERE rowid >= ${row} AND rowid < ${row + 1}`, json: false },
      { label: "a JSON Lines file's chunk", row: at(dataset.chunk - 10), sql: (select, row) => `SELECT ${select} FROM ${SCHEMA}.chunk WHERE __tycho_row >= ${row} AND __tycho_row < ${row + 1}`, json: true },
    ];
    for (const source of from) {
      if (source.json && !dataset.chunk) continue;
      const stored = (c: Column) => `CAST(${ident(c.name)} AS VARCHAR)`;
      const forms: [string, Column[], (c: Column) => string][] = source.json
        ? [
            [`${probe.name}, its JSON`, [probe], stored],
            ['every nested value, its JSON', nested, stored],
          ]
        : [
            [`${probe.name}, as JSON`, [probe], asJson],
            [`${probe.name}, as JSON, each leaf as text`, [probe], asLeaves],
            ['every nested value, as JSON, each leaf as text', nested, asLeaves],
          ];
      console.log(`  from ${source.label}:`);
      for (const [label, columns, form] of forms) {
        if (columns.length === 1 && nested.length === 1 && columns === nested) continue;
        const ms: number[] = [];
        let bytes = 0;
        for (const k of starts) {
          const row = source.row(k);
          const before = source.first ? (await did(page, source.first(row))).ms : 0;
          const answer = await did(page, source.sql(columns.map((c) => `${form(c)} AS ${ident(c.name)}`).join(', '), row));
          ms.push(before + answer.ms);
          bytes = answer.bytes;
        }
        console.log(`    ${`${median(ms).toFixed(0)} ms`.padStart(8)} ${`${(bytes / 1024).toFixed(0)} KiB`.padStart(9)}  ${label}  (of 5: ${Math.min(...ms).toFixed(0)}–${Math.max(...ms).toFixed(0)})`);
        record({ pass: 'value', browser: name, file: dataset.name, source: source.label, label, ms, bytes });
      }
      // Next row held down: a row asked every 33 ms, the one before canceled.
      const form = source.json ? stored : asLeaves;
      const queries = Array.from({ length: 20 }, (_, k) => source.sql(form(probe), source.row(2) + k));
      const held = await page.evaluate(
        async ([queries, id]) => {
          const bridge = (globalThis as CheckGlobal).__tychoBridge!;
          let answered = 0;
          let last = 0;
          let asked = 0;
          const all: Promise<unknown>[] = [];
          for (const [k, sql] of queries.entries()) {
            if (k > 0) bridge.cancel(id + k - 1);
            asked = performance.now();
            all.push(
              bridge.query(sql, id + k).then(
                () => {
                  answered++;
                  last = performance.now();
                },
                () => {},
              ),
            );
            // wait: fixed, a held key's repeat is what is measured
            if (k < queries.length - 1) await new Promise((resolve) => setTimeout(resolve, 33));
          }
          await Promise.all(all);
          return { answered, after: last - asked };
        },
        [queries, nextId] as const,
      );
      nextId += queries.length;
      console.log(`    ${`${held.after.toFixed(0)} ms`.padStart(8)} ${''.padStart(9)}  held: the last of 20 rows asked 33 ms apart, from its ask; ${held.answered} answered before a cancel`);
      record({ pass: 'value', browser: name, file: dataset.name, source: source.label, label: 'held', ...held });
    }
  } finally {
    await context.close();
  }
}

// ───────────────────────── caps ─────────────────────────

async function caps(browser: Browser, name: string): Promise<void> {
  console.log(`\ncaps (${name}): one JSON value by its size`);
  const { context, page } = await fresh(browser);
  try {
    await did(page, `CREATE SCHEMA IF NOT EXISTS ${SCHEMA}`);
    const VALUES: [string, string][] = [
      ['768 numbers', 'to_json(list_transform(range(768), lambda k: round(sin(k), 7)))'],
      ['10,000 numbers', 'to_json(list_transform(range(10000), lambda k: round(sin(k), 7)))'],
      ['100,000 numbers', 'to_json(list_transform(range(100000), lambda k: round(sin(k), 7)))'],
      ['1,000,000 numbers', 'to_json(list_transform(range(1000000), lambda k: round(sin(k), 7)))'],
      ['1,000 objects', "to_json(list_transform(range(1000), lambda k: {'role': 'user', 'content': repeat('word ', 15), 'n': k}))"],
      ['10,000 objects', "to_json(list_transform(range(10000), lambda k: {'role': 'user', 'content': repeat('word ', 15), 'n': k}))"],
      ['100,000 objects', "to_json(list_transform(range(100000), lambda k: {'role': 'user', 'content': repeat('word ', 15), 'n': k}))"],
      ['one text of 10 MB', "to_json({'content': repeat('word ', 2000000)})"],
      ['one text of 32 MiB', "to_json({'content': repeat('word ', 6710000)})"],
    ];
    for (const [n, [label, sql]] of VALUES.entries()) {
      await did(page, `CREATE TABLE ${SCHEMA}.v${n} AS SELECT 0 AS r, ${sql} AS v`);
      const ms: number[] = [];
      let bytes = 0;
      for (let run = 0; run < 3; run++) {
        const answer = await did(page, `SELECT CAST(v AS VARCHAR) AS v FROM ${SCHEMA}.v${n} WHERE r = 0`);
        ms.push(answer.ms);
        bytes = answer.bytes;
      }
      const cut = await did(page, `SELECT length(j) AS n, CASE WHEN length(j) <= ${CAP} THEN j END AS v FROM (SELECT CAST(v AS VARCHAR) AS j FROM ${SCHEMA}.v${n} WHERE r = 0)`);
      const parse = await page.evaluate((label) => {
        const count = Number(/^[\d,]+/.exec(label)?.[0].replaceAll(',', '') ?? 0);
        const value: unknown = label.endsWith('numbers')
          ? Array.from({ length: count }, (_, k) => Number(Math.sin(k).toFixed(7)))
          : label.endsWith('objects')
            ? Array.from({ length: count }, (_, k) => ({ role: 'user', content: 'word '.repeat(15), n: k }))
            : { content: 'word '.repeat(label.includes('32') ? 6_710_000 : 2_000_000) };
        const text = JSON.stringify(value);
        const start = performance.now();
        JSON.parse(text);
        return performance.now() - start;
      }, label);
      console.log(`  ${label.padEnd(18)} ${(bytes / 1024).toFixed(0).padStart(7)} KiB  read ${median(ms).toFixed(0).padStart(4)} ms, held back past the cap ${cut.ms.toFixed(0).padStart(4)} ms (${(cut.bytes / 1024).toFixed(0)} KiB), JSON.parse ${parse.toFixed(1)} ms`);
      record({ pass: 'caps', browser: name, label, ms, bytes, cut: cut.ms, cutBytes: cut.bytes, parse });
    }
    // A Parquet file's own types, each leaf cast to text as it's read; an
    // image's bytes among them, each unprintable one five characters.
    const TYPED: [string, string, string][] = [
      ['768 floats, typed', 'list_transform(range(768), lambda k: sin(k)::FLOAT)', 'FLOAT[]'],
      ['100,000 doubles, typed', 'list_transform(range(100000), lambda k: sin(k))', 'DOUBLE[]'],
      ['1,000,000 doubles, typed', 'list_transform(range(1000000), lambda k: sin(k))', 'DOUBLE[]'],
      ['an image of 100 KB', "{'bytes': unhex(repeat('89ff00e7', 25600)), 'path': 'a.png'}", 'STRUCT(bytes BLOB, path VARCHAR)'],
      ['an image of 1 MB', "{'bytes': unhex(repeat('89ff00e7', 256000)), 'path': 'a.png'}", 'STRUCT(bytes BLOB, path VARCHAR)'],
    ];
    for (const [n, [label, sql, type]] of TYPED.entries()) {
      await did(page, `CREATE TABLE ${SCHEMA}.t${n} AS SELECT 0 AS r, (${sql})::${type} AS v`);
      const form = asLeaves({ name: 'v', type });
      const ms: number[] = [];
      let bytes = 0;
      for (let run = 0; run < 3; run++) {
        const answer = await did(page, `SELECT ${form} AS v FROM ${SCHEMA}.t${n} WHERE r = 0`);
        ms.push(answer.ms);
        bytes = answer.bytes;
      }
      // Past the cap, only its length crosses.
      const held = await did(page, `SELECT length(j) AS n, CASE WHEN length(j) <= ${CAP} THEN j END AS v FROM (SELECT ${form} AS j FROM ${SCHEMA}.t${n} WHERE r = 0)`);
      console.log(`  ${label.padEnd(24)} ${(bytes / 1024).toFixed(0).padStart(7)} KiB  read ${median(ms).toFixed(0).padStart(4)} ms, held back past the cap ${held.ms.toFixed(0).padStart(4)} ms (${(held.bytes / 1024).toFixed(0)} KiB)`);
      record({ pass: 'caps', browser: name, label, ms, bytes, held: held.ms, heldBytes: held.bytes });
    }
    for (const [lines, long] of [[100, 0], [1_000, 0], [10_000, 0], [100_000, 0], [100, 10_000], [1_000, 10_000]] as const) {
      const drawn = await page.evaluate(async ([lines, long]) => {
        const box = document.createElement('div');
        box.style.cssText = 'position:fixed;top:0;right:0;width:345px;height:640px;overflow-y:auto;z-index:9999;background:#111;color:#eee;font:12px monospace';
        document.body.append(box);
        const frame = () => new Promise<number>((resolve) => requestAnimationFrame(resolve));
        await frame();
        await frame();
        const start = performance.now();
        const fragment = document.createDocumentFragment();
        for (let k = 0; k < lines; k++) {
          const line = document.createElement('div');
          line.style.cssText = 'display:flex;gap:8px;min-height:20px';
          const key = document.createElement('span');
          key.textContent = String(k);
          const value = document.createElement('span');
          value.style.overflowWrap = 'anywhere';
          value.textContent = long ? `${k} ${'word '.repeat(long / 5)}` : `"value ${k}"`;
          line.append(key, value);
          fragment.append(line);
        }
        box.append(fragment);
        void box.offsetHeight;
        const laidOut = performance.now() - start;
        await frame();
        await frame();
        const painted = performance.now() - start;
        box.remove();
        return { laidOut, painted };
      }, [lines, long] as const);
      console.log(`  ${lines.toLocaleString('en-US').padStart(7)} lines of a tree${long ? `, each of ${long.toLocaleString('en-US')} characters` : ''}: laid out in ${drawn.laidOut.toFixed(1)} ms, two frames later at ${drawn.painted.toFixed(0)} ms`);
      record({ pass: 'caps', browser: name, label: 'lines', lines, long, ...drawn });
    }
  } finally {
    await context.close();
  }
}

// ───────────────────────── features ─────────────────────────

async function features(browser: Browser, name: string, dataset: Dataset): Promise<void> {
  console.log(`\nfeatures (${name}): ${dataset.name}, what a nested column's own answer costs over every row`);
  if (!there(`${dataset.name}.parquet`) || !there(`${dataset.name}.jsonl`)) return;
  const { context, page } = await fresh(browser);
  try {
    const { parquet, nested } = await sources(page, dataset, true);
    const type = (column: string) => nested.find((c) => c.name === column)!.type;
    const groups = (rows: string) => `SELECT count(*) FROM (SELECT v, count(*) AS c FROM (${rows}) GROUP BY v)`;
    const lengths = (rows: string) => `SELECT count(v)::VARCHAR || ' lists of ' || min(v) || ' to ' || max(v) || ', median ' || median(v) FROM (${rows})`;
    const keys = (rows: string) => `SELECT count(*) || ' keys, the most common ' || max_by(k, c) || ' in ' || max(c) FROM (SELECT k, count(*) AS c FROM (${rows}) GROUP BY k)`;
    for (const json of [false, true]) {
      const from = json ? `${SCHEMA}.json` : `read_parquet(${literal(parquet)})`;
      console.log(`  from ${json ? 'a table, the nested keys as JSON' : 'the Parquet file, typed'}:`);
      const cases: [string, string][] = [];
      for (const column of [...dataset.lists, ...dataset.objects]) {
        const c = ident(column);
        const text = `SELECT CAST(${c} AS VARCHAR) AS v FROM ${from}`;
        cases.push([`${column}: grouped by its value`, groups(`SELECT ${c} AS v FROM ${from}`)]);
        cases.push([`${column}: grouped by its text`, groups(text)]);
        cases.push([`${column}: its common values, the profile today`, `SELECT max(c) || ' of the most common' FROM (SELECT v, count(*) AS c FROM (${text}) GROUP BY v ORDER BY c DESC, v LIMIT 20)`]);
      }
      for (const column of dataset.lists) {
        const c = ident(column);
        cases.push([`${column}: its lengths`, lengths(`SELECT ${json ? `CASE json_type(${c}) WHEN 'ARRAY' THEN json_array_length(${c}) END` : `len(${c})`} AS v FROM ${from}`)]);
        if (json) cases.push([`${column}: which kinds its values are`, `SELECT string_agg(k || ' ' || n, ', ') FROM (SELECT coalesce(json_type(${c}), 'NULL') AS k, count(*) AS n FROM ${from} GROUP BY 1)`]);
      }
      for (const column of dataset.objects) {
        const c = ident(column);
        const of = json ? `unnest(json_keys(${c}))` : type(column).startsWith('MAP(') ? `unnest(map_keys(${c}))` : null;
        if (of) cases.push([`${column}: its first-level keys`, keys(`SELECT ${of} AS k FROM ${from}`)]);
        else cases.push([`${column}: its first-level keys (named by its type)`, `SELECT count(${c}.prompt_tokens) || ', ' || count(${c}.completion_tokens) || ', ' || count(${c}.cached) FROM ${from}`]);
      }
      for (const [label, sql] of cases) {
        const answer = await timed(page, sql).catch((error: unknown) => ({ said: `ERROR ${error instanceof Error ? error.message : String(error)}`, ms: 0 }));
        console.log(`    ${`${answer.ms.toFixed(0)} ms`.padStart(8)}  ${label}: ${answer.said}`);
        record({ pass: 'features', browser: name, file: dataset.name, json, label, ...answer });
      }
      for (const [label, by] of [['sorted by its id', 'id DESC'], [`sorted by ${dataset.lists[0]}`, ident(dataset.lists[0]!)]] as const) {
        const before = await counted(page);
        const made = await send(page, `CREATE TABLE ${SCHEMA}.sorted AS SELECT * FROM ${from} ORDER BY ${by}`);
        await send(page, 'CHECKPOINT tycho_csv');
        const mib = (await counted(page)) - before;
        console.log(made.error ? `    ERROR ${label}: ${made.error.split('\n')[0]!.slice(0, 200)}` : `    ${`${made.ms.toFixed(0)} ms`.padStart(8)}  a sort's copy, ${label}: ${mib.toFixed(0)} MiB held`);
        record({ pass: 'features', browser: name, file: dataset.name, json, label: `copy ${label}`, ms: made.ms, error: made.error, mib });
        await send(page, `DROP TABLE IF EXISTS ${SCHEMA}.sorted`);
        await send(page, 'CHECKPOINT tycho_csv');
      }
    }
  } finally {
    await context.close();
  }
}

// ───────────────────────── memory ─────────────────────────

/** What `crate/src/peak.rs` reserves for a grouping of one column over
 *  `rows` rows, in MiB (`Build::Group`). */
const reserved = (rows: number) => Math.min((192 + 32) * MIB, rows * (64 + 56)) / MIB;

async function memory(browser: Browser, name: string, dataset: Dataset): Promise<void> {
  console.log(`\nmemory (${name}): ${dataset.name}, a grouping by a list built into a table; the app reserves ${reserved(dataset.rows).toFixed(1)} MiB for it`);
  if (!there(`${dataset.name}.parquet`) || (dataset.chunk && !there(`${dataset.name}.jsonl`))) return;
  const column = dataset.lists[0] ?? dataset.probe;
  const c = ident(column);
  // A page a case: what one leaves held isn't the next one's start.
  for (const [label, json, key] of [
    ['from Parquet, by its value', false, 'c0'],
    ['from Parquet, by its text', false, 'CAST(c0 AS VARCHAR)'],
    ...(dataset.chunk ? ([['from JSON Lines, by its text', true, 'CAST(c0 AS VARCHAR)']] as const) : []),
  ] as const) {
    const { context, page } = await fresh(browser);
    try {
      const { parquet } = await sources(page, json ? dataset : { ...dataset, chunk: 0 }, json);
      const from = json ? `${SCHEMA}.json` : `read_parquet(${literal(parquet)})`;
      const before = await counted(page);
      let building = true;
      let peak = before;
      let readings = 0;
      const poller = (async () => {
        while (building) {
          const now = await counted(page).catch(() => 0);
          peak = Math.max(peak, now);
          if (building) readings++;
          // wait: poll
          await new Promise((done) => setTimeout(done, 20));
        }
      })();
      const made = await send(
        page,
        `CREATE TABLE ${SCHEMA}.grouped AS SELECT ${key} AS ${c}, count(*) AS "count", CAST(count(*) AS DOUBLE) * 100 / sum(count(*)) OVER () AS "share" ` +
          `FROM (SELECT c0 FROM (SELECT ${c} AS c0, true AS k FROM ${from})) GROUP BY ALL ORDER BY "count" DESC, ${c} NULLS LAST`,
      );
      building = false;
      await poller;
      await send(page, 'CHECKPOINT tycho_csv');
      const kept = (await counted(page)) - before;
      const groups = made.error ? '' : await read(page, `SELECT count(*) FROM ${SCHEMA}.grouped`);
      console.log(
        made.error
          ? `    ERROR ${label}: ${made.error.split('\n')[0]!.slice(0, 200)} (its peak ${(peak - before).toFixed(0)} MiB)`
          : `    ${`${made.ms.toFixed(0)} ms`.padStart(8)}  ${label}: ${groups} groups, its peak ${(peak - before).toFixed(0)} MiB over ${before.toFixed(0)} held (${readings} readings), ${kept.toFixed(0)} MiB kept`,
      );
      record({ pass: 'memory', browser: name, file: dataset.name, label, ms: made.ms, error: made.error, before, peak: peak - before, kept, readings, groups, reserved: reserved(dataset.rows) });
    } finally {
      await context.close();
    }
  }
}

// ───────────────────────── remote ─────────────────────────

async function remote(browser: Browser): Promise<void> {
  const asked: { bytes: number; start: number }[] = [];
  const server = createServer((request, response) => {
    const path = join(DROP, new URL(request.url ?? '/', 'http://localhost').pathname.slice(1));
    const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges, ETag' };
    if (!datasets.some((d) => path === join(DROP, `${d.name}.parquet`)) || !existsSync(path)) return void response.writeHead(404, cors).end();
    const { size, mtime } = statSync(path);
    const base = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', ETag: `"${size}-${mtime.getTime()}"`, 'Cache-Control': 'no-store' };
    const wanted = /^bytes=(\d*)-(\d*)$/.exec(request.headers.range ?? '');
    const start = !wanted ? 0 : wanted[1] === '' ? Math.max(0, size - Number(wanted[2])) : Number(wanted[1]);
    const stop = !wanted || wanted[1] === '' || wanted[2] === '' ? size - 1 : Math.min(Number(wanted[2]), size - 1);
    asked.push({ start, bytes: request.method === 'HEAD' ? 0 : stop - start + 1 });
    response.writeHead(wanted ? 206 : 200, { ...base, ...(wanted ? { 'Content-Range': `bytes ${start}-${stop}/${size}` } : {}), 'Content-Length': stop - start + 1 });
    if (request.method === 'HEAD') return void response.end();
    createReadStream(path, { start, end: stop }).pipe(response);
  });
  await new Promise<void>((resolve) => server.listen(PORT, 'localhost', resolve));
  try {
    for (const dataset of datasets) {
      console.log(`\nremote (chromium): ${dataset.name}, ${(statSync(join(DROP, `${dataset.name}.parquet`)).size / 1e6).toFixed(1)} MB, what each read fetches`);
      const { context, page } = await fresh(browser, true);
      try {
        const file = `tycho/bench-${dataset.name}.parquet`;
        await page.evaluate(([name, address]) => (globalThis as CheckGlobal).__tychoBridge!.registerFile(name, address), [file, `http://localhost:${PORT}/${dataset.name}.parquet`] as const);
        const columns = await describe(page, `read_parquet(${literal(file)})`);
        const nested = columns.filter((c) => NESTED.test(c.type));
        const probe = nested.find((c) => c.name === dataset.probe)!;
        const rows = (select: string, from: number, to: number) => `SELECT ${select} FROM read_parquet(${literal(file)}, file_row_number = true) WHERE file_row_number >= ${from} AND file_row_number < ${to}`;
        const texts = `* EXCLUDE (file_row_number) REPLACE (${nested.map((c) => `left(CAST(${ident(c.name)} AS VARCHAR), 10001) AS ${ident(c.name)}`).join(', ')})`;
        const later = dataset.rows > 30_720 ? 40_000 : dataset.rows / 2 + 100;
        const steps: [string, string][] = [
          ['a page of 1,024 rows, its nested values as text', rows(texts, 0, 1024)],
          [`${probe.name} of a row in it, whole`, rows(asLeaves(probe), 7, 8)],
          [`${probe.name} of the next row, whole`, rows(asLeaves(probe), 8, 9)],
          [`${probe.name} of row ${later.toLocaleString('en-US')}, whole, no page read there`, rows(asLeaves(probe), later, later + 1)],
          ['the page that holds that row', rows(texts, later - 50, later + 50)],
          [`${probe.name} of that row again`, rows(asLeaves(probe), later, later + 1)],
        ];
        for (const [label, sql] of steps) {
          const since = asked.length;
          const answer = await did(page, sql);
          const seen = asked.slice(since);
          const bytes = seen.reduce((sum, a) => sum + a.bytes, 0);
          console.log(`  ${`${answer.ms.toFixed(0)} ms`.padStart(8)} ${String(seen.length).padStart(4)} requests ${(bytes / 1e6).toFixed(3).padStart(8)} MB  ${label}`);
          record({ pass: 'remote', file: dataset.name, label, ms: answer.ms, requests: seen.length, bytes, ranges: seen.map((a) => [a.start, a.bytes]) });
        }
      } finally {
        await context.close();
      }
    }
  } finally {
    server.close();
  }
}

console.log(`the release build at ${url.href}; into ${out}`);
let failures = 0;
const attempt = async (label: string, run: () => Promise<void>) => {
  try {
    await run();
  } catch (error) {
    failures++;
    console.log(`  FAIL ${label}: its run ended: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`);
  }
};
for (const name of browsers) {
  const type = BROWSERS[name];
  if (!type) throw new Error(`no browser named ${name}`);
  const browser = await type.launch();
  try {
    if (passes.includes('typed')) await attempt(`typed (${name})`, () => typed(browser, name));
    if (passes.includes('value')) for (const dataset of datasets) await attempt(`value (${name}) ${dataset.name}`, () => value(browser, name, dataset));
    if (passes.includes('caps')) await attempt(`caps (${name})`, () => caps(browser, name));
    if (passes.includes('features')) for (const dataset of datasets.filter((d) => d.chunk)) await attempt(`features (${name}) ${dataset.name}`, () => features(browser, name, dataset));
    if (passes.includes('memory')) for (const dataset of datasets) await attempt(`memory (${name}) ${dataset.name}`, () => memory(browser, name, dataset));
    if (passes.includes('remote') && name === 'chromium') await attempt('remote', () => remote(browser));
  } finally {
    await browser.close();
  }
}
console.log(failures ? `\nFAIL: ${failures} runs ended early` : '\ndone');
process.exit(failures ? 1 : 0);
