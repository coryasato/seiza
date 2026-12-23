// How a CSV is read, on native DuckDB: the test files in
// `fixtures-src/read/` (written by hand, one case a file) read as the crate
// reads a CSV, with the sniff and the options Tycho writes, against values
// written here by hand from the files' own text.
//
// The crate's side is `crate/src/read/check.rs`, one ignored test,
// `print_read_checks`, run until it asks for nothing: a reading is written
// from the answers before it (the sniff with the visitor's corrections,
// the dates' candidate formats, the type a column read as numbers takes,
// the opening's read of the first chunk, each chunk's guarded `CREATE` and
// the column its failure widens, the page of every row), so each run
// prints the next statement each case needs, this script runs it and keeps
// its answer or its error (`TYCHO_READ_ANSWERS`), and the crate reads them.
//
// What it holds the crate to, by hand:
// - a ZIP code's zeros kept as text and said at the opening, read as
//   numbers, and a column read as text;
// - zeros in a later chunk widening their number column from there, never
//   a column the visitor read as numbers;
// - a day-first date's day and a month-first one's, the order said, an
//   order that doesn't fit, and a column both orders read (said, and
//   widened by a later chunk's 25th month);
// - a header whose quote never closes refused, never opened as no rows;
// - cells holding the guard's words and DuckDB's widening nothing but the
//   column DuckDB's error names;
// - a decimal comma's number with and without thousands marks, and commas
//   as thousands marks;
// - each delimiter's columns, and a first row as data;
// - the copied SQL over each file of one chunk compressed (named `.gz`, and
//   not), and over one never compressed that kept a `.gz`, reading the
//   page's own rows; over one padded with zeros, refused by DuckDB, as the
//   line above it says.
//
// And the guard against `read_csv` itself: for each of the numbers'
// settings and each family of number, a file a value read by `read_csv`
// with the column's type and by the guard (the column as text, cast as the
// crate writes `read_csv`'s rule): the same number or both refused, but a
// value that starts with a zero, then a digit, which the guard alone
// refuses, as the sniffer keeps one as text (`01,234`, `01.5`). A DuckDB
// bump that changes how `read_csv` reads the marks fails here.
//
// Run: just tycho read-check (needs `just tycho data-deps`).

import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';

const READ = join(import.meta.dirname, 'fixtures-src/read');
const dir = mkdtempSync(join(tmpdir(), 'tycho-read-'));
process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
const answersFile = join(dir, 'answers.json');
const work = join(dir, 'work');
mkdirSync(work);

type Line = Record<string, unknown>;
type Answer = { columns: string[]; rows: unknown[][] } | { error: string };
const answers: Record<string, Answer> = {};

/** One run of the crate's side: its JSON lines, checked against its count. */
function pass(): Line[] {
  writeFileSync(answersFile, JSON.stringify(answers));
  const output = execFileSync('cargo', ['test', '-q', '-p', 'tycho', 'print_read_checks', '--', '--ignored', '--nocapture'], {
    encoding: 'utf8',
    env: { ...process.env, TYCHO_READ_DIR: READ, TYCHO_READ_ANSWERS: answersFile, TYCHO_READ_WORK: work },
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
    console.log(`FAIL  print_read_checks printed ${cases} cases and ${last && 'cases' in last ? `said ${String(last.cases)}` : 'no count'}: it stopped partway (read cargo's output)`);
    process.exit(1);
  }
  return lines;
}

const db = await DuckDBInstance.create(':memory:');
const connection = await db.connect();
async function ask(sql: string): Promise<Answer> {
  try {
    const reader = await connection.runAndReadAll(sql);
    return { columns: reader.columnNames(), rows: reader.getRowsJson() as unknown[][] };
  } catch (error) {
    return { error: error instanceof Error ? error.message : String(error) };
  }
}

let failed = 0;
const check = (name: string, ok: boolean, detail: string) => {
  if (!ok) failed++;
  if (!ok) console.log(`FAIL  ${name}: ${detail}`);
};

// ------------------------------------------------ the cases, run to their end

interface Done {
  /** Why the open was refused, where it was: nothing else is said. */
  refused?: string;
  delimiter: string;
  header: boolean;
  dates: string | null;
  timestamps: string | null;
  columns: [string, string][];
  rows: number;
  widened: { column: string; chunk: number; why: string }[];
  /** The copied SQL over the file compressed, and whether DuckDB refuses it. */
  compressed: { sql: string; refused: boolean }[];
  zeros: [string, string][];
  bothWays: [string, string, string][];
  firstDate: string;
}
let lines = pass();
for (const statement of (lines.find((line) => 'setup' in line)?.setup ?? []) as string[]) await connection.run(statement);
const marks = lines.filter((line) => 'marks' in line) as unknown as { marks: string; plain: string; guarded: string }[];
let asked = 0;
for (let round = 0; round < 40; round++) {
  const asks = lines.filter((line) => 'ask' in line) as unknown as { case: string; ask: string; sql: string }[];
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

// ------------------------------------------------ what each must read, by hand

interface Expected {
  /** The open refused, saying this. */
  refused?: string;
  delimiter?: string;
  header?: boolean;
  dates?: string | null;
  rows: number;
  /** Every column's name, in the file's order. */
  names?: string[];
  /** A column's type, as each chunk reads it once the file is in. */
  types?: Record<string, string>;
  /** `row.column`: the cell as text (a number as DuckDB writes it). */
  cells?: Record<string, string | null>;
  widened?: string[];
  zeros?: string[];
  bothWays?: string[];
  /** The facts' "Dates" row: the first date column's first value as the
   *  file writes it and the order it was read in, or `none`. */
  firstDate?: string;
}
const EXPECTED: Record<string, Expected> = {
  // 02134 stays 02134; `-05` is a number; the later chunk's units, 05, is
  // a zero then a digit in a number column: text from there, its earlier 3
  // written "3".
  zeros: {
    delimiter: ',',
    header: true,
    rows: 8,
    types: { order_id: 'BIGINT', postal_code: 'VARCHAR', amount: 'DOUBLE', units: 'VARCHAR', delta: 'BIGINT', serial: 'VARCHAR' },
    cells: { '0.postal_code': '02134', '2.postal_code': '00501', '6.postal_code': '02139', '0.serial': '007', '5.serial': '000', '0.delta': '-5', '0.units': '3', '6.units': '05', '7.units': '6', '0.amount': '19.99', '6.order_id': '1007' },
    widened: ['units in chunk 1: zeros'],
    zeros: ['postal_code 02134', 'serial 007'],
    bothWays: [],
  },
  // Read as numbers: 2134, and the later chunk's 02139 is 2139, unguarded.
  'zeros, postal_code as numbers': {
    rows: 8,
    types: { postal_code: 'BIGINT', units: 'VARCHAR' },
    cells: { '0.postal_code': '2134', '2.postal_code': '501', '1.postal_code': '10001', '6.postal_code': '2139' },
    widened: ['units in chunk 1: zeros'],
    zeros: ['serial 007'],
  },
  'zeros, order_id as text': {
    rows: 6,
    types: { order_id: 'VARCHAR', units: 'BIGINT' },
    cells: { '0.order_id': '1001', '0.units': '3' },
    widened: [],
    // A column the visitor read as text isn't said.
    zeros: ['postal_code 02134', 'serial 007'],
  },
  // One edge a column. Text to the sniffer: a leading zero (lead), 01.5
  // (lead_dec), +05 (plus), 000 among numbers (all_zero), one 0123
  // (one_late). Numbers: a lone 0, 0.5, -05, 1e05. The opening says the
  // three that are all digits. The later chunk's plain, 02134, widens it.
  "zeros' edges": {
    rows: 7,
    types: { lead: 'VARCHAR', lone: 'BIGINT', dec: 'DOUBLE', lead_dec: 'VARCHAR', neg: 'BIGINT', plus: 'VARCHAR', exp: 'DOUBLE', all_zero: 'VARCHAR', one_late: 'VARCHAR', plain: 'VARCHAR' },
    cells: { '0.lead': '02134', '0.lone': '0', '0.dec': '0.5', '0.lead_dec': '01.5', '0.neg': '-5', '0.plus': '+05', '0.exp': '100000.0', '0.all_zero': '000', '4.one_late': '0123', '4.plain': '11', '5.plain': '02134', '6.plain': '00501', '5.lead': '55', '5.neg': '1' },
    widened: ['plain in chunk 1: zeros'],
    zeros: ['lead 02134', 'all_zero 000', 'one_late 0123'],
  },
  // 01.5 read as numbers is 1.5, never a whole number.
  "zeros' edges, lead_dec as numbers": {
    rows: 5,
    types: { lead_dec: 'DOUBLE' },
    cells: { '0.lead_dec': '1.5', '2.lead_dec': '0.5', '3.lead_dec': '10.0' },
    widened: [],
    zeros: ['lead 02134', 'all_zero 000', 'one_late 0123'],
  },
  // 13/02/2026 can only be the 13th of February: nothing to say.
  'dates day first': {
    dates: '%d/%m/%Y',
    rows: 4,
    types: { issued: 'DATE', paid_at: 'TIMESTAMP' },
    cells: { '0.issued': '2026-02-13', '1.issued': '2025-12-25', '2.issued': '2026-10-03', '0.paid_at': '2026-02-13 09:30:00', '3.paid_at': '2026-01-31 23:59:59' },
    widened: [],
    bothWays: [],
    firstDate: '13/02/2026 day first',
  },
  // 02/13/2026: the sniffer finds the dates, and leaves the timestamps text.
  'dates month first': {
    dates: '%m/%d/%Y',
    rows: 4,
    types: { issued: 'DATE', paid_at: 'VARCHAR' },
    cells: { '0.issued': '2026-02-13', '2.issued': '2026-10-03', '0.paid_at': '02/13/2026 09:30:00' },
    bothWays: [],
    firstDate: '02/13/2026 month first',
  },
  // Said: the timestamps read too.
  'dates month first, said': {
    dates: '%m/%d/%Y',
    rows: 4,
    types: { issued: 'DATE', paid_at: 'TIMESTAMP' },
    cells: { '0.issued': '2026-02-13', '0.paid_at': '2026-02-13 09:30:00', '1.paid_at': '2025-12-26 14:05:10', '2.paid_at': '2026-10-04 08:00:00' },
    widened: [],
    bothWays: [],
  },
  // An order that doesn't fit (a 13th month): the columns are text.
  'dates day first, read month first': {
    rows: 4,
    types: { issued: 'VARCHAR', paid_at: 'VARCHAR' },
    cells: { '0.issued': '13/02/2026', '0.paid_at': '13/02/2026 09:30:00' },
    widened: [],
    // No column reads as a date.
    firstDate: 'none',
  },
  // 03/10/2026 reads both ways and is read day first, said. The later
  // chunk's 12/25/2026 doesn't fit: text from there, the earlier dates
  // written as the dates they were read as.
  'dates both': {
    dates: '%d/%m/%Y',
    rows: 6,
    types: { issued: 'VARCHAR', total: 'DOUBLE' },
    cells: { '0.issued': '2026-10-03', '1.issued': '2026-02-01', '4.issued': '12/25/2026', '5.issued': '07/08/2026', '4.total': '64.0' },
    widened: ['issued in chunk 1: value'],
    bothWays: ['issued 03/10/2026 day first'],
    firstDate: '03/10/2026 day first',
  },
  // Read month first: the 10th of March, and the later chunk's Christmas.
  'dates both, read month first': {
    dates: '%m/%d/%Y',
    rows: 6,
    types: { issued: 'DATE' },
    cells: { '0.issued': '2026-03-10', '1.issued': '2026-01-02', '4.issued': '2026-12-25', '5.issued': '2026-07-08' },
    widened: [],
    bothWays: [],
    firstDate: '03/10/2026 month first',
  },
  // 12,5 is text until the visitor says the comma is the decimal's.
  'decimal comma, as found': { delimiter: ';', rows: 4, types: { menge: 'BIGINT', preis: 'VARCHAR', gewicht: 'VARCHAR' }, cells: { '0.preis': '12,5' } },
  'decimal comma': {
    delimiter: ';',
    rows: 4,
    types: { menge: 'BIGINT', preis: 'DOUBLE', gewicht: 'DOUBLE' },
    cells: { '0.preis': '12.5', '1.preis': '3.75', '2.preis': '120.0', '3.preis': '0.05', '0.gewicht': '0.25', '3.menge': '1000' },
    widened: [],
  },
  // 1.234,56 is 1234.56, and 1.000 a thousand.
  'decimal comma with thousands': {
    delimiter: ';',
    rows: 4,
    types: { umsatz: 'DOUBLE', anteil: 'DOUBLE' },
    cells: { '0.umsatz': '1234.56', '1.umsatz': '12345678.9', '2.umsatz': '987.65', '3.umsatz': '1000.0', '0.anteil': '12.5', '2.anteil': '0.5', '0.menge': '100', '3.menge': '1000' },
    widened: [],
  },
  // "1,234.56", quoted, with commas as thousands marks.
  thousands: {
    delimiter: ',',
    rows: 4,
    types: { revenue: 'DOUBLE' },
    cells: { '0.revenue': '1234.56', '1.revenue': '12345678.9', '2.revenue': '987.65', '3.revenue': '1000.0', '3.units': '1000' },
    widened: [],
  },
  tab: { delimiter: '\t', rows: 4, names: ['id', 'name', 'mass', 'seen'], types: { seen: 'DATE' }, cells: { '0.name': 'Ceres', '3.seen': '1807-03-29', '1.id': '2' } },
  pipe: { delimiter: '|', rows: 4, names: ['id', 'name', 'mass', 'seen'], cells: { '2.name': 'Juno', '0.seen': '1801-01-01' } },
  // "Smith, John;paid, in full": the sniffer takes the commas, skips the
  // `name;note` line, which has none, and takes Smith's row for the names.
  'semicolon missed': { delimiter: ',', header: true, rows: 4 },
  semicolon: {
    delimiter: ';',
    rows: 5,
    names: ['name', 'note'],
    cells: { '0.name': 'Smith, John', '0.note': 'paid, in full', '4.name': 'Lee, Kim', '4.note': 'none, yet' },
  },
  // Every column text: the sniffer takes Ceres's row for the names.
  'first row data, as found': { header: true, rows: 3, names: ['Ceres', 'dwarf planet', 'Piazzi'] },
  'first row as data': {
    header: false,
    rows: 4,
    names: ['column0', 'column1', 'column2'],
    cells: { '0.column0': 'Ceres', '0.column1': 'dwarf planet', '3.column2': 'Olbers' },
  },
  // `"name,…` opens a field the file never closes: DuckDB reads the whole
  // file as one header field and answers no rows, which isn't a header
  // alone.
  'a quote that never closes': {
    rows: 0,
    refused: 'DuckDB read no rows from the lines after its header: a quote there may open a field that never closes',
  },
  // The later chunk's `not a date` fails `issued` on a line that also
  // holds the guard's words and DuckDB's own naming `amount`: `issued`
  // widens, `amount` stays a number, and the words are the note's text.
  "the guard's words in a cell": {
    rows: 5,
    types: { issued: 'VARCHAR', note: 'VARCHAR', amount: 'BIGINT' },
    cells: { '0.issued': '2026-01-02', '3.issued': 'not a date', '1.note': 'tycho-guard zeros 2', '2.note': 'tycho-guard value 0', '3.amount': '8', '4.amount': '9' },
    widened: ['issued in chunk 1: value'],
  },
  // A real header read as data: its words are the first row, so the
  // numbers' column is text.
  'a header as data': {
    header: false,
    rows: 4,
    names: ['column0', 'column1', 'column2'],
    types: { column1: 'VARCHAR' },
    cells: { '0.column0': 'station', '0.column1': 'reading', '1.column1': '12', '3.column0': 'KORD' },
  },
};

let copies = 0;
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
for (const [name, read] of done) {
  const expected = EXPECTED[name];
  if (!expected) {
    check(name, false, 'the crate has a case this script holds no values for');
    continue;
  }
  const before = failed;
  if (expected.refused !== undefined || read.refused !== undefined) {
    check(name, read.refused === expected.refused, `refused ${JSON.stringify(read.refused ?? null)}, not ${JSON.stringify(expected.refused ?? null)}`);
    if (failed === before) console.log(`ok    ${name}`);
    continue;
  }
  for (const key of ['delimiter', 'header', 'dates', 'rows'] as const) {
    if (expected[key] !== undefined) check(name, read[key] === expected[key], `${key} is ${JSON.stringify(read[key])}, not ${JSON.stringify(expected[key])}`);
  }
  const names = read.columns.map(([column]) => column);
  if (expected.names) check(name, same(names, expected.names), `its columns are ${names.join(', ')}, not ${expected.names.join(', ')}`);
  for (const [column, type] of Object.entries(expected.types ?? {})) {
    const found = read.columns.find(([had]) => had === column)?.[1];
    check(name, found === type, `${column} is ${found ?? 'not there'}, not ${type}`);
  }
  const page = answers[`${name}/page`];
  if (!page || 'error' in page) {
    check(name, false, `its page failed: ${page ? page.error.split('\n')[0] : 'never asked'}`);
    continue;
  }
  check(name, page.rows.length === read.rows, `its page holds ${page.rows.length} rows of ${read.rows}`);
  check(name, same(page.columns, names), `its page's columns are ${page.columns.join(', ')}, the reading's ${names.join(', ')}`);
  for (const { sql, refused } of read.compressed) {
    const copied = await ask(sql);
    copies++;
    if (refused) check(name, 'error' in copied && copied.error.includes('not a GZIP stream'), `DuckDB doesn't refuse a file padded with zeros, as its comment line says: ${JSON.stringify(copied).slice(0, 200)} (${sql})`);
    else if ('error' in copied) check(name, false, `the copied SQL failed: ${copied.error.split('\n')[0]} (${sql})`);
    else check(name, same(copied.columns, names) && same(copied.rows, page.rows), `the copied SQL reads ${JSON.stringify(copied.rows.slice(0, 2))}…, the page ${JSON.stringify(page.rows.slice(0, 2))}… (${sql})`);
  }
  for (const [cell, value] of Object.entries(expected.cells ?? {})) {
    const [row, column] = [Number(cell.slice(0, cell.indexOf('.'))), cell.slice(cell.indexOf('.') + 1)];
    const found = page.rows[row]?.[page.columns.indexOf(column)];
    const text = found === null || found === undefined ? null : String(found);
    // A double as DuckDB's text writes it and as JSON does: the same number.
    const alike = text === value || (text !== null && value !== null && /^-?[\d.e+]+$/i.test(value) && Number(text) === Number(value) && typeof found === 'number');
    check(name, alike, `row ${row}'s ${column} is ${JSON.stringify(found)}, not ${JSON.stringify(value)}`);
  }
  const lists: [keyof Expected, string[]][] = [
    ['widened', read.widened.map((widened) => `${widened.column} in chunk ${widened.chunk}: ${widened.why}`)],
    ['zeros', read.zeros.map((zeros) => zeros.join(' '))],
    ['bothWays', read.bothWays.map((dates) => dates.join(' '))],
  ];
  if (expected.firstDate !== undefined) check(name, read.firstDate === expected.firstDate, `firstDate: ${JSON.stringify(read.firstDate)}, not ${JSON.stringify(expected.firstDate)}`);
  for (const [key, found] of lists) {
    const wanted = expected[key] as string[] | undefined;
    if (wanted) check(name, same(found, wanted), `${key}: ${JSON.stringify(found)}, not ${JSON.stringify(wanted)}`);
  }
  if (failed === before) console.log(`ok    ${name}`);
}
for (const name of Object.keys(EXPECTED)) {
  if (!done.has(name)) check(name, false, 'the crate has no such case');
}

check('the compressed copies', copies > 40, `the crate printed ${copies}`);

// ------------------------------------------------ the guard against read_csv

// Each as a field of its own, quoted, in a file of one row.
const VALUES = [
  '12', '0', '1.0', '1.5', '1e2', ' 12', '12 ', '+5', '-5', '-05', '+05', '0.5', '00.5', '0x10', '1_000', '1,000', '1.000', '1.234,5', '12,5', '.5', '5.', ',5', 'inf', 'nan', 'true', 'abc',
  '9223372036854775807', '9223372036854775808', '1.000.000', '1,000,000', '1,234.56', '1.234,56', '1,2', '0,5', '00,5', '1.2.3', '1,2,3', '-1.000', '-1,5', '1e2,5', '1 000',
  '02134', '007', '00', '000123', ' 012', '012 ', '01,234', '01.234', '01.5', '0,05', '-012',
];
// Read as the guard reads them: a zero, then a digit, whatever follows.
const ZEROS = /^0[0-9]/;
const valueFile = join(dir, 'value.csv');
let compared = 0;
for (const form of marks) {
  const differ: string[] = [];
  for (const value of VALUES) {
    writeFileSync(valueFile, `"${value}"\n`);
    const read = async (create: string, table: string) => {
      await connection.run(`DROP TABLE IF EXISTS ${table}`);
      const made = await ask(create.replaceAll('@FILE@', valueFile.replaceAll("'", "''")));
      if ('error' in made) return /tycho-guard zeros/.test(made.error) ? 'zeros' : 'refused';
      const cell = await ask(`SELECT CAST(v AS VARCHAR) FROM ${table}`);
      return 'error' in cell ? `error ${cell.error}` : `read ${String(cell.rows[0]?.[0])}`;
    };
    const plain = await read(form.plain, 'marks_plain');
    const guarded = await read(form.guarded, 'marks_guarded');
    compared++;
    // The guard alone refuses a value that starts with a zero, then a
    // digit, padded or not.
    const wanted = ZEROS.test(value.trim()) ? 'zeros' : plain;
    if (guarded !== wanted) differ.push(`${JSON.stringify(value)}: read_csv ${plain}, the guard ${guarded}`);
  }
  check(`the guard, ${form.marks}`, differ.length === 0, differ.join('; '));
  if (differ.length === 0) console.log(`ok    the guard reads ${VALUES.length} values as read_csv does: ${form.marks}`);
}
check('the guard', marks.length === 6, `the crate printed ${marks.length} forms of 6`);

const version = String((await ask('SELECT version()') as { rows: unknown[][] }).rows[0]?.[0]);
console.log(`\n${done.size} cases in ${asked} statements, ${compared} values compared, on DuckDB ${version}`);
console.log(failed ? `FAIL: ${failed} checks failed` : 'ok: every check passed');
process.exit(failed ? 1 : 0);
