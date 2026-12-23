// Builds the messy file, `drop/messy.csv` and `drop/messy.parquet`: 6,000
// rows of the odd values a real file holds, for the checks of what the app
// shows of them. What each column must show is written by hand in
// `messy-expected.ts`, from the values below.
//
// 6,000 rows pass DuckDB's 2,048-row vector, and the Parquet file's row
// groups are 2,048, so a page and a filter cross them. The CSV is over
// 3 MiB (its long text), past the load's first chunk of 1 MiB.
//
// Every value is worked out from its row's number `i` (0 to 5,999), nothing
// drawn at random, so a count can be worked out by hand and the same DuckDB
// writes the same bytes: each file is written twice, and the script fails
// where the two differ. One thread, and the time zone set to UTC.
//
// What DuckDB can't write is written here:
// - The CSV's header, whose names hold an empty one and two alike but for
//   case (`id`, `ID`).
// - Those two in the Parquet file: DuckDB renames the second (`ID_1`), so it
//   is written as `~D` and replaced in the footer, once in the schema and
//   once a row group; any other count fails.
//
// The Parquet file has no dictionaries (`DICTIONARY_SIZE_LIMIT 1`): DuckDB's
// writer keys one by the value, so two it calls equal are written as the
// first of them (`30 days` as `1 month`, and it could be `-0.0` as `0.0`).
//
// In the CSV alone: the column with no name, and a 20-digit order number
// (past 64 bits). In the Parquet file alone: nanoseconds, a TIME, an
// INTERVAL, a UUID, a BLOB, and a BOOLEAN. A zoned time's offset is +00 and
// +02 in turn in the CSV, the same instants.
//
// Each file's rows, bytes, and SHA-256 go into MANIFEST.json.
//
// Usage: node apps/tycho/data/messy_files.ts

import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DuckDBInstance } from '@duckdb/node-api';
import { LONG_NAME } from './messy-expected.ts';

const dataDir = dirname(fileURLToPath(import.meta.url));
const manifestPath = join(dataDir, 'MANIFEST.json');
const ROWS = 6000;
const ROW_GROUP = 2048;
/** `ID`'s stand-in in the Parquet file, as long as the name. */
const STAND_IN = '~D';

/** Sixteen odd texts, one a row in turn. */
const TEXTS = [
  'plain',
  'line one\nline two',
  'tab\there',
  '😀 family 👨‍👩‍👧',
  'caf\u00e9',
  'cafe\u0301',
  'שלום',
  'مرحبا 123',
  'quote " and , comma',
  '日本語',
  'a\r\nb',
  "it's",
  ' leading space',
  '=1+1',
  'NULL',
  'NaN',
];
const sql = (text: string) => `'${text.replaceAll("'", "''")}'`;
const one = (values: string[]) => `[${values.join(', ')}][1 + i % ${values.length}]`;

interface Made {
  /** Its header in the file. */
  name: string;
  /** Its value in row `i`. */
  value: string;
  only?: 'csv' | 'parquet';
  /** Its text in the CSV, where that isn't how DuckDB writes the value. */
  csv?: string;
}
const COLUMNS: Made[] = [
  { name: 'id', value: '(i + 1)::BIGINT' },
  // The last ten rows repeat the first ten's.
  { name: 'ID', value: "'K' || lpad((CASE WHEN i >= 5990 THEN i - 5990 ELSE i END)::VARCHAR, 5, '0')" },
  { name: '', value: "CASE WHEN i % 2 = 0 THEN 'a' ELSE 'b' END", only: 'csv' },
  { name: 'nothing', value: 'NULL::VARCHAR' },
  { name: 'one value', value: "'same'" },
  { name: 'select', value: '(i % 3)::INTEGER' },
  { name: 'note', value: one(['NULL', "''", "'x'", "'x'", "' '"]) },
  { name: 'city', value: one([...Array(5).fill("'NY'"), ...Array(3).fill("'ny'"), "'NY '", "'NY '", "'New York'", 'NULL']) },
  { name: 'say "hi"', value: one(TEXTS.map(sql)) },
  {
    name: 'story',
    value: `CASE WHEN i % 100 = 99 THEN NULL WHEN i = 4321 THEN repeat('long ', 6000)
      ELSE 'Ticket ' || i || ':' || CASE WHEN i % 7 = 0 THEN chr(10) || chr(10) ELSE ' ' END || repeat('The customer wrote again about the same charge. ', (12 + i % 5)::BIGINT) END`,
  },
  { name: 'line\nbreak', value: 'CASE i WHEN 100 THEN 9223372036854775807 WHEN 3000 THEN -9223372036854775808 WHEN 5000 THEN NULL ELSE 9007199254740993 + i END::BIGINT' },
  { name: 'unsigned', value: '(18446744073709551615 - i % 10)::UBIGINT' },
  { name: 'order_no', value: '(99999999999999990000 + i)::HUGEINT', only: 'csv' },
  { name: 'price', value: '((i % 1000) * 0.01)::DECIMAL(12,2)' },
  { name: 'score', value: "CASE i % 20 WHEN 0 THEN NULL WHEN 1 THEN 'nan'::DOUBLE ELSE (i % 20) / 20 END::DOUBLE" },
  { name: 'last, first', value: one(["'nan'::DOUBLE", "'inf'::DOUBLE", "'-inf'::DOUBLE", '-0.0::DOUBLE', '0.0::DOUBLE', '1e300::DOUBLE', '-1.5::DOUBLE', '0.1::DOUBLE + 0.2::DOUBLE']) },
  { name: 'day', value: "DATE '2024-01-01' + ((i * 7) % 750)::INTEGER" },
  { name: 'odd day', value: one(["DATE '0044-03-15 (BC)'", "DATE '12026-01-01'", "'infinity'::DATE", "'-infinity'::DATE", "DATE '2025-03-01'", 'NULL::DATE']) },
  {
    name: 'at',
    value: "TIMESTAMPTZ '2025-01-01 00:30:00+00' + to_hours(i)",
    csv: "strftime(TIMESTAMP '2025-01-01 00:30:00' + to_hours(i + 2 * (i % 2)), '%Y-%m-%d %H:%M:%S') || CASE WHEN i % 2 = 0 THEN '+00' ELSE '+02' END",
  },
  { name: 'label', value: "CASE WHEN (i // 20) % 10 < 7 THEN 'good' WHEN (i // 20) % 10 < 9 THEN 'bad' END" },
  { name: 'category', value: "CASE WHEN i % 20 < 10 THEN 'timeout' WHEN i % 20 < 15 THEN 'refusal' WHEN i % 20 < 18 THEN 'format' END" },
  { name: LONG_NAME, value: '(i % 50)::INTEGER' },
  { name: 'nanos', value: one(["TIMESTAMP_NS '2025-03-01 08:30:00.123456789'", "TIMESTAMP_NS '2025-03-01 08:30:00.123456788'", "TIMESTAMP_NS '2025-03-01 08:30:00.000000001'", 'NULL']), only: 'parquet' },
  { name: 'clock', value: "TIME '00:30:00.5' + to_hours(i % 24)", only: 'parquet' },
  { name: 'span', value: one(["INTERVAL '1 month'", "INTERVAL '30 days'", "INTERVAL '1 month 2 days 03:04:05'", 'NULL']), only: 'parquet' },
  { name: 'uuid', value: "('00000000-0000-4000-8000-' || lpad(to_hex(i), 12, '0'))::UUID", only: 'parquet' },
  { name: 'bytes', value: one(["'\\x00\\xFF'::BLOB", "'abc'::BLOB", "''::BLOB", 'NULL']), only: 'parquet' },
  { name: 'flag', value: one(['true', 'false', 'NULL']), only: 'parquet' },
];

const sha256 = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');
/** A CSV field as DuckDB quotes one. */
const field = (text: string) => (/[",\n\r]/.test(text) || text === '' ? `"${text.replaceAll('"', '""')}"` : text);

/** Both files' bytes, written by a DuckDB of its own. */
async function build(): Promise<{ csv: Buffer; parquet: Buffer; version: string }> {
  const db = await (await DuckDBInstance.create(':memory:', { threads: '1' })).connect();
  await db.run("SET TimeZone = 'UTC'");
  const version = String((await (await db.run('SELECT version()')).getRows())[0]![0]);
  const path = (kind: string) => join(dataDir, `drop/messy.${kind}`);
  const write = async (kind: 'csv' | 'parquet', options: string) => {
    const columns = COLUMNS.filter((column) => !column.only || column.only === kind).map((column, at) => {
      const name = kind === 'csv' ? `c${at}` : column.name === 'ID' ? STAND_IN : column.name;
      return `${(kind === 'csv' && column.csv) || column.value} AS "${name.replaceAll('"', '""')}"`;
    });
    await db.run(`COPY (SELECT ${columns.join(', ')} FROM range(${ROWS}) r(i) ORDER BY i) TO ${sql(path(kind))} (${options})`);
    return readFileSync(path(kind));
  };
  const header = COLUMNS.filter((column) => column.only !== 'parquet').map((column) => field(column.name));
  const csv = Buffer.concat([Buffer.from(`${header.join(',')}\n`), await write('csv', 'FORMAT csv, HEADER false')]);

  const parquet = await write('parquet', `FORMAT parquet, COMPRESSION zstd, ROW_GROUP_SIZE ${ROW_GROUP}, DICTIONARY_SIZE_LIMIT 1`);
  // The footer: its length in the four bytes before the closing `PAR1`.
  const footer = parquet.length - 8 - parquet.readUInt32LE(parquet.length - 8);
  let replaced = 0;
  for (let at = parquet.indexOf(STAND_IN, footer); at >= 0; at = parquet.indexOf(STAND_IN, at + 1)) {
    parquet.write('ID', at, 'latin1');
    replaced++;
  }
  const expected = 1 + Math.ceil(ROWS / ROW_GROUP);
  if (replaced !== expected) throw new Error(`${STAND_IN} was in the footer ${replaced} times, not ${expected}`);
  writeFileSync(path('csv'), csv);
  writeFileSync(path('parquet'), parquet);
  return { csv, parquet, version };
}

mkdirSync(join(dataDir, 'drop'), { recursive: true });
const first = await build();
const again = await build();
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as Record<string, unknown>;
for (const kind of ['csv', 'parquet'] as const) {
  if (!first[kind].equals(again[kind])) throw new Error(`messy.${kind} was written twice and the bytes differ`);
  const columns = COLUMNS.filter((column) => !column.only || column.only === kind).length;
  manifest[`drop/messy.${kind}`] = {
    rows: ROWS,
    bytes: first[kind].length,
    sha256: sha256(first[kind]),
    source: `generated: ${ROWS.toLocaleString('en-US')} rows of ${columns} columns of odd values; what each must show is in messy-expected.ts`,
    writer: `DuckDB ${first.version}, ${kind === 'csv' ? 'CSV' : `ZSTD, ROW_GROUP_SIZE ${ROW_GROUP}, no dictionaries`}`,
  };
  console.log(`drop/messy.${kind}: ${ROWS} rows, ${columns} columns, ${(first[kind].length / 2 ** 20).toFixed(1)} MiB, the same bytes twice`);
}
writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
