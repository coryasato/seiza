// A grouping's counts on native DuckDB, over GCAT: for each kind of key
// (one, several, a period, NULL, a period's NULL, a zoned time, under
// filters), a group's count against the count of its "Show rows" view's
// rows; each period of a date, dates past what a timestamp holds among
// them, against its first day written by hand; for "Show all rows", the rows its groups hold against the rows its
// condition keeps; `duplicates`' rows; nested keys that DuckDB calls equal
// and prints apart (`[0.0]` and `[-0.0]`), each text's group, rows, and
// counts against figures written by hand; and `in` and `not in`, with and
// without `null` in the list, against counts added up by hand. The SQL is
// the crate's own, printed one JSON line a case (`{"case", "expected",
// "actual"}`) by `crate/src/group.rs`'s ignored test `print_group_checks`;
// this runs both queries of each case and fails on any that differ or count
// nothing, or when the test's closing count is missing or doesn't match.
//
// Then a pivot's, in two passes, since its SQL is written from what a
// first query reads. `print_pivot_reads` prints each case's values' read
// (or, where a command carried the values, the row keys' read alone) and
// its rows' keys; this runs them and hands the answers back
// (`TYCHO_PIVOT_READS`) to `print_pivot_checks`, which prints each pivot as
// the workbench will store it. Of each, stored here as a table:
//
// - every cell's "Show rows" count equals the cell (a pivot of counts), a
//   zero cell's too, and every row's equals its count;
// - each row's cells sum to its count, and the counts to the rows in view,
//   which the stored table's own check (`stored_rows_sql`) says too, with
//   its largest cell;
// - **every cell against a plain `GROUP BY` of the keys and the spread
//   column written by hand below (`BY_HAND`), which shares none of the
//   pivot's code:** a period is `date_trunc` here, never the crate's
//   `Period::sql`, so a fault a cell and its "Show rows" share is caught;
// - the columns: at most 24 values, most rows first (a period's in time
//   order), NULL's where the rows hold one, "Other" where a value isn't
//   shown, and how many values and row keys the state kept (the row keys
//   exactly, a NULL key counted: two cases have one).
//
// Two cases read a table of hostile values made here (`tycho_hostile`:
// quotes, a semicolon, a comment, a newline, a keyword, a NUL), read and
// carried in a command: each is a column under exactly its label, never a
// name in the SQL, and the value holding a NUL is "Other"'s.
//
// Then the totals row's (`print_totals_checks`): for each case, its
// totals read from the rows (under a filter, by the semi join to the kept
// keys) against a query written here by hand (`TOTALS_BY_HAND`), every
// foldable total folded from the stored table against the same total read
// from the rows (integers and decimals exactly, doubles within 1e-9 of
// each other), the groups counted, shown, and NULL's among each, and the
// semi join's rows against "Show all rows"' for each filtered grouping.
//
// Run: just tycho group-check (which builds the first lines and pipes them
// here; the pivot's passes run cargo from here, and need TYCHO_GROUP_FILE),
// or, for the grouping's cases alone: node apps/tycho/data/group-check.ts
// --no-pivot < lines.jsonl

import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';

interface Case {
  case: string;
  expected: string;
  actual: string;
}

type Line = Record<string, unknown>;

/** A test's JSON lines, checked against its closing count. */
function linesOf(output: string, what: string): Line[] {
  const lines = output
    .split('\n')
    .filter((line) => line.startsWith('{'))
    .map((line) => JSON.parse(line) as Line);
  // The test's last line counts its cases: without it, or short of it, the
  // test stopped partway (a panic), whatever the cases printed say.
  const last = lines.pop();
  if (!last || !('cases' in last) || last.cases !== lines.length) {
    console.log(`FAIL  ${what} printed ${lines.length} cases and ${last && 'cases' in last ? `said ${String(last.cases)}` : 'no count'}: it stopped partway (run \`just tycho group-check\` and read cargo's output)`);
    process.exit(1);
  }
  return lines;
}

const cases = linesOf(readFileSync(0, 'utf8'), 'the test') as unknown as Case[];

const db = await DuckDBInstance.create(':memory:');
const connection = await db.connect();
type Cell = string | number | boolean | null;
const rowsOf = async (sql: string): Promise<Cell[][]> =>
  (await connection.runAndReadAll(sql)).getRows().map((row) => row.map((cell) => (typeof cell === 'bigint' ? Number(cell) : (cell as Cell))));
const count = async (sql: string): Promise<number> => {
  const rows = await rowsOf(sql);
  if (rows.length !== 1) throw new Error(`expected one row, got ${rows.length}: ${sql}`);
  return Number(rows[0]?.[0]);
};
const said = (n: number): string => n.toLocaleString('en-US');

let failed = 0;
for (const { case: name, expected, actual } of cases) {
  try {
    const [want, got] = [await count(expected), await count(actual)];
    const ok = want === got && want > 0;
    if (!ok) failed++;
    console.log(`${ok ? 'ok  ' : 'FAIL'}  ${name}: ${said(got)} rows${want === got ? '' : `, expected ${said(want)}`}`);
  } catch (error) {
    failed++;
    console.log(`FAIL  ${name}: ${(error as Error).message}`);
  }
}
let total = cases.length;

// ---------------------------------------------------------------- pivots

/** The hostile table's spread values, each with how many rows hold it (all
 *  different, so their order is known), and its header as Tycho draws it:
 *  the value, in double quotes where it reads as one of Tycho's own
 *  headers, holds a quote, or is empty. `null`: never a column. */
const NUL = 'a\u0000b';
const HOSTILE: { value: string | null; rows: number; label: string | null; carried?: false }[] = [
  { value: "it's", rows: 14, label: "it's" },
  { value: "a''b", rows: 13, label: "a''b" },
  { value: "x'; DROP TABLE t; --", rows: 12, label: "x'; DROP TABLE t; --" },
  { value: 'back\\slash', rows: 11, label: 'back\\slash' },
  { value: 'a -- comment', rows: 10, label: 'a -- comment' },
  { value: 'two\nlines', rows: 9, label: 'two\nlines' },
  { value: 'naïve ☄ 星', rows: 8, label: 'naïve ☄ 星' },
  { value: '', rows: 7, label: '""' },
  { value: 'select', rows: 6, label: 'select' },
  { value: 'NULL', rows: 5, label: '"NULL"' },
  { value: 'say "hi"', rows: 4, label: '"say ""hi"""' },
  // In the table and not in the carried list: "Other"'s there.
  { value: 'kept out', rows: 3, label: 'kept out', carried: false },
  { value: NUL, rows: 2, label: null },
  { value: null, rows: 1, label: 'NULL' },
];
/** The carried list's value the table hasn't: a column of empty cells. */
const NO_ROWS = 'no rows';

/** Each pivot case by hand: its keys and its spread as SQL over its rows,
 *  each as the text the pivot's own are read as. Written here, from the
 *  case's name alone. */
const gcat = (): string => `(SELECT *, CAST(launch_time AS TIMESTAMPTZ) AS zoned FROM read_parquet('${(process.env.TYCHO_GROUP_FILE ?? '').replaceAll("'", "''")}'))`;
const year = (column: string): string => `CAST(CAST(date_trunc('year', ${column}) AS DATE) AS VARCHAR)`;
interface ByHand {
  from: () => string;
  keys: string[];
  spread: string;
  where?: string;
  /** The cell's value where it isn't the count. */
  value?: string;
  /** A period's columns are in time order: how two values compare. */
  inTime?: (a: string, b: string) => number;
  /** A carried list: its columns are the command's, in its order. */
  carried?: string[];
}
const BY_HAND: Record<string, ByHand> = {
  'country across orbit': { from: gcat, keys: ['country'], spread: 'orbit' },
  'country across orbit, payloads': { from: gcat, keys: ['country'], spread: 'orbit', where: "object_type = 'Payload'" },
  'orbit across launch_date by year': { from: gcat, keys: ['orbit'], spread: year('launch_date'), inTime: (a, b) => a.localeCompare(b) },
  'launch_date by year across end_date by quarter': {
    from: gcat,
    keys: [year('launch_date')],
    spread: "CAST(CAST(date_trunc('quarter', end_date) AS DATE) AS VARCHAR)",
    inTime: (a, b) => a.localeCompare(b),
  },
  'country across vehicle': { from: gcat, keys: ['country'], spread: 'vehicle' },
  'object_type across launch_time by hour': { from: gcat, keys: ['object_type'], spread: 'CAST(hour(launch_time) AS VARCHAR)', inTime: (a, b) => Number(a) - Number(b) },
  // UTC: the zoned time read as the timestamp it was made from.
  'object_type across zoned by weekday': { from: gcat, keys: ['object_type'], spread: 'CAST(isodow(launch_time) AS VARCHAR)', inTime: (a, b) => Number(a) - Number(b) },
  'object_type, status across orbit_class': { from: gcat, keys: ['object_type', 'status'], spread: 'orbit_class' },
  'hostile values, read': { from: () => 'tycho_hostile', keys: ['k'], spread: 's' },
  'hostile values, carried': {
    from: () => 'tycho_hostile',
    keys: ['k'],
    spread: 's',
    carried: [...HOSTILE.filter((entry) => entry.value !== null && entry.value !== NUL && entry.carried !== false).map((entry) => entry.value as string), NO_ROWS],
  },
  'orbit across object_type sum(mass_kg), under a filter': { from: gcat, keys: ['orbit'], spread: 'object_type', where: 'inclination_deg >= 90', value: 'sum(mass_kg)' },
};

const CAP = 24;
const KEY = '\u001f';
const keyOf = (keys: Cell[]): string => keys.map((key) => (key === null ? '\u0000' : String(key))).join(KEY);

interface Column {
  name: string;
  label: string;
  part: 'value' | 'null' | 'other';
  value: string | null;
}
interface Pivot {
  pivot: string;
  table: string;
  create: string;
  read: string;
  stored: string;
  view: string;
  keys: number;
  columns: Column[];
  groups: number | null;
  of: number | null;
  counted: boolean;
  totals: string[];
  cells: string[][];
}

/** One pivot, checked: what failed, in words. */
async function checkPivot(pivot: Pivot, readKeys: Cell[][]): Promise<string[]> {
  const wrong: string[] = [];
  const fail = (text: string): void => {
    if (wrong.length < 8) wrong.push(text);
    else if (wrong.length === 8) wrong.push('… and more');
  };
  const hand = BY_HAND[pivot.pivot];
  if (!hand) return [`no case by hand named ${pivot.pivot}: write it in BY_HAND`];
  await connection.run(pivot.create);
  const table = await rowsOf(pivot.read);
  const view = await count(pivot.view);
  const nk = pivot.keys;

  // By hand: each row's key, each spread value (NULL its own), its count
  // and its value.
  const where = hand.where ? ` WHERE ${hand.where}` : '';
  const grouped = await rowsOf(
    `SELECT ${hand.keys.map((key) => `CAST(${key} AS VARCHAR)`).join(', ')}, ${hand.spread} AS s, count(*) AS n, ${hand.value ?? 'count(*)'} AS v FROM ${hand.from()}${where} GROUP BY ALL`,
  );
  const byHand = new Map<string, Map<string | null, { n: number; v: number | null }>>();
  const valueRows = new Map<string | null, number>();
  for (const row of grouped) {
    const key = keyOf(row.slice(0, nk));
    const s = row[nk] as string | null;
    const n = Number(row[nk + 1]);
    const v = row[nk + 2] === null ? null : Number(row[nk + 2]);
    if (!byHand.has(key)) byHand.set(key, new Map());
    byHand.get(key)?.set(s, { n, v });
    valueRows.set(s, (valueRows.get(s) ?? 0) + n);
  }

  // The columns: which values, and in what order.
  const shown = pivot.columns.filter((column) => column.part === 'value').map((column) => column.value as string);
  const nullColumn = pivot.columns.findIndex((column) => column.part === 'null');
  const otherColumn = pivot.columns.findIndex((column) => column.part === 'other');
  pivot.columns.forEach((column, at) => {
    if (column.name !== `c${at}`) fail(`column ${at} is named ${column.name} in the SQL, not c${at}`);
  });
  if (otherColumn !== -1 && otherColumn !== pivot.columns.length - 1) fail('"Other" is not the last column');
  if (shown.length > CAP) fail(`${shown.length} values are columns, over the cap of ${CAP}`);
  // A value no literal is written of (the NUL's) is never a column.
  const values = [...valueRows.keys()].filter((value): value is string => value !== null);
  const writable = values.filter((value) => !value.includes('\u0000'));
  if (hand.carried) {
    if (JSON.stringify(shown) !== JSON.stringify(hand.carried)) fail(`the columns are ${JSON.stringify(shown)}, and the command carried ${JSON.stringify(hand.carried)}`);
    if (nullColumn !== shown.length || otherColumn !== shown.length + 1) fail("a carried list's NULL and Other columns don't follow its values");
    if (pivot.of !== null) fail(`a carried list says ${pivot.of} values, and nothing counted them`);
  } else {
    // The most rows first, ties by value; a period's the same ones, in
    // time order.
    const ranked = writable.sort((a, b) => (valueRows.get(b) ?? 0) - (valueRows.get(a) ?? 0) || (hand.inTime ? hand.inTime(a, b) : a < b ? -1 : a > b ? 1 : 0)).slice(0, CAP);
    const least = Math.min(...ranked.map((value) => valueRows.get(value) ?? 0));
    for (const value of shown) {
      if ((valueRows.get(value) ?? 0) < least) fail(`${JSON.stringify(value)} is a column with ${valueRows.get(value) ?? 0} rows, under the ${CAP} with the most`);
    }
    if (shown.length !== ranked.length) fail(`${shown.length} values are columns, of ${ranked.length} expected`);
    const ordered = hand.inTime ? [...shown].sort(hand.inTime) : [...shown].sort((a, b) => (valueRows.get(b) ?? 0) - (valueRows.get(a) ?? 0));
    if (JSON.stringify(ordered.map((value) => (hand.inTime ? value : valueRows.get(value)))) !== JSON.stringify(shown.map((value) => (hand.inTime ? value : valueRows.get(value))))) {
      fail(`the columns aren't in order: ${JSON.stringify(shown)}`);
    }
    const nulls = valueRows.get(null) ?? 0;
    if ((nulls > 0) !== (nullColumn !== -1)) fail(nulls > 0 ? `${nulls} rows hold NULL and it has no column` : 'NULL has a column and no rows');
    if (nulls > 0 && nullColumn !== -1) {
      if (hand.inTime) {
        if (nullColumn !== shown.length) fail("a period's NULL column isn't last before Other");
      } else {
        const before = pivot.columns.slice(0, nullColumn).filter((column) => column.part === 'value');
        const after = pivot.columns.slice(nullColumn + 1).filter((column) => column.part === 'value');
        if (before.some((column) => (valueRows.get(column.value) ?? 0) < nulls) || after.some((column) => (valueRows.get(column.value) ?? 0) >= nulls)) {
          fail("NULL's column isn't in its place by its rows");
        }
      }
    }
    if ((values.length > shown.length) !== (otherColumn !== -1)) fail(values.length > shown.length ? 'a value is not shown and there is no "Other"' : '"Other" with every value shown');
    if (pivot.of !== values.length) fail(`the state says ${pivot.of} values, and there are ${values.length}`);
  }
  // The row keys, counted exactly, a NULL key among them.
  if (pivot.groups !== byHand.size) fail(`the state says ${pivot.groups} row keys, and there are ${byHand.size}`);

  // The rows: every key by hand, once, in the order the keys were read.
  if (table.length !== byHand.size) fail(`${table.length} rows, and ${byHand.size} keys by hand`);
  if (readKeys.length !== table.length) fail(`${readKeys.length} keys read, and ${table.length} rows`);
  const rowAt = new Map(table.map((row, at) => [keyOf(row.slice(0, nk)), at]));
  let counts = 0;
  let largest = 0;
  for (const row of table) {
    const key = keyOf(row.slice(0, nk));
    const said = `row ${JSON.stringify(row.slice(0, nk))}`;
    const cells = byHand.get(key);
    if (!cells) {
      fail(`${said} is no key by hand`);
      continue;
    }
    const rowCount = Number(row[nk]);
    counts += rowCount;
    const byHandCount = [...cells.values()].reduce((sum, cell) => sum + cell.n, 0);
    if (rowCount !== byHandCount) fail(`${said}: count ${rowCount}, by hand ${byHandCount}`);
    let summed = 0;
    pivot.columns.forEach((column, at) => {
      const got = row[nk + 1 + at] === null ? null : Number(row[nk + 1 + at]);
      // By hand: the value's group, NULL's, or every group not shown.
      const of = column.part === 'value' ? [cells.get(column.value)] : column.part === 'null' ? [cells.get(null)] : [...cells.entries()].filter(([value]) => value !== null && !shown.includes(value)).map(([, cell]) => cell);
      const groups = of.filter((cell): cell is { n: number; v: number | null } => cell !== undefined);
      let want: number | null;
      if (pivot.counted) {
        want = groups.reduce((sum, cell) => sum + cell.n, 0);
      } else {
        // A sum's cell with no rows, or whose rows all hold NULL, is NULL.
        const held = groups.map((cell) => cell.v).filter((v): v is number => v !== null);
        want = held.length ? held.reduce((sum, v) => sum + v, 0) : null;
      }
      const same = got === null || want === null ? got === want : Math.abs(got - want) <= 1e-6 * Math.max(1, Math.abs(want));
      if (!same) fail(`${said}, column ${JSON.stringify(column.label)}: ${got}, by hand ${want}`);
      if (got !== null) {
        summed += got;
        largest = Math.max(largest, Math.abs(got));
      }
    });
    if (pivot.counted && summed !== rowCount) fail(`${said}: its cells sum to ${summed}, and its count is ${rowCount}`);
  }
  if (counts !== view) fail(`the counts sum to ${counts}, and ${view} rows are in view`);
  if (view === 0) fail('no rows in view');

  // The stored table's own check: its groups, the rows it grouped, and
  // its largest cell from zero.
  const stored = (await rowsOf(pivot.stored))[0] ?? [];
  if (Number(stored[0]) !== table.length || Number(stored[1]) !== view) fail(`the stored check says ${stored[0]} groups of ${stored[1]} rows, and there are ${table.length} of ${view}`);
  if (Math.abs(Number(stored[5]) - largest) > 1e-6 * Math.max(1, largest)) fail(`the stored check says the largest cell is ${stored[5]}, and it is ${largest}`);

  // "Show rows": every row's count, and every cell's, zero cells too.
  let asked = 0;
  for (const [at, keys] of readKeys.entries()) {
    const said = `row ${JSON.stringify(keys)}`;
    const row = table[rowAt.get(keyOf(keys)) ?? -1];
    if (!row) {
      fail(`${said} was read as a key and is no row`);
      continue;
    }
    const totalSql = pivot.totals[at];
    if (totalSql === undefined || (await count(totalSql)) !== Number(row[nk])) fail(`${said}: its "Show rows" isn't its count, ${row[nk]}`);
    asked++;
    if (!pivot.counted) continue;
    for (const [column, sql] of (pivot.cells[at] ?? []).entries()) {
      const rows = await count(sql);
      asked++;
      if (rows !== Number(row[nk + 1 + column])) fail(`${said}, column ${JSON.stringify(pivot.columns[column]?.label)}: the cell is ${row[nk + 1 + column]}, and its "Show rows" has ${rows}`);
    }
    if ((pivot.cells[at] ?? []).length !== pivot.columns.length) fail(`${said}: ${(pivot.cells[at] ?? []).length} cells' rows for ${pivot.columns.length} columns`);
  }

  // The hostile values: each a column under exactly its label.
  if (hand.from() === 'tycho_hostile') {
    for (const entry of HOSTILE) {
      const column = pivot.columns.find((column) => (entry.value === null ? column.part === 'null' : column.part === 'value' && column.value === entry.value));
      const expected = entry.label !== null && !(hand.carried && entry.carried === false);
      if (expected !== (column !== undefined)) fail(`${JSON.stringify(entry.value)} ${expected ? 'is no column' : 'is a column'}`);
      if (column && column.label !== entry.label) fail(`${JSON.stringify(entry.value)}'s header is ${JSON.stringify(column.label)}, not ${JSON.stringify(entry.label)}`);
      // Its cells are its rows: one key holds them all.
      if (column && pivot.counted) {
        const at = pivot.columns.indexOf(column);
        const cell = Number(table[0]?.[nk + 1 + at]);
        if (cell !== entry.rows) fail(`${JSON.stringify(entry.value)}'s cell is ${cell}, and ${entry.rows} rows hold it`);
      }
    }
    if (hand.carried) {
      const empty = pivot.columns.findIndex((column) => column.value === NO_ROWS);
      if (empty === -1 || Number(table[0]?.[nk + 1 + empty]) !== 0) fail('the carried value with no rows is not a column of empty cells');
      const other = Number(table[0]?.[nk + 1 + otherColumn]);
      if (other !== 5) fail(`"Other" holds ${other} rows, and the value the list misses and the NUL's hold 5`);
    } else if (Number(table[0]?.[nk + 1 + otherColumn]) !== 2) {
      fail('"Other" doesn\'t hold the NUL\'s 2 rows');
    }
  }
  if (!wrong.length) console.log(`ok    pivot: ${pivot.pivot}: ${said(table.length)} rows by ${pivot.columns.length} columns, ${said(asked)} "Show rows" counted, ${said(view)} rows in view`);
  return wrong;
}

if (!process.argv.includes('--no-pivot')) {
  if (!process.env.TYCHO_GROUP_FILE) {
    console.log('FAIL  the pivot\'s cases need TYCHO_GROUP_FILE (run `just tycho group-check`)');
    process.exit(1);
  }
  await connection.run('CREATE TABLE tycho_hostile (k VARCHAR, s VARCHAR)');
  for (const entry of HOSTILE) {
    const insert = await connection.prepare('INSERT INTO tycho_hostile SELECT ?, ? FROM range(?)');
    insert.bindVarchar(1, 'one key');
    if (entry.value === null) insert.bindNull(2);
    else insert.bindVarchar(2, entry.value);
    insert.bindInteger(3, entry.rows);
    await insert.run();
  }
  const held = await count(`SELECT count(*) FROM tycho_hostile WHERE s = 'a' || chr(0) || 'b'`);
  if (held !== 2) {
    console.log(`FAIL  the hostile table holds ${held} rows of the value with a NUL, not 2`);
    process.exit(1);
  }
  const cargo = (test: string, env: Record<string, string>): string =>
    execFileSync('cargo', ['test', '-q', '-p', 'tycho', test, '--', '--ignored', '--nocapture'], {
      encoding: 'utf8',
      env: { ...process.env, ...env },
      maxBuffer: 1 << 30,
      stdio: ['ignore', 'pipe', 'inherit'],
    });
  const reads: Record<string, { values?: unknown; groups?: number; keys: Cell[][] }> = {};
  for (const line of linesOf(cargo('print_pivot_reads', {}), 'the pivot\'s first pass')) {
    const read: { values?: unknown; groups?: number; keys: Cell[][] } = { keys: await rowsOf(String(line.keys)) };
    if (typeof line.values === 'string') {
      // Its first row the counts, each after a value: `ValuesRead`.
      const [counts, ...values] = await rowsOf(line.values);
      read.values = { values: values.map((row) => [row[0], row[1]]), nulls: counts?.[1], of: counts?.[2], groups: counts?.[3] };
    } else {
      read.groups = await count(String(line.groups));
    }
    reads[String(line.pivot)] = read;
  }
  const file = join(mkdtempSync(join(tmpdir(), 'tycho-pivot-')), 'reads.json');
  writeFileSync(file, JSON.stringify(reads));
  const pivots = linesOf(cargo('print_pivot_checks', { TYCHO_PIVOT_READS: file }), 'the pivot\'s second pass') as unknown as Pivot[];
  const named = new Set(pivots.map((pivot) => pivot.pivot));
  for (const name of Object.keys(BY_HAND)) {
    if (!named.has(name)) {
      failed++;
      total++;
      console.log(`FAIL  pivot: ${name} is written by hand and the test printed no such case`);
    }
  }
  for (const pivot of pivots) {
    total++;
    try {
      const wrong = await checkPivot(pivot, reads[pivot.pivot]?.keys ?? []);
      if (wrong.length) {
        failed++;
        console.log(`FAIL  pivot: ${pivot.pivot}\n${wrong.map((line) => `        ${line}`).join('\n')}`);
      }
    } catch (error) {
      failed++;
      console.log(`FAIL  pivot: ${pivot.pivot}: ${(error as Error).message.slice(0, 600)}`);
    }
  }
}

// ---------------------------------------------------------------- totals

/** Each totals case by hand, written from its name alone: its rows' keys
 *  and the filters on its groups as a `GROUP BY` over the rows, sharing
 *  none of the crate's code (a period is `date_trunc`; a group's rows are
 *  found by an `EXISTS` written here). `own` is `duplicates`' filter on
 *  its groups, `typed` the one typed in the view, each over the group's
 *  count `n`. A grouping's `totals` are each column past its keys, in
 *  order (`share`: its rows of every row); a pivot's are its count and a
 *  cell a printed column, of `value` (the count where none) over `spread`. */
interface TotalsByHand {
  keys: string[];
  where?: string;
  own?: string;
  typed?: string;
  totals?: string[];
  spread?: string;
  value?: string;
}
const EVERY = ['count(*)', 'share', 'sum(mass_kg)', 'avg(mass_kg)', 'min(launch_date)', 'max(launch_date)', 'count(orbit)', 'count(DISTINCT vehicle)', 'median(mass_kg)'];
const yearOf = (column: string): string => `CAST(date_trunc('year', ${column}) AS DATE)`;
const TOTALS_BY_HAND: Record<string, TotalsByHand> = {
  'country, every summary': { keys: ['country'], totals: EVERY },
  'country, every summary, count > 20': { keys: ['country'], typed: 'n > 20', totals: EVERY },
  'country, folding summaries, count > 20': { keys: ['country'], typed: 'n > 20', totals: ['count(*)', 'share', 'sum(mass_kg)', 'min(launch_date)', 'max(launch_time)', 'count(orbit)'] },
  "orbit, median, count < 200 (orbit's NULL)": { keys: ['orbit'], typed: 'n < 200', totals: ['count(*)', 'share', 'median(mass_kg)'] },
  'end_date by year, median': { keys: [yearOf('end_date')], totals: ['count(*)', 'share', 'median(mass_kg)'] },
  "end_date by year, distinct, count > 1000 (a period's NULL)": { keys: [yearOf('end_date')], typed: 'n > 1000', totals: ['count(*)', 'share', 'count(DISTINCT vehicle)'] },
  'object_type, status, sum and max, under a filter, count > 5': {
    keys: ['object_type', 'status'],
    where: 'inclination_deg >= 90',
    typed: 'n > 5',
    totals: ['count(*)', 'share', 'sum(mass_kg)', 'max(end_date)'],
  },
  // UTC: the zoned time read as the timestamp it was made from.
  'zoned by day, avg, count > 30': { keys: ["CAST(date_trunc('day', launch_time) AS DATE)"], typed: 'n > 30', totals: ['count(*)', 'share', 'avg(inclination_deg)'] },
  'duplicates name': { keys: ['name'], own: 'n > 1', totals: ['count(*)'] },
  'duplicates name, count > 3': { keys: ['name'], own: 'n > 1', typed: 'n > 3', totals: ['count(*)'] },
  "duplicates name, orbit, count > 2 (orbit's NULL)": { keys: ['name', 'orbit'], own: 'n > 1', typed: 'n > 2', totals: ['count(*)'] },
  'country across orbit': { keys: ['country'], spread: 'orbit' },
  'country across orbit, count > 20': { keys: ['country'], spread: 'orbit', typed: 'n > 20' },
  'country across orbit sum(mass_kg), count > 20': { keys: ['country'], spread: 'orbit', typed: 'n > 20', value: 'sum(mass_kg)' },
  'orbit across launch_date by year median(mass_kg), count < 500': {
    keys: ['orbit'],
    spread: `CAST(${yearOf('launch_date')} AS VARCHAR)`,
    typed: 'n < 500',
    value: 'median(mass_kg)',
  },
  'launch_date by year across orbit distinct(vehicle)': { keys: [yearOf('launch_date')], spread: 'orbit', value: 'count(DISTINCT vehicle)' },
};

interface TotalsCase {
  case: string;
  table: string;
  create: string;
  folded: string;
  from: number;
  rows: string;
  all_rows: string | null;
  columns: { name: string; type: string; folds: boolean; distinct: boolean; part: string; value: string | null }[];
  filtered: boolean;
}

/** A value as compared: numbers as numbers, anything else (a date) as its text. */
const plain = (cell: unknown): Cell => (cell === null || typeof cell === 'number' || typeof cell === 'boolean' ? cell : typeof cell === 'bigint' ? Number(cell) : String(cell));
/** Two totals alike: integers and decimals exactly, doubles within a small
 *  relative tolerance (a sum of doubles read in another order differs in
 *  its last digits), anything else as text. */
const alike = (a: Cell, b: Cell, double: boolean): boolean => {
  if (typeof a === 'number' && typeof b === 'number') return double ? Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b)) : a === b;
  return a === b;
};
const literalOf = (text: string): string => `'${text.replaceAll("'", "''")}'`;

async function checkTotals(test: TotalsCase): Promise<string[]> {
  const wrong: string[] = [];
  const hand = TOTALS_BY_HAND[test.case];
  if (!hand) return [`no case by hand named ${test.case}: write it in TOTALS_BY_HAND`];
  await connection.run(test.create);
  // By hand.
  const keys = hand.keys.map((key, at) => `${key} AS hk${at}`).join(', ');
  const spread = hand.spread ? `, ${hand.spread} AS hs` : '';
  const names = hand.keys.map((_, at) => `hk${at}`);
  let totals: string[];
  if (hand.spread) {
    const values = test.columns.filter((column) => column.part === 'value').map((column) => literalOf(column.value ?? ''));
    const value = hand.value ?? 'count(*)';
    totals = ['count(*)'];
    for (const column of test.columns.slice(1)) {
      const where = column.part === 'value' ? `hs = ${literalOf(column.value ?? '')}` : column.part === 'null' ? 'hs IS NULL' : `hs IS NOT NULL AND hs NOT IN (${values.join(', ')})`;
      totals.push(`${value} FILTER (WHERE ${where})`);
    }
  } else {
    totals = hand.totals ?? [];
  }
  const select = totals.map((total) => (total === 'share' ? 'count(*) * 100.0 / (SELECT count(*) FROM r)' : total)).join(', ');
  const byHand = `WITH r AS (SELECT *, ${keys}${spread} FROM ${gcat()}${hand.where ? ` WHERE ${hand.where}` : ''}), \
    g AS (SELECT ${names.join(', ')}, count(*) AS n FROM r GROUP BY ALL), \
    o AS (SELECT * FROM g${hand.own ? ` WHERE ${hand.own}` : ''}), \
    k AS (SELECT * FROM o${hand.typed ? ` WHERE ${hand.typed}` : ''}) \
    SELECT (SELECT count(*) FROM o), (SELECT count(*) FROM k), (SELECT count(*) FROM o WHERE hk0 IS NULL), (SELECT count(*) FROM k WHERE hk0 IS NULL), ${select} \
    FROM r WHERE EXISTS (SELECT 1 FROM k WHERE ${names.map((name) => `k.${name} IS NOT DISTINCT FROM r.${name}`).join(' AND ')})`;
  const [want] = await rowsOf(byHand);
  const [folded] = await rowsOf(test.folded);
  const [rows] = await rowsOf(test.rows);
  if (!want || !folded || !rows) return ['a read gave no row'];
  if (totals.length !== test.columns.length) wrong.push(`${totals.length} totals by hand for ${test.columns.length} columns`);
  const counts = ['groups', 'groups shown', 'NULL groups', 'NULL groups shown'];
  counts.forEach((what, at) => {
    const [got, by] = [Number(folded[test.from + at]), Number(want[at])];
    if (got !== by) wrong.push(`${what}: ${got}, by hand ${by}`);
  });
  if (Number(want[1]) === 0) wrong.push('the filter keeps no group');
  test.columns.forEach((column, at) => {
    const double = column.type === 'DOUBLE';
    const [byHandValue, fromRows, fromFolded] = [plain(want[4 + at]), plain(rows[at]), plain(folded[test.from + 4 + at])];
    if (!alike(fromRows, byHandValue, double)) wrong.push(`${column.name}, from the rows: ${fromRows}, by hand ${byHandValue}`);
    if (column.folds && !alike(fromFolded, fromRows, double)) wrong.push(`${column.name}, folded: ${fromFolded}, from the rows ${fromRows}`);
    if (!column.folds && fromFolded !== null) wrong.push(`${column.name} doesn't fold and its folded read is ${fromFolded}`);
  });
  // The folded read's bound on the distinct values the read from the rows
  // holds (its estimate's): no fewer than its distinct counts there.
  const bound = Number(folded[test.from + 4 + test.columns.length]);
  const held = test.columns.reduce((sum, column, at) => sum + (column.distinct ? Number(plain(rows[at]) ?? 0) : 0), 0);
  if (!(bound >= held)) wrong.push(`the distinct values' bound is ${bound}, under the ${held} the rows' read holds`);
  if (!test.columns.some((column) => column.distinct) && bound !== 0) wrong.push(`no distinct count, and a bound of ${bound}`);
  // The semi join's rows are "Show all rows"' rows.
  if (test.all_rows !== null) {
    const all = await count(test.all_rows);
    if (all !== Number(rows[0])) wrong.push(`the semi join keeps ${rows[0]} rows, and "Show all rows" ${all}`);
  }
  if (!wrong.length) console.log(`ok    totals: ${test.case}: ${said(Number(rows[0]))} rows of ${said(Number(folded[test.from + 1]))} groups${test.filtered ? ` of ${said(Number(folded[test.from]))}` : ''}, ${test.columns.length} totals`);
  return wrong;
}

if (!process.argv.includes('--no-pivot')) {
  const named = new Set<string>();
  const output = execFileSync('cargo', ['test', '-q', '-p', 'tycho', 'print_totals_checks', '--', '--ignored', '--nocapture'], {
    encoding: 'utf8',
    env: process.env,
    maxBuffer: 1 << 30,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  for (const test of linesOf(output, 'the totals\' test') as unknown as TotalsCase[]) {
    total++;
    named.add(test.case);
    try {
      const wrong = await checkTotals(test);
      if (wrong.length) {
        failed++;
        console.log(`FAIL  totals: ${test.case}\n${wrong.map((line) => `        ${line}`).join('\n')}`);
      }
    } catch (error) {
      failed++;
      console.log(`FAIL  totals: ${test.case}: ${(error as Error).message.slice(0, 600)}`);
    }
  }
  for (const name of Object.keys(TOTALS_BY_HAND)) {
    if (!named.has(name)) {
      failed++;
      total++;
      console.log(`FAIL  totals: ${name} is written by hand and the test printed no such case`);
    }
  }
}
console.log(`${total - failed} of ${total} cases pass`);
process.exit(failed ? 1 : 0);
