// A grouping's counts on native DuckDB, over GCAT: for each kind of key
// (one, several, a period, NULL, a period's NULL, a zoned time, under
// filters), a group's count against the count of its "Show rows" view's
// rows; for "Show all rows", the rows its groups hold against the rows its
// condition keeps; and `duplicates`' rows. The SQL is the crate's own,
// printed one JSON line a case (`{"case", "expected", "actual"}`) by
// `crate/src/group.rs`'s ignored test `print_group_checks`; this runs both
// queries of each case and fails on any that differ or count nothing, or
// when the test's closing count is missing or doesn't match.
//
// Run: just tycho group-check (which builds the lines and pipes them here),
// or: node apps/tycho/data/group-check.ts < lines.jsonl

import { readFileSync } from 'node:fs';
import { DuckDBInstance } from '@duckdb/node-api';

interface Case {
  case: string;
  expected: string;
  actual: string;
}

const lines = readFileSync(0, 'utf8')
  .split('\n')
  .filter((line) => line.startsWith('{'))
  .map((line) => JSON.parse(line) as Case | { cases: number });
// The test's last line counts its cases: without it, or short of it, the
// test stopped partway (a panic), whatever the cases printed say.
const last = lines.at(-1);
const cases = lines.filter((line): line is Case => 'case' in line);
if (!last || !('cases' in last) || last.cases !== cases.length) {
  console.log(`FAIL  the test printed ${cases.length} cases and ${last && 'cases' in last ? `said ${last.cases}` : 'no count'}: it stopped partway (run \`just tycho group-check\` and read cargo's output)`);
  process.exit(1);
}

const db = await DuckDBInstance.create(':memory:');
const connection = await db.connect();
const count = async (sql: string): Promise<number> => {
  const rows = (await connection.runAndReadAll(sql)).getRows();
  if (rows.length !== 1) throw new Error(`expected one row, got ${rows.length}: ${sql}`);
  return Number(rows[0]?.[0]);
};

let failed = 0;
for (const { case: name, expected, actual } of cases) {
  try {
    const [want, got] = [await count(expected), await count(actual)];
    const ok = want === got && want > 0;
    if (!ok) failed++;
    console.log(`${ok ? 'ok  ' : 'FAIL'}  ${name}: ${got.toLocaleString('en-US')} rows${want === got ? '' : `, expected ${want.toLocaleString('en-US')}`}`);
  } catch (error) {
    failed++;
    console.log(`FAIL  ${name}: ${(error as Error).message}`);
  }
}
console.log(`${cases.length - failed} of ${cases.length} cases pass`);
process.exit(failed ? 1 : 0);
