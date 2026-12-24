// What the app does with every kind of value, on native DuckDB: the messy
// Parquet file's columns through the crate's own SQL, against what each must
// show by hand (`messy-expected.ts`, itself held to the file by
// `messy-check.ts`). Of each column: its filters' counts; Keep and Leave out
// on each cell, as the menu's press writes the command; each group's count
// and its "Show rows"; a sort each way; each summary's value and type by
// category; and `distinct`. The crate's side is `crate/src/filter/check.rs`,
// whose ignored test prints one JSON line a case (`{"case", "expected",
// "actual"}`, `expected` a value, or a query written there by hand); this
// runs them and fails on any that differ, or when the test's closing count
// doesn't match. Native DuckDB has the ICU extension DuckDB-Wasm hasn't, so
// a call that needs it passes here: the browser's checks are what catch it.
//
// Usage: node apps/tycho/data/values-check.ts (just tycho values-check)

import { execFileSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';
import { EXPECTED } from './messy-expected.ts';

const dir = mkdtempSync(join(tmpdir(), 'tycho-values-'));
const expected = join(dir, 'expected.json');
writeFileSync(expected, JSON.stringify(EXPECTED.filter((column) => column.only !== 'csv').map((column) => ({ ...column, name: column.readAs ?? column.name }))));
const output = execFileSync('cargo', ['test', '-q', '-p', 'tycho', 'print_value_checks', '--', '--ignored', '--nocapture'], {
  env: { ...process.env, TYCHO_MESSY_EXPECTED: expected, TYCHO_MESSY_FILE: join(import.meta.dirname, 'drop/messy.parquet') },
  encoding: 'utf8',
  maxBuffer: 64 << 20,
});
const lines = output
  .split('\n')
  .filter((line) => line.startsWith('{'))
  .map((line) => JSON.parse(line) as { case: string; expected: string | number; actual: string; cases?: number });
const last = lines.pop();
if (last?.cases !== lines.length) {
  console.log(`FAIL  the crate's test printed ${lines.length} cases and said ${last?.cases ?? 'no count'}: it stopped partway`);
  process.exit(1);
}

const db = await (await DuckDBInstance.create(':memory:')).connect();
await db.run("SET TimeZone = 'UTC'");
const one = async (sql: string) => {
  try {
    return String((await db.runAndReadAll(sql)).getRowsJson()[0]?.[0]);
  } catch (error) {
    return `an error: ${String((error as Error).message).slice(0, 200)}`;
  }
};
let failed = 0;
for (const { case: name, expected: want, actual } of lines) {
  const wanted = typeof want === 'string' && want.startsWith('SELECT ') ? await one(want) : String(want);
  const got = await one(actual);
  if (got === wanted && !got.startsWith('an error')) continue;
  failed++;
  console.log(`FAIL  ${name}: ${got.slice(0, 300)}, by hand ${wanted.slice(0, 300)}`);
}
console.log(`${lines.length - failed} of ${lines.length} as written by hand`);
console.log(`Left behind: ${dir}`);
process.exit(failed ? 1 : 0);
