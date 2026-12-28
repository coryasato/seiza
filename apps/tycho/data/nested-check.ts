// A nested column's profile and one row's nested values read whole, on
// native DuckDB: the crate's SQL (`crate/src/profile/nested.rs`,
// `crate/src/nested/tree.rs`) over tables made here, its answers read by the
// crate, against words and values written here by hand from the tables.
//
// The crate's side is `crate/src/nested/check.rs`, in two passes: each
// case's query, then what the crate reads of its answer. The typed tables
// are written as Parquet and read back, as a visitor's file is; the `JSON`
// ones are tables, as a JSON Lines file's rows are. A `JSON` column holding
// text that isn't JSON (a Parquet file's isn't checked) is a text column
// here, which the crate is told is `JSON`: its SQL casts it to text.
//
// What it holds the crate to:
// - a list's lengths: its least and greatest, the middle one's words at an
//   end of the range and inside it, a bar a length up to 20 and a few
//   lengths a bar past it, empty lists, NULLs, no value at all, no row, an
//   array, under a filter, and as a sample;
// - an object's keys: a struct's by its type, in order, held where the
//   value isn't NULL; a map's, its numbers' and objects' keys as text; a key
//   said once a row however often it repeats; past 20 of them; and keyed by
//   ids on each side of both its lines (100 keys, half of the objects);
// - a `JSON` column by what most of its values are, each tie, every value
//   NULL, and mostly plain values, a text column's profile with Distinct;
//   two long values that start alike told apart; NaN in a list, white space
//   before one, and text that isn't JSON;
// - a `VARIANT` and a `GEOMETRY`, text columns' profiles;
// - a grouping's key, which its table holds as text whatever its type: a
//   text column's profile, and a `JSON` one's still by what it holds;
// - a value's tree and its copy, on every nested type and on what JSON has
//   no form for, and a value each side of the tree's limit; each read alone,
//   and in the one query that reads its page's text too.
//
// Run: just tycho nested-check (needs `just tycho data-deps`).

import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DuckDBInstance } from '@duckdb/node-api';

const dir = mkdtempSync(join(tmpdir(), 'tycho-nested-'));
process.on('exit', () => rmSync(dir, { recursive: true, force: true }));

type Line = Record<string, unknown>;
/** A pass's JSON lines, checked against its closing count. */
function pass(test: string, env: Record<string, string>): Line[] {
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
  if (!last || last.cases !== lines.length) {
    console.log(`FAIL  ${test} printed ${lines.length} cases and ${last && 'cases' in last ? `said ${String(last.cases)}` : 'no count'}: it stopped partway (read cargo's output)`);
    process.exit(1);
  }
  return lines;
}

const connection = await (await DuckDBInstance.create(':memory:')).connect();
await connection.run("SET TimeZone = 'UTC'");
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;

// ------------------------------------------------------------ the cases

interface Profile {
  /** The line under the shape, or in its place. */
  line: string;
  bins?: number[];
  range?: [string, string];
  /** An object's keys with their shares, or a text column's values with
   *  their rows. */
  top?: [string, string][];
  note?: string;
  nulls: string;
  distinct?: string;
}
type Whole = 'NULL' | 'plain' | string | { tree: string[]; copy: string };
interface Case {
  case: string;
  ask: 'profile' | 'sample' | 'grouped' | 'row' | 'beside';
  from: string;
  condition?: string;
  columns: [string, string][];
  profile?: Profile;
  values?: Record<string, Whole>;
}
const cases: Case[] = [];
let tables = 0;
/** `select`, whose columns are typed, as a relation: a Parquet file of it
 *  (but where one can't hold the type), else a table. */
async function stored(select: string, parquet: boolean): Promise<string> {
  if (parquet) {
    const path = join(dir, `t${tables++}.parquet`);
    await connection.run(`COPY (${select}) TO ${literal(path)} (FORMAT parquet)`);
    return `SELECT * FROM read_parquet(${literal(path)})`;
  }
  const table = `t${tables++}`;
  await connection.run(`CREATE TABLE ${table} AS ${select}`);
  return `SELECT * FROM ${table}`;
}
interface Options {
  ask?: 'profile' | 'sample' | 'grouped';
  condition?: string;
  parquet?: boolean;
  /** The type the crate is told, where the table's column isn't that. */
  told?: string;
}
/** A profile's case: `values`, each an SQL expression, cast to `type`. */
async function profile(name: string, type: string, values: string[] | string, expected: Profile, options: Options = {}): Promise<void> {
  const select = typeof values === 'string' ? values : values.map((value, at) => `SELECT ${at} AS id, CAST(${value} AS ${type}) AS v`).join(' UNION ALL ');
  const from = await stored(select, options.parquet ?? !/JSON|UNION/.test(type));
  cases.push({ case: name, ask: options.ask ?? 'profile', from, condition: options.condition, columns: [['v', options.told ?? type]], profile: expected });
}
const list = (length: number) => `[${Array.from({ length }, (_, at) => at).join(', ')}]`;
const json = (text: string) => literal(text);

// A list.
const TAGS = ['[]', "['a']", "['a', 'b', 'c']", 'NULL', '[NULL]', "['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l']"];
const TAGS_BARS = [1, 2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1];
await profile('a list, its lengths', 'VARCHAR[]', TAGS, { line: '0 to 12 items, half have 1 or fewer', bins: TAGS_BARS, range: ['0', '12'], nulls: '1' });
await profile('a list, as a sample', 'VARCHAR[]', TAGS, { line: '0 to 12 items, half have 1 or fewer', bins: TAGS_BARS, range: ['0', '12'], nulls: 'at least 1' }, { ask: 'sample' });
await profile('a list, under a filter', 'VARCHAR[]', TAGS, { line: '1 to 3 items, most have 1', bins: [2, 0, 1], range: ['1', '3'], nulls: '1' }, { condition: '(id BETWEEN 1 AND 4)' });
await profile('a list, no row kept', 'VARCHAR[]', TAGS, { line: 'no values', nulls: '0' }, { condition: '(id > 100)' });
await profile('a list, every value NULL', 'VARCHAR[]', ['NULL', 'NULL'], { line: 'no values', nulls: '2' });
await profile('an array, one length', 'FLOAT[3]', ['[1, 2, 3]', '[4, 5, 6]'], { line: '3 items in every row', nulls: '0' }, { parquet: false });
await profile('an embedding, one length', 'FLOAT[]', [list(768), list(768), list(768)], { line: '768 items in every row', nulls: '0' });
await profile('one length, a sample', 'FLOAT[]', [list(768), list(768)], { line: '768 items in every row of the sample', nulls: 'none in the sample' }, { ask: 'sample' });
await profile('one length beside a NULL', 'INTEGER[][]', ['[[1], [2]]', 'NULL', '[[], NULL]'], { line: '2 items in every list', nulls: '1' });
await profile('one item each', 'STRUCT(a INTEGER)[]', ["[{'a': 1}]", "[{'a': 2}]"], { line: '1 item in every row', nulls: '0' });
await profile('every list empty', 'DOUBLE[]', ['[]', '[]'], { line: 'no items in any row', nulls: '0' });
await profile('the middle length the least', 'INTEGER[]', [list(1), list(1), list(1), list(5)], { line: '1 to 5 items, most have 1', bins: [3, 0, 0, 0, 1], range: ['1', '5'], nulls: '0' });
await profile('the middle length the least, exactly half', 'INTEGER[]', [list(1), list(1), list(5), list(6)], { line: '1 to 6 items, half have 1', bins: [2, 0, 0, 0, 1, 1], range: ['1', '6'], nulls: '0' });
await profile('the middle length none', 'INTEGER[]', ['[]', '[]', '[]', list(2)], { line: '0 to 2 items, most have none', bins: [3, 0, 1], range: ['0', '2'], nulls: '0' });
await profile('the middle length the greatest', 'INTEGER[]', [list(1), list(5), list(5)], { line: '1 to 5 items, most have 5', bins: [1, 0, 0, 0, 2], range: ['1', '5'], nulls: '0' });
const lengths = (from: number, to: number) => `SELECT i AS id, CAST(range(i) AS BIGINT[]) AS v FROM range(${from}, ${to + 1}) r(i)`;
await profile('20 lengths, a bar each', 'BIGINT[]', lengths(1, 20), { line: '1 to 20 items, half have 10 or fewer', bins: Array(20).fill(1), range: ['1', '20'], nulls: '0' });
await profile('21 lengths, two a bar', 'BIGINT[]', lengths(0, 20), { line: '0 to 20 items, half have 10 or fewer', bins: [...Array(10).fill(2), 1], range: ['0', '20'], nulls: '0' });
await profile('41 lengths, three a bar', 'BIGINT[]', lengths(0, 40), { line: '0 to 40 items, half have 20 or fewer', bins: [...Array(13).fill(3), 2], range: ['0', '40'], nulls: '0' });
await profile('lengths past a thousand', 'BIGINT[]', 'SELECT 0 AS id, range(1500) AS v UNION ALL SELECT 1, range(2) UNION ALL SELECT 2, range(1200)', { line: '2 to 1,500 items, half have 1,200 or fewer', bins: [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1], range: ['2', '1,500'], nulls: '0' });

// An object: a struct's keys are its type's.
const META = 'STRUCT(source VARCHAR, "a ""b"", c" INTEGER, lang VARCHAR, inner_ STRUCT(x INTEGER))';
const meta = (source: string, b: string, lang: string, inner: string) => `{'source': ${source}, 'a "b", c': ${b}, 'lang': ${lang}, 'inner_': ${inner}}`;
await profile("a struct's keys, by the rows that hold them", META, [meta("'q'", 'NULL', "'en'", "{'x': NULL}"), meta("'q'", '1', "'fr'", 'NULL'), meta("'q'", 'NULL', "'en'", 'NULL'), 'NULL'], {
  line: 'its 4 keys, by the rows that hold them',
  top: [['source', '75%'], ['lang', '75%'], ['a "b", c', '25%'], ['inner_', '25%']],
  nulls: '1',
});
await profile('a struct of one key', 'STRUCT(x DOUBLE)', ["{'x': 1}", "{'x': 2}"], { line: 'its one key, by the rows that hold it', top: [['x', '100%']], nulls: '0' });
await profile('a struct, every value NULL', 'STRUCT(x DOUBLE)', ['NULL'], { line: 'no values', nulls: '1' });
await profile('a struct, a sample', 'STRUCT(x DOUBLE, y DOUBLE)', ["{'x': 1, 'y': NULL}", "{'x': 2, 'y': 2}"], { line: 'the 2 keys in the sample, by the rows that hold them', top: [['x', '100%'], ['y', '50%']], nulls: 'none in the sample' }, { ask: 'sample' });
await profile('a struct of 30 keys', `STRUCT(${Array.from({ length: 30 }, (_, at) => `k${at} INTEGER`).join(', ')})`, [`{${Array.from({ length: 30 }, (_, at) => `'k${at}': ${at < 5 ? 'NULL' : at}`).join(', ')}}`], {
  line: 'the 20 most common of 30 keys, by the rows that hold them',
  top: Array.from({ length: 20 }, (_, at) => [`k${at + 5}`, '100%'] as [string, string]),
  nulls: '0',
});

// A map's, read from its rows.
await profile("a map's keys, a NULL value's among them", 'MAP(INTEGER, VARCHAR)', ["MAP {2: 'a', 10: NULL}", "MAP {10: 'b'}", 'MAP {}', 'NULL'], { line: 'its 2 keys, by the rows that hold them', top: [['10', '50%'], ['2', '25%']], nulls: '1' });
await profile("a map's keys that are objects", 'MAP(STRUCT(k INTEGER), INTEGER)', ["MAP {{'k': 1}: 2}"], { line: 'its one key, by the rows that hold it', top: [["{'k': 1}", '100%']], nulls: '0' });
await profile('maps with no key', 'MAP(VARCHAR, INTEGER)', ['MAP {}', 'MAP {}'], { line: 'no keys in any row', nulls: '0' });
/** `rows` maps, each its own key, the first `shared` of them with one key
 *  the same. */
const ids = (own: number, rows: number, shared: number) =>
  `SELECT i AS id, CAST(MAP(list_concat(CASE WHEN i < ${own} THEN ['id' || i] ELSE [] END, CASE WHEN i < ${shared} THEN ['same'] ELSE [] END), list_concat(CASE WHEN i < ${own} THEN [1] ELSE [] END, CASE WHEN i < ${shared} THEN [1] ELSE [] END)) AS MAP(VARCHAR, INTEGER)) AS v FROM range(${rows}) r(i)`;
await profile('keyed by ids: 101 keys, the most common under half', 'MAP(VARCHAR, INTEGER)', ids(100, 200, 99), { line: '101 different keys, none in more than 99 rows: it looks keyed by an id.', nulls: '0' });
await profile('101 keys, the most common in half', 'MAP(VARCHAR, INTEGER)', ids(100, 200, 100), {
  line: 'the 20 most common of 101 keys, by the rows that hold them',
  top: [['same', '50%'], ...Array.from({ length: 100 }, (_, at) => `id${at}`).sort().slice(0, 19).map((key) => [key, '0.5%'] as [string, string])],
  nulls: '0',
});
await profile('100 keys, the most common under half', 'MAP(VARCHAR, INTEGER)', ids(99, 200, 99), {
  line: 'the 20 most common of 100 keys, by the rows that hold them',
  top: [['same', '49.5%'], ...Array.from({ length: 99 }, (_, at) => `id${at}`).sort().slice(0, 19).map((key) => [key, '0.5%'] as [string, string])],
  nulls: '0',
});
await profile('keyed by ids, each once', 'MAP(VARCHAR, INTEGER)', ids(150, 150, 0), { line: '150 different keys, none in more than 1 row: it looks keyed by an id.', nulls: '0' });
await profile('keyed by ids, a sample', 'MAP(VARCHAR, INTEGER)', ids(150, 150, 0), { line: 'At least 150 different keys, none in more than 1 row of the sample: it looks keyed by an id.', nulls: 'none in the sample' }, { ask: 'sample' });
// Of the rows that hold an object: 150 keys in each of 40 of 100 rows.
await profile('many keys in every object, most rows NULL', 'MAP(VARCHAR, INTEGER)', "SELECT i AS id, CASE WHEN i < 40 THEN MAP(list_transform(range(150), lambda k: 'k' || lpad(CAST(k AS VARCHAR), 3, '0')), list_transform(range(150), lambda k: CAST(k AS INTEGER))) END AS v FROM range(100) r(i)", {
  line: 'the 20 most common of 150 keys, by the rows that hold them',
  top: Array.from({ length: 20 }, (_, at) => [`k${String(at).padStart(3, '0')}`, '40%'] as [string, string]),
  nulls: '60',
});

// A JSON column, by what most of its values are.
await profile('JSON, mostly lists', 'JSON', [json('[1,2]'), json('[NaN,2,3]'), json('  [ ]'), json('{"a":1}'), json('5'), 'NULL'], { line: '0 to 3 items, half have 2 or fewer', bins: [1, 0, 1, 1], range: ['0', '3'], note: "2 values aren't lists.", nulls: '1' });
await profile('JSON, one length beside another kind', 'JSON', [json('[1,2]'), json('[3,4]'), json('"a"')], { line: '2 items in every list', note: "1 value isn't a list.", nulls: '0' });
await profile('JSON, mostly objects', 'JSON', [json('{"b":1,"a":null}'), json('{"a":[1],"a":2}'), json('[]'), 'NULL'], { line: 'its 2 keys, by the rows that hold them', top: [['a', '50%'], ['b', '25%']], note: "1 value isn't an object.", nulls: '1' });
await profile('JSON, lists and objects tied', 'JSON', [json('{"a":1}'), json('[1]')], { line: '1 item in every list', note: "1 value isn't a list.", nulls: '0' });
await profile('JSON, objects and plain values tied', 'JSON', [json('{"a":1}'), json('7')], { line: 'its one key, by the rows that hold it', top: [['a', '50%']], note: "1 value isn't an object.", nulls: '0' });
await profile('JSON, lists and plain values tied', 'JSON', [json('7'), json('[]')], { line: 'no items in any list', note: "1 value isn't a list.", nulls: '0' });
await profile('JSON, every value NULL', 'JSON', ['NULL', 'NULL', 'NULL'], { line: 'no values', nulls: '3' });
await profile('JSON, mostly plain values', 'JSON', [json('1'), json('1'), json('"a"'), json('[1]'), json('null'), 'NULL'], { line: 'all 4 values', top: [['1', '2'], ['"a"', '1'], ['[1]', '1'], ['null', '1']], nulls: '1', distinct: '4' });
await profile('JSON, plain values, a sample', 'JSON', [json('1'), json('1'), json('"a"')], { line: 'the 2 most common of at least 2 values', top: [['1', '2'], ['"a"', '1']], nulls: 'none in the sample', distinct: 'at least 2' }, { ask: 'sample' });
await profile("text that isn't JSON", 'VARCHAR', [json('[1,'), json('{"a"'), json('[1]')], { line: 'all 3 values', top: [['[1,', '1'], ['[1]', '1'], ['{"a"', '1']], nulls: '0', distinct: '3' }, { told: 'JSON' });
const LONG = 'x'.repeat(1_500);
await profile('JSON, long values that start alike', 'JSON', [json(`"${LONG}1"`), json(`"${LONG}2"`), json(`"${LONG}2"`)], { line: 'all 2 values', top: [[`"${'x'.repeat(999)}…`, '2'], [`"${'x'.repeat(999)}…`, '1']], nulls: '0', distinct: '2' });
await profile('JSON, a long key', 'JSON', [json(`{"${LONG}":1}`)], { line: 'its one key, by the rows that hold it', top: [[`${'x'.repeat(1000)}…`, '100%']], nulls: '0' });
await profile('a union, as text', 'UNION(n INTEGER, s VARCHAR)', ['1', '1', "'a'"], { line: 'all 2 values', top: [['1', '2'], ['a', '1']], nulls: '0', distinct: '2' }, { parquet: false });

// A grouping's table: each key its text, a row a group, its type the
// file's still.
const grouped = { ask: 'grouped', parquet: false } as const;
await profile("a grouping's list key", 'VARCHAR', [json('[a]'), json('[a, b]'), 'NULL'], { line: 'all 2 values', top: [['[a, b]', '1'], ['[a]', '1']], nulls: '1', distinct: '2' }, { ...grouped, told: 'VARCHAR[]' });
await profile("a grouping's struct key", 'VARCHAR', [json("{'x': 1}")], { line: 'its one value', top: [["{'x': 1}", '1']], nulls: '0', distinct: '1' }, { ...grouped, told: 'STRUCT(x INTEGER)' });
await profile("a grouping's map key", 'VARCHAR', [json('{a=1}')], { line: 'its one value', top: [['{a=1}', '1']], nulls: '0', distinct: '1' }, { ...grouped, told: 'MAP(VARCHAR, INTEGER)' });
await profile("a grouping's JSON key", 'VARCHAR', [json('["x","y"]'), json('[]'), 'NULL'], { line: '0 to 2 items, half have none', bins: [1, 0, 1], range: ['0', '2'], nulls: '1' }, { ...grouped, told: 'JSON' });
await profile('variants, as text', 'VARIANT', ['1', '1', "'a'", 'NULL'], { line: 'all 2 values', top: [['1', '2'], ['a', '1']], nulls: '1', distinct: '2' });
// A GeoParquet file's shapes, its bytes read as DuckDB 2.0 reads them.
await profile('shapes, as text', 'GEOMETRY', ["'POINT (1 2)'", "'POINT (1 2)'", "'LINESTRING (0 0, 1 1)'", 'NULL'], { line: 'all 2 values', top: [['POINT (1 2)', '2'], ['LINESTRING (0 0, 1 1)', '1']], nulls: '1', distinct: '2' });
// An unnamed field, its type's first word no key of the file's: from a
// table, since DuckDB's Parquet writer gives the field a name.
await profile('a struct of an unnamed zoned time', 'TUPLE(TIMESTAMP WITH TIME ZONE)', "SELECT row(TIMESTAMPTZ '2026-01-05 08:30:00+00') AS v", { line: 'its one value', top: [["('2026-01-05 08:30:00+00',)", '1']], nulls: '0', distinct: '1' }, { parquet: false });

// One row's values whole. What JSON has no form for, a column a case.
type Value = [name: string, value: string, type: string, tree: string[], copy: string];
const TYPED: Value[] = [
  ['floats', '[0.8116034, 1.5, 1e-7, NULL]', 'FLOAT[]', ['4 numbers, 1 of them NULL, 1e-07 to 1.5', '0: 0.8116034', '1: 1.5', '2: 1e-07', '3: NULL'], '[0.8116034,1.5,1e-07,null]'],
  ['odd', "['nan'::DOUBLE, 'inf'::DOUBLE, '-inf'::DOUBLE, -0.0::DOUBLE, 0.1::DOUBLE + 0.2::DOUBLE, 1e300::DOUBLE]", 'DOUBLE[]', ['6 numbers, 1 of them NaN, 2 infinite, -0.0 to 1e+300', '0: nan', '1: inf', '2: -inf', '3: -0.0', '4: 0.30000000000000004', '5: 1e+300'], '["NaN","Infinity","-Infinity",-0.0,0.30000000000000004,1e+300]'],
  ['prices', '[1.10, 2.00, 1234567.89]', 'DECIMAL(9,2)[]', ['3 numbers, 1.10 to 1234567.89', '0: 1.10', '1: 2.00', '2: 1234567.89'], '[1.10,2.00,1234567.89]'],
  ['shares', '[0.10, -0.05]', 'DECIMAL(2,2)[]', ['2 numbers, -.05 to .10', '0: .10', '1: -.05'], '[0.10,-0.05]'],
  ['big', '[12345678901234567890123, 9007199254740993]', 'DECIMAL(38,0)[]', ['2 numbers, 9007199254740993 to 12345678901234567890123', '0: 12345678901234567890123', '1: 9007199254740993'], '[12345678901234567890123,9007199254740993]'],
  ['ids', '[9007199254740993, 9223372036854775807]', 'BIGINT[]', ['2 numbers, 9007199254740993 to 9223372036854775807', '0: 9007199254740993', '1: 9223372036854775807'], '[9007199254740993,9223372036854775807]'],
  ['by_number', "MAP {2: ['a', NULL], 10: [], 1: NULL}", 'MAP(INTEGER, VARCHAR[])', ['3 fields', '2: ', '  2 items', '  0: "a"', '  1: NULL', '10: no items', '1: NULL'], '{"2":["a",null],"10":[],"1":null}'],
  ['by_object', "MAP {{'k': 1}: 2}", 'MAP(STRUCT(k INTEGER), INTEGER)', ['1 field', "{'k': 1}: 2"], `{"{'k': 1}":2}`],
  ['bytes', "['\\xAA\\x00Az'::BLOB]", 'BLOB[]', ['1 item', '0: "\\\\xAA\\\\x00Az"'], '["\\\\xAA\\\\x00Az"]'],
  ['times', "{'d': DATE '2026-01-05', 't': TIME '08:30:00.5', 'at': TIMESTAMP '2026-01-05 08:30:00.123456', 'zoned': TIMESTAMPTZ '2026-01-05 08:30:00+02'}", 'STRUCT(d DATE, t TIME, "at" TIMESTAMP, zoned TIMESTAMP WITH TIME ZONE)', ['4 fields', 'd: "2026-01-05"', 't: "08:30:00.5"', 'at: "2026-01-05 08:30:00.123456"', 'zoned: "2026-01-05 06:30:00+00"'], '{"d":"2026-01-05","t":"08:30:00.5","at":"2026-01-05 08:30:00.123456","zoned":"2026-01-05 06:30:00+00"}'],
  ['uuids', "['6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11'::UUID]", 'UUID[]', ['1 item', '0: "6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11"'], '["6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11"]'],
  ['names', `{'a b': 1, 'B"q': 'x, y', 'select': true, 'É,(': [1], '2': 0}`, 'STRUCT("a b" INTEGER, "B""q" VARCHAR, "select" BOOLEAN, "É,(" INTEGER[], "2" INTEGER)', ['5 fields', 'a b: 1', 'B"q: "x, y"', 'select: true', 'É,(: ', '  1 number, 1 to 1', '  0: 1', '2: 0'], '{"a b":1,"B\\"q":"x, y","select":true,"É,(":[1],"2":0}'],
  ['looks', "['null', '12', 'true', '', '[1]', 'a' || chr(10) || 'b', '\"q\"']", 'VARCHAR[]', ['7 items', '0: "null"', '1: "12"', '2: "true"', '3: ""', '4: "[1]"', '5: "a\\nb"', '6: "\\"q\\""'], '["null","12","true","","[1]","a\\nb","\\"q\\""]'],
  ['holes', "{'a': NULL, 'b': {'c': NULL}, 'l': [NULL, NULL]}", 'STRUCT(a INTEGER, b STRUCT(c VARCHAR), l DOUBLE[])', ['3 fields', 'a: NULL', 'b: ', '  1 field', '  c: NULL', 'l: ', '  2 items', '  0: NULL', '  1: NULL'], '{"a":null,"b":{"c":null},"l":[null,null]}'],
  ['array', '[1.5, 2]', 'FLOAT[2]', ['2 numbers, 1.5 to 2.0', '0: 1.5', '1: 2.0'], '[1.5,2.0]'],
  ['objects', "[{'role': 'user', 'n': 1}, NULL]", 'STRUCT("role" VARCHAR, n INTEGER)[]', ['2 items', '0: ', '  2 fields', '  role: "user"', '  n: 1', '1: NULL'], '[{"role":"user","n":1},null]'],
  ['words', "{'e': 'b, )', 'es': ['it''s']}", "STRUCT(e ENUM('a', 'b, )', 'it''s'), es ENUM('a', 'b, )', 'it''s')[])", ['2 fields', 'e: "b, )"', 'es: ', '  1 item', `  0: "it's"`], `{"e":"b, )","es":["it's"]}`],
  ['union', 'union_value(n := [1.10::DECIMAL(9,2)])', 'UNION(n DECIMAL(9,2)[], s VARCHAR)', ['1 field', 'n: ', '  1 number, 1.10 to 1.10', '  0: 1.10'], '{"n":[1.10]}'],
  ['inside', `{'j': '{"x":[1,NaN,{"y":"z"}]}'::JSON, 'p': '"a"'::JSON, 'n': '12'::JSON, 'u': NULL}`, 'STRUCT(j JSON, p JSON, n JSON, u JSON)', ['4 fields', 'j: ', '  1 field', '  x: ', '    3 items', '    0: 1', '    1: NaN', '    2: ', '      1 field', '      y: "z"', 'p: "a"', 'n: 12', 'u: NULL'], '{"j":{"x":[1,NaN,{"y":"z"}]},"p":"a","n":12,"u":null}'],
];
/** A row's case: each value's column, and what it reads as; read alone, and
 *  beside its page's text, as a row the table never read is. */
async function row(name: string, values: Value[], options: { parquet: boolean } = { parquet: true }): Promise<void> {
  const from = await stored(`SELECT ${values.map(([column, value, type]) => `CAST(${value} AS ${type}) AS "${column}"`).join(', ')}`, options.parquet);
  for (const ask of ['row', 'beside'] as const)
    cases.push({
      case: ask === 'row' ? name : `${name}, beside its page's text`,
      ask,
      from,
      columns: values.map(([column, , type]) => [column, type]),
      values: Object.fromEntries(values.map(([column, , , tree, copy]) => [column, tree.length ? { tree, copy } : copy])),
    });
}
const memoryOnly = new Set(['array', 'words', 'union', 'inside']);
await row('what JSON has no form for, from Parquet', TYPED.filter(([name]) => !memoryOnly.has(name)));
await row('what JSON has no form for, from a table', TYPED, { parquet: false });
// A file's own flat columns named as the read names its own: none is taken
// for the value beside it, nor left out.
cases.push({
  case: "a file's own __tycho_j0, beside its page's text",
  ask: 'beside',
  from: await stored(`SELECT 1::BIGINT AS id, 'mine' AS "__tycho_j0", ['a', 'b'] AS tags, 'too' AS "__TYCHO_V0"`, false),
  columns: [['id', 'BIGINT'], ['__tycho_j0', 'VARCHAR'], ['tags', 'VARCHAR[]'], ['__TYCHO_V0', 'VARCHAR']],
  values: { tags: { tree: ['2 items', '0: "a"', '1: "b"'], copy: '["a","b"]' } },
});
await row('each type empty', [
  ['l', '[]', 'VARCHAR[]', ['no items'], '[]'],
  ['m', 'MAP {}', 'MAP(INTEGER, VARCHAR)', ['no fields'], '{}'],
  ['ln', 'NULL', 'VARCHAR[]', [], 'NULL'],
  ['mn', 'NULL', 'MAP(INTEGER, VARCHAR)', [], 'NULL'],
  ['sn', 'NULL', 'STRUCT(a INTEGER)', [], 'NULL'],
]);
// A JSON column's values are its own text. The first is as a JSON Lines
// file read by DuckDB leaves it, a digit past a double's and a key twice.
const OWN = '{"id":12345678901234567890123,"z":1.10,"2":0,"1":"a","a":1,"a":{"b":[]},"é\\"<b>":"\\u0000\\n<script>"}';
await row(
  'JSON, its own text',
  [
    ['own', json(OWN), 'JSON', ['7 fields', 'id: 12345678901234567890123', 'z: 1.10', '2: 0', '1: "a"', 'a: 1', 'a: ', '  1 field', '  b: no items', 'é"<b>: "\\u0000\\n<script>"'], OWN],
    ['nans', json('[NaN,Infinity,-Infinity,nan,2,null]'), 'JSON', ['6 numbers, 1 of them NULL, 2 NaN, 2 infinite, 2 to 2', '0: NaN', '1: Infinity', '2: -Infinity', '3: nan', '4: 2', '5: NULL'], '[NaN,Infinity,-Infinity,nan,2,null]'],
    ['spaced', json(' [ 1 , "a" , ] '), 'JSON', ['2 items', '0: 1', '1: "a"'], ' [ 1 , "a" , ] '],
    ['plain', json('"text"'), 'JSON', [], 'plain'],
    ['number', json('5'), 'JSON', [], 'plain'],
    ['jnull', json('null'), 'JSON', [], 'plain'],
    ['none', 'NULL', 'JSON', [], 'NULL'],
  ],
  { parquet: false },
);
// A Parquet file's `VARIANT`: each value's own type, as a `JSON` column's.
await row('a variant, by what each holds', [
  ['held', "{'a': 1, 'b': ['x', NULL]}::VARIANT", 'VARIANT', ['2 fields', 'a: 1', 'b: ', '  2 items', '  0: "x"', '  1: NULL'], '{"a":1,"b":["x",null]}'],
  ['words', "{'a': 'nan'::DOUBLE}::VARIANT", 'VARIANT', ['1 field', 'a: NaN'], '{"a":"NaN"}'],
  ['number', '12::VARIANT', 'VARIANT', [], 'plain'],
  ['none', 'NULL', 'VARIANT', [], 'NULL'],
]);
// One inside a nested value: from a table, since DuckDB's Parquet writer
// takes one only as a column.
await row('a variant inside a struct and a list', [
  ['inside', "{'v': {'a': 1}::VARIANT, 'l': [2::VARIANT, 'x'::VARIANT, NULL]}", 'STRUCT(v VARIANT, l VARIANT[])', ['2 fields', 'v: ', '  1 field', '  a: 1', 'l: ', '  3 items', '  0: 2', '  1: "x"', '  2: NULL'], '{"v":{"a":1},"l":[2,"x",null]}'],
  // JSON has no form for these; a key is named as DuckDB prints it.
  ['words', "{'v': 'nan'::DOUBLE::VARIANT, 'l': ['inf'::DOUBLE::VARIANT, {'a': '-inf'::DOUBLE}::VARIANT]}", 'STRUCT(v VARIANT, l VARIANT[])', ['2 fields', 'v: NaN', 'l: ', '  2 items', '  0: Infinity', '  1: ', '    1 field', '    a: -Infinity'], '{"v":"NaN","l":["Infinity",{"a":"-Infinity"}]}'],
  ['key', "MAP {{'k': 'x'::VARIANT}: 2}", 'MAP(STRUCT(k VARIANT), INTEGER)', ['1 field', `{'k': '"x"'}: 2`], String.raw`{"{'k': '\"x\"'}":2}`],
  // A number and a text of its digits: two keys, never one DuckDB refuses.
  ['two keys', "MAP {1::VARIANT: 'a', '1'::VARIANT: 'b'}", 'MAP(VARIANT, VARCHAR)', ['2 fields', '1: "a"', '"1": "b"'], String.raw`{"1":"a","\"1\"":"b"}`],
], { parquet: false });
// Each side of the tree's limit, 4,000,000 characters: two bytes each here,
// so a limit in bytes would part them wrongly.
await row('a value at the limit, and one past it', [
  ['at', "['x' || repeat('é', 3999995)]", 'VARCHAR[]', ['1 item', `0: "x${'é'.repeat(299)}"`], `["x${'é'.repeat(3_999_995)}"]`],
  ['past', "['x' || repeat('é', 3999996)]", 'VARCHAR[]', [], '4,000,001 characters: too long to open as a tree.'],
]);

// ------------------------------------------------------------ the passes

const casesFile = join(dir, 'cases.json');
writeFileSync(casesFile, JSON.stringify(cases));
let failed = 0;
const answers: Record<string, unknown> = {};
for (const { case: name, sql } of pass('print_nested_sql', { TYCHO_NESTED_CASES: casesFile }) as { case: string; sql: string }[]) {
  try {
    const reader = await connection.runAndReadAll(sql);
    const types = reader.columnTypes().map(String);
    answers[name] = { fields: reader.columnNames().map((field, at) => [field, types[at]]), rows: reader.getRows().map((cells) => cells.map((cell) => (cell === null ? null : String(cell)))) };
  } catch (error) {
    console.log(`FAIL  ${name}: the crate's query failed: ${(error as Error).message.slice(0, 600)}\n${sql.slice(0, 1500)}`);
    process.exit(1);
  }
}
const answersFile = join(dir, 'answers.json');
writeFileSync(answersFile, JSON.stringify(answers));
const read = new Map((pass('print_nested_read', { TYCHO_NESTED_CASES: casesFile, TYCHO_NESTED_ANSWERS: answersFile }) as { case: string; read: Record<string, unknown> }[]).map((line) => [line.case, line.read]));

const shown = (value: unknown) => {
  const text = JSON.stringify(value) ?? 'nothing';
  return text.length > 700 ? `${text.slice(0, 700)}…` : text;
};
for (const test of cases) {
  const got = read.get(test.case) ?? {};
  const wrong: string[] = [];
  const same = (what: string, value: unknown, want: unknown) => {
    if (JSON.stringify(value) !== JSON.stringify(want)) wrong.push(`${what}: ${shown(value)}, by hand ${shown(want)}`);
  };
  if (test.profile) {
    const want = { bins: null, range: null, top: [], note: null, distinct: null, ...test.profile };
    for (const key of ['line', 'bins', 'range', 'top', 'note', 'nulls', 'distinct'] as const) same(key, got[key], want[key]);
  }
  if (test.values) {
    const values = (got.values ?? {}) as Record<string, Whole>;
    for (const [column, want] of Object.entries(test.values)) {
      const value = values[column];
      if (typeof want === 'string' || typeof value !== 'object') same(column, value, want);
      else {
        same(`${column}'s tree`, value.tree, want.tree);
        same(`${column}'s copy`, value.copy, want.copy);
      }
    }
    same('its columns', Object.keys(values).sort(), Object.keys(test.values).sort());
  }
  if (wrong.length) failed++;
  console.log(`${wrong.length ? 'FAIL' : 'ok  '}  ${test.case}${wrong.map((line) => `\n        ${line}`).join('')}`);
}
console.log(`${cases.length - failed} of ${cases.length} cases pass`);
process.exit(failed ? 1 : 0);
