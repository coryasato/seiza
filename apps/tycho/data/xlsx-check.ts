// How a workbook is read, on native DuckDB: each one of `fixtures-src/xlsx/`
// read by Tycho's reader of `.xlsx` natively, its rows made tables by the
// crate's own statements and read by its own page, held to its cells by hand
// (`xlsx-table.ts`, over `xlsx-expected.ts`): the row that names its columns,
// each column's name and type, every cell, and what its opening says that
// isn't as the workbook shows it. Each is read twice, whole in
// one piece and in small ones, so a column that changes in a later chunk is
// read back too. And the reader's text of a number, against DuckDB's own.
//
// The crate's side is `crate/src/xlsx/check.rs`, one ignored test,
// `print_xlsx_checks`, run once: nothing it writes rests on an answer.
//
// Run: just tycho xlsx-check (needs `just tycho data-deps`).

import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';
import { EXPECTED, saidOf } from './xlsx-expected.ts';
import { same, tableOf } from './xlsx-table.ts';

const work = mkdtempSync(join(tmpdir(), 'tycho-xlsx-'));
process.on('exit', () => rmSync(work, { recursive: true, force: true }));
mkdirSync(join(work, 'tycho'), { recursive: true });

type Case = { case: string; refused?: string; size: number; header: number | null; said: string[]; chunks: number; statements: string[]; columns: [string, string][]; page: string };
const lines = execFileSync('cargo', ['test', '-q', '-p', 'tycho', 'print_xlsx_checks', '--', '--ignored', '--nocapture'], {
  encoding: 'utf8',
  env: { ...process.env, TYCHO_XLSX_DIR: join(import.meta.dirname, 'fixtures-src/xlsx'), TYCHO_XLSX_WORK: work },
  maxBuffer: 1 << 28,
  stdio: ['ignore', 'pipe', 'inherit'],
})
  .split('\n')
  .filter((line) => line.startsWith('{'))
  .map((line) => JSON.parse(line) as Record<string, unknown>);
const cases = lines.filter((line) => 'case' in line) as unknown as Case[];
if (lines.at(-1)?.cases !== cases.length) {
  console.log(`FAIL  print_xlsx_checks printed ${cases.length} cases and stopped partway (read cargo's output)`);
  process.exit(1);
}

process.chdir(work);
const connection = await (await DuckDBInstance.create(':memory:', { threads: '1' })).connect();
for (const statement of lines[0]!.setup as string[]) await connection.run(statement);

let failed = 0;
const check = (name: string, ok: boolean, detail: string) => {
  if (ok) return;
  failed++;
  console.log(`FAIL  ${name}: ${detail}`);
};

/** What each workbook that isn't opened is said to be. */
const REFUSED: Record<string, RegExp> = {
  'locked.xlsx': /is protected by a password/,
  'old.xls': /is a kind of workbook Tycho doesn't read/,
  'cut-short.xlsx': /ends early/,
  'not-a-workbook.xlsx': /isn't one/,
  'a-csv.xlsx': /isn't one/,
};
const seen = new Set<string>();
let cells = 0;
for (const read of cases) {
  const name = `${read.case}${read.size === 256 ? ', in small pieces' : ''}`;
  seen.add(read.case);
  if (read.refused !== undefined || REFUSED[read.case]) {
    check(name, REFUSED[read.case]?.test(read.refused ?? '') ?? false, `refused: ${read.refused}`);
    continue;
  }
  const want = tableOf(read.case);
  // A column found late is last, wherever the sheet has it.
  const order = read.columns.map(([column]) => want.columns.findIndex((of) => of.name === column));
  check(name, read.header === want.header, `its header is row ${read.header}, for ${want.header}`);
  // Everything not shown as the workbook has it is said, and nothing else.
  check(name, JSON.stringify(read.said) === JSON.stringify(saidOf(read.case)), `it says ${JSON.stringify(read.said)}, for ${JSON.stringify(saidOf(read.case))}`);
  const names = [...read.columns.map(([column]) => column)].sort().join();
  if (names !== [...want.columns.map((column) => column.name)].sort().join()) {
    check(name, false, `its columns are ${JSON.stringify(read.columns)}, for ${JSON.stringify(want.columns)}`);
    continue;
  }
  read.columns.forEach(([column, type], x) => check(name, type === want.columns[order[x]!]!.type, `${column} is ${type}, for ${want.columns[order[x]!]!.type}`));
  for (const statement of read.statements) await connection.run(statement);
  const page = await connection.runAndReadAll(`SELECT ${read.columns.map((_, x) => `p.c${x}::VARCHAR`).join(', ')} FROM (${read.page}) p(${read.columns.map((_, x) => `c${x}`).join(', ')})`);
  const got = page.getRowsJson() as (string | null)[][];
  check(name, got.length === want.rows.length, `it has ${got.length} rows, for ${want.rows.length}`);
  got.forEach((row, y) =>
    row.forEach((cell, x) => {
      const [wanted, type] = [want.rows[y]?.[order[x]!] ?? null, read.columns[x]![1]];
      cells++;
      check(name, same(cell, wanted, type), `${read.columns[x]![0]}, row ${y + 1}, is ${JSON.stringify(cell)}, for ${JSON.stringify(wanted)}`);
    }),
  );
}
for (const name of Object.keys(EXPECTED)) check(name, seen.has(name), 'it was never read');

// A column that turns to text writes an earlier table's number as the reader
// writes a cell's: `turns.xlsx` in small pieces holds both, in one column.
const both = cases.find((read) => read.case === 'turns.xlsx' && read.size === 256)!;
check('turns.xlsx, in small pieces', both.chunks > 1, 'it is one chunk, so nothing turned');

console.log(failed ? `${failed} failed` : `${cases.length} readings of ${seen.size} workbooks, ${cells} cells: every one as written by hand`);
process.exit(failed ? 1 : 0);
