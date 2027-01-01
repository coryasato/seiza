// Each build's peak in DuckDB's memory against what it keeps, the ground
// a build's admission is estimated from (`docs/DECISIONS.md`, "Scope",
// 2026-11-30: a build starts only when its peak fits). By hand, in
// Chromium, since it needs the large files (`just tycho drop-files`).
//
// Each case in a fresh page (a fresh engine): its file opened, its setup's
// commands run and settled, then its build's command, the memory an admission
// counts and the in-memory tables polled every `--every` ms (500 by
// default) until it settles. Printed for each: the rows in view, the
// counted memory before, its peak, the tables' gain once built, the peak
// over what it keeps, and the readings taken while it built (a reading
// sent during a `CREATE` in the foreground waits for one of its slices).
// With `--estimate`, each case's estimate as the app makes it is read from
// the tasks' `estimate` (the largest its own task carried, never the
// totals task's, which a grouping queues after itself and whose readings
// aren't the build's: a pivot's grows
// from the grouping's reserve to its cells' once its values are read) and
// printed beside its peak, and a peak over its
// estimate fails (but a case known to spill past it, marked `spills`), and
// so does a case refused at its admission (its peak
// is nothing: a sort's or a filter's said in the notice, a grouping's,
// `duplicates`', or "Show all rows"' on its view, read in the log). A view
// that failed otherwise fails its case, with or without `--estimate`.
//
// A `totals` case measures the totals' read from the rows (a task of its
// own, queued as its view's rows land or a filter in it settles): its peak
// over the last reading before that task ran, the readings taken while it
// ran alone, and its estimate the totals task's. DuckDB's count misses an
// ungrouped median's and distinct count's state, so its SQL (the last the
// app sent, logged by an init script) is sent again alone in a fresh page
// with the file open, and the growth of DuckDB's worker's wasm heap over
// it is printed as `heap` (the heap never shrinks, so growth is a floor:
// memory freed before may be reused). Not where its SQL reads a stored
// table (a filter in the view's semi join), whose keys DuckDB counts.
//
// A grouping's `heap` is printed and not judged: the growth of the same
// heap under its own readings, beside DuckDB's count.
//
// A sort's `heap` is read as an export's is (below), and judged with
// DuckDB's count, the larger of the two: its count misses part of what
// reading long texts and lists holds.
//
// An `export-` case measures an export's `COPY` (its task, `Build::Export`),
// saved by the download: the save dialog is taken away by an init script.
// Its page is on a profile on disk, since a context's own storage is kept
// in memory and holds no large file; the profiles are listed at the end
// and never deleted. Its `heap` is the growth of DuckDB's worker's heap
// over the export, held against the estimate of a JSONL, a Parquet, and an
// XLSX file, whose lines, row groups, and batches DuckDB's own count misses; a CSV's is what
// reading its rows grew it by, printed. What is judged is what the growth
// shows the export `needed` (`heapNeeded`): less what DuckDB keeps of the
// file it reads (`EXTERNAL_FILE_CACHE`, evicted at its limit), most of it
// over ×27's 1 GB, and less a step's room nothing asked for, since the heap
// grows by a fifth at a time. An XLSX file's prints the tab's whole memory
// too (macOS): its batches on their way, and what writes them, are in no
// count of DuckDB's. One that isn't saved fails its case.
//
// Usage: node apps/tycho/perf/peaks.ts [url] [--only cases] [--every ms] [--estimate]

import { existsSync, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { chromium, type Browser, type Page, type Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { HELD_SQL } from './duckdb-side.ts';
import { tabFootprint } from './limits-side.ts';
import { panel } from './panels.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const only = process.argv.includes('--only') ? process.argv[process.argv.indexOf('--only') + 1]!.split(',') : null;
const every = process.argv.includes('--every') ? Number(process.argv[process.argv.indexOf('--every') + 1]) : 500;
const estimate = process.argv.includes('--estimate');
const DROP = join(import.meta.dirname, '../data/drop');
const TIMEOUT = 120_000;
const LONG = 600_000;
const MOD = 'ControlOrMeta';
const MIB = 1 << 20;
const COUNTED = `coalesce((${HELD_SQL}), 0)`;
// The words every refusal at a build's admission holds.
const WHILE_IT_BUILDS = (() => {
  const source = readFileSync(join(import.meta.dirname, '../crate/src/peak.rs'), 'utf8');
  const words = source.match(/pub const WHILE_IT_BUILDS: &str = "([^"]+)";/)?.[1];
  if (!words) throw new Error("couldn't read WHILE_IT_BUILDS from the crate's peak.rs");
  return words;
})();
const TABLES = "coalesce((SELECT sum(memory_usage_bytes) FROM duckdb_memory() WHERE tag = 'IN_MEMORY_TABLE'), 0)";

// What DuckDB keeps of a file it reads, and evicts itself: in the heap, and
// no build's (an admission counts none of it).
const CACHE = "coalesce((SELECT sum(memory_usage_bytes) FROM duckdb_memory() WHERE tag = 'EXTERNAL_FILE_CACHE'), 0)";

type CheckGlobal = {
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array> };
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: { views: { id: number; current: boolean; error?: boolean }[]; tasks: { kind: string; running: boolean; estimate?: number | null }[] };
  __totalsSql?: string;
  /** Background reads started while an export's `COPY` was out. */
  __besideCopy?: number;
  __tychoWorkbench?: { status?: string | null; ingest?: string | null; rows?: number | null };
};

interface Case {
  name: string;
  file: string;
  /** Run and settled before the build. */
  setup: string[];
  build: string;
  /** Refused at its admission (its estimate past what's free), so not
   *  measured: with `--estimate`, a pass only if refused. */
  refused?: true;
  /** Measures the totals' task its build queues, not the build. */
  totals?: true;
  /** Asked as its setup's rows land, not once they've rested: Share's
   *  estimates of them are still being read, one after another, and each
   *  reading at its admission meets one of them ([`meetReads`]). */
  soon?: true;
  /** The peak's line lowered to this many MiB (`?peak_line_mib=`). */
  line?: number;
  /** Known to pass its estimate, what doesn't fit spilled
   *  (`docs/DECISIONS.md`, "Scope", 2026-12-29): with `--estimate`, a pass
   *  if it finishes with nothing said. */
  spills?: true;
  /** Polled this often at the least (ms): its task is a short one. */
  every?: number;
}
const CASES: Case[] = [
  { name: 'sort-x3', file: 'asteroids-x3.parquet', setup: [], build: 'sort H' },
  { name: 'sort-x3-text', file: 'asteroids-x3.parquet', setup: [], build: 'sort full_name' },
  { name: 'sort-x3-filtered', file: 'asteroids-x3.parquet', setup: ['filter class = MBA'], build: 'sort H' },
  { name: 'sort-x3-narrow', file: 'asteroids-x3.parquet', setup: ['filter H > 18'], build: 'sort H' },
  // A view with a condition: "Show all rows"' rows are read through its
  // grouping's `EXISTS`, which the copy and the index evaluate again.
  { name: 'sort-x3-pdes', file: 'asteroids-x3.parquet', setup: [], build: 'sort pdes' },
  { name: 'sort-x3-rows-all', file: 'asteroids-x3.parquet', setup: ['duplicates class', 'rows all'], build: 'sort pdes' },
  // Lists and texts that compress to almost nothing, whose width is measured
  // at the sort's turn (`export/width.rs`): every row, a filter's, and
  // through a condition; floats that don't compress; and a JSON Lines
  // file's, whose lists are text.
  { name: 'sort-compresses', file: 'compresses.parquet', setup: [], build: 'sort id desc' },
  { name: 'sort-compresses-filtered', file: 'compresses.parquet', setup: ['filter id < 20000'], build: 'sort id desc' },
  { name: 'sort-compresses-rows-all', file: 'compresses.parquet', setup: ['duplicates class', 'rows all'], build: 'sort id desc' },
  // Rows wide in their last quarter alone, sorted; and the narrow ones of
  // them, through a condition that reads the wide ones too and holds none.
  { name: 'sort-widens', file: 'widens.jsonl', setup: [], build: 'sort id desc' },
  { name: 'sort-widens-rows-all', file: 'widens.jsonl', setup: ['duplicates class', 'rows all', 'filter id < 45000'], build: 'sort id desc' },
  { name: 'sort-embeddings-random', file: 'embeddings-random.parquet', setup: [], build: 'sort id desc' },
  { name: 'sort-nested-wide', file: 'nested-wide.parquet', setup: [], build: 'sort id desc' },
  { name: 'sort-embeddings-lines', file: 'embeddings.jsonl', setup: [], build: 'sort id desc' },
  { name: 'sort-nested-wide-lines', file: 'nested-wide.jsonl', setup: [], build: 'sort id desc' },
  { name: 'index-x3', file: 'asteroids-x3.parquet', setup: [], build: 'filter H > 15' },
  { name: 'index-x3-text', file: 'asteroids-x3.parquet', setup: [], build: 'filter class = MBA' },
  { name: 'index-x3-rows-all',file: 'asteroids-x3.parquet', setup: ['duplicates class', 'rows all'], build: 'filter H > 15' },
  { name: 'sort-x3-rows-narrow', file: 'asteroids-x3.parquet', setup: ['duplicates class', 'rows all', 'filter H > 18'], build: 'sort H' },
  // Its grouping over 1.57 M groups (every pdes three times on ×3).
  { name: 'sort-x3-rows-many',file: 'asteroids-x3.parquet', setup: ['duplicates pdes', 'rows all'], build: 'sort H' },
  // The same beside Share's estimates, read one after another for 9 s and
  // holding up to 100 MiB, which give way to it (`Workbench::admit`). The
  // line leaves some 15 MiB past the sort, less than any of them holds.
  { name: 'sort-x3-rows-many-soon', file: 'asteroids-x3.parquet', setup: ['duplicates pdes', 'rows all'], build: 'sort H', soon: true, line: 2192 },
  { name: 'index-x3-rows-many', file: 'asteroids-x3.parquet', setup: ['duplicates pdes', 'rows all'], build: 'filter H > 15' },
  { name: 'rows-all-x3', file: 'asteroids-x3.parquet', setup: ['duplicates class'], build: 'rows all' },
  { name: 'rows-all-x3-many', file: 'asteroids-x3.parquet', setup: ['duplicates pdes'], build: 'rows all' },
  // A grouping on the smaller file: its groups, not its rows, drive it
  // where they're many (1.57 M, every pdes three times).
  { name: 'group-x3-few', file: 'asteroids-x3.parquet', setup: [], build: 'group class count median(H)' },
  { name: 'group-x3-many', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes count avg(H)' },
  // A sum of floats keeps two states a group (`group.rs`, `float_sum`).
  { name: 'group-x3-sum', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes sum(H)' },
  { name: 'group-x3-sums', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes sum(H) sum(a) sum(e) sum(i) sum(q)' },
  { name: 'group-x3-median', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes count median(H)' },
  // A median and a distinct count, one and three, over few groups and many,
  // here and on ×27 and the CSV below: what follows the rows, not the groups.
  { name: 'group-x3-medians', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes median(H) median(a) median(e)' },
  { name: 'group-x3-distinct', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes distinct(H)' },
  { name: 'group-x3-distinct-few', file: 'asteroids-x3.parquet', setup: [], build: 'group class count distinct(pdes)' },
  // A pivot: its peak follows its row keys by its columns (`peak.rs`,
  // `PIVOT_CELL`), its values read before the build, then admitted by its
  // cells. Few row keys, and 1.57 M by a spread of few values and by one
  // over the cap (24 years, NULL's, "Other").
  { name: 'pivot-x3-few', file: 'asteroids-x3.parquet', setup: [], build: 'group class across first_obs by year median(H)' },
  { name: 'pivot-x3-avgs', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes across class avg(H)' },
  { name: 'pivot-x3-sum', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes across class sum(H)' },
  { name: 'pivot-x3-many', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes across class' },
  { name: 'pivot-x3-capped', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes across first_obs by year' },
  { name: 'duplicates-x3-few', file: 'asteroids-x3.parquet', setup: [], build: 'duplicates class' },
  { name: 'duplicates-x3-many', file: 'asteroids-x3.parquet', setup: [], build: 'duplicates pdes' },
  { name: 'duplicates-x3-wide', file: 'asteroids-x3.parquet', setup: [], build: 'duplicates full_name, pdes, class, H, a, e' },
  { name: 'sort-csv', file: 'asteroids-x6.csv', setup: ['filter H > 18'], build: 'sort H' },
  { name: 'sort-csv-wide', file: 'asteroids-x6.csv', setup: ['filter class = MBA'], build: 'sort H', refused: true },
  { name: 'index-x27', file: 'asteroids-x27.parquet', setup: [], build: 'filter H > 15' },
  { name: 'index-x27-text', file: 'asteroids-x27.parquet', setup: [], build: 'filter class = MBA' },
  { name: 'group-x27-few', file: 'asteroids-x27.parquet', setup: [], build: 'group class count median(H)' },
  { name: 'group-x27-many', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes count avg(H)' },
  { name: 'group-x27-median', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes count median(H)' },
  { name: 'group-x27-medians', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes median(H) median(a) median(e)' },
  { name: 'group-x27-medians-few', file: 'asteroids-x27.parquet', setup: [], build: 'group class median(H) median(a) median(e)' },
  { name: 'group-x27-distinct', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes distinct(H)' },
  { name: 'group-x27-distinct-few', file: 'asteroids-x27.parquet', setup: [], build: 'group class count distinct(pdes)' },
  { name: 'pivot-x27-few', file: 'asteroids-x27.parquet', setup: [], build: 'group class across first_obs by year median(H)' },
  { name: 'group-csv-median', file: 'asteroids-x6.csv', setup: [], build: 'group class count median(H)' },
  { name: 'pivot-x27-capped', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes across first_obs by year' },
  { name: 'pivot-csv-many', file: 'asteroids-x6.csv', setup: [], build: 'group pdes across class' },
  { name: 'duplicates-x27-few', file: 'asteroids-x27.parquet', setup: [], build: 'duplicates class' },
  { name: 'duplicates-x27-many', file: 'asteroids-x27.parquet', setup: [], build: 'duplicates pdes' },
  { name: 'duplicates-x27-wide', file: 'asteroids-x27.parquet', setup: [], build: 'duplicates full_name, pdes, class, H, a, e' },
  { name: 'rows-all-x27', file: 'asteroids-x27.parquet', setup: ['group class count'], build: 'rows all' },
  { name: 'rows-all-x27-many', file: 'asteroids-x27.parquet', setup: ['duplicates pdes'], build: 'rows all' },
  // The totals read from the rows (`peak.rs`, `Build::Totals`): a median's
  // and a distinct count's state over every row, few groups and many, a
  // pivot's (its spread, no row keys), and under a filter in the view, the
  // semi join to the kept keys.
  { name: 'totals-x3-median', file: 'asteroids-x3.parquet', setup: [], build: 'group class count median(H)', totals: true },
  { name: 'totals-x3-distinct', file: 'asteroids-x3.parquet', setup: [], build: 'group class count distinct(pdes)', totals: true },
  { name: 'totals-x27-median', file: 'asteroids-x27.parquet', setup: [], build: 'group class count median(H)', totals: true },
  { name: 'totals-x27-medians', file: 'asteroids-x27.parquet', setup: [], build: 'group class median(H) median(a) median(e)', totals: true, refused: true },
  { name: 'totals-x27-distinct', file: 'asteroids-x27.parquet', setup: [], build: 'group class count distinct(pdes)', totals: true },
  { name: 'totals-x27-many', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes count median(H)', totals: true },
  { name: 'totals-x27-pivot', file: 'asteroids-x27.parquet', setup: [], build: 'group class across first_obs by year median(H)', totals: true },
  { name: 'totals-x27-semi', file: 'asteroids-x27.parquet', setup: ['group pdes count median(H)'], build: 'filter median(H) < 15', totals: true },
  { name: 'totals-x27-semi-half', file: 'asteroids-x27.parquet', setup: ['group pdes count median(H)'], build: 'filter median(H) < 17', totals: true },
  // A distinct count over many distinct values: `groupings.parquet`'s
  // 30 M rows (`just tycho drop-files groupings`), 10 M and 30 M of them,
  // as integers and as 64-character text.
  { name: 'totals-g-distinct-10m', file: 'groupings.parquet', setup: [], build: 'group g1m_int count distinct(g10m_int)', totals: true },
  { name: 'totals-g-distinct-30m', file: 'groupings.parquet', setup: [], build: 'group g1m_int count distinct(g30m_int)', totals: true },
  { name: 'totals-g-distinct-30m-text', file: 'groupings.parquet', setup: [], build: 'group g1m_int count distinct(g30m_t64)', totals: true, spills: true },
  { name: 'totals-csv-median', file: 'asteroids-x6.csv', setup: [], build: 'group class count median(H)', totals: true, every: 100 },
  { name: 'totals-csv-distinct', file: 'asteroids-x6.csv', setup: [], build: 'group class count distinct(pdes)', totals: true },
  // An export (`peak.rs`, `Build::Export`): the `COPY` of the view's rows,
  // a Parquet writer's row groups by the width of the columns it writes,
  // over the file's rows, a filter's, a sort's copy, a grouping's table,
  // "Show all rows"' condition, and a CSV's chunk tables. Saved by the
  // download (the save dialog taken away), which the context accepts.
  { name: 'export-x3-csv', file: 'asteroids-x3.parquet', setup: [], build: 'export csv' },
  { name: 'export-x3-parquet', file: 'asteroids-x3.parquet', setup: [], build: 'export parquet' },
  { name: 'export-x3-jsonl', file: 'asteroids-x3.parquet', setup: [], build: 'export jsonl' },
  // Lists of 1,536 numbers, and texts, whose lines DuckDB's own count
  // misses.
  { name: 'export-embeddings-jsonl', file: 'embeddings.parquet', setup: [], build: 'export jsonl' },
  { name: 'export-embeddings-random-jsonl', file: 'embeddings-random.parquet', setup: [], build: 'export jsonl' },
  { name: 'export-nested-wide-jsonl', file: 'nested-wide.parquet', setup: [], build: 'export jsonl' },
  // The same as Parquet, whose writer holds a row group's lists, which
  // DuckDB's own count misses most of: from a Parquet file's rows, and from
  // the JSON text a JSON Lines file's lists are.
  { name: 'export-embeddings-parquet', file: 'embeddings.parquet', setup: [], build: 'export parquet' },
  { name: 'export-embeddings-random-parquet', file: 'embeddings-random.parquet', setup: [], build: 'export parquet' },
  { name: 'export-embeddings-filtered', file: 'embeddings-random.parquet', setup: ['filter id < 5000'], build: 'export parquet' },
  { name: 'export-embeddings-sorted', file: 'embeddings-random.parquet', setup: ['sort id desc'], build: 'export parquet' },
  { name: 'export-nested-wide-parquet', file: 'nested-wide.parquet', setup: [], build: 'export parquet' },
  { name: 'export-embeddings-lines-parquet', file: 'embeddings.jsonl', setup: [], build: 'export parquet' },
  { name: 'export-nested-wide-lines-parquet', file: 'nested-wide.jsonl', setup: [], build: 'export parquet' },
  { name: 'export-x3-filtered', file: 'asteroids-x3.parquet', setup: ['filter class = MBA'], build: 'export parquet' },
  { name: 'export-x3-sorted', file: 'asteroids-x3.parquet', setup: ['sort H'], build: 'export parquet' },
  { name: 'export-x3-rows-all', file: 'asteroids-x3.parquet', setup: ['duplicates class', 'rows all'], build: 'export parquet' },
  // The condition holds its groups, past a CSV's own estimate.
  { name: 'export-compresses-rows-all', file: 'compresses.parquet', setup: ['duplicates class', 'rows all'], build: 'export csv' },
  // Sorted, the copy is read, and no condition.
  { name: 'export-compresses-rows-all-sorted', file: 'compresses.parquet', setup: ['duplicates class', 'rows all', 'sort id desc'], build: 'export csv' },
  // Lines wider past the first rows, which its size is told from.
  { name: 'export-widens-jsonl', file: 'widens.jsonl', setup: [], build: 'export jsonl' },
  // As XLSX, no `COPY`: a streamed query whose batches leave DuckDB's heap as
  // they're made (`web/src/engine/stream.ts`). Short rows by the most of a
  // sheet, a sort's copy, and texts and lists as wide as a cell takes, from a
  // Parquet file, a JSON Lines file's tables, and a workbook's.
  { name: 'export-x3-xlsx', file: 'asteroids-x3.parquet', setup: ['filter class = OMB'], build: 'export xlsx' },
  { name: 'export-full-xlsx', file: 'full-50.xlsx', setup: [], build: 'export xlsx' },
  { name: 'export-full-sorted-xlsx', file: 'full-10.xlsx', setup: ['sort order_id desc'], build: 'export xlsx' },
  { name: 'export-embeddings-xlsx', file: 'embeddings.parquet', setup: [], build: 'export xlsx' },
  { name: 'export-embeddings-random-xlsx', file: 'embeddings-random.parquet', setup: [], build: 'export xlsx' },
  { name: 'export-embeddings-text-xlsx', file: 'embeddings-text.parquet', setup: [], build: 'export xlsx' },
  { name: 'export-nested-wide-xlsx', file: 'nested-wide.parquet', setup: [], build: 'export xlsx' },
  { name: 'export-embeddings-lines-xlsx', file: 'embeddings-1g.jsonl', setup: [], build: 'export xlsx' },
  { name: 'export-compresses-rows-all-xlsx', file: 'compresses.parquet', setup: ['duplicates class', 'rows all'], build: 'export xlsx' },
  // A Parquet file's pages held unzipped as long as its query is open,
  // whatever its filter leaves of their rows: 200 columns of them.
  { name: 'export-columns-xlsx', file: 'columns.parquet', setup: ['filter id < 2000'], build: 'export xlsx' },
  { name: 'export-nested-long-xlsx', file: 'nested-long.parquet', setup: [], build: 'export xlsx' },
  // Beside Share's estimates, which give way to it and stay off until it
  // ends: its write runs in their lane, so nothing else holds them back.
  { name: 'export-x3-rows-many-soon', file: 'asteroids-x3.parquet', setup: ['duplicates pdes', 'rows all'], build: 'export parquet', soon: true, line: 277 },
  { name: 'export-x3-grouped', file: 'asteroids-x3.parquet', setup: ['group pdes count avg(H)'], build: 'export parquet' },
  { name: 'export-x27-csv', file: 'asteroids-x27.parquet', setup: [], build: 'export csv' },
  { name: 'export-x27-parquet', file: 'asteroids-x27.parquet', setup: [], build: 'export parquet' },
  { name: 'export-csv-parquet', file: 'asteroids-x6.csv', setup: [], build: 'export parquet' },
];

let nextId = 700_000;
async function both(page: Page): Promise<{ counted: number; tables: number; cache: number }> {
  const message = await page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [`SELECT error('tycho-read:' || (${COUNTED})::VARCHAR || ' ' || (${TABLES})::VARCHAR || ' ' || (${CACHE})::VARCHAR || ':')`, nextId++] as const,
  );
  const match = message?.match(/tycho-read:(-?\d+) (-?\d+) (-?\d+):/);
  if (!match) throw new Error(`couldn't read the memory: ${message}`);
  return { counted: Number(match[1]) / MIB, tables: Number(match[2]) / MIB, cache: Number(match[3]) / MIB };
}
async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar detached, or the command's answer shown)
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}
const busy = () => {
  const g = globalThis as CheckGlobal;
  // A view that failed reads nothing more, though its count may still say
  // "Reading groups…" for good (PLAN.md).
  if (g.__tychoViews!.views.find((view) => view.current)?.error) return false;
  const count = document.querySelector('[data-count]')?.textContent ?? '';
  return g.__tychoViews!.tasks.length > 0 || /Counting|Filtering|Reading/.test(count) || /Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
};
async function idle(page: Page, soon = false): Promise<void> {
  // wait: to convert (the asked work under way: its task listed)
  await page.waitForTimeout(500);
  await page.waitForFunction(new Function(`return !(${busy.toString()})()`) as () => boolean, null, { timeout: LONG, polling: 100 }).catch(async (error: unknown) => {
    // What still looks busy, so a wait that never ends says why.
    const state = await page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      return JSON.stringify({ tasks: g.__tychoViews!.tasks, count: document.querySelector('[data-count]')?.textContent, status: g.__tychoWorkbench?.status });
    });
    throw new Error(`${error instanceof Error ? error.message.split('\n')[0] : String(error)}; still busy: ${state.slice(0, 400)}`);
  });
  if (soon) return;
  // wait: to convert (what is read next: the table drawn at rest)
  await page.waitForTimeout(1500);
}
const f = (n: number) => n.toFixed(0).padStart(6);

/** Keeps the last totals' SQL the app sends (a read with no `CREATE`, its
 *  columns `t0`, …: `group.rs`, `Grouping::totals_sql`; not the stored or
 *  folded reads, whose `total_of` it lacks) in `__totalsSql`. */
function logTotalsSql(): void {
  type Bridge = { query(sql: string, id: number, options?: unknown): Promise<Uint8Array> };
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        if (!/^\s*CREATE/i.test(args[0]) && /\bAS t0\b/.test(args[0]) && !/\bAS total_of\b/.test(args[0])) (globalThis as CheckGlobal).__totalsSql = args[0];
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}

/** Holds each of the app's readings of DuckDB's memory back until the
 *  background read under way, if any, has been out for 200 ms and holds its
 *  buffers: a reading that fell between two of them would admit by luck.
 *  And counts the background reads that start beside a `COPY`. */
function meetReads(): void {
  type Bridge = { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array> };
  let bridge: Bridge | undefined;
  let copies = 0;
  const out = new Set<{ since: number }>();
  // wait: poll
  const rest = (ms: number) => new Promise((done) => setTimeout(done, ms));
  const met = async () => {
    // None out twice, 50 ms apart: no chain of reads is under way.
    for (let none = 0; none < 2; ) {
      if ([...out].some(({ since }) => performance.now() - since >= 200)) return;
      none = out.size ? 0 : none + 1;
      await rest(50);
    }
  };
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = async (...args) => {
        if (/^SELECT coalesce\(sum\(memory_usage_bytes\)/.test(args[0])) await met();
        const read = { since: performance.now() };
        const copy = /^COPY/.test(args[0]);
        const g = globalThis as CheckGlobal;
        if (args[2]?.background && !copy && copies) g.__besideCopy = (g.__besideCopy ?? 0) + 1;
        if (copy) copies++;
        if (args[2]?.background) out.add(read);
        try {
          return await query.apply(given, args);
        } finally {
          out.delete(read);
          if (copy) copies--;
        }
      };
      bridge = given;
    },
  });
}

type WorkerGlobal = { DUCKDB_RUNTIME?: Record<string, unknown>; __peaksModule?: { HEAPU8: Uint8Array } };
/** DuckDB's worker: the one with DuckDB-Wasm's runtime. */
async function duckdbWorker(page: Page): Promise<Worker> {
  for (const worker of page.workers()) {
    if (await worker.evaluate(() => typeof (globalThis as WorkerGlobal).DUCKDB_RUNTIME === 'object').catch(() => false)) return worker;
  }
  throw new Error("DuckDB's worker wasn't found");
}
/** DuckDB's worker, its module caught from the runtime's `readFile` (each
 *  read of the file, the open's included), for [`heapBytes`]. */
async function catchModule(page: Page): Promise<Worker> {
  const worker = await duckdbWorker(page);
  await worker.evaluate(() => {
    const g = globalThis as WorkerGlobal;
    const runtime = g.DUCKDB_RUNTIME as { readFile: (mod: { HEAPU8: Uint8Array }, ...rest: unknown[]) => unknown };
    const read = runtime.readFile;
    runtime.readFile = function (mod, ...rest) {
      g.__peaksModule ??= mod;
      return read.call(this, mod, ...rest);
    };
  });
  return worker;
}
/** What an export needed of DuckDB's worker's heap past `before`, in MiB,
 *  from readings of the heap (bytes) and the file's cache (MiB). The heap
 *  grows by a fifth where less is asked for, so such a step says only that
 *  the size before it was passed; a larger one is what was asked for. The
 *  cache at each step is taken off: DuckDB evicts it itself. */
function heapNeeded(before: number, readings: { heap: number | null; cache: number }[], cacheBefore: number): number {
  let last = before;
  let needed = 0;
  for (const { heap, cache } of readings) {
    if (heap == null || heap <= last) continue;
    const passed = heap <= last * 1.2 + MIB ? last : heap;
    needed = Math.max(needed, (passed - before) / MIB - Math.max(0, cache - cacheBefore));
    last = heap;
  }
  return needed;
}
const heapBytes = (worker: Worker) => worker.evaluate(() => (globalThis as WorkerGlobal).__peaksModule?.HEAPU8.buffer.byteLength ?? null);

/** How far DuckDB's worker's wasm heap grows, in MiB, over `sql` sent
 *  alone in a fresh page with `path` open. */
async function heapGrowth(browser: Browser, path: string, sql: string): Promise<number> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  try {
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
    const worker = await catchModule(page);
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(path);
    await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(path), { timeout: TIMEOUT });
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG, polling: 500 });
    await idle(page);
    const start = await heapBytes(worker);
    if (start == null) throw new Error("DuckDB's module wasn't caught from a read");
    const error = await page.evaluate(
      ([sql, id]) =>
        (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
          () => null,
          (error: unknown) => (error instanceof Error ? error.message : String(error)),
        ),
      [sql, nextId++] as const,
    );
    if (error) throw new Error(`its totals' SQL failed alone: ${error.slice(0, 160)}`);
    return ((await heapBytes(worker))! - start) / MIB;
  } finally {
    await context.close();
  }
}

async function run(browser: Browser, test: Case): Promise<string | null> {
  const path = join(DROP, test.file);
  if (!existsSync(path)) {
    console.log(`${test.name.padEnd(20)} skip: ${test.file} isn't built (just tycho drop-files ${test.file.replace('asteroids-', '')})`);
    return null;
  }
  const exports = test.name.startsWith('export-');
  const options = { viewport: { width: 1440, height: 900 }, acceptDownloads: true };
  let profile = '';
  if (exports) profiles.push((profile = mkdtempSync(join(tmpdir(), `tycho-peaks-${test.name}-`))));
  const context = exports ? await chromium.launchPersistentContext(profile, options) : await browser.newContext(options);
  if (test.totals) await context.addInitScript(logTotalsSql);
  if (test.soon) await context.addInitScript(meetReads);
  // An export saves by the download, with no dialog to press.
  await context.addInitScript(() => {
    delete (globalThis as { showSaveFilePicker?: unknown }).showSaveFilePicker;
  });
  const page = context.pages()[0] ?? (await context.newPage());
  const errors: string[] = [];
  page.on('console', (message) => message.type() === 'error' && errors.push(message.text()));
  try {
    const at = new URL(url);
    if (test.line) at.searchParams.set('peak_line_mib', String(test.line));
    await page.goto(at.href);
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
    const groups = /^(group|duplicates) /.test(test.build) && !test.totals;
    const worker = exports || groups || test.build.startsWith('sort') ? await catchModule(page) : null;
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(path);
    await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(path), { timeout: TIMEOUT });
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG, polling: 500 });
    await idle(page);
    for (const [at, line] of test.setup.entries()) {
      await command(page, line);
      await idle(page, test.soon && at === test.setup.length - 1);
      if (await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.find((view) => view.current)?.error ?? false)) {
        throw new Error(`its setup's "${line}" failed, so its build isn't measured`);
      }
    }
    const rows = await page.evaluate(() => document.querySelector('[data-count]')?.textContent ?? '');
    // A setup step's notice dismissed, so the one read after is the build's.
    if (await page.$('[data-notice] [aria-label=Dismiss]')) await page.click('[data-notice] [aria-label=Dismiss]');
    const before = await both(page);
    const heapBefore = worker ? await heapBytes(worker) : null;
    const readings: { heap: number | null; at: number; counted: number; tables: number; cache: number; totals: 'all' | 'part' | 'none' }[] = [];
    const totalsRunning = () =>
      page.evaluate(() => (globalThis as CheckGlobal).__tychoViews?.tasks.some((task) => task.kind === 'totals' && task.running) ?? false);
    /** Whether the totals task ran over all of a reading, a part, or none. */
    const totalsOver = (first: boolean, last: boolean) => (first && last ? 'all' : first || last ? 'part' : 'none');
    let polling = true;
    // What a workbook's rows take outside DuckDB: its batches on their way,
    // and what writes them.
    const footprint = test.build === 'export xlsx' && context.browser() ? tabFootprint(context.browser()!) : null;
    const tabBefore = (await footprint?.()) ?? null;
    let tab = tabBefore;
    const weigher = (async () => {
      while (footprint && polling) {
        tab = Math.max(tab ?? 0, (await footprint()) ?? 0);
        // wait: poll
        await new Promise((done) => setTimeout(done, 100));
      }
    })();
    const start = Date.now();
    const poller = (async () => {
      while (polling) {
        const sent = Date.now();
        const first = await totalsRunning().catch(() => false);
        const reading = await both(page).catch(() => null);
        if (reading) readings.push({ heap: worker ? await heapBytes(worker).catch(() => null) : null, at: (Date.now() - start) / 1000, ...reading, totals: totalsOver(first, await totalsRunning().catch(() => false)) });
        const wait = Math.min(every, test.every ?? every) - (Date.now() - sent);
        // wait: poll
        if (wait > 0) await new Promise((done) => setTimeout(done, wait));
      }
    })();
    let estimated: number | null = null;
    // The largest estimate its task carries while it runs: a pivot's is
    // the grouping's reserve while its values are read, then its cells'.
    if (estimate) {
      await page.evaluate((totals) => {
        const g = globalThis as CheckGlobal & { __peaksEstimate?: number | null; __peaksTimer?: number };
        g.__peaksEstimate = null;
        g.__peaksTimer = setInterval(() => {
          for (const task of g.__tychoViews?.tasks ?? []) {
            if ((task.kind === 'totals') !== totals) continue;
            if (task.estimate != null) g.__peaksEstimate = Math.max(g.__peaksEstimate ?? 0, task.estimate);
          }
        }, 20) as unknown as number;
      }, !!test.totals);
    }
    await command(page, test.build);
    if (estimate) {
      await page
        .waitForFunction(() => (globalThis as { __peaksEstimate?: number | null }).__peaksEstimate != null, null, { timeout: 10_000, polling: 50 })
        .catch(() => null);
    }
    await idle(page);
    if (estimate) {
      estimated = await page.evaluate(() => {
        const g = globalThis as { __peaksEstimate?: number | null; __peaksTimer?: number };
        clearInterval(g.__peaksTimer);
        return g.__peaksEstimate ?? null;
      });
    }
    const took = (Date.now() - start) / 1000;
    polling = false;
    await poller;
    await weigher;
    const after = await both(page);
    // A totals case: its task's readings alone, over the last before it.
    let base = before;
    // A build's: those the totals task it queues had no part in, which has
    // an estimate and cases of its own.
    let measured = readings.filter((reading) => reading.totals === 'none');
    let heap: number | null = null;
    let needed: number | null = null;
    if (worker) {
      const now = await heapBytes(worker);
      if (heapBefore == null || now == null) throw new Error("DuckDB's module wasn't caught from a read");
      // A grouping's is what grew under its own readings, before its totals.
      heap = ((groups ? Math.max(heapBefore, ...measured.map((reading) => reading.heap ?? 0)) : now) - heapBefore) / MIB;
      if (!groups) needed = heapNeeded(heapBefore, [...readings, { heap: now, cache: after.cache }], before.cache);
    }
    if (test.totals) {
      const first = readings.findIndex((reading) => reading.totals === 'all');
      // One refused at its turn runs nothing to read.
      if (first < 0 && !test.refused) throw new Error('no reading landed while its totals task ran (lower --every?)');
      base = first > 0 ? readings[first - 1]! : before;
      measured = readings.filter((reading) => reading.totals === 'all');
      const sql = test.refused ? null : await page.evaluate(() => (globalThis as CheckGlobal).__totalsSql ?? null);
      if (!sql && !test.refused) throw new Error("its totals' SQL wasn't sent");
      // A CSV's tables are its chunks, cut anew in each page: its SQL
      // names tables another page doesn't have.
      if (sql && !sql.includes('tycho_view.') && !sql.includes('tycho_csv.')) heap = await heapGrowth(browser, path, sql);
    }
    // An export's heap is judged where its writer is what grew it.
    const judged = groups || test.build === 'export csv' ? null : (needed ?? heap);
    const peak = Math.max(base.counted, ...measured.map((reading) => reading.counted));
    const peakTables = Math.max(base.tables, ...measured.map((reading) => reading.tables));
    const kept = test.totals ? 0 : after.tables - before.tables;
    const over = peak - base.counted;
    let notice = await page.evaluate(() => document.querySelector('[data-notice-text]')?.textContent ?? '');
    // A grouping's, `duplicates`', or "Show all rows"' refusal is said on
    // its view (its `error`, its words in the log's entry), not the notice.
    if (await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.find((view) => view.current)?.error ?? false)) {
      await panel(page, 'log', true);
      await page.waitForSelector('#log li[data-entry]', { timeout: TIMEOUT });
      const entries = await page.evaluate(() => [...document.querySelectorAll('#log li[data-entry]')].map((entry) => entry.textContent ?? ''));
      notice = `the view failed: ${entries.findLast((entry) => entry.includes(WHILE_IT_BUILDS)) ?? entries.at(-1) ?? ''}`;
    }
    const line =
      `${test.name.padEnd(20)} ${rows.slice(0, 34).padEnd(34)} ${f(base.counted)} ${f(peak)} ${f(over)} ${f(peakTables - base.tables)} ${f(kept)} ${(over / Math.max(kept, 1)).toFixed(1).padStart(6)} ${String(measured.length).padStart(4)} ${took.toFixed(1).padStart(6)}` +
      (estimated != null ? ` ${f(estimated / MIB)}${Math.max(over, judged ?? 0) > estimated / MIB ? ' OVER' : ''}` : '') +
      (heap != null ? `  heap +${heap.toFixed(0)} MiB${needed != null ? `, ${needed.toFixed(0)} needed` : ''}` : '') +
      (tab != null && tabBefore != null ? `, the tab ${tabBefore.toFixed(0)} +${(tab - tabBefore).toFixed(0)}` : '') +
      (notice ? `  notice: ${notice.slice(0, 120)}` : '') +
      (errors.length ? `  errors: ${errors[0]!.slice(0, 120)}` : '');
    console.log(line);
    if (process.argv.includes('--trace')) console.log('  ' + readings.map((r) => `${r.at.toFixed(1)}s ${r.counted.toFixed(0)}/${r.tables.toFixed(0)}`).join(' · '));
    // A build refused at its admission peaks at nothing: a pass only where
    // the case expects it, and one that should be refused fails if built.
    // A grouping's is said on its view alone: the notice beside one that
    // was built is its totals' own refusal.
    const refused = notice.includes(WHILE_IT_BUILDS) && (!groups || notice.startsWith('the view failed'));
    if (estimate && refused !== !!test.refused) {
      return refused ? `${test.name}: refused at its admission, so not measured` : `${test.name}: built, where its admission should refuse it`;
    }
    const beside = await page.evaluate(() => (globalThis as CheckGlobal).__besideCopy ?? 0);
    if (beside) return `${test.name}: ${beside} background read(s) started beside its COPY`;
    if (exports && !refused && !/^Sent /.test(notice)) return `${test.name}: not saved: ${notice.slice(0, 200)}`;
    if (!refused && notice.startsWith('the view failed')) return `${test.name}: ${notice.slice(0, 200)}`;
    if (estimate && !refused && estimated == null) return `${test.name}: no estimate read from its task`;
    if (test.spills) return notice ? `${test.name}: ${notice.slice(0, 200)}` : null;
    const worst = Math.max(over, judged ?? 0);
    return estimated != null && worst > estimated / MIB ? `${test.name}: peak ${worst.toFixed(0)} MiB over its estimate of ${(estimated / MIB).toFixed(0)}` : null;
  } finally {
    await context.close();
  }
}

const browser = await chromium.launch();
const profiles: string[] = [];
const failures: string[] = [];
try {
  console.log(
    `${'case'.padEnd(20)} ${'rows in view'.padEnd(34)} before   peak   over  +tbls   kept  ratio  n    secs${estimate ? '    est' : ''}`,
  );
  for (const test of CASES) {
    if (only && !only.includes(test.name)) continue;
    const failed = await run(browser, test).catch((error: unknown) => `${test.name}: ${error instanceof Error ? error.message : String(error)}`);
    if (failed) {
      failures.push(failed);
      console.log(`  FAIL ${failed}`);
    }
  }
} finally {
  await browser.close();
}
if (profiles.length) console.log(`\nLeft on disk (${profiles.length}); remove them when done:\n${profiles.map((dir) => `  ${dir}`).join('\n')}`);
console.log(failures.length ? `\nFAIL: ${failures.length}` : '\nPASS');
process.exit(failures.length ? 1 : 0);
