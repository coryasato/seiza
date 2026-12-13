// Builds the drop-test files. They're files a visitor could drop, so
// they're opened from disk, never R2: by hand for the 1 GB memory check
// (perf/CLAUDE.md), and by the checks the rebuild writes again.
//
// The source: the full asteroid sample, the observatory's
// data/raw/asteroids/sbdb.parquet (`just observatory data --only asteroids`),
// checked against the SHA-256 its MANIFEST.json pins (the asteroids'
// `sources`). The observatory owns the sample's fetch and prep; these files
// are a second reader of it.
//
// The CSV fixture, fixtures/asteroids.csv: the sample's rows as CSV, then
// the hand-written tricky rows (fixtures-src/tricky_rows.csv: quoted commas,
// newlines, and quotes in names), cast to the sample's types.
//
// Row-group layouts, from the sample: the asteroid table repeated k times, in file
// order, to ~100 MB and ~1 GB. The 1 GB file comes in three row-group
// layouts, since a dropped file's layout isn't ours to choose and a page read
// decodes whole row groups: our samples' 30,720 rows, DuckDB's default
// 122,880, and pyarrow's 1,048,576.
//
// The CSV, from the fixture (tricky rows included): its header once,
// then its body 6 times, byte for byte, to ~1 GB. The row count is DuckDB's
// (quoted newlines make it differ from the line count), with the quote set:
// DuckDB's sniffer reads only the head, sees no quotes, and picks none, and
// the quoted rows at the end then fail to parse.
//
// The size ceiling: the Parquet table repeated to ~2.2 GB and ~4.5 GB
// (DuckDB's default 122,880-row groups, as a visitor's file would most
// likely have), ~4.6 GB (past 2^32 bytes), and ~9.6 GB, and the CSV fixture to ~2,
// ~4, ~5.4, ~8.6, and ~10.7 GB; and random-hex.csv (~4.6 GB of random hex,
// which compresses badly: under the 6 GB limit, over DuckDB's memory budget).
//
// Cell overflow: overflow.parquet, 2,000 rows of values too wide
// for their columns, of every kind the table formats differently: long,
// non-Latin, and multi-line text, integers at their types' ends (BIGINT, UBIGINT; Parquet
// has no 128-bit integer: DuckDB writes a HUGEINT as DOUBLE), doubles that
// round (long, huge, tiny, negative), FLOAT, and DECIMAL(38,0) and (38,10).
//
// Groupings: groupings.parquet, 30,000,000 generated rows for a grouping's
// memory (`perf/groupings.ts`; the plan in docs/milestones.md, "When
// DuckDB runs out", the warning's measurement). A column for each
// level of groups (1, 2, 5, 10, 20, and 30 million) in each key's width:
// `g<n>m_int` a BIGINT, `g<n>m_t16` 16 hex characters, `g<n>m_t64` 64. A
// row's level-n key is p mod n million, where p is the row's place in a
// shuffle of 0 to 30 million (its rank by `hash`), so each level has exactly
// its groups and none is a sorted run; its text keys spell that number
// through md5, and are checked to have as many groups as the BIGINT. Two
// columns to summarize: `x`, a DOUBLE, and `n`, a BIGINT, both from `hash`.
// Built from nothing: the same bytes from the same DuckDB.
//
// Large footers: footer-600x1000.parquet and footer-1000x2400.parquet,
// generated: 600 INTEGER columns in 1,000 row groups and 1,000 in 2,400, of
// 2,048 rows each (the least DuckDB's writer keeps to a group), every value
// its column's number, so the data is small and the footer is most of the
// file: about 45 MB and 182 MB of footer, a row of `fetch::layout_sql` per
// column chunk (600,000 and 2.4 million). The first is past the 32 MB line,
// so a URL's open asks before it reads the footer; the two together measure
// what a footer costs the tab, for the ceiling behind the ask
// (`remote::FOOTER_CEILING`, `perf/remote-cost.ts`'s `open` pass). Built from
// nothing: the same bytes from the same DuckDB, in about 10 and 45 s.
//
// Each file's rows, bytes, row groups, and SHA-256 go into MANIFEST.json,
// the fixture's under `fixtures/`, the rest under `drop/`.
//
// Usage: node apps/tycho/data/drop_files.ts [name-substring…]
// (the CSV files build the fixture first when it's missing)

import { createHash } from 'node:crypto';
import { closeSync, createReadStream, createWriteStream, existsSync, mkdirSync, openSync, readFileSync, readSync, statSync, writeFileSync } from 'node:fs';
import { once } from 'node:events';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DuckDBInstance } from '@duckdb/node-api';

const dataDir = dirname(fileURLToPath(import.meta.url));
const manifestPath = join(dataDir, 'MANIFEST.json');
const observatoryData = join(dataDir, '../../observatory/data');
/** The full asteroid sample, and its file name in the observatory's pins. */
const SBDB = 'sbdb.parquet';
const source = join(observatoryData, 'raw/asteroids', SBDB);
const FIXTURE = 'fixtures/asteroids.csv';
const csvSource = join(dataDir, FIXTURE);
/** With arguments, only the files whose names contain one of them. */
const only = process.argv.slice(2);
const wanted = (name: string) => only.length === 0 || only.some((part) => name.includes(part));

/** Name → (copies of the asteroid table, rows per row group). */
const FILES: Record<string, [number, number]> = {
  'drop/asteroids-x3.parquet': [3, 30_720],
  'drop/asteroids-x27.parquet': [27, 30_720],
  'drop/asteroids-x27-rg122880.parquet': [27, 122_880],
  'drop/asteroids-x27-rg1048576.parquet': [27, 1_048_576],
  'drop/asteroids-x60-rg122880.parquet': [60, 122_880],
  'drop/asteroids-x120-rg122880.parquet': [120, 122_880],
  'drop/asteroids-x130-rg122880.parquet': [130, 122_880],
  'drop/asteroids-x270-rg122880.parquet': [270, 122_880],
};

/** Name → copies of the CSV fixture's body. */
const CSV_FILES: Record<string, number> = {
  'drop/asteroids-x6.csv': 6,
  'drop/asteroids-x12.csv': 12,
  'drop/asteroids-x24.csv': 24,
  'drop/asteroids-x30.csv': 30,
  'drop/asteroids-x48.csv': 48,
  'drop/asteroids-x60.csv': 60,
};

async function sha256(path: string): Promise<string> {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk as Buffer);
  return hash.digest('hex');
}

const sql = (text: string) => text.replaceAll("'", "''");

/** The sample's SHA-256 as the observatory pins it, after checking the file
 *  against it: once, and only when a file built from it is wanted. */
let sourceSha: string | undefined;
async function pinnedSource(): Promise<string> {
  if (sourceSha) return sourceSha;
  const pins = (JSON.parse(readFileSync(join(observatoryData, 'MANIFEST.json'), 'utf8')) as Record<string, { sources?: { file: string; sha256: string }[] }>)[
    'asteroids.parquet'
  ]?.sources;
  const pin = pins?.find((candidate) => candidate.file === SBDB)?.sha256;
  if (!pin) throw new Error(`the observatory's MANIFEST.json pins no ${SBDB}`);
  if (!existsSync(source)) throw new Error(`${source} is missing: run \`just observatory data --only asteroids\` first`);
  const found = await sha256(source);
  if (found !== pin) throw new Error(`${source}: SHA-256 ${found}, but the observatory's MANIFEST.json pins ${pin}; rebuild it with \`just observatory data --only asteroids\``);
  return (sourceSha = pin);
}

mkdirSync(join(dataDir, 'drop'), { recursive: true });
mkdirSync(join(dataDir, 'fixtures'), { recursive: true });
const instance = await DuckDBInstance.create(':memory:');
const conn = await instance.connect();
const writer = `DuckDB ${(await conn.runAndReadAll('SELECT version()')).getRows()[0]?.[0]}`;
const manifest = JSON.parse(readFileSync(manifestPath, 'utf8')) as Record<string, unknown>;

// The fixture, when it's wanted, or missing and a CSV file built from it is.
if (wanted(FIXTURE) || (!existsSync(csvSource) && Object.keys(CSV_FILES).some(wanted))) {
  const pin = await pinnedSource();
  await conn.run(`CREATE TEMP TABLE fixture AS SELECT *, 0 AS part FROM read_parquet('${sql(source)}')`);
  // INSERT casts the tricky rows' text to the sample's types.
  await conn.run(
    `INSERT INTO fixture BY NAME SELECT *, 1 AS part FROM read_csv('${sql(join(dataDir, 'fixtures-src/tricky_rows.csv'))}', header = true, all_varchar = true)`,
  );
  const reused = Number((await conn.runAndReadAll('SELECT count(*) - count(DISTINCT spkid) FROM fixture')).getRows()[0]![0]);
  if (reused > 0) throw new Error('a tricky row reuses an spkid');
  await conn.run(`COPY (SELECT * EXCLUDE (part) FROM fixture ORDER BY part, spkid) TO '${sql(csvSource)}' (FORMAT csv, HEADER true)`);
  const rows = Number((await conn.runAndReadAll('SELECT count(*) FROM fixture')).getRows()[0]![0]);
  await conn.run('DROP TABLE fixture');
  manifest[FIXTURE] = {
    rows,
    bytes: statSync(csvSource).size,
    sha256: await sha256(csvSource),
    source: `${SBDB} (sha256 ${pin.slice(0, 12)}…), then fixtures-src/tricky_rows.csv`,
    writer: `${writer}, CSV with header`,
  };
  console.log(`${FIXTURE}: ${(statSync(csvSource).size / 2 ** 20).toFixed(1)} MiB, ${rows} rows`);
}

for (const [name, [copies, rowGroup]] of Object.entries(FILES)) {
  if (!wanted(name)) continue;
  const pin = await pinnedSource();
  const path = join(dataDir, name);
  const started = performance.now();
  // `copy` outer, file order inner: the asteroid table k times over, in order.
  await conn.run(
    `COPY (SELECT a.* EXCLUDE (file_row_number) FROM range(${copies}) c(copy), ` +
      `read_parquet('${source.replaceAll("'", "''")}', file_row_number = true) a ORDER BY copy, a.file_row_number) ` +
      `TO '${path.replaceAll("'", "''")}' (FORMAT parquet, COMPRESSION zstd, ROW_GROUP_SIZE ${rowGroup})`,
  );
  const meta = (await conn.runAndReadAll(`SELECT num_rows, num_row_groups FROM parquet_file_metadata('${path.replaceAll("'", "''")}')`)).getRows()[0]!;
  manifest[name] = {
    rows: Number(meta[0]),
    bytes: statSync(path).size,
    sha256: await sha256(path),
    source: `${SBDB} (sha256 ${pin.slice(0, 12)}…) × ${copies}`,
    rowGroups: Number(meta[1]),
    writer: `${writer}, ZSTD, ROW_GROUP_SIZE ${rowGroup}`,
  };
  console.log(`${name}: ${(statSync(path).size / 2 ** 20).toFixed(1)} MiB, ${meta[0]} rows, ${meta[1]} row groups (${((performance.now() - started) / 1000).toFixed(1)} s)`);
}
/** The fixture's SHA-256 as MANIFEST.json records it, after checking the
 *  file against it: once, and only when a CSV file built from it is wanted. */
let csvSha: string | undefined;
async function pinnedFixture(): Promise<string> {
  if (csvSha) return csvSha;
  const recorded = (manifest[FIXTURE] as { sha256?: string } | undefined)?.sha256;
  if (!recorded) throw new Error(`MANIFEST.json has no ${FIXTURE}: build it with \`just tycho drop-files fixtures/\``);
  const found = await sha256(csvSource);
  if (found !== recorded) throw new Error(`${FIXTURE}: SHA-256 ${found}, but MANIFEST.json records ${recorded}: build it again with \`just tycho drop-files fixtures/\``);
  return (csvSha = recorded);
}
for (const [name, copies] of Object.entries(CSV_FILES)) {
  if (!wanted(name)) continue;
  const fixtureSha = await pinnedFixture();
  const path = join(dataDir, name);
  const started = performance.now();
  const fixture = readFileSync(csvSource);
  const bodyStart = fixture.indexOf(0x0a) + 1;
  const out = createWriteStream(path);
  out.write(fixture.subarray(0, bodyStart));
  for (let copy = 0; copy < copies; copy++) {
    if (!out.write(fixture.subarray(bodyStart))) await once(out, 'drain');
  }
  out.end();
  await once(out, 'finish');
  const rows = Number((await conn.runAndReadAll(`SELECT count(*) FROM read_csv('${sql(path)}', header = true, quote = '"', escape = '"', all_varchar = true)`)).getRows()[0]![0]);
  manifest[name] = {
    rows,
    bytes: statSync(path).size,
    sha256: await sha256(path),
    source: `${FIXTURE} (sha256 ${fixtureSha.slice(0, 12)}…): header, then its body × ${copies}`,
    writer: 'drop_files.ts, byte for byte; rows counted by ' + writer,
  };
  console.log(`${name}: ${(statSync(path).size / 2 ** 20).toFixed(1)} MiB, ${rows} rows (${((performance.now() - started) / 1000).toFixed(1)} s)`);
}
// A CSV that compresses badly (random hex), ~4.6 GB: under the 6 GB
// limit, over DuckDB's memory budget, so its load must stop at the budget.
const RANDOM_CSV = 'drop/random-hex.csv';
if (wanted(RANDOM_CSV)) {
  const path = join(dataDir, RANDOM_CSV);
  const started = performance.now();
  const out = createWriteStream(path);
  out.write('id,a,b,c\n');
  // xorshift32, seeded: the same bytes every run.
  let state = 0x9e3779b9;
  const next = () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  };
  const hex = (words: number) => Array.from({ length: words }, () => next().toString(16).padStart(8, '0')).join('');
  const rows = 50_000_000;
  let batch = '';
  for (let row = 0; row < rows; row++) {
    batch += `${row},${hex(4)},${hex(4)},${hex(2)}\n`;
    if (batch.length > 1 << 20) {
      if (!out.write(batch)) await once(out, 'drain');
      batch = '';
    }
  }
  out.end(batch);
  await once(out, 'finish');
  manifest[RANDOM_CSV] = {
    rows,
    bytes: statSync(path).size,
    sha256: await sha256(path),
    source: 'drop_files.ts: id and three random hex columns (xorshift32, fixed seed)',
    writer: 'drop_files.ts',
  };
  console.log(`${RANDOM_CSV}: ${(statSync(path).size / 2 ** 20).toFixed(1)} MiB, ${rows} rows (${((performance.now() - started) / 1000).toFixed(1)} s)`);
}
const OVERFLOW = 'drop/overflow.parquet';
if (wanted(OVERFLOW)) {
  const path = join(dataDir, OVERFLOW);
  await conn.run(
    `COPY (SELECT
      i::INTEGER * (CASE WHEN i % 2 = 0 THEN -1 ELSE 1 END) * 1000003 AS id,
      repeat('Long text value ', 1 + i % 20) || i AS long_text,
      repeat('星座データ', 1 + i % 8) AS cjk_text,
      CASE WHEN i % 3 = 0 THEN 'first line' || chr(10) || 'second line ' || i ELSE 'one line ' || i END AS multi_line,
      99999999999999999999999999999999999999::DECIMAL(38, 0) - i AS wide_decimal,
      (-9223372036854775808)::BIGINT + i AS big_min,
      18446744073709551615::UBIGINT - i::UBIGINT AS ubig_max,
      CASE i % 7
        WHEN 0 THEN 45.12345678901234 + i
        WHEN 1 THEN -1.2345678901234567e15 * (i + 1)
        WHEN 2 THEN 1.234567890123e-7 * (i + 1)
        WHEN 3 THEN 999.9999999999 + i / 1e9
        WHEN 4 THEN 1.7976931348623157e308 / (i + 1)
        -- DOUBLE first: as DECIMAL, 0.1 + 0.2 is exactly 0.3 and never rounds.
        WHEN 5 THEN -(0.1::DOUBLE + 0.2::DOUBLE) * (i + 1)
        ELSE (i + 1)::DOUBLE / 3
      END AS dbl,
      (i / 7.0)::FLOAT AS flt,
      (i * 123456789.1234567891)::DECIMAL(38, 10) AS dec
    FROM range(2000) r(i) ORDER BY i) TO '${sql(path)}' (FORMAT parquet, COMPRESSION zstd)`,
  );
  manifest[OVERFLOW] = {
    rows: 2000,
    bytes: statSync(path).size,
    sha256: await sha256(path),
    source: 'drop_files.ts: generated values too wide for their columns',
    writer: `${writer}, ZSTD`,
  };
  console.log(`${OVERFLOW}: ${statSync(path).size} bytes, 2000 rows`);
}
const GROUPINGS = 'drop/groupings.parquet';
if (wanted(GROUPINGS)) {
  const path = join(dataDir, GROUPINGS);
  const started = performance.now();
  const rows = 30_000_000;
  const levels = [1, 2, 5, 10, 20, 30];
  const keys = levels.flatMap((millions) => {
    const value = `p % ${millions * 1_000_000}`;
    const word = (salt: string) => `md5((${value})::VARCHAR || '${salt}')`;
    return [
      `${value} AS g${millions}m_int`,
      `left(${word('')}, 16) AS g${millions}m_t16`,
      `${word('')} || ${word('+')} AS g${millions}m_t64`,
    ];
  });
  await conn.run(
    `COPY (SELECT ${keys.join(', ')}, (hash(i, 'x') % 1000000000)::DOUBLE / 1000 AS x, (hash(i, 'n') % 1000000000)::BIGINT AS n ` +
      `FROM (SELECT i, (row_number() OVER (ORDER BY hash(i), i) - 1)::BIGINT AS p FROM range(${rows}) r(i)) ORDER BY i) ` +
      `TO '${sql(path)}' (FORMAT parquet, COMPRESSION zstd, ROW_GROUP_SIZE 122880)`,
  );
  // Each column's groups, one at a time (30 million wide text keys at once
  // would hold gigabytes): a text key that collided would be fewer.
  for (const millions of levels) {
    for (const width of ['int', 't16', 't64']) {
      const column = `g${millions}m_${width}`;
      const found = Number((await conn.runAndReadAll(`SELECT count(DISTINCT ${column}) FROM read_parquet('${sql(path)}')`)).getRows()[0]![0]);
      if (found !== millions * 1_000_000) throw new Error(`${GROUPINGS}: ${column} has ${found} groups, not ${millions * 1_000_000}`);
    }
  }
  const meta = (await conn.runAndReadAll(`SELECT num_rows, num_row_groups FROM parquet_file_metadata('${sql(path)}')`)).getRows()[0]!;
  manifest[GROUPINGS] = {
    rows: Number(meta[0]),
    bytes: statSync(path).size,
    sha256: await sha256(path),
    source: "drop_files.ts: a key column for each level of groups (1 to 30 million) in three widths, and x and n to summarize",
    rowGroups: Number(meta[1]),
    writer: `${writer}, ZSTD, ROW_GROUP_SIZE 122880`,
  };
  console.log(`${GROUPINGS}: ${(statSync(path).size / 2 ** 20).toFixed(1)} MiB, ${meta[0]} rows, ${meta[1]} row groups (${((performance.now() - started) / 1000).toFixed(1)} s)`);
}
/** Name → (columns, row groups) of a file whose footer is most of it. */
const FOOTERS: Record<string, [number, number]> = {
  'drop/footer-600x1000.parquet': [600, 1_000],
  'drop/footer-1000x2400.parquet': [1_000, 2_400],
};
for (const [name, [columns, groups]] of Object.entries(FOOTERS)) {
  if (!wanted(name)) continue;
  const path = join(dataDir, name);
  const started = performance.now();
  const rowsPerGroup = 2_048;
  const select = Array.from({ length: columns }, (_, k) => `${k}::INTEGER AS c${k}`).join(', ');
  // One thread, in order: each row group exactly its 2,048 rows.
  await conn.run('SET threads = 1');
  await conn.run(`COPY (SELECT ${select} FROM range(${groups * rowsPerGroup})) TO '${sql(path)}' (FORMAT parquet, ROW_GROUP_SIZE ${rowsPerGroup})`);
  await conn.run('RESET threads');
  const meta = (await conn.runAndReadAll(`SELECT num_rows, num_row_groups FROM parquet_file_metadata('${sql(path)}')`)).getRows()[0]!;
  if (Number(meta[1]) !== groups) throw new Error(`${name}: ${meta[1]} row groups, not ${groups}`);
  const bytes = statSync(path).size;
  const fd = openSync(path, 'r');
  const tail = Buffer.alloc(8);
  readSync(fd, tail, 0, 8, bytes - 8);
  closeSync(fd);
  const footer = tail.readUInt32LE(0);
  manifest[name] = {
    rows: Number(meta[0]),
    bytes,
    sha256: await sha256(path),
    source: `drop_files.ts: ${columns} INTEGER columns, each value its column's number, a footer of ${footer} bytes`,
    rowGroups: groups,
    writer: `${writer}, ROW_GROUP_SIZE ${rowsPerGroup}, one thread`,
  };
  console.log(`${name}: ${(bytes / 1e6).toFixed(1)} MB, footer ${(footer / 1e6).toFixed(1)} MB, ${meta[0]} rows, ${groups} row groups (${((performance.now() - started) / 1000).toFixed(1)} s)`);
}
conn.closeSync();
writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
