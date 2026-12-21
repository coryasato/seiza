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
// - the estimate against the size written (`sample` and `header` for a
//   CSV; `footer`'s kept columns by the share of rows for a Parquet file of
//   a Parquet file's own rows): printed for every case, and failed outside
//   0.7 to 1.5 for a CSV over 100 kB (the routes' measurement ran 0.95 to 1.31) and
//   0.5 to 1.5 for a Parquet file over a megabyte (0.59 to 1.12).
//
// The test files it writes itself (in a folder of the system's temp
// directory, listed at the end and never deleted): `odd.parquet`, values a
// CSV writes oddly (NULL beside an empty string, a cell that starts with
// `=`, a quote, a comma, a line end, a decimal's zeros, a zoned time, an
// infinite date, NaN and infinity), `odd.csv`, NULL beside an empty
// string in a CSV, and `r[1].parquet`, `odd.parquet`'s rows under a name
// DuckDB would read as a pattern, beside `r1.parquet`, which it matches. The CSV fixtures are `fixtures-src/read/`'s, the JSON Lines
// files `fixtures-src/jsonl/`'s (nested values, read as the load reads them).
//
// Run: just tycho export-check (needs data/gcat.parquet: `just tycho data`).

import { execFileSync } from 'node:child_process';
import { mkdtempSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DuckDBInstance } from '@duckdb/node-api';

const HERE = dirname(fileURLToPath(import.meta.url));
const GCAT = join(HERE, 'gcat.parquet');
const READ = join(HERE, 'fixtures-src', 'read');
const JSONL = join(HERE, 'fixtures-src', 'jsonl');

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
};
const filesJson = join(dir, 'files.json');
writeFileSync(filesJson, JSON.stringify(files));

const output = execFileSync('cargo', ['test', '-q', '-p', 'tycho', 'print_export_checks', '--', '--ignored', '--nocapture'], {
  encoding: 'utf8',
  env: { ...process.env, TYCHO_EXPORT_FILES: filesJson },
  maxBuffer: 1 << 30,
  stdio: ['ignore', 'pipe', 'inherit'],
});
interface Case {
  case: string;
  setup: string[];
  copy: Record<'csv' | 'parquet', string>;
  rows: string;
  labels: string[];
  as_sql: string;
  total: boolean;
  sample: string;
  header: number;
  footer: string | null;
  kept: string[];
  source_rows: number;
}
const lines = output.split('\n').filter((line) => line.startsWith('{')).map((line) => JSON.parse(line) as Record<string, unknown>);
const last = lines.pop();
if (!last || last.cases !== lines.length) {
  console.log(`FAIL  print_export_checks printed ${lines.length} cases and ${last && 'cases' in last ? `said ${String(last.cases)}` : 'no count'}: it stopped partway (read cargo's output)`);
  process.exit(1);
}
const cases = lines as unknown as Case[];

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
const numbered = (sql: string): string => `SELECT row_number() OVER () AS i, * FROM (${sql})`;

for (const [at, c] of cases.entries()) {
  for (const sql of c.setup) await connection.run(sql);
  const n = c.labels.length;
  const viewRows = Number(await one(`SELECT count(*) FROM (${c.rows})`));
  const expected = `export_expected_${at}`;
  await connection.run(`CREATE TABLE ${expected} AS ${numbered(c.rows)}`);
  const said: string[] = [`${viewRows} rows`];

  // The CSV.
  const csv = join(dir, `case-${at}.csv`);
  await connection.run(c.copy.csv.replace(literal('{OUT}'), literal(csv)));
  const csvBytes = statSync(csv).size;
  const header = (await rows(`DESCRIBE SELECT * FROM read_csv(${literal(csv)}, header = true, all_varchar = true, allow_quoted_nulls = false)`)).map((row) => String(row[0]));
  if (viewRows > 0 && JSON.stringify(header) !== JSON.stringify(c.labels)) fail(`${c.case}: the CSV's header is ${JSON.stringify(header)}, not ${JSON.stringify(c.labels)}`);
  if (viewRows > 0) {
    const got = `SELECT row_number() OVER () AS i, * FROM read_csv(${literal(csv)}, header = true, all_varchar = true, allow_quoted_nulls = false)`;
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
  if (JSON.stringify(names.map(([name]) => name)) !== JSON.stringify(c.labels)) fail(`${c.case}: the Parquet file's names are ${JSON.stringify(names.map(([name]) => name))}, not ${JSON.stringify(c.labels)}`);
  if (JSON.stringify(names.map(([, type]) => type)) !== JSON.stringify(types.map(([, type]) => type))) fail(`${c.case}: the Parquet file's types are ${JSON.stringify(names.map(([, type]) => type))}, not the view's ${JSON.stringify(types.map(([, type]) => type))}`);
  const codecs = (await rows(`SELECT DISTINCT compression FROM parquet_metadata(${literal(parquet)})`)).map((row) => String(row[0]));
  if (viewRows > 0 && (codecs.length !== 1 || codecs[0] !== 'ZSTD')) fail(`${c.case}: the Parquet file's codecs are ${codecs.join(', ')}, not ZSTD`);
  {
    const [left, right] = await differ(asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n), asText(`SELECT * FROM read_parquet(${literal(parquet)})`, n));
    if (left || right) fail(`${c.case}: the Parquet file read back differs from the view's rows (${left} only in the view, ${right} only in the file)`);
  }

  // The copied SQL, over the source file by its name.
  try {
    const copied = Number(await one(`SELECT count(*) FROM (${c.as_sql})`));
    if (copied !== viewRows) fail(`${c.case}: the copied SQL gives ${copied} rows, the view ${viewRows}`);
    const ordered = c.total ? asText(c.as_sql, n) : `SELECT 0 AS i, * EXCLUDE (i) FROM (${asText(c.as_sql, n)})`;
    const view = c.total ? asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n) : `SELECT 0 AS i, * EXCLUDE (i) FROM (${asText(`SELECT * EXCLUDE (i) FROM ${expected} ORDER BY i`, n)})`;
    const [left, right] = await differ(view, ordered);
    if (left || right) fail(`${c.case}: the copied SQL's rows differ from the view's${c.total ? ' (in order)' : ''} (${left} only in the view, ${right} only in the copy)`);
    if (!c.total) {
      // A sort's column in the same order, its ties aside.
      const sortOrder = async (sql: string): Promise<string> => JSON.stringify(await rows(`SELECT v FROM (SELECT row_number() OVER () AS i, ${c.as_sql.match(/ORDER BY "([^"]+)"/)?.[1] ? `"${c.as_sql.match(/ORDER BY "([^"]+)"/)?.[1]}"` : 'NULL'} AS v FROM (${sql})) ORDER BY i`));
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
  if (c.footer) {
    const footer = await rows(c.footer);
    const kept = footer.filter(([name]) => c.kept.includes(String(name))).reduce((sum, [, size]) => sum + Number(size), 0);
    const estimate = c.source_rows ? Math.round((kept * viewRows) / c.source_rows) : 0;
    const ratio = estimate / parquetBytes;
    said.push(`Parquet ${parquetBytes} B, estimated ${estimate} (${ratio.toFixed(2)})`);
    if (parquetBytes > 1_000_000 && (ratio < 0.5 || ratio > 1.5)) fail(`${c.case}: the Parquet file's estimate is ${ratio.toFixed(2)} of its size`);
  } else {
    said.push(`Parquet ${parquetBytes} B, no estimate`);
  }
  console.log(`ok    ${c.case}: ${said.join('; ')}`);
}

console.log(`\nWritten in ${dir} (left for you to remove).`);
if (failed) {
  console.log(`${failed} failed`);
  process.exit(1);
}
console.log(`${cases.length} cases passed`);
