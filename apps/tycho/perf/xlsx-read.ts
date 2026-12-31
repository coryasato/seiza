// How DuckDB's Excel extension reads a workbook, tried below the app: what
// `read_xlsx` answers of each test workbook (`data/fixtures-src/xlsx/`),
// held to its cells written by hand (`data/xlsx-expected.ts`) by the judge
// the Rust reader was held to (`xlsx-judge.ts`). The measurement an
// `.xlsx`'s reading is decided from (the notes, `docs/research/tycho-excel.md`
// at the repo root). By hand: in Chromium, Firefox, and WebKit on the
// release build through `?bench`'s bridge, under the lock, and on native
// DuckDB (`--browsers native`), which answers in seconds. It judges cells
// and gates nothing: the verdict is read from what it prints.
//
// Tycho's build has no Excel extension: `xlsx-extension.ts` serves it
// through this script's own proxy and loads it before the lock.
//
// The ways, each over every workbook:
// - `defaults`: `read_xlsx(file)`, the sheet named where it isn't the first.
// - `typed`: the header said and `stop_at_empty = false`, over a range that
//   starts at the header's row and is as wide as the sheet.
// - `typed-null`: the same with `ignore_errors`.
// - `text`: every row from A1 as text (`all_varchar`), over the same width.
// - `probed`: `text`, then each column given a type: the one the reader
//   itself gives its first cell with a value, asked with a range of that one
//   cell, if every value of the column takes it, else text. The most this
//   reader's own answers can be made to say without reading the file's XML.
//
// Usage: node apps/tycho/perf/xlsx-read.ts [url] [--browsers native,chromium,firefox,webkit]
//        [--case <regex>] [--ways defaults,typed,…] [--port n] [--quiet] [--out file]
//        [--dir <folder> --cells <file>]
// `--quiet` prints nothing a case; run the browsers side by side with it, each on a port of its own.
// `url` is the release build's (`just tycho preview`, the default).

import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, firefox, webkit, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { EXPECTED, cellsOf, headerOf, type Expected } from '../data/xlsx-expected.ts';
import { ensureExtension, loadBeforeLock, startProxy } from './xlsx-extension.ts';
import { judge, print, type Cell } from './xlsx-judge.ts';

const upstream = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
/** `--dir` with `--cells`: other workbooks, and a JSON file of each one's
 *  cells as `xlsx-expected.ts` spells them, by its path in the folder. */
const DIR = flag('dir') ?? join(import.meta.dirname, '../data/fixtures-src/xlsx');
const CASES: Record<string, Expected> = flag('cells') ? (JSON.parse(readFileSync(flag('cells')!, 'utf8')) as Record<string, Expected>) : EXPECTED;
const RAW = join(import.meta.dirname, 'results/raw');
const TIMEOUT = 120_000;
const only = flag('case') ? new RegExp(flag('case')!) : null;
const browsers = (flag('browsers') ?? 'native,chromium,firefox,webkit').split(',');
const quiet = process.argv.includes('--quiet');
const ways = (flag('ways') ?? 'defaults,typed,typed-null,text,probed').split(',');
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
const out = flag('out') ?? join(RAW, `xlsx-read-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);

/** Where a query runs: its one text answer, or DuckDB's error. */
interface Engine {
  register(name: string, bytes: Uint8Array): Promise<string>;
  ask(sql: string): Promise<{ value: string } | { error: string }>;
  close(): Promise<void>;
}
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;

async function native(): Promise<Engine> {
  const { DuckDBInstance } = (await import('../data/node_modules/@duckdb/node-api/lib/index.js')) as unknown as {
    DuckDBInstance: { create(path: string, config: Record<string, string>): Promise<{ connect(): Promise<{ run(sql: string): Promise<unknown>; runAndReadAll(sql: string): Promise<{ getRows(): unknown[][] }>; closeSync(): void }> }> };
  };
  const home = join(process.env.TMPDIR ?? '/tmp', 'xlsx-read-extensions');
  const db = await (await DuckDBInstance.create(':memory:', { extension_directory: home })).connect();
  await db.run('INSTALL excel; LOAD excel; INSTALL json; LOAD json');
  return {
    register: async (name) => join(DIR, name),
    ask: async (sql) => {
      try {
        const [row] = (await db.runAndReadAll(`SELECT (${sql})::VARCHAR`)).getRows();
        return { value: (row?.[0] as string | null) ?? '' };
      } catch (error) {
        return { error: error instanceof Error ? error.message : String(error) };
      }
    },
    close: async () => {
      db.closeSync();
      rmSync(home, { recursive: true, force: true });
    },
  };
}

type Global = { __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array>; registerFile(name: string, source: File): Promise<unknown> } };
async function inBrowser(name: string): Promise<Engine> {
  await ensureExtension();
  const proxy = await startProxy(upstream, Number(flag('port') ?? 4393));
  const browser = await TYPES[name]!.launch();
  const page: Page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  await page.addInitScript(loadBeforeLock);
  await page.goto(new URL('?bench', proxy.url).href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  let id = 970_000;
  const send = (sql: string) =>
    page.evaluate(
      ([sql, id]) =>
        (globalThis as Global).__tychoBridge!.query(sql as string, id as number).then(
          () => 'it answered',
          (error: unknown) => (error instanceof Error ? error.message : String(error)),
        ),
      [sql, id++] as const,
    );
  return {
    register: async (file, bytes) => {
      const at = `tycho/case-${id++}-${file.replaceAll(/[^a-z0-9.-]/g, '')}`;
      await page.evaluate(
        ([at, base64]) => (globalThis as Global).__tychoBridge!.registerFile(at!, new File([Uint8Array.from(atob(base64!), (c) => c.charCodeAt(0))], at!)),
        [at, Buffer.from(bytes).toString('base64')],
      );
      return at;
    },
    // Nothing here decodes Arrow: the answer is read out of an error raised with it.
    ask: async (sql) => {
      const said = await send(`SELECT error('read-value:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`);
      const value = said.match(/read-value:([\s\S]*):read-end/)?.[1];
      return value === undefined ? { error: said } : { value };
    },
    close: async () => {
      await browser.close();
      proxy.close();
    },
  };
}

// ───────────────────────── the ways ─────────────────────────

const LETTER: [RegExp, string][] = [
  [/^VARCHAR$/, 't'],
  [/^(DOUBLE|BIGINT|INTEGER|HUGEINT|DECIMAL.*)$/, 'n'],
  [/^BOOLEAN$/, 'b'],
  [/^DATE$/, 'd'],
  [/^TIMESTAMP/, 's'],
  [/^TIME$/, 'h'],
];
const spelled = (type: string, value: string | null): Cell => (value === null ? '' : `${LETTER.find(([known]) => known.test(type))?.[1] ?? `?${type}`}:${value}`);

/** A read's names, types, and rows. */
interface Table {
  names: string[];
  types: string[];
  rows: (string | null)[][];
}
async function table(engine: Engine, from: string): Promise<Table | { error: string }> {
  // The table's columns are read by place: names repeat, and hold anything.
  const described = await engine.ask(`SELECT to_json(list([column_name, column_type])) FROM (DESCRIBE FROM ${from})`);
  if ('error' in described) return described;
  const columns = JSON.parse(described.value) as [string, string][];
  const places = columns.map((_, at) => `c${at}`);
  const rows = await engine.ask(`SELECT coalesce(to_json(list([${places.map((c) => `${c}::VARCHAR`).join(', ')}])), '[]') FROM ${from} AS t(${places.join(', ')})`);
  if ('error' in rows) return rows;
  return { names: columns.map(([name]) => name), types: columns.map(([, type]) => type), rows: JSON.parse(rows.value) as (string | null)[][] };
}

const letters = (column: number): string => (column < 26 ? '' : letters(Math.floor(column / 26) - 1)) + String.fromCharCode(65 + (column % 26));

type Answer = { error: string } | { cells: Cell[][]; from: number; header: number | null; note?: string };
async function read(engine: Engine, way: string, file: string, name: string, expected: Expected): Promise<Answer> {
  const header = headerOf(name);
  const sheet = expected.sheet ? `, sheet = ${literal(expected.sheet)}` : '';
  const width = Math.max(1, ...cellsOf(expected).map((row) => row.length));
  const path = literal(file);
  const trimmed = (rows: Cell[][]) => {
    let end = rows.length;
    while (end > 0 && rows[end - 1]!.every((cell) => cell === '')) end -= 1;
    return rows.slice(0, end);
  };
  const cellsOfTable = ({ types, rows }: Table) => trimmed(rows.map((row) => row.map((value, x) => spelled(types[x]!, value))));
  if (way === 'defaults') {
    const got = await table(engine, `read_xlsx(${path}${sheet})`);
    if ('error' in got) return got;
    // Names like `A1` are DuckDB's own: it took the first row for data.
    const own = got.names.every((name) => /^[A-Z]+\d+$/.test(name));
    const first = own ? Number(/\d+/.exec(got.names[0]!)![0]) - 1 : expected.cells.findIndex((line) => /[^ |]/.test(line));
    // Its first column may not be A: found by the first name.
    const shift = own ? got.names[0]!.charCodeAt(0) - 65 : cellsOf(expected)[first]!.findIndex((cell) => cell !== '');
    const pad = (row: Cell[]) => [...Array<Cell>(Math.max(0, shift)).fill(''), ...row];
    const cells = cellsOfTable(got).map(pad);
    return { cells: own ? cells : [pad(got.names.map((name) => `t:${name}`)), ...cells], from: first, header: own ? null : first, note: `types ${got.types.join(', ')}` };
  }
  const last = `${letters(width - 1)}1048576`;
  if (way === 'typed' || way === 'typed-null') {
    const got = await table(engine, `read_xlsx(${path}${sheet}, header = ${header !== null}, range = 'A${(header ?? 0) + 1}:${last}', stop_at_empty = false${way === 'typed-null' ? ', ignore_errors = true' : ''})`);
    if ('error' in got) return got;
    const cells = cellsOfTable(got);
    return { cells: header === null ? cells : [got.names.map((name) => `t:${name}`), ...cells], from: header ?? 0, header, note: `types ${got.types.join(', ')}` };
  }
  const whole = `read_xlsx(${path}${sheet}, header = false, range = 'A1:${last}', stop_at_empty = false, all_varchar = true)`;
  const got = await table(engine, whole);
  if ('error' in got) return got;
  const cells = cellsOfTable(got);
  if (way === 'text') return { cells, from: 0, header };
  // Probed: each column's type is the reader's own for its first cell with a value under the header.
  const under = header === null ? 0 : header + 1;
  const notes: string[] = [];
  for (let x = 0; x < width; x++) {
    const at = cells.findIndex((row, y) => y >= under && row[x] !== '');
    if (at < 0) continue;
    const cell = `${letters(x)}${at + 1}`;
    const probe = await table(engine, `read_xlsx(${path}${sheet}, header = false, range = '${cell}:${cell}')`);
    const type = 'error' in probe ? 'VARCHAR' : probe.types[0]!;
    const mapped = cells.map((row, y) => (y < under || row[x] === '' ? row[x]! : convert(type, valueOf(row[x]!))));
    const fits = mapped.every((value) => value !== null);
    notes.push(`${letters(x)} ${type}${fits ? '' : ', then text'}`);
    // A date's column with text in it keeps its dates as dates, spelled as text.
    mapped.forEach((value, y) => {
      if (y >= under && cells[y]![x] !== '') cells[y]![x] = fits ? value! : value === null ? cells[y]![x]! : `t:${valueOf(value)}`;
    });
  }
  return { cells, from: 0, header, note: notes.join('; ') };
}
const valueOf = (cell: Cell) => cell.slice(2);
/** A cell's text under the type its column was probed as, null where it isn't one. */
function convert(type: string, text: string): Cell | null {
  if (type === 'VARCHAR') return `t:${text}`;
  if (type === 'BOOLEAN') return text === '1' ? 'b:true' : text === '0' ? 'b:false' : null;
  const number = text.trim() === '' ? NaN : Number(text);
  if (Number.isNaN(number)) return null;
  if (type === 'DOUBLE') return `n:${text}`;
  const stamp = new Date(Math.round((number - 25569) * 86_400_000)).toISOString();
  const time = stamp.slice(11, 23).replace('.000', '');
  if (type === 'DATE') return `d:${stamp.slice(0, 10)}`;
  if (type === 'TIME') return `h:${time}`;
  return `s:${stamp.slice(0, 10)} ${time}`;
}

for (const browser of browsers) {
  const engine = browser === 'native' ? await native() : await inBrowser(browser);
  try {
    const about = await engine.ask("SELECT version() || ', ' || (SELECT string_agg(extension_name || ' ' || extension_version, ', ') FROM duckdb_extensions() WHERE loaded)");
    console.log(`\n════ ${browser}: ${'value' in about ? about.value : about.error}`);
    for (const [name, expected] of Object.entries(CASES)) {
      if ((only && !only.test(name)) || !existsSync(join(DIR, name))) continue;
      const file = await engine.register(name, readFileSync(join(DIR, name)));
      if (!quiet) console.log(`\n${name}${expected.also ? ` (${expected.also})` : ''}`);
      for (const way of ways) {
        const answer = await read(engine, way, file, name, expected);
        if ('error' in answer) {
          if (!quiet) console.log(`  ${way.padEnd(11)} REFUSED ${answer.error.split('\n').filter(Boolean).slice(0, 2).join(' / ').slice(0, 260)}`);
          record({ browser, name, way, error: answer.error });
          continue;
        }
        const verdict = judge(expected, answer.cells, answer.from, answer.header);
        const [first, ...rest] = print(verdict);
        if (!quiet) console.log([`  ${way.padEnd(11)} ${first}${answer.note ? ` [${answer.note}]` : ''}`, ...rest.map((line) => `    ${line}`)].join('\n'));
        record({ browser, name, way, note: answer.note, ...verdict });
      }
    }
  } finally {
    await engine.close();
  }
}
console.log(`\n${out}`);
