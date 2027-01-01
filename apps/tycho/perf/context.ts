// The clipboard and agent routes through the page, in Chromium, Firefox, and
// WebKit: the context a visitor copies (from Share and from a sentence's
// answer) read back from the clipboard and held to what is known of the
// file without the page (its columns, types, and footer read on native
// DuckDB, its cells, the instructions' committed text), what comes back
// (every example in the instructions, typed as an agent types, set by
// script, and pasted), what an agent reads back, the instructions' two
// files, and an address over an open file in each of the page's states.
// The clipboard's write is stubbed by an init script (kept, or refused as
// a step asks), as `command.ts` and `export.ts` do; the bridge's queries
// are counted there, and held while a step asks (a CSV mid-load, a sort's
// copy building, DuckDB stopped), so a press's queries can be heard.
//
// Throughout: every request each page makes is heard; on the strict page
// none leaves its origin, and on a release build none starts before the
// first frame but the first-paint set (`smoke.ts`' list, Chromium alone,
// as `smoke` reads it); the page never requests `/llms.txt` or
// `/llms-actions.json`; no console error.
//
// Scenarios (`--only`, all by default):
// - `copy`: GCAT. Share's "Copy context": its first line names the page's
//   `/llms.txt`; its fixed half the served instructions without the
//   agent's section; the file's name, kind, and rows; each column's number,
//   name, and type against native DuckDB's, and a number's, date's, or
//   timestamp's range and null count against the footer's (none where a row
//   group records no end: `apogee_km`); no cell text of the file anywhere
//   in its JSON; the confirmation. "Copy context with sample rows": the
//   same JSON with "sample" (5 rows, the shown columns, each text cell the
//   file's own) and a profiled column's "common", and nothing more; its
//   line and the live region. The clipboard refused: its words in red,
//   nothing kept.
// - `csv`: an orders CSV written here: no range, its confirmation saying
//   none is in it; two profiles read, then their ranges (a number's and a
//   date's) against the file's; a value past 120 characters cut in the
//   sample rows.
// - `hostile`: `data/fixtures-src/hostile_names.csv`: every name back as
//   itself through the JSON, the text still parsing, no hidden or
//   direction character bare in it; a reply naming its 307-character
//   column cut at 60 in double quotes; `top`'s values cut too.
// - `wide`: a CSV of 1,000 columns: 200 listed, "more_columns": 800, the
//   confirmation's "200 of 1,000 columns".
// - `views`: GCAT grouped and pivoted: "its_columns", the spread's labels
//   left out of the plain copy and in the copy with sample rows, its line
//   saying so; then "Show all rows" over a grouping's filter, the
//   preview's line of what the view holds saying the filter, typed and
//   pasted.
// - `busy`: a press while a CSV loads ("loading", rows so far), while a
//   sort's copy builds under a haze (no row loaded yet), and with DuckDB
//   stopped: each answered, no query sent by it.
// - `sentence`: with no file, a sentence in the first screen's box answered
//   by its line, the link to `/llms.txt` beside it, before React loads and
//   after; with one, the sentence's block before Enter and after it, its
//   Copy context copying the plain context alone, its confirmation in the
//   line's place and said once.
// - `examples`: every example in `/llms.txt`, on an orders CSV, three
//   passes in a fresh page each: typed by keys, set by script with its
//   input event, and pasted, each then Enter: answered (the kept answer
//   names it), never refused, and ending in the view it names; an example
//   this script doesn't know fails it.
// - `back`: an action from a context pasted after a column was hidden and
//   the view switched; a column's number named in the preview before
//   Enter, refused after a `read` moved the columns and in a file opened
//   since; `clear all` first on a view with nothing to clear; a grouping,
//   then an action on the file's columns run in its source; `clear all`
//   then `top`, and then `duplicates`, pasted over a filter: answered as
//   of the file's rows, the view left cleared, `undo` taking the clear
//   back; the clipboard trial's order (a filter, a question, an action for
//   the whole file), the preview's line of what the view holds read
//   before each Enter, typed and pasted, and after `clear filters`; a
//   fenced reply and several commands in one line refused; each thing an action can't
//   do refused in the words the instructions quote; `export` and `sql`
//   among other steps refused whole, nothing run.
// - `agent`: the kept answer read with the bar and the log closed,
//   replaced by the next answer, left by a view switch, cleared by another
//   file; the bar's text selected after an answer; no first-screen box
//   with a file open; a question over no rows answered in the bar; the
//   reply in one live region; a reply that lands later followed (a
//   question out its answer, a filter's count as its log entry says it, a
//   grouping's groups), its region busy until it lands and said once.
// - `files`: `/llms.txt` and `/llms-actions.json` fetched at their paths,
//   byte for byte the committed files (the crate's text, by its test), the
//   head's link and the first screen's naming the path, in both states,
//   the first screen's opening a tab of its own as served and as drawn.
// - `address`: an address typed over the open sample by keys, on the strict
//   page (the switch's ask; Escape keeps the sample, nothing asked of the
//   host; Enter allows, the page remote, the address open) and on the page
//   in its remote state (Context 7's ask: Escape keeps, Enter opens the
//   second address in its place); after each Escape the kept answer says
//   the address wasn't opened, a link's ask in a typed one's place and
//   turned down leaves the typed address's kept answer as it was, and
//   after an address its host has no file at, the probe's refusal, unsaid
//   as the notice says it. The host is
//   this script's own on `127.0.0.1`.
// - `phone`: at 390×760, Share's two items in its drawer and the
//   sentence's Copy context in the bar's sheet.
//
// Usage: node apps/tycho/perf/context.ts [url] [--only copy,csv,…] [--browsers chromium,firefox,webkit] [--port n]
// Against the release build (`just tycho preview`), whose server answers
// the switch as the Worker does (`address`, `files`).

import { createReadStream, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium, firefox, webkit, type Browser, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { num, workbook } from '../data/xlsx_files.ts';
import { panel } from './panels.ts';

const require = createRequire(join(import.meta.dirname, '../data/package.json'));
/** What this check uses of `@duckdb/node-api`, which `data/` installs. */
interface Native {
  runAndReadAll(sql: string): Promise<{ getRows(): unknown[][] }>;
}
const { DuckDBInstance } = require('@duckdb/node-api') as { DuckDBInstance: { create(path: string): Promise<{ connect(): Promise<Native> }> } };

const args = process.argv.slice(2);
const page0 = new URL(args.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const ORIGIN = page0.origin;
const flag = (name: string) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? undefined : args[at + 1];
};
const ALL = ['copy', 'csv', 'hostile', 'wide', 'views', 'busy', 'sentence', 'examples', 'back', 'agent', 'files', 'address', 'phone'];
const SCENARIOS = flag('only')?.split(',') ?? ALL;
for (const name of SCENARIOS) if (!ALL.includes(name)) throw new Error(`no scenario "${name}": ${ALL.join(', ')}`);
/** `--example <regex>`: only the examples it matches, in `examples`. */
const ONLY_EXAMPLE = flag('example') ? new RegExp(flag('example')!) : null;
const BROWSERS = flag('browsers')?.split(',') ?? ['chromium', 'firefox', 'webkit'];
const PORT = Number(flag('port') ?? 4297);
const HOST = `127.0.0.1:${PORT}`;
const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
const WIDE = { width: 1440, height: 900 };
const PHONE = { width: 390, height: 760 };
const benchUrl = (search = '?bench') => {
  const u = new URL(page0);
  u.search = search;
  return u.href;
};

const APP = join(import.meta.dirname, '..');
const GCAT = join(APP, 'data/gcat.parquet');
const HOSTILE = join(APP, 'data/fixtures-src/hostile_names.csv');
const LLMS = readFileSync(join(APP, 'web/public/llms.txt'), 'utf8');
const SCHEMA = readFileSync(join(APP, 'web/public/llms-actions.json'), 'utf8');
/** The first-paint set, as `smoke.ts` holds it. */
const FIRST_PAINT_REQUESTS = [/^\/$/, /^\/index\.html$/, /^\/assets\/index-[\w-]+\.js$/, /^\/assets\/frame-[\w-]+\.css$/, /^\/assets\/tycho_bg-[\w-]+\.wasm$/, /^\/assets\/IBMPlexSans-Regular-[\w-]+\.ttf$/];

/** A `&str` const of the crate's, read from its source, so a reworded
 *  reply fails here by its own name rather than as a mismatch. */
function crateWords(file: string, name: string): string {
  const source = readFileSync(join(APP, 'crate/src', file), 'utf8');
  const found = new RegExp(`(?:pub )?const ${name}: &str =\\s*"((?:[^"\\\\]|\\\\.)*)";`).exec(source);
  if (!found) throw new Error(`no const ${name} in crate/src/${file}`);
  return JSON.parse(`"${found[1]}"`) as string;
}
const OPEN_WORDS = crateWords('command/plan.rs', 'OPEN');
/** What the instructions quote of it: its first sentence alone. */
const OPEN_SAID = crateWords('command/plan.rs', 'OPEN_SAID');
const EXPORT_ALONE = crateWords('command/plan.rs', 'EXPORT_ALONE');
const SQL_FORM = crateWords('command/mod.rs', 'SQL_FORM');
const FIRST_BOX = crateWords('remote.rs', 'FIRST_BOX');
const UNWRITTEN = crateWords('instructions/context.rs', 'UNWRITTEN');
const SENTENCE_HEADING = /heading: "([^"]+)"/.exec(readFileSync(join(APP, 'crate/src/command/plan.rs'), 'utf8'))![1]!;
const SENTENCE_LINE = /context: "([^"]+)"/.exec(readFileSync(join(APP, 'crate/src/command/plan.rs'), 'utf8'))![1]!;

// ------------------------------------------------------------ the files

const dir = mkdtempSync(join(tmpdir(), 'tycho-context-'));
const COUNTRIES = ['PT', 'DE', 'JP', 'IN', 'US', 'FR'];
const CUSTOMERS = ['Ines Okafor', 'Tomas Brandt', 'Mei Tanaka', 'Ravi Shah', 'Lena Fischer', 'Ana Silva', 'Kenji Mori'];
const STATUSES = ['paid', 'refunded', 'pending'];
/** The first row's note: past the context's 120 characters. */
const LONG_NOTE = `a note of ${'very '.repeat(60)}long words`;
interface Order {
  id: number;
  customer: string;
  country: string;
  amount: number | null;
  /** month/day/year, both under 13: read either way. */
  on: string;
  status: string;
  notes: string;
}
function orders(count: number): Order[] {
  return Array.from({ length: count }, (_, i) => {
    const month = (i % 6) + 1;
    const day = (Math.floor(i / 6) % 12) + 1;
    return {
      id: i + 1,
      customer: CUSTOMERS[(i * 5) % CUSTOMERS.length]!,
      country: COUNTRIES[(i * 7) % COUNTRIES.length]!,
      amount: i % 50 === 7 ? null : Math.round(((i * 37) % 2000) * 100 + 1) / 100,
      on: `${String(month).padStart(2, '0')}/${String(day).padStart(2, '0')}/2026`,
      status: STATUSES[i % 3]!,
      notes: i === 0 ? LONG_NOTE : i % 9 === 0 ? 'gift wrap' : i % 4 === 0 ? 'call first' : '',
    };
  });
}
const csvCell = (value: string) => (/[",\n]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value);
const writeOrders = (path: string, rows: Order[]) =>
  writeFileSync(path, 'order_id,customer,country,amount,ordered_on,status,notes\n' + rows.map((o) => [o.id, o.customer, o.country, o.amount ?? '', o.on, o.status, csvCell(o.notes)].join(',')).join('\n') + '\n');
const ORDERS_ROWS = orders(1500);
const ORDERS = join(dir, 'orders.csv');
writeOrders(ORDERS, ORDERS_ROWS);
/** A workbook the examples of `read` for one run on: a column of dates with a
 *  text in it, a fourth row that can name the columns, and a second sheet. */
const BOOK = join(dir, 'book.xlsx');
writeFileSync(BOOK, workbook([
  { name: 'Orders', rows: [['order', 'due'], [1, num(46_000, 'date')], [2, 'TBD'], ['three', num(46_002, 'date')], [4, num(46_003, 'date')]] },
  { name: 'March', rows: [['order'], [5]] },
]));
/** Several 1 MiB chunks: a load a check can hold part way. */
const BIG = join(dir, 'orders-big.csv');
writeOrders(BIG, orders(120_000));
const WIDE_CSV = join(dir, 'wide.csv');
writeFileSync(WIDE_CSV, Array.from({ length: 1000 }, (_, i) => `c${String(i + 1).padStart(4, '0')}`).join(',') + '\n' + [1, 2, 3].map((r) => Array.from({ length: 1000 }, (_, i) => r * 1000 + i).join(',')).join('\n') + '\n');
const OTHER = join(dir, 'other.csv');
writeFileSync(OTHER, 'id,name\n1,a\n2,b\n');

// ---------------------------------------------------------- native DuckDB

const native = await (await DuckDBInstance.create(':memory:')).connect();
const rows = async (sql: string) => (await native.runAndReadAll(sql)).getRows().map((row) => row.map((cell) => (typeof cell === 'bigint' ? Number(cell) : cell === null || typeof cell !== 'object' ? cell : String(cell))));
const sqlString = (text: string) => `'${text.replaceAll("'", "''")}'`;

/** DuckDB's type as the context's word. */
const typeWord = (type: string) =>
  /^(VARCHAR|UUID)/.test(type) ? 'text' : type === 'BOOLEAN' ? 'boolean' : type === 'DATE' ? 'date' : /^TIMESTAMP/.test(type) ? 'timestamp' : /^(TIME|INTERVAL)/.test(type) ? 'timestamp' : 'number';

interface Expected {
  name: string;
  type: string;
  min?: string | number;
  max?: string | number;
  nulls?: number;
}
/** A Parquet file's columns as the context should list them, from its
 *  schema, with a rangeable column's null count from its footer. */
async function parquetExpected(path: string): Promise<Expected[]> {
  const described = await rows(`DESCRIBE SELECT * FROM read_parquet(${sqlString(path)})`);
  const footer = await rows(`SELECT path_in_schema, sum(stats_null_count) FROM parquet_metadata(${sqlString(path)}) GROUP BY 1`);
  const nulls = new Map(footer.map((row) => [String(row[0]), Number(row[1])]));
  return described.map(([name, type]) => {
    const word = typeWord(String(type));
    const out: Expected = { name: String(name), type: word };
    if (['number', 'date', 'timestamp'].includes(word) && nulls.has(String(name))) out.nulls = nulls.get(String(name))!;
    return out;
  });
}
/** Each rangeable column's true ends where the footer records them in every
 *  row group, read as DuckDB reads the values (the footer's text compares
 *  as text, which would put "-870.0" after "-1600.0"). */
async function parquetRanges(path: string): Promise<Map<string, [unknown, unknown]>> {
  const described = await rows(`DESCRIBE SELECT * FROM read_parquet(${sqlString(path)})`);
  const footer = await rows(`SELECT path_in_schema, count(*) = count(stats_min_value) AND count(*) = count(stats_max_value) FROM parquet_metadata(${sqlString(path)}) GROUP BY 1`);
  const whole = new Map(footer.map((row) => [String(row[0]), row[1] === true]));
  const out = new Map<string, [unknown, unknown]>();
  for (const [name, type] of described) {
    if (!['number', 'date', 'timestamp'].includes(typeWord(String(type))) || !whole.get(String(name))) continue;
    const quoted = `"${String(name).replaceAll('"', '""')}"`;
    const [[lo, hi]] = (await rows(`SELECT min(${quoted})::VARCHAR, max(${quoted})::VARCHAR FROM read_parquet(${sqlString(path)}) WHERE NOT isinf(TRY_CAST(${quoted} AS DOUBLE)) OR TRY_CAST(${quoted} AS DOUBLE) IS NULL`)) as [[unknown, unknown]];
    out.set(String(name), [lo, hi]);
  }
  return out;
}
const GCAT_EXPECTED = await parquetExpected(GCAT);
const GCAT_RANGES = await parquetRanges(GCAT);
/** Every value of GCAT's text columns, three characters or more: none may
 *  be in the plain context but as a column's name. */
const GCAT_TEXT = new Set<string>();
for (const column of GCAT_EXPECTED.filter((c) => c.type === 'text')) {
  for (const [value] of await rows(`SELECT DISTINCT "${column.name}" FROM read_parquet(${sqlString(GCAT)}) WHERE length("${column.name}") >= 3`)) GCAT_TEXT.add(String(value));
}
const GCAT_FIRST = await rows(`SELECT * FROM read_parquet(${sqlString(GCAT)}) LIMIT 5`);
const GCAT_ROWS = Number((await rows(`SELECT count(*) FROM read_parquet(${sqlString(GCAT)})`))[0]![0]);

// -------------------------------------------------------------- the host

const server = createServer((request, response) => {
  heardAtHost.push(request.url ?? '');
  const file = /^\/(gcat|second)\.parquet$/.exec(new URL(request.url ?? '/', `http://${HOST}`).pathname);
  const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges, Last-Modified' };
  if (request.method === 'OPTIONS') return void response.writeHead(204, { ...cors, 'Access-Control-Allow-Methods': 'GET, HEAD', 'Access-Control-Allow-Headers': 'Range' }).end();
  if (!file) return void response.writeHead(404, cors).end();
  const size = statSync(GCAT).size;
  const base = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Cache-Control': 'no-store', 'Last-Modified': 'Wed, 10 Dec 2026 08:00:00 GMT' };
  const wanted = /^bytes=(\d*)-(\d*)$/.exec(request.headers.range ?? '');
  if (!wanted) {
    response.writeHead(200, { ...base, 'Content-Length': size });
    return request.method === 'HEAD' ? void response.end() : void createReadStream(GCAT).pipe(response);
  }
  const start = wanted[1] === '' ? Math.max(0, size - Number(wanted[2])) : Number(wanted[1]);
  const stop = wanted[1] === '' || wanted[2] === '' ? size - 1 : Math.min(Number(wanted[2]), size - 1);
  response.writeHead(206, { ...base, 'Content-Range': `bytes ${start}-${stop}/${size}`, 'Content-Length': stop - start + 1 });
  if (request.method === 'HEAD') return void response.end();
  createReadStream(GCAT, { start, end: stop }).pipe(response);
});
const heardAtHost: string[] = [];
await new Promise<void>((resolve) => server.listen(PORT, '127.0.0.1', resolve));
const hostAddress = (file: string) => `http://${HOST}/${file}`;

// --------------------------------------------------------------- the page

interface ViewState {
  source: { kind: string; name: string; rows: number; sheet?: string; read?: { as_dates?: string[]; header?: number } & Record<string, unknown> };
  columns: { name: string; hidden?: boolean }[];
  pinned?: number;
  filters?: { column: string; op?: string }[];
  sort?: { column: string; direction: string };
  of?: { grouping?: { across?: unknown }; allRows?: unknown };
}
interface W {
  state: string;
  name: string | null;
  rows: number | null;
  ingest: string | null;
  engine: string;
  recovery: string;
}
type CheckGlobal = {
  __tychoView?: ViewState | null;
  __tychoWorkbench?: W;
  __tychoTable?: { marked?: number | null };
  __tychoViews?: { views: { name: string; current: boolean }[]; tasks: unknown[] };
  __tychoProfile?: { profiles: { column: string; profile: { stage: string } | null; reading: boolean }[] } | null;
  __tychoProfileAsk?: (columns: string[]) => void;
  __tychoStopEngine?: () => void;
  __tychoBridge?: Record<string, (...args: unknown[]) => unknown>;
  /** What the stubbed clipboard took, and whether it refuses. */
  __xClip?: string[];
  __xClipRefuse?: boolean;
  /** Every query the bridge was sent, in order; a pattern whose queries are
   *  held unanswered while set; and how many are held now. */
  __xQueries?: string[];
  __xHold?: string | null;
  __xHeld?: number;
};

/** An init script: the clipboard's write kept or refused, no save dialog
 *  (an export downloads), and the bridge's queries counted and held. */
function instrument(): void {
  const g = globalThis as unknown as CheckGlobal;
  g.__xClip = [];
  g.__xQueries = [];
  g.__xHold = null;
  g.__xHeld = 0;
  const write = (text: string) => {
    if (g.__xClipRefuse) return Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError'));
    g.__xClip!.push(text);
    return Promise.resolve();
  };
  if (navigator.clipboard) navigator.clipboard.writeText = write;
  else Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: write } });
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => undefined });
  let bridge: CheckGlobal['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(value) {
      const query = value.query.bind(value);
      value.query = (sql: unknown, ...rest: unknown[]) => {
        const text = String(sql);
        g.__xQueries!.push(text.slice(0, 200));
        if (g.__xHold && new RegExp(g.__xHold).test(text)) {
          g.__xHeld! += 1;
          return (async () => {
            while (g.__xHold) await new Promise((resolve) => setTimeout(resolve, 50)); // wait: poll
            g.__xHeld! -= 1;
            return query(sql, ...rest);
          })();
        }
        return query(sql, ...rest);
      };
      bridge = value;
    },
  });
}

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}
interface Run {
  page: Page;
  context: BrowserContext;
  check: (what: string, ok: boolean, detail?: unknown) => void;
  /** The browser's name. */
  browser: string;
  /** The check is leaving a page: what its loads say as they're cut off
   *  isn't the page's own error. */
  leaving?: boolean;
  /** An address a step asks of its host knowing it has no file there:
   *  the browser's line that loading it failed is the step's, not the
   *  page's error. */
  missing?: string;
  /** The page shown is in its remote state. */
  remote?: boolean;
}

/** Every request a page made, with whether the page was strict then. */
interface Heard {
  url: string;
  strict: boolean;
}

const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
const workbench = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench ?? null);
const clip = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__xClip ?? []);
/** The queries sent so far, but the reading of DuckDB's memory a CSV's load
 *  polls on a timer of its own (`chunked::LOAD_LIMIT`): none is a press's. */
const queriesSent = (page: Page) => page.evaluate(() => ((globalThis as CheckGlobal).__xQueries ?? []).filter((sql) => !sql.includes('memory_usage_bytes')).length);
const detail = (value: unknown) => (typeof value === 'string' ? value : JSON.stringify(value) ?? String(value)).slice(0, 400);

/** Fails in its own words where the wait ran out (`.claude/rules/perf-harness.md`). */
async function until<T>(what: string, get: () => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await get();
    if (test(value)) return value;
    if (Date.now() > end) throw new Error(`timed out: ${what}; at ${detail(value)}`);
    await new Promise((resolve) => setTimeout(resolve, 100)); // wait: poll
  }
}
/** The value once `test` holds, or as it is after the timeout: for a check
 *  that reports what it found. */
async function settle<T>(get: () => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  return until('', get, test, timeout).catch(() => get());
}
/** What a step changes of a view, and nothing a table settles by itself
 *  (a column's width): for "nothing ran". */
const steps = (v: ViewState | null) => JSON.stringify(v && { filters: v.filters, sort: v.sort, pinned: v.pinned, hidden: v.columns.filter((c) => c.hidden).map((c) => c.name), of: v.of, read: v.source.read, order: v.columns.map((c) => c.name) });
const viewWhere = (page: Page, test: (v: ViewState) => boolean, timeout = STEP) => settle(() => view(page), (v) => !!v && test(v), timeout);

const firstFrame = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: TIMEOUT });
const locked = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('tycho:engine-locked').length > 0, null, { timeout: TIMEOUT });
const hydrated = (page: Page) =>
  page.waitForFunction(() => Object.keys(document.querySelector('#first [role=combobox]') ?? {}).some((key) => key.startsWith('__react')) || document.documentElement.hasAttribute('data-file'), null, { timeout: TIMEOUT });

/** On a release build in Chromium, the requests outside the first-paint set
 *  that started before the first frame (`smoke.ts`' reading). */
async function early(page: Page): Promise<string[]> {
  return page.evaluate((patterns) => {
    const first = performance.getEntriesByName('gpui:first-frame')[0]?.startTime ?? 0;
    const set = patterns.map((source) => new RegExp(source));
    return performance
      .getEntriesByType('resource')
      .filter((entry) => !/^(data|blob):/.test(entry.name) && entry.startTime < first && !set.some((pattern) => pattern.test(new URL(entry.name).pathname)))
      .map((entry) => new URL(entry.name).pathname);
  }, FIRST_PAINT_REQUESTS.map((pattern) => pattern.source));
}

/** The page loaded with `?bench`, its first frame in and the engine locked;
 *  in Chromium, nothing but the first-paint set before the first frame. */
async function load(run: Run, href = benchUrl()): Promise<void> {
  await run.page.goto(href);
  await firstFrame(run.page);
  if (run.browser === 'chromium' && (await run.page.evaluate(() => [...document.scripts].some((s) => /\/assets\/index-[\w-]+\.js$/.test(s.src))))) {
    const before = await early(run.page);
    run.check('nothing but the first-paint set before the first frame', before.length === 0, before);
  }
  await locked(run.page);
  await hydrated(run.page);
}

async function openSample(page: Page): Promise<ViewState> {
  await page.click('#first [data-action=sample]');
  return (await until('the sample open', () => view(page), (v) => v?.source.kind === 'sample', TIMEOUT))!;
}

/** A file dropped on the page as a visitor drops one. */
async function dropFile(page: Page, file: string, name = file.split('/').at(-1)!): Promise<ViewState> {
  const input = await page.evaluateHandle(() => {
    const input = document.createElement('input');
    input.type = 'file';
    input.hidden = true;
    document.body.append(input);
    return input;
  });
  await input.asElement()!.setInputFiles(file);
  await page.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add((input as HTMLInputElement).files![0]!);
    for (const type of ['dragenter', 'dragover', 'drop'])
      document.querySelector('#table-slot canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (input as HTMLInputElement).remove();
  }, input);
  return (await until(`${name} open`, () => view(page), (v) => v?.source.name === name, TIMEOUT))!;
}

/** The bar's input, opened if it isn't. */
async function bar(page: Page): Promise<void> {
  if (await page.$('#command-bar [role=combobox]')) {
    await page.focus('#command-bar [role=combobox]');
    return;
  }
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    if (await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null)) return;
    if (tries === 4) throw new Error("the command bar didn't open");
  }
}

type Way = 'keys' | 'script' | 'paste';
/** `text` sent through the bar as an agent sends it: typed by keys after
 *  clearing what the bar keeps, set by script with the input event React
 *  hears, or pasted as the browser delivers a paste; then Enter. */
async function send(page: Page, text: string, way: Way = 'script', enter = true): Promise<void> {
  await bar(page);
  if (way === 'keys') {
    await page.keyboard.press(`${MOD}+A`);
    await page.keyboard.press('Backspace');
    await page.keyboard.type(text);
  } else {
    await page.evaluate(
      ({ text, paste }) => {
        const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]')!;
        input.focus();
        if (paste) input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
        input.setSelectionRange(text.length, text.length);
        input.dispatchEvent(new InputEvent('input', { bubbles: true, ...(paste ? { inputType: 'insertFromPaste', data: text } : {}) }));
      },
      { text, paste: way === 'paste' },
    );
  }
  if (enter) await page.keyboard.press('Enter');
}

/** The kept last answer (`[data-last-answer]`). */
const kept = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector('[data-last-answer]');
    return at && { command: at.querySelector('[data-command]')?.textContent ?? null, reply: at.querySelector('[data-reply]')?.textContent ?? '', rows: at.querySelector('[data-rows]')?.textContent ?? null };
  });
/** From here on, the kept reply's region heard as a screen reader that
 *  honors `aria-busy` hears it: each change of its text, or its busy mark
 *  ending, while it isn't busy is one thing said (`heard` reads them). */
const listen = (page: Page) =>
  page.evaluate(() => {
    const at = globalThis as { __replyHeard?: { said: string[]; busy: boolean; everBusy: boolean; stop: () => void } };
    at.__replyHeard?.stop();
    const region = document.querySelector('[data-reply]')!;
    const heard = { said: [] as string[], busy: region.getAttribute('aria-busy') === 'true', everBusy: false, stop: () => {} };
    const observer = new MutationObserver(() => {
      const busy = region.getAttribute('aria-busy') === 'true';
      heard.everBusy ||= busy;
      if (!busy) heard.said.push(region.textContent ?? '');
      heard.busy = busy;
    });
    observer.observe(region, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ['aria-busy'] });
    heard.stop = () => observer.disconnect();
    at.__replyHeard = heard;
  });
/** What the region said since `listen`, and whether it is busy now. */
const heard = (page: Page) =>
  page.evaluate(() => {
    const at = (globalThis as { __replyHeard?: { said: string[]; busy: boolean; everBusy: boolean } }).__replyHeard!;
    return { said: [...at.said], busy: at.busy, everBusy: at.everBusy };
  });
/** The kept reply once it landed: its region not busy and its last line
 *  no longer `out`'s words. */
const landed = (page: Page, text: string, out: RegExp, timeout = TIMEOUT) =>
  until(
    `the kept reply to ${text} landed`,
    async () => ({ kept: await kept(page), busy: await page.getAttribute('[data-reply]', 'aria-busy') }),
    (k) => k.kept?.command === text && k.busy === null && !out.test(k.kept.reply.split('\n').at(-1) ?? ''),
    timeout,
  );

/** The kept reply held unsaid (`aria-hidden`), the notice saying it. */
const keptUnsaid = (page: Page) => page.evaluate(() => document.querySelector('[data-reply] > span')?.getAttribute('aria-hidden') === 'true');
/** The kept answer once it answers `text` (a question's reply in). */
const answered = async (page: Page, text: string, timeout = STEP) =>
  (await until(`the answer to ${text.slice(0, 80)}`, () => kept(page), (k) => k?.command === (text.length > 300 ? `${text.slice(0, 300)}…` : text) && k.reply !== '' && !/^Reading the /.test(k.reply), timeout))!;
/** The bar's answer, drawn. */
const barAnswer = (page: Page) => page.textContent('#command-bar [data-bar-answer]', { timeout: 1000 }).catch(() => null);
/** The newest entry of the log, open. */
async function newest(page: Page): Promise<{ id: number; reply: string; kind: string; origin: string; command: string | null } | null> {
  await panel(page, 'log', true);
  return page.evaluate(() => {
    const items = [...document.querySelectorAll<HTMLElement>('#log li[data-entry]')];
    const last = items.at(-1);
    return last ? { id: Number(last.dataset.entry), reply: last.children[1]?.textContent ?? '', kind: last.dataset.reply ?? '', origin: last.dataset.origin ?? '', command: last.querySelector('[data-command]')?.textContent ?? null } : null;
  });
}
/** A line sent by script, its answer waited for, and the bar closed: a
 *  step's setting, not what's under check. */
async function line(page: Page, text: string): Promise<void> {
  await send(page, text);
  await answered(page, text, TIMEOUT);
  await escapeBar(page);
}
/** `text` put in the bar without Enter, and the preview's line of what
 *  the view holds (`[data-holds]`) once the preview shows its action;
 *  null with none. */
async function holdsBefore(page: Page, text: string, way: Way): Promise<string | null> {
  await send(page, text, way, false);
  const shown = await until(
    `the preview of ${text}`,
    () =>
      page.evaluate(() => {
        const at = document.querySelector('#command-bar');
        const words = at?.textContent ?? '';
        return { ready: words.includes('The action it becomes') || words.includes('A pasted action'), holds: at?.querySelector('[data-holds]')?.textContent ?? null };
      }),
    (p) => p.ready,
  );
  return shown!.holds;
}
async function escapeBar(page: Page): Promise<void> {
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  await settle(() => page.$('#command-bar [role=combobox]'), (open) => open === null, 3000);
}

/** The context copied from Share: its text, its line, and what the live
 *  region said. */
async function copyFromShare(page: Page, withRows: boolean): Promise<{ text: string; line: string | null; said: string | null }> {
  const before = (await clip(page)).length;
  const item = `#share [data-share=${withRows ? 'context-rows' : 'context'}]`;
  if (!(await page.$(item))) await page.click('[data-share-open]');
  await page.click(item);
  const all = await settle(() => clip(page), (c) => c.length > before);
  const line = await settle(
    () => page.textContent(`${item} [data-share-line]`, { timeout: 1000 }).catch(() => null),
    (t) => !!t && /^(Context copied|The browser refused)/.test(t),
  );
  const said = await settle(() => page.textContent('[data-export-news]', { timeout: 1000 }).catch(() => null), (t) => t === line, 3000);
  await page.keyboard.press('Escape');
  await page.waitForSelector('#share', { state: 'detached', timeout: STEP }).catch(() => {});
  return { text: all.length > before ? all.at(-1)! : '', line, said };
}

/** The context's parts: its first line, the fixed half, the file section's
 *  words, its JSON (null where it doesn't parse), and what follows it. */
function parse(text: string): { first: string; fixed: string; words: string; json: Context | null; after: string } {
  const [first = '', rest = ''] = text.split(/\n\n([\s\S]*)/);
  const at = rest.indexOf('## The file\n\n');
  const [, body = '', after = ''] = rest.slice(at).split('----------\n');
  let json: Context | null = null;
  try {
    json = JSON.parse(body) as Context;
  } catch {
    // Reported by the caller.
  }
  return { first, fixed: rest.slice(0, at), words: rest.slice(at, rest.indexOf('----------')), json, after };
}
interface Column {
  n: number;
  name: string;
  cut?: true;
  type: string;
  min?: number | string;
  max?: number | string;
  nulls?: number;
  common?: [string, number][];
}
interface Context {
  file: { name: string; kind: string; rows: number; columns: number; loading?: true };
  view: { name: string; rows: number | null; made_by: unknown[][]; its_columns?: unknown; steps_left_out?: number };
  sample?: { columns: string[]; rows: (string | null)[][] };
  columns: Column[];
  more_columns?: number;
}

/** The instructions without the agent's section, as the context holds them:
 *  the served text past its third paragraph, up to that section. */
const FIXED_TAIL = LLMS.slice(LLMS.indexOf('\n## Your reply'), LLMS.indexOf("\n## If you're driving the page yourself"));
/** Every string anywhere in `value`. */
const strings = (value: unknown): string[] =>
  typeof value === 'string' ? [value] : Array.isArray(value) ? value.flatMap(strings) : value && typeof value === 'object' ? Object.values(value).flatMap(strings) : [];
/** The characters the context writes as escapes (`context.rs`' `hidden`),
 *  by code point: Node's type stripping writes a regex's ` ` out as a
 *  line break. */
const HIDDEN_RANGES: [number, number][] = [
  [0x7f, 0x9f], [0xad, 0xad], [0x34f, 0x34f], [0x61c, 0x61c], [0x115f, 0x1160], [0x17b4, 0x17b5], [0x180b, 0x180f], [0x200b, 0x200f], [0x2028, 0x202f],
  [0x2060, 0x206f], [0x3164, 0x3164], [0xfe00, 0xfe0f], [0xfeff, 0xfeff], [0xffa0, 0xffa0], [0xfff9, 0xfffb], [0xe0000, 0xe007f], [0xe0100, 0xe01ef],
];
const HIDDEN = { test: (text: string) => [...text].some((c) => HIDDEN_RANGES.some(([lo, hi]) => c.codePointAt(0)! >= lo && c.codePointAt(0)! <= hi)) };

/** A range's end in the context against DuckDB's text of it. */
function sameEnd(got: unknown, want: unknown, type: string): boolean {
  if (type === 'number') return typeof got === 'number' ? Math.abs(got - Number(want)) <= 1e-9 * Math.max(1, Math.abs(got)) : Number(got) === Number(want);
  const instant = (text: unknown) => Date.parse(`${String(text).replace(' ', 'T').replace(/(\.\d{3})\d+/, '$1')}${/T|\s/.test(String(text)) ? 'Z' : 'T00:00:00Z'}`);
  return instant(got) === instant(want);
}

// ------------------------------------------------------------- scenarios

const hasRanges = (text: string) => parse(text).json?.columns.some((c) => c.min !== undefined) ?? false;

/**
 * The plain context from Share, with the footer's ranges in it. It is
 * written from what's read at the press: a copy before the footer is in has
 * no range, and says so. So it is copied again until they are; `early` is
 * the first copy.
 */
async function copyWithRanges(page: Page) {
  const early = await copyFromShare(page, false);
  let plain = early;
  const end = Date.now() + STEP;
  while (!hasRanges(plain.text) && Date.now() < end) plain = await copyFromShare(page, false);
  return { early, plain };
}

const scenarios: Record<string, (run: Run) => Promise<void>> = {
  async copy(run) {
    const { page, check } = run;
    await load(run);
    await openSample(page);
    const origin = new URL(page.url()).origin;
    const { early, plain } = await copyWithRanges(page);
    if (!hasRanges(early.text))
      check('a copy before the footer is read: no range, and its line says so', early.line === "Context copied: 36 columns, no cell text. No ranges are in it yet: open a column's profile to add its range.", early.line);
    const p = parse(plain.text);
    check('the first line names the instructions at the page\'s origin', p.first === `From Tycho, for your assistant. These instructions in full, with a section for a browser agent: ${origin}/llms.txt`, p.first);
    check("the fixed half: the served instructions without the agent's section", p.fixed.endsWith(`${FIXED_TAIL.trimStart()}\n`) || p.fixed.includes(FIXED_TAIL), `${p.fixed.length} characters against ${FIXED_TAIL.length}`);
    check('its JSON parses', p.json !== null, p.words.slice(-120));
    if (!p.json) return;
    const j = p.json;
    check("the file's name, kind, and rows", j.file.name === 'gcat.parquet' && j.file.kind === 'parquet' && j.file.rows === GCAT_ROWS && j.file.columns === GCAT_EXPECTED.length, j.file);
    const wrong: string[] = [];
    let ranged = 0;
    for (const [index, want] of GCAT_EXPECTED.entries()) {
      const got = j.columns[index];
      if (!got || got.n !== index + 1 || got.name !== want.name || got.type !== want.type) {
        wrong.push(`${index + 1}: ${detail(got)} against ${want.name} ${want.type}`);
        continue;
      }
      const range = GCAT_RANGES.get(want.name);
      if (['number', 'date', 'timestamp'].includes(want.type)) {
        if (got.nulls !== want.nulls) wrong.push(`${want.name}: nulls ${got.nulls} against the footer's ${want.nulls}`);
        if (range) {
          ranged += 1;
          if (!sameEnd(got.min, range[0], want.type) || !sameEnd(got.max, range[1], want.type)) wrong.push(`${want.name}: ${got.min}…${got.max} against ${range[0]}…${range[1]}`);
        } else if (got.min !== undefined || got.max !== undefined) wrong.push(`${want.name}: a range the footer doesn't record whole`);
      } else if (got.min !== undefined || got.nulls !== undefined) wrong.push(`${want.name}: a range on a ${want.type} column`);
    }
    check("each column's number, name, type, range, and nulls against the file's footer", wrong.length === 0 && ranged > 0, wrong.length ? wrong : `${ranged} ranges, apogee_km ${detail(j.columns.find((c) => c.name === 'apogee_km'))}`);
    check("apogee_km: its null count and no range (a row group records no maximum)", (() => {
      const a = j.columns.find((c) => c.name === 'apogee_km');
      return !!a && a.min === undefined && a.max === undefined && a.nulls !== undefined;
    })(), j.columns.find((c) => c.name === 'apogee_km'));
    const names = new Set([...GCAT_EXPECTED.map((c) => c.name), j.file.name, j.view.name]);
    const leaked = strings(j).filter((s) => GCAT_TEXT.has(s) && !names.has(s));
    check('no cell text in the plain context', leaked.length === 0 && !('sample' in j), leaked.slice(0, 5));
    check('the confirmation', plain.line === `Context copied: ${GCAT_EXPECTED.length} columns, no cell text.` && plain.said === plain.line, { line: plain.line, said: plain.said });

    // The copy with sample rows, after a profile read: only what its line says.
    await page.evaluate(() => (globalThis as CheckGlobal).__tychoProfileAsk!(['orbit']));
    await until('orbit read whole', () => page.evaluate(() => (globalThis as CheckGlobal).__tychoProfile?.profiles.find((p) => p.column === 'orbit') ?? null), (p) => p?.profile?.stage === 'exact' && !p.reading, TIMEOUT);
    const withRows = await copyFromShare(page, true);
    const r = parse(withRows.text).json;
    check('the copy with sample rows parses', r !== null, parse(withRows.text).words.slice(-120));
    if (!r) return;
    const stripped = structuredClone(r);
    delete stripped.sample;
    for (const column of stripped.columns) delete column.common;
    check('…the same JSON as the plain copy, but for "sample" and "common"', JSON.stringify(stripped) === JSON.stringify(j), JSON.stringify(stripped).slice(0, 200));
    const shown = (await view(page))!.columns.filter((c) => !c.hidden).map((c) => c.name);
    const textAt = GCAT_EXPECTED.flatMap((c, index) => (c.type === 'text' ? [index] : []));
    const cellsWrong = (r.sample?.rows ?? []).flatMap((row, at) =>
      textAt.filter((index) => {
        const want = GCAT_FIRST[at]![index];
        const cell = row[shown.indexOf(GCAT_EXPECTED[index]!.name)];
        const cut = want === null ? null : [...String(want)].length > 120 ? `${[...String(want)].slice(0, 120).join('')}…` : String(want);
        return cell !== cut;
      }).map((index) => `${at}:${GCAT_EXPECTED[index]!.name}`),
    );
    check('…its sample: 5 rows of the shown columns, each text cell the file\'s', r.sample?.rows.length === 5 && JSON.stringify(r.sample.columns) === JSON.stringify(shown) && cellsWrong.length === 0, cellsWrong.slice(0, 5));
    const common = r.columns.filter((c) => c.common).map((c) => c.name);
    check("…a profiled column's common values, and no other's", JSON.stringify(common) === '["orbit"]', common);
    check('…its line says what it added, and the live region the same', withRows.line === `Context copied: ${GCAT_EXPECTED.length} columns, with 5 rows and 1 column's common values. Cell text is in it.` && withRows.said === withRows.line, { line: withRows.line, said: withRows.said });

    // Refused: its words, nothing kept.
    await page.evaluate(() => ((globalThis as CheckGlobal).__xClipRefuse = true));
    const kept0 = (await clip(page)).length;
    await page.click('[data-share-open]');
    await page.click('#share [data-share=context]');
    const refused = await settle(() => page.textContent('#share [data-share=context] [data-share-line]').catch(() => null), (t) => t === UNWRITTEN);
    const red = await page.evaluate(() => document.querySelector('#share [data-share=context] [data-share-line]')?.classList.contains('text-error') ?? false);
    check('the clipboard refused: its words in red, nothing kept', refused === UNWRITTEN && red && (await clip(page)).length === kept0, { refused, red });
    await page.keyboard.press('Escape');
    await page.evaluate(() => ((globalThis as CheckGlobal).__xClipRefuse = false));
  },

  async csv(run) {
    const { page, check } = run;
    await load(run);
    await dropFile(page, ORDERS);
    await until('the CSV read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
    const plain = await copyFromShare(page, false);
    const j = parse(plain.text).json;
    check('a CSV: no range in it', !!j && j.file.kind === 'csv' && j.columns.every((c) => c.min === undefined && c.max === undefined), j?.columns);
    check("…its confirmation says none is", plain.line === "Context copied: 7 columns, no cell text. No ranges are in it yet: open a column's profile to add its range.", plain.line);
    check('…types as the sniffer read them', JSON.stringify(j?.columns.map((c) => c.type)) === JSON.stringify(['number', 'text', 'text', 'number', 'date', 'text', 'text']), j?.columns.map((c) => c.type));
    await page.evaluate(() => (globalThis as CheckGlobal).__tychoProfileAsk!(['amount', 'ordered_on']));
    await until('two profiles read', () => page.evaluate(() => (globalThis as CheckGlobal).__tychoProfile?.profiles ?? []), (ps) => ['amount', 'ordered_on'].every((name) => ps.some((p) => p.column === name && p.profile?.stage === 'exact' && !p.reading)), TIMEOUT);
    const after = parse((await copyFromShare(page, false)).text).json;
    const amounts = ORDERS_ROWS.flatMap((o) => (o.amount === null ? [] : [o.amount]));
    // Every date reads both ways: the range is one reading's, whichever the
    // sniffer chose.
    const read = (dayFirst: boolean) =>
      ORDERS_ROWS.map((o) => {
        const [a, b, year] = o.on.split('/');
        return `${year}-${dayFirst ? b : a}-${dayFirst ? a : b}`;
      }).sort();
    const amount = after?.columns.find((c) => c.name === 'amount');
    const date = after?.columns.find((c) => c.name === 'ordered_on');
    check("a number's range and nulls once its profile is read", !!amount && amount.min === Math.min(...amounts) && amount.max === Math.max(...amounts) && amount.nulls === ORDERS_ROWS.length - amounts.length, amount);
    check("a date's range beside it, as the file's dates read", !!date && [read(false), read(true)].some((dates) => date.min === dates[0] && date.max === dates.at(-1)) && date.nulls === 0, date);
    check('…and none for a column not read', after?.columns.find((c) => c.name === 'order_id')?.min === undefined, after?.columns[0]);
    const rows = parse((await copyFromShare(page, true)).text).json;
    const note = rows?.sample?.rows[0]?.[rows.sample.columns.indexOf('notes')];
    check('a value past 120 characters cut in the sample rows', note === `${[...LONG_NOTE].slice(0, 120).join('')}…`, note);
  },

  async hostile(run) {
    const { page, check } = run;
    await load(run);
    await dropFile(page, HOSTILE);
    await until('the CSV read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
    const names = (await view(page))!.columns.map((c) => c.name);
    const header = (await rows(`DESCRIBE SELECT * FROM read_csv(${sqlString(HOSTILE)})`)).map((r) => String(r[0]));
    const { text } = await copyFromShare(page, false);
    const p = parse(text);
    check('the hostile file: the text parses', p.json !== null, p.words.slice(-200));
    const back = p.json?.columns.map((c) => (c.cut ? null : c.name)) ?? [];
    const lost = names.filter((name, index) => back[index] !== null && back[index] !== name);
    check('…every name back as itself through its JSON string', lost.length === 0 && back.length === names.length, lost);
    check('…the names are the file\'s header as DuckDB reads it', JSON.stringify(names.map((n) => n.trim())) === JSON.stringify(header.map((n) => n.trim())), { names, header });
    const cut = p.json?.columns.filter((c) => c.cut) ?? [];
    check('…its 307-character name cut at 120 and marked', cut.length === 1 && [...cut[0]!.name].length === 120, cut);
    check('…no hidden or direction character bare in the text', !HIDDEN.test(text), [...text].filter((c) => HIDDEN.test(c)).map((c) => c.codePointAt(0)!.toString(16)));
    // A reply naming the long column: in double quotes, cut at 60.
    const long = names.find((n) => [...n].length > 300)!;
    await send(page, JSON.stringify({ sort: { column: long, direction: 'asc' } }), 'paste');
    const reply = await settle(() => kept(page), (k) => !!k?.reply && k.command?.startsWith('{"sort"') === true);
    // Its hidden characters written as escapes, counted as the one each is.
    const quoted = (/"([^"]*)"/.exec(reply?.reply ?? '')?.[1] ?? '').replace(/\\u([0-9a-f]{4})/g, (_, hex: string) => String.fromCharCode(parseInt(hex, 16)));
    check('a reply naming it: in double quotes, cut at 60 with "…"', quoted.endsWith('…') && [...quoted].length === 61, reply?.reply);
    await escapeBar(page);
    await send(page, JSON.stringify({ top: { column: 'notes' } }), 'paste');
    const top = await answered(page, JSON.stringify({ top: { column: 'notes' } }), TIMEOUT).catch(() => kept(page));
    const values = (top?.reply ?? '').split('\n').slice(1).map((line) => line.split(' · ')[0]!);
    check("top's values: each cut at 60", values.length > 0 && values.every((v) => [...v].length <= 61) && values.some((v) => v.endsWith('…')), top?.reply);
    await escapeBar(page);
  },

  async wide(run) {
    const { page, check } = run;
    await load(run);
    await dropFile(page, WIDE_CSV);
    await until('the CSV read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
    const copied = await copyFromShare(page, false);
    const j = parse(copied.text).json;
    check('1,000 columns: 200 listed, 800 more', j?.columns.length === 200 && j.more_columns === 800 && j.file.columns === 1000 && j.columns.at(-1)?.n === 200, { listed: j?.columns.length, more: j?.more_columns });
    check('…and said after it', parse(copied.text).after.includes("800 more columns aren't listed"), parse(copied.text).after.slice(0, 120));
    check("…the confirmation's 200 of 1,000", copied.line?.startsWith('Context copied: 200 of 1,000 columns, no cell text.') ?? false, copied.line);
  },

  async views(run) {
    const { page, check } = run;
    await load(run);
    await openSample(page);
    await send(page, 'group orbit');
    await until('the grouping made', () => barAnswer(page), (t) => !!t && /groups\b.* of the/.test(t), TIMEOUT);
    await escapeBar(page);
    const grouped = parse((await copyFromShare(page, false)).text).json;
    const own = grouped?.view.its_columns as { name: string; type: string }[] | undefined;
    check('a grouped view: its own columns, the file\'s after', Array.isArray(own) && own[0]?.name === 'orbit' && own.some((c) => c.name === 'count') && grouped!.columns.length === GCAT_EXPECTED.length && JSON.stringify(grouped!.view.made_by) === JSON.stringify([[{ group: { keys: [{ column: 'orbit' }] } }]]), grouped?.view);
    check('…its rows are its groups, the file\'s rows the file\'s', grouped?.file.rows === GCAT_ROWS && typeof grouped.view.rows === 'number' && grouped.view.rows < GCAT_ROWS, { file: grouped?.file.rows, view: grouped?.view.rows });
    await send(page, JSON.stringify({ group: { keys: ['object_type'], across: 'orbit_class' } }), 'paste');
    await until('the pivot made', () => barAnswer(page), (t) => !!t && /groups\b.* of the/.test(t), TIMEOUT);
    await escapeBar(page);
    const pivot = await copyFromShare(page, false);
    const pj = parse(pivot.text).json;
    const spread = (pj?.view.its_columns as unknown as { spread?: { labels: unknown; columns: number } })?.spread;
    // `its_columns` is a list, then the spread: written as one value's parts.
    const spreadText = /"spread": (\{[^}]*\})/.exec(pivot.text)?.[1] ?? '';
    check('a pivot: its spread counted, its labels left out of the plain copy', /"labels": "left out"/.test(spreadText) && /"across": "orbit_class"/.test(spreadText), spreadText || spread);
    const withRows = await copyFromShare(page, true);
    const labelsText = /"spread": (\{[^}]*\})/.exec(withRows.text)?.[1] ?? '';
    check('…and in the copy with sample rows, its line saying so', /"labels": \[/.test(labelsText) && /the pivot's labels/.test(withRows.line ?? '') && (withRows.line ?? '').includes('Cell text is in it.'), { labels: labelsText.slice(0, 120), line: withRows.line });
    // "Show all rows" over a grouping's filter: its rows are the kept
    // groups', which the preview's line says, typed and pasted.
    await send(page, 'group orbit');
    await until('the grouping made again', () => kept(page), (k) => k?.command === 'group orbit' && /groups\b.* of the/.test(k.reply), TIMEOUT);
    await escapeBar(page);
    await line(page, 'filter count > 100');
    await viewWhere(page, (v) => !!v.of?.grouping && (v.filters ?? []).some((f) => f.column === 'count'), TIMEOUT);
    await send(page, 'rows all');
    await viewWhere(page, (v) => !!v.of?.allRows, TIMEOUT);
    await escapeBar(page);
    for (const [text, way] of [['top country', 'keys'], [JSON.stringify({ top: { column: 'country' } }), 'paste']] as const) {
      const holds = await holdsBefore(page, text, way);
      check(`"Show all rows" after a grouping's filter, ${way === 'keys' ? 'typed' : 'pasted'}: the preview's line says the filter`, /^The view ".+" holds a filter on "count"\.$/.test(holds ?? ''), holds);
      await escapeBar(page);
    }
  },

  async busy(run) {
    const { page, check } = run;
    await load(run);
    // A CSV mid-load: every chunk after the first held.
    await page.evaluate(() => ((globalThis as CheckGlobal).__xHold = 'CREATE TABLE tycho_csv\\.f\\d+\\.c(?!0\\b)\\d+'));
    await dropFile(page, BIG);
    await until('a chunk held', () => page.evaluate(() => (globalThis as CheckGlobal).__xHeld ?? 0), (held) => held > 0, TIMEOUT);
    // Share's menu reads the room and the export's estimates as it opens:
    // opened first, its reads heard out, then the press counted alone.
    const pressed = async (withRows: boolean) => {
      await page.click('[data-share-open]');
      await page.waitForSelector('#share [data-share=context]', { timeout: STEP });
      let before = await queriesSent(page);
      const end = Date.now() + STEP;
      for (let quiet = 0; quiet < 5; ) {
        if (Date.now() > end) throw new Error(`Share's menu never went quiet: ${detail(await page.evaluate(() => (globalThis as CheckGlobal).__xQueries!.slice(-3)))}`);
        // wait: poll
        await page.waitForTimeout(100);
        const now = await queriesSent(page);
        quiet = now === before ? quiet + 1 : 0;
        before = now;
      }
      const copied = await copyFromShare(page, withRows);
      return { ...copied, sent: (await queriesSent(page)) - before };
    };
    const loading = await pressed(false);
    const lj = parse(loading.text).json;
    check('a press while a CSV loads: answered, "loading", its rows so far', !!lj && lj.file.loading === true && lj.file.rows > 0 && lj.file.rows < 120_000 && (loading.line?.startsWith('Context copied') ?? false), { file: lj?.file, line: loading.line });
    check('…no query sent by it', loading.sent === 0, loading.sent);
    // DuckDB restarted by the visitor while the file is in its first read:
    // it's opened afresh, as a new open is, held until the engine is ready
    // (`recovery::Effect::OpenAfresh`), and the context copied of it still
    // numbers its columns.
    await panel(page, 'log', true);
    await page.getByRole('tab', { name: 'Engine' }).click();
    await page.click('[data-restart-button]');
    await page.locator('[data-restart-ask] [data-action=restart-engine]').click();
    await page.evaluate(() => ((globalThis as CheckGlobal).__xHold = null));
    await until('the engine restarted', () => workbench(page), (w) => w?.engine !== 'ready', STEP).catch(() => null);
    await until('the CSV read afresh', () => workbench(page), (w) => w?.engine === 'ready' && w.state === 'open' && w.ingest === 'done', TIMEOUT);
    await send(page, JSON.stringify({ pin: { column: 2 } }), 'paste');
    const afresh = await viewWhere(page, (v) => v.columns[0]?.name === 'customer' && v.pinned === 1);
    check("a column's number after DuckDB restarts mid-read and the file opens afresh: taken", afresh?.columns[0]?.name === 'customer' && afresh.pinned === 1, (await barAnswer(page)) ?? afresh?.columns[0]);
    await escapeBar(page);
    await line(page, 'unpin customer');

    // A sort's copy building under a haze.
    await page.evaluate(() => ((globalThis as CheckGlobal).__xHold = '^CREATE'));
    await send(page, 'sort amount desc');
    await until('the sort\'s copy held', () => page.evaluate(() => (globalThis as CheckGlobal).__xHeld ?? 0), (held) => held > 0);
    await escapeBar(page);
    const sorting = await pressed(true);
    check("a press while a sort's copy builds: answered, no row loaded yet", /no row was loaded yet/.test(sorting.line ?? '') && parse(sorting.text).json !== null, sorting.line);
    check('…no query sent by it', sorting.sent === 0, sorting.sent);
    await page.evaluate(() => ((globalThis as CheckGlobal).__xHold = null));
    await until('the sort built', () => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews?.tasks.length ?? 0), (tasks) => tasks === 0, TIMEOUT);

    // DuckDB stopped: the recovery held at its first query.
    const before = (await workbench(page))!.recovery;
    await page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      g.__xHold = '.';
      g.__tychoStopEngine!();
    });
    await until('the recovery started', () => workbench(page), (w) => w?.recovery !== before);
    const stopped = await pressed(false);
    check('a press with DuckDB stopped: answered, its columns listed', (parse(stopped.text).json?.columns.length ?? 0) === 7 && (stopped.line?.startsWith('Context copied') ?? false), stopped.line);
    check('…no query sent by it', stopped.sent === 0, stopped.sent);
    // A slow open's recovery waits for the visitor's press: the page is
    // left as it stands.
    await page.evaluate(() => ((globalThis as CheckGlobal).__xHold = null));
  },

  async sentence(run) {
    const { page, check } = run;
    // With no file, before React: React's chunk held until the answer.
    let release = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));
    await page.route(/\/assets\/hydrate-[\w-]+\.js$/, async (route) => {
      await held;
      await route.continue();
    });
    await page.goto(benchUrl());
    await firstFrame(page);
    await locked(page);
    const reactIn = () => page.evaluate(() => Object.keys(document.querySelector('#first [role=combobox]')!).some((key) => key.startsWith('__react')));
    const sentence = 'which orbits are the busiest?';
    await page.evaluate((text) => {
      const box = document.querySelector<HTMLInputElement>('#first [role=combobox]')!;
      box.focus();
      box.value = text;
      box.dispatchEvent(new InputEvent('input', { bubbles: true }));
    }, sentence);
    // Enter before React sends the line (`core.ts`' `firstKeys`); its answer
    // is drawn by React, so before it the page holds the prerendered link.
    await page.keyboard.press('Enter');
    const link = await page.getAttribute('#first a[data-instructions]', 'href');
    const linkText = await page.textContent('#first a[data-instructions]');
    check('no file, before React: the link to /llms.txt under the box', !(await reactIn()) && link === '/llms.txt' && linkText === 'For an assistant or an agent: how to drive Tycho', { link, linkText, react: await reactIn() });
    release();
    await hydrated(page);
    const line = await settle(() => page.textContent('#first [data-first-line]', { timeout: 1000 }).catch(() => null), (t) => t === FIRST_BOX);
    check("…a sentence sent before React: answered by the first screen's line once React draws", line === FIRST_BOX, line);
    await page.locator('#first [role=combobox]').fill(sentence);
    await page.locator('#first [role=combobox]').press('Enter');
    const after = await settle(() => page.textContent('#first [data-first-line]', { timeout: 1000 }).catch(() => null), (t) => t === FIRST_BOX);
    check('…and after it', after === FIRST_BOX && (await page.getAttribute('#first a[data-instructions]', 'href')) === '/llms.txt', after);

    await openSample(page);
    await send(page, sentence, 'keys', false);
    const before = await settle(() => page.textContent('#command-bar [data-sentence]', { timeout: 1000 }).catch(() => null), (t) => !!t?.includes(SENTENCE_HEADING));
    const notYet = await page.$('#command-bar [data-sentence][data-answered]');
    check("a sentence, before Enter: its block, Copy context, its line", !!before?.includes(SENTENCE_LINE) && notYet === null && (await page.isVisible('#command-bar [data-copy-context]')), before);
    await page.keyboard.press('Enter');
    await page.waitForSelector('#command-bar [data-sentence][data-answered]', { timeout: STEP });
    const k = await kept(page);
    check('…after Enter: the same block, its answer kept', k?.command === sentence && k.reply.startsWith(SENTENCE_HEADING), k);
    const count = (await clip(page)).length;
    await page.click('#command-bar [data-copy-context]');
    const copied = await settle(() => clip(page), (c) => c.length > count);
    const j = parse(copied.at(-1) ?? '').json;
    check('…its Copy context copies the plain context alone', copied.length === count + 1 && !!j && !('sample' in j) && j.columns.every((c) => !c.common), { copies: copied.length - count });
    const confirmed = await settle(() => page.textContent('#command-bar [data-context-line]').catch(() => null), (t) => !!t?.startsWith('Context copied'));
    const said = await page.textContent('#command-bar [data-context-said]').catch(() => null);
    const regions = await page.evaluate((text) => [...document.querySelectorAll('[role=status], [role=alert]')].filter((at) => at.textContent?.includes(text)).length, confirmed ?? '');
    check("…the confirmation in the line's place, said once", !!confirmed?.startsWith(`Context copied: ${GCAT_EXPECTED.length} columns, no cell text.`) && said === confirmed && regions === 1, { confirmed, said, regions });
    await escapeBar(page);
  },

  async examples(run) {
    const { page, check } = run;
    const examples = LLMS.split('\n')
      .filter((line) => /^ {2}\{/.test(line))
      .flatMap((line) => line.trim().split(/(?<=\})\s{3}(?=\{)/));
    const unknown = examples.filter((e) => !(e in EXAMPLES));
    const unused = Object.keys(EXAMPLES).filter((e) => !examples.includes(e));
    check("every example in /llms.txt is one this check knows", unknown.length === 0 && unused.length === 0, { unknown, unused });
    for (const way of ['keys', 'script', 'paste'] as Way[]) {
      await load(run);
      await dropFile(page, ORDERS);
      await until('the CSV read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
      const failed: string[] = [];
      let highlighted: string | null = null;
      let onBook = false;
      for (const example of examples) {
        const spec = EXAMPLES[example];
        if (!spec || (ONLY_EXAMPLE && !ONLY_EXAMPLE.test(example))) continue;
        try {
          // A workbook of its own for each that reads one, then the orders again.
          if (spec.book || onBook) {
            onBook = !!spec.book;
            // One of the name already open is told by its being shown again.
            const shown = await page.evaluate(() => performance.getEntriesByName('tycho:file-shown').length);
            await dropFile(page, onBook ? BOOK : ORDERS);
            await page.waitForFunction((shown) => performance.getEntriesByName('tycho:file-shown').length > shown, shown, { timeout: TIMEOUT });
            await until('the file read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
          }
          for (const line of spec.setup ?? []) {
            await send(page, line);
            await answered(page, line, TIMEOUT);
            await escapeBar(page);
          }
          const last = (await newest(page))?.id ?? 0;
          const download = spec.download ? page.waitForEvent('download', { timeout: TIMEOUT }) : null;
          await send(page, example, way, false);
          highlighted = await page.textContent('#command-bar [data-highlighted]', { timeout: 500 }).catch(() => null);
          await page.keyboard.press('Enter');
          const k = await answered(page, example, TIMEOUT);
          const entry = await settle(() => newest(page), (e) => (e?.id ?? 0) > last);
          // `undo` adds no entry (it moves the current one): its reply says it.
          if (spec.unlogged ? !spec.unlogged.test(k.reply) : !entry || entry.id <= last || entry.kind === 'error') throw new Error(`refused, or no entry: ${detail(spec.unlogged ? k : entry)}`);
          if (/^Tycho has no command|isn't|refused/.test(k.reply) && entry?.kind === 'error') throw new Error(`refused: ${k.reply}`);
          if (download) await download;
          if (typeof spec.expect === 'function') {
            const test = spec.expect;
            const v = await viewWhere(page, (v) => test(v), TIMEOUT);
            if (!v || !test(v)) throw new Error(`the view: ${detail(v)}`);
          }
          if (spec.marked !== undefined) {
            const marked = await settle(() => page.evaluate(() => (globalThis as CheckGlobal).__tychoTable?.marked ?? null), (m) => m === spec.marked);
            if (marked !== spec.marked) throw new Error(`marked ${marked}`);
          }
          if (spec.find) {
            const value = await settle(() => page.inputValue('#find input', { timeout: 1000 }).catch(() => null), (t) => t === spec.find);
            if (value !== spec.find) throw new Error(`find's input ${JSON.stringify(value)}`);
            await page.keyboard.press('Escape');
          }
          await escapeBar(page);
          if (spec.book) continue;
          for (const line of spec.after ?? []) {
            await send(page, line);
            await answered(page, line, TIMEOUT);
            await escapeBar(page);
          }
          await until('the view back to the file\'s own', () => view(page), (v) => !!v && !v.of && !(v.filters ?? []).length && !v.sort && !v.pinned && v.columns.every((c) => !c.hidden) && !v.source.read, TIMEOUT);
        } catch (error) {
          // What ran instead, if anything: the log's newest entry, and the
          // bar's row highlighted as Enter was pressed.
          const ran = await newest(page).catch(() => null);
          failed.push(`${example}: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}; the log's newest: ${detail(ran)}; highlighted: ${highlighted ?? 'none'}`);
          await escapeBar(page).catch(() => {});
          if (failed.length > 3) break;
          // A fresh page for the next one.
          onBook = false;
          await load(run);
          await dropFile(page, ORDERS);
          await until('the CSV read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
        }
      }
      check(`every example ${way === 'keys' ? 'typed by keys' : way === 'script' ? 'set by script' : 'pasted'}, then Enter: run, in the view it names`, failed.length === 0, failed.length ? failed : `${examples.length} examples`);
    }
  },

  async back(run) {
    const { page, check } = run;
    await load(run);
    await openSample(page);
    const { text } = await copyFromShare(page, false);
    const j = parse(text).json!;
    // A context's action pasted after a column was hidden and the view switched.
    await send(page, 'hide mass_kg');
    await answered(page, 'hide mass_kg');
    await send(page, 'group orbit');
    await until('the grouping made', () => barAnswer(page), (t) => !!t && /groups\b.* of the/.test(t), TIMEOUT);
    await escapeBar(page);
    const action = JSON.stringify({ filter: { column: 'mass_kg', op: '>=', value: 1000 } });
    await send(page, action, 'paste');
    await answered(page, action);
    const ran = await viewWhere(page, (v) => (v.filters ?? []).some((f) => f.column === 'mass_kg'));
    check('an action from a context, pasted after a hide and a view switch: checked against the file, run', !ran?.of && (ran?.filters ?? []).some((f) => f.column === 'mass_kg'), ran?.filters);
    await escapeBar(page);
    await line(page, 'clear all');
    await line(page, 'show all');
    // A column's number: named in the preview before Enter.
    const n = j.columns.find((c) => c.name === 'orbit')!.n;
    await send(page, JSON.stringify({ pin: { column: n } }), 'paste', false);
    const preview = await settle(() => page.textContent('#command-bar', { timeout: 1000 }).catch(() => null), (t) => !!t?.includes('"orbit"'));
    check("a column's number: the preview names it before Enter", !!preview?.includes('Pin "orbit"'), preview?.slice(0, 160));
    await page.keyboard.press('Enter');
    check('…and Enter pins it', (await viewWhere(page, (v) => v.columns[0]?.name === 'orbit' && v.pinned === 1))?.columns[0]?.name === 'orbit');
    await escapeBar(page);
    // `clear all` first on a view with nothing to clear.
    await line(page, 'unpin orbit');
    const both = JSON.stringify({ actions: [{ clear: 'all' }, { sort: { column: 'mass_kg', direction: 'desc' } }] });
    await send(page, both, 'paste');
    check('`clear all` first, nothing to clear: the action runs', (await viewWhere(page, (v) => v.sort?.column === 'mass_kg'))?.sort?.column === 'mass_kg');
    await escapeBar(page);
    await line(page, 'clear sort');
    // A grouping, then an action on the file's columns: run in its source, said first.
    await send(page, 'group orbit');
    await until('the grouping made', () => barAnswer(page), (t) => !!t && /groups\b.* of the/.test(t), TIMEOUT);
    await escapeBar(page);
    await send(page, action, 'paste', false);
    const runsIn = await settle(() => page.textContent('#command-bar [data-runs-in]', { timeout: 1000 }).catch(() => null), (t) => !!t);
    await page.keyboard.press('Enter');
    const inSource = await viewWhere(page, (v) => !v.of && (v.filters ?? []).some((f) => f.column === 'mass_kg'));
    check("a grouping, then the file's columns: the preview's line, run in its source", runsIn === 'Runs in "All rows": this view is a grouping.' && !inSource?.of && (inSource?.filters ?? []).length === 1, { runsIn, filters: inSource?.filters });
    await escapeBar(page);
    await line(page, 'clear all');
    // A question after `clear` steps alone: asked of the file's rows, the
    // view left cleared, the clear's entry and the question's, and `undo`
    // takes the clear back.
    await send(page, 'top orbit');
    const whole = await until('top orbit answered', () => kept(page), (k) => k?.command === 'top orbit' && /^The \d+ most common/.test(k.reply), TIMEOUT);
    await escapeBar(page);
    await line(page, 'filter mass_kg >= 1000');
    const beforeAsked = (await newest(page))?.id ?? 0;
    const asked = JSON.stringify({ actions: [{ clear: 'all' }, { top: { column: 'orbit' } }] });
    await send(page, asked, 'paste');
    const askedK = await until('the question after a clear answered', () => kept(page), (k) => k?.command === asked && /^The \d+ most common/.test(k.reply) && k.rows === whole?.rows, TIMEOUT);
    const cleared = await viewWhere(page, (v) => !(v.filters ?? []).length);
    const entries = await page.evaluate((after) => [...document.querySelectorAll<HTMLElement>('#log li[data-entry]')].filter((li) => Number(li.dataset.entry) > after).map((li) => li.querySelector('[data-command]')?.textContent ?? ''), beforeAsked);
    check('`clear all`, then `top`, pasted: answered over the file\'s rows, the view left cleared, two entries', askedK?.reply === whole?.reply && askedK?.rows === whole?.rows && !(cleared?.filters ?? []).length && entries.length === 2, { reply: askedK?.reply.slice(0, 120), whole: whole?.reply.slice(0, 120), rows: [askedK?.rows, whole?.rows], entries });
    await escapeBar(page);
    await line(page, 'undo');
    check('…and `undo` takes the clear back', !!(await viewWhere(page, filtered('mass_kg'))), (await view(page))?.filters);
    // The same with `duplicates`, which opens a view of its own.
    await line(page, 'clear all');
    const repeats = /values of "name" repeat/;
    await send(page, JSON.stringify({ duplicates: ['name'] }), 'paste');
    const alone = await settle(() => barAnswer(page), (t) => !!t && repeats.test(t), TIMEOUT);
    await escapeBar(page);
    await line(page, 'undo');
    await line(page, 'filter mass_kg >= 1000');
    await send(page, JSON.stringify({ actions: [{ clear: 'all' }, { duplicates: ['name'] }] }), 'paste');
    const afterClear = await settle(() => barAnswer(page), (t) => !!t && repeats.test(t), TIMEOUT);
    await escapeBar(page);
    await line(page, 'undo');
    const source = await viewWhere(page, (v) => !v.of && !(v.filters ?? []).length);
    check('`clear all`, then `duplicates`, pasted: the file\'s repeats, its source left cleared', !!alone && afterClear === alone && !!source && !source.of, { alone, afterClear, source: source?.filters });
    await line(page, 'undo');
    check('…and `undo` there takes the clear back', !!(await viewWhere(page, filtered('mass_kg'))), (await view(page))?.filters);
    await line(page, 'clear all');
    // The clipboard trial's order: a filter, then a question, then an
    // action for the whole file, the preview's line of what the view
    // holds read before each Enter, typed and pasted.
    const held = 'The view "All rows" holds a filter on "mass_kg".';
    const trial: { text: string; way: Way; want: string | null }[] = [
      { text: 'filter mass_kg >= 1000', way: 'keys', want: null },
      { text: 'top orbit', way: 'keys', want: held },
      { text: JSON.stringify({ top: { column: 'orbit' } }), way: 'paste', want: held },
      { text: JSON.stringify({ actions: [{ clear: 'all' }, { top: { column: 'orbit' } }] }), way: 'paste', want: null },
    ];
    for (const { text, way, want } of trial) {
      const holds = await holdsBefore(page, text, way);
      check(`the trial's order, ${way === 'keys' ? 'typed' : 'pasted'}: before Enter on ${text}, ${want ? 'the line says the filter' : 'no line'}`, holds === want, holds);
      await page.keyboard.press('Enter');
      await answered(page, text, TIMEOUT);
      await escapeBar(page);
    }
    await line(page, 'sort launch_date desc');
    await line(page, 'filter mass_kg >= 1000');
    const leftHolds = await holdsBefore(page, JSON.stringify({ actions: [{ clear: 'filters' }, { top: { column: 'orbit' } }] }), 'paste');
    check('…and after `clear filters`, the sort still held', leftHolds === 'After the clear, the view "All rows" still holds a sort by "launch_date".', leftHolds);
    await escapeBar(page);
    await line(page, 'clear all');
    // Refused whole, nothing run.
    const refusedWhole = async (what: string, line: string, words: RegExp | string) => {
      const before = await view(page);
      await send(page, line, 'paste');
      const said = await settle(() => barAnswer(page), (t) => !!t && (typeof words === 'string' ? t.includes(words) : words.test(t)));
      const after = await view(page);
      check(what, !!said && (typeof words === 'string' ? said.includes(words) : words.test(said)) && steps(after) === steps(before), steps(after) === steps(before) ? said : { said, before: steps(before), after: steps(after) });
      await escapeBar(page);
    };
    await refusedWhole('a fenced reply refused', '```json\n{"pin": {"column": "orbit"}}\n```', /Tycho has no command/);
    await refusedWhole('several commands in one line refused', 'pin orbit sort mass_kg desc', /No column|isn't|Tycho has no/);
    check('the instructions quote `open`\'s answer by its first sentence alone', LLMS.includes(`"${OPEN_SAID}"`) && !LLMS.includes(OPEN_WORDS) && OPEN_WORDS.startsWith(OPEN_SAID));
    await refusedWhole('an action that opens a file: refused in the words the instructions quote, then where a file opens from', JSON.stringify({ open: 'other.csv' }), OPEN_WORDS);
    await refusedWhole('…and `open` typed over an open file: where a file opens from', 'open other.csv', OPEN_WORDS);
    await refusedWhole('…one that saves a file among other steps', JSON.stringify({ actions: [{ pin: { column: 'orbit' } }, { export: 'csv' }] }), EXPORT_ALONE);
    await refusedWhole('…one that runs SQL', JSON.stringify({ sql: 'SELECT 1' }), SQL_FORM);
    await refusedWhole('…one that changes a setting of the page', JSON.stringify({ theme: 'light' }), /^Tycho has no command/);
    await refusedWhole('`sql` among other steps refused whole', JSON.stringify({ actions: [{ pin: { column: 'orbit' } }, { sql: {} }] }), /sql/);
    // A number refused after a `read` moved the columns, and in a file opened since.
    await dropFile(page, ORDERS);
    await until('the CSV read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
    const orders = await copyFromShare(page, false);
    check('the CSV\'s context copied', orders.line?.startsWith('Context copied: 7 columns') ?? false, orders.line);
    await send(page, JSON.stringify({ pin: { column: 2 } }), 'paste');
    const byNumber = await viewWhere(page, (v) => v.columns[0]?.name === 'customer' && v.pinned === 1);
    check('…a column\'s number taken from it', byNumber?.columns[0]?.name === 'customer', await barAnswer(page));
    await escapeBar(page);
    await send(page, 'unpin customer');
    await escapeBar(page);
    await send(page, 'read first row as data');
    await until('read again', () => view(page), (v) => !!v?.source.read, TIMEOUT);
    await until('the CSV read', () => workbench(page), (w) => w?.ingest === 'done', TIMEOUT);
    await escapeBar(page);
    await send(page, JSON.stringify({ pin: { column: 2 } }), 'paste');
    const moved = await settle(() => barAnswer(page), (t) => !!t?.includes('have changed since the context was copied'));
    check("a column's number refused once a `read` moved the columns", !!moved?.includes('Column 2 is written as its number, and the file\'s columns have changed since the context was copied'), moved);
    await escapeBar(page);
    await dropFile(page, OTHER);
    await send(page, JSON.stringify({ pin: { column: 2 } }), 'paste');
    const since = await settle(() => barAnswer(page), (t) => !!t?.includes('no context of this file was copied'));
    check("…and in a file opened since the copy", !!since?.includes('Column 2 is written as its number, and no context of this file was copied'), since);
    await escapeBar(page);
    // The same file opened again after DuckDB stops (a quick one, by
    // itself): a context copied of it still numbers its columns.
    await copyFromShare(page, false);
    const running = (await workbench(page))!.recovery;
    await page.evaluate(() => (globalThis as CheckGlobal).__tychoStopEngine!());
    await until('the recovery started', () => workbench(page), (w) => w?.recovery !== running);
    await until('the file back by itself', () => workbench(page), (w) => w?.recovery === running && w.state === 'open', TIMEOUT);
    await send(page, JSON.stringify({ pin: { column: 2 } }), 'paste');
    const back = await viewWhere(page, (v) => v.columns[0]?.name === 'name' && v.pinned === 1);
    check("a column's number after the file is opened again by DuckDB's recovery: taken", back?.columns[0]?.name === 'name' && back.pinned === 1, (await barAnswer(page)) ?? back?.columns[0]);
    await escapeBar(page);
  },

  async agent(run) {
    const { page, check } = run;
    await load(run);
    await openSample(page);
    // The log closed, as a first visit at a wide page opens it: the kept
    // answer is read with the bar and the log closed.
    await panel(page, 'log', false);
    check('no first-screen box with a file open', (await page.$('#first')) === null && (await page.$$('[role=combobox]')).length === 0, await page.locator('[role=combobox]').count());
    const selected = () =>
      page.evaluate(() => {
        const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]');
        return input ? input.value.length > 0 && input.selectionStart === 0 && input.selectionEnd === input.value.length : null;
      });
    await listen(page);
    await send(page, 'top orbit');
    const top = await answered(page, 'top orbit', TIMEOUT);
    check("a question's answer: kept, its values in quotes' place, the bar's text selected", top.reply.includes('·') && /^In the view "All rows": /.test(top.rows ?? '') && (await selected()) === true, { top, selected: await selected() });
    // The question was out first: its words there while the region was
    // busy, the answer said once as it landed.
    const asked = await landed(page, 'top orbit', /…$/);
    const toldTop = await heard(page);
    check('…a question out, then its answer: said once, the region not busy', !toldTop.busy && toldTop.said.length === 1 && toldTop.said[0] === asked.kept!.reply && toldTop.said[0]!.includes('·'), toldTop);
    const regions = await page.evaluate((text) => [...document.querySelectorAll('[role=status], [role=alert]')].filter((at) => at.textContent?.includes(text)).length, top.reply.split('\n')[0]!);
    check('…in one live region', regions === 1, regions);
    await escapeBar(page);
    const closed = await kept(page);
    check('…kept with the bar and the log closed', closed?.command === 'top orbit' && (await page.$('#log')) === null && (await page.$('#command-bar')) === null, closed);
    await send(page, 'pin orbit');
    const pinned = await answered(page, 'pin orbit');
    check('…replaced by the next answer, its name in double quotes', pinned.reply.includes('"orbit"'), pinned);
    await listen(page);
    await send(page, 'filter launch_date > 2100-01-01');
    // A filter's "Counting the rows…" becomes its count in the kept
    // answer, as in its log entry.
    const counted = await landed(page, 'filter launch_date > 2100-01-01', /^Counting the rows…$/);
    const toldFilter = await heard(page);
    const entry = await newest(page);
    check("a filter's kept reply: its count, as its log entry says, said once", /\b0 of 71,431 rows · \d+ columns$/.test(counted.kept!.reply) && entry?.reply === counted.kept!.reply.split('\n').at(-1) && !toldFilter.busy && toldFilter.said.length === 1 && toldFilter.said[0] === counted.kept!.reply, { counted, entry, toldFilter });
    // Closed again after `newest` opened it.
    await panel(page, 'log', false);
    await escapeBar(page);
    await send(page, 'top launch_date');
    const noRows = await answered(page, 'top launch_date', TIMEOUT);
    check('a question over no rows: answered in the bar', noRows.reply === 'No row is in view.' && (await barAnswer(page)) === 'No row is in view.', { noRows, bar: await barAnswer(page) });
    await escapeBar(page);
    await send(page, 'clear all');
    await answered(page, 'clear all');
    await escapeBar(page);
    await listen(page);
    await send(page, 'group orbit');
    await until('the grouping made', () => barAnswer(page), (t) => !!t && /groups\b.* of the/.test(t), TIMEOUT);
    const grouped = await landed(page, 'group orbit', /^Grouping /);
    const toldGroup = await heard(page);
    check("a grouping's kept reply: its groups, said once, the region busy while it was made", /groups\b.* of the/.test(grouped.kept!.reply) && toldGroup.everBusy && !toldGroup.busy && toldGroup.said.length === 1 && toldGroup.said[0] === grouped.kept!.reply, { grouped, toldGroup });
    await escapeBar(page);
    const beforeSwitch = await kept(page);
    // All rows shown from the views list, the left panel's top (`views.ts`).
    await panel(page, 'columns', true);
    await page.waitForSelector('#views', { state: 'visible', timeout: STEP });
    await page.click('#views li[data-view="0"] button');
    const shown = await settle(() => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews?.views.find((v) => v.current)?.name), (name) => name === 'All rows');
    const afterSwitch = await settle(() => kept(page), (k) => !!k?.rows?.startsWith('In the view "All rows"'));
    check('…left by a view switch, its count the shown view\'s', shown === 'All rows' && afterSwitch?.command === 'group orbit' && afterSwitch.reply === beforeSwitch?.reply && /^In the view "All rows": /.test(afterSwitch.rows ?? ''), { shown, beforeSwitch, afterSwitch });
    await escapeBar(page);
    await dropFile(page, OTHER);
    const cleared = await settle(() => kept(page), (k) => k?.command === null && k.reply === '');
    check('…cleared by another file', cleared?.command === null && cleared.reply === '', cleared);
  },

  async files(run) {
    const { page, check } = run;
    const served = async (path: string) => {
      const answer = await fetch(new URL(path, ORIGIN));
      return { status: answer.status, type: answer.headers.get('content-type'), body: await answer.text() };
    };
    const txt = await served('/llms.txt');
    const json = await served('/llms-actions.json');
    check('/llms.txt served byte for byte, as text', txt.status === 200 && txt.body === LLMS && /^text\/plain/.test(txt.type ?? ''), { status: txt.status, type: txt.type, same: txt.body === LLMS });
    check('/llms-actions.json served byte for byte, as JSON', json.status === 200 && json.body === SCHEMA && /json/.test(json.type ?? ''), { status: json.status, type: json.type, same: json.body === SCHEMA });
    // The first screen's link opens a tab of its own, with no opener
    // and no referrer, in the document as served (before React) and as
    // React draws it.
    /** Whether `html` holds `selector`, read by a browser's HTML parser in
     *  a blank page beside `page`, closed after. */
    const parsedHas = async (page: Page, html: string, selector: string) => {
      const blank = await page.context().newPage();
      try {
        return await blank.evaluate(([html, selector]) => new DOMParser().parseFromString(html!, 'text/html').querySelector(selector!) !== null, [html, selector]);
      } finally {
        await blank.close();
      }
    };
    const link = 'a[href="/llms.txt"][target="_blank"][rel="noreferrer"][data-instructions]';
    const named = async () => ({
      head: await page.getAttribute('head link[rel=alternate][type="text/plain"]', 'href'),
      first: await page.getAttribute(`#first ${link}`, 'href'),
      // The document as served, fetched by the page (its cookie, its
      // state) and parsed in a blank page of the same context: the page's
      // own policy refuses a `DOMParser` (Trusted Types).
      served: await parsedHas(page, await page.evaluate(async () => (await fetch(location.href)).text()), `#first ${link}`),
      remote: await page.evaluate(() => document.documentElement.hasAttribute('data-remote')),
    });
    await load(run);
    const strict = await named();
    check('the strict page names /llms.txt in its head and under the first box, in a tab of its own', strict.head === '/llms.txt' && strict.first === '/llms.txt' && strict.served && !strict.remote, strict);
    await turnOn(run);
    const remote = await named();
    check('…and the page in its remote state', remote.head === '/llms.txt' && remote.first === '/llms.txt' && remote.served && remote.remote, remote);
  },

  async address(run) {
    const { page, check } = run;
    await load(run);
    await openSample(page);
    const asking = heardAtHost.length;
    await send(page, hostAddress('gcat.parquet'), 'keys');
    const over = await settle(() => page.textContent('#remote-ask [data-ask=over]', { timeout: 1000 }).catch(() => null), (t) => !!t);
    check('strict: an address typed over the sample asks, naming what closes', !!over?.includes('gcat.parquet and its views close with the reload') && heardAtHost.length === asking, over);
    await page.keyboard.press('Escape');
    await settle(() => page.$('[data-ask]'), (ask) => ask === null, 5000);
    const keptSample = await view(page);
    check('…Escape keeps the sample, nothing asked of the host', keptSample?.source.kind === 'sample' && (await page.$('[data-ask]')) === null && heardAtHost.length === asking, keptSample?.source);
    const keptStrict = await settle(() => kept(page), (k) => !!k?.reply.includes("wasn't opened"));
    check("…the kept answer says what became of the address, not the ask's title", keptStrict?.command === hostAddress('gcat.parquet') && keptStrict.reply === "gcat.parquet wasn't opened. gcat.parquet is still open." && !(await keptUnsaid(page)), keptStrict);
    await send(page, hostAddress('gcat.parquet'), 'keys');
    await page.waitForSelector('#remote-ask [data-ask=over]', { timeout: STEP });
    await until('the ask focused on its yes', () => page.evaluate(() => document.activeElement?.hasAttribute('data-ask-allow') ?? false), (focused) => focused, 5000);
    run.leaving = true;
    await Promise.all([page.waitForURL((u) => u.hash.length > 1, { timeout: TIMEOUT }), page.keyboard.press('Enter')]);
    await firstFrame(page);
    run.leaving = false;
    // The reload is at `/`, the address after its `#`, with no `?bench`:
    // the open is read from the page's own live region.
    const opening = await settle(() => page.textContent('[data-opening]', { timeout: 1000 }).catch(() => null), (t) => !!t?.startsWith('gcat.parquet is open'), TIMEOUT);
    const fetched = heardAtHost.length > asking;
    check('…Enter allows: the page remote, the address open in its place', (await page.evaluate(() => document.documentElement.hasAttribute('data-remote'))) && !!opening?.startsWith('gcat.parquet is open') && fetched, { opening, fetched });
    // The remote page with `?bench`, the sample open: an address over it.
    run.leaving = true;
    await page.goto(benchUrl());
    await firstFrame(page);
    run.leaving = false;
    await locked(page);
    await hydrated(page);
    await openSample(page);
    await settle(() => idle(page), (quiet) => quiet, 5000);
    const second = hostAddress('second.parquet');
    const asked2 = heardAtHost.length;
    await send(page, second, 'keys');
    const replace = await settle(() => page.textContent('#remote-ask [data-ask=replace]', { timeout: 1000 }).catch(() => null), (t) => !!t);
    check('remote: an address over the file asks (Context 7), nothing asked of the host', !!replace?.includes('Open this file in place of gcat.parquet?') && heardAtHost.length === asked2, replace);
    await page.keyboard.press('Escape');
    await settle(() => page.$('[data-ask]'), (ask) => ask === null, 5000);
    check('…Escape keeps it', (await view(page))?.source.kind === 'sample' && heardAtHost.length === asked2);
    const keptRemote = await settle(() => kept(page), (k) => !!k?.reply.includes("wasn't opened"));
    check("…the kept answer says so, said aloud", keptRemote?.command === second && keptRemote.reply === "second.parquet wasn't opened. gcat.parquet is still open." && !(await keptUnsaid(page)), keptRemote);
    // A link's address arriving over a typed address's ask takes the
    // ask's place: turned down, it says nothing under the typed address's
    // command, whose kept answer stays the ask's title.
    const typed = hostAddress('typed.parquet');
    await send(page, typed, 'keys');
    await page.waitForSelector('#remote-ask [data-ask=replace]', { timeout: STEP });
    const titled = await settle(() => kept(page), (k) => k?.command === typed);
    await page.evaluate((link) => {
      location.hash = `#${link}`;
    }, hostAddress('linked.parquet'));
    await page.waitForSelector('[data-ask=open] [data-ask-not-now]:not([aria-disabled])', { timeout: STEP });
    await page.click('[data-ask=open] [data-ask-not-now]');
    await settle(() => page.$('[data-ask]'), (ask) => ask === null, 5000);
    const afterLink = await kept(page);
    check("…a link's ask in its place, turned down: the typed address's kept answer left as it was", titled?.command === typed && afterLink?.command === typed && afterLink.reply === titled.reply && !afterLink.reply.includes("wasn't opened") && (await page.$('[data-ask]')) === null, { titled, afterLink });
    // An address its host has no file at: "Open the file", the probe
    // refused, the sample kept; the kept answer holds the refusal, unsaid
    // where the notice says it.
    const missing = hostAddress('missing.parquet');
    run.missing = missing;
    await send(page, missing, 'keys');
    await page.waitForSelector('#remote-ask [data-ask=replace]', { timeout: STEP });
    await until('the ask focused on its yes', () => page.evaluate(() => document.activeElement?.hasAttribute('data-ask-allow') ?? false), (focused) => focused, 5000);
    await page.keyboard.press('Enter');
    const refusedAt = await settle(() => kept(page), (k) => !!k?.reply.includes('is still open'), TIMEOUT);
    const notice = await page.textContent('[data-notice] [data-notice-text]', { timeout: 1000 }).catch(() => null);
    check(
      '…a refused address: the kept answer holds the refusal, unsaid where the notice says it',
      refusedAt?.command === missing && / has no file at that address\. gcat\.parquet is still open\./.test(refusedAt.reply) && notice === refusedAt.reply && (await keptUnsaid(page)) && (await view(page))?.source.kind === 'sample',
      { refusedAt, notice, unsaid: await keptUnsaid(page) },
    );
    run.missing = undefined;
    await send(page, second, 'keys');
    await page.waitForSelector('#remote-ask [data-ask=replace]', { timeout: STEP });
    await until('the ask focused on its yes', () => page.evaluate(() => document.activeElement?.hasAttribute('data-ask-allow') ?? false), (focused) => focused, 5000);
    await page.keyboard.press('Enter');
    const opened = await settle(() => view(page), (v) => v?.source.name === 'second.parquet', TIMEOUT);
    check('…Enter opens it in its place', opened?.source.name === 'second.parquet', opened?.source);
    await turnOff(run);
  },

  async phone(run) {
    const { page, check } = run;
    await load(run);
    await openSample(page);
    const { plain } = await copyWithRanges(page);
    check("at a phone, Share's drawer: the plain context", parse(plain.text).json !== null && plain.line === `Context copied: ${GCAT_EXPECTED.length} columns, no cell text.`, plain.line);
    const rowsCopy = await copyFromShare(page, true);
    check('…and with sample rows', parse(rowsCopy.text).json?.sample?.rows.length === 5 && /Cell text is in it\.$/.test(rowsCopy.line ?? ''), rowsCopy.line);
    await send(page, 'which orbits are the busiest?');
    await page.waitForSelector('#command-bar [data-sentence][data-answered]', { timeout: STEP });
    const count = (await clip(page)).length;
    await page.click('#command-bar [data-copy-context]');
    const copied = await settle(() => clip(page), (c) => c.length > count);
    const line = await settle(() => page.textContent('#command-bar [data-context-line]').catch(() => null), (t) => !!t?.startsWith('Context copied'));
    check("…the sentence's Copy context in the bar's sheet", copied.length === count + 1 && !!line?.startsWith(`Context copied: ${GCAT_EXPECTED.length} columns, no cell text.`), line);
    await escapeBar(page);
  },
};

const idle = (page: Page) => page.evaluate(() => ((globalThis as CheckGlobal).__tychoViews?.tasks.length ?? 0) === 0);

/** The switch turned on as a visitor turns it, by its form (`remote.ts`). */
async function turnOn(run: Run & { leaving?: boolean }): Promise<void> {
  const { page } = run;
  run.leaving = true;
  await page.goto(`${ORIGIN}/remote/on`);
  await Promise.all([
    page.waitForURL((u) => u.pathname === '/', { timeout: TIMEOUT }),
    page.evaluate(() => {
      const form = document.createElement('form');
      form.method = 'post';
      form.action = '/remote/on';
      document.body.append(form);
      form.submit();
    }),
  ]);
  await page.goto(benchUrl());
  await firstFrame(page);
  run.leaving = false;
  if (!(await page.evaluate(() => document.documentElement.hasAttribute('data-remote')))) throw new Error('the switch turned on, and the page came back strict');
}
/** The switch turned off by its form, so the next scenario's page is strict. */
async function turnOff(run: Run & { leaving?: boolean }): Promise<void> {
  const { page } = run;
  run.leaving = true;
  await page.goto(`${ORIGIN}/remote/off`);
  await page.evaluate(() => {
    const form = document.createElement('form');
    form.method = 'post';
    form.action = '/remote/off';
    document.body.append(form);
    form.submit();
  });
  await page.waitForURL((u) => u.pathname === '/', { timeout: TIMEOUT }).catch(() => {});
  run.leaving = false;
}

/** Each example in `/llms.txt`: lines run before it (by script, not the
 *  way under check), the view it ends in, and lines that take it back to
 *  the file's own view. On an orders CSV of 1,500 rows. */
interface Example {
  setup?: string[];
  expect?: ((v: ViewState) => boolean) | 'answer';
  marked?: number;
  find?: string;
  download?: true;
  after?: string[];
  /** Logs no entry of its own: its kept reply, read instead. */
  unlogged?: RegExp;
  /** Run on a workbook, dropped for it. */
  book?: true;
}
const filtered = (column: string) => (v: ViewState) => (v.filters ?? []).some((f) => f.column === column);
const grouping = (v: ViewState) => !!v.of && 'grouping' in v.of;
const EXAMPLES: Record<string, Example> = {
  '{"filter": {"column": "amount", "op": ">=", "value": 100}}': { expect: filtered('amount'), after: ['clear filters'] },
  '{"filter": {"column": "status", "op": "in", "value": ["paid", "refunded"]}}': { expect: filtered('status'), after: ['clear filters'] },
  '{"filter": {"column": "ordered_on", "op": "between", "value": ["2026-03-01", "2026-03-31"]}}': { expect: filtered('ordered_on'), after: ['clear filters'] },
  '{"filter": {"column": "ordered_on", "period": "month", "op": "=", "value": "2026-03-01"}}': { expect: filtered('ordered_on'), after: ['clear filters'] },
  '{"filter": {"column": "notes", "op": "contains", "value": "gift"}}': { expect: filtered('notes'), after: ['clear filters'] },
  '{"filter": {"column": "amount", "op": "is null"}}': { expect: filtered('amount'), after: ['clear filters'] },
  '{"sort": {"column": "ordered_on", "direction": "desc"}}': { expect: (v) => v.sort?.column === 'ordered_on' && v.sort.direction === 'desc', after: ['clear sort'] },
  '{"find": "brandt"}': { find: 'brandt' },
  '{"clear": "filters"}': { setup: ['filter amount >= 100'], expect: (v) => !(v.filters ?? []).length },
  '{"clear": "sort"}': { setup: ['sort amount desc'], expect: (v) => !v.sort },
  '{"clear": "all"}': { setup: ['filter amount >= 100', 'sort amount desc'], expect: (v) => !v.sort && !(v.filters ?? []).length },
  '{"clear": {"filter": "amount"}}': { setup: ['filter amount >= 100', 'filter status = paid'], expect: (v) => (v.filters ?? []).length === 1 && v.filters![0]!.column === 'status', after: ['clear filters'] },
  '{"hide": ["notes", "country"]}': { expect: (v) => ['notes', 'country'].every((name) => v.columns.find((c) => c.name === name)?.hidden), after: ['show all'] },
  '{"show": ["notes"]}': { setup: ['hide notes'], expect: (v) => !v.columns.find((c) => c.name === 'notes')?.hidden },
  '{"show": "all"}': { setup: ['hide notes, country'], expect: (v) => v.columns.every((c) => !c.hidden) },
  '{"pin": {"column": "order_id"}}': { expect: (v) => v.pinned === 1 && v.columns[0]?.name === 'order_id', after: ['unpin order_id'] },
  '{"unpin": {"column": "order_id"}}': { setup: ['pin order_id'], expect: (v) => !v.pinned },
  '{"jump": {"row": 1204}}': { marked: 1203 },
  '{"group": {"keys": ["country"], "summaries": ["sum(amount)", "avg(amount)"]}}': { expect: grouping, after: ['undo'] },
  '{"group": {"keys": [{"column": "ordered_on", "period": "month"}]}}': { expect: grouping, after: ['undo'] },
  '{"group": {"keys": ["country"], "across": "status"}}': { expect: (v) => grouping(v) && !!v.of!.grouping!.across, after: ['undo'] },
  '{"rows": ["DE"]}': { setup: ['group country'], expect: (v) => !v.of && filtered('country')(v), after: ['undo', 'undo'] },
  '{"rows": "all"}': { setup: ['group country'], expect: (v) => !!v.of && 'allRows' in v.of, after: ['undo', 'undo'] },
  '{"top": {"column": "country", "count": 10}}': { expect: 'answer' },
  '{"nulls": {"column": "amount"}}': { expect: 'answer' },
  '{"distinct": {"column": "customer"}}': { expect: 'answer' },
  '{"duplicates": ["customer", "ordered_on"]}': { expect: grouping, after: ['undo'] },
  '{"undo": {}}': { setup: ['filter amount >= 100'], expect: (v) => !(v.filters ?? []).length, unlogged: /^(Back to: |Undid )/ },
  '{"sql": {}}': { expect: 'answer' },
  '{"export": "csv"}': { download: true },
  '{"export": "xlsx"}': { download: true },
  '{"export": "parquet"}': { download: true },
  '{"export": "jsonl"}': { download: true },
  '{"read": {"columns": [{"column": "order_id", "as": "text"}]}}': { expect: (v) => !!v.source.read, after: ['read as found'] },
  '{"read": {"dates": "day first"}}': { expect: (v) => !!v.source.read, after: ['read as found'] },
  '{"read": "as found"}': { setup: ['read dates day first'], expect: (v) => !v.source.read },
  '{"read": {"columns": [{"column": "due", "as": "dates"}]}}': { book: true, expect: (v) => !!v.source.read?.as_dates?.includes('due') },
  '{"read": {"header": 4}}': { book: true, expect: (v) => v.source.read?.header === 4 && v.columns.length === 2 },
  '{"read": {"sheet": "March"}}': { book: true, expect: (v) => v.source.sheet === 'March' },
};

// ---------------------------------------------------------------- the run

const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };
let failures = 0;
try {
  for (const name of BROWSERS) {
    const type = ENGINES[name];
    if (!type) throw new Error(`no browser "${name}"`);
    const browser: Browser = await type.launch();
    try {
      for (const scenario of SCENARIOS) {
        const outcomes: Outcome[] = [];
        const errors: string[] = [];
        const heard: Heard[] = [];
        const context = await browser.newContext({ viewport: scenario === 'phone' ? PHONE : WIDE, hasTouch: scenario === 'phone', acceptDownloads: true });
        await context.addInitScript(instrument);
        const page = await context.newPage();
        const run: Run & { leaving?: boolean } = { page, context, browser: name, check: (what, ok, value) => outcomes.push({ what, ok, detail: value === undefined ? '' : detail(value) }) };
        page.on('pageerror', (error) => {
          if (!run.leaving) errors.push(error.message);
        });
        page.on('console', (message) => {
          if (message.type() !== 'error' || run.leaving) return;
          if (run.missing && message.location().url === run.missing && message.text().startsWith('Failed to load resource')) return;
          errors.push(message.text());
        });
        // A request belongs to the page as it stands when it's made: strict
        // until a load comes back marked remote.
        page.on('request', (request) => {
          if (/^(data|blob):/.test(request.url())) return;
          heard.push({ url: request.url(), strict: !run.remote });
        });
        page.on('framenavigated', async (frame) => {
          if (frame !== page.mainFrame()) return;
          run.remote = await page.evaluate(() => document.documentElement.hasAttribute('data-remote')).catch(() => run.remote);
        });
        try {
          await scenarios[scenario]!(run);
        } catch (error) {
          outcomes.push({ what: 'the scenario finished', ok: false, detail: error instanceof Error ? error.message.split('\n')[0]! : String(error) });
        } finally {
          await context.close();
        }
        const elsewhere = heard.filter((h) => h.strict && new URL(h.url).origin !== ORIGIN).map((h) => h.url);
        outcomes.push({ what: 'on the strict page, no request left its origin', ok: elsewhere.length === 0, detail: elsewhere.slice(0, 3).join(', ') });
        const instructions = heard.filter((h) => /^\/llms(-actions\.json|\.txt)$/.test(new URL(h.url).pathname)).map((h) => h.url);
        outcomes.push({ what: 'the page never requested the instructions', ok: instructions.length === 0, detail: instructions.join(', ') });
        for (const error of errors) outcomes.push({ what: 'no console error', ok: false, detail: error });
        for (const outcome of outcomes) {
          if (!outcome.ok) failures += 1;
          console.log(`${name.padEnd(9)}${scenario.padEnd(9)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}${outcome.detail ? `: ${outcome.detail}` : ''}`);
        }
      }
    } finally {
      await browser.close();
    }
  }
} finally {
  server.close();
}
// The files written here are left for whoever ran it to remove.
console.log(`\nleft: ${dir}`);
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
