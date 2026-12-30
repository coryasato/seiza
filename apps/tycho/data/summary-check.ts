// The selection's summary on native DuckDB, over GCAT: each kind of range
// (a few cells, a whole column, rows of every column, every cell, unlike
// columns with hidden ones skipped) over each source the view reads (the
// file by number, a CSV's chunk tables, a filter's index, "Show all rows"'
// index with no condition, a sort's copy, a grouping's table), a table of odd values (nulls, infinities, NaN, sums
// past a double's 2^53, zoned times, nanoseconds), and a table whose exact
// sums pass 38 digits, the crate's figures against
// figures written here by hand.
//
// The crate's side is `crate/src/summary/check.rs`, in three passes, each
// an ignored test that prints a JSON line a case: `print_summary_setup`
// (the tables, as the crate and the engine write them, and each case's
// view, rows, columns, and a filter's bounds' SQL), `print_summary_sql`
// (each case's query, given the bounds' answers, `TYCHO_SUMMARY_BOUNDS`),
// and `print_summary_figures` (the crate's read of each query's answer,
// `TYCHO_SUMMARY_ANSWERS`, each value as text in its DuckDB type).
//
// By hand, sharing none of the crate's SQL: each view's rows numbered in
// its order (`VIEWS`: a filter as a `WHERE`, a sort as a window's order, a
// grouping as a `GROUP BY`), the case's rows of them, and each figure over
// its columns' values put in one column: counts, nulls, the infinite or
// NaN, the numbers' sum (exactly, as a `DECIMAL(38, s)`, where every
// number column with a finite value is an integer or a decimal; else, or
// past 38 digits, where the crate's query must have failed and been read
// again in doubles, as a double), average,
// least and greatest, and the times' earliest and latest as microseconds.
// Integers and decimals compare exactly, doubles within a relative 1e-9.
//
// Run: just tycho summary-check (needs data/gcat.parquet and `just tycho
// data-deps`).

import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';

const FILE = process.env.TYCHO_GROUP_FILE;
if (!FILE) {
  console.log('FAIL  the check needs TYCHO_GROUP_FILE (run `just tycho summary-check`)');
  process.exit(1);
}

type Line = Record<string, unknown>;
/** A pass's JSON lines, checked against its closing count. */
function pass(test: string, env: Record<string, string> = {}): Line[] {
  const output = execFileSync('cargo', ['test', '-q', '-p', 'tycho', test, '--', '--ignored', '--nocapture'], {
    encoding: 'utf8',
    env: { ...process.env, ...env },
    maxBuffer: 1 << 30,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  const lines = output
    .split('\n')
    .filter((line) => line.startsWith('{'))
    .map((line) => JSON.parse(line) as Line);
  const last = lines.pop();
  const cases = lines.filter((line) => 'case' in line).length;
  if (!last || last.cases !== cases) {
    console.log(`FAIL  ${test} printed ${cases} cases and ${last && 'cases' in last ? `said ${String(last.cases)}` : 'no count'}: it stopped partway (read cargo's output)`);
    process.exit(1);
  }
  return lines;
}

const db = await DuckDBInstance.create(':memory:');
const connection = await db.connect();
// A zoned time is read as its UTC time, as the app has no other zone.
await connection.run("SET TimeZone = 'UTC'");
type Cell = string | null;
/** Every row, each value as text (NULL as null). */
async function textRows(sql: string): Promise<Cell[][]> {
  const described = (await connection.runAndReadAll(`DESCRIBE ${sql}`)).getRows();
  const exprs = described.map(([name, type]) => {
    const column = `"${String(name).replaceAll('"', '""')}"`;
    const asText = (expr: string) => `CAST(${expr} AS VARCHAR)`;
    if (type === 'DATE') return asText(`CAST(${column} - DATE '1970-01-01' AS BIGINT)`);
    if (String(type).startsWith('TIMESTAMP')) return asText(`epoch_us(${column})`);
    return asText(column);
  });
  return (await connection.runAndReadAll(`SELECT ${exprs.join(', ')} FROM (${sql})`)).getRows().map((row) => row.map((cell) => (cell === null ? null : String(cell))));
}
async function fieldsOf(sql: string): Promise<{ name: string; type: string }[]> {
  return (await connection.runAndReadAll(`DESCRIBE ${sql}`)).getRows().map(([name, type]) => ({ name: String(name), type: String(type) }));
}

// ------------------------------------------------------------ pass one

const setupLines = pass('print_summary_setup', { TYCHO_GROUP_FILE: FILE });
const setup = (setupLines.find((line) => 'setup' in line)?.setup ?? []) as string[];
for (const statement of setup) await connection.run(statement);
interface Case {
  case: string;
  view: string;
  rows: [number, number];
  columns: { name: string; type: string }[];
  cells: number;
  bounds: string | null;
}
const cases = setupLines.filter((line) => 'case' in line) as unknown as Case[];
const bounds: Record<string, { lo: Cell; hi: Cell }> = {};
for (const test of cases) {
  if (test.bounds === null) continue;
  const [row] = await textRows(`(${test.bounds})`);
  bounds[test.case] = { lo: row?.[0] ?? null, hi: row?.[1] ?? null };
}
const dir = mkdtempSync(join(tmpdir(), 'tycho-summary-'));
process.on('exit', () => rmSync(dir, { recursive: true, force: true }));
const boundsFile = join(dir, 'bounds.json');
writeFileSync(boundsFile, JSON.stringify(bounds));

// ------------------------------------------------------------ pass two

const answers: Record<string, { fields: { name: string; type: string }[]; values: Cell[] }> = {};
/** The cases whose exact sum overflowed, read again in doubles, as the
 *  workbench does on DuckDB's words (`summary::overflowed`). */
const OVERFLOW = /Out of Range Error: Overflow in/;
const inDoubles = new Set<string>();
let failed = 0;
for (const line of pass('print_summary_sql', { TYCHO_GROUP_FILE: FILE, TYCHO_SUMMARY_BOUNDS: boundsFile })) {
  if (!('case' in line)) continue;
  const name = String(line.case);
  try {
    let sql = `(${String(line.sql)})`;
    let fields: { name: string; type: string }[];
    try {
      fields = await fieldsOf(sql);
      await textRows(sql);
    } catch (error) {
      if (!OVERFLOW.test((error as Error).message)) throw error;
      inDoubles.add(name);
      sql = `(${String(line.in_doubles)})`;
      fields = await fieldsOf(sql);
    }
    const [values] = await textRows(sql);
    answers[name] = { fields, values: values ?? [] };
  } catch (error) {
    failed++;
    console.log(`FAIL  ${name}: the crate's query failed: ${(error as Error).message.slice(0, 400)}`);
  }
}
const answersFile = join(dir, 'answers.json');
writeFileSync(answersFile, JSON.stringify(answers));

// ------------------------------------------------------------ by hand

const gcat = `read_parquet('${FILE.replaceAll("'", "''")}', file_row_number = true)`;
/** Each view's rows, `hand_at` their place in its order. */
const VIEWS: Record<string, string> = {
  file: `SELECT *, file_row_number AS hand_at FROM ${gcat}`,
  payloads: `SELECT *, row_number() OVER (ORDER BY file_row_number) - 1 AS hand_at FROM ${gcat} WHERE object_type = 'Payload'`,
  days: `SELECT *, row_number() OVER (ORDER BY file_row_number) - 1 AS hand_at FROM (SELECT *, count(*) OVER (PARTITION BY end_date) AS hand_n FROM ${gcat}) WHERE hand_n > 20`,
  'by mass': `SELECT *, row_number() OVER (ORDER BY mass_kg ASC NULLS LAST, file_row_number) - 1 AS hand_at FROM ${gcat}`,
  // Every case reads all its groups: their order is the crate's alone.
  grouped: `SELECT owner, count(*) AS "count", count(*) * 100.0::DOUBLE / (SELECT count(*) FROM ${gcat}) AS share, \
    sum(mass_kg) AS "sum(mass_kg)", min(launch_date) AS "min(launch_date)", 0 AS hand_at FROM ${gcat} GROUP BY owner`,
  odd: 'SELECT *, rowid AS hand_at FROM summary_odd',
  huge: 'SELECT *, rowid AS hand_at FROM summary_huge',
};

const quote = (name: string) => `"${name.replaceAll('"', '""')}"`;
const isExact = (type: string) => /^(TINYINT|SMALLINT|INTEGER|BIGINT|HUGEINT|UTINYINT|USMALLINT|UINTEGER|UBIGINT|DECIMAL)/.test(type);
const isNumber = (type: string) => isExact(type) || /^(DOUBLE|FLOAT|UHUGEINT)$/.test(type);
const isTime = (type: string) => /^(DATE|TIMESTAMP)/.test(type);
const scaleOf = (type: string) => Number(type.match(/^DECIMAL\(\d+,\s*(\d+)\)/)?.[1] ?? 0);

interface Figures {
  /** Its exact sum passes 38 digits: read in doubles. */
  overflows: boolean;
  rows: number;
  cells: number;
  nulls: number;
  nonfinite: number;
  numbers: number;
  times: number;
  kind: 'numbers' | 'times' | 'count';
  exact?: boolean;
  sum?: string | null;
  avg?: number | null;
  min?: number | null;
  max?: number | null;
  earliest?: string | null;
  latest?: string | null;
}
async function byHand(test: Case): Promise<Figures> {
  const view = VIEWS[test.view];
  if (!view) throw new Error(`no view by hand named ${test.view}: write it in VIEWS`);
  const r = `(SELECT * FROM (${view}) WHERE hand_at >= ${test.rows[0]} AND hand_at < ${test.rows[1]})`;
  const one = async (sql: string): Promise<Cell> => (await textRows(`(${sql})`))[0]?.[0] ?? null;
  const n = Number(await one(`SELECT count(*) FROM ${r}`));
  let nulls = 0;
  let nonfinite = 0;
  let numbers = 0;
  let times = 0;
  // The number columns holding a finite value: a sum is exact where each
  // of them is an integer or a decimal.
  const numeric: { name: string; type: string }[] = [];
  for (const { name, type } of test.columns) {
    const c = quote(name);
    const present = Number(await one(`SELECT count(${c}) FROM ${r}`));
    nulls += n - present;
    if (isNumber(type) || isTime(type)) {
      const finite = Number(await one(`SELECT count(${c}) FILTER (isfinite(CAST(${c} AS ${isTime(type) ? 'TIMESTAMP' : 'DOUBLE'}))) FROM ${r}`));
      nonfinite += present - finite;
      if (isNumber(type)) numbers += finite;
      else times += finite;
      if (isNumber(type) && finite > 0) numeric.push({ name, type });
    }
  }
  const figures: Figures = { overflows: false, rows: n, cells: n * test.columns.length, nulls, nonfinite, numbers, times, kind: numbers ? 'numbers' : times ? 'times' : 'count' };
  if (figures.kind === 'numbers') {
    let exact = numeric.every((column) => isExact(column.type));
    const scale = Math.max(0, ...numeric.map((column) => scaleOf(column.type)));
    const sums = async (as: string) => {
      const values = numeric
        .map(({ name }) => `SELECT CAST(${quote(name)} AS ${as}) AS v, CAST(${quote(name)} AS DOUBLE) AS d FROM ${r} WHERE isfinite(CAST(${quote(name)} AS DOUBLE))`)
        .join(' UNION ALL ');
      return (await textRows(`(SELECT sum(v), avg(d), min(d), max(d) FROM (${values}))`))[0];
    };
    let row: Cell[] | undefined;
    try {
      row = await sums(exact ? `DECIMAL(38, ${scale})` : 'DOUBLE');
    } catch (error) {
      if (!exact || !OVERFLOW.test((error as Error).message)) throw error;
      figures.overflows = true;
      exact = false;
      row = await sums('DOUBLE');
    }
    figures.exact = exact;
    figures.sum = row?.[0] ?? null;
    figures.avg = row?.[1] == null ? null : Number(row[1]);
    figures.min = row?.[2] == null ? null : Number(row[2]);
    figures.max = row?.[3] == null ? null : Number(row[3]);
  } else if (figures.kind === 'times') {
    const values = test.columns
      .filter((column) => isTime(column.type))
      .map(({ name }) => `SELECT epoch_us(${quote(name)}) AS us FROM ${r} WHERE isfinite(CAST(${quote(name)} AS TIMESTAMP))`)
      .join(' UNION ALL ');
    const [row] = await textRows(`(SELECT min(us), max(us) FROM (${values}))`);
    figures.earliest = row?.[0] ?? null;
    figures.latest = row?.[1] ?? null;
  }
  return figures;
}

// ------------------------------------------------------------ pass three

/** A decimal's text with no trailing zeros past its point. */
const plain = (text: string) => (text.includes('.') ? text.replace(/0+$/, '').replace(/\.$/, '') : text);
const close = (a: number, b: number) => Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a), Math.abs(b));
const said = (n: number) => n.toLocaleString('en-US');

const read = pass('print_summary_figures', { TYCHO_GROUP_FILE: FILE, TYCHO_SUMMARY_ANSWERS: answersFile });
const total = cases.length;
for (const test of cases) {
  const got = read.find((line) => line.case === test.case) as (Line & { figures: Record<string, unknown> }) | undefined;
  if (!answers[test.case]) continue;
  if (!got) {
    failed++;
    console.log(`FAIL  ${test.case}: the crate read nothing`);
    continue;
  }
  try {
    const want = await byHand(test);
    const wrong: string[] = [];
    for (const key of ['rows', 'cells', 'nulls', 'nonfinite', 'numbers', 'times'] as const) {
      if (Number(got[key]) !== want[key]) wrong.push(`${key}: ${String(got[key])}, by hand ${want[key]}`);
    }
    if (inDoubles.has(test.case) !== want.overflows) wrong.push(want.overflows ? 'its exact sum passes 38 digits, and the crate\'s query didn\'t fail' : 'the crate\'s query overflowed, and by hand its sum doesn\'t');
    if (Number(got.cells) !== test.cells) wrong.push(`cells: ${String(got.cells)}, and the range is ${test.cells}`);
    if (want.rows !== test.rows[1] - test.rows[0]) wrong.push(`by hand the range has ${want.rows} rows, not ${test.rows[1] - test.rows[0]}`);
    const figures = got.figures;
    if (figures.kind !== want.kind) wrong.push(`its figures are ${String(figures.kind)}'s, by hand ${want.kind}'s`);
    else if (want.kind === 'numbers') {
      if (figures.exact !== want.exact) wrong.push(`its sum is ${figures.exact ? '' : 'not '}exact, by hand ${want.exact ? '' : 'not '}`);
      const sum = String(figures.sum);
      if (want.exact ? plain(sum) !== plain(want.sum ?? '') : !close(Number(sum), Number(want.sum))) wrong.push(`sum: ${sum}, by hand ${want.sum}`);
      if (!close(Number(figures.avg), want.avg ?? NaN)) wrong.push(`avg: ${String(figures.avg)}, by hand ${want.avg}`);
      for (const key of ['min', 'max'] as const) {
        const text = String((figures[key] as { text: string }).text);
        if (!close(Number(text), want[key] ?? NaN)) wrong.push(`${key}: ${text} (${String(figures[`${key}_column`])}), by hand ${want[key]}`);
      }
    } else if (want.kind === 'times') {
      for (const key of ['earliest', 'latest'] as const) {
        const micros = (figures[key] as { micros?: string }).micros;
        if (micros !== want[key]) wrong.push(`${key}: ${micros} µs (${String((figures[key] as { text: string }).text)}, ${String(figures[`${key}_column`])}), by hand ${want[key]}`);
      }
    }
    if (wrong.length) {
      failed++;
      console.log(`FAIL  ${test.case}\n${wrong.map((line) => `        ${line}`).join('\n')}`);
    } else {
      const shown = want.kind === 'numbers' ? `sum ${String(figures.sum)}${want.exact ? ', exactly' : want.overflows ? ', in doubles past 38 digits' : ''}` : want.kind === 'times' ? `${String((figures.earliest as { text: string }).text)} to ${String((figures.latest as { text: string }).text)}` : 'the count';
      console.log(`ok    ${test.case}: ${said(want.cells)} cells, ${said(want.numbers)} numbers, ${said(want.nulls)} nulls, ${said(want.nonfinite)} infinite or NaN; ${shown}`);
    }
  } catch (error) {
    failed++;
    console.log(`FAIL  ${test.case}: ${(error as Error).message.slice(0, 600)}`);
  }
}
console.log(`${total - failed} of ${total} cases pass`);
process.exit(failed ? 1 : 0);
