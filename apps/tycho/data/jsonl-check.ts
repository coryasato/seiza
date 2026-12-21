// How a JSON Lines file is read, on native DuckDB: the test files in
// `fixtures-src/jsonl/` (written by hand, one case a file, a `-later` file
// standing for a later chunk) read as the crate reads one, with the
// options Tycho writes, against values written here by hand from the
// files' own text.
//
// The crate's side is `crate/src/jsonl/check.rs`, one ignored test,
// `print_jsonl_checks`, run until it asks for nothing: it replays each
// case's load from its start (the sniff, the keys, each chunk's guarded
// `CREATE`, what a misfit widens, a late key, the checkpoint), answering
// each statement in order from the answers this script kept
// (`TYCHO_JSONL_ANSWERS`), and prints the next statement each case needs;
// this script runs it and keeps its answer or its error. A chunk's bytes
// are written by the crate under the folder this script's DuckDB runs
// from (`TYCHO_JSONL_WORK`), at the name the crate registered them under.
// Once a case has every answer, the crate prints its columns, its late
// and widened columns, its rows, and the SQL of its page (the chunk
// tables, every nested column read as the page reads its text); the
// script reads that page, every cell as DuckDB's text.
//
// What it holds the crate to, by hand:
// - each key's type, a T-form timestamp read as a time (an offset applied,
//   at UTC), and one that falls back to text in a later chunk, the rows
//   before it read as their UTC text;
// - a key missing from a line as NULL, and a key that first appears in a
//   later chunk as a column, last, empty before its row;
// - a later chunk's text widening a column of whole numbers to text, a
//   decimal widening it to decimals, an object widening it to text;
// - a nested value as its JSON, the file's own text, and a key that first
//   appears inside a nested value kept in it;
// - a key null through the first chunk typed by the first chunk that
//   holds a value;
// - a load read again as after DuckDB's stop, with the columns it ended
//   with and its chunks cut elsewhere (`, read again`), reading the same
//   values, a time back to text among them, and the copied SQL over the
//   same file reading every cell the page does;
// - a first chunk refused as not JSON Lines (a line that isn't JSON,
//   lines that aren't objects, a pretty-printed object), and keys that
//   differ only by case refused by name.
//
// Run: just tycho jsonl-check (needs `just tycho data-deps`).

import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';
import { EXPECTED } from './jsonl-expected.ts';

const CASES_DIR = join(import.meta.dirname, 'fixtures-src/jsonl');
const dir = mkdtempSync(join(tmpdir(), 'tycho-jsonl-'));
const work = join(dir, 'work');
process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
const answersFile = join(dir, 'answers.json');
// Cargo runs from where the script was started (the repo's root), the
// script's DuckDB from the work folder.
const root = process.cwd();

type Line = Record<string, unknown>;
type Answer = { sql: string; columns: string[]; types: string[]; rows: unknown[][] } | { sql: string; error: string };
const answers: Record<string, Answer> = {};

/** One run of the crate's side: its JSON lines, checked against its count. */
function pass(): Line[] {
  writeFileSync(answersFile, JSON.stringify(answers));
  const output = execFileSync('cargo', ['test', '-q', '-p', 'tycho', 'print_jsonl_checks', '--', '--ignored', '--nocapture'], {
    cwd: root,
    encoding: 'utf8',
    env: { ...process.env, TYCHO_JSONL_DIR: CASES_DIR, TYCHO_JSONL_WORK: work, TYCHO_JSONL_ANSWERS: answersFile },
    maxBuffer: 1 << 28,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  const lines = output
    .split('\n')
    .filter((line) => line.startsWith('{'))
    .map((line) => JSON.parse(line) as Line);
  const last = lines.pop();
  const cases = lines.filter((line) => 'case' in line).length;
  if (!last || last.cases !== cases) {
    console.log(`FAIL  print_jsonl_checks printed ${cases} cases and ${last && 'cases' in last ? `said ${String(last.cases)}` : 'no count'}: it stopped partway (read cargo's output)`);
    process.exit(1);
  }
  return lines;
}

// The crate writes the first pass's chunks before DuckDB reads them; the
// chunks' names are relative, read from the work folder.
let lines = pass();
process.chdir(work);
const db = await DuckDBInstance.create(':memory:');
const connection = await db.connect();
async function ask(sql: string): Promise<Answer> {
  try {
    const reader = await connection.runAndReadAll(sql);
    return { sql, columns: reader.columnNames(), types: reader.columnTypes().map(String), rows: reader.getRowsJson() as unknown[][] };
  } catch (error) {
    return { sql, error: error instanceof Error ? error.message : String(error) };
  }
}

let failed = 0;
const check = (name: string, ok: boolean, detail: string) => {
  if (!ok) failed++;
  if (!ok) console.log(`FAIL  ${name}: ${detail}`);
};

// ------------------------------------------------ the cases, run to their end

interface Done {
  refused?: string;
  columns: [string, string][];
  late: [string, number][];
  widened: [string, string, number][];
  rows: number;
  stopped: string | null;
  page: string;
  /** A read again's: the copied SQL over its file. */
  copied?: string;
}
for (const statement of (lines.find((line) => 'setup' in line)?.setup ?? []) as string[]) await connection.run(statement);
let asked = 0;
for (let round = 0; round < 40; round++) {
  const asks = lines.filter((line) => 'ask' in line) as unknown as { case: string; ask: number; sql: string }[];
  if (asks.length === 0) break;
  for (const line of asks) {
    answers[`${line.case}/${line.ask}`] = await ask(line.sql);
    asked++;
  }
  lines = pass();
}
const stuck = lines.filter((line) => 'ask' in line);
if (stuck.length > 0) {
  console.log(`FAIL  ${stuck.length} cases still ask after 40 rounds: ${stuck.map((line) => String(line.case)).join(', ')}`);
  process.exit(1);
}
const done = new Map(lines.filter((line) => 'done' in line).map((line) => [String(line.case), line.done as Done]));

/** A case's page, every cell as DuckDB's text, by row. */
async function cells(page: string): Promise<Record<string, string | null>[]> {
  const reader = await connection.runAndReadAll(`SELECT COLUMNS(*)::VARCHAR FROM (${page})`);
  return reader.getRowObjectsJson() as Record<string, string | null>[];
}

// ------------------------------------------------ what each must read, by hand: jsonl-expected.ts

// A case read again as after DuckDB's stop (its files as one chunk, its
// columns fixed as its load ended) is held to the case's own values.
const AGAIN = ', read again';
for (const name of done.keys()) {
  const own = name.endsWith(AGAIN) ? EXPECTED[name.slice(0, -AGAIN.length)] : undefined;
  if (own) EXPECTED[name] = own;
}

for (const [name, expected] of Object.entries(EXPECTED)) {
  const read = done.get(name);
  if (!read) {
    check(name, false, 'the crate has no such case');
    continue;
  }
  if (expected.refused) {
    check(name, read.refused?.startsWith(expected.refused) ?? false, `refused ${JSON.stringify(read.refused ?? null)}, expected it to start ${JSON.stringify(expected.refused)}`);
    for (const words of expected.says ?? []) check(name, read.refused?.includes(words) ?? false, `refused ${JSON.stringify(read.refused ?? null)} without ${words}`);
    continue;
  }
  if (read.refused) {
    check(name, false, `refused: ${read.refused}`);
    continue;
  }
  check(name, read.stopped === null, `stopped: ${read.stopped}`);
  if (expected.rows !== undefined) check(name, read.rows === expected.rows, `${read.rows} rows, expected ${expected.rows}`);
  const types = new Map(read.columns);
  if (expected.names) {
    const names = read.columns.map(([column]) => column);
    check(name, JSON.stringify(names) === JSON.stringify(expected.names), `columns ${names.join(', ')}, expected ${expected.names.join(', ')}`);
  }
  for (const [column, type] of Object.entries(expected.types ?? {})) {
    check(name, types.get(column) === type, `${column} is ${types.get(column) ?? 'missing'}, expected ${type}`);
  }
  if (expected.late) {
    check(name, JSON.stringify(read.late) === JSON.stringify(expected.late), `late ${JSON.stringify(read.late)}, expected ${JSON.stringify(expected.late)}`);
  }
  if (expected.widened) {
    const widened = read.widened.map(([column, type]) => [column, type]);
    check(name, JSON.stringify(widened) === JSON.stringify(expected.widened), `widened ${JSON.stringify(widened)}, expected ${JSON.stringify(expected.widened)}`);
  }
  const page = await cells(read.page);
  check(name, page.length === read.rows, `the page read ${page.length} rows of ${read.rows}`);
  for (const [at, value] of Object.entries(expected.cells ?? {})) {
    const [row, ...column] = at.split('.');
    const cell = page[Number(row)]?.[column.join('.')];
    check(name, cell === value, `${at} is ${JSON.stringify(cell)}, expected ${JSON.stringify(value)}`);
  }
  // "Copy as SQL" over the same file reads every cell the page does.
  if (read.copied) {
    const copied = await cells(read.copied);
    check(name, JSON.stringify(copied) === JSON.stringify(page), `the copied SQL reads ${JSON.stringify(copied.slice(0, 2))}…, the page ${JSON.stringify(page.slice(0, 2))}…`);
  }
}
for (const name of done.keys()) if (!(name in EXPECTED)) check(name, false, 'no values by hand for it here');

console.log(failed === 0 ? `${done.size} of ${done.size} cases pass (${asked} statements asked)` : `${failed} checks failed`);
process.exit(failed === 0 ? 0 : 1);
