// The large workbooks an `.xlsx`'s reading is timed on, into `data/drop/`
// (gitignored), each a full sheet: a header and 1,048,575 rows of made-up
// values, worked out from the row's number.
//
// - `full-10.xlsx`: ten columns of mixed kinds, as a spreadsheet's are.
// - `full-50.xlsx`: the same ten, five times over.
// - `full-strings.xlsx`: ten columns of text, four of them a new text every
//   row, so its shared strings are most of the file.
//
// Written as Excel writes them (each text once, in the workbook's own table)
// by the bench's writer (`perf/xlsx-rust/src/writer.rs`), which shares no
// code with the reader timed on them. Beside each, a CSV of the same rows
// (`<name>.csv`), to hold what is read to, and its columns' kinds.
//
// Usage: node apps/tycho/data/xlsx_full.ts [10 50 strings] [--bin <the crate's native build>]

import { execFile } from 'node:child_process';
import { existsSync, mkdirSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { csvSql, kinds, type Column } from '../perf/xlsx-ways.ts';
import { DuckDBInstance } from './node_modules/@duckdb/node-api/lib/index.js';

const DROP = join(import.meta.dirname, 'drop');
mkdirSync(DROP, { recursive: true });
const at = process.argv.indexOf('--bin');
const BIN = at < 0 ? join(import.meta.dirname, '../perf/xlsx-rust/target/release/xlsx') : process.argv[at + 1]!;
const asked = process.argv.slice(2).filter((arg) => ['10', '50', 'strings'].includes(arg));
const ROWS = 1_048_575;

const MIXED: [string, string][] = [
  ['order_id', 'i + 100000'],
  ['customer', "['Ada Finch', 'Bo Marsh', 'Cy Vale', 'Di Okafor', 'Ed Lund', 'Fay Ito'][1 + i % 6] || ' ' || (i % 5000)"],
  ['zip', "lpad((i * 37 % 99950)::VARCHAR, 5, '0')"],
  ['ordered', "DATE '2020-01-01' + (i % 2200)::INTEGER"],
  ['shipped', "TIMESTAMP '2020-01-02 08:00:00' + INTERVAL (i % 190000000) SECOND"],
  ['units', '1 + i % 40'],
  ['price', '(i * 7919 % 1000000)::DECIMAL(9,2) / 100'],
  ['discount', '(i % 21) / 100.0::DOUBLE'],
  ['paid', 'i % 3 = 0'],
  ['note', "CASE WHEN i % 4 = 0 THEN 'call back about order ' || i END"],
];
const SHEETS: Record<string, [string, string][]> = {
  10: MIXED,
  50: Array.from({ length: 5 }, (_, n) => MIXED.map(([name, sql]) => [n ? `${name}_${n + 1}` : name, sql] as [string, string])).flat(),
  strings: Array.from({ length: 10 }, (_, n) => [`text_${n + 1}`, n < 4 ? `'row ' || i || ' of the notes, column ${n + 1}, as typed'` : `'one of many kept texts, number ' || (i * ${n + 7} % 20000)`] as [string, string]),
};
const db = await DuckDBInstance.create(':memory:');
await Promise.all(
  (asked.length ? asked : Object.keys(SHEETS)).map(async (name) => {
    const out = join(DROP, `full-${name}.xlsx`);
    const connection = await db.connect();
    const rows = `(SELECT ${SHEETS[name]!.map(([column, sql]) => `${sql} AS ${column}`).join(', ')} FROM range(${ROWS}) t(i))`;
    const columns = (await connection.runAndReadAll(`DESCRIBE SELECT * FROM ${rows}`)).getRows().map((row) => [String(row[0]), String(row[1])] as Column);
    await connection.run(csvSql(rows, columns, out.replace('.xlsx', '.csv')));
    writeFileSync(out.replace('.xlsx', '.columns'), [kinds(columns), ...columns.map(([column]) => column)].join('\n'));
    const { stdout } = await promisify(execFile)(BIN, ['write', out.replace('.xlsx', '.csv'), out.replace('.xlsx', '.columns'), out, 'shared']);
    const said = JSON.parse(stdout) as { error?: string; rows?: number };
    if (said.error || said.rows !== ROWS || !existsSync(out)) throw new Error(`${out}: ${stdout.slice(0, 300)}`);
    console.log(`${out}: ${columns.length} columns, ${said.rows} rows, ${(statSync(out).size / 2 ** 20).toFixed(0)} MiB; its CSV ${(statSync(out.replace('.xlsx', '.csv')).size / 2 ** 20).toFixed(0)}`);
  }),
);
