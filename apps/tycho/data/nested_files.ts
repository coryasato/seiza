// Builds the test files that hold nested values, for how a nested value
// becomes its cell's text (`perf/nested-text.ts`) and how a JSON Lines file
// is read (`perf/jsonl-read.ts`), and records the hand-written JSON Lines
// cases (`fixtures-src/jsonl/`) in MANIFEST.json. Generated on native
// DuckDB from nothing: the same bytes from the same DuckDB.
//
// Two tables, each written as JSON Lines and as Parquet, the same values:
// - `nested-wide`: 50,000 rows of 101 columns, ten of them nested (a list
//   of text, of numbers, of objects, and of lists; an object, one four
//   levels deep, one whose keys differ by row; a list of chat messages; an
//   empty list and object among them), an id, and ninety flat (numbers,
//   text, booleans, dates): an evaluation log's shape.
// - `embeddings`: 20,000 rows of an id, a label, and a list of 768 floats
//   (FLOAT[] in the Parquet file, seven decimals in the JSON Lines).
// - `embeddings-random`, as Parquet alone: the same shape with floats that
//   don't repeat, so they compress as a model's do (hardly), in row groups
//   of 4,096: what one value costs to read, and to fetch, of a real file.
// - `compresses`, as Parquet alone: 40,000 rows of an id, a class, a list of
//   768 small integers, and one of 50 texts of 5 kB, which compress to
//   almost nothing: what a row holds in memory is no share of the file's
//   size (`perf/peaks.ts`).
// - `widens`, as JSON Lines alone: 60,000 rows of an id, a class, and a
//   text, short but in the last quarter, where it is one of 50 of 5 kB.
// - `columns`, as Parquet alone: 122,880 rows of an id and 200 whole numbers,
//   none nested, in one row group: its pages take 189 MiB unzipped, however
//   few rows a filter leaves (`perf/peaks.ts`).
// And each Parquet file twice more with its nested columns already text,
// so the app as it stands opens what a page of text would hand its table:
// `-text` (each nested value as JSON text, whole) and `-cut` (that text's
// first 200 characters).
//
// And `nested-long`, as JSON Lines and as Parquet: five rows past each limit
// of the Row tab's tree (`crate/src/nested/tree.rs`): a value past 4,000,000
// characters, which has none, levels of 100, 101, 1,000, and 2,500 items, and
// texts past 300 and 10,000 characters inside a list of objects.
//
// And `nested-<case>.parquet` for each hand-written `fixtures-src/jsonl/nested-*.jsonl`:
// the file as native DuckDB's `read_json` types it, written as Parquet, so
// a nested value's text is tried on both sources of the same values.
//
// And `nested-typed.parquet`: a few rows of nested values whose types JSON
// can't write as they are (`perf/nested-tree.ts`, `typed`): floats, decimals
// with zeros at their end, NaN and the infinities, integers past 64 bits,
// maps keyed by numbers and by objects, bytes, times, UUIDs, names that need
// quotes, text that looks like another type, and NULL at every level.
//
// Each file's rows, bytes, and SHA-256 go into MANIFEST.json, under `drop/`.
//
// Usage: node apps/tycho/data/nested_files.ts [name-substring…]

import { createHash } from 'node:crypto';
import { createReadStream, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DuckDBInstance } from '@duckdb/node-api';

const dataDir = dirname(fileURLToPath(import.meta.url));
const manifestPath = join(dataDir, 'MANIFEST.json');
const casesDir = join(dataDir, 'fixtures-src/jsonl');
const only = process.argv.slice(2);
const wanted = (name: string) => only.length === 0 || only.some((part) => name.includes(part));
const sql = (text: string) => text.replaceAll("'", "''");
async function sha256(path: string): Promise<string> {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk as Buffer);
  return hash.digest('hex');
}

const WIDE_ROWS = 50_000;
const EMBEDDING_ROWS = 20_000;
const CUT = 200;
const WORDS = "['alpha', 'bravo', 'charlie', 'delta', 'echo', 'foxtrot', 'golf', 'hotel']";
const word = (seed: string) => `${WORDS}[1 + (hash(i, ${seed}) % 8)::INTEGER]`;
/** The wide table's ninety flat columns: thirty each of integers, doubles,
 *  and text, in turn, with a boolean and a date every tenth. */
const flat = Array.from({ length: 90 }, (_, n) => {
  const name = `c${String(n).padStart(2, '0')}`;
  if (n % 10 === 8) return `(hash(i, ${n}) % 2 = 0) AS ${name}`;
  if (n % 10 === 9) return `(DATE '2026-01-01' + (hash(i, ${n}) % 365)::INTEGER) AS ${name}`;
  if (n % 3 === 0) return `(hash(i, ${n}) % 100000)::BIGINT AS ${name}`;
  if (n % 3 === 1) return `round((hash(i, ${n}) % 1000000) / 1000.0, 3) AS ${name}`;
  return `${word(String(n))} || '-' || (hash(i, ${n}) % 500)::VARCHAR AS ${name}`;
});
/** The ten nested columns. */
const NESTED = [
  'tags',
  'scores',
  'messages',
  'meta',
  'usage',
  'by_user',
  'spans',
  'matrix',
  'empty_list',
  'tool_calls',
];
const nested = [
  `[${word("'t1'")}, ${word("'t2'")} || ' ' || ${word("'t3'")}, 'c,d'] AS tags`,
  `list_transform(range(8), lambda k: round((hash(i, k) % 100000) / 100000.0, 5)) AS scores`,
  `[{'role': 'user', 'content': 'Classify the ticket: ' || ${word("'m1'")} || ' "' || ${word("'m2'")} || '", ' || ${word("'m3'")}}, {'role': 'assistant', 'content': ${word("'m4'")}}] AS messages`,
  `{'source': 'support-queue', 'customer': {'plan': {'name': ${word("'p'")}, 'limits': {'seats': (hash(i, 'seats') % 50)::BIGINT, 'regions': ['us', 'eu']}}}, 'lang': 'en'} AS meta`,
  `{'prompt_tokens': (hash(i, 'pt') % 4096)::BIGINT, 'completion_tokens': (hash(i, 'ct') % 1024)::BIGINT, 'cached': hash(i, 'c') % 3 = 0} AS usage`,
  `MAP {'user_' || (hash(i, 'u') % 5000)::VARCHAR: (hash(i, 'v') % 100)::BIGINT} AS by_user`,
  `[{'start': (hash(i, 's1') % 100)::BIGINT, 'end': 100 + (hash(i, 's2') % 100)::BIGINT, 'label': ${word("'s3'")}}] AS spans`,
  `[[1, 2, (hash(i, 'x') % 9)::BIGINT], [(hash(i, 'y') % 9)::BIGINT]] AS matrix`,
  `CAST([] AS VARCHAR[]) AS empty_list`,
  `CASE WHEN hash(i, 'tc') % 4 = 0 THEN NULL ELSE [{'name': 'lookup', 'arguments': {'query': ${word("'q'")}, 'limit': (hash(i, 'l') % 20)::BIGINT}}] END AS tool_calls`,
];
const WIDE = `SELECT i AS id, ${flat.slice(0, 45).join(', ')}, ${nested.join(', ')}, ${flat.slice(45).join(', ')} FROM range(${WIDE_ROWS}) r(i)`;
const EMBEDDINGS = `SELECT i AS id, ${word("'label'")} AS label, list_transform(range(768), lambda k: round(sin(i * 131 + k), 7)::FLOAT) AS embedding FROM range(${EMBEDDING_ROWS}) r(i)`;
/** `columns` of `select` as JSON text, cut at `cut` characters when given. */
const asText = (select: string, columns: string[], cut?: number) =>
  `SELECT * REPLACE (${columns.map((c) => `${cut ? `left(CAST(to_json(${c}) AS VARCHAR), ${cut})` : `CAST(to_json(${c}) AS VARCHAR)`} AS ${c}`).join(', ')}) FROM (${select})`;

const manifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as Record<string, unknown>;
const db = await (await DuckDBInstance.create(':memory:')).connect();
const version = String((await (await db.run('SELECT version()')).getRows())[0]![0]);
mkdirSync(join(dataDir, 'drop'), { recursive: true });

async function write(name: string, select: string, source: string, rowGroup = 30_720): Promise<void> {
  if (!wanted(name)) return;
  const path = join(dataDir, name);
  const parquet = name.endsWith('.parquet');
  const started = Date.now();
  await db.run(`COPY (${select}) TO '${sql(path)}' ${parquet ? `(FORMAT parquet, COMPRESSION zstd, ROW_GROUP_SIZE ${rowGroup})` : '(FORMAT json)'}`);
  const rows = Number((await (await db.run(`SELECT count(*) FROM ${parquet ? 'read_parquet' : 'read_json'}('${sql(path)}'${parquet ? '' : ", format = 'newline_delimited', sample_size = 1000"})`)).getRows())[0]![0]);
  const bytes = statSync(path).size;
  manifest[name] = { rows, bytes, sha256: await sha256(path), source, writer: `DuckDB ${version}, ${parquet ? `ZSTD, ROW_GROUP_SIZE ${rowGroup}` : 'JSON Lines'}` };
  console.log(`${name}: ${rows.toLocaleString('en-US')} rows, ${(bytes / 2 ** 20).toFixed(1)} MiB, ${((Date.now() - started) / 1000).toFixed(1)} s`);
}

const wideSource = `generated: ${WIDE_ROWS.toLocaleString('en-US')} rows of 101 columns, ten nested (${NESTED.join(', ')})`;
await write('drop/nested-wide.jsonl', WIDE, wideSource);
await write('drop/nested-wide.parquet', WIDE, wideSource);
await write('drop/nested-wide-text.parquet', asText(WIDE, NESTED), `${wideSource}, each nested value as its JSON text`);
await write('drop/nested-wide-cut.parquet', asText(WIDE, NESTED, CUT), `${wideSource}, each nested value as its JSON text's first ${CUT} characters`);
const embeddingSource = `generated: ${EMBEDDING_ROWS.toLocaleString('en-US')} rows of an id, a label, and a list of 768 floats`;
await write('drop/embeddings.jsonl', EMBEDDINGS, embeddingSource);
await write('drop/embeddings.parquet', EMBEDDINGS, embeddingSource);
await write('drop/embeddings-text.parquet', asText(EMBEDDINGS, ['embedding']), `${embeddingSource}, the list as its JSON text`);
await write('drop/embeddings-cut.parquet', asText(EMBEDDINGS, ['embedding'], CUT), `${embeddingSource}, the list as its JSON text's first ${CUT} characters`);

await write(
  'drop/embeddings-random.parquet',
  `SELECT i AS id, ${word("'label'")} AS label, list_transform(range(768), lambda k: ((hash(i, k) % 2000003) / 1000001.0 - 1)::FLOAT) AS embedding FROM range(${EMBEDDING_ROWS}) r(i)`,
  `${embeddingSource}, none repeated`,
  4096,
);
await write(
  'drop/compresses.parquet',
  `SELECT i AS id, 'class ' || (i % 20) AS class, list_transform(range(768), lambda k: (hash(i, k) % 8)::BIGINT) AS list, repeat('word' || (i % 50) || ' ', 700) AS text FROM range(40000) r(i)`,
  'generated: 40,000 rows of an id, a class, a list of 768 small integers, and one of 50 texts of 5 kB, which compress to almost nothing',
);
await write(
  'drop/widens.jsonl',
  `SELECT i AS id, 'class ' || (i % 20) AS class, repeat('word' || (i % 50) || ' ', CASE WHEN i < 45000 THEN 1 ELSE 700 END) AS text FROM range(60000) r(i)`,
  'generated: 60,000 rows of an id, a class, and a text, one word in the first three quarters and one of 50 of 5 kB in the last',
);
await write(
  'drop/columns.parquet',
  `SELECT i AS id, ${Array.from({ length: 200 }, (_, k) => `(i * ${k + 1} % 100003)::BIGINT AS c${k}`).join(', ')} FROM range(122880) r(i)`,
  'generated: 122,880 rows of an id and 200 whole numbers, in one row group',
  122_880,
);

// Past each limit of the Row tab's tree, a row a case; the last holds an
// empty list and a NULL.
const LONG = `SELECT i AS id,
  CASE i WHEN 0 THEN list_transform(range(100000), lambda k: 'step ' || k || ', a line of a trace that goes on and on') WHEN 4 THEN [] ELSE ['step 0'] END AS trace,
  CASE WHEN i < 4 THEN list_transform(range([2500, 1000, 101, 100][1 + i]), lambda k: 'event ' || k) END AS events,
  [{'role': 'user', 'content': repeat('Why was I charged twice? ', 1 + i::INTEGER * 20)}, {'role': 'assistant', 'content': repeat('One of them is a pending hold. ', 400)}] AS messages
  FROM range(5) r(i)`;
const longSource = "generated: a nested value past each of the Row tab's limits: 4,000,000 characters; 100, 101, 1,000, and 2,500 items; texts past 300 and 10,000 characters";
await write('drop/nested-long.jsonl', LONG, longSource);
await write('drop/nested-long.parquet', LONG, longSource);

// Each hand-written nested case as Parquet, as native DuckDB types it, and
// what a nested column is in the file: a row of `parquet_metadata` for each
// leaf of each column, which is what a remote read's figures count.
for (const file of readdirSync(casesDir).filter((file) => /^nested-.*\.jsonl$/.test(file)).sort()) {
  const name = `drop/${file.replace('.jsonl', '.parquet')}`;
  await write(name, `SELECT * FROM read_json('${sql(join(casesDir, file))}', format = 'newline_delimited')`, `fixtures-src/jsonl/${file}, as read_json types it`);
}
/** The first row holds each case, the second the same column empty, the
 *  third NULL (no UNION: a Parquet file has none). */
const TYPED: [string, string, string][] = [
  ['floats', '[0.8116034, 1.5, 1e-7, NULL]', 'FLOAT[]'],
  ['odd', "['nan'::DOUBLE, 'inf'::DOUBLE, '-inf'::DOUBLE, -0.0::DOUBLE, 0.1::DOUBLE + 0.2::DOUBLE, 1e300::DOUBLE]", 'DOUBLE[]'],
  ['prices', '[1.10, 2.00, 1234567.89]', 'DECIMAL(9,2)[]'],
  ['big', '[12345678901234567890123, 9007199254740993]', 'DECIMAL(38,0)[]'],
  ['ids', '[9007199254740993, 9223372036854775807]', 'BIGINT[]'],
  ['by_number', "MAP {2: ['a', NULL], 10: [], 1: NULL}", 'MAP(INTEGER, VARCHAR[])'],
  ['by_object', "MAP {{'k': 1}: 2}", 'MAP(STRUCT(k INTEGER), INTEGER)'],
  ['bytes', "['\\xAA\\x00Az'::BLOB]", 'BLOB[]'],
  ['times', "{'d': DATE '2026-01-05', 't': TIME '08:30:00.5', 'at': TIMESTAMP '2026-01-05 08:30:00.123456', 'zoned': TIMESTAMPTZ '2026-01-05 08:30:00+02'}", 'STRUCT(d DATE, t TIME, "at" TIMESTAMP, zoned TIMESTAMP WITH TIME ZONE)'],
  ['uuids', "['6d8f0c0e-7f1b-4c1e-9f0a-2f6b1f7f0a11'::UUID]", 'UUID[]'],
  ['names', `{'a b': 1, 'B"q': 'x, y', 'select': true, 'É,(': [1], '2': 0}`, 'STRUCT("a b" INTEGER, "B""q" VARCHAR, "select" BOOLEAN, "É,(" INTEGER[], "2" INTEGER)'],
  ['looks', "['null', '12', 'true', '', '[1]', 'a' || chr(10) || 'b', '\"q\"', chr(8238) || 'x']", 'VARCHAR[]'],
  ['holes', "{'a': NULL, 'b': {'c': NULL}, 'l': [NULL, NULL]}", 'STRUCT(a INTEGER, b STRUCT(c VARCHAR), l DOUBLE[])'],
];
const blank = (type: string) => (type.endsWith(']') ? '[]' : type.startsWith('MAP(') ? 'MAP {}' : 'NULL');
await write(
  'drop/nested-typed.parquet',
  [0, 1, 2].map((row) => `SELECT ${row} AS id, ${TYPED.map(([name, value, type]) => `(${row === 0 ? value : row === 1 ? blank(type) : 'NULL'})::${type} AS ${name}`).join(', ')}`).join(' UNION ALL '),
  'generated: nested values whose types JSON has no form for, a column a case, then each empty, then NULL',
);
for (const name of ['drop/nested-wide.parquet', 'drop/embeddings.parquet']) {
  if (!wanted(name)) continue;
  const leaves = await (await db.run(`SELECT path_in_schema, count(*) AS chunks, sum(total_compressed_size) AS bytes FROM parquet_metadata('${sql(join(dataDir, name))}') GROUP BY ALL ORDER BY min(column_id)`)).getRows();
  const nestedLeaves = leaves.filter((leaf) => String(leaf[0]).includes(','));
  console.log(`${name}: ${leaves.length} leaf columns in the footer for its ${name.includes('wide') ? 101 : 3} columns; the nested ones' leaves:`);
  for (const [path, chunks, bytes] of nestedLeaves) console.log(`  ${String(path).padEnd(46)} ${chunks} chunks, ${(Number(bytes) / 1024).toFixed(0)} KiB`);
}

// The hand-written cases: bytes and SHA-256 alone (no row count: several
// are files no reader takes as rows).
const CASES: Record<string, string> = {
  'sniff.jsonl': "each type the sniff may read from a value: an integer, text, a number, true and false, a date, a timestamp in four forms, a time, an integer past 64 bits, exponents, an integer among decimals, digits in quotes, null in every line, a UUID",
  'sniff-big.jsonl': 'integers at and past the ends of 64 bits, signed and unsigned',
  'keys.jsonl': 'a key missing from a line, keys in another order, a null',
  'keys-later.jsonl': "keys.jsonl's later chunk: two keys that first appear in it",
  'type-changes.jsonl': 'a key whose type differs by line inside the first chunk: a number, text, and true; an object, a list, and text; a number, then an object; an integer, then a decimal',
  'type-changes-later.jsonl': "type-changes.jsonl's later chunk: text in a key the first chunk read as integers",
  'type-changes-later-float.jsonl': "type-changes.jsonl's later chunk: a decimal in a key the first chunk read as integers",
  'type-changes-later-object.jsonl': "type-changes.jsonl's later chunk: an object in a key the first chunk read as integers",
  'type-changes-later-big.jsonl': "type-changes.jsonl's later chunk: an integer past 64 bits in a key the first chunk read as integers",
  'times-later.jsonl': "sniff.jsonl's later chunk: text that isn't a time in a key the first chunk read as ISO times, and two more ISO times, with a Z and an offset",
  'keys-nested-later.jsonl': "nested-deep.jsonl's later chunk: a key that first appears inside a nested object",
  'nulls.jsonl': 'a key that is null in every line of the first chunk',
  'nulls-later.jsonl': "nulls.jsonl's later chunk: the key's first value, text, then null again",
  'words.jsonl': 'NaN and the infinities as text: among decimals, whole numbers, and dates, alone, spelled another way, beside other text, among times, and inside a nested value',
  'words-later.jsonl': "words.jsonl's later chunk: a word first in decimals, in whole numbers, in a key null till then, and in a new key; other text after words; dates after an infinite one",
  'names-case.jsonl': 'three keys that differ only by case',
  'names-repeated.jsonl': 'a key repeated in one object',
  'names-empty.jsonl': 'an empty key, and a key that is one space',
  'names-reserved.jsonl': "keys named as DuckDB's and Tycho's own columns: rowid, __tycho_row, file_row_number, select",
  'names-nul.jsonl': 'a key and a value that each hold a NUL, written as its escape',
  'lines-blank.jsonl': 'a blank line and a line of spaces between records',
  'lines-not-json.jsonl': "a line that isn't JSON, and a record cut short",
  'lines-not-objects.jsonl': 'lines that are a list, a number, text, and null among objects',
  'lines-lists-only.jsonl': 'every line a list',
  'lines-two-objects.jsonl': 'two objects on one line',
  'one-array.json': 'one JSON array of objects over several lines: not JSON Lines',
  'one-array-one-line.json': 'one JSON array of objects on one line: not JSON Lines',
  'one-object-pretty.json': 'one pretty-printed object: not JSON Lines',
  'nested-deep.jsonl': 'an object four levels deep',
  'nested-lists.jsonl': 'lists of objects, of mixed types, of numbers, of text, and of lists, empty in one line',
  'nested-empty.jsonl': 'an empty list and an empty object in every line, a null and then a list',
  'nested-text.jsonl': "nested values whose text needs care: a comma, both quotes, an empty string, a null, a date, a line break and a tab, inside a list and an object",
};
for (const file of readdirSync(casesDir).sort()) {
  if (!CASES[file]) throw new Error(`fixtures-src/jsonl/${file} has no description here: say what its case is`);
  const path = join(casesDir, file);
  manifest[`fixtures-src/jsonl/${file}`] = { bytes: statSync(path).size, sha256: await sha256(path), source: `written by hand: ${CASES[file]}` };
}
writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
