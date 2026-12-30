// How a view is written as an `.xlsx`, two ways, tried below the app: each
// value of `data/xlsx-values.ts` in a workbook of its own, its cell as the
// file's XML holds it (`xlsx-cells.ts`) against the one by hand. DuckDB's
// extension as it comes (`COPY … (FORMAT xlsx)`) and at its best (what a
// cell can't hold cast to text first), and `rust_xlsxwriter`
// (`xlsx-rust/src/writer.rs`), its rows handed over as CSV. On native
// DuckDB, in seconds. By hand; gates nothing (the notes,
// `docs/research/tycho-excel.md` at the repo root).
//
// Then `odd.xlsx`, every value in one sheet, by each way into `--dir`, to be
// opened in the real programs, and the shapes a view can have: a name twice,
// an empty name, no rows, a column of NULLs, 16,384 columns and one more,
// a sheet's rows and one more. And `estimate`: a file's size as its first
// rows' says it, beside the size written (`data/drop/`'s files).
//
// Usage: just tycho xlsx-write [--only values,shapes,estimate] [--dir <folder>] [--quiet]
// (each pass on its own, so they can run side by side)

import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { VALUES } from '../data/xlsx-values.ts';
import { cellsIn, spelled } from './xlsx-cells.ts';
import { bestSelect, csvSql, extensionSql, kinds, misfit, type Column } from './xlsx-ways.ts';
import { DuckDBInstance } from '../data/node_modules/@duckdb/node-api/lib/index.js';

const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const passes = (flag('only') ?? 'values,shapes,estimate').split(',');
const quiet = process.argv.includes('--quiet');
const dir = flag('dir') ?? mkdtempSync(join(tmpdir(), 'xlsx-write-'));
const BIN = join(import.meta.dirname, 'xlsx-rust/target/release/xlsx');
const db = await (await DuckDBInstance.create(':memory:', { extension_directory: join(dir, 'ext') })).connect();
await db.run("INSTALL excel; LOAD excel; INSTALL json; LOAD json; SET TimeZone = 'UTC'");
const rowsOf = async (sql: string) => (await db.runAndReadAll(sql)).getRows();
const first = (error: unknown) => (error instanceof Error ? error.message : String(error)).split('\n')[0]!.slice(0, 150);

type Way = 'extension' | 'at its best' | 'Rust';
const WAYS: Way[] = ['extension', 'at its best', 'Rust'];
const describe = async (rows: string) => (await rowsOf(`DESCRIBE SELECT * FROM ${rows}`)).map((row) => [String(row[0]), String(row[1])] as Column);
/** `rows` written to `out`; the writer's own counts, or the error. */
async function write(way: Way, rows: string, out: string, limit?: number): Promise<{ error?: string; said?: number[][] }> {
  const columns = await describe(rows);
  // The extension leaves what a longer file held past its own end.
  rmSync(out, { force: true });
  try {
    if (way === 'extension') await db.run(extensionSql(rows, out, '*', limit));
    else if (way === 'at its best') {
      const tests = columns.map(([name, type]) => misfit(name, type));
      const asked = await rowsOf(`SELECT ${tests.map((test) => (test ? `coalesce(bool_or(${test}), false)` : 'false')).join(', ')} FROM ${rows}`);
      await db.run(extensionSql(rows, out, bestSelect(columns, asked[0]!.map(Boolean))));
    } else {
      await db.run(csvSql(rows, columns, `${out}.csv`, limit));
      writeFileSync(`${out}.columns`, [kinds(columns), ...columns.map(([name]) => name.replaceAll('\n', '\\n'))].join('\n'));
      const answer = JSON.parse(execFileSync(BIN, ['write', `${out}.csv`, `${out}.columns`, out], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })) as { error?: string; said?: number[][] };
      if (answer.error) return { error: first(answer.error) };
      return { said: answer.said };
    }
    return {};
  } catch (error) {
    return { error: first(error) };
  }
}

/** What a cell comes to beside the one by hand. */
function verdict(cell: string, { right, else: text }: (typeof VALUES)[number]): string {
  const number = (a: string, b: string) => a.startsWith('n:') && b.startsWith('n:') && Number(a.slice(2)) === Number(b.slice(2));
  if (right !== null && (cell === right || number(cell, right))) return 'right';
  if (text === '' && cell === '') return 'empty, as NULL is';
  if (text !== undefined && cell === text) return 'as its text';
  if (cell === '') return 'EMPTY';
  if (right !== null && cell === `t:${right.slice(2)}`) return 'as text, its kind lost';
  return 'CHANGED';
}
const short = (text: string) => (text.length > 60 ? `${text.slice(0, 40)}… (${text.length})` : text).replaceAll(/[\n\r\u0007\u001b]/g, (c) => JSON.stringify(c).slice(1, -1));
const tally: Record<Way, Record<string, number>> = { extension: {}, 'at its best': {}, Rust: {} };
if (passes.includes('values')) {
  for (const [at, value] of VALUES.entries()) {
    const line: string[] = [];
    for (const way of WAYS) {
      const out = join(dir, `v${at}-${WAYS.indexOf(way)}.xlsx`);
      const { error, said } = await write(way, `(SELECT ${value.sql} AS v)`, out);
      let what: string;
      let shown = '';
      if (error) [what, shown] = ['REFUSED', error];
      else {
        try {
          const cell = spelled(cellsIn(readFileSync(out))[1]?.[0]);
          what = verdict(cell, value);
          if (what !== 'right') shown = cell || 'nothing';
        } catch (failure) {
          [what, shown] = ['UNREADABLE', first(failure)];
        }
      }
      const counted = said?.[0]?.some((count) => count > 0) ? ', counted' : '';
      tally[way][what + counted] = (tally[way][what + counted] ?? 0) + 1;
      line.push(`${way}: ${what}${counted}${shown ? ` [${short(shown)}]` : ''}`);
    }
    if (!quiet) console.log(`${short(value.sql)}${value.why ? ` (${value.why})` : ''}\n    ${line.join('\n    ')}`);
  }
  console.log('\nEach value alone:');
  for (const way of WAYS) console.log(`  ${way}: ${Object.entries(tally[way]).map(([what, count]) => `${count} ${what}`).join(', ')}`);

  // Every value in one sheet, a column each.
  const ODD = `(SELECT ${VALUES.map(({ sql }, at) => `${sql} AS "v${at}"`).join(', ')})`;
  for (const way of WAYS) {
    const out = join(dir, `odd-${way.replaceAll(' ', '-').toLowerCase()}.xlsx`);
    const { error } = await write(way, ODD, out);
    console.log(`all in one sheet, ${way}: ${error ?? `written, ${out}`}`);
  }
}

if (passes.includes('shapes')) {
  console.log('\nThe shapes:');
  const wide = (count: number) => `(SELECT ${Array.from({ length: count }, (_, at) => `${at} AS c${at}`).join(', ')})`;
  const SHAPES: [string, string][] = [
    ['no rows', '(SELECT 1 AS a, DATE \'2026-01-05\' AS b WHERE false)'],
    ['a column of NULLs', "(SELECT NULL::VARCHAR AS a FROM range(3))"],
    ['an odd name', `(SELECT 1 AS "a, ""b"" & <c>", 2 AS " ", 3 AS "=x")`],
    ['16,384 columns', wide(16_384)],
    ['16,385 columns', wide(16_385)],
    ['a sheet full of rows', '(SELECT range AS a FROM range(1048575))'],
    ['one row too many', '(SELECT range AS a FROM range(1048576))'],
  ];
  for (const [name, rows] of SHAPES) {
    for (const way of ['extension', 'Rust'] as const) {
      const out = join(dir, `shape-${SHAPES.findIndex(([known]) => known === name)}-${way}.xlsx`);
      let said: string;
      try {
        // As the way comes, with no limit of ours: what it does with one row too many.
        const { error } = await write(way, rows, out, 10_000_000);
        if (error) said = `refused: ${error}`;
        else {
          const cells = cellsIn(readFileSync(out));
          said = `${cells.length} rows with the header, ${cells[0]?.length ?? 0} columns, ${(statSync(out).size / 1024).toFixed(0)} KiB; first ${(cells[0] ?? []).slice(0, 3).map(spelled).join(' | ')}`;
        }
      } catch (error) {
        said = `UNREADABLE: ${first(error)}`;
      }
      console.log(`  ${name}, ${way}: ${said}`);
    }
  }
}

if (passes.includes('estimate')) {
  console.log("\nThe size said from a view's first rows, beside the file written:");
  const drop = (name: string) => join(import.meta.dirname, '../data/drop', name);
  const SOURCES: [string, string][] = [
    ['the sample (36 columns)', `read_parquet('${join(import.meta.dirname, '../data/gcat.parquet')}')`],
    ['asteroids (18 columns)', `read_parquet('${drop('asteroids-x3.parquet')}')`],
    ['long text (a 100 MB CSV)', `read_csv('${drop('text-100m.csv')}')`],
    ['groupings (made-up keys)', `(SELECT * FROM read_parquet('${drop('groupings.parquet')}') LIMIT 300000)`],
  ];
  await db.run('SET threads = 4');
  await Promise.all(
    SOURCES.map(async ([name, from], at) => {
      const file = /'([^']+)'/.exec(from)![1]!;
      if (!existsSync(file)) return void console.log(`  ${name}: skipped, ${file} isn't there`);
      const rows = Math.min(300_000, Number((await rowsOf(`SELECT count(*) FROM ${from}`))[0]![0]));
      const size = async (count: number) => {
        const out = join(dir, `estimate-${at}-${count}.xlsx`);
        const { error } = await write('Rust', `(SELECT * FROM ${from} LIMIT ${count})`, out);
        if (error) throw new Error(`${name}: ${error}`);
        return statSync(out).size;
      };
      const [none, whole] = [await size(0), await size(rows)];
      const said: string[] = [];
      for (const count of [1000, 10_000]) {
        const estimate = none + ((await size(count)) - none) * (rows / count);
        said.push(`from ${count} rows ${(estimate / 2 ** 20).toFixed(1)} (${((estimate / whole - 1) * 100).toFixed(0)}%)`);
      }
      const csv = statSync(join(dir, `estimate-${at}-${rows}.xlsx.csv`)).size;
      console.log(`  ${name}, ${rows} rows: ${(whole / 2 ** 20).toFixed(1)} MiB written, ${((whole / csv) * 100).toFixed(0)}% of its CSV's; ${said.join(', ')}`);
    }),
  );
}
db.closeSync();
console.log(`\nfiles in ${dir}`);
