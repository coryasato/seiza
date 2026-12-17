// A grouped or pivoted view's totals, timed: the totals row's SQL read two
// ways, each beside its view's own build, with its peak in DuckDB's memory.
// The measurement the totals row's SQL and when it runs are decided from
// (`docs/DECISIONS.md`, "Scope"). By hand, in Chromium, on the release
// build. It judges nothing but that the two ways agree where both apply:
// it prints each run, and the verdict is read from them.
//
// The SQL is written here, by hand, in the shapes a grouping's is
// (`crate/src/group.rs`: the rows in view through the profile's `CASE`; a
// pivot "group, then spread"; "Show all rows"' `EXISTS`), since the crate
// has no totals yet; its own SQL is checked by `just tycho group-check`.
//
// Per file, in one page opened as a visitor's (a CSV read into its tables),
// each view built as a background `CREATE` in `tycho_view` (its seconds,
// then its peak), and over it:
// - `rows`: the grouping with no keys over the rows in view (a pivot's:
//   its spread, no row keys), one row;
// - `folded`: the same totals read from the stored table (`sum` of the
//   counts and sums, `min`, `max`), where a summary allows it: a count's
//   and a sum's, never a median's or a distinct count's;
// - under a filter typed in the grouped view (its key at or below its median
//   key, about half the groups): `rows` over the condition "Show all rows"
//   reads (`exists`: the grouping again in an `EXISTS`), the same rows
//   matched against the stored table instead (`stored`), the rows joined
//   to the stored table's kept keys (`semi`: a `SEMI JOIN`, its hash over
//   those groups alone, no `CASE`), and `folded` with the filter on the
//   stored table.
// Each statement is timed alone three times (the median printed), then
// once with DuckDB's counted memory polled every `--every` ms.
//
// Each run is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/totals.ts [url] [--files gcat,gcat-csv,x3,x27,x6csv]
//        [--only <regex of case names>] [--forms exists,stored,semi,folded] [--every ms] [--out file]
// `--forms` runs the filtered cases alone, in the forms named.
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
const only = flag('only') ? new RegExp(flag('only')!) : null;
const forms = list('forms');
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `totals-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
if (!Number.isInteger(every) || every < 50) {
  console.error('--every takes whole ms from 50');
  process.exit(2);
}
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();
const VIEW = 'tycho_view.totals_bench';
/** A pivot's columns at most: `group.rs`'s `ACROSS_CAP`. */
const CAP = 24;

type Agg = 'count' | 'sum' | 'median' | 'distinct';
interface Spread {
  name: string;
  column: string;
  type: 'text' | 'number';
}
interface Dataset {
  file: string;
  few: string;
  many: string;
  /** A row key beside the spread of few values, where `few` is that spread. */
  fewOther: string;
  spreadFew: Spread;
  spreadMany: Spread;
  x: string;
  d: string;
}
const ASTEROIDS: Omit<Dataset, 'file'> = {
  few: 'class',
  many: 'pdes',
  fewOther: 'neo',
  spreadFew: { name: 'class', column: 'class', type: 'text' },
  spreadMany: { name: 'n_obs_used', column: 'n_obs_used', type: 'number' },
  x: 'H',
  d: 'last_obs',
};
const GCAT: Omit<Dataset, 'file'> = {
  few: 'country',
  many: 'jcat',
  fewOther: 'country',
  spreadFew: { name: 'orbit', column: 'orbit', type: 'text' },
  spreadMany: { name: 'vehicle', column: 'vehicle', type: 'text' },
  x: 'mass_kg',
  d: 'owner',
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
  agg: Agg;
  /** Under a filter typed in the grouped view too. */
  filtered: boolean;
}
function cases(data: Dataset): Case[] {
  const all: Case[] = [];
  for (const row of ['few', 'many'] as const)
    for (const spread of [null, data.spreadFew, data.spreadMany])
      for (const agg of ['count', 'sum', 'median', 'distinct'] as const) {
        const key = spread === data.spreadFew && row === 'few' ? data.fewOther : data[row];
        all.push({
          name: `${row}/${spread ? `${spread.name}@${spread === data.spreadFew ? 'all' : CAP}` : 'none'}/${agg}`,
          row: key,
          spread,
          agg,
          filtered: agg === 'count' || agg === 'median',
        });
      }
  return all.filter((test) => !only || only.test(test.name));
}

const quote = (name: string) => `"${name.replaceAll('"', '""')}"`;
const literal = (value: string, type: Spread['type']) => (type === 'number' ? value : `'${value.replaceAll("'", "''")}'`);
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
  other: boolean;
  nulls: boolean;
}
/** Each column's number, `j`: the values in order, then "Other", then NULL. */
function numbered(chosen: Chosen): { j: string; shown: number[] } {
  const { literals } = chosen;
  const [otherAt, nullAt] = [literals.length, literals.length + 1];
  const j = `CASE WHEN s IS NULL THEN ${nullAt} ${literals.map((value, at) => `WHEN s = ${value} THEN ${at}`).join(' ')} ELSE ${otherAt} END`;
  return { j, shown: [...literals.map((_, at) => at), ...(chosen.other ? [otherAt] : []), ...(chosen.nulls ? [nullAt] : [])] };
}
const cellOf = (agg: Agg, at: number, name: string) => {
  const value = `any_value(${agg === 'count' ? 'n' : 'v'}) FILTER (WHERE j = ${at})`;
  return `${agg === 'count' || agg === 'distinct' ? `coalesce(${value}, 0)` : value} AS ${name}`;
};

/** The view's `SELECT`: the grouping, or the pivot "group, then spread". */
function viewSql(data: Dataset, from: string, test: Case, chosen: Chosen | null): string {
  const operand = test.agg === 'distinct' ? data.d : data.x;
  const columns: [string, string][] = [[quote(test.row), 'r']];
  if (test.spread) columns.push([quote(test.spread.column), 's']);
  if (test.agg !== 'count') columns.push([quote(operand), 'x']);
  const rows = kept(from, columns, null);
  const order = 'ORDER BY n DESC, r NULLS LAST';
  if (!test.spread || !chosen) {
    const value = test.agg === 'count' ? '' : `, ${aggSql(test.agg, 'x')} AS v`;
    return `SELECT r, count(*) AS n${value} FROM (${rows}) GROUP BY ALL ${order}`;
  }
  const { j, shown } = numbered(chosen);
  const value = test.agg === 'count' ? '' : `, ${aggSql(test.agg, 'x')} AS v`;
  const grouped = `SELECT r, ${j} AS j, count(*) AS n${value} FROM (${rows}) GROUP BY ALL`;
  return `WITH g AS (${grouped}) SELECT r, CAST(sum(n) AS BIGINT) AS n, ${shown.map((at, i) => cellOf(test.agg, at, `c${i}`)).join(', ')} FROM g GROUP BY ALL ${order}`;
}

/** The totals from the rows: the same `SELECT` with no row key, over the
 *  rows `filter` keeps (a condition on the source's rows). */
function rowsTotalsSql(data: Dataset, from: string, test: Case, chosen: Chosen | null, filter: string | null, semi: string | null = null): string {
  const operand = test.agg === 'distinct' ? data.d : data.x;
  const columns: [string, string][] = [];
  if (test.spread) columns.push([quote(test.spread.column), 's']);
  if (test.agg !== 'count') columns.push([quote(operand), 'x']);
  // A count over no column still needs one read: the key's; a semi join's, its key.
  if (!columns.length || semi) columns.push([quote(test.row), 'r']);
  // `semi`: the rows of the groups the stored table keeps under it, as a
  // semi join on the key, its hash built over the kept groups alone.
  const rows = semi
    ? `SELECT ${columns.map(([, alias]) => `t.${alias}`).join(', ')} FROM (${kept(from, columns, null)}) t SEMI JOIN (SELECT r FROM ${VIEW} WHERE ${semi}) tycho_g ON t.r IS NOT DISTINCT FROM tycho_g.r`
    : kept(from, columns, filter);
  if (!test.spread || !chosen) {
    const value = test.agg === 'count' ? '' : `, ${aggSql(test.agg, 'x')} AS v`;
    return `SELECT count(*) AS n${value} FROM (${rows})`;
  }
  const { j, shown } = numbered(chosen);
  const value = test.agg === 'count' ? '' : `, ${aggSql(test.agg, 'x')} AS v`;
  const grouped = `SELECT ${j} AS j, count(*) AS n${value} FROM (${rows}) GROUP BY ALL`;
  return `WITH g AS (${grouped}) SELECT CAST(sum(n) AS BIGINT) AS n, ${shown.map((at, i) => cellOf(test.agg, at, `c${i}`)).join(', ')} FROM g`;
}
/** The totals folded from the stored table, under `where` on it: none for a
 *  median's or a distinct count's. */
function foldedSql(test: Case, chosen: Chosen | null, where: string | null): string | null {
  if (test.agg === 'median' || test.agg === 'distinct') return null;
  const cells = chosen ? numbered(chosen).shown.map((_, i) => `sum(c${i}) AS c${i}`) : test.agg === 'sum' ? ['sum(v) AS v'] : [];
  return `SELECT CAST(sum(n) AS BIGINT) AS n${cells.length ? `, ${cells.join(', ')}` : ''} FROM ${VIEW}${where ? ` WHERE ${where}` : ''}`;
}
/** "Show all rows"' condition (`Grouping::all_rows_sql`): the grouping
 *  again in an `EXISTS`, its filter on the grouped rows, the key matched
 *  `IS NOT DISTINCT FROM`. */
const existsCondition = (from: string, test: Case, where: string) =>
  `EXISTS (SELECT 1 FROM (SELECT r FROM (SELECT *, CASE WHEN ${where} THEN true ELSE false END AS kk FROM (SELECT r, count(*) AS n FROM (${kept(from, [[quote(test.row), 'r']], null)}) GROUP BY ALL)) WHERE kk) tycho_g WHERE tycho_g.r IS NOT DISTINCT FROM ${quote(test.row)})`;
/** The same rows, matched against the stored table. */
const storedCondition = (test: Case, where: string) => `EXISTS (SELECT 1 FROM ${VIEW} tycho_g WHERE (${where}) AND tycho_g.r IS NOT DISTINCT FROM ${quote(test.row)})`;
/** The spread's values, the most rows first: `limit` of them and how many there are. */
const valuesSql = (from: string, spread: Spread, limit: number) =>
  `SELECT s, c, count(*) OVER () AS values FROM (SELECT s, count(*) AS c FROM (${kept(from, [[quote(spread.column), 's']], null)}) GROUP BY ALL) ORDER BY c DESC, s NULLS LAST LIMIT ${limit}`;

type Bridge = { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array> };
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __totalsLog?: string[];
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: { views: { id: number; current: boolean; error?: boolean }[]; tasks: unknown[] };
  __tychoWorkbench?: { status?: string | null; ingest?: string | null };
};
/** The app's `CREATE`s, whole, into `__totalsLog` (an init script, in place before the app). */
function logSql(): void {
  const g = globalThis as unknown as { __tychoBridge?: Bridge; __totalsLog: string[] };
  g.__totalsLog = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        if (args[1] < 900_000 && /^CREATE TABLE tycho_view\./.test(args[0])) g.__totalsLog.push(args[0]);
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}

let nextId = 960_000;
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
  const { error } = await send(page, `SELECT error('totals-read:' || coalesce((${sql})::VARCHAR, '') || ':totals-end')`);
  const value = error?.message.match(/totals-read:([\s\S]*?):totals-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read: ${error?.message.slice(0, 300) ?? 'it answered'}`);
  return value;
}
/** A one-row result, every column as text (NULL as `NULL`), joined by `|`. */
const row = async (page: Page, sql: string) => {
  const text = await read(page, `SELECT CAST(t AS VARCHAR) FROM (${sql}) t`);
  return [...text.matchAll(/: ([^,}]*)/g)].map((match) => match[1]!.trim()).join('|');
};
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
  // wait: to convert (the bar detached, or the command's answer shown)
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
  // wait: to convert (the asked work under way: its task listed)
  await page.waitForTimeout(500);
  await page.waitForFunction(new Function(`return !(${busy.toString()})()`) as () => boolean, null, { timeout: LONG, polling: 100 });
  // wait: to convert (what is read next: the table drawn at rest)
  await page.waitForTimeout(1500);
}

interface Opened {
  context: BrowserContext;
  page: Page;
  from: string;
  rows: number;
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
  const log = await page.evaluate(() => (globalThis as CheckGlobal).__totalsLog!);
  const from = log.findLast((sql) => sql.startsWith('CREATE TABLE'))?.match(/, true AS k FROM ([\s\S]+?)\)\) GROUP BY ALL/)?.[1];
  if (!from) throw new Error(`couldn't read the grouping's relation from the app's CREATE: ${log.findLast((sql) => sql.startsWith('CREATE TABLE'))?.slice(0, 300)}`);
  await command(page, 'undo');
  await idle(page);
  const rows = Number(await read(page, `SELECT count(*) FROM ${from}`));
  console.log(`  opened in ${openSeconds.toFixed(1)} s, ${rows.toLocaleString('en-US')} rows; reads ${from.slice(0, 100)}`);
  return { context, page, from, rows };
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
async function timed(page: Page, sql: string, times: number, cleanup?: () => Promise<void>): Promise<Timed> {
  const ms: number[] = [];
  for (let n = 0; n < times; n++) {
    const answer = await send(page, sql, true);
    if (answer.error) throw new Error(errorText(answer));
    ms.push(answer.ms);
    if (cleanup) await cleanup();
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
      // wait: poll
      if (wait > 0) await new Promise((done) => setTimeout(done, wait));
    }
  })();
  const answer = await send(page, sql, true);
  going = false;
  await poller;
  if (answer.error) throw new Error(errorText(answer));
  return { ms, before, peak: Math.max(before, ...readings) };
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
    const tests = cases(data);
    console.log(`\n${name}: ${tests.length} cases, into ${out}`);
    let opened = await open(browser, data);
    const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), file: name, ...line })}\n`);
    try {
      // Each spread's values, as the pivot reads them: the most rows first, at most `CAP`.
      const chosen = new Map<string, Chosen>();
      for (const spread of [data.spreadFew, data.spreadMany]) {
        const text = `SELECT coalesce(string_agg(coalesce(CAST(s AS VARCHAR), chr(30)), chr(31) ORDER BY c DESC, s NULLS LAST) || chr(29) || any_value(values), '') FROM (${valuesSql(opened.from, spread, CAP + 1)})`;
        const [joined, total] = (await read(opened.page, text)).split('\u001d');
        if (!joined || total === undefined) throw new Error(`${spread.name} has no values in the rows in view`);
        const values = joined.split('\u001f').map((value) => (value === '\u001e' ? null : value));
        const nulls = (await read(opened.page, `SELECT count(*) FROM (${kept(opened.from, [[quote(spread.column), 's']], null)}) WHERE s IS NULL`)) !== '0';
        const named = values.filter((value): value is string => value !== null).slice(0, CAP);
        const literals = named.map((value) => literal(value, spread.type));
        chosen.set(spread.name, { literals, other: Number(total) - (nulls ? 1 : 0) > literals.length, nulls });
        console.log(`  values of ${spread.name}: ${total}${nulls ? ' (NULL one)' : ''}, ${literals.length} columns`);
      }

      console.log(
        `  ${'case'.padEnd(34)} ${'what'.padEnd(16)} ${'ms'.padStart(8)} ${'of view'.padStart(8)} ${'before'.padStart(8)} ${'peak'.padStart(8)} ${'over'.padStart(8)}  rows/groups`,
      );
      for (const test of tests) {
        const use = test.spread ? chosen.get(test.spread.name)! : null;
        const line = (what: string, at: Timed | null, view: number, note = '') => {
          const ms = at ? median(at.ms) : NaN;
          record({ what, case: test.name, ms: at?.ms, before: at?.before, peak: at?.peak, viewMs: view, note: note || undefined });
          console.log(
            `  ${test.name.padEnd(34)} ${what.padEnd(16)} ${f(ms)} ${what === 'view' ? f(NaN) : `${f((ms / view) * 100, 1).trimStart().padStart(7)}%`} ${f(at?.before)} ${f(at?.peak)} ${f(at ? at.peak - at.before : NaN)}  ${note}`,
          );
        };
        try {
          await must(opened.page, `DROP TABLE IF EXISTS ${VIEW}`);
          const create = `CREATE TABLE ${VIEW} AS ${viewSql(data, opened.from, test, use)}`;
          const drop = async () => {
            await must(opened.page, `DROP TABLE IF EXISTS ${VIEW}`);
            await must(opened.page, 'CHECKPOINT tycho_view');
          };
          // The view's build, as it's stored: once timed alone, once polled.
          const view = await timed(opened.page, create, 1, drop);
          const viewMs = median(view.ms);
          const groups = Number(await read(opened.page, `SELECT count(*) FROM ${VIEW}`));
          line('view', view, viewMs, `${groups.toLocaleString('en-US')} groups`);

          const rowsSql = rowsTotalsSql(data, opened.from, test, use, null);
          if (forms && !test.filtered) {
            await drop();
            continue;
          }
          const fromRows = forms ? null : await timed(opened.page, rowsSql, 3);
          const rowsAnswer = await row(opened.page, rowsSql);
          let note = rowsAnswer.split('|')[0] === String(opened.rows) ? '' : ` COUNT ${rowsAnswer.split('|')[0]} of ${opened.rows}`;
          if (fromRows) line('rows', fromRows, viewMs, note.trim());
          if (note) failures++;
          const folded = forms ? null : foldedSql(test, use, null);
          if (folded) {
            const at = await timed(opened.page, folded, 3);
            const answer = await row(opened.page, folded);
            // Counts are whole: the two agree exactly; a sum to its last digits.
            const agree = test.agg === 'count' ? answer === rowsAnswer : answer.split('|').every((cell, i) => {
                    // A NULL cell (a sum of no rows) is NULL both ways.
                    const other = rowsAnswer.split('|')[i]!;
                    return cell === other || Math.abs(Number(cell) - Number(other)) <= 1e-6 * Math.abs(Number(cell)) + 1e-6;
                  });
            if (!agree) failures++;
            line('folded', at, viewMs, agree ? '' : `DIFFERS: ${answer.slice(0, 80)} against ${rowsAnswer.slice(0, 80)}`);
          }

          if (test.filtered) {
            // About half the groups: their key at or below the median key.
            const middle = await read(opened.page, `SELECT quantile_disc(r, 0.5) FROM ${VIEW} WHERE r IS NOT NULL`);
            const where = `r <= '${middle.replaceAll("'", "''")}'`;
            const shown = Number(await read(opened.page, `SELECT count(*) FROM ${VIEW} WHERE ${where}`));
            const inGroups = await read(opened.page, `SELECT CAST(sum(n) AS BIGINT) FROM ${VIEW} WHERE ${where}`);
            const answers: string[] = [];
            for (const [what, condition] of [
              ['filtered/exists', existsCondition(opened.from, test, where)],
              ['filtered/stored', storedCondition(test, where)],
              ['filtered/semi', null],
            ] as const) {
              if (forms && !forms.includes(what.slice('filtered/'.length))) continue;
              const sql = condition === null ? rowsTotalsSql(data, opened.from, test, use, null, where) : rowsTotalsSql(data, opened.from, test, use, condition);
              const at = await timed(opened.page, sql, 3);
              const answer = await row(opened.page, sql);
              answers.push(answer);
              note = answer.split('|')[0] === inGroups ? '' : ` COUNT ${answer.split('|')[0]} of ${inGroups}`;
              if (note) failures++;
              line(what, at, viewMs, `${shown.toLocaleString('en-US')} of ${groups.toLocaleString('en-US')} groups${note}`);
            }
            if (answers.some((answer) => answer !== answers[0])) {
              failures++;
              console.log(`    DIFFERS between the filtered forms: ${answers.map((answer) => answer.slice(0, 60)).join(' / ')}`);
            }
            const foldedFiltered = foldedSql(test, use, where);
            if (foldedFiltered && (!forms || forms.includes('folded'))) line('filtered/folded', await timed(opened.page, foldedFiltered, 3), viewMs);
          }
          await drop();
        } catch (error) {
          failures++;
          const message = error instanceof Error ? error.message.split('\n')[0]!.slice(0, 200) : String(error);
          record({ what: 'error', case: test.name, message });
          console.log(`  ${test.name.padEnd(34)} ${message}`);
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
console.log(failures ? `\nFAIL: ${failures} (two ways' totals that differ, a count that isn't the rows', or a file's run that ended early)` : '\ndone');
process.exit(failures ? 1 : 0);
