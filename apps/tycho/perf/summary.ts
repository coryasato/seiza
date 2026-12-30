// The selection's summary, timed: one query over a range of the view's
// cells, read as the view's page reads address its rows, with its peak in
// DuckDB's memory and what a page read waits behind it. The measurement the
// summary's SQL and how it's sent are decided from (`docs/DECISIONS.md`,
// "Scope"). By hand, in Chromium, on the release build. It judges nothing
// but that two ways of reading one range agree: it prints each run, and the
// verdict is read from them.
//
// The SQL is written here, by hand, as it was timed before the crate had
// one (the crate's is `crate/src/summary.rs`, checked by `summary-check`): a
// count of the range's rows, and for each column in it, by its kind, its
// values (a number's finite ones counted, summed, and their least and
// greatest; a date's or a time's earliest and latest; a text's or a
// boolean's count), nulls and non-finite values counted apart. The range's
// rows are read as the engine's page reads are (`engines/duckdb`, `view.rs`,
// `rows_relation`):
// - `source`: no filter, no sort: the file's rows by number (a Parquet
//   file's `file_row_number` range, a CSV's chunk tables each by its own
//   row numbers, as `chunked::Chunks::numbered_sql`);
// - `sorted`: the sort's copy by `rowid`;
// - `filtered`: the filter's index, its slice's first and last row number
//   read first (`bounds`), then either the slice joined to the source's
//   rows between them (`join`, as a page read) or those rows filtered again
//   by the filter's `CASE` (`case`: the index keeps the source's order, so
//   they're the same rows);
// - `all-rows`, only when named: "Show all rows" over 1.57 M groups (over
//   GCAT's owners), its index as `filtered`'s, its rows read by the condition
//   again (`case`, which aggregates the whole grouping), by a semi join to
//   the index's slice (`slice`), and by the same as the filter's `CASE`
//   (`listed`, the crate's);
// - `grouped`: a grouping's stored table by `rowid`.
// Each with these ranges (`rows × columns`, by place in the view):
// - `few`: 8 rows of three columns (two numbers and a date);
// - `column`: every row of a number column, and beside it the profile's
//   exact stage of the same column (`profile.rs`, `exact_sql`, written
//   again here), which a whole column's figures may be read from instead
//   ("Show all rows"' by its index too, `by index`);
// - `column-text`: every row of a text column;
// - `rows-100k`: 100,000 rows of every column (a long drag, or a press and
//   a Shift-press);
// - `rows-half`: half the rows of every column;
// - `all`: every cell (Cmd+A);
// - `unlike`: half the rows of adjacent columns of unlike types;
// - `rows-<n>`: `n` rows of the number column about the view's middle, for
//   each of `--rows`.
// Each statement is timed alone three times in the engine's background (the
// median printed), then once with DuckDB's counted memory polled every
// `--every` ms; and `column` and `all` once more with a page read of the
// file's middle sent in the foreground 200 ms after it, beside the page
// read's time with nothing running.
//
// Each run is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/summary.ts [url] [--files gcat,gcat-csv,x3,x27,x6csv]
//        [--views source,sorted,filtered,grouped,all-rows] [--only <regex of range names>]
//        [--rows 1000,1000000] [--every ms] [--out file] [--gcat-csv <path>]
// `gcat-csv` needs `--gcat-csv <path>`: GCAT written as a CSV (native
// DuckDB's `COPY`), kept outside the repo.

import { appendFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const TIMEOUT = 120_000;
const LONG = 600_000;
const MOD = 'ControlOrMeta';
const MIB = 1 << 20;
const ROW = '__seiza_row';
/** `parts` as one `UNION ALL`, as the engine's `sql::union_all` writes it:
 *  runs of 16 chained, nested past that as a balanced tree (a chain of 72
 *  runs out of stack in WebKit). */
function unionAll(parts: string[]): string {
  const tree = (runs: string[][]): string => {
    if (runs.length === 1) return runs[0]!.join(' UNION ALL ');
    const split = Math.ceil(runs.length / 2);
    const [left, right] = [runs.slice(0, split), runs.slice(split)];
    const l = left.length === 1 ? left[0]!.join(' UNION ALL ') : `SELECT * FROM (${tree(left)})`;
    return `${l} UNION ALL SELECT * FROM (${tree(right)})`;
  };
  if (parts.length <= 16) return parts.join(' UNION ALL ');
  return tree(Array.from({ length: Math.ceil(parts.length / 16) }, (_, i) => parts.slice(i * 16, i * 16 + 16)));
}
const every = Number(flag('every') ?? 250);
const only = flag('only') ? new RegExp(flag('only')!) : null;
const views = list('views') ?? ['source', 'sorted', 'filtered', 'grouped'];
const counts = (list('rows') ?? []).map(Number);
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `summary-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
if (!Number.isInteger(every) || every < 50) {
  console.error('--every takes whole ms from 50');
  process.exit(2);
}
if (counts.some((count) => !Number.isInteger(count) || count < 1)) {
  console.error('--rows takes counts of rows from 1');
  process.exit(2);
}
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();

interface Dataset {
  file: string;
  /** The columns of `few`, of `column`, of `column-text`, and of `unlike` (a run of adjacent columns). */
  few: string[];
  number: string;
  text: string;
  unlike: [string, string];
  filter: string;
  sort: string;
  group: string;
}
const ASTEROIDS: Omit<Dataset, 'file'> = {
  few: ['H', 'diameter', 'first_obs'],
  number: 'H',
  text: 'pdes',
  unlike: ['name', 'diameter'],
  filter: 'class = MBA',
  sort: 'H',
  group: 'pdes sum(H)',
};
const GCAT: Omit<Dataset, 'file'> = {
  few: ['mass_kg', 'apogee_km', 'launch_date'],
  number: 'mass_kg',
  text: 'owner',
  unlike: ['days_in_orbit', 'apogee_km'],
  filter: 'object_type = Payload',
  sort: 'mass_kg',
  group: 'owner sum(mass_kg)',
};
const DATASETS: Record<string, Dataset> = {
  gcat: { file: join(DATA, 'gcat.parquet'), ...GCAT },
  'gcat-csv': { file: flag('gcat-csv') ?? '', ...GCAT },
  x3: { file: join(DATA, 'drop/asteroids-x3.parquet'), ...ASTEROIDS },
  x27: { file: join(DATA, 'drop/asteroids-x27.parquet'), ...ASTEROIDS },
  x6csv: { file: join(DATA, 'drop/asteroids-x6.csv'), ...ASTEROIDS },
};

const quote = (name: string) => `"${name.replaceAll('"', '""')}"`;
interface Column {
  name: string;
  type: string;
}
type Kind = 'number' | 'float' | 'time' | 'other';
const kindOf = (type: string): Kind =>
  /^(DOUBLE|FLOAT|REAL)$/.test(type)
    ? 'float'
    : /^(TINYINT|SMALLINT|INTEGER|BIGINT|HUGEINT|UTINYINT|USMALLINT|UINTEGER|UBIGINT|UHUGEINT|DECIMAL)/.test(type)
      ? 'number'
      : /^(DATE|TIMESTAMP)/.test(type)
        ? 'time'
        : 'other';

/** The summary over `rows` (a relation with the view's columns): `n` its
 *  rows, then for each column `p<i>` its values, and by its kind `f<i>` the
 *  finite ones, `s<i>` their sum, `lo<i>` and `hi<i>`. */
function summarySql(rows: string, columns: Column[]): string {
  const parts = ['count(*) AS n'];
  columns.forEach((column, i) => {
    const c = quote(column.name);
    parts.push(`count(${c}) AS p${i}`);
    const kind = kindOf(column.type);
    if (kind === 'other') return;
    const finite = kind === 'number' ? '' : ` FILTER (isfinite(${c}))`;
    if (kind !== 'number') parts.push(`count(${c})${finite} AS f${i}`);
    if (kind !== 'time') parts.push(`sum(${c})${finite} AS s${i}`);
    parts.push(`min(${c})${finite} AS lo${i}`, `max(${c})${finite} AS hi${i}`);
  });
  return `SELECT ${parts.join(', ')} FROM (${rows})`;
}
/** The profile's exact stage for a number, as `profile.rs`'s `exact_sql`
 *  writes it over the rows in view (`Scan::kept`). */
function profileExactSql(kept: string): string {
  const finite = 'v IS NOT NULL AND isfinite(CAST(v AS DOUBLE))';
  return (
    `SELECT count(*) AS n, count(v) AS present, count(*) FILTER (v IS NOT NULL AND NOT (${finite})) AS nonfinite, ` +
    `CAST(min(v) FILTER (${finite}) AS VARCHAR) AS lo, CAST(max(v) FILTER (${finite}) AS VARCHAR) AS hi, ` +
    `CAST(avg(CAST(v AS DOUBLE)) FILTER (${finite}) AS VARCHAR) AS mean, CAST(median(v) FILTER (${finite}) AS VARCHAR) AS median, ` +
    `count(DISTINCT v) FILTER (${finite}) AS distinct_values, min(CAST(v AS DOUBLE)) FILTER (${finite}) AS lo_at, ` +
    `max(CAST(v AS DOUBLE)) FILTER (${finite}) AS hi_at FROM (${kept})`
  );
}

type Bridge = { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array> };
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __summaryLog?: string[];
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: { views: { id: number; current: boolean; error?: boolean }[]; tasks: unknown[] };
  __tychoWorkbench?: { status?: string | null; ingest?: string | null };
};
/** The app's `CREATE`s and its page reads, whole, into `__summaryLog` (an
 *  init script, in place before the app). */
function logSql(): void {
  const g = globalThis as unknown as { __tychoBridge?: Bridge; __summaryLog: string[] };
  g.__summaryLog = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        const sql = args[0];
        if (args[1] < 900_000 && (/^CREATE TABLE tycho_view\./.test(sql) || / >= \d+ AND \S+ < \d+ ORDER BY /.test(sql))) g.__summaryLog.push(sql);
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}

let nextId = 970_000;
interface Sent {
  ms: number;
  error: { name: string; message: string } | null;
}
const send = (page: Page, sql: string, background = false): Promise<Sent> => {
  let deadline: ReturnType<typeof setTimeout> | undefined;
  // wait: deadline
  const hung = new Promise<Sent>((done) => (deadline = setTimeout(() => done({ ms: LONG, error: { name: 'Hung', message: `no answer in ${LONG / 1000} s` } }), LONG)));
  return Promise.race([sent(page, sql, background), hung]).finally(() => clearTimeout(deadline));
};
const sent = (page: Page, sql: string, background: boolean): Promise<Sent> =>
  page.evaluate(
    ([sql, id, background]) => {
      const start = performance.now();
      return (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number, { background: background as boolean }).then(
        () => ({ ms: performance.now() - start, error: null }),
        (error: unknown) => ({
          ms: performance.now() - start,
          error: error instanceof Error ? { name: error.name, message: error.message } : { name: 'Error', message: String(error) },
        }),
      );
    },
    [sql, nextId++, background] as const,
  );
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow). */
async function read(page: Page, sql: string): Promise<string> {
  const { error } = await send(page, `SELECT error('summary-read:' || coalesce((${sql})::VARCHAR, '') || ':summary-end')`);
  const value = error?.message.match(/summary-read:([\s\S]*?):summary-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read: ${error?.message.slice(0, 300) ?? 'it answered'}`);
  return value;
}
/** A one-row result, every column as text (NULL as `NULL`), joined by `|`. */
const row = async (page: Page, sql: string) => {
  const text = await read(page, `SELECT CAST(t AS VARCHAR) FROM (${sql}) t`);
  return [...text.matchAll(/: ([^,}]*)/g)].map((match) => match[1]!.trim()).join('|');
};
const counted = async (page: Page) => Number(await read(page, `SELECT ${COUNTED}`)) / MIB;

async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar closed or its answer shown)
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}
const busy = () => {
  const g = globalThis as CheckGlobal;
  if (g.__tychoViews!.views.find((view) => view.current)?.error) return false;
  const count = document.querySelector('[data-count]')?.textContent ?? '';
  return g.__tychoViews!.tasks.length > 0 || /Counting|Filtering|Reading/.test(count) || /Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
};
async function idle(page: Page): Promise<void> {
  // wait: to convert (the step's work begun: a task queued or a status)
  await page.waitForTimeout(500);
  await page.waitForFunction(new Function(`return !(${busy.toString()})()`) as () => boolean, null, { timeout: LONG, polling: 100 });
  // wait: to convert (the drops after a task sent: the log quiet)
  await page.waitForTimeout(1500);
}
const log = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__summaryLog!);
/** The newest `CREATE` the app sent after `since` entries of its log that `test` takes. */
async function created(page: Page, since: number, test: (sql: string) => boolean): Promise<string | undefined> {
  return (await log(page)).slice(since).findLast((sql) => sql.startsWith('CREATE TABLE') && test(sql));
}
const tableOf = (create: string) => create.match(/^CREATE TABLE (\S+) AS /)![1]!;

/** The file's rows `start..end` numbered as `ROW`, read as a page read reads them. */
type Numbered = (start: number, end: number) => string;
interface Opened {
  context: BrowserContext;
  page: Page;
  rows: number;
  columns: Column[];
  numbered: Numbered;
  /** Every row, numbered. */
  whole: string;
  /** Every row as the profile reads them (`Scan`'s source). */
  from: string;
  pageSql: string;
}
async function open(browser: Browser, data: Dataset): Promise<Opened> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(logSql);
  const page = await context.newPage();
  const start = Date.now();
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(data.file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(data.file), { timeout: TIMEOUT });
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG, polling: 500 });
  await idle(page);
  const openSeconds = (Date.now() - start) / 1000;
  // The app's own grouping, for the relation it reads; then undone.
  const before = (await log(page)).length;
  await command(page, `group ${data.group.split(' ')[0]}`);
  await idle(page);
  const grouping = await created(page, before, (sql) => /GROUP BY/.test(sql));
  const from = grouping?.match(/, true AS k FROM ([\s\S]+?)\)\) GROUP BY ALL/)?.[1];
  if (!from) throw new Error(`couldn't read the grouping's relation from the app's CREATE: ${grouping?.slice(0, 300)}`);
  await command(page, 'undo');
  await idle(page);

  let numbered: Numbered;
  let whole: string;
  const parquet = from.match(/^read_parquet\(('[^']+')\)$/);
  if (parquet) {
    const file = `read_parquet(${parquet[1]}, file_row_number = true)`;
    whole = `SELECT file_row_number AS ${ROW}, * EXCLUDE (file_row_number) FROM ${file}`;
    numbered = (a, b) => `${whole} WHERE file_row_number >= ${a} AND file_row_number < ${b}`;
  } else {
    // A CSV's chunk tables, as `Chunks::numbered_sql` writes them for every row.
    whole = from.replace(/^\(([\s\S]*)\)$/, '$1');
    // Each chunk's part, wherever `sql::union_all` nested it.
    const parts = [...whole.matchAll(/SELECT (\d+) \+ (\S+) AS __seiza_row, ([\s\S]+?) FROM (tycho_csv\.[\w.]+)/g)].map((at) => ({
      start: Number(at[1]),
      row: at[2]!,
      projection: at[3]!,
      table: at[4]!,
    }));
    if (parts.length !== whole.split(' AS __seiza_row, ').length - 1) throw new Error(`couldn't read every chunk table's part: ${whole.slice(0, 300)}`);
    const counts = await Promise.all(parts.map((part) => read(page, `SELECT count(*) FROM ${part.table}`)));
    const chunks = parts.map((part, i) => ({ ...part, count: Number(counts[i]) }));
    numbered = (a, b) => {
      const selects = chunks
        .filter((chunk) => chunk.start < b && chunk.start + chunk.count > a)
        .map((chunk) => {
          const lo = Math.max(a, chunk.start) - chunk.start;
          const hi = Math.min(b, chunk.start + chunk.count) - chunk.start;
          return `SELECT ${chunk.start} + ${chunk.row} AS ${ROW}, ${chunk.projection} FROM ${chunk.table} WHERE ${chunk.row} >= ${lo} AND ${chunk.row} < ${hi}`;
        });
      return unionAll(selects);
    };
    console.log(`  ${chunks.length} chunk tables`);
  }
  const rows = Number(await read(page, `SELECT count(*) FROM (${whole})`));
  const described = await read(page, `SELECT string_agg(column_name || chr(31) || column_type, chr(30)) FROM (DESCRIBE SELECT * EXCLUDE (${ROW}) FROM (${numbered(0, 1)}))`);
  const columns = described.split('\u001e').map((pair) => {
    const [name, type] = pair.split('\u001f');
    return { name: name!, type: type! };
  });
  // The app's page read, moved to the file's middle.
  const first = (await log(page)).find((sql) => !sql.startsWith('CREATE TABLE'));
  const bounds = first?.match(/ >= (\d+) AND (\S+) < (\d+) ORDER BY /);
  if (!first || !bounds) throw new Error("couldn't find the app's page read");
  const size = Number(bounds[3]) - Number(bounds[1]);
  const middle = Math.floor(rows / 2 / size) * size;
  const pageSql = first.replace(/ >= \d+ AND (\S+) < \d+ ORDER BY /, ` >= ${middle} AND $1 < ${middle + size} ORDER BY `);
  console.log(`  opened in ${openSeconds.toFixed(1)} s, ${rows.toLocaleString('en-US')} rows, ${columns.length} columns`);
  return { context, page, rows, columns, numbered, whole, from: `SELECT * FROM ${from}`, pageSql };
}

const median = (values: number[]) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted.length ? sorted[Math.floor(sorted.length / 2)]! : NaN;
};
const errorText = (answer: Sent) =>
  answer.error?.name === 'Hung' ? 'hung' : answer.error?.name === 'EngineStopped' ? 'stopped' : /Out of Memory Error/.test(answer.error?.message ?? '') ? 'oom' : `error: ${answer.error!.message.split('\n')[0]!.slice(0, 160)}`;

interface Timed {
  ms: number[];
  peak: number;
  before: number;
}
/** `sql` sent `times` times alone, then once with DuckDB's memory polled. */
async function timed(page: Page, sql: string, times: number): Promise<Timed> {
  const ms: number[] = [];
  for (let n = 0; n < times; n++) {
    const answer = await send(page, sql, true);
    if (answer.error) throw new Error(errorText(answer));
    ms.push(answer.ms);
  }
  const before = await counted(page);
  const readings: number[] = [];
  let going = true;
  const poller = (async () => {
    while (going) {
      const at = Date.now();
      const reading = await counted(page).catch(() => null);
      if (reading !== null) readings.push(reading);
      const wait = every - (Date.now() - at);
      // wait: fixed, a reading every `every` ms
      if (wait > 0) await new Promise((done) => setTimeout(done, wait));
    }
  })();
  const answer = await send(page, sql, true);
  going = false;
  await poller;
  if (answer.error) throw new Error(errorText(answer));
  return { ms, before, peak: Math.max(before, ...readings) };
}
/** A page read sent in the foreground 200 ms into `sql`, in the background: the page read's ms. */
async function beside(page: Page, sql: string, pageSql: string): Promise<{ page: number; summary: number }> {
  const summary = send(page, sql, true);
  // wait: fixed, the page read sent 200 ms into the summary
  await new Promise((done) => setTimeout(done, 200));
  const read = await send(page, pageSql);
  if (read.error) throw new Error(`the page read: ${errorText(read)}`);
  const answered = await summary;
  if (answered.error) throw new Error(errorText(answered));
  return { page: read.ms, summary: answered.ms };
}

interface Range {
  name: string;
  start: number;
  end: number;
  columns: Column[];
}
function ranges(data: Dataset, rows: number, columns: Column[]): Range[] {
  const named = (names: string[]) =>
    names.map((name) => {
      const column = columns.find((column) => column.name === name);
      if (!column) throw new Error(`no column ${name}`);
      return column;
    });
  const at = (name: string) => columns.findIndex((column) => column.name === name);
  const half = Math.max(1, Math.floor(rows / 2));
  const mid = Math.floor(rows / 2);
  const all: Range[] = [
    { name: 'few', start: mid, end: Math.min(rows, mid + 8), columns: named(data.few) },
    { name: 'column', start: 0, end: rows, columns: named([data.number]) },
    { name: 'column-text', start: 0, end: rows, columns: named([data.text]) },
    { name: 'rows-100k', start: Math.floor(rows / 4), end: Math.min(rows, Math.floor(rows / 4) + 100_000), columns },
    { name: 'rows-half', start: Math.floor(rows / 4), end: Math.floor(rows / 4) + half, columns },
    { name: 'all', start: 0, end: rows, columns },
    { name: 'unlike', start: 0, end: half, columns: columns.slice(at(data.unlike[0]), at(data.unlike[1]) + 1) },
    ...counts
      .filter((count) => count <= rows)
      .map((count) => {
        const start = Math.floor((rows - count) / 2);
        return { name: `rows-${count}`, start, end: start + count, columns: named([data.number]) };
      }),
  ];
  return all.filter((range) => !only || only.test(range.name));
}

const f = (n: number | null | undefined, digits = 0) => (n == null || Number.isNaN(n) ? '–' : n.toFixed(digits)).padStart(8);
mkdirSync(join(import.meta.dirname, 'results/raw'), { recursive: true });
const browser = await chromium.launch();
let failures = 0;
try {
  for (const name of list('files') ?? ['gcat', 'x3']) {
    const data = DATASETS[name];
    if (!data || !data.file || !existsSync(data.file)) {
      console.log(`${name}: skip, its file isn't there (${data?.file || 'pass --gcat-csv <path>'})`);
      continue;
    }
    console.log(`\n${name}: into ${out}`);
    const opened = await open(browser, data);
    const { page } = opened;
    const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), file: name, ...line })}\n`);
    try {
      const idleReads: number[] = [];
      for (let n = 0; n < 7; n++) {
        const answer = await send(page, opened.pageSql);
        if (answer.error) throw new Error(`the page read: ${answer.error.message.split('\n')[0]}`);
        idleReads.push(answer.ms);
      }
      const idleMs = median(idleReads);
      console.log(`  a page read with nothing running: median ${idleMs.toFixed(0)} ms of ${idleReads.length}`);
      record({ what: 'page-idle', ms: idleReads });
      console.log(`  ${'view/range'.padEnd(26)} ${'form'.padEnd(8)} ${'cells'.padStart(14)} ${'ms'.padStart(8)} ${'bounds'.padStart(8)} ${'before'.padStart(8)} ${'peak'.padStart(8)} ${'over'.padStart(8)}  page read beside`);

      /** Each range of one view: `relation` the range's rows as the view reads them. */
      const run = async (
        view: string,
        rows: number,
        columns: Column[],
        forms: Record<string, (range: Range) => Promise<{ sql: string; boundsMs?: number }>>,
        /** Every row in view, by each way the profile may read them. */
        kept: Record<string, string>,
        names: Dataset = data,
      ) => {
        for (const range of ranges(names, rows, columns)) {
          const answers: string[] = [];
          for (const [form, relation] of Object.entries(forms)) {
            const label = `${view}/${range.name}`;
            try {
              const { sql: rowsSql, boundsMs } = await relation(range);
              const sql = summarySql(rowsSql, range.columns);
              const at = await timed(page, sql, 3);
              const answer = await row(page, sql);
              answers.push(answer);
              const count = Number(answer.split('|')[0]);
              const cells = (range.end - range.start) * range.columns.length;
              let note = count === range.end - range.start ? '' : ` ROWS ${count} of ${range.end - range.start}`;
              if (note) failures++;
              let besideMs: { page: number; summary: number } | null = null;
              if (range.name === 'column' || range.name === 'all') besideMs = await beside(page, sql, opened.pageSql);
              const ms = median(at.ms) + (boundsMs ?? 0);
              record({ what: 'summary', view, range: range.name, form, cells, ms: at.ms, boundsMs, before: at.before, peak: at.peak, beside: besideMs, idleMs, answer: answer.slice(0, 400), note: note || undefined });
              console.log(
                `  ${label.padEnd(26)} ${form.padEnd(8)} ${cells.toLocaleString('en-US').padStart(14)} ${f(ms)} ${f(boundsMs)} ${f(at.before)} ${f(at.peak)} ${f(at.peak - at.before)}  ${besideMs ? `${besideMs.page.toFixed(0)} ms (idle ${idleMs.toFixed(0)})` : ''}${note}`,
              );
              note = '';
            } catch (error) {
              failures++;
              const message = error instanceof Error ? error.message.split('\n')[0]!.slice(0, 200) : String(error);
              record({ what: 'error', view, range: range.name, form, message });
              console.log(`  ${label.padEnd(26)} ${form.padEnd(8)} ${message}`);
            }
          }
          // Two forms read the rows in other orders, so a sum of doubles may
          // differ in its last digits: cells compare as text, else as numbers
          // within a relative 1e-9.
          const agree = (a: string, b: string) =>
            a.split('|').every((cell, i) => {
              const other = b.split('|')[i]!;
              return cell === other || Math.abs(Number(cell) - Number(other)) <= 1e-9 * Math.abs(Number(cell));
            });
          if (answers.length > 1 && answers.some((answer) => !agree(answer, answers[0]!))) {
            failures++;
            console.log(`    DIFFERS between the forms: ${answers.map((answer) => answer.slice(0, 80)).join(' / ')}`);
          }
          // The profile's exact stage of the same column, over the same rows in view.
          for (const [way, rowsSql] of range.name === 'column' ? Object.entries(kept) : []) {
            const sql = profileExactSql(`SELECT ${quote(data.number)} AS v FROM (${rowsSql})`);
            const at = await timed(page, sql, 3);
            record({ what: 'profile-exact', view, way, column: data.number, ms: at.ms, before: at.before, peak: at.peak });
            console.log(`  ${`${view}/column`.padEnd(26)} ${way.padEnd(8)} ${''.padStart(14)} ${f(median(at.ms))} ${f(NaN)} ${f(at.before)} ${f(at.peak)} ${f(at.peak - at.before)}`);
          }
        }
      };

      if (views.includes('source')) await run('source', opened.rows, opened.columns, { range: async (range) => ({ sql: opened.numbered(range.start, range.end) }) }, { profile: opened.from });

      /** A filter's view: its index built by `lines` (the last one's), then
       *  its rows by each of `forms`. */
      const indexed = async (view: string, lines: string[], names: string[]) => {
        for (const line of lines.slice(0, -1)) {
          await command(page, line);
          await idle(page);
        }
        const line = lines.at(-1)!;
        const since = (await log(page)).length;
        await command(page, line);
        await idle(page);
        const index = await created(page, since, (sql) => new RegExp(`AS SELECT ${ROW} FROM`).test(sql));
        const keep = index?.match(/SELECT \*, (CASE WHEN [\s\S]+ END) AS __seiza_keep FROM/)?.[1];
        if (!index || !keep) {
          failures++;
          console.log(`  ${view}: no index built for "${line}"`);
          return;
        }
        const table = tableOf(index);
        const rows = Number(await read(page, `SELECT count(*) FROM ${table}`));
        const kept = (rowsSql: string, by = keep) => `SELECT * EXCLUDE (__seiza_keep) FROM (SELECT *, ${by} AS __seiza_keep FROM (${rowsSql})) WHERE __seiza_keep`;
        console.log(`  ${lines.join(', ')}: ${rows.toLocaleString('en-US')} rows, index ${table}`);
        const slice = (range: Range) => `(SELECT ${ROW} FROM ${table} WHERE rowid >= ${range.start} AND rowid < ${range.end})`;
        const relations: Record<string, (range: Range, between: string) => string> = {
          join: (range, between) => `SELECT s.* FROM ${slice(range)} i JOIN (${between}) s ON s.${ROW} = i.${ROW}`,
          case: (_, between) => kept(between),
          slice: (range, between) => `SELECT * FROM (${between}) WHERE ${ROW} IN ${slice(range)}`,
          listed: (range, between) => kept(between, `CASE WHEN ${ROW} IN ${slice(range)} THEN true ELSE false END`),
        };
        const forms = names.map((name) => [
          name,
          async (range: Range) => {
            const sql = `SELECT min(${ROW}) AS lo, max(${ROW}) AS hi FROM ${table} WHERE rowid >= ${range.start} AND rowid < ${range.end}`;
            const start = Date.now();
            const [lo, hi] = (await row(page, sql)).split('|').map(Number);
            return { boundsMs: Date.now() - start, sql: relations[name]!(range, opened.numbered(lo!, hi! + 1)) };
          },
        ]);
        const whole = { name: 'whole', start: 0, end: rows, columns: [] };
        await run(view, rows, opened.columns, Object.fromEntries(forms), {
          profile: kept(opened.from),
          ...(names.includes('listed') && { 'by index': relations.listed!(whole, opened.whole) }),
        });
      };

      if (views.includes('filtered')) {
        await indexed('filtered', [`filter ${data.filter}`], ['join', 'case']);
        await command(page, 'undo');
        await idle(page);
      }

      if (views.includes('sorted')) {
        const since = (await log(page)).length;
        await command(page, `sort ${data.sort}`);
        await idle(page);
        const copy = await created(page, since, (sql) => / ORDER BY .* NULLS LAST, __seiza_row$/.test(sql));
        if (!copy) console.log(`  sorted: no copy built for "sort ${data.sort}" (refused?)`);
        else {
          const table = tableOf(copy);
          await run('sorted', opened.rows, opened.columns, { copy: async (range) => ({ sql: `SELECT * FROM ${table} WHERE rowid >= ${range.start} AND rowid < ${range.end}` }) }, {});
        }
        await command(page, 'undo');
        await idle(page);
      }

      if (views.includes('grouped')) {
        const since = (await log(page)).length;
        await command(page, `group ${data.group}`);
        await idle(page);
        const grouping = await created(page, since, (sql) => /GROUP BY/.test(sql));
        if (!grouping) {
          failures++;
          console.log(`  grouped: no table built for "group ${data.group}"`);
        } else {
          const table = tableOf(grouping);
          const rows = Number(await read(page, `SELECT count(*) FROM ${table}`));
          const described = await read(page, `SELECT string_agg(column_name || chr(31) || column_type, chr(30)) FROM (DESCRIBE SELECT * FROM ${table})`);
          const columns = described.split('\u001e').map((pair) => {
            const [name, type] = pair.split('\u001f');
            return { name: name!, type: type! };
          });
          console.log(`  group ${data.group}: ${rows.toLocaleString('en-US')} groups, ${columns.map((column) => column.name).join(', ')}`);
          const numbers = columns.filter((column) => kindOf(column.type) !== 'other');
          const groupData: Dataset = { ...data, few: numbers.slice(0, 2).map((column) => column.name), number: numbers.at(-1)!.name, text: columns[0]!.name, unlike: [columns[0]!.name, columns.at(-1)!.name] };
          await run('grouped', rows, columns, { stored: async (range) => ({ sql: `SELECT * FROM ${table} WHERE rowid >= ${range.start} AND rowid < ${range.end}` }) }, {}, groupData);
        }
      }

      if (views.includes('all-rows')) {
        await indexed('all-rows', [`duplicates ${data.text}`, 'rows all'], ['case', 'slice', 'listed']);
      }
    } catch (error) {
      failures++;
      console.log(`  FAIL ${name}: its run ended: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`);
    } finally {
      await opened.context.close().catch(() => {});
    }
  }
} finally {
  await browser.close();
}
console.log(failures ? `\nFAIL: ${failures} (two forms that differ, a count that isn't the range's rows, or a run that ended early)` : '\ndone');
process.exit(failures ? 1 : 0);
