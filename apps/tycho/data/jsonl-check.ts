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

// ------------------------------------------------ what each must read, by hand

interface Expected {
  /** The open refused: its words start with this and hold each of `says`. */
  refused?: string;
  says?: string[];
  rows?: number;
  /** Every column's name, in the table's order. */
  names?: string[];
  /** A column's type as the chunk tables hold it once the file is in. */
  types?: Record<string, string>;
  /** `row.column`: the cell as DuckDB's text, the page's. */
  cells?: Record<string, string | null>;
  /** A column that arrived late, and the row (from 0) it first appears in. */
  late?: [string, number][];
  /** A column widened, and the type it holds from then. */
  widened?: [string, string][];
}

const SNIFF_NAMES = ['id', 'name', 'score', 'active', 'day', 'at', 'at_t', 'at_z', 'at_offset', 'clock', 'big', 'exp', 'ratio', 'zip', 'digits', 'none', 'uuid'];
const TYPE_CHANGES = { id: 'BIGINT', mixed: 'JSON', shape: 'JSON', scalar_then_object: 'JSON', int_then_float: 'DOUBLE' };
const EXPECTED: Record<string, Expected> = {
  // Each value's own type. Text of a `T` form, with `Z`, or with an
  // offset is a time at UTC (+02:00's 08:30 is 06:30; -08:00's 17:05:09 is
  // the next day's 01:05:09). An integer past 64 bits is a decimal; a key
  // null in every line is `JSON`, empty, until a value comes.
  types: {
    rows: 3,
    names: SNIFF_NAMES,
    types: { id: 'BIGINT', name: 'VARCHAR', score: 'DOUBLE', active: 'BOOLEAN', day: 'DATE', at: 'TIMESTAMP', at_t: 'TIMESTAMP', at_z: 'TIMESTAMP', at_offset: 'TIMESTAMP', clock: 'TIME', big: 'DOUBLE', exp: 'DOUBLE', ratio: 'DOUBLE', zip: 'VARCHAR', digits: 'VARCHAR', none: 'JSON', uuid: 'UUID' },
    cells: {
      '0.id': '1', '2.name': 'Katherine', '1.score': '7.0', '2.score': '-0.25', '1.active': 'false', '0.day': '2026-01-05',
      '1.at': '2026-02-11 17:05:09', '0.at_t': '2026-01-05 08:30:00', '1.at_z': '2026-02-11 17:05:09',
      '0.at_offset': '2026-01-05 06:30:00', '1.at_offset': '2026-02-12 01:05:09', '2.at_offset': '2026-03-30 00:00:00',
      '0.clock': '08:30:00', '1.big': '2.0', '2.big': '-5.0', '0.exp': '1500.0', '1.exp': '0.02', '0.ratio': '1.0',
      '0.zip': '02134', '2.zip': '00501', '1.digits': '7', '0.none': null, '2.none': null, '0.uuid': '6f1c1f0e-2b7a-4a52-9d4e-0c3f5a1b2c3d',
    },
    late: [],
    widened: [],
  },
  // "next week" in at_t widens it to text: the rows before read as their
  // UTC text, never the file's `T`; the other two times stay times.
  'types, a time back to text': {
    rows: 4,
    names: SNIFF_NAMES,
    types: { at_t: 'VARCHAR', at_z: 'TIMESTAMP', at_offset: 'TIMESTAMP', id: 'BIGINT' },
    cells: { '0.at_t': '2026-01-05 08:30:00', '3.at_t': 'next week', '3.at_z': '2026-04-01 12:00:00', '3.at_offset': '2026-04-01 06:30:00', '3.name': null, '3.id': '4' },
    late: [],
    widened: [['at_t', 'VARCHAR']],
  },
  // A key missing from a line is NULL. `late` first appears in the later
  // chunk's second line (row 5), `second_late` in its third (row 6): last,
  // in that order, empty before.
  keys: {
    rows: 7,
    names: ['a', 'b', 'c', 'late', 'second_late'],
    types: { a: 'BIGINT', b: 'VARCHAR', c: 'BOOLEAN', late: 'VARCHAR', second_late: 'BIGINT' },
    cells: { '0.b': 'x', '1.b': null, '1.c': null, '2.c': 'false', '3.b': null, '3.a': '4', '4.b': 'y', '4.late': null, '0.late': null, '5.late': 'first seen here', '6.late': 'again', '6.second_late': '7', '5.second_late': null, '6.b': null },
    late: [['late', 5], ['second_late', 6]],
    widened: [],
  },
  // "five" among whole numbers: text from there, the numbers before as
  // their text. A key of mixed kinds, or of an object then a list then
  // text, stays JSON, each value as the file wrote it.
  'type changes, text': {
    rows: 6,
    types: { ...TYPE_CHANGES, n: 'VARCHAR' },
    cells: { '0.n': '1', '3.n': '4', '4.n': 'five', '5.n': '6', '0.mixed': '1', '1.mixed': '"two"', '2.mixed': 'true', '3.mixed': '4', '0.shape': '{"k":1}', '1.shape': '[1,2]', '2.shape': '"text"', '1.scalar_then_object': '{"k":6}', '4.scalar_then_object': '9', '1.int_then_float': '2.5', '0.int_then_float': '1.0' },
    late: [],
    widened: [['n', 'VARCHAR']],
  },
  // 7.5 among whole numbers: decimals from there, never rounded to 8.
  'type changes, a decimal': {
    rows: 4,
    types: { ...TYPE_CHANGES, n: 'DOUBLE' },
    cells: { '0.n': '1.0', '3.n': '7.5', '3.int_then_float': '7.0' },
    late: [],
    widened: [['n', 'DOUBLE']],
  },
  // An object among whole numbers: text, the object as its JSON.
  'type changes, an object': {
    rows: 4,
    types: { ...TYPE_CHANGES, n: 'VARCHAR' },
    cells: { '2.n': '3', '3.n': '{"value":8}' },
    late: [],
    widened: [['n', 'VARCHAR']],
  },
  // A nested value is its JSON. `region`, first inside meta in the later
  // chunk, is kept in meta's text: no column of its own.
  'nested deep, a key inside it later': {
    rows: 3,
    names: ['id', 'meta'],
    types: { id: 'BIGINT', meta: 'JSON' },
    cells: {
      '0.meta': '{"customer":{"plan":{"name":"pro","limits":{"seats":5,"regions":["us","eu"]}}},"lang":"en"}',
      '1.meta': '{"customer":{"plan":{"name":"free","limits":{"seats":1,"regions":[]}}},"lang":"de"}',
      '2.meta': '{"customer":{"plan":{"name":"team","limits":{"seats":9,"regions":["ap"]}}},"lang":"ja","region":"ap-1"}',
    },
    late: [],
    widened: [],
  },
  'nested lists': {
    rows: 3,
    types: { id: 'BIGINT', objects: 'JSON', mixed: 'JSON', numbers: 'JSON', strings: 'JSON', lists: 'JSON' },
    cells: {
      '0.objects': '[{"role":"user","content":"hi"},{"role":"assistant","content":"hello","tokens":2}]',
      '1.objects': '[]',
      '0.mixed': '[1,"a",true,null,{"k":1},[2]]',
      '0.numbers': '[1,2.5,3]',
      '2.numbers': '[4]',
      '0.strings': '["a","b"]',
      '0.lists': '[[1,2],[3]]',
      '2.lists': '[[]]',
    },
  },
  // Text that needs care stays the file's: its quotes escaped, its line
  // break and tab as their escapes. A null is NULL, an empty list `[]`.
  'nested text': {
    rows: 3,
    types: { id: 'BIGINT', tags: 'JSON', meta: 'JSON', pairs: 'JSON' },
    cells: {
      '0.tags': '["a b","c,d","e\'f","g\\"h",""]',
      '0.meta': '{"source":"support-queue","note":"it\'s \\"quoted\\", with a comma","n":null,"when":"2026-01-05","nested":{"k":[1,2]}}',
      '0.pairs': '[{"k":"x","v":1},{"k":"y","v":null}]',
      '1.tags': null,
      '1.meta': null,
      '2.tags': '[]',
      '2.meta': '{"source":"","note":"line\\nbreak and tab\\t","n":1.5,"when":null,"nested":{"k":[]}}',
    },
  },
  'nested empty': {
    rows: 2,
    types: { empty_list: 'JSON', empty_object: 'JSON', null_then_list: 'JSON', list_of_empty: 'JSON', object_of_empty: 'JSON' },
    cells: { '0.empty_list': '[]', '0.empty_object': '{}', '0.null_then_list': null, '1.null_then_list': '[1]', '0.list_of_empty': '[{}]', '1.object_of_empty': '{"l":[],"o":{}}' },
  },
  // `error` is null through the first chunk: a column from the start,
  // typed as text by the chunk where "timeout" comes, so it reads as text
  // and not as its JSON in quotes.
  'nulls, then text': {
    rows: 4,
    names: ['id', 'error'],
    types: { id: 'BIGINT', error: 'VARCHAR' },
    cells: { '0.error': null, '1.error': null, '2.error': 'timeout', '3.error': null },
    late: [],
  },
  // A blank line and a line of spaces are no rows.
  'blank lines': {
    rows: 3,
    names: ['a'],
    types: { a: 'BIGINT' },
    cells: { '0.a': '1', '1.a': '2', '2.a': '3' },
  },
  // The third line isn't JSON.
  'not JSON': {
    refused: "lines-not-json.jsonl isn't JSON Lines. Its line 3 isn't JSON.",
  },
  'not objects': {
    refused: "lines-not-objects.jsonl isn't JSON Lines. Some of its lines aren't objects.",
  },
  'one object, pretty': {
    refused: "one-object-pretty.json isn't JSON Lines. Its first line isn't one whole object.",
  },
  'keys by case': {
    refused: 'names-case.jsonl has keys that differ only by their case:',
    says: ['"Name"', '"name"', '"NAME"', "Tycho can't show both"],
  },
};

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
