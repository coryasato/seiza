// An export on native DuckDB: each case a view, as the crate writes its
// export and its SQL text (`crate/src/export/check.rs`'s ignored test
// `print_export_checks`), over GCAT and the test files. For each case and
// each format, this runs what the view built (its `setup`), its `COPY` to a
// file, and holds:
//
// - the file read back against the view's rows read directly (`rows`), row
//   for row in order: a CSV every field as text (an empty field NULL, `""`
//   an empty string), a Parquet file by value with its types; the CSV's
//   header and the Parquet file's names are the view's headers (`labels`),
//   and the Parquet file's codec is zstd;
// - the copied `SELECT` (`as_sql`), run over the same source file by its
//   name, against the same rows: the same multiset, and the same order
//   where the view's order is total (`total`; a sort of a file's rows
//   leaves its ties in no promised order);
//   A workbook's sheet's (`sheet.parquet`, its kinds of column) reads a
//   Parquet file that its comment says to export first: written by the
//   crate's own `COPY` (`exported`) under the name the SQL reads, for a
//   sheet named with a line's end and a pattern's brackets;
// - the estimate against the size written (`sample` and `header` for a
//   CSV; `footer`'s kept columns by the share of rows for a Parquet file of
//   a Parquet file's own rows): printed for every case, and failed outside
//   0.7 to 1.5 for a CSV over 100 kB (the routes' measurement ran 0.95 to 1.31) and
//   0.5 to 1.5 for a Parquet file over a megabyte (0.59 to 1.12);
// - the JSONL file's every line parsed by `JSON.parse`, its keys the view's
//   headers in order and its values the view's rows, each number by its
//   digits (`context.source`), a view with no rows 0 bytes, and two
//   estimates against its size: the writer's own lines over the first rows
//   (0.9 to 1.15, over 100 kB), and the one measured from the rows a table
//   holds, as a remote file's is (0.9 to 1.6 for any size over 2 kB: never
//   much under, since it decides the room), or none where a value was cut;
// - the rows a workbook is written of (`sheet`), row for row, as text;
// - what a row holds in memory (`export/width.rs`), its query run over every
//   type: a count of the rows sampled and no NULL, and of the embeddings,
//   the bytes and the lists' values counted by hand (a few values' too, a
//   blob's its own bytes); the footer's figure of the same, and of a file
//   whose later row groups are wider, theirs; and what its texts and nested
//   values hold in a sort's copy, over every type too, and of the
//   embeddings by hand, in the footer's average beside it;
// - the Parquet file written in smaller row groups, as wide rows are: its
//   rows in the same order, none of its groups past the size asked by a
//   vector.
//
// Then the writer alone (`VALUES`): a value of each type, at the top and
// inside a list, a struct, a map, and a union, through its own `COPY`, the
// file's text against the line written here by hand.
//
// The test files it writes itself (in a folder of the system's temp
// directory, listed at the end and never deleted): `odd.parquet`, values a
// CSV writes oddly (NULL beside an empty string, a cell that starts with
// `=`, a quote, a comma, a line end, a decimal's zeros, a zoned time, an
// infinite date, NaN and infinity), `odd.csv`, NULL beside an empty
// string in a CSV, and `r[1].parquet`, `odd.parquet`'s rows under a name
// DuckDB would read as a pattern, beside `r1.parquet`, which it matches; and
// `types.parquet`, a column of each type under names JSON escapes. The CSV
// fixtures are `fixtures-src/read/`'s, the JSON Lines files
// `fixtures-src/jsonl/`'s (nested values, read as the load reads them), and
// the nested Parquet files `drop/`'s.
//
// Run: just tycho export-check (needs data/gcat.parquet: `just tycho data`;
// and `just tycho nested-files nested- embeddings`).

import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DuckDBInstance } from '@duckdb/node-api';
import { Digits, iso, NUMBER, parsed, WORDS, zeroed } from './jsonl-lines.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
const GCAT = join(HERE, 'gcat.parquet');
const READ = join(HERE, 'fixtures-src', 'read');
const JSONL = join(HERE, 'fixtures-src', 'jsonl');
const DROP = join(HERE, 'drop');
const NESTED = { nested_typed: 'nested-typed', nested_lists: 'nested-lists', nested_text: 'nested-text', nested_long: 'nested-long', embeddings: 'embeddings' };
for (const name of Object.values(NESTED)) {
  if (existsSync(join(DROP, `${name}.parquet`))) continue;
  console.log(`data/drop/${name}.parquet isn't there: just tycho nested-files nested- embeddings`);
  process.exit(1);
}

const db = await DuckDBInstance.create(':memory:');
const connection = await db.connect();
type Cell = string | number | boolean | null;
const rows = async (sql: string): Promise<Cell[][]> =>
  (await connection.runAndReadAll(sql)).getRows().map((row) => row.map((cell) => (typeof cell === 'bigint' ? Number(cell) : (cell as Cell))));
const one = async (sql: string): Promise<Cell> => (await rows(sql))[0]?.[0] ?? null;
const literal = (text: string): string => `'${text.replaceAll("'", "''")}'`;

// One thread, so a scan's order is its file's; times in UTC, as
// DuckDB-Wasm (with no ICU) writes them.
await connection.run("SET threads = 1; SET TimeZone = 'UTC'");

const dir = mkdtempSync(join(tmpdir(), 'tycho-export-check-'));
const ODD = join(dir, 'odd.parquet');
const ODD_CSV = join(dir, 'odd.csv');
await connection.run(`COPY (
  SELECT * FROM (VALUES
    (1, NULL, NULL::DECIMAL(10,2), NULL::TIMESTAMPTZ, NULL::DATE, NULL::DOUBLE),
    (2, '', 1.50, '2024-03-05 12:34:56.789+00'::TIMESTAMPTZ, '2024-03-05'::DATE, 'nan'::DOUBLE),
    (3, '=1+1', 0.10, '2024-03-05 00:00:00+00'::TIMESTAMPTZ, 'infinity'::DATE, 'inf'::DOUBLE),
    (4, 'say "hi", then
leave', -2.00, NULL, '1999-12-31'::DATE, -0.5),
    (5, '+1', 3.25, NULL, NULL, 1e300),
    (6, '-x', NULL, NULL, NULL, NULL),
    (7, '@a', NULL, NULL, NULL, NULL)
  ) AS t(id, "text, quoted", amount, "at", "day", ratio)
) TO ${literal(ODD)} (FORMAT parquet)`);
writeFileSync(ODD_CSV, 'a,b\n1,\n2,""\n3,x\n');
// A name DuckDB reads as a pattern, `r[1].parquet`, beside `r1.parquet`,
// which the pattern matches, of fewer rows: the copied SQL must read the
// first. What the view built reads the same rows under a plain name
// (`own.parquet`), as the app reads a file under a name of its own.
const BRACKETED = join(dir, 'r[1].parquet');
const OWN = join(dir, 'own.parquet');
await connection.run(`COPY (SELECT * FROM read_parquet(${literal(ODD)})) TO ${literal(OWN)} (FORMAT parquet)`);
await connection.run(`COPY (SELECT * FROM read_parquet(${literal(ODD)})) TO ${literal(BRACKETED)} (FORMAT parquet)`);
await connection.run(`COPY (SELECT * FROM read_parquet(${literal(ODD)}) WHERE id < 4) TO ${literal(join(dir, 'r1.parquet'))} (FORMAT parquet)`);

// A row of each type's ordinary value, one of its odd one, and one of NULLs,
// under names JSON escapes. `made` is a JSON column as Python's
// `json.dumps(indent=2)` and Windows' line ends leave one, with digits a
// parse would respell.
const TYPES = join(dir, 'types.parquet');
await connection.run(`COPY (
  SELECT * FROM (VALUES
    (1::BIGINT, 1.10::DECIMAL(9,2), 0.5::DECIMAL(2,2), 0.8116034::FLOAT, 1e20::DOUBLE, true, 'plain', DATE '2026-01-05', TIMESTAMP '2026-01-05 08:30:00.123', TIMESTAMPTZ '2026-01-05 08:30:00+02', TIME '08:30:00', 'x'::BLOB, '6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11'::UUID, 12345678901234567890123::HUGEINT, '{\r\n  "a": 1.10,\n  "b": [10.50, -0]\n}'::JSON),
    (-9223372036854775807, -2.00, -0.05, 'inf', 'nan', false, 'say "hi"\\' || chr(10) || chr(9) || chr(1) || 'é😀', 'infinity', 'infinity', '-infinity', '00:00:00', '\\xAA\\x00'::BLOB, NULL, -1, '"text"'),
    (0, 0.00, 0.00, '-inf', '-inf', NULL, '', '-infinity', '-infinity', 'infinity', NULL, ''::BLOB, NULL, 0, 'null'),
    (NULL, NULL, NULL, 'nan', '-0.0', NULL, 'null', '0044-03-15 (BC)', '0044-03-15 (BC) 10:00:00', '2026-01-05 00:00:00+00', NULL, NULL, NULL, NULL, '[]'),
    (NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL)
  ) AS t(id, price, "a ""share"" of", ratio, "back\\slash", ok, "line
end", "day", "at", zoned, "clock", bytes, uuid, "é, 😀", made)
) TO ${literal(TYPES)} (FORMAT parquet)`);

// The kinds of column a workbook's sheet has, each with an empty cell, an
// empty text beside one.
const SHEET = join(dir, 'sheet.parquet');
await connection.run(`COPY (
  SELECT * FROM (VALUES
    ('North', DATE '2026-01-05', 120.5::DOUBLE, 4::BIGINT, TIME '08:30:00', INTERVAL '26 hours 5 minutes', TIMESTAMP '2026-01-05 08:30:00', true),
    ('South', DATE '2026-01-06', -0.25, 7, TIME '08:30:00', INTERVAL '45 minutes', TIMESTAMP '2026-01-06 00:00:00', false),
    ('', DATE '2026-01-07', NULL, -9007199254740991, TIME '23:59:59.5', NULL, NULL, NULL),
    ('West', DATE '2026-01-08', 1e15, 0, NULL, INTERVAL '1 second', TIMESTAMP '1905-04-30 12:00:00.25', true),
    (NULL, NULL, 42, NULL, TIME '00:00:00', INTERVAL '90 minutes', TIMESTAMP '2026-01-09 10:00:00', false)
  ) AS t(region, due, amount, units, "at", took, seen, ok)
) TO ${literal(SHEET)} (FORMAT parquet)`);

/** A file's columns and rows, as `DESCRIBE` and a count read them. */
async function describe(from: string): Promise<{ columns: [string, string][]; rows: number }> {
  const columns = (await rows(`DESCRIBE SELECT * FROM ${from}`)).map((row) => [String(row[0]), String(row[1])] as [string, string]);
  const count = Number(await one(`SELECT count(*) FROM ${from}`));
  return { columns, rows: count };
}
/** A CSV's columns as Tycho ended with them, written here. */
async function csvFile(path: string, columns: [string, string][]): Promise<{ path: string; columns: [string, string][]; rows: number }> {
  const options = `header = true, auto_detect = false, columns = {${columns.map(([name, type]) => `${literal(name)}: ${literal(type)}`).join(', ')}}`;
  const count = Number(await one(`SELECT count(*) FROM read_csv(${literal(path)}, ${options}${path.includes('day-first') ? ", dateformat = '%d/%m/%Y', timestampformat = '%d/%m/%Y %H:%M:%S'" : ''})`));
  return { path, columns, rows: count };
}

/** A JSON Lines file's columns as Tycho's sniff of a first chunk reads them. */
async function jsonlFile(path: string): Promise<{ path: string; columns: [string, string][]; rows: number }> {
  return { path, ...(await describe(`read_json(${literal(path)}, format = 'newline_delimited', records = true, map_inference_threshold = -1, sample_size = -1)`)) };
}

const files = {
  gcat: { path: GCAT, ...(await describe(`read_parquet(${literal(GCAT)})`)) },
  odd: { path: ODD, ...(await describe(`read_parquet(${literal(ODD)})`)) },
  bracketed: { path: BRACKETED, read: OWN, ...(await describe(`read_parquet(${literal(OWN)})`)) },
  // Its zeros kept as text: a postal code, a delta, a serial.
  zeros: await csvFile(join(READ, 'zeros.csv'), [
    ['order_id', 'VARCHAR'], ['postal_code', 'VARCHAR'], ['amount', 'DOUBLE'], ['city', 'VARCHAR'], ['units', 'BIGINT'],
    ['flag', 'BIGINT'], ['ratio', 'DOUBLE'], ['delta', 'VARCHAR'], ['sci', 'DOUBLE'], ['serial', 'VARCHAR'],
  ]),
  dates: await csvFile(join(READ, 'dates-day-first.csv'), [
    ['invoice', 'VARCHAR'], ['issued', 'DATE'], ['paid_at', 'TIMESTAMP'], ['total', 'DOUBLE'],
  ]),
  odd_csv: await csvFile(ODD_CSV, [['a', 'BIGINT'], ['b', 'VARCHAR']]),
  // Sniffed as Tycho sniffs a first chunk: the crate reads its columns.
  lines_text: await jsonlFile(join(JSONL, 'nested-text.jsonl')),
  lines_lists: await jsonlFile(join(JSONL, 'nested-lists.jsonl')),
  types: { path: TYPES, ...(await describe(`read_parquet(${literal(TYPES)})`)) },
  sheet: { path: SHEET, ...(await describe(`read_parquet(${literal(SHEET)})`)) },
  ...Object.fromEntries(
    await Promise.all(
      Object.entries(NESTED).map(async ([key, name]) => {
        const path = join(DROP, `${name}.parquet`);
        return [key, { path, ...(await describe(`read_parquet(${literal(path)})`)) }] as const;
      }),
    ),
  ),
};
const filesJson = join(dir, 'files.json');
writeFileSync(filesJson, JSON.stringify(files));

/** What the crate's ignored test `test` prints, a JSON value a line, checked
 *  against its closing count. */
function printed(test: string, env: Record<string, string>): Record<string, unknown>[] {
  const output = execFileSync('cargo', ['test', '-q', '-p', 'tycho', test, '--', '--ignored', '--nocapture'], {
    encoding: 'utf8',
    env: { ...process.env, ...env },
    maxBuffer: 1 << 30,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  const lines = output.split('\n').filter((line) => line.startsWith('{')).map((line) => JSON.parse(line) as Record<string, unknown>);
  const last = lines.pop();
  if (!last || last.cases !== lines.length) {
    console.log(`FAIL  ${test} printed ${lines.length} cases and ${last && 'cases' in last ? `said ${String(last.cases)}` : 'no count'}: it stopped partway (read cargo's output)`);
    process.exit(1);
  }
  return lines;
}
interface Case {
  case: string;
  setup: string[];
  copy: Record<'csv' | 'parquet' | 'jsonl', string>;
  rows: string;
  /** The rows a workbook is written of. */
  sheet: string;
  labels: string[];
  types: string[];
  as_sql: string;
  /** The `COPY` of the Parquet file a sheet's SQL reads, run before it; null for any other file's. */
  exported: string | null;
  total: boolean;
  sample: string;
  header: number;
  lines_sample: string;
  width: string;
  copied: string;
  /** Its `COPY` to Parquet in row groups of 2,048 rows. */
  cut: string;
  /** The query that counts the values written as text, three a column that
   *  can hold one; null for none. */
  texts: string | null;
  text_columns: string[];
  /** Each nested column's type with every leaf text; null for a flat one. */
  text_types: (string | null)[];
  page: string;
  footer: string | null;
  kept: string[];
  source_rows: number;
}
const cases = printed('print_export_checks', { TYCHO_EXPORT_FILES: filesJson }) as unknown as Case[];

let failed = 0;
const fail = (what: string): void => {
  failed += 1;
  console.log(`FAIL  ${what}`);
};
/** Rows `a` and `b` (each a numbered relation, `i` first) differ: how many each way. */
async function differ(a: string, b: string): Promise<[number, number]> {
  const left = Number(await one(`SELECT count(*) FROM (SELECT * FROM (${a}) EXCEPT ALL SELECT * FROM (${b}))`));
  const right = Number(await one(`SELECT count(*) FROM (SELECT * FROM (${b}) EXCEPT ALL SELECT * FROM (${a}))`));
  return [left, right];
}
/** `sql`'s rows with each value as text, numbered in their order. */
const asText = (sql: string, n: number): string =>
  `SELECT row_number() OVER () AS i, ${Array.from({ length: n }, (_, at) => `CAST(#${at + 1} AS VARCHAR) AS v${at}`).join(', ')} FROM (${sql})`;
/** The words a line holds, in the order they're counted. */
const SPELLED = ['NaN', 'Infinity', '-Infinity'];
/** Whether `value`, a parsed line's, is DuckDB's text `text` of a value of
 *  `type`; none known (a nested value's leaf), of any type it could be. */
function isText(value: unknown, text: string, type: string | null): boolean {
  if (value instanceof Digits) return (type === null || NUMBER.test(type)) && value.digits === zeroed(text);
  if (typeof value === 'boolean') return (type === null || type === 'BOOLEAN') && String(value) === text;
  if (typeof value !== 'string') return false;
  if (type !== null && NUMBER.test(type)) return value === WORDS[text];
  if (type === 'BOOLEAN') return false;
  if (type !== null) return value === (type.startsWith('TIMESTAMP') ? iso(text) : text);
  return value === text || value === iso(text) || value === WORDS[text];
}
/** Whether two parsed values are one: a `JSON` column's, digit for digit. */
function sameJson(a: unknown, b: unknown): boolean {
  if (a instanceof Digits || b instanceof Digits) return a instanceof Digits && b instanceof Digits && a.digits === b.digits;
  if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object') return a === b;
  const [left, right] = [Object.entries(a), Object.entries(b)];
  return Array.isArray(a) === Array.isArray(b) && left.length === right.length && left.every(([key, value], at) => key === right[at]?.[0] && sameJson(value, right[at]?.[1]));
}
/** Whether `value` is `leaves`, the same nested value with each leaf as
 *  DuckDB's text of it. */
function sameLeaves(value: unknown, leaves: unknown): boolean {
  if (leaves === null || value === null) return leaves === value;
  if (typeof leaves === 'string') return isText(value, leaves, null);
  if (typeof leaves !== 'object' || typeof value !== 'object') return false;
  const [left, right] = [Object.entries(value), Object.entries(leaves)];
  return Array.isArray(value) === Array.isArray(leaves) && left.length === right.length && left.every(([key, each], at) => key === right[at]?.[0] && sameLeaves(each, right[at]?.[1]));
}
/** Adds the words `value`, a parsed line's, holds for DuckDB's `text` of it
 *  (a nested value's: its leaves) to `counts`, one a word. */
function countWords(value: unknown, text: unknown, counts: number[]): void {
  if (typeof text === 'string') {
    if (WORDS[text] !== undefined && WORDS[text] === value) counts[SPELLED.indexOf(value as string)]! += 1;
  } else if (text !== null && value !== null && typeof text === 'object' && typeof value === 'object') {
    for (const [at, each] of Object.values(value).entries()) countWords(each, Object.values(text)[at], counts);
  }
}
/** What's wrong with the JSONL file `path` of case `c`, whose rows are the
 *  table `expected`: the first line that differs; null for none. */
async function wrongLines(path: string, c: Case, expected: string, words: number[][]): Promise<string | null> {
  const written = readFileSync(path, 'utf8').split('\n');
  if (written.pop() !== '') return "its last line doesn't end";
  const values = c.labels.map((_, at) => {
    const column = `#${at + 2}`;
    return c.text_types[at] ? `CAST(to_json(CAST(${column} AS ${c.text_types[at]})) AS VARCHAR)` : `CAST(${column} AS VARCHAR)`;
  });
  const reader = await connection.runAndReadAll(`SELECT ${values.join(', ')} FROM ${expected} ORDER BY i`);
  const want = reader.getRows() as (string | null)[][];
  if (written.length !== want.length) return `${written.length} lines, for ${want.length} rows`;
  for (const [row, line] of written.entries()) {
    let object: Record<string, unknown>;
    try {
      object = parsed(line) as Record<string, unknown>;
    } catch (error) {
      return `line ${row + 1} isn't JSON (${(error as Error).message}): ${line.slice(0, 200)}`;
    }
    const entries = Object.entries(object);
    // An object's keys that are whole numbers come first, whatever their
    // order: none here is one.
    if (entries.length !== c.labels.length || entries.some(([key], at) => key !== c.labels[at])) return `line ${row + 1}'s keys are ${JSON.stringify(entries.map(([key]) => key))}`;
    for (const [at, [key, value]] of entries.entries()) {
      const text = want[row]?.[at] ?? null;
      const same = text === null ? value === null : c.types[at] === 'JSON' ? sameJson(value, parsed(text)) : c.text_types[at] ? sameLeaves(value, JSON.parse(text)) : isText(value, text, c.types[at] ?? '');
      if (c.types[at] !== 'JSON') countWords(value, c.text_types[at] && text !== null ? JSON.parse(text) : text, words[at]!);
      if (!same) return `line ${row + 1}, ${key}: ${JSON.stringify(value)?.slice(0, 200)}, for ${text?.slice(0, 200)}`;
    }
  }
  return null;
}
/** Each case's rows as a page holds them, for the estimate measured there. */
const pages: { types: string[]; labels: string[]; rows: Cell[][] }[] = [];
const sizes: { rows: number; bytes: number }[] = [];
const numbered = (sql: string): string => `SELECT row_number() OVER () AS i, * FROM (${sql})`;

for (const [at, c] of cases.entries()) {
  for (const sql of c.setup) await connection.run(sql);
  const n = c.labels.length;
  // Two headers alike but for case are one name to DuckDB, which writes the
  // second as `x_1` in a CSV and a Parquet file; a JSONL line keeps both.
  const headed = c.labels.map((label, at) => (c.labels.slice(0, at).some((other) => other.toLowerCase() === label.toLowerCase()) ? `${label}_1` : label));
  const viewRows = Number(await one(`SELECT count(*) FROM (${c.rows})`));
  const expected = `export_expected_${at}`;
  await connection.run(`CREATE TABLE ${expected} AS ${numbered(c.rows)}`);
  const said: string[] = [`${viewRows} rows`];

  // The CSV.
  const csv = join(dir, `case-${at}.csv`);
  await connection.run(c.copy.csv.replace(literal('{OUT}'), literal(csv)));
  const csvBytes = statSync(csv).size;
  const header = (await rows(`DESCRIBE SELECT * FROM read_csv(${literal(csv)}, header = true, all_varchar = true, allow_quoted_nulls = false, max_line_size = 16000000)`)).map((row) => String(row[0]));
  if (viewRows > 0 && JSON.stringify(header) !== JSON.stringify(headed)) fail(`${c.case}: the CSV's header is ${JSON.stringify(header)}, not ${JSON.stringify(headed)}`);
  if (viewRows > 0) {
    const got = `SELECT row_number() OVER () AS i, * FROM read_csv(${literal(csv)}, header = true, all_varchar = true, allow_quoted_nulls = false, max_line_size = 16000000)`;
    const [left, right] = await differ(asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n), got);
    if (left || right) fail(`${c.case}: the CSV read back differs from the view's rows (${left} rows only in the view, ${right} only in the file)`);
  } else {
    const text = (await rows(`SELECT content FROM read_text(${literal(csv)})`))[0]?.[0];
    if (typeof text !== 'string' || text.split('\n').filter(Boolean).length !== 1) fail(`${c.case}: a view with no rows wrote more than a header: ${JSON.stringify(text)}`);
  }

  // The Parquet file.
  const parquet = join(dir, `case-${at}.parquet`);
  await connection.run(c.copy.parquet.replace(literal('{OUT}'), literal(parquet)));
  const parquetBytes = statSync(parquet).size;
  const names = (await rows(`DESCRIBE SELECT * FROM read_parquet(${literal(parquet)})`)).map((row) => [String(row[0]), String(row[1])]);
  const types = (await rows(`DESCRIBE ${c.rows}`)).map((row) => [String(row[0]), String(row[1])]);
  if (JSON.stringify(names.map(([name]) => name)) !== JSON.stringify(headed)) fail(`${c.case}: the Parquet file's names are ${JSON.stringify(names.map(([name]) => name))}, not ${JSON.stringify(headed)}`);
  if (JSON.stringify(names.map(([, type]) => type)) !== JSON.stringify(types.map(([, type]) => type))) fail(`${c.case}: the Parquet file's types are ${JSON.stringify(names.map(([, type]) => type))}, not the view's ${JSON.stringify(types.map(([, type]) => type))}`);
  const codecs = (await rows(`SELECT DISTINCT compression FROM parquet_metadata(${literal(parquet)})`)).map((row) => String(row[0]));
  if (viewRows > 0 && (codecs.length !== 1 || codecs[0] !== 'ZSTD')) fail(`${c.case}: the Parquet file's codecs are ${codecs.join(', ')}, not ZSTD`);
  {
    const [left, right] = await differ(asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n), asText(`SELECT * FROM read_parquet(${literal(parquet)})`, n));
    if (left || right) fail(`${c.case}: the Parquet file read back differs from the view's rows (${left} only in the view, ${right} only in the file)`);
  }
  // In smaller row groups, as a view of wide rows is written.
  if (viewRows > 2048) {
    const cut = join(dir, `case-${at}-cut.parquet`);
    await connection.run(c.cut.replace(literal('{OUT}'), literal(cut)));
    const [left, right] = await differ(asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n), asText(`SELECT * FROM read_parquet(${literal(cut)})`, n));
    if (left || right) fail(`${c.case}: in smaller row groups the Parquet file differs from the view's rows (${left} only in the view, ${right} only in the file)`);
    const most = Number(await one(`SELECT max(row_group_num_rows) FROM parquet_metadata(${literal(cut)})`));
    // Under a vector more, where a filter leaves its vectors part full.
    if (most >= 2 * 2048) fail(`${c.case}: its row groups asked for 2,048 rows hold ${most}`);
  }

  // The rows a workbook is written of, before its module has them
  // (`xlsx-write-check.ts` holds what it makes of a value).
  {
    const [left, right] = await differ(asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n), asText(c.sheet, n));
    if (left || right) fail(`${c.case}: a workbook's rows differ from the view's (${left} only in the view, ${right} only in the workbook)`);
  }

  // The JSONL file.
  const jsonl = join(dir, `case-${at}.jsonl`);
  await connection.run(c.copy.jsonl.replace(literal('{OUT}'), literal(jsonl)));
  const jsonlBytes = statSync(jsonl).size;
  if (viewRows === 0 ? jsonlBytes !== 0 : jsonlBytes === 0) fail(`${c.case}: ${viewRows} rows are a JSONL file of ${jsonlBytes} B`);
  const words = c.labels.map(() => [0, 0, 0]);
  const wrong = viewRows === 0 ? null : await wrongLines(jsonl, c, expected, words);
  if (wrong) fail(`${c.case}: the JSONL file: ${wrong}`);
  // The values it has written as text, counted by the crate's query, against
  // the words its lines hold.
  const some = (counts: [string, number[]][]): string => JSON.stringify(counts.filter(([, each]) => each.some((n) => n > 0)));
  const counted = c.texts ? ((await rows(c.texts))[0] ?? []).map(Number) : [];
  const [asked, held] = [some(c.text_columns.map((label, at) => [label, counted.slice(at * 3, at * 3 + 3)])), some(c.labels.map((label, at) => [label, words[at]!]))];
  if (!wrong && asked !== held) fail(`${c.case}: counted as written as text ${asked}, the file has ${held}`);
  if (held !== '[]') said.push(`written as text (NaN, Infinity, -Infinity) ${held}`);
  pages.push({ types: c.types, labels: c.labels, rows: (await connection.runAndReadAll(c.page)).getRows() as Cell[][] });
  sizes.push({ rows: viewRows, bytes: jsonlBytes });

  // The copied SQL, over the source file by its name; a sheet's, over the
  // Parquet file its comment says to export first.
  try {
    if (c.exported) await connection.run(c.exported);
    const copied = Number(await one(`SELECT count(*) FROM (${c.as_sql})`));
    if (copied !== viewRows) fail(`${c.case}: the copied SQL gives ${copied} rows, the view ${viewRows}`);
    const ordered = c.total ? asText(c.as_sql, n) : `SELECT 0 AS i, * EXCLUDE (i) FROM (${asText(c.as_sql, n)})`;
    const view = c.total ? asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n) : `SELECT 0 AS i, * EXCLUDE (i) FROM (${asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n)})`;
    const [left, right] = await differ(view, ordered);
    if (left || right) fail(`${c.case}: the copied SQL's rows differ from the view's${c.total ? ' (in order)' : ''} (${left} only in the view, ${right} only in the copy)`);
    if (!c.total) {
      // A sort's column in the same order, its ties aside.
      const sortOrder = async (sql: string): Promise<string> => JSON.stringify(await rows(`SELECT v::VARCHAR FROM (SELECT row_number() OVER () AS i, ${c.as_sql.match(/ORDER BY "([^"]+)"/)?.[1] ? `"${c.as_sql.match(/ORDER BY "([^"]+)"/)?.[1]}"` : 'NULL'} AS v FROM (${sql})) ORDER BY i`));
      if ((await sortOrder(c.as_sql)) !== (await sortOrder(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`))) fail(`${c.case}: the copied SQL's sort column runs in another order`);
    }
  } catch (error) {
    fail(`${c.case}: the copied SQL fails: ${(error as Error).message.split('\n')[0]}`);
  }

  // The estimates.
  const [sample] = await rows(c.sample);
  const [sampled, bytes] = [Number(sample?.[0]), Number(sample?.[1])];
  const csvEstimate = sampled === 0 ? c.header : c.header + Math.round((bytes / sampled) * viewRows);
  const csvRatio = csvEstimate / csvBytes;
  said.push(`CSV ${csvBytes} B, estimated ${csvEstimate} (${csvRatio.toFixed(2)})`);
  if (csvBytes > 100_000 && (csvRatio < 0.7 || csvRatio > 1.5)) fail(`${c.case}: the CSV's estimate is ${csvRatio.toFixed(2)} of its size`);
  {
    const [lines] = await rows(c.lines_sample);
    const estimate = Number(lines?.[0]) === 0 ? 0 : Math.round((Number(lines?.[1]) / Number(lines?.[0])) * viewRows);
    const ratio = estimate / jsonlBytes;
    said.push(`JSONL ${jsonlBytes} B, estimated ${estimate}${jsonlBytes ? ` (${ratio.toFixed(2)})` : ''}`);
    if (jsonlBytes > 100_000 && (ratio < 0.9 || ratio > 1.15)) fail(`${c.case}: the JSONL file's estimate is ${ratio.toFixed(2)} of its size`);
    if (viewRows <= 2048 && estimate !== jsonlBytes) fail(`${c.case}: the JSONL file's estimate is ${estimate} B of ${jsonlBytes}, every row sampled`);
  }
  // What a row holds in memory, which a Parquet export's reserve goes by.
  const [width] = await rows(c.width);
  const [measured, wide, items] = (width ?? []).map(Number);
  if (measured !== Math.min(viewRows, 2048) || !Number.isInteger(wide) || !Number.isInteger(items)) fail(`${c.case}: a row's width answered ${JSON.stringify(width)}`);
  const [copied] = await rows(c.copied);
  const [every, varying] = (copied ?? []).map(Number);
  if (every !== viewRows || !Number.isInteger(varying)) fail(`${c.case}: a sorted row's width answered ${JSON.stringify(copied)}`);
  if (c.case.startsWith('embeddings, ')) {
    // The label is under 12 characters, held in its header.
    const sorted = viewRows * (16 + 16 + 768 * 4);
    if (varying !== sorted) fail(`${c.case}: its texts and lists hold ${varying} B in a sort's copy, by hand ${sorted}`);
    // The id's 8 bytes, the label's header and text, and the list's header
    // and 768 floats of 4.
    const labels = Number(await one(`SELECT sum(strlen(label)) FROM ${expected}`));
    const byHand = [viewRows * (8 + 16 + 16 + 768 * 4) + labels, viewRows * 768];
    if (wide !== byHand[0] || items !== byHand[1]) fail(`${c.case}: its rows hold ${wide} B and ${items} values, by hand ${byHand.join(' and ')}`);
  }
  if (c.footer) {
    const footer = await rows(c.footer);
    if (c.case.startsWith('embeddings, ')) {
      const [, , values, held, mean] = footer.find(([name]) => String(name).startsWith('embedding, ')) ?? [];
      if (Number(values) !== 768 || Number(held) !== 768 * 4 || Number(mean) !== 768 * 4) fail(`${c.case}: its footer has ${values} values, ${held} B a row, and ${mean} on average, by hand 768 and 3072`);
    }
    if (c.case === 'gcat, all rows') {
      // Short texts for three row groups, then one of 1,024 characters: a
      // row is as wide as the last group's, not as the file's average.
      const late = join(dir, 'late.parquet');
      await connection.run(`COPY (SELECT CASE WHEN i < 15360 THEN 'x' ELSE array_to_string(list_transform(range(32), lambda n: md5((i * 100 + n)::VARCHAR)), '') END AS t FROM range(20480) r(i)) TO ${literal(late)} (FORMAT parquet, ROW_GROUP_SIZE 5120)`);
      const [, , , held, mean, page] = (await rows(c.footer.replaceAll(literal(GCAT), literal(late))))[0] ?? [];
      if (!(Number(held) >= 1_040 && Number(held) < 1_100)) fail(`a file whose last row group is wide: ${held} B a row, not its 1,040`);
      // A group is one page, as DuckDB writes it, its rows whole vectors:
      // 6,144. The third's hold the most, half of them short and half wide,
      // each text after its length's 4 bytes.
      const most = 3_072 * 1_028 + 3_072 * 5;
      if (!(Number(page) >= most && Number(page) < most + 100)) fail(`a file whose last rows are wide: a page of ${page} B, not its ${most}`);
      // A sort's copy holds every row: a quarter of them wide.
      if (!(Number(mean) >= 268 && Number(mean) < 290)) fail(`a file whose last row group is wide: ${mean} B a row on average, not its 272`);
    }
    // A nested column's leaves (`a, list, element`) with it, as `Footer` has them.
    const kept = footer.filter(([name]) => c.kept.some((column) => String(name) === column || String(name).startsWith(`${column}, `))).reduce((sum, [, size]) => sum + Number(size), 0);
    const estimate = c.source_rows ? Math.round((kept * viewRows) / c.source_rows) : 0;
    const ratio = estimate / parquetBytes;
    said.push(`Parquet ${parquetBytes} B, estimated ${estimate} (${ratio.toFixed(2)})`);
    if (parquetBytes > 1_000_000 && (ratio < 0.5 || ratio > 1.5)) fail(`${c.case}: the Parquet file's estimate is ${ratio.toFixed(2)} of its size`);
  } else {
    said.push(`Parquet ${parquetBytes} B, no estimate`);
  }
  console.log(`ok    ${c.case}: ${said.join('; ')}`);
}

// The size measured from the rows a table holds.
const pagesJson = join(dir, 'pages.json');
writeFileSync(pagesJson, JSON.stringify(pages));
const held = printed('print_held_estimates', { TYCHO_EXPORT_PAGES: pagesJson }) as { held: [number, number] | null }[];
for (const [at, { held: measured }] of held.entries()) {
  const [c, size, page] = [cases[at], sizes[at], pages[at]];
  if (!c || !size || !page) continue;
  const cut = page.rows.some((row) => row.some((cell, column) => /[\])]$|^JSON$/.test(page.types[column] ?? '') && !/^(DECIMAL|ENUM)\([^\]]*\)$/.test(page.types[column] ?? '') && typeof cell === 'string' && [...cell].length > 10_000));
  if ((measured === null) !== cut) fail(`${c.case}: ${cut ? 'a value was cut, and its rows held were measured' : "nothing was cut, and its rows held weren't measured"}`);
  if (!measured) {
    console.log(`ok    ${c.case}: not measured from the rows held, a value cut`);
    continue;
  }
  const estimate = measured[0] === 0 ? 0 : Math.round((measured[1] / measured[0]) * size.rows);
  const ratio = estimate / size.bytes;
  if (size.bytes) console.log(`ok    ${c.case}: measured from the rows held, ${estimate} B (${ratio.toFixed(2)})`);
  if (size.bytes > 2_000 && (ratio < 0.9 || ratio > 1.6)) fail(`${c.case}: measured from the rows held, ${ratio.toFixed(2)} of its size`);
}

/** A value in SQL, the line it is written as after `{"v":`, and its type
 *  where that isn't what DuckDB says. */
const VALUES: [string, string, string?][] = [
  ['1::TINYINT', '1'], ['NULL::INTEGER', 'null'], ['18446744073709551615::UBIGINT', '18446744073709551615'],
  ['340282366920938463463374607431768211455::UHUGEINT', '340282366920938463463374607431768211455'],
  ['1.10::DECIMAL(9,2)', '1.10'], ['0.5::DECIMAL(2,2)', '0.50'], ['-0.05::DECIMAL(2,2)', '-0.05'], ['NULL::DECIMAL(2,2)', 'null'],
  ['0.8116034::FLOAT', '0.8116034'], ['1::DOUBLE', '1.0'], ["'-0.0'::DOUBLE", '-0.0'], ['1e300::DOUBLE', '1e+300'], ['1e-7::DOUBLE', '1e-07'], ['NULL::DOUBLE', 'null'],
  ...['FLOAT', 'DOUBLE'].flatMap((type): [string, string][] => [[`'nan'::${type}`, '"NaN"'], [`'-nan'::${type}`, '"NaN"'], [`'inf'::${type}`, '"Infinity"'], [`'-inf'::${type}`, '"-Infinity"']]),
  ['true', 'true'], ['false', 'false'], ['NULL::BOOLEAN', 'null'],
  ["'nan'", '"nan"'], ["'null'", '"null"'], ["''", '""'], ['NULL::VARCHAR', 'null'],
  [String.raw`'a"b\c' || chr(10) || chr(13) || chr(9) || chr(1) || 'é😀'`, String.raw`"a\"b\\c\n\r\t\u0001é😀"`],
  ["DATE '2026-01-05'", '"2026-01-05"'], ["'infinity'::DATE", '"infinity"'], ["'-infinity'::DATE", '"-infinity"'], ['NULL::DATE', 'null'],
  ["TIMESTAMP '2026-01-05 08:30:00'", '"2026-01-05T08:30:00"'], ["TIMESTAMP '2026-01-05 08:30:00.123456'", '"2026-01-05T08:30:00.123456"'],
  ["'infinity'::TIMESTAMP", '"infinity"'], ["'-infinity'::TIMESTAMP", '"-infinity"'], ['NULL::TIMESTAMP', 'null'],
  ["'2026-01-05 08:30:00'::TIMESTAMP_S", '"2026-01-05T08:30:00"'], ["'2026-01-05 08:30:00.5'::TIMESTAMP_MS", '"2026-01-05T08:30:00.5"'], ["'2026-01-05 08:30:00.123456789'::TIMESTAMP_NS", '"2026-01-05T08:30:00.123456789"'],
  ["TIMESTAMP '0044-03-15 (BC) 10:00:00'", '"0044-03-15 (BC) 10:00:00"'],
  ["TIMESTAMPTZ '2026-01-05 08:30:00+02'", '"2026-01-05T06:30:00Z"'], ["TIMESTAMPTZ '2026-01-05 08:30:00.25+00'", '"2026-01-05T08:30:00.25Z"'], ["'infinity'::TIMESTAMPTZ", '"infinity"'], ['NULL::TIMESTAMPTZ', 'null'],
  ["TIME '08:30:00.5'", '"08:30:00.5"'], [String.raw`'\xAA\x00Az'::BLOB`, String.raw`"\\xAA\\x00Az"`], ["'6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11'::UUID", '"6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11"'],
  ['INTERVAL 3 DAY', '"3 days"'], ["'a, b'::ENUM('a, b', 'it''s')", '"a, b"'], ["'101'::BIT", '"101"'],
  // A JSON column's own text, its line breaks made spaces.
  [`'{"a": 1.10, "b": 1E5, "c": -0}'::JSON`, '{"a": 1.10, "b": 1E5, "c": -0}'],
  [String.raw`('{' || chr(13) || chr(10) || '  "a": "x\ny"' || chr(10) || '}')::JSON`, String.raw`{    "a": "x\ny" }`],
  ["'null'::JSON", 'null'], ['NULL::JSON', 'null'], [`'"NaN"'::JSON`, '"NaN"'],
  // Not strict JSON, as the file had it: the one such line.
  [`'{"score": NaN, "best": -Infinity, "tags": [1, 2, ]}'::JSON`, '{"score": NaN, "best": -Infinity, "tags": [1, 2, ]}'],
  // Text a Parquet file's JSON column can hold that isn't JSON.
  [`'not "json"'`, String.raw`"not \"json\""`, 'JSON'], ["''", '""', 'JSON'], [`'{"a":1} {"a":2}'`, String.raw`"{\"a\":1} {\"a\":2}"`, 'JSON'],
  // Nested, by the same rules.
  ["['1.5', 'nan', '-nan', 'inf', '-inf', NULL]::DOUBLE[]", '[1.5,"NaN","NaN","Infinity","-Infinity",null]'], ['[0.25, 1]::FLOAT[2]', '[0.25,1.0]'],
  ['[]::DOUBLE[]', '[]'], ['NULL::DOUBLE[]', 'null'], ['[NULL]::INTEGER[]', '[null]'], ["[['a', NULL], [], NULL]::VARCHAR[][]", '[["a",null],[],null]'],
  [`{'a b': 1, 'B"q': 'x, y', 'none': NULL::VARCHAR, 'in': {'f': 'inf'::DOUBLE, 'd': 0.5::DECIMAL(1,1)}}`, String.raw`{"a b":1,"B\"q":"x, y","none":null,"in":{"f":"Infinity","d":0.5}}`],
  ['NULL::STRUCT(a INTEGER)', 'null'], ["{'a': NULL::STRUCT(b DOUBLE)}", '{"a":null}'],
  ["[{'role': 'user', 'at': TIMESTAMP '2026-01-05 08:30:00'}, NULL]", '[{"role":"user","at":"2026-01-05T08:30:00"},null]'],
  ["{'d': 'infinity'::DATE, 'z': TIMESTAMPTZ '2026-01-05 08:30:00+00', 'j': '[NaN,1.10]'::JSON}", '{"d":"infinity","z":"2026-01-05T08:30:00Z","j":[NaN,1.10]}'],
  [`MAP {'k': 'nan'::DOUBLE, 'q"': NULL}`, String.raw`{"k":"NaN","q\"":null}`], ['MAP {2: [1], 10: []}', '{"2":[1],"10":[]}'], ["MAP {{'k': 1}: 2}", `{"{'k': 1}":2}`],
  ['MAP {}::MAP(VARCHAR, INTEGER)', '{}'], ['NULL::MAP(VARCHAR, INTEGER)', 'null'], ["[MAP {'a': [{'x': 'nan'::FLOAT}]}]", '[{"a":[{"x":"NaN"}]}]'],
  ['union_value(n := 2)::UNION(n INTEGER, s VARCHAR)', '{"n":2}'], ["union_value(s := 'x')::UNION(n INTEGER, s VARCHAR)", '{"s":"x"}'],
  ['union_value(n := NULL::INTEGER)::UNION(n INTEGER, s VARCHAR)', '{"n":null}'], ['NULL::UNION(n INTEGER, s VARCHAR)', 'null'],
  // A value that says its own type, by it; a shape, its text.
  ["{'a': 1, 'b': ['x', NULL]}::VARIANT", '{"a":1,"b":["x",null]}'], ["'x'::VARIANT", '"x"'], ['1.5::DOUBLE::VARIANT', '1.5'], ['NULL::VARIANT', 'null'],
  // Inside a nested value, too.
  ["{'v': {'a': 1}::VARIANT, 'n': 2}", '{"v":{"a":1},"n":2}'], ["[2::VARIANT, 'x'::VARIANT, NULL]", '[2,"x",null]'], ["MAP {'k': [1.5, 2]::VARIANT}", '{"k":[1.5,2.0]}'],
  // A number that is all of one keeps its digits, where `to_json` spells a
  // decimal as a double; the words are quoted at any depth, never in a text.
  ['12345678901234567.89::DECIMAL(19,2)::VARIANT', '12345678901234567.89'], ['(-.50)::DECIMAL(2,2)::VARIANT', '-0.50'], ['0.1::FLOAT::VARIANT', '0.1'], ['1e300::DOUBLE::VARIANT', '1e+300'],
  ["'nan'::DOUBLE::VARIANT", '"NaN"'], ["'-nan'::DOUBLE::VARIANT", '"NaN"'], ["'inf'::FLOAT::VARIANT", '"Infinity"'], ["'-inf'::DOUBLE::VARIANT", '"-Infinity"'],
  ["{'v': 12345678901234567.89::DECIMAL(19,2)::VARIANT, 'l': ['nan'::DOUBLE::VARIANT, NULL]}", '{"v":12345678901234567.89,"l":["NaN",null]}'],
  [String.raw`{'NaN': ['inf'::DOUBLE, 'inf'::DOUBLE, '-inf'::DOUBLE, 'nan'::DOUBLE], 't': 'x"NaN, -Infinity\'}::VARIANT`, String.raw`{"NaN":["Infinity","Infinity","-Infinity","NaN"],"t":"x\"NaN, -Infinity\\"}`],
  ["MAP {'k': {'n': 'nan'::DOUBLE}::VARIANT}", '{"k":{"n":"NaN"}}'], ["MAP {{'k': 'x'::VARIANT}: 2}", `{"{'k': x}":2}`],
  ["'POINT (1 2)'::GEOMETRY", '"POINT (1 2)"'], ['NULL::GEOMETRY', 'null'],
  // A type the crate doesn't read: DuckDB's text of it, still JSON.
  [`row(1, 'a')`, '"(1, a)"'], ['row(NULL::DOUBLE)', '"(NULL,)"'],
];
/** What some of them hold in memory, by hand: bytes, a text's and a list's
 *  header 16 of them, and values in lists. */
const HOLDS: Record<string, [number, number]> = {
  [String.raw`'\xAA\x00Az'::BLOB`]: [16 + 4, 0],
  "'101'::BIT": [16 + 1, 0],
  '[0.25, 1]::FLOAT[2]': [16 + 2 * 4, 2],
  "[['a', NULL], [], NULL]::VARCHAR[][]": [16 + (16 + 17 + 16) + 16 + 16, 3 + 2],
  'NULL::DOUBLE[]': [16, 0],
};
const values: [string, string][] = [];
for (const [value, , type] of VALUES) values.push([value, type ?? String(await one(`SELECT typeof(${value})`))]);
const valuesJson = join(dir, 'values.json');
writeFileSync(valuesJson, JSON.stringify(values));
for (const [at, line] of printed('print_line_checks', { TYCHO_EXPORT_VALUES: valuesJson }).entries()) {
  const [[value, want] = ['', ''], type] = [VALUES[at], values[at]?.[1]];
  const file = join(dir, `value-${at}.jsonl`);
  try {
    await connection.run(String(line.copy).replace(literal('{OUT}'), literal(file)));
    const got = readFileSync(file, 'utf8');
    const inLine = type === 'JSON' ? [0, 0, 0] : SPELLED.map((word) => want.split(JSON.stringify(word)).length - want.split(`${JSON.stringify(word)}:`).length);
    const counted = line.texts ? ((await rows(String(line.texts)))[0] ?? []).map(Number) : [0, 0, 0];
    if (JSON.stringify(counted) !== JSON.stringify(inLine)) fail(`${value} (${type}): counted as written as text ${JSON.stringify(counted)}, its line has ${JSON.stringify(inLine)}`);
    const [width] = await rows(String(line.width));
    const [one, holds, items] = (width ?? []).map(Number);
    const hand = HOLDS[value];
    if (one !== 1 || !Number.isInteger(holds) || !Number.isInteger(items)) fail(`${value} (${type}): its width answered ${JSON.stringify(width)}`);
    const [copied] = await rows(String(line.copied));
    const [row, varying] = (copied ?? []).map(Number);
    // No wider than an export's, which counts every character of a text.
    if (row !== 1 || !Number.isInteger(varying) || varying! > holds!) fail(`${value} (${type}): a sorted row's width answered ${JSON.stringify(copied)}`);
    else if (hand && (holds !== hand[0] || items !== hand[1])) fail(`${value} (${type}) holds ${holds} B and ${items} values, by hand ${hand.join(' and ')}`);
    if (got !== `{"v":${want}}\n`) fail(`${value} (${type}) is written ${JSON.stringify(got)}, not ${JSON.stringify(`{"v":${want}}\n`)}`);
  } catch (error) {
    fail(`${value} (${type}): ${(error as Error).message.split('\n')[0]}`);
  }
}
console.log(`${VALUES.length} values written as a line each`);

console.log(`\nWritten in ${dir} (left for you to remove).`);
if (failed) {
  console.log(`${failed} failed`);
  process.exit(1);
}
console.log(`${cases.length} cases passed`);
