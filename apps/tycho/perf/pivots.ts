// A pivot's SQL, timed: the ways to write a grouping with one key spread
// across the top, each a background `CREATE TABLE … AS` in `tycho_view` as
// a grouping is stored, with its peak in DuckDB's memory beside the same
// grouping's with no spread, a page read of the file while it builds, and
// what reading the spread column's values first costs. The measurement the
// pivot's SQL and its cap were decided from (`docs/DECISIONS.md`, "Scope").
// By hand, in Chromium, on the release build. It judges nothing but that
// two forms of one pivot store the same table: it prints each run, and the
// verdict is read from them.
//
// The SQL is written here, by hand, in the shapes a grouping's is
// (`crate/src/group.rs`: the rows in view through the profile's `CASE`,
// never a `WHERE` on the source; a period behind a NULL `CASE`; the count
// most first): the crate had no pivot when this was written, and its own
// SQL is checked by `just tycho group-check`, never here.
//
// The forms (`--forms`):
// - `filter`: one aggregate a column, `agg FILTER (WHERE s = <value>)`;
// - `index`: the same over the column's number, written once a row
//   (`CASE s WHEN <value> THEN 0 …`), `agg FILTER (WHERE j = 0)`;
// - `case`: one aggregate a column over a `CASE` (`sum(CASE WHEN … END)`);
// - `spread`: one `GROUP BY` of the row key and the column's number, then
//   that small result spread (`any_value(v) FILTER (WHERE j = 0)`), one
//   statement;
// - `none`: the same grouping with no spread, the peak a pivot's is read
//   beside.
//
// Each file in one page: opened in the app as a visitor's (a CSV read into
// its tables), the relation a grouping reads taken from the app's own
// `group` of the row key (its `CREATE`, logged by an init script, then
// undone), and the page read from the app's own. Then, per spread: its
// values read (`values`: the most rows first, 101 of them, with
// how many there are, as the editor's line would need them), and per case:
// - a timed pass: the `CREATE` alone, nothing else sent;
// - a polled pass: DuckDB's counted memory (the engine's `MEMORY_SQL`)
//   every `--every` ms (250 by default) and a page of the file's middle
//   read once a second, each timed in the page.
// The table is checked (its rows' counts sum to the rows in view; a form's
// cells hash as the first form's of its pivot do), then dropped and
// `tycho_view` checkpointed, as the app's builds do. After an error the
// page is opened again, so an out-of-memory run never sits under the next.
//
// Each run is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/pivots.ts [url] [--files gcat,gcat-csv,x3,x27,x6csv]
//        [--set full|short] [--forms filter,index,case,spread,none]
//        [--only <regex of case names>] [--passes timed,polled] [--every ms] [--out file]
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
const every = Number(flag('every') ?? 250);
const set = flag('set') ?? 'full';
const passes = list('passes') ?? ['timed', 'polled'];
const forms = list('forms');
const only = flag('only') ? new RegExp(flag('only')!) : null;
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `pivots-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
if (!Number.isInteger(every) || every < 50 || !['full', 'short'].includes(set)) {
  console.error('--every takes whole ms from 50, --set full or short');
  process.exit(2);
}
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();
const TABLE = 'tycho_view.pivot_bench';

type Agg = 'count' | 'sum' | 'median' | 'distinct';
type Form = 'filter' | 'index' | 'case' | 'spread' | 'none';
/** A spread: a column, or a date's period. */
interface Spread {
  name: string;
  column: string;
  period?: 'year' | 'month';
  /** Its values' SQL type, for a literal. */
  type: 'text' | 'number' | 'date' | 'boolean';
}
interface Dataset {
  file: string;
  few: string;
  many: string;
  /** A row key for the spread of few values, where `few` is that spread. */
  fewOther: string;
  spreadFew: Spread;
  spreadMany: Spread;
  period: Spread;
  /** The column `sum` and `median` read, and `distinct`'s. */
  x: string;
  d: string;
  /** A filter, as SQL over the source's columns. */
  filter: string;
}
const ASTEROIDS: Omit<Dataset, 'file'> = {
  few: 'class',
  many: 'pdes',
  fewOther: 'neo',
  spreadFew: { name: 'class', column: 'class', type: 'text' },
  spreadMany: { name: 'n_obs_used', column: 'n_obs_used', type: 'number' },
  period: { name: 'first_obs:year', column: 'first_obs', period: 'year', type: 'date' },
  x: 'H',
  d: 'last_obs',
  filter: '"H" > 18',
};
const GCAT: Omit<Dataset, 'file'> = {
  few: 'country',
  many: 'jcat',
  fewOther: 'country',
  spreadFew: { name: 'orbit', column: 'orbit', type: 'text' },
  spreadMany: { name: 'vehicle', column: 'vehicle', type: 'text' },
  period: { name: 'launch_date:month', column: 'launch_date', period: 'month', type: 'date' },
  x: 'mass_kg',
  d: 'owner',
  filter: '"mass_kg" > 100',
};
const DATASETS: Record<string, Dataset> = {
  gcat: { file: join(DATA, 'gcat.parquet'), ...GCAT },
  'gcat-csv': { file: flag('gcat-csv') ?? '', ...GCAT },
  x3: { file: join(DATA, 'drop/asteroids-x3.parquet'), ...ASTEROIDS },
  x27: { file: join(DATA, 'drop/asteroids-x27.parquet'), ...ASTEROIDS },
  x6csv: { file: join(DATA, 'drop/asteroids-x6.csv'), ...ASTEROIDS },
};

interface Case {
  name: string;
  row: string;
  spread: Spread | null;
  /** How many values become columns: the rest are "Other". */
  columns: number;
  agg: Agg;
  form: Form;
  filtered: boolean;
}
/** Every value a column (a spread of few values): at most [`READ`] of them. */
const ALL = Infinity;
/** How many of a spread's values are read: the most any case spreads. */
const READ = 100;
function cases(data: Dataset): Case[] {
  const all: Case[] = [];
  const add = (row: 'few' | 'many', spread: Spread | null, columns: number, agg: Agg, form: Form, filtered = false) => {
    const key = spread === data.spreadFew && row === 'few' ? data.fewOther : data[row];
    all.push({
      name: `${row}/${spread ? `${spread.name}@${columns === ALL ? 'all' : columns}` : 'none'}/${agg}${filtered ? '/filtered' : ''}/${form}`,
      row: key,
      spread,
      columns,
      agg,
      form,
      filtered,
    });
  };
  const rows = ['few', 'many'] as const;
  const short = set === 'short';
  // The same grouping with no spread, each aggregate.
  for (const row of rows) for (const agg of ['count', 'sum', 'median', 'distinct'] as const) add(row, null, 0, agg, 'none');
  for (const row of rows) add(row, null, 0, 'count', 'none', true);
  // A spread over the cap, by its columns.
  for (const columns of short ? [20, 100] : [5, 20, 50, 100])
    for (const row of rows) for (const agg of ['count', 'median'] as const) for (const form of ['filter', 'spread'] as const) add(row, data.spreadMany, columns, agg, form);
  for (const row of rows) for (const agg of ['sum', 'distinct'] as const) for (const form of ['filter', 'spread'] as const) add(row, data.spreadMany, 20, agg, form);
  // A spread of few values, each a column.
  for (const row of rows) for (const agg of short ? (['count'] as const) : (['count', 'median'] as const)) for (const form of ['filter', 'spread'] as const) add(row, data.spreadFew, ALL, agg, form);
  // A period spread.
  for (const columns of [20, 100]) for (const row of rows) for (const form of ['filter', 'spread'] as const) add(row, data.period, columns, 'count', form);
  // Under a filter.
  for (const row of rows) for (const form of ['filter', 'spread'] as const) add(row, data.spreadMany, 20, 'count', form, true);
  // The other ways to write one aggregate a column.
  if (!short) {
    for (const form of ['index', 'case'] as const) {
      for (const row of rows) add(row, data.spreadMany, 100, 'count', form);
      for (const row of rows) add(row, data.spreadMany, 20, 'median', form);
    }
  }
  return all.filter((test) => (!forms || forms.includes(test.form)) && (!only || only.test(test.name)));
}

const quote = (name: string) => `"${name.replaceAll('"', '""')}"`;
const literal = (value: string, type: Spread['type']) =>
  type === 'number' || type === 'boolean' ? value : type === 'date' ? `DATE '${value}'` : `'${value.replaceAll("'", "''")}'`;
const spreadSql = (spread: Spread) =>
  spread.period ? `CASE WHEN ${quote(spread.column)} IS NULL THEN NULL ELSE CAST(date_trunc('${spread.period}', ${quote(spread.column)}) AS DATE) END` : quote(spread.column);
/** The rows in view, as a grouping reads them: `columns` each `expression
 *  AS alias`, kept through a `CASE` the scan can't push down. */
function kept(from: string, columns: [string, string][], filter: string | null): string {
  const keep = filter ? `CASE WHEN ${filter} THEN true ELSE false END` : 'true';
  const inner = `SELECT ${columns.map(([expression, alias]) => `${expression} AS ${alias}`).join(', ')}, ${keep} AS k FROM ${from}`;
  return `SELECT ${columns.map(([, alias]) => alias).join(', ')} FROM (${inner})${filter ? ' WHERE k' : ''}`;
}
const aggSql = (agg: Agg, operand: string) =>
  agg === 'count' ? 'count(*)' : agg === 'sum' ? `sum(${operand})` : agg === 'median' ? `median(${operand})` : `count(DISTINCT ${operand})`;

interface Chosen {
  /** The values that become columns, as literals, the most rows first. */
  literals: string[];
  /** How many values the spread has in the rows in view, NULL not one. */
  values: number;
  nulls: boolean;
}
/** The pivot's `SELECT`, or the grouping's with no spread. */
function pivotSql(data: Dataset, from: string, test: Case, chosen: Chosen | null): string {
  const filter = test.filtered ? data.filter : null;
  const operand = test.agg === 'distinct' ? data.d : data.x;
  const columns: [string, string][] = [[quote(test.row), 'r']];
  if (test.spread) columns.push([spreadSql(test.spread), 's']);
  if (test.agg !== 'count') columns.push([quote(operand), 'x']);
  const order = 'ORDER BY n DESC, r NULLS LAST';
  if (!test.spread || !chosen) {
    const value = test.agg === 'count' ? '' : `, ${aggSql(test.agg, 'x')} AS v`;
    return `SELECT r, count(*) AS n${value} FROM (${kept(from, columns, filter)}) GROUP BY ALL ${order}`;
  }
  const { literals } = chosen;
  const other = chosen.values > literals.length;
  // Each column's number: the values in order, then "Other", then NULL.
  const [otherAt, nullAt] = [literals.length, literals.length + 1];
  const numbered = `CASE WHEN s IS NULL THEN ${nullAt} ${literals.map((value, at) => `WHEN s = ${value} THEN ${at}`).join(' ')} ELSE ${otherAt} END`;
  const shown = [...literals.map((_, at) => at), ...(other ? [otherAt] : []), ...(chosen.nulls ? [nullAt] : [])];
  const name = (at: number) => `c${shown.indexOf(at)}`;
  const rows = kept(from, columns, filter);
  if (test.form === 'spread') {
    const cell = (at: number) => {
      const value = `any_value(v) FILTER (WHERE j = ${at})`;
      return `${test.agg === 'count' || test.agg === 'distinct' ? `coalesce(${value}, 0)` : value} AS ${name(at)}`;
    };
    const grouped = `SELECT r, ${numbered} AS j, count(*) AS n, ${aggSql(test.agg, 'x')} AS v FROM (${rows}) GROUP BY ALL`;
    return `WITH g AS (${grouped}) SELECT r, CAST(sum(n) AS BIGINT) AS n, ${shown.map(cell).join(', ')} FROM g GROUP BY ALL ${order}`;
  }
  if (test.form === 'index') {
    const cell = (at: number) => `${aggSql(test.agg, 'x')} FILTER (WHERE j = ${at}) AS ${name(at)}`;
    return `SELECT r, count(*) AS n, ${shown.map(cell).join(', ')} FROM (SELECT *, ${numbered} AS j FROM (${rows})) GROUP BY ALL ${order}`;
  }
  const where = (at: number) =>
    at === nullAt ? 's IS NULL' : at === otherAt ? `s IS NOT NULL AND s NOT IN (${literals.join(', ')})` : `s = ${literals[at]}`;
  const cell = (at: number) => {
    if (test.form === 'filter') return `${aggSql(test.agg, 'x')} FILTER (WHERE ${where(at)}) AS ${name(at)}`;
    const when = (value: string) => `CASE WHEN ${where(at)} THEN ${value} END`;
    const value = test.agg === 'count' ? `count(${when('1')})` : aggSql(test.agg, when('x'));
    return `${value} AS ${name(at)}`;
  };
  return `SELECT r, count(*) AS n, ${shown.map(cell).join(', ')} FROM (${rows}) GROUP BY ALL ${order}`;
}
/** The spread's values, the most rows first: `limit` of them and how many
 *  there are, as the editor's line and the build would read them. */
const valuesSql = (from: string, spread: Spread, filter: string | null, limit: number) =>
  `SELECT s, c, count(*) OVER () AS values FROM (SELECT s, count(*) AS c FROM (${kept(from, [[spreadSql(spread), 's']], filter)}) GROUP BY ALL) ORDER BY c DESC, s NULLS LAST LIMIT ${limit}`;

type Bridge = { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array> };
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __pivotLog?: string[];
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: { views: { id: number; current: boolean; error?: boolean }[]; tasks: unknown[] };
  __tychoWorkbench?: { status?: string | null; ingest?: string | null };
};
/** The app's `CREATE`s and its page reads, whole, into `__pivotLog` (an
 *  init script, in place before the app). */
function logSql(): void {
  const g = globalThis as unknown as { __tychoBridge?: Bridge; __pivotLog: string[] };
  g.__pivotLog = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        const sql = args[0];
        if (args[1] < 900_000 && (/^CREATE TABLE tycho_view\./.test(sql) || / >= \d+ AND \S+ < \d+ ORDER BY /.test(sql))) g.__pivotLog.push(sql);
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}

let nextId = 950_000;
interface Sent {
  ms: number;
  error: { name: string; message: string } | null;
}
/** `sql` sent through the bridge, timed in the page. One with no answer in
 *  `LONG` answers as an error named `Hung` (a wedged worker sends none),
 *  and the page isn't asked again: its file's run ends there, said. */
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
  const { error } = await send(page, `SELECT error('pivots-read:' || coalesce((${sql})::VARCHAR, '') || ':pivots-end')`);
  const value = error?.message.match(/pivots-read:([\s\S]*?):pivots-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read: ${error?.message.slice(0, 300) ?? 'it answered'}`);
  return value;
}
const counted = async (page: Page) => Number(await read(page, `SELECT ${COUNTED}`)) / MIB;
const must = async (page: Page, sql: string) => {
  const { error } = await send(page, sql);
  if (error) throw new Error(`${sql.slice(0, 60)}: ${error.message.split('\n')[0]}`);
};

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

interface Opened {
  context: BrowserContext;
  page: Page;
  /** The relation a grouping reads, and a page read of its middle. */
  from: string;
  pageSql: string;
  rows: number;
  openSeconds: number;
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
  await command(page, `group ${data.few}`);
  await idle(page);
  const log = await page.evaluate(() => (globalThis as CheckGlobal).__pivotLog!);
  const from = log.findLast((sql) => sql.startsWith('CREATE TABLE'))?.match(/, true AS k FROM ([\s\S]+?)\)\) GROUP BY ALL/)?.[1];
  if (!from) throw new Error(`couldn't read the grouping's relation from the app's CREATE: ${log.findLast((sql) => sql.startsWith('CREATE TABLE'))?.slice(0, 300)}`);
  await command(page, 'undo');
  await idle(page);
  const left = await read(page, "SELECT count(*) FROM duckdb_tables() WHERE database_name = 'tycho_view' AND table_name LIKE 'g%'");
  const rows = Number(await read(page, `SELECT count(*) FROM ${from}`));
  // The app's page read, moved to the file's middle.
  const first = log.find((sql) => !sql.startsWith('CREATE TABLE'));
  const bounds = first?.match(/ >= (\d+) AND (\S+) < (\d+) ORDER BY /);
  if (!first || !bounds) throw new Error("couldn't find the app's page read");
  const size = Number(bounds[3]) - Number(bounds[1]);
  const middle = Math.floor(rows / 2 / size) * size;
  const pageSql = first.replace(/ >= \d+ AND (\S+) < \d+ ORDER BY /, ` >= ${middle} AND $1 < ${middle + size} ORDER BY `);
  console.log(`  opened in ${openSeconds.toFixed(1)} s, ${rows.toLocaleString('en-US')} rows; reads ${from.slice(0, 100)}${left === '0' ? '' : `; ${left} grouping tables left after undo`}`);
  return { context, page, from, pageSql, rows, openSeconds };
}

const median = (values: number[]) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted.length ? sorted[Math.floor(sorted.length / 2)]! : NaN;
};
const HUNG = Symbol('hung');
async function build(page: Page, sql: string): Promise<Sent | typeof HUNG> {
  const answer = await send(page, sql, true);
  return answer.error?.name === 'Hung' ? HUNG : answer;
}
const outcomeOf = (answer: Sent | typeof HUNG) =>
  answer === HUNG
    ? 'hung'
    : !answer.error
      ? 'stored'
      : answer.error.name === 'EngineStopped'
        ? 'stopped'
        : /Out of Memory Error/.test(answer.error.message)
          ? 'oom'
          : `error: ${answer.error.message.split('\n')[0]!.slice(0, 160)}`;

const f = (n: number | null | undefined, digits = 0) => (n == null || Number.isNaN(n) ? '–' : n.toFixed(digits)).padStart(7);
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
    const tests = cases(data);
    console.log(`\n${name}: ${tests.length} cases, into ${out}`);
    let opened = await open(browser, data);
    const record = (row: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), file: name, ...row })}\n`);
    try {
      // A page read with nothing building.
      const idleReads: number[] = [];
      for (let n = 0; n < 7; n++) {
        const read = await send(opened.page, opened.pageSql);
        if (read.error) throw new Error(`the page read: ${read.error.message.split('\n')[0]}`);
        idleReads.push(read.ms);
      }
      console.log(`  a page read with nothing building: median ${median(idleReads).toFixed(0)} ms of ${idleReads.length}`);
      record({ what: 'page-idle', ms: idleReads });

      // Each spread's values, read first: timed, then read for the cases.
      const chosen = new Map<string, Chosen & { all: string[] }>();
      for (const spread of [data.spreadMany, data.spreadFew, data.period]) {
        for (const filter of [null, data.filter]) {
          const key = `${spread.name}${filter ? '/filtered' : ''}`;
          const sql = valuesSql(opened.from, spread, filter, READ + 1);
          const times: number[] = [];
          for (let n = 0; n < 3; n++) {
            const sent = await send(opened.page, sql, true);
            if (sent.error) throw new Error(`values of ${key}: ${sent.error.message.split('\n')[0]}`);
            times.push(sent.ms);
          }
          const text = (value: string) => (spread.type === 'date' ? `strftime(${value}, '%Y-%m-%d')` : `CAST(${value} AS VARCHAR)`);
          // NULL as U+001E, the values parted by U+001F: no JSON in this DuckDB.
          const [joined, total] = (
            await read(opened.page, `SELECT coalesce(string_agg(coalesce(${text('s')}, chr(30)), chr(31) ORDER BY c DESC, s NULLS LAST) || chr(29) || any_value(values), '') FROM (${sql})`)
          ).split('\u001d');
          // No row in view: nothing to spread, and a case over it would time another table.
          if (!joined || total === undefined) throw new Error(`${key} has no values in the rows in view: its cases can't be built`);
          const json = { v: joined.split('\u001f').map((value) => (value === '\u001e' ? null : value)), values: Number(total) };
          const nulls = json.v.includes(null);
          // Whether NULL is among the first 101 or not, it is a column if any row has it.
          const anyNull = nulls || (await read(opened.page, `SELECT count(*) FROM (${kept(opened.from, [[spreadSql(spread), 's']], filter)}) WHERE s IS NULL`)) !== '0';
          const all = json.v.filter((value): value is string => value !== null).map((value) => literal(value, spread.type));
          if (spread === data.spreadFew && json.values - (anyNull ? 1 : 0) > READ) throw new Error(`${key} has more than ${READ} values: it isn't a spread of few, and its cases would fold some into "Other"`);
          chosen.set(key, { all, literals: all, values: json.values - (anyNull ? 1 : 0), nulls: anyNull });
          console.log(`  values ${key.padEnd(28)} ${String(json.values).padStart(8)} values${anyNull ? ' (NULL one)' : ''}, read in ${times.map((ms) => ms.toFixed(0)).join(', ')} ms`);
          record({ what: 'values', spread: key, values: json.values, nulls: anyNull, ms: times });
        }
      }
      // The same read of the row key of many values, the worst a spread could be.
      {
        const worst: Spread = { name: data.many, column: data.many, type: 'text' };
        const sent = await send(opened.page, valuesSql(opened.from, worst, null, READ + 1), true);
        if (sent.error?.name === 'Hung') throw new Error(`values of ${data.many}: ${sent.error.message}`);
        console.log(`  values ${`${data.many} (the many-valued key)`.padEnd(28)} read in ${sent.ms.toFixed(0)} ms${sent.error ? `: ${sent.error.message.split('\n')[0]}` : ''}`);
        record({ what: 'values', spread: data.many, ms: [sent.ms], error: sent.error?.message.split('\n')[0] });
      }

      // How many row keys there are, the other half of a pivot's size
      // (its peak follows its rows × its columns): exact, DuckDB's
      // estimate, and the estimate read in the values' own pass.
      for (const row of [data.few, data.many]) {
        const rows = kept(opened.from, [[quote(row), 'r'], [spreadSql(data.spreadMany), 's']], null);
        const timed: string[] = [];
        for (const [what, sql] of [
          ['exact', `SELECT count(DISTINCT r) FROM (${rows})`],
          ['approx', `SELECT approx_count_distinct(r) FROM (${rows})`],
          ['with the values', `WITH v AS (SELECT s, count(*) AS c, approx_count_distinct(r) AS keys FROM (${rows}) GROUP BY ALL) SELECT s, c, count(*) OVER () AS values, max(keys) OVER () AS most FROM v ORDER BY c DESC, s NULLS LAST LIMIT ${READ + 1}`],
        ] as const) {
          const sent = await send(opened.page, sql, true);
          if (sent.error?.name === 'Hung') throw new Error(`row keys of ${row}: ${sent.error.message}`);
          timed.push(`${what} ${sent.error ? sent.error.message.split('\n')[0]!.slice(0, 60) : `${sent.ms.toFixed(0)} ms`}`);
        }
        console.log(`  row keys of ${row.padEnd(22)} ${timed.join(', ')}`);
        record({ what: 'keys', row, timed });
      }

      console.log(`  ${'case'.padEnd(46)} outcome   secs  polled  before    peak    over    kept  page ms (med, max, n)  rows × cols`);
      // Each pivot's first form's hash: another form of it must store the same.
      const hashes = new Map<string, string>();
      for (const test of tests) {
        const picked = test.spread ? chosen.get(`${test.spread.name}${test.filtered ? '/filtered' : ''}`)! : null;
        const use = picked ? { ...picked, literals: picked.all.slice(0, test.columns) } : null;
        const sql = `CREATE TABLE ${TABLE} AS ${pivotSql(data, opened.from, test, use)}`;
        const line: Record<string, unknown> = { what: 'case', case: test.name, sqlBytes: sql.length };
        let outcome = 'stored';
        let broken = false;
        let [seconds, polled, before, peak, kept, shape] = [NaN, NaN, NaN, NaN, NaN, ''];
        const reads: number[] = [];
        let note = '';
        try {
          for (const pass of passes) {
            before = await counted(opened.page);
            const readings: number[] = [];
            let going = pass === 'polled';
            const poller = (async () => {
              while (going) {
                const sent = Date.now();
                const reading = await counted(opened.page).catch(() => null);
                if (reading !== null) readings.push(reading);
                const wait = every - (Date.now() - sent);
                // wait: fixed, a reading every `every` ms
                if (wait > 0) await new Promise((done) => setTimeout(done, wait));
              }
            })();
            const pager = (async () => {
              while (going) {
                // wait: fixed, a page read every second beside the pivot
                await new Promise((done) => setTimeout(done, 1000));
                if (!going) break;
                const sent = await send(opened.page, opened.pageSql).catch(() => null);
                if (sent && !sent.error && going) reads.push(sent.ms);
              }
            })();
            const answer = await build(opened.page, sql);
            going = false;
            if (answer !== HUNG) await Promise.all([poller, pager]);
            outcome = outcomeOf(answer);
            if (answer !== HUNG) {
              if (pass === 'timed') seconds = answer.ms / 1000;
              else polled = answer.ms / 1000;
            }
            if (pass === 'polled') peak = Math.max(before, ...readings);
            if (outcome !== 'stored') {
              broken = true;
              break;
            }
            const [rowsStored, n, hash, columnsStored] = (
              await read(
                opened.page,
                `SELECT count(*) || ' ' || sum(n) || ' ' || bit_xor(hash(t)) || ' ' || (SELECT count(*) FROM duckdb_columns() WHERE database_name = 'tycho_view' AND table_name = 'pivot_bench') FROM ${TABLE} t`,
              )
            ).split(' ');
            const facts = { rows: Number(rowsStored), n: Number(n), hash: hash!, columns: Number(columnsStored) };
            shape = `${facts.rows.toLocaleString('en-US')} × ${facts.columns}`;
            line.rows = facts.rows;
            line.columns = facts.columns;
            // Its counts sum to the rows in view, read by a query that
            // shares nothing with the pivot's.
            const inView = Number(await read(opened.page, `SELECT count(*) FROM ${opened.from}${test.filtered ? ` WHERE ${data.filter}` : ''}`));
            if (Number(facts.n) !== inView) note += ` COUNTS ${facts.n} of ${inView}`;
            // Counts are whole numbers: every form's table is the same.
            // A sum's or a median's last digits may differ by the order
            // its rows were read in, so those aren't compared.
            if (test.agg === 'count' || test.agg === 'distinct') {
              const pivot = test.name.slice(0, test.name.lastIndexOf('/'));
              const first = hashes.get(pivot);
              if (first === undefined) hashes.set(pivot, facts.hash);
              else if (first !== facts.hash) note += ' DIFFERS from its first form';
            }
            await must(opened.page, 'CHECKPOINT tycho_view');
            kept = (await counted(opened.page)) - before;
            await must(opened.page, `DROP TABLE IF EXISTS ${TABLE}`);
            await must(opened.page, 'CHECKPOINT tycho_view');
          }
        } catch (error) {
          outcome = `error: ${error instanceof Error ? error.message.split('\n')[0]!.slice(0, 160) : String(error)}`;
          broken = true;
        }
        if (note) failures++;
        Object.assign(line, { outcome, seconds, polled, before, peak, over: peak - before, kept, pageMs: reads, note: note.trim() || undefined });
        record(line);
        console.log(
          `  ${test.name.padEnd(46)} ${outcome.slice(0, 7).padEnd(7)} ${f(seconds, 2)} ${f(polled, 2)} ${f(before)} ${f(peak)} ${f(peak - before)} ${f(kept)}  ${reads.length ? `${median(reads).toFixed(0)}, ${Math.max(...reads).toFixed(0)}, ${reads.length}` : '–'}`.padEnd(120) +
            `  ${shape}${note}${outcome.startsWith('error') ? `  ${outcome}` : ''}`,
        );
        if (broken) {
          // A fresh page: nothing of a failed build under the next case.
          await opened.context.close().catch(() => {});
          opened = await open(browser, data);
        }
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
console.log(failures ? `\nFAIL: ${failures} (a case that stored a table that isn't the pivot, or a file's run that ended early)` : '\ndone');
process.exit(failures ? 1 : 0);
