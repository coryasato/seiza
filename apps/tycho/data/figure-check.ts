// What Tycho says a remote read fetches, against what the host served:
// every case `perf/remote-cost.ts` measured, replayed on native DuckDB
// through the crate's own figure (`crate/src/fetch.rs`, its `check`'s
// ignored tests). For each file it reads the footer by row group and
// column chunk with the crate's SQL (`print_figure_sql`); for each case it
// rebuilds what was read and hands both to `print_figures`:
//
// - `filtered` (its `range` and `rows-in` ways, every column): a filtered
//   page's rows, rebuilt from the spread's filter (`perf/spreads.ts`) over
//   the file in its own order, sliced as the pass slices them (its first
//   page, and its middle one at `floor(kept / 2 / size) * size`);
// - `features`, the steps that read whole columns, each in a page of its
//   own: a filter (its column), a whole column's selection, a grouping
//   counted, a grouping with a median and its totals, a pivot (the
//   profile's stages sample, and aren't replayed).
//
// It fails a case whose bytes served pass its figure plus 16 MiB a query
// (the bound `perf/remote.ts` holds the page to), and prints each
// one's bytes over its figure, so a figure far over what's fetched shows
// too. The measurements are the gitignored `perf/results/raw/`'s, every
// `remote-cost-*.jsonl` there unless files are named. Run it again after a
// DuckDB-Wasm bump, once `remote-cost --only filtered` and the features
// have been measured again (`.claude/rules/toolchain.md`).
//
// Run: just tycho figure-check [file.jsonl …] (needs the files it names:
// `just tycho drop-files x3.parquet x27.parquet`, the row-group variants,
// and `just tycho data` for GCAT).

import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DuckDBInstance } from '@duckdb/node-api';
import { SPREADS } from '../perf/spreads.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
const RAW = join(HERE, '../perf/results/raw');
const WINDOW = 16 * 1024 * 1024;
const FILES: Record<string, string> = {
  gcat: join(HERE, 'gcat.parquet'),
  x3: join(HERE, 'drop/asteroids-x3.parquet'),
  rg: join(HERE, 'drop/asteroids-x27-rg122880.parquet'),
  big: join(HERE, 'drop/asteroids-x27-rg1048576.parquet'),
  x27: join(HERE, 'drop/asteroids-x27.parquet'),
};
/** Each whole-column step `remote-cost.ts`' `features` pass takes, by the
 *  start of its name: the columns each of its queries reads, of the
 *  asteroid files and of GCAT. A step's measured bytes run to rest, so a
 *  grouping's totals read is among its queries, and a pivot's values read
 *  before its build (`Grouping::across_values_sql`). */
const STEPS: { what: RegExp; queries: Record<'asteroids' | 'gcat', string[][]> }[] = [
  { what: /^filter /, queries: { asteroids: [['H']], gcat: [['object_type']] } },
  { what: /^select a whole column$/, queries: { asteroids: [['H']], gcat: [['mass_kg']] } },
  { what: /^group, counts alone$/, queries: { asteroids: [['class']], gcat: [['orbit']] } },
  { what: /^group with a median/, queries: { asteroids: [['class', 'H'], ['class', 'H']], gcat: [['orbit', 'mass_kg'], ['orbit', 'mass_kg']] } },
  {
    what: /^pivot/,
    queries: {
      asteroids: [['class', 'first_obs'], ['class', 'first_obs', 'H'], ['class', 'first_obs', 'H']],
      gcat: [['country', 'orbit'], ['country', 'orbit'], ['country', 'orbit']],
    },
  },
];

const named = process.argv.slice(2).filter((arg) => arg.endsWith('.jsonl'));
const sources = named.length ? named : readdirSync(RAW).filter((f) => /^remote-cost-.*\.jsonl$/.test(f)).map((f) => join(RAW, f));
type Record_ = { file: string; net?: string; pass: string; what?: string; spread?: string; where?: string; size?: number; variant?: string; bytes: number; kept?: number };
const records: (Record_ & { from: string })[] = [];
for (const source of sources) {
  for (const line of readFileSync(source, 'utf8').split('\n')) {
    if (!line.trim()) continue;
    const record = JSON.parse(line) as Record_;
    if (record.pass === 'filtered' && (record.variant === 'range' || record.variant === 'rows-in')) records.push({ ...record, from: source });
    if (record.pass === 'features' && !record.what?.endsWith(', again') && STEPS.some((step) => step.what.test(record.what ?? ''))) records.push({ ...record, from: source });
  }
}
const wanted = [...new Set(records.map((r) => r.file))].filter((file) => {
  if (existsSync(FILES[file] ?? '')) return true;
  console.log(`SKIP  ${file}: no file at ${FILES[file]}`);
  return false;
});

const cargo = (test: string, env: Record<string, string>) =>
  execFileSync('cargo', ['test', '-q', '-p', 'tycho', test, '--', '--ignored', '--nocapture'], {
    cwd: join(HERE, '../../..'),
    env: { ...process.env, ...env },
    encoding: 'utf8',
    maxBuffer: 256 << 20,
  })
    .split('\n')
    .filter((line) => line.startsWith('{'));

const db = await DuckDBInstance.create(':memory:');
const connection = await db.connect();
const rows = async (sql: string) => (await connection.runAndReadAll(sql)).getRows().map((row) => row.map((cell) => (typeof cell === 'bigint' ? Number(cell) : cell)));
const literal = (text: string): string => `'${text.replaceAll("'", "''")}'`;

const [sqlLine] = cargo('print_figure_sql', { TYCHO_FIGURE_FILES: JSON.stringify(Object.fromEntries(wanted.map((f) => [f, FILES[f]]))) });
const layoutSql = JSON.parse(sqlLine!) as Record<string, string>;
const files: Record<string, { names: string[]; chunks: { group: number; rows: number; path: string; at: number; bytes: number }[]; size: number }> = {};
for (const file of wanted) {
  const names = (await rows(`SELECT column_name FROM (DESCRIBE SELECT * FROM read_parquet(${literal(FILES[file]!)}))`)).map((row) => String(row[0]));
  const chunks = (await rows(layoutSql[file]!)).map(([group, n, path, at, bytes]) => ({ group: Number(group), rows: Number(n), path: String(path), at: Number(at), bytes: Number(bytes) }));
  files[file] = { names, chunks, size: statSync(FILES[file]!).size };
}

type Case = { file: string; kind: 'rows' | 'range' | 'columns'; rows?: number[]; from?: number; to?: number; queries?: string[][] };
const cases: Case[] = [];
const told: { label: string; fetched: number; queries: number }[] = [];
/** Each spread's index of a file, kept in DuckDB as a table (a dense one
 *  holds tens of millions of rows): its name and its rows. */
const indexes = new Map<string, { table: string; kept: number }>();
const indexOf = async (file: string, spread: string) => {
  const key = `${file} ${spread}`;
  if (!indexes.has(key)) {
    const test = SPREADS.find((s) => s.name === spread)!.sql;
    const table = `idx${indexes.size}`;
    await connection.run(`CREATE TABLE ${table} AS SELECT file_row_number AS r FROM read_parquet(${literal(FILES[file]!)}, file_row_number = true) WHERE CASE WHEN ${test} THEN true ELSE false END ORDER BY 1`);
    const kept = Number((await rows(`SELECT count(*) FROM ${table}`))[0]![0]);
    indexes.set(key, { table, kept });
  }
  return indexes.get(key)!;
};
for (const record of records) {
  if (!wanted.includes(record.file)) continue;
  const source = record.from.split('/').pop()!.replace(/^remote-cost-|\.jsonl$/g, '');
  if (record.pass === 'filtered') {
    if (!SPREADS.some((s) => s.name === record.spread)) continue;
    const index = await indexOf(record.file, record.spread!);
    const size = record.size!;
    const from = record.where === 'first' ? 0 : Math.floor(index.kept / 2 / size) * size;
    const slice = (await rows(`SELECT r FROM ${index.table} ORDER BY r LIMIT ${size} OFFSET ${from}`)).map((row) => Number(row[0]));
    if (!slice.length) continue;
    cases.push(record.variant === 'range' ? { file: record.file, kind: 'range', from: slice[0], to: slice.at(-1)! + 1 } : { file: record.file, kind: 'rows', rows: slice });
    told.push({ label: `${source} ${record.file} ${record.spread}, ${record.where} page of ${size}, ${record.variant}`, fetched: record.bytes, queries: 1 });
  } else {
    const step = STEPS.find((s) => s.what.test(record.what!))!;
    const queries = step.queries[record.file === 'gcat' ? 'gcat' : 'asteroids'];
    cases.push({ file: record.file, kind: 'columns', queries });
    told.push({ label: `${source} ${record.file} ${record.net ?? ''} ${record.what} (${queries.map((q) => q.join(', ')).join('; ')})`, fetched: record.bytes, queries: queries.length });
  }
}

const dir = mkdtempSync(join(tmpdir(), 'tycho-figure-check-'));
const path = join(dir, 'cases.json');
writeFileSync(path, JSON.stringify({ files, cases }));
const printed = cargo('print_figures', { TYCHO_FIGURE_CASES: path }).map((line) => JSON.parse(line) as { at?: number; figure?: number; footer?: number; cases?: number });
const MB = (bytes: number) => (bytes / 1e6).toFixed(1).padStart(7);
let failed = 0;
for (const line of printed) {
  if (line.at === undefined) continue;
  const said = told[line.at]!;
  const bound = line.figure! + WINDOW * said.queries;
  const over = said.fetched > bound;
  if (over) failed++;
  console.log(`${over ? 'FAIL' : 'ok  '}  fetched ${MB(said.fetched)} MB  figure ${MB(line.figure!)} MB  ×${(said.fetched / Math.max(1, line.figure!)).toFixed(2)}  footer ${MB(line.footer!)} MB  ${said.label}`);
}
const count = printed.at(-1)?.cases;
if (count !== cases.length) {
  console.log(`FAIL  print_figures said ${String(count)} cases of ${cases.length}: it stopped partway`);
  process.exit(1);
}
console.log(`\n${cases.length - failed} of ${cases.length} cases within their figure plus 16 MiB a query (the cases' file: ${path}, left there)`);
process.exit(failed ? 1 : 0);
