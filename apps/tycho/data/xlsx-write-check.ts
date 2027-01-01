// A workbook's cells, each value by hand: `xlsx-values.ts`' through the SQL
// the crate writes (`crate/src/export/check.rs`, `print_sheet_checks`),
// streamed by DuckDB-Wasm itself in Node, its record batches handed to
// Tycho's module as built (`web/pkg/xlsx/`), as the page does in two workers
// (`perf/export.ts` holds that). Each cell is read from the file's own XML
// (`perf/xlsx-cells.ts`), never by a reader of workbooks, which would round a
// long number on both sides and call it right. Held of each value:
//
// - its cell is the value, or where no cell can be, its text;
// - what its cell couldn't hold is counted, once and as what it is (`COUNTED`),
//   and nothing is counted of a value its cell holds.
//
// Then the shapes a view can have: no rows, a column of NULLs, odd names, a
// sheet full of columns, one full of rows and one row past it, which is
// refused.
//
// Run: just tycho xlsx-write-check (needs `just tycho wasm`).

import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';
import { cellsIn, spelled } from '../perf/xlsx-cells.ts';
import { VALUES, type Value } from './xlsx-values.ts';

const require = createRequire(import.meta.url);
const PKG = join(import.meta.dirname, '../web/pkg/xlsx');
if (!existsSync(join(PKG, 'tycho_xlsx_bg.wasm'))) {
  console.log("web/pkg/xlsx/ isn't there: just tycho wasm");
  process.exit(1);
}

// The module, its glue a plain script as its worker runs it.
interface Writer {
  batch(schema: Uint8Array, batch: Uint8Array): Uint8Array;
  finish(): Uint8Array;
  held(): Uint32Array;
  rows(): number;
  free(): void;
}
type Module = { initSync(given: { module: Uint8Array }): void; SheetWriter: new (names: string[], kinds: string, large: boolean) => Writer };
const module = new Function(`${readFileSync(join(PKG, 'tycho_xlsx.js'), 'utf8')}\nreturn wasm_bindgen;`)() as Module;
module.initSync({ module: readFileSync(join(PKG, 'tycho_xlsx_bg.wasm')) });

// DuckDB-Wasm, as the engine opens it but for its worker.
const dist = join(import.meta.dirname, '../../../node_modules/@duckdb/duckdb-wasm/dist');
interface Bindings {
  startPendingQuery(conn: number, sql: string, stream: boolean): Uint8Array | null;
  pollPendingQuery(conn: number): Uint8Array | null;
  fetchQueryResults(conn: number): Uint8Array | null;
}
const blocking = require(join(dist, 'duckdb-node-blocking.cjs')) as {
  createDuckDB(bundles: object, logger: object, runtime: object): Promise<{ instantiate(): Promise<unknown>; open(config: object): void; connect(): { useUnsafe(run: (bindings: Bindings, conn: number) => void): void } }>;
  VoidLogger: new () => object;
  NODE_RUNTIME: object;
};
const bundle = { mainModule: join(dist, 'duckdb-base.wasm') };
const log = console.log;
console.log = () => {}; // It says which features Node has.
const wasm = await blocking.createDuckDB({ mvp: bundle, eh: bundle, base: bundle }, new blocking.VoidLogger(), blocking.NODE_RUNTIME);
await wasm.instantiate();
wasm.open({});
console.log = log;
let bindings!: Bindings;
let conn = 0;
wasm.connect().useUnsafe((given, id) => ([bindings, conn] = [given, id]));

/** The workbook of `sql`'s rows, and what its cells couldn't hold. */
function write(sql: string, names: string[], kinds: string): { book: Buffer; held: number[]; rows: number } {
  const writer = new module.SheetWriter(names, kinds, false);
  const parts: Uint8Array[] = [];
  let schema = bindings.startPendingQuery(conn, sql, true);
  while (schema === null) schema = bindings.pollPendingQuery(conn);
  for (;;) {
    const batch = bindings.fetchQueryResults(conn);
    if (batch === null) continue;
    if (!batch.length) break;
    parts.push(writer.batch(schema, batch));
  }
  parts.push(writer.finish());
  const made = { book: Buffer.concat(parts), held: [...writer.held()], rows: writer.rows() };
  writer.free();
  return made;
}

let failed = 0;
const fail = (what: string) => {
  failed += 1;
  console.log(`FAIL  ${what}`);
};

// Each value.
const native = await (await DuckDBInstance.create(':memory:')).connect();
await native.run("SET TimeZone = 'UTC'");
const types = await Promise.all(VALUES.map(async ({ sql }) => String((await native.runAndReadAll(`DESCRIBE SELECT ${sql} AS v`)).getRows()[0]![1])));
const valuesJson = join(mkdtempSync(join(tmpdir(), 'xlsx-write-')), 'values.json');
writeFileSync(valuesJson, JSON.stringify(VALUES.map(({ sql }, at) => [sql, types[at]])));
const printed = execFileSync('cargo', ['test', '-q', '-p', 'tycho', 'print_sheet_checks', '--', '--ignored', '--nocapture'], { encoding: 'utf8', env: { ...process.env, TYCHO_EXPORT_VALUES: valuesJson }, stdio: ['ignore', 'pipe', 'inherit'] })
  .split('\n')
  .filter((line) => line.startsWith('{'))
  .map((line) => JSON.parse(line) as { sql: string; kinds: string; cases?: number });
if (printed.pop()?.cases !== VALUES.length || printed.length !== VALUES.length) {
  console.log("FAIL  the crate didn't print every value (read cargo's output)");
  process.exit(1);
}

/** The module's counts, in its order (`xlsx/src/writer.rs`, `Held::list`). */
const COUNTS = ['cut', 'digits', 'early', 'late', 'nan', 'infinity', 'negative', 'midnight', 'finer', 'zone', 'empty'];
/** What each of `xlsx-values.ts`' reasons is counted as, and by which value
 *  where a reason has several. */
function countedAs({ sql, why }: Value): string | null {
  if (!why) return null;
  if (why === 'long number' || why === 'past a double') return 'digits';
  if (why === 'not a number a sheet has') return sql.includes("'nan'") ? 'nan' : sql.includes("'-inf'") ? 'negative' : 'infinity';
  if (why === 'no such day in a sheet') return /infinity|10000/.test(sql) ? 'late' : 'early';
  if (why.startsWith('its number rounds')) return 'late';
  if (why === 'finer than a millisecond') return 'finer';
  if (why.startsWith('the zone')) return 'zone';
  if (why.startsWith('a sheet shows it as midnight')) return 'midnight';
  if (why.startsWith('an empty text')) return 'empty';
  if (why.startsWith('past')) return 'cut';
  throw new Error(`a reason no count is known for: ${why}`);
}
const short = (text: string) => JSON.stringify(text.length > 60 ? `${text.slice(0, 40)}… (${text.length})` : text);
/** The cell a value must come to. */
function wanted(value: Value, counted: string | null): string {
  const text = value.else ?? value.right!;
  if (counted === 'cut') {
    // 32,767 UTF-16 units, no pair halved.
    const kept = text.slice(0, 2 + 32_767);
    return /[\ud800-\udbff]$/.test(kept) ? kept.slice(0, -1) : kept;
  }
  if (counted === 'finer' || counted === 'zone') {
    // Its number, to the microsecond it holds.
    return value.right ?? `s:${text.slice(2, 2 + 26)}`;
  }
  return counted === null ? value.right! : text;
}
const tally: Record<string, number> = {};
for (const [at, value] of VALUES.entries()) {
  const { sql, kinds } = printed[at]!;
  const { book, held } = write(sql, ['v'], kinds);
  const cell = spelled(cellsIn(book)[1]?.[0]);
  const counted = countedAs(value);
  const want = wanted(value, counted);
  const same = cell === want || (cell.startsWith('n:') && want.startsWith('n:') && Number(cell.slice(2)) === Number(want.slice(2)));
  if (!same) fail(`${short(value.sql)} (${types[at]}): its cell is ${short(cell)}, not ${short(want)}`);
  const some = COUNTS.filter((_, count) => held[count]! > 0);
  if (some.join() !== (counted ?? '') || held.some((count) => count > 1)) fail(`${short(value.sql)}: counted as ${some.join(', ') || 'nothing'}, not ${counted ?? 'nothing'}`);
  tally[counted ?? 'as they are'] = (tally[counted ?? 'as they are'] ?? 0) + 1;
}
console.log(`${VALUES.length} values: ${Object.entries(tally).map(([what, count]) => `${count} ${what}`).join(', ')}`);

// The shapes.
const wide = Array.from({ length: 16_384 }, (_, at) => `c${at}`);
const SHAPES: [name: string, sql: string, names: string[], kinds: string, first: string, rows: number][] = [
  ['no rows', "SELECT 1 AS a, DATE '2026-01-05' AS b WHERE false", ['a', 'b'], 'nd', 't:a|t:b', 0],
  ['a column of NULLs', 'SELECT NULL::VARCHAR AS a FROM range(3)', ['a'], 't', 't:a', 3],
  ['odd names', 'SELECT 1, 2, 3', ['a, "b" & <c>', ' ', '=x\ny'], 'nnn', 't:a, "b" & <c>|t: |t:=x\ny', 1],
  ['a sheet full of columns', `SELECT ${wide.map((_, at) => at).join(', ')}`, wide, 'n'.repeat(wide.length), 't:c0|t:c1|t:c2', 1],
  ['a sheet full of rows', 'SELECT range FROM range(1048575)', ['a'], 'n', 't:a', 1_048_575],
];
for (const [name, sql, names, kinds, first, rows] of SHAPES) {
  const made = write(sql, names, kinds);
  const cells = cellsIn(made.book);
  const got = (cells[0] ?? []).slice(0, 3).map(spelled).join('|');
  if (got !== first || cells[0]?.length !== names.length) fail(`${name}: its header is ${short(got)}, ${cells[0]?.length} columns`);
  if (made.rows !== rows) fail(`${name}: ${made.rows} rows, not ${rows}`);
  if (rows === 1_048_575 && spelled(cells[rows]?.[0]) !== 'n:1048574.0') fail(`${name}: its last cell is ${spelled(cells[rows]?.[0])}`);
}
for (const [name, run] of [
  ['one row past a sheet', () => write('SELECT range FROM range(1048576)', ['a'], 'n')],
  ['one column past a sheet', () => write('SELECT 1', [...wide, 'x'], 'n'.repeat(wide.length + 1))],
] as const) {
  try {
    run();
    fail(`${name} was written`);
  } catch (error) {
    if (!/a sheet holds/.test(String(error))) fail(`${name}: ${String(error)}`);
  }
}
console.log(`${SHAPES.length + 2} shapes`);
if (failed) {
  console.log(`${failed} failed`);
  process.exit(1);
}
console.log('passed');
