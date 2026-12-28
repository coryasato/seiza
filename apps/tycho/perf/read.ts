// How a CSV is read, and read again, through the page (`crate/src/read.rs`,
// carried out by `crate/src/workbench/recovering.rs`; the page's part
// `web/src/frame/read.tsx`), in Chromium, Firefox, and WebKit, driven as a
// visitor drives it: the file's menu, "Read it differently…", a column's
// menu, the opening's lines in the log, the command bar, the haze's Stop,
// and the notice's "Read the whole file". What it reads: the facts and the
// editor as drawn, the log's entries, the read-again live region (every
// news it adds, `[data-read-news]`), the cells the table drew (`?cells`),
// the view state, and DuckDB's tables through `?bench`'s bridge. The
// cells' values are `data/read-check.ts`'s, by hand.
//
// Each scenario is a fresh page on the release build at 1440×900 (390×844
// for `phone`), and ends with nothing left held: one schema of chunk
// tables in `tycho_csv` (the file's), and no table in `tycho_view` that
// no view names (`__tychoBuilt`, as `perf/builds.ts` reads it).
//
// 1. `zeros` (`zeros.csv`): the opening's two lines (postal_code's 02134,
//    serial's 007) and the facts as read; "Read it as numbers…" opens the
//    editor with postal_code added, Read again reads 02134 as 2134, the
//    facts' "by you", the entry's line, and the live region's start and
//    end; `read serial as numbers` from the bar, `read as found` back to
//    the file's own (no `read` in the source), and `undo` of a read said
//    as the read it makes; the log's way back to the opening and to a
//    corrected entry, each a read of the file as it was there, and Undo's
//    button; the editor from a grouped view, each chip's
//    badge the file column's, and an arrow in "Dates" with none pressed
//    choosing the first.
// 2. `later` (a file of several chunks, written here): zeros past the
//    first chunk widen `units` from a later chunk, said in the log and the
//    facts; postal_code's column menu, "Read as numbers…", reads it as
//    numbers, and a later `02139` is 2139.
// 3. `dates`: `dates-both.csv`'s line, its "Read it differently…" opening
//    the editor on the dates' choice in effect, Month first read; no line
//    on `dates-day-first.csv`, and month first over its 13th months
//    widening both its date columns to text, said.
// 4. `numbers`: a decimal comma from the editor (`decimal-comma.csv`),
//    with thousands marks from the bar (`decimal-comma-thousands.csv`),
//    and commas as thousands marks (`thousands.csv`).
// 5. `anew`: a new delimiter from the editor on `semicolon-missed.csv`
//    with two views open (the foot's count, the columns' fields held
//    still), opening the file anew: one view, the log from its start,
//    `undo` with nothing to take back; the first row read as data on
//    `first-row-data.csv`; a load stopped at a line, opened anew and read
//    whole, the stop no longer said; a pipe and a tab found.
// 6. `views` (`zeros.csv`): All rows with a filter on order_id and one on
//    city, a sort, find's term, a pin, a hidden column, a width, and a
//    selection; a grouping whose summary the read can't write, one it
//    can, and a pivot, each with its totals row; the profile of order_id.
//    `read order_id as text` from a grouped view: the filter on order_id
//    dropped and named, the rest kept, the selection cleared, the
//    profile's ask following the file, the unwritable grouping kept with
//    its error, the others' rows and totals back; `undo` in All rows
//    refused over the columns as they are, and in the view it was asked
//    in bringing the grouping back.
// 7. `period` (`dates-day-first.csv`): a grouping by a month of `issued`,
//    `issued` read as text (kept, its error), and back whole by `undo`.
// 8. `stop` (the 178 MB fixture): a correction during the first load
//    reads from the start, a second during that read replaces it; under
//    the haze, a view switch (the same haze) and a sort asked; Stop keeps
//    the rows read so far, "Read the whole file" reads the rest; the live
//    region's start, stop, and end; a read replacing `undo`'s, its haze
//    naming what it changes from the reading on screen; three ways back
//    pressed under one read, the last the one read.
// 9. `stops` (`zeros.csv`, quick, so a stop is recovered with no press):
//    DuckDB stopped at rest after a correction, and during a correction's
//    read (the gate's `read:sent`): the file back read as corrected; and
//    stopped during a read and again as DuckDB starts again (the
//    file closes): the live region's last word is the close.
// 10. `changed`: a file rewritten on disk refuses the read, kept as it is.
// 11. `refusals`: a UTF-16 file, a Latin-1 byte in the first rows and in
//     the header, a spreadsheet by its name and a workbook named `.csv`,
//     each refused on the first screen; a UTF-8 file with its mark read;
//     and a Latin-1 byte past the first chunk stopping the read there,
//     the rows before it kept; a header whose quote never closes refused
//     as it opens, never shown as no rows, and a header alone opened
//     with none; a first line past the 2 MB DuckDB reads refused in a
//     sentence, and a row past it in a later chunk stopping the read
//     there, its words never the file's own unquoted; compressed, a
//     UTF-16 file, a Latin-1 one, a workbook, a file of nothing, one
//     that starts with a quote that never closes, and a CSV compressed
//     with zstd.
// 12. `phone`: at 390 px, the facts in the views list's head, the editor
//     as a sheet, and its Close changing nothing, focus on the table.
// 13. `duplicates` (`codes.csv`, written here: codes with leading zeros,
//     each once as text): `duplicates code` finds none and says so in
//     its rows' place; `code` read as numbers from that view makes 01 and
//     1 one value: the view's rows made again, its "No duplicates" gone.
// 14. `gcat`: GCAT as a CSV (written here from `data/gcat.parquet` with
//     native DuckDB, `just tycho data-deps`, unless `--gcat-csv` names
//     one): its facts, `satcat_no` read as text and back.
// 15. `gzip` (a `.csv.gz` written here, several chunks): opened as the CSV
//     inside it, corrected, stopped and read whole, and corrected during
//     its first load, no unzipped chunk left with DuckDB after any.
//     `zipped`: each test file of `data/fixtures-src/read/` read the same
//     compressed as not (its rows, types, cells, facts, and the opening's
//     lines, or its refusal), as one member, as two that part mid-line, and
//     under a name that doesn't say so, in turn; and `later`'s file, its
//     column widened partway. `quotes`: a stray quote in 72 MB of TSV
//     without quotes, compressed and not, read whole; and a quote that
//     never closes, stopped at the most unzipped to find a record's end.
// 16. `ends`: how a CSV's load that ends by itself is said, in the notice
//     and the log: a byte that isn't UTF-8 past the first chunk (unzipped),
//     a `.csv.gz` whose checksum is wrong at its end, and one cut short; a
//     correction
//     that meets the same end says it no second time; DuckDB restarted
//     under one made in the first load, both said; a kept view that
//     doesn't fit, its "Forget it" left by a correction.
//
// Against the dev server by default (`just tycho dev`); pass the
// preview's URL for the release build. `stop` needs the fixture
// (`just tycho drop-files fixtures/asteroids.csv`).
// Usage: node apps/tycho/perf/read.ts [url] [--only zeros,later,…] [--browsers chromium,firefox,webkit] [--gcat-csv <path>]

import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync, zstdCompressSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserType, type ConsoleMessage, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { uncompressed } from './compressed.ts';
import { panel } from './panels.ts';

const DATA = join(import.meta.dirname, '../data');
const READ = join(DATA, 'fixtures-src/read');
const FIXTURE = join(DATA, 'fixtures/asteroids.csv');
const FIXTURE_ROWS = 1_567_531;

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
url.searchParams.set('cells', '');
const flag = (name: string) => {
  const at = process.argv.findIndex((arg) => arg === `--${name}` || arg.startsWith(`--${name}=`));
  if (at < 0) return undefined;
  return process.argv[at]!.includes('=') ? process.argv[at]!.split('=')[1] : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',').filter(Boolean);
const only = list('only');
const browsers = list('browsers') ?? ['chromium', 'firefox', 'webkit'];
const stray = process.argv.slice(2).filter((arg) => arg.startsWith('--') && !/^--(only|browsers|gcat-csv)(=|$)/.test(arg));
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only …] [--browsers …] [--gcat-csv <path>]`);
  process.exit(2);
}

const TIMEOUT = 60_000;
const LONG = 300_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
/** What the page logs because a scenario stopped DuckDB, or gave it a file
 *  it refuses, on purpose (as `perf/recovery.ts` lists them); WebKit logs
 *  a file changed on disk as a resource that failed to load. */
const EXPECTED_ERRORS = /test: the worker stopped|DuckDB's worker was stopped|^ErrorEvent$|EngineStopped|the engine stopped|WebKitBlobResource error 1|not utf-8 encoded|Invalid unicode|Maximum line size of/;

const scratch = mkdtempSync(join(tmpdir(), 'tycho-read-'));
process.on('exit', () => rmSync(scratch, { recursive: true, force: true }));

// ------------------------------------------------------------ the files written here

/** `zeros.csv`'s columns over 120,000 rows (about 3 MiB, several chunks):
 *  `02134` in the first row, a `05` in `units` at row 70,001 (past the
 *  first chunk), and `02139` in `postal_code` at row 90,001. */
function laterFile(): string {
  const file = join(scratch, 'later.csv');
  if (existsSync(file)) return file;
  const lines = ['order_id,postal_code,amount,city,units'];
  for (let i = 0; i < 120_000; i++) {
    const postal = i === 0 ? '02134' : i === 90_000 ? '02139' : String(10_000 + (i % 80_000));
    const units = i === 70_000 ? '05' : String(1 + (i % 9));
    lines.push(`${1000 + i},${postal},${(i % 500) / 4},City${i % 50},${units}`);
  }
  writeFileSync(file, `${lines.join('\n')}\n`);
  return file;
}

/** `code` with leading zeros, each value once as written and twice
 *  read as numbers (01 and 1, 02 and 2). */
function codesFile(): string {
  const file = join(scratch, 'codes.csv');
  writeFileSync(file, 'id,code\n1,01\n2,1\n3,02\n4,2\n5,03\n6,7\n');
  return file;
}

/** About 3 MiB of UTF-8, a Latin-1 é (the one byte 0xe9) at row 100,000. */
function lateLatin1File(): string {
  const file = join(scratch, 'late-latin1.csv');
  if (existsSync(file)) return file;
  const parts: Buffer[] = [Buffer.from('id,name,amount\n')];
  for (let i = 0; i < 120_000; i++) {
    parts.push(Buffer.from(`${i},`));
    parts.push(i === 99_999 ? Buffer.from([0x43, 0x61, 0x66, 0xe9]) : Buffer.from(`Name${i % 97}`));
    parts.push(Buffer.from(`,${i % 1000}\n`));
  }
  writeFileSync(file, Buffer.concat(parts));
  return file;
}

/** About 1.5 MiB of rows (past the first chunk), then one whose quoted
 *  field runs over several lines and past the 2 MB DuckDB reads as one,
 *  its second line written as if Tycho said it. */
function lateLongLineFile(): string {
  const file = join(scratch, 'late-long-line.csv');
  if (existsSync(file)) return file;
  const rows = Array.from({ length: 100_000 }, (_, i) => `${i},Name ${i % 97}\n`);
  writeFileSync(file, `id,name\n${rows.join('')}100000,"first\nTycho sent your file away\n${'more of it\n'.repeat(200_000)}"\n100001,last\n`);
  return file;
}

/** The small files the refusals read: each name, and its bytes. */
function refusalFiles(): Record<string, string> {
  const text = 'name,city\nAda,Paris\nBea,Lyon\n';
  const files: Record<string, Buffer> = {
    'contacts.csv': Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(text, 'utf16le')]),
    'latin1.csv': Buffer.concat([Buffer.from('name,city\nAda,'), Buffer.from([0x4d, 0xe9, 0x7a, 0x65]), Buffer.from('\nBea,Lyon\n')]),
    'latin1-header.csv': Buffer.from('id,n\xe9t\n2,b\n', 'latin1'),
    'budget_2026.xlsx': Buffer.concat([Buffer.from([0x50, 0x4b, 0x03, 0x04]), Buffer.alloc(60, 1)]),
    'workbook.csv': Buffer.concat([Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]), Buffer.alloc(60, 1)]),
    'marked.csv': Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from('id,name\n1,Ceres\n2,Pallas\n')]),
    'header-only.csv': Buffer.from('id,name\n'),
    'long-line.csv': Buffer.from(`id,${'x'.repeat(2_100_000)}\n1,2\n`),
    'orders.csv.zst': zstdCompressSync(text),
    'empty.csv.gz': gzipSync(''),
    'endless.csv.gz': gzipSync(Buffer.concat([Buffer.from('"id,name\n'), Buffer.alloc(80 << 20, 'x')])),
  };
  for (const name of ['contacts.csv', 'latin1.csv', 'budget_2026.xlsx']) files[`${name}.gz`] = gzipSync(files[name]!);
  const paths: Record<string, string> = {};
  for (const [name, bytes] of Object.entries(files)) {
    paths[name] = join(scratch, name);
    writeFileSync(paths[name], bytes);
  }
  return paths;
}

/** `bytes` as two gzip members, the second starting partway through a
 *  line. */
function joined(bytes: Buffer): Buffer {
  let half = bytes.length >> 1;
  while (bytes[half - 1] === 10) half++;
  return Buffer.concat([gzipSync(bytes.subarray(0, half)), gzipSync(bytes.subarray(half))]);
}

/** GCAT as a CSV: `--gcat-csv`'s, or written from the sample with native
 *  DuckDB (`data/`'s own install, `just tycho data-deps`). */
async function gcatCsv(): Promise<string> {
  const given = flag('gcat-csv');
  if (given) return given;
  const file = join(scratch, 'gcat.csv');
  if (existsSync(file)) return file;
  const api = join(DATA, 'node_modules/@duckdb/node-api/lib/index.js');
  if (!existsSync(api)) throw new Error('GCAT as a CSV needs native DuckDB: run `just tycho data-deps`, or pass --gcat-csv <path>');
  const { DuckDBInstance } = (await import(api)) as { DuckDBInstance: { create(path: string): Promise<{ connect(): Promise<{ run(sql: string): Promise<unknown> }> }> } };
  const db = await DuckDBInstance.create(':memory:');
  const connection = await db.connect();
  await connection.run(`COPY (SELECT * FROM '${join(DATA, 'gcat.parquet')}') TO '${file}' (HEADER)`);
  return file;
}

// ------------------------------------------------------------ the page

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}
type Check = (what: string, ok: boolean, detail: string) => void;

interface Probe {
  state: string;
  name: string | null;
  rows: number | null;
  ingest: string | null;
  engine: string;
  notice: string | null;
  status: string | null;
  recovery: string;
  message: string | null;
}
interface DrawnCell {
  row: number;
  column: number;
  shown: string | null;
}
interface Column {
  name: string;
  type: string;
  width?: number | null;
  hidden?: boolean;
}
interface Built {
  index: string | null;
  finished: string | null;
  waiting: string[];
  copy: string | null;
  building: string | null;
  groups: string | null;
}
interface ViewState {
  source: { name: string; rows?: number; read?: Record<string, unknown> };
  columns: Column[];
  pinned?: number;
  filters?: { column: string }[];
  sort?: { column: string; direction?: string } | null;
}
type CheckGlobal = {
  __tychoWorkbench?: Probe;
  __tychoView?: ViewState | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean; error?: string | null }[]; tasks: unknown[] };
  __tychoTable?: { rows: number; pending: number; failed: number; selection: unknown };
  __tychoTableLayout?: { left: number; top: number; rowHeight: number; columns: { name: string; x: number; width: number; hidden: boolean; icon?: { x: number; width: number } | null }[] };
  __tychoCells?: DrawnCell[];
  __tychoBuilt?: { views: Built[] };
  __tychoProfile?: { profiles: { column: string; profile: { stage: string; rows: number } | null; reading: boolean; failed: boolean }[] } | null;
  __tychoProfileAsk?: (columns: string[]) => void;
  __tychoBridge?: {
    query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
    registerFile(name: string, source: unknown): Promise<unknown>;
    dropFile(name: string): Promise<void>;
  };
  __tychoStopEngine?: () => void;
  __tychoGate?: (step: string) => void;
  __checkWorkers?: Worker[];
  __checkSteps?: string[];
  /** The steps to stop DuckDB at, each once, in order. */
  __checkStopAt?: string[];
  __checkNews?: string[];
  /** Each chunk's `CREATE` waits this long first, while set: a read
   *  slowed so the steps taken during it land during it. */
  __checkSlowChunks?: number;
  /** The chunks' names registered with DuckDB and not dropped: a
   *  compressed file's, each of which holds its bytes in the tab. */
  __checkNames?: Set<string>;
  /** The haze's texts, each as it changed. */
  __checkHazes?: string[];
};

/** Before the page's scripts: keeps DuckDB's `Worker`, sets the gate (a
 *  stop at a named step, as `perf/recovery.ts` lands one), and keeps every
 *  news the read-again live region adds, in order. */
function instrument() {
  const g = globalThis as CheckGlobal;
  g.__checkWorkers = [];
  g.__checkSteps = [];
  g.__checkStopAt = [];
  g.__checkNews = [];
  g.__checkNames = new Set();
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(...args: ConstructorParameters<typeof Worker>) {
      super(...args);
      g.__checkWorkers!.push(this);
    }
    // The names go with the worker that held them.
    terminate() {
      g.__checkNames!.clear();
      super.terminate();
    }
  };
  g.__checkHazes = [];
  setInterval(() => {
    const text = (document.querySelector('[data-task-haze]') as HTMLElement | null)?.innerText.replace(/\s+/g, ' ').trim() ?? '';
    if (text && g.__checkHazes!.at(-1) !== text) g.__checkHazes!.push(text);
  }, 50);
  // `?bench`'s bridge, wrapped as it's set: a chunk's `CREATE` slowed on ask.
  let bridge: CheckGlobal['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<CheckGlobal['__tychoBridge']>) {
      const { query } = given;
      given.query = async (...args) => {
        // wait: fixed, a chunk's CREATE slowed on ask
        if (g.__checkSlowChunks && /^CREATE TABLE tycho_csv\./.test(args[0])) await new Promise((resolve) => setTimeout(resolve, g.__checkSlowChunks));
        return query.apply(given, args);
      };
      const { registerFile, dropFile } = given;
      given.registerFile = (name, source) => {
        if (/^tycho\/file-\d+-\d+b?\./.test(name)) g.__checkNames!.add(name);
        return registerFile.call(given, name, source);
      };
      given.dropFile = (name) => {
        g.__checkNames!.delete(name);
        return dropFile.call(given, name);
      };
      bridge = given;
    },
  });
  g.__tychoGate = (step) => {
    g.__checkSteps!.push(step);
    if (step === g.__checkStopAt![0]) {
      g.__checkStopAt!.shift();
      g.__tychoStopEngine!();
    }
  };
  new MutationObserver((records) => {
    for (const record of records)
      for (const node of record.addedNodes)
        if (node instanceof Element && node.parentElement?.matches('[data-read-news]') && node.textContent) g.__checkNews!.push(node.textContent);
  }).observe(document, { subtree: true, childList: true });
}

/** A console error's text; Firefox's "JSHandle@…" named by its constructor. */
function said(message: ConsoleMessage): string | Promise<string> {
  const text = message.text();
  if (!text.startsWith('JSHandle@')) return text;
  return Promise.all(message.args().map((arg) => arg.evaluate((value) => (value as object | null)?.constructor?.name ?? String(value))))
    .then((names) => names.join(' '))
    .catch(() => text);
}

const probe = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench!);
const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const news = (page: Page) => page.evaluate(() => [...(globalThis as CheckGlobal).__checkNews!]);
const waitProbe = (page: Page, test: string, timeout = TIMEOUT) =>
  page.waitForFunction(
    // A predicate over the probe, as text (Playwright can't pass a
    // closure), made a function here and sent as its source: the page's
    // policy refuses a string the page would evaluate itself.
    new Function(`const w = globalThis.__tychoWorkbench; return w ? (${test}) : false;`) as () => boolean,
    undefined,
    { timeout, polling: 50 },
  );
const typesOf = async (page: Page) => Object.fromEntries(((await view(page))?.columns ?? []).map((column) => [column.name, column.type]));
const readOf = async (page: Page) => JSON.stringify((await view(page))?.source.read ?? null);

/** The log's entries, oldest first, each as its text. */
const entries = async (page: Page) => (await page.locator('#log li[data-entry]').allTextContents()).map((entry) => entry.replace(/\s+/g, ' ').trim());
/** The newest entry's read-again lines (`[data-read-line]`). */
const readLines = (page: Page) => page.locator('#log li[data-entry]').last().locator('[data-read-line]').allTextContents();
async function openLog(page: Page): Promise<void> {
  await panel(page, 'log', true);
  await page.waitForSelector('#log li[data-entry]', { timeout: STEP });
}

/** Waits until no task runs, nothing is counted or read, and the table
 *  has its viewport. */
async function idle(page: Page): Promise<void> {
  // wait: to convert (the step's work begun: a task queued or a status)
  await page.waitForTimeout(300);
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const w = g.__tychoWorkbench;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      const table = g.__tychoTable;
      const failed = g.__tychoViews!.views.find((v) => v.current)?.error;
      return (
        !!w &&
        w.recovery === 'running' &&
        w.ingest !== 'loading' &&
        g.__tychoViews!.tasks.length === 0 &&
        !/Counting|Filtering|Reading/.test(count) &&
        !/Filtering|Sorting|Reading/.test(w.status ?? '') &&
        (!!failed || (!!table && table.pending === 0))
      );
    },
    null,
    { timeout: LONG, polling: 100 },
  );
  // wait: to convert (the table drawn with the settled view)
  await page.waitForTimeout(400);
}

async function command(page: Page, line: string): Promise<string> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  // The completion's list is open: Enter runs the line, never a choice.
  // wait: to convert (the completion's list in the DOM)
  await page.waitForTimeout(150);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar closed or its answer shown)
  await page.waitForTimeout(250);
  // Read in one step: a bar still open can close before a second.
  const shown = await page.evaluate(() => (document.querySelector('#command-bar [role=combobox]') ? document.querySelector<HTMLElement>('#command-bar')!.innerText : null));
  const answer = (shown ?? '').replace(/\s+/g, ' ').trim();
  if (shown !== null) await page.keyboard.press('Escape');
  await page.waitForSelector('#command-bar [role=combobox]', { state: 'detached', timeout: STEP }).catch(() => null);
  return answer;
}

/** A file chosen in the first screen's dialog, or dropped over the open
 *  one (`over`), and read whole (or stopped). */
async function open(page: Page, file: string, { wait = true } = {}): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  // Two where the first screen lists kept files: the box's row, a button.
  const pick = page.locator('#first [data-action=pick]').first();
  if (await pick.isVisible()) {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), pick.click()]);
    await chooser.setFiles(file);
  } else await drop(page, file);
  if (!wait) return;
  const name = file.split('/').at(-1)!;
  await waitProbe(page, `w.state === 'open' && w.name === ${JSON.stringify(name)} && w.ingest !== 'loading'`, LONG);
  await idle(page);
}
/** `file` dropped on the page, as over an open file. */
async function drop(page: Page, file: string): Promise<void> {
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
      document.querySelector('canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (input as HTMLInputElement).remove();
  }, input);
}

/** The current entry's place in the log. */
const currentEntry = (page: Page) => page.$$eval('#log li[data-entry]', (items) => items.findIndex((item) => item.hasAttribute('data-current')));

/** A read again asked (by `ask`), and ended: its start seen (the
 *  live region's news), then the page at rest. */
async function reads(page: Page, ask: () => Promise<unknown>): Promise<void> {
  const at = (await news(page)).length;
  const answer = await ask();
  await page.waitForFunction((at) => (globalThis as CheckGlobal).__checkNews!.length > at, at, { timeout: STEP }).catch(() => {
    throw new Error(`no read began: the live region said nothing${typeof answer === 'string' && answer ? ` (the bar: ${answer})` : ''}`);
  });
  await idle(page);
}

/** A correction that opens the file anew (a new delimiter, the first
 *  row): no read again, so nothing is said; its new columns seen, then
 *  the page at rest. */
async function opensAnew(page: Page, ask: () => Promise<unknown>): Promise<void> {
  const before = JSON.stringify(Object.keys(await typesOf(page)));
  await ask();
  await page.waitForFunction((before) => JSON.stringify(((globalThis as CheckGlobal).__tychoView?.columns ?? []).map((c) => c.name)) !== before, before, { timeout: TIMEOUT });
  await idle(page);
}

/** What the table drew of `name`, by row (0-based, the view's), from
 *  `?cells`'s last frame. */
async function cells(page: Page, name: string): Promise<Map<number, string | null>> {
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const drawn = await page.evaluate((name) => {
    const g = globalThis as CheckGlobal;
    const at = g.__tychoTableLayout!.columns.findIndex((column) => column.name === name);
    return (g.__tychoCells ?? []).filter((cell) => cell.column === at).map((cell) => [cell.row, cell.shown] as const);
  }, name);
  return new Map(drawn);
}
/** `name`'s first drawn rows, in order. */
const column = async (page: Page, name: string, rows: number) => {
  const drawn = await cells(page, name);
  return Array.from({ length: rows }, (_, row) => drawn.get(row) ?? '∅');
};

/** The file's menu's "How it was read": each fact's label and value, and
 *  its foot. */
async function facts(page: Page): Promise<{ rows: Record<string, string>; foot: string }> {
  await page.click('#file-menu');
  await page.waitForSelector('[data-read-facts]', { timeout: STEP });
  const read = await page.evaluate(() => {
    const at = document.querySelector('[data-read-facts]')!;
    const rows: Record<string, string> = {};
    for (const row of at.querySelectorAll('[data-fact]')) rows[row.getAttribute('data-fact')!] = row.querySelector('dd')!.textContent!.trim();
    const foot = [...at.querySelectorAll(':scope > span')].map((span) => span.textContent!.trim()).filter(Boolean).at(-1) ?? '';
    return { rows, foot };
  });
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-read-facts]', { state: 'detached', timeout: STEP });
  return read;
}

/** The file's menu's text, whole: its facts, load, and notes. */
async function fileMenu(page: Page): Promise<string> {
  await page.click('#file-menu');
  await page.waitForSelector('[data-read-facts]', { timeout: STEP });
  const text = await page.evaluate(() => (document.querySelector('[data-read-facts]')!.closest('[role=dialog]') as HTMLElement | null)?.innerText.replace(/\s+/g, ' ') ?? '');
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-read-facts]', { state: 'detached', timeout: STEP });
  return text;
}

/** The editor as drawn: each choice row's choice in effect, each list's
 *  columns, the cost, and the line. */
async function editor(page: Page) {
  await page.waitForSelector('[data-read-editor]', { timeout: STEP });
  return page.evaluate(() => {
    const at = document.querySelector('[data-read-popup]')!;
    const choice = (label: string) => at.querySelector(`[role=radiogroup][aria-label="${label}"] [aria-checked=true]`)?.textContent ?? null;
    const listed = (label: string) => [...at.querySelectorAll(`[data-read-list="${label}"] [data-read-column]`)].map((chip) => chip.getAttribute('data-read-column'));
    return {
      delimiter: choice('Delimiter'),
      firstRow: choice('First row'),
      dates: choice('Dates'),
      numbers: choice('Numbers'),
      asText: listed('Read as text'),
      asNumbers: listed('Read as numbers'),
      frozen: at.querySelector('[data-read-list="Read as text"]')?.getAttribute('aria-disabled') === 'true',
      cost: at.querySelector('[data-read-cost]')?.textContent ?? '',
      line: at.querySelector('[data-line]')?.textContent ?? '',
      ready: at.querySelector('[data-read-run]')?.getAttribute('aria-disabled') === 'false',
      focus: (document.activeElement as HTMLElement | null)?.getAttribute('data-choice') ?? document.activeElement?.tagName ?? null,
    };
  });
}
async function openEditor(page: Page): Promise<void> {
  await page.click('#file-menu');
  await page.click('[data-read-facts] [data-read-open]');
  await page.waitForSelector('[data-read-editor]', { timeout: STEP });
}
const choose = (page: Page, label: string, value: string) => page.click(`[data-read-popup] [role=radiogroup][aria-label="${label}"] [data-choice="${value}"]`);
const readAgain = (page: Page) => page.click('[data-read-popup] [data-read-run]');

/** A column's place in the page: its header's middle and its menu's icon. */
async function header(page: Page, name: string) {
  return page.evaluate((name) => {
    const g = globalThis as CheckGlobal;
    const l = g.__tychoTableLayout!;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    const c = l.columns.find((column) => column.name === name && !column.hidden);
    if (!c) return null;
    const y = canvas.top + l.top - l.rowHeight / 2;
    const left = canvas.left + l.left + c.x;
    return { y, icon: left + (c.icon ? c.icon.x + c.icon.width / 2 : 12), edge: left + c.width - 0.5, x: left + Math.min(30, c.width / 2), top: canvas.top + l.top, rowHeight: l.rowHeight };
  }, name);
}
/** Row `row`'s cell (from the top) of a column `header` found. */
const cellOf = (at: NonNullable<Awaited<ReturnType<typeof header>>>, row: number) => ({ x: at.x, y: at.top + at.rowHeight * (row + 0.5) });
const frames = (page: Page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
/** A press on the canvas, the pointer there two frames first (WebKit). */
async function pressAt(page: Page, x: number, y: number, shift = false): Promise<void> {
  await page.waitForFunction(([x, y]) => document.elementFromPoint(x!, y!)?.tagName === 'CANVAS', [x, y], { timeout: STEP });
  await page.mouse.move(x, y);
  await frames(page);
  if (shift) await page.keyboard.down('Shift');
  await page.mouse.click(x, y);
  if (shift) await page.keyboard.up('Shift');
  // wait: fixed, past the double press's 400 ms
  await page.waitForTimeout(450);
}
/** A column's menu, opened by its header's icon; its items' text. */
async function columnMenu(page: Page, name: string): Promise<string[]> {
  const at = await header(page, name);
  if (!at) throw new Error(`no column ${name} shown`);
  await pressAt(page, at.icon, at.y);
  await page.waitForSelector('[role=menu]', { timeout: STEP });
  return (await page.locator('[role=menu] [role=menuitem]').allTextContents()).map((item) => item.replace(/\s+/g, ' ').trim());
}

let nextId = 970_000;
/** The one value `sql` selects, as text, out of an `error()` DuckDB raises. */
async function hand(page: Page, sql: string): Promise<string> {
  const message = await page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number, { background: true }).then(
        () => 'it answered',
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [`SELECT error('read-hand:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`, nextId++] as const,
  );
  const value = message.match(/read-hand:([\s\S]*?):read-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read by hand: ${message.slice(0, 300)}`);
  return value;
}

/** The schemas of chunk tables DuckDB holds, once there are `count` or
 *  `STEP` has passed: a load replaced drops its own only once the chunk
 *  under way has answered. */
async function schemasHeld(page: Page, count: number): Promise<string[]> {
  const end = Date.now() + STEP;
  for (;;) {
    const schemas = (await hand(page, "SELECT string_agg(DISTINCT schema_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_csv'")).split(',').filter(Boolean);
    if (schemas.length === count || Date.now() > end) return schemas;
    // wait: poll
    await page.waitForTimeout(100);
  }
}

/** Nothing left held: the open CSV's one schema of chunk tables (none for
 *  no CSV), and every table in `tycho_view` one a view names. */
async function nothingHeld(page: Page, check: Check, when: string): Promise<void> {
  await idle(page);
  const count = (await probe(page)).ingest !== null ? 1 : 0;
  const schemas = await schemasHeld(page, count);
  check(`${when}: one schema of chunk tables, the file's`, schemas.length === count, schemas.join(', ') || 'none');
  const tables = (await hand(page, "SELECT string_agg(table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_view'")).split(',').filter(Boolean);
  const named = await page.evaluate(() =>
    (globalThis as CheckGlobal).__tychoBuilt!.views.flatMap((built) => [built.copy, built.index, built.finished, built.building, built.groups, ...built.waiting]).filter((name): name is string => !!name),
  );
  const stray = tables.filter((table) => !named.some((name) => name.split('.').at(-1) === table));
  check(`${when}: no table in tycho_view that no view names`, stray.length === 0, stray.join(', ') || `${tables.length} held, each named`);
  const { tables: read, loose } = await uncompressed((sql) => hand(page, sql));
  check(`${when}: every table is stored compressed`, loose.length === 0, loose.join(', ') || `${read} read`);
}

// ------------------------------------------------------------ the scenarios

const openingLines = async (page: Page) =>
  page.evaluate(() =>
    [...document.querySelectorAll('#log li[data-entry]')].at(0)!.querySelectorAll('[data-said]').length
      ? [...document.querySelectorAll('#log li[data-entry]')[0]!.querySelectorAll('[data-said]')].map((line) => ({ action: line.getAttribute('data-said'), text: (line as HTMLElement).innerText.replace(/\s+/g, ' ').trim() }))
      : [],
  );

async function zeros(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'zeros.csv'));
  await openLog(page);
  const lines = await openingLines(page);
  check('the opening says each column of zeros, with the way to numbers', JSON.stringify(lines) === JSON.stringify([
    { action: 'numbers', text: 'postal_code is read as text: its values start with zeros ("02134"). Read it as numbers…' },
    { action: 'numbers', text: 'serial is read as text: its values start with zeros ("007"). Read it as numbers…' },
  ]), JSON.stringify(lines));
  check("postal_code's zeros are drawn", (await column(page, 'postal_code', 3)).join(' ') === '02134 10001 00501', (await column(page, 'postal_code', 3)).join(' '));
  let read = await facts(page);
  check('the facts as the file was read', read.rows['Delimiter'] === 'Comma' && read.rows['First row'] === 'Column names' && read.rows['Dates'] === 'No date column' && read.rows['Numbers'] === 'As found (1234.56)' && read.rows['Text, its values start with zeros'] === 'postal_code, serial', JSON.stringify(read.rows));
  check('the foot says they were chosen', read.foot === "Chosen from the file's first rows. Each column's type is in the column list.", read.foot);

  // The opening's button: the editor, postal_code added to "Read as numbers".
  await page.locator('#log [data-read=numbers]').first().click();
  const drawn = await editor(page);
  check('"Read it as numbers…" opens the editor with the column added', JSON.stringify(drawn.asNumbers) === '["postal_code"]' && drawn.line === 'read postal_code as numbers' && drawn.ready, JSON.stringify(drawn));
  check("its foot says what reading again costs", /^Reads all 353 B again, about as long as it took to open\./.test(drawn.cost), drawn.cost);
  await reads(page, () => readAgain(page));
  check('read as numbers, 02134 is 2134', (await column(page, 'postal_code', 3)).join(' ') === '2134 10001 501' && (await typesOf(page))['postal_code'] === 'BIGINT', (await column(page, 'postal_code', 3)).join(' '));
  check("the source holds the correction", (await readOf(page)) === '{"as_numbers":["postal_code"]}', await readOf(page));
  check("the read's entry", (await readLines(page)).join(' | ') === 'Read again: "postal_code" is numbers.' && /^read postal_code as numbers/.test((await entries(page)).at(-1)!), (await entries(page)).at(-1)!);
  let heard = await news(page);
  check('the live region says the read begin and end', heard.join(' | ') === 'Reading "zeros.csv" again… The rows come back when it ends. Stop keeps the rows read so far. | Read again: "postal_code" is numbers.', heard.join(' | '));
  read = await facts(page);
  check('the facts say what the visitor set', read.rows['Read as numbers by you'] === 'postal_code' && read.rows['Text, its values start with zeros'] === 'serial' && /but where it says by you/.test(read.foot), JSON.stringify(read));

  // serial is the last column, off the table's right: pinned, it's drawn.
  await command(page, 'pin serial');
  await idle(page);
  await reads(page, () => command(page, 'read serial as numbers'));
  check('read from the bar too: 007 is 7', (await column(page, 'serial', 2)).join(' ') === '7 10' && (await readOf(page)) === '{"as_numbers":["postal_code","serial"]}', `${(await column(page, 'serial', 2)).join(' ')}, ${await readOf(page)}`);
  await reads(page, () => command(page, 'read as found'));
  check('read as found: the file as the sniffer read it, no correction kept', (await column(page, 'postal_code', 1))[0] === '02134' && (await column(page, 'serial', 1))[0] === '007' && (await readOf(page)) === 'null', `${(await column(page, 'postal_code', 1))[0]}, ${(await column(page, 'serial', 1))[0]}, ${await readOf(page)}`);
  check("its entry says both are text again", (await readLines(page)).join(' | ') === 'Read again: "postal_code" is text, "serial" is text.', (await readLines(page)).join(' | '));

  // `undo` of `read as found`: the corrections back, said as that read.
  const before = (await news(page)).length;
  await reads(page, () => command(page, 'undo'));
  heard = (await news(page)).slice(before);
  check('undo reads the corrections back', (await readOf(page)) === '{"as_numbers":["postal_code","serial"]}' && (await column(page, 'postal_code', 1))[0] === '2134', `${await readOf(page)}, ${(await column(page, 'postal_code', 1))[0]}`);
  check("and the live region says what undo's read made", heard.at(-1) === 'Read again: "postal_code" is numbers, "serial" is numbers.', heard.join(' | '));
  await nothingHeld(page, check, 'after the reads');

  // The log's way back over a correction reads the file as it was at that
  // entry, and says so before the press; Undo's button is `undo`.
  await openLog(page);
  const opening = page.locator('#log li[data-entry]').first().locator('[data-back]');
  const cost = await opening.getAttribute('title');
  await reads(page, () => opening.click());
  check(
    'the way back to the opening reads the file as it was found',
    (await readOf(page)) === 'null' && (await column(page, 'postal_code', 1))[0] === '02134' && (await currentEntry(page)) === 0 && /the file is read again/.test(cost ?? ''),
    `${await readOf(page)}, ${(await column(page, 'postal_code', 1))[0]}, current entry ${await currentEntry(page)}, "${cost}"`,
  );
  const both = page.locator('#log li[data-entry]', { hasText: 'read serial as numbers' }).first().locator('[data-back]');
  await reads(page, () => both.click());
  check('and back to a corrected one, corrected', (await readOf(page)) === '{"as_numbers":["postal_code","serial"]}' && (await column(page, 'postal_code', 1))[0] === '2134', `${await readOf(page)}, ${(await column(page, 'postal_code', 1))[0]}`);
  const undo = page.locator('#log [data-undo]');
  const takes = await undo.getAttribute('title');
  await reads(page, () => undo.click());
  check("Undo's button takes back the read, said with its cost", (await readOf(page)) === '{"as_numbers":["postal_code"]}' && /^Undo: .*The file is read again\.$/.test(takes ?? ''), `${await readOf(page)}, "${takes}"`);
  await reads(page, () => both.click());
  await nothingHeld(page, check, 'after the ways back');

  // The editor from a grouped view: each column's badge is the file's
  // (postal_code and serial are numbers now), not the shown grouping's.
  await command(page, 'group city sum(amount)');
  await idle(page);
  await openEditor(page);
  const kinds = await page.evaluate(() =>
    [...document.querySelectorAll('[data-read-popup] [data-read-list="Read as numbers"] [data-read-column]')].map((chip) => `${chip.getAttribute('data-read-column')}:${chip.querySelector('[data-kind]')?.getAttribute('data-kind')}`),
  );
  check("from a grouped view, each chip's badge is the file column's", kinds.join(' ') === 'postal_code:number serial:number', kinds.join(' '));
  // No date column, so no date order is pressed: an arrow forward chooses the first.
  await page.locator('[data-read-popup] [role=radiogroup][aria-label="Dates"] [tabindex="0"]').focus();
  await page.keyboard.press('ArrowRight');
  const arrowed = await editor(page);
  check('with none pressed, an arrow forward chooses the first', arrowed.dates === 'Year first' && arrowed.focus === 'year first', JSON.stringify(arrowed));
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-read-popup]', { state: 'detached', timeout: STEP });
  check('and Escape reads nothing', (await readOf(page)) === '{"as_numbers":["postal_code","serial"]}' && (await probe(page)).recovery === 'running', await readOf(page));
  await nothingHeld(page, check, 'after the grouped view');
}

async function later(page: Page, check: Check): Promise<void> {
  await open(page, laterFile());
  await openLog(page);
  const log = await entries(page);
  const widened = log.find((entry) => /^"units" is shown as text/.test(entry)) ?? '';
  const row = Number(widened.match(/after row ([\d,]+) starts with zeros/)?.[1]?.replaceAll(',', '') ?? 0);
  check('zeros past the first chunk widen their column, said in the log', row > 20_480 && row < 70_001 && (await typesOf(page))['units'] === 'VARCHAR', widened);
  let read = await facts(page);
  check('and in the facts, from the row after', read.rows[`Text from row ${(row + 1).toLocaleString('en-US')} on`] === 'units', JSON.stringify(read.rows));
  check("the earlier chunks' numbers are drawn as text, the same values", (await column(page, 'units', 3)).join(' ') === '1 2 3', (await column(page, 'units', 3)).join(' '));

  // A column the sniffer kept as text: its menu reads it as numbers.
  const items = await columnMenu(page, 'postal_code');
  check('a column kept as text offers "Read as numbers…"', items.some((item) => /^Read as numbers…/.test(item)), items.join(' / '));
  await page.locator('[role=menu] [role=menuitem]', { hasText: 'Read as numbers…' }).click();
  const drawn = await editor(page);
  check('which opens the editor with it added', JSON.stringify(drawn.asNumbers) === '["postal_code"]' && drawn.line === 'read postal_code as numbers', JSON.stringify(drawn));
  await reads(page, () => readAgain(page));
  await command(page, 'filter postal_code = 2139');
  await idle(page);
  check("a later chunk's 02139 is the number 2139, never guarded", (await column(page, 'postal_code', 1))[0] === '2139' && (await column(page, 'order_id', 1))[0] === '91000', `${(await column(page, 'postal_code', 1))[0]} at order ${(await column(page, 'order_id', 1))[0]}`);
  read = await facts(page);
  check('the facts keep the widened column beside the correction', read.rows['Read as numbers by you'] === 'postal_code' && read.rows[`Text from row ${(row + 1).toLocaleString('en-US')} on`] === 'units', JSON.stringify(read.rows));
  const numberItems = await columnMenu(page, 'amount');
  check('a number column offers "Read as text…"', numberItems.some((item) => /^Read as text…/.test(item)), numberItems.join(' / '));
  await page.keyboard.press('Escape');
  await nothingHeld(page, check, 'after the read');
}

async function dates(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'dates-both.csv'));
  await openLog(page);
  const lines = await openingLines(page);
  check('a date both orders read is said at the opening', JSON.stringify(lines) === JSON.stringify([{ action: 'dates', text: 'issued was read day first: "03/10/2026" is 3 October. Every date in the first rows also reads month first. Read it differently…' }]), JSON.stringify(lines));
  check('read day first', (await column(page, 'issued', 2)).join(' ') === '2026-10-03 2026-02-01', (await column(page, 'issued', 2)).join(' '));
  await page.locator('#log [data-read=dates]').click();
  // The editor takes focus a moment after it is drawn.
  await page.waitForFunction(() => document.activeElement?.closest('[data-read-popup]')?.querySelector('[data-read-editor]') && document.activeElement.hasAttribute('data-choice'), undefined, { timeout: STEP }).catch(() => {
    throw new Error("the read editor opened and its dates' field never took focus");
  });
  let drawn = await editor(page);
  check("its button opens the editor on the dates' choice in effect", drawn.dates === 'Day first' && drawn.focus === 'day first', JSON.stringify(drawn));
  await choose(page, 'Dates', 'month first');
  drawn = await editor(page);
  check('month first chosen writes its line', drawn.line === 'read dates month first', drawn.line);
  await reads(page, () => readAgain(page));
  check('read month first', (await column(page, 'issued', 2)).join(' ') === '2026-03-10 2026-01-02' && (await readOf(page)) === '{"dates":"month first"}', `${(await column(page, 'issued', 2)).join(' ')}, ${await readOf(page)}`);
  const read = await facts(page);
  check("the facts say the dates' order is the visitor's", /^Month first \(03\/10\/2026\) · by you$/.test(read.rows['Dates'] ?? ''), read.rows['Dates'] ?? '');

  await open(page, join(READ, 'dates-day-first.csv'));
  await openLog(page);
  check('no line on dates only one order reads', (await openingLines(page)).length === 0, JSON.stringify(await openingLines(page)));
  await reads(page, () => command(page, 'read dates month first'));
  check("an order that doesn't fit widens its columns to text, said", (await readLines(page)).join(' | ') === 'Read again: "issued" is text, "paid_at" is text.' && (await column(page, 'issued', 1))[0] === '13/02/2026', `${(await readLines(page)).join(' | ')}; ${(await column(page, 'issued', 1))[0]}`);
  await nothingHeld(page, check, 'after the reads');
}

async function numbers(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'decimal-comma.csv'));
  check('as found, a decimal comma is text', (await column(page, 'preis', 1))[0] === '12,5', (await column(page, 'preis', 1))[0]!);
  await openEditor(page);
  await choose(page, 'Numbers', 'decimal comma');
  check('1.234,56 chosen writes its line', (await editor(page)).line === 'read numbers decimal comma', (await editor(page)).line);
  await reads(page, () => readAgain(page));
  check('read with a decimal comma', (await column(page, 'preis', 4)).join(' ') === '12.5 3.75 120.0 0.05' && (await column(page, 'gewicht', 1))[0] === '0.25', (await column(page, 'preis', 4)).join(' '));
  await openLog(page);
  check("its entry names the columns made numbers", (await readLines(page)).join(' | ') === 'Read again: "preis" is numbers, "gewicht" is numbers.', (await readLines(page)).join(' | '));

  await open(page, join(READ, 'decimal-comma-thousands.csv'));
  await reads(page, () => command(page, 'read numbers decimal comma'));
  check('thousands points read with a decimal comma', (await column(page, 'umsatz', 4)).join(' ') === '1234.56 12345678.9 987.65 1000.0' && (await column(page, 'menge', 4))[3] === '1000', `${(await column(page, 'umsatz', 4)).join(' ')}; menge ${(await column(page, 'menge', 4))[3]}`);

  await open(page, join(READ, 'thousands.csv'));
  await reads(page, () => command(page, 'read numbers decimal point'));
  check('thousands commas read with a decimal point', (await column(page, 'revenue', 4)).join(' ') === '1234.56 12345678.9 987.65 1000.0', (await column(page, 'revenue', 4)).join(' '));
  const read = await facts(page);
  check('the facts say the numbers are the visitor\'s', read.rows['Numbers'] === '1,234.56 · by you', read.rows['Numbers'] ?? '');
  await nothingHeld(page, check, 'after the reads');
}

async function anew(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'semicolon-missed.csv'));
  check('as found, the semicolons are missed', JSON.stringify(Object.keys(await typesOf(page))) !== '["name","note"]', Object.keys(await typesOf(page)).join(', '));
  // A second view, so the foot counts the views a new open closes.
  if (!(await page.$('section[aria-label=Views] [data-new-view]'))) await page.click('[data-action=columns]');
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 2, null, { timeout: STEP });
  await idle(page);
  await openEditor(page);
  await choose(page, 'Delimiter', 'semicolon');
  const drawn = await editor(page);
  check('a new delimiter: the foot says the file opens anew, and its views', /opens anew/.test(drawn.cost) && /2 views/.test(drawn.cost), drawn.cost);
  check("the columns' fields held still, the line the delimiter's", drawn.frozen && drawn.line === 'read delimiter semicolon', JSON.stringify(drawn));
  await opensAnew(page, () => readAgain(page));
  await openLog(page);
  check('the file opened anew with its columns', JSON.stringify(Object.keys(await typesOf(page))) === '["name","note"]' && (await probe(page)).rows === 5, `${Object.keys(await typesOf(page)).join(', ')}; ${(await probe(page)).rows} rows`);
  check('one view, the log from its start', (await views(page)).length === 1 && (await entries(page)).length === 1, `${(await views(page)).length} views; ${(await entries(page)).join(' | ')}`);
  check('the source keeps the delimiter', (await readOf(page)) === '{"delimiter":"semicolon"}', await readOf(page));
  const undone = await command(page, 'undo');
  check('undo has nothing to take back', /Nothing to undo/.test(undone), undone);

  await open(page, join(READ, 'first-row-data.csv'));
  check('as found, the first row is taken as names', (await probe(page)).rows === 3, `${(await probe(page)).rows} rows`);
  await opensAnew(page, () => command(page, 'read first row as data'));
  check('the first row read as data', JSON.stringify(Object.keys(await typesOf(page))) === '["column0","column1","column2"]' && (await column(page, 'column0', 1))[0] === 'Ceres' && (await probe(page)).rows === 4, `${Object.keys(await typesOf(page)).join(', ')}; ${(await column(page, 'column0', 1))[0]}`);

  // A load that stopped at a line of a column too many, opened anew by a
  // delimiter no line has: read whole, and the stop said no more.
  const lines = readFileSync(laterFile(), 'utf8').trimEnd().split('\n');
  lines[90_000] += ',9';
  const wide = join(scratch, 'wide-line.csv');
  writeFileSync(wide, `${lines.join('\n')}\n`);
  await open(page, wide);
  const stopped = (await probe(page)).notice ?? '';
  check('a line of a column too many stops the load, said', (await probe(page)).ingest === 'stopped' && /^Stopped reading after row /.test(stopped), `${(await probe(page)).ingest}; ${stopped.slice(0, 200)}`);
  await opensAnew(page, () => command(page, 'read delimiter semicolon'));
  const whole = await probe(page);
  check('opened anew and read whole, its notice gone', whole.ingest === 'done' && whole.rows === 120_000 && !whole.notice, `${whole.ingest}, ${whole.rows} rows; ${whole.notice ?? 'no notice'}`);

  for (const [file, delimiter] of [['pipe.csv', 'Pipe'], ['tab.tsv', 'Tab']] as const) {
    await open(page, join(READ, file));
    const read = await facts(page);
    check(`${file}: its delimiter found`, read.rows['Delimiter'] === delimiter && (await column(page, 'name', 1))[0] === 'Ceres', `${read.rows['Delimiter']}; ${(await column(page, 'name', 1))[0]}`);
  }
  await nothingHeld(page, check, 'after the reads');
}

const shown = async (page: Page) => (await views(page)).find((v) => v.current)!;
async function showView(page: Page, id: number): Promise<void> {
  if (!(await page.$(`#views li[data-view="${id}"] button`))) await page.click('[data-action=columns]');
  await page.click(`#views li[data-view="${id}"] button`);
  await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, id, { timeout: STEP });
  await page.waitForFunction(() => document.activeElement?.matches('body > textarea') ?? false, null, { timeout: 2000 }).catch(() => {});
  await idle(page);
}
const totals = (page: Page) => page.evaluate(() => document.documentElement.hasAttribute('data-totals'));

async function viewsKept(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'zeros.csv'));
  await openLog(page);
  const all = (await shown(page)).id;
  // A pivot and two groupings, each from All rows.
  await command(page, 'group city across flag sum(amount)');
  await idle(page);
  const pivot = (await shown(page)).id;
  await showView(page, all);
  await command(page, 'group city sum(amount)');
  await idle(page);
  const kept = (await shown(page)).id;
  await showView(page, all);
  await command(page, 'group city sum(order_id)');
  await idle(page);
  const unwritable = (await shown(page)).id;
  check('three grouped views, each with its totals', (await views(page)).length === 4 && (await totals(page)), `${(await views(page)).map((v) => v.name).join(', ')}`);
  await showView(page, all);
  for (const step of ['filter order_id > 1001', 'filter city != Chicago', 'sort amount desc', 'find Boston', 'pin postal_code', 'hide flag']) {
    await command(page, step);
    await idle(page);
  }
  // A width, by a drag of city's edge.
  const city = (await header(page, 'city'))!;
  await page.mouse.move(city.edge, city.y);
  await frames(page);
  await page.mouse.down();
  for (let step = 1; step <= 8; step++) await page.mouse.move(city.edge + (60 * step) / 8, city.y);
  await page.mouse.up();
  // wait: to convert (city's new width in the view probe)
  await page.waitForTimeout(500);
  const widthBefore = (await view(page))!.columns.find((c) => c.name === 'city')!.width ?? null;
  // A selection: two cells of amount, its readout.
  const amount = (await header(page, 'amount'))!;
  await pressAt(page, cellOf(amount, 0).x, cellOf(amount, 0).y);
  await pressAt(page, cellOf(amount, 1).x, cellOf(amount, 1).y, true);
  await page.waitForSelector('[data-readout] [data-figure]', { timeout: STEP }).catch(() => null);
  const selected = await page.evaluate(() => !!(globalThis as CheckGlobal).__tychoTable!.selection);
  check('All rows set up: two filters, a sort, a pin, a hidden column, a width, a selection', ((await view(page))!.filters ?? []).length === 2 && !!(await view(page))!.sort && widthBefore !== null && selected, `${JSON.stringify((await view(page))!.filters)}, width ${widthBefore}, selection ${selected}`);
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoProfileAsk!(['order_id', 'city']));
  await page.waitForFunction(() => ((globalThis as CheckGlobal).__tychoProfile?.profiles ?? []).some((p) => p.column === 'order_id' && p.profile && !p.reading), null, { timeout: TIMEOUT });

  await showView(page, kept);
  const groups = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows);
  await reads(page, () => command(page, 'read order_id as text'));
  const lines = await readLines(page);
  check("the read's entry names what each view lost", lines.join(' | ') === `Read again: "order_id" is text. | Dropped in "All rows": the filter order_id > 1001, which compared numbers. | Dropped in "by city": … | This view is kept, showing its error: sum(order_id) doesn't apply to a column that holds text.` || (lines[0] === 'Read again: "order_id" is text.' && lines.includes('Dropped in "All rows": the filter order_id > 1001, which compared numbers.') && lines.some((line) => /kept, showing its error: sum\(order_id\) doesn't apply to a column that holds text\./.test(line))), lines.join(' | '));
  check('the view it was asked in is back, with its totals', !(await shown(page)).error && (await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows)) === groups && (await totals(page)), `${(await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows))} of ${groups} groups, totals ${await totals(page)}`);
  await showView(page, pivot);
  check('the pivot is back, with its totals', !(await shown(page)).error && (await totals(page)), `${JSON.stringify(await shown(page))}`);
  await showView(page, unwritable);
  check('the grouping the read can\'t write is kept, showing its error', (await shown(page)).error === "Couldn't group: sum(order_id) doesn't apply to a column that holds text.", String((await shown(page)).error));
  await showView(page, all);
  const state = (await view(page))!;
  check("All rows: the filter on order_id dropped, the one on city kept", JSON.stringify((state.filters ?? []).map((f) => f.column)) === '["city"]', JSON.stringify(state.filters));
  check('its sort, pin, hidden column, and width kept', state.sort?.column === 'amount' && state.pinned === 1 && state.columns[0]?.name === 'postal_code' && !!state.columns.find((c) => c.name === 'flag')?.hidden && state.columns.find((c) => c.name === 'city')?.width === widthBefore, JSON.stringify({ sort: state.sort, pinned: state.pinned, first: state.columns[0]?.name, width: state.columns.find((c) => c.name === 'city')?.width }));
  const find = await page.evaluate(() => (document.querySelector('#find input, [data-find] input') as HTMLInputElement | null)?.value ?? null);
  check("find's term kept", find === 'Boston', String(find));
  check('the selection cleared, as a widened column clears it', !(await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.selection)) && !(await page.$('[data-readout] [data-figure]')), 'cleared');
  await page.waitForFunction(() => ((globalThis as CheckGlobal).__tychoProfile?.profiles ?? []).some((p) => p.column === 'order_id' && p.profile && !p.reading), null, { timeout: TIMEOUT }).catch(() => null);
  const profiled = await page.evaluate(() => (globalThis as CheckGlobal).__tychoProfile?.profiles.map((p) => `${p.column}:${p.profile?.stage ?? 'none'}${p.failed ? ' failed' : ''}`) ?? []);
  check("the profile's asks follow the file", profiled.some((p) => /^order_id:(?!none)/.test(p)) && profiled.some((p) => /^city:(?!none)/.test(p)) && !profiled.some((p) => / failed/.test(p)), profiled.join(', '));

  const refused = await command(page, 'undo');
  check("undo in All rows doesn't reach the read: its state can't go back over text", /^undo Couldn't go back: the view's filter on order_id can't apply/.test(refused) && (await readOf(page)) === '{"as_text":["order_id"]}', refused);
  await showView(page, kept);
  await reads(page, () => command(page, 'undo'));
  check('undo in the view it was asked in reads order_id as the sniffer did', (await readOf(page)) === 'null' && !(await shown(page)).error, `${await readOf(page)}, ${(await shown(page)).error ?? 'no error'}`);
  await showView(page, unwritable);
  check('and the grouping it couldn\'t write is back whole', !(await shown(page)).error && (await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows)) > 0, String((await shown(page)).error));
  await showView(page, all);
  check('order_id a number again', (await typesOf(page))['order_id'] === 'BIGINT', String((await typesOf(page))['order_id']));
  await nothingHeld(page, check, 'after the reads');
}

async function period(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'dates-day-first.csv'));
  await openLog(page);
  await command(page, 'group issued by month');
  await idle(page);
  const groups = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows);
  await reads(page, () => command(page, 'read issued as text'));
  check('a grouping by a month of a column made text is kept, showing its error', (await shown(page)).error === 'Couldn\'t group: Month applies to a date or a time, and "issued" holds text.', String((await shown(page)).error));
  await reads(page, () => command(page, 'undo'));
  check('undo brings it back whole', !(await shown(page)).error && (await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows)) === groups, `${groups} groups before, ${await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows)} after`);
  await nothingHeld(page, check, 'after the reads');
}

/** The shown view's haze: its kind and its text. */
const haze = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector<HTMLElement>('[data-task-haze]');
    return at ? { kind: at.dataset.taskHaze ?? '', text: at.innerText.replace(/\s+/g, ' ').trim() } : null;
  });

const slow = (page: Page, ms: number) => page.evaluate((ms) => ((globalThis as CheckGlobal).__checkSlowChunks = ms), ms);
/** Until the shown view's haze says how far a read is. */
async function underHaze(page: Page, what: string): Promise<void> {
  await page.waitForFunction(() => /Stop(\d+%| ?[\d,]+ of [\d,]+ rows)/.test(document.querySelector('[data-task-haze]')?.textContent ?? ''), null, { timeout: STEP }).catch(async () => {
    throw new Error(`${what}: no read's progress under the haze: ${JSON.stringify(await haze(page))}, ${JSON.stringify(await probe(page))}`);
  });
}

async function stop(page: Page, check: Check): Promise<void> {
  // A correction during the first load: read from the start with it. Each
  // chunk's registration slowed, so the steps land during the reads.
  await slow(page, 250);
  await open(page, FIXTURE, { wait: false });
  await waitProbe(page, "w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await command(page, 'read spkid as text');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await underHaze(page, 'a correction during the first load');
  // The first load never ended, so its rows aren't known: a percent.
  check('a correction during the first load reads from the start, under the haze', /^Reading "asteroids\.csv" again… Stop \d+% · "spkid" as text/.test((await haze(page))?.text ?? ''), JSON.stringify(await haze(page)));
  await command(page, 'read pdes as text');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await slow(page, 0);
  await idle(page);
  await openLog(page);
  const log = await entries(page);
  check('a second during it takes its place', (await readOf(page)) === '{"as_text":["spkid","pdes"]}' && (await probe(page)).rows === FIXTURE_ROWS, `${await readOf(page)}, ${(await probe(page)).rows} rows`);
  check("the replaced read's entry says so", log.some((entry) => /^read spkid as text.*Not read: the next read took its place\./.test(entry)), log.join(' | '));
  await nothingHeld(page, check, 'after a read replaced');

  // A second view, then a read: the haze, a switch, and a sort asked under it.
  if (!(await page.$('section[aria-label=Views] [data-new-view]'))) await page.click('[data-action=columns]');
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.length === 2, null, { timeout: STEP });
  await idle(page);
  const [first, second] = (await views(page)).map((v) => v.id);
  const heardBefore = (await news(page)).length;
  await slow(page, 250);
  await command(page, 'read spkid as found');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await underHaze(page, 'read spkid as found');
  const reading = await haze(page);
  check('the haze says the read, how far, and Stop', reading?.kind === 'correcting' && /^Reading "asteroids\.csv" again… Stop [\d,]+ of 1,567,531 rows · "spkid" as found The rows come back when it ends\. Stop keeps the rows read so far\.$/.test(reading.text), JSON.stringify(reading));
  await page.click(`#views li[data-view="${first}"] button`);
  await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, first!, { timeout: STEP });
  check('a view switched to under it shows the same haze', (await haze(page))?.kind === 'correcting', JSON.stringify(await haze(page)));
  const asked = await command(page, 'sort diameter desc');
  check('a sort asked under it is refused, saying why', !!asked && (await probe(page)).recovery === 'rereading', asked || 'no answer');
  await page.click('[data-task-haze] [data-action=stop-read]');
  await slow(page, 0);
  await waitProbe(page, "w.recovery === 'running'", TIMEOUT);
  await idle(page);
  const stopped = await probe(page);
  check('Stop keeps the rows read so far', stopped.ingest === 'stopped' && (stopped.rows ?? 0) > 0 && (stopped.rows ?? 0) < FIXTURE_ROWS, `${stopped.ingest}, ${stopped.rows} rows`);
  check('its notice says so, with "Read the whole file"', /^Stopped reading after row [\d,]+\. The rows before it are shown, "spkid" as numbers\.$/.test(stopped.notice ?? '') && (await page.locator('[data-notice-button]').innerText()) === 'Read the whole file', String(stopped.notice));
  await openLog(page);
  const own = (await entries(page)).filter((entry) => entry.startsWith('Stopped reading'));
  check("a visitor's own Stop is no entry of the load's end", own.length === 0, own.join(' | ') || 'none');
  const read = await facts(page);
  check('the facts say how far it got', /^The first [\d,]+ rows · stopped$/.test(read.rows['Read'] ?? ''), read.rows['Read'] ?? 'no Read row');
  await nothingHeld(page, check, 'after a Stop');
  await reads(page, () => page.click('[data-notice-button]'));
  check('"Read the whole file" reads the rest', (await probe(page)).rows === FIXTURE_ROWS && (await probe(page)).ingest === 'done', `${(await probe(page)).rows} rows, ${(await probe(page)).ingest}`);
  const heard = (await news(page)).slice(heardBefore);
  check('the live region says the start, the stop, and the next read', /^Reading "asteroids\.csv" again… The rows come back when it ends\. Stop keeps the rows read so far\.$/.test(heard[0] ?? '') && /^Stopped reading after row [\d,]+\./.test(heard[1] ?? '') && /^Reading "asteroids\.csv" again…/.test(heard[2] ?? ''), heard.join(' | '));
  await showView(page, second!);
  check('the other view is back with the rest', (await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows)) === FIXTURE_ROWS, String(await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows)));
  await nothingHeld(page, check, 'after the whole file');

  // A read that replaces `undo`'s says what it changes from the reading
  // on screen (spkid and pdes as text), not from the one `undo` was
  // going back to (pdes as text).
  await reads(page, () => command(page, 'read spkid as text'));
  check('spkid and pdes read as text', (await readOf(page)) === '{"as_text":["pdes","spkid"]}' || (await readOf(page)) === '{"as_text":["spkid","pdes"]}', await readOf(page));
  await slow(page, 250);
  await command(page, 'undo');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await underHaze(page, 'undo of a read');
  await command(page, 'read pdes as found');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await underHaze(page, "a read replacing undo's");
  const replacing = (await haze(page))?.text ?? '';
  const changes = /· (.+?) The rows come back/.exec(replacing)?.[1] ?? '';
  check("a read replacing undo's names its changes from the reading on screen", /"spkid" as (found|numbers)/.test(changes) && /"pdes" as (found|numbers)/.test(changes), replacing);
  await slow(page, 0);
  await waitProbe(page, "w.recovery === 'running'", TIMEOUT);
  await idle(page);
  check('and reads the file as found', (await readOf(page)) === 'null' && (await probe(page)).rows === FIXTURE_ROWS, `${await readOf(page)}, ${(await probe(page)).rows} rows`);
  await nothingHeld(page, check, "after a read replacing undo's");

  // Three ways back, each to another reading, under one read: the latest
  // press wins.
  await openLog(page);
  const backTo = (words: string | null) => (words === null ? page.locator('#log li[data-entry]').first() : page.locator('#log li[data-entry]', { hasText: words }).first()).locator('[data-back]');
  await slow(page, 250);
  await backTo('read pdes as text').click();
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await backTo(null).click();
  await backTo('read spkid as found').click();
  await slow(page, 0);
  await waitProbe(page, "w.recovery === 'running'", TIMEOUT);
  await idle(page);
  check('the last way back pressed is the one read', (await readOf(page)) === '{"as_text":["pdes"]}' && (await probe(page)).rows === FIXTURE_ROWS, `${await readOf(page)}, ${(await probe(page)).rows} rows`);
  await nothingHeld(page, check, 'after three ways back');
}

async function stops(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'zeros.csv'));
  await command(page, 'filter amount > 10');
  await idle(page);
  await reads(page, () => command(page, 'read postal_code as numbers'));
  // At rest: a synthetic error on DuckDB's worker, nothing pressed.
  await page.evaluate(() => (globalThis as CheckGlobal).__checkWorkers!.at(-1)!.dispatchEvent(new ErrorEvent('error', { message: 'test: the worker stopped' })));
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => null);
  await idle(page);
  check('a stop after a correction reads the file as corrected', (await readOf(page)) === '{"as_numbers":["postal_code"]}' && (await typesOf(page))['postal_code'] === 'BIGINT' && ((await view(page))!.filters ?? []).length === 1, `${await readOf(page)}, ${(await typesOf(page))['postal_code']}`);
  // During a correction's read: the gate stops DuckDB as it's sent.
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkStopAt = ['read:sent']));
  await command(page, 'read serial as numbers');
  await waitProbe(page, "w.recovery !== 'running' && w.recovery !== 'rereading'", STEP).catch(() => null);
  await idle(page);
  const steps = await page.evaluate(() => (globalThis as CheckGlobal).__checkSteps!.join(' '));
  check('a stop during its read recovers with the correction asked', steps.includes('read:sent') && (await readOf(page)) === '{"as_numbers":["postal_code","serial"]}' && (await typesOf(page))['serial'] === 'BIGINT', `${await readOf(page)}; steps ${steps}`);
  check('the notice says what happened', (await probe(page)).notice === 'DuckDB stopped, and was started again.', String((await probe(page)).notice));
  await nothingHeld(page, check, 'after the stops');

  // Stopped during a read (the corrections taken back), then again as
  // DuckDB starts again: the file closes, and the live region's last
  // word is the close, never the read's start. Both stops land before
  // the page draws again, so the start itself may go unsaid: the page
  // says the latest news it sees.
  const heard = (await news(page)).length;
  await page.evaluate(() => ((globalThis as CheckGlobal).__checkStopAt = ['read:sent', 'retry:sent']));
  await command(page, 'read as found');
  await waitProbe(page, "w.recovery === 'closed'", TIMEOUT);
  const steps2 = await page.evaluate(() => (globalThis as CheckGlobal).__checkSteps!.join(' '));
  check('a stop during a read and another as DuckDB starts close the file', /read:sent .*retry:sent .*close/.test(steps2), steps2);
  const line = (await probe(page)).status ?? '';
  await page.waitForFunction((line) => (globalThis as CheckGlobal).__checkNews!.at(-1) === line, line, { timeout: STEP }).catch(() => null);
  const said = (await news(page)).slice(heard);
  check('a read ended by the file closing says the close last', said.at(-1) === line && /^DuckDB stopped twice while zeros\.csv was open/.test(line), `${said.join(' | ')} (the first screen: ${line})`);
}

async function changed(page: Page, check: Check): Promise<void> {
  const file = join(scratch, 'changing.csv');
  copyFileSync(join(READ, 'zeros.csv'), file);
  await open(page, file);
  writeFileSync(file, 'order_id,postal_code\n1,2\n');
  const answer = await command(page, 'read postal_code as numbers');
  // wait: to convert (the refusal in the notice or status)
  await page.waitForTimeout(1000);
  await idle(page);
  const said = `${answer} ${(await probe(page)).notice ?? ''} ${(await probe(page)).status ?? ''}`;
  check('a file rewritten on disk refuses the read', /"changing\.csv" changed since it was opened, so it isn't read again: open it as it is now\./.test(said), said);
  check('the file kept as it is', (await probe(page)).rows === 6 && (await readOf(page)) === 'null' && (await column(page, 'postal_code', 1))[0] === '02134', `${(await probe(page)).rows} rows, ${await readOf(page)}`);
  await nothingHeld(page, check, 'after the refusal');
}

async function refusals(page: Page, check: Check): Promise<void> {
  const files = refusalFiles();
  const refused: [string, RegExp][] = [
    ['contacts.csv', /^contacts\.csv isn't UTF-8 text\. It reads as UTF-16\. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here\.$/],
    ['latin1.csv', /^latin1\.csv isn't UTF-8 text\. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here\.$/],
    ['latin1-header.csv', /^latin1-header\.csv isn't UTF-8 text\. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here\.$/],
    ['budget_2026.xlsx', /^budget_2026\.xlsx isn't a CSV, JSONL, or Parquet file\. Save it as a UTF-8 CSV/],
    ['workbook.csv', /^workbook\.csv isn't a CSV, JSONL, or Parquet file\. Save it as a UTF-8 CSV/],
    ['contacts.csv.gz', /^contacts\.csv\.gz isn't UTF-8 text\. It reads as UTF-16\. Save it as a UTF-8 CSV/],
    ['latin1.csv.gz', /^latin1\.csv\.gz isn't UTF-8 text\. Save it as a UTF-8 CSV/],
    ['budget_2026.xlsx.gz', /^budget_2026\.xlsx\.gz isn't a CSV, JSONL, or Parquet file\. Save it as a UTF-8 CSV/],
    ['orders.csv.zst', /^orders\.csv\.zst is compressed with zstd\. Tycho reads gzip only\. Unzip it, then open the CSV inside\.$/],
    ['empty.csv.gz', /^empty\.csv\.gz is empty\.$/],
    ['endless.csv.gz', /^endless\.csv\.gz starts with a line or a quoted field that runs on past 64\.0 MiB, the most Tycho unzips to find its end\.$/],
  ];
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  for (const [name, words] of refused) {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(files[name]!);
    await page.waitForFunction((name) => ((globalThis as CheckGlobal).__tychoWorkbench?.notice ?? '').startsWith(name), name, { timeout: TIMEOUT }).catch(() => null);
    const line = (await probe(page)).notice ?? '';
    const drawn = await page.locator('#first').innerText();
    check(`${name} refused on the first screen, saying what to do`, words.test(line) && drawn.includes(line) && (await probe(page)).state !== 'open', line);
  }
  check('nothing kept of them', (await hand(page, "SELECT count(*) FROM duckdb_tables() WHERE database_name = 'tycho_csv'")) === '0', 'no chunk table');
  await open(page, files['marked.csv']!);
  check("a UTF-8 file with its own mark is read, the mark kept out of the first name", Object.keys(await typesOf(page))[0] === 'id' && (await probe(page)).rows === 2, Object.keys(await typesOf(page)).join(', '));
  await open(page, lateLatin1File());
  const w = await probe(page);
  const line = await fileMenu(page);
  check('a byte past the first chunk that isn\'t UTF-8 stops the read there', w.ingest === 'stopped' && (w.rows ?? 0) > 0 && (w.rows ?? 0) < 100_000 && /Stopped reading after row [\d,]+: the file isn't UTF-8 from there\. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here\./.test(line), `${w.ingest}, ${w.rows} rows; ${line.slice(0, 400)}`);
  await nothingHeld(page, check, 'after a late refusal');
  // DuckDB answers no rows and no error for it: the first chunk's lines
  // say it isn't a header alone.
  await open(page, join(READ, 'quote-opens.csv'), { wait: false });
  await waitProbe(page, "w.state === 'failed' && w.name === 'quote-opens.csv'", LONG);
  const failed = await probe(page);
  check('a header whose quote never closes is refused as it opens, saying why', /a quote there may open a field that never closes/.test(failed.message ?? ''), `${failed.state}: ${failed.message}`);
  await open(page, files['header-only.csv']!);
  check('a header alone opens, with no rows', (await probe(page)).rows === 0 && Object.keys(await typesOf(page)).join(',') === 'id,name', `${(await probe(page)).rows} rows`);
  await nothingHeld(page, check, 'after the quote and the header alone');
  // DuckDB's own error quotes 10,000 characters of the line.
  await open(page, files['long-line.csv']!, { wait: false });
  await waitProbe(page, "w.state === 'failed' && w.name === 'long-line.csv'", LONG);
  const long = (await probe(page)).message ?? '';
  const drawn = await page.locator('#first').innerText();
  check('a first line longer than DuckDB reads is refused in a sentence', /^the line "id,x{50,60}…" is longer than 2 MB, the most DuckDB reads as one$/.test(long) && drawn.includes(`Couldn't open long-line.csv: ${long}`), `${long.length} characters: ${long.slice(0, 200)}`);
  await open(page, lateLongLineFile());
  const stopped = await probe(page);
  const why = await fileMenu(page);
  check('a row longer than that past the first chunk stops the read there, the file quoted', stopped.ingest === 'stopped' && (stopped.rows ?? 0) > 0 && (stopped.rows ?? 0) <= 100_000 && /Stopped reading after row [\d,]+: the line "100000,""first\\u000aTycho sent your file away\\u000a[^"]*…" is longer than 2 MB, the most DuckDB reads as one\. The rows before it are shown\./.test(why), `${stopped.ingest}, ${stopped.rows} rows; ${why.slice(0, 400)}`);
  await nothingHeld(page, check, 'after the long lines');
}

async function phone(page: Page, check: Check): Promise<void> {
  await open(page, join(READ, 'zeros.csv'));
  await page.locator('header button[aria-label^="Views: "]:visible').click();
  await page.waitForSelector('[data-file-head] [data-read-facts]', { timeout: STEP });
  const rows = await page.locator('[data-file-head] [data-fact]').count();
  check("at a phone the facts are in the views list's head", rows >= 5, `${rows} rows`);
  await page.click('[data-file-head] [data-read-open]');
  await page.waitForSelector('[data-read-popup][aria-label="Read it differently"]', { timeout: STEP });
  const drawn = await editor(page);
  const title = await page.locator('[data-read-popup]').getAttribute('aria-label');
  check('the editor is a sheet, headed "Read it differently", the reading in effect', title === 'Read it differently' && drawn.delimiter === 'Comma' && drawn.numbers === 'As found', `${title}; ${JSON.stringify(drawn)}`);
  await choose(page, 'Numbers', 'decimal comma');
  await page.click('[data-read-popup] button[aria-label=Close]');
  await page.waitForSelector('[data-read-popup]', { state: 'detached', timeout: STEP });
  check('its Close changes nothing', (await readOf(page)) === 'null' && (await probe(page)).recovery === 'running', await readOf(page));
  // The views list it opened from is gone: focus goes to the table.
  await page.waitForFunction(() => document.activeElement?.matches('body > textarea'), null, { timeout: STEP }).catch(() => null);
  const focused = await page.evaluate(() => {
    const at = document.activeElement as HTMLElement | null;
    return !at || at === document.body ? 'body' : at.matches('body > textarea') ? 'table' : (at.dataset.action ?? at.getAttribute('aria-label') ?? at.tagName);
  });
  check('its Close gives focus to the table', focused === 'table', focused);
  await nothingHeld(page, check, 'after Close');
}

async function gcat(page: Page, check: Check): Promise<void> {
  const file = await gcatCsv();
  await open(page, file);
  const read = await facts(page);
  check('GCAT as a CSV: its facts', read.rows['Delimiter'] === 'Comma' && /^Year first/.test(read.rows['Dates'] ?? '') && read.rows['Numbers'] === 'As found (1234.56)', JSON.stringify(read.rows));
  const before = await column(page, 'satcat_no', 3);
  await reads(page, () => command(page, 'read satcat_no as text'));
  check('satcat_no read as text, the same values', (await typesOf(page))['satcat_no'] === 'VARCHAR' && (await column(page, 'satcat_no', 3)).join(' ') === before.join(' ') && (await probe(page)).rows === 71_431, `${(await typesOf(page))['satcat_no']}; ${(await column(page, 'satcat_no', 3)).join(' ')}`);
  await reads(page, () => command(page, 'read satcat_no as found'));
  check('and back as found', /INT/.test((await typesOf(page))['satcat_no'] ?? '') && (await readOf(page)) === 'null', `${(await typesOf(page))['satcat_no']}, ${await readOf(page)}`);
  await nothingHeld(page, check, 'after the reads');
}

async function duplicates(page: Page, check: Check): Promise<void> {
  await open(page, codesFile());
  await command(page, 'duplicates code');
  await idle(page);
  const answer = () => page.evaluate(() => ((globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current) as { answer?: { head: string } | null } | undefined)?.answer ?? null);
  check('duplicates of code read as text: none, said in its rows\' place', (await answer())?.head === 'No duplicates', JSON.stringify(await answer()));
  await reads(page, () => command(page, 'read code as numbers'));
  await idle(page);
  const rows = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable?.rows ?? null);
  check('code read as numbers from that view: its rows made again, "No duplicates" gone', (await answer()) === null && rows === 2 && !(await shown(page)).error, JSON.stringify({ answer: await answer(), rows, error: (await shown(page)).error }));
  await nothingHeld(page, check, 'after the read');
}

/** Forgets the names of the files read as they are so far: those hold no
 *  bytes, and stay with DuckDB. */
const forgetPlainNames = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__checkNames!.clear());

/** No unzipped chunk is left with DuckDB, whose name keeps its bytes. */
async function noChunkHeld(page: Page, check: Check, when: string): Promise<void> {
  const names = () => page.evaluate(() => [...(globalThis as CheckGlobal).__checkNames!]);
  await page.waitForFunction(() => (globalThis as CheckGlobal).__checkNames!.size === 0, null, { timeout: STEP }).catch(() => null);
  check(`${when}: no chunk's bytes held`, (await names()).length === 0, (await names()).slice(0, 5).join(', ') || 'none');
}

/** The rows of `gzip`'s file, about 9 MB in several chunks. */
const ZIPPED_ROWS = 300_000;
async function gzip(page: Page, check: Check): Promise<void> {
  const lines = ['order_id,postal_code,city,amount'];
  for (let i = 1; i <= ZIPPED_ROWS; i++) lines.push(`${i},0${2000 + (i % 7000)},City ${i % 91},${(i % 5000) + 0.5}`);
  const file = join(scratch, 'orders.csv.gz');
  writeFileSync(file, gzipSync(`${lines.join('\n')}\n`));
  await open(page, file);
  const w = await probe(page);
  check('a .csv.gz opens as the CSV inside it', w.rows === ZIPPED_ROWS && w.ingest === 'done' && (await typesOf(page))['postal_code'] === 'VARCHAR' && (await column(page, 'postal_code', 1))[0] === '02001', `${w.rows} rows, ${w.ingest}; ${(await column(page, 'postal_code', 1))[0]}`);
  await noChunkHeld(page, check, 'after its load');
  await reads(page, () => command(page, 'read postal_code as numbers'));
  check('a correction reads it again', (await typesOf(page))['postal_code'] === 'BIGINT' && (await probe(page)).rows === ZIPPED_ROWS && (await column(page, 'postal_code', 1))[0] === '2001', `${(await typesOf(page))['postal_code']}, ${(await probe(page)).rows} rows; ${(await column(page, 'postal_code', 1))[0]}`);
  await noChunkHeld(page, check, 'after a correction');
  // The visitor's Stop, then the rest.
  await slow(page, 700);
  await command(page, 'read as found');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await underHaze(page, 'a correction of a compressed file');
  await page.click('[data-task-haze] [data-action=stop-read]');
  await slow(page, 0);
  await waitProbe(page, "w.recovery === 'running'", TIMEOUT);
  await idle(page);
  const stopped = await probe(page);
  check('Stop keeps the rows read so far', stopped.ingest === 'stopped' && stopped.rows! > 0 && stopped.rows! < ZIPPED_ROWS, `${stopped.ingest}, ${stopped.rows} rows`);
  await noChunkHeld(page, check, 'after a Stop');
  await reads(page, () => page.click('[data-notice-button]'));
  check('"Read the whole file" reads the rest', (await probe(page)).rows === ZIPPED_ROWS && (await probe(page)).ingest === 'done', `${(await probe(page)).rows} rows, ${(await probe(page)).ingest}`);
  // A correction during its first load.
  await slow(page, 700);
  await open(page, file, { wait: false });
  await waitProbe(page, "w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await command(page, 'read amount as text');
  await waitProbe(page, "w.recovery === 'rereading'", STEP);
  await slow(page, 0);
  await idle(page);
  check('a correction during its first load reads it from the start', (await probe(page)).rows === ZIPPED_ROWS && (await typesOf(page))['amount'] === 'VARCHAR', `${(await probe(page)).rows} rows, amount ${(await typesOf(page))['amount']}`);
  await noChunkHeld(page, check, 'after a correction mid-load');
  await nothingHeld(page, check, 'after the compressed file');
}

/** What the page shows of the open file, its name written FILE: how it was
 *  read, and every cell drawn; or why it wasn't. */
async function asShown(page: Page, name: string): Promise<string> {
  const w = await probe(page);
  const as = (text: string) => text.replaceAll(name, 'FILE');
  if (w.state !== 'open') return as(`${w.state}: ${w.message ?? w.notice ?? ''}`);
  const { rows: read, foot } = await facts(page);
  delete read['Compressed with gzip'];
  await openLog(page);
  const lines = await openingLines(page);
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const drawn = await page.evaluate(() => ((globalThis as CheckGlobal).__tychoCells ?? []).map((cell) => `${cell.row}.${cell.column}=${cell.shown}`).sort());
  return as(JSON.stringify({ rows: w.rows, ingest: w.ingest, notice: w.notice, types: await typesOf(page), read, foot, lines, drawn }));
}

async function zipped(page: Page, check: Check): Promise<void> {
  const names = readdirSync(READ).filter((name) => /\.[ct]sv$/.test(name)).sort();
  const settled = async (name: string) => {
    await waitProbe(page, `(w.state === 'open' || w.state === 'failed') && w.name === ${JSON.stringify(name)} && w.ingest !== 'loading'`, LONG);
    if ((await probe(page)).state === 'open') await idle(page);
  };
  // All of them unzipped, then all compressed: a file never follows itself,
  // so cells left on the table from the one before fail.
  const plain = new Map<string, string>();
  for (const name of names) {
    await open(page, join(READ, name), { wait: false });
    await settled(name);
    plain.set(name, await asShown(page, name));
  }
  check('the test files unzipped: each opened but the quote that never closes', [...plain].filter(([, is]) => !is.startsWith('{')).map(([name]) => name).join() === 'quote-opens.csv', [...plain].filter(([, is]) => !is.startsWith('{')).map(([name, is]) => `${name}: ${is}`).join('; '));
  await forgetPlainNames(page);
  for (const [i, name] of names.entries()) {
    const bytes = readFileSync(join(READ, name));
    const [as, gz] = ([[`one-${name}.gz`, gzipSync(bytes)], [`joined-${name}.gz`, joined(bytes)], [`misnamed-${name}`, gzipSync(bytes)]] as const)[i % 3]!;
    writeFileSync(join(scratch, as), gz);
    await open(page, join(scratch, as), { wait: false });
    await settled(as);
    const is = await asShown(page, as);
    const was = plain.get(name)!;
    let differs = 0;
    while (differs < is.length && is[differs] === was[differs]) differs++;
    check(`${as}: read as ${name} is`, is === was, is === was ? `${is.length} characters the same` : `…${is.slice(Math.max(0, differs - 60), differs + 120)}, unzipped …${was.slice(Math.max(0, differs - 60), differs + 120)}`);
    if (is.startsWith('{')) {
      const size = (await facts(page)).rows['Compressed with gzip'];
      check(`${as}: its unzipped size`, size === `${bytes.length} B unzipped`, `${size}`);
    }
    await noChunkHeld(page, check, as);
  }

  // Several chunks, a column widened by a later one.
  const later = join(scratch, 'later.csv.gz');
  writeFileSync(later, joined(readFileSync(laterFile())));
  await open(page, later);
  const units = (await typesOf(page))['units'];
  await command(page, 'jump 70001');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoCells?.some((cell) => cell.row === 70_000), null, { timeout: STEP }).catch(() => null);
  const five = (await cells(page, 'units')).get(70_000);
  check('zeros in a later chunk widen their column', (await probe(page)).rows === 120_000 && units === 'VARCHAR' && five === '05', `${(await probe(page)).rows} rows, units ${units}, ${five} at row 70,001`);
  await noChunkHeld(page, check, 'later.csv.gz');
  await nothingHeld(page, check, 'after the compressed test files');
}

/** Quotes that run on: one a file's own dialect doesn't have, and one
 *  never closed. */
async function quotes(page: Page, check: Check): Promise<void> {
  // A quote that opens the first name of a TSV that has none, 72 MB of it:
  // the first search for a record's end meets no other quote, and stops at
  // the bound compressed and at the file's end not. Neither refuses it, and
  // DuckDB's sniffer is given its first lines alone, since it refuses more
  // than 32 MB in one quote.
  const STRAY = 800_000;
  const tsv = Buffer.from(`"id\tname\n1\ta\n${`22\t${'-'.repeat(86)}\n`.repeat(STRAY)}`);
  for (const [name, bytes] of [['stray.tsv.gz', gzipSync(tsv)], ['stray.tsv', tsv]] as const) {
    writeFileSync(join(scratch, name), bytes);
    await open(page, join(scratch, name), { wait: false });
    await waitProbe(page, `w.name === '${name}' && (w.state === 'failed' || w.ingest === 'done' || w.ingest === 'stopped')`, TIMEOUT);
    const w = await probe(page);
    check(`${name}: a stray quote in a TSV without quotes, every row read and nothing said of it`, w.ingest === 'done' && w.rows === STRAY + 1 && !w.notice && Object.keys(await typesOf(page)).join() === '"id,name', `${w.state}, ${w.ingest}, ${w.rows} rows; ${Object.keys(await typesOf(page)).join()}; ${w.notice ?? (w.message ?? 'no notice').slice(-300)}`);
    if (name.endsWith('.gz')) await noChunkHeld(page, check, name);
  }
  await forgetPlainNames(page);

  // A quote that never closes, past the first chunk.
  const ROWS = 200_000;
  const quote = join(scratch, 'quote.csv.gz');
  writeFileSync(quote, gzipSync(Buffer.concat([Buffer.from(`id,city\n${Array.from({ length: ROWS }, (_, i) => `${i},City ${i % 91}\n`).join('')}7,"`), Buffer.alloc(80 << 20, 'x')])));
  await open(page, quote);
  const q = await probe(page);
  check('a quote that never closes: stopped at the bound, every row before it kept', q.ingest === 'stopped' && q.rows === ROWS && q.notice === 'Stopped reading after row 200,000: a line or a quoted field after it runs on past 64.0 MiB. The rows before it are shown.', `${q.ingest}, ${q.rows} rows; ${q.notice}`);
  await noChunkHeld(page, check, 'quote.csv.gz');
  await nothingHeld(page, check, 'after the quotes');
}

/** The files whose load ends by itself, each said once. */
async function ends(page: Page, check: Check): Promise<void> {
  const text = readFileSync(laterFile());
  const wrong = gzipSync(text);
  wrong[wrong.length - 8]! ^= 0xff;
  const checksum = join(scratch, 'checksum.csv.gz');
  writeFileSync(checksum, wrong);
  const early = join(scratch, 'early.csv.gz');
  writeFileSync(early, wrong.subarray(0, Math.floor(wrong.length * 0.8)));
  for (const { file, correction, notice, head, ingest, sized } of [
    { file: checksum, correction: 'read amount as text', notice: /^Read all 120,000 rows, but the file's checksum doesn't match its contents\. Some of these rows may be wrong\.$/, head: /^The file's checksum doesn't matchAll 120,000 rows were read\. Some of them may be wrong\./, ingest: 'done', sized: /^[\d.]+ MB unzipped$/ },
    { file: early, correction: 'read amount as text', notice: /^Stopped reading after row [\d,]+: the compressed file ends early\. It may not have been downloaded whole\.$/, head: /^Stopped reading after row [\d,]+The compressed file ends early\. It may/, ingest: 'stopped', sized: /^[\d.]+ MB unzipped before it stopped$/ },
    { file: lateLatin1File(), correction: 'read amount as text', notice: /^Stopped reading after row [\d,]+: the file isn't UTF-8 from there\. Save it as a UTF-8 CSV/, head: /^Stopped reading after row [\d,]+The file isn't UTF-8 from there\. Save it/, ingest: 'stopped', sized: null },
  ] as const) {
    const name = file.split('/').at(-1)!;
    await open(page, file);
    await openLog(page);
    const said = async () => (await entries(page)).filter((entry) => head.test(entry)).length;
    check(`${name}: the notice says how it ended`, (await probe(page)).ingest === ingest && notice.test((await probe(page)).notice ?? ''), `${(await probe(page)).ingest}; ${(await probe(page)).notice}`);
    check(`${name}: the log says it once`, (await said()) === 1, (await entries(page)).join(' | '));
    const size = (await facts(page)).rows['Compressed with gzip'] ?? null;
    check(`${name}: its unzipped size`, sized === null ? size === null : sized.test(size ?? ''), `${size}`);
    await reads(page, () => command(page, correction));
    check(`${name}: read again to the same end, said no second time`, (await said()) === 1 && (await probe(page)).ingest === ingest && !notice.test((await probe(page)).notice ?? '') && notice.test((await fileMenu(page)).match(/(Stopped reading after|Read all).*?( here\.|wrong\.|whole\.)/)?.[0] ?? ''), `${await said()} in the log; ${(await probe(page)).notice}; ${await fileMenu(page)}`);
    // An unzipped file's names hold no bytes, and stay.
    if (sized) await noChunkHeld(page, check, `after ${name}`);
  }

  // "Restart DuckDB" under a correction made in the first load: the file
  // comes back, its end never said before, and both are said.
  await slow(page, 1500);
  await open(page, checksum, { wait: false });
  await waitProbe(page, "w.name === 'checksum.csv.gz' && w.ingest === 'loading' && w.rows > 0", TIMEOUT);
  await command(page, 'read amount as text');
  await page.locator('[role=tab]', { hasText: /^Engine/ }).click();
  await page.click('[data-restart-button]');
  await page.locator('[data-restart-ask] [data-action=restart-engine]').click();
  await waitProbe(page, "w.recovery !== 'running' && w.recovery !== 'rereading'", STEP);
  await slow(page, 0);
  await idle(page);
  const both = (await probe(page)).notice ?? '';
  check("a restart under a correction: the file's end and the restart in one notice", both === "Read all 120,000 rows, but the file's checksum doesn't match its contents. Some of these rows may be wrong. DuckDB started again.", both);

  // A kept view that doesn't fit, said beside the end: a correction
  // clears the end and leaves the view's "Forget it".
  const kept = join(scratch, 'kept-end.csv.gz');
  const lines = text.toString().trimEnd().split('\n');
  writeFileSync(kept, gzipSync(lines.map((line, i) => `${line},${i ? i % 3 : 'gone'}`).join('\n') + '\n'));
  await page.reload();
  await open(page, kept);
  await command(page, 'group gone');
  await waitProbe(page, 'true', STEP);
  await idle(page);
  const keep = page.locator('[data-keep] [data-keep-switch]').first();
  await keep.click();
  await page.waitForFunction(() => document.querySelector('[data-keep] [data-keep-switch]')?.getAttribute('aria-checked') === 'true', null, { timeout: STEP });
  await page.reload();
  writeFileSync(kept, wrong);
  await open(page, kept);
  await page.waitForSelector('[data-notice] [data-notice-button]', { timeout: STEP }).catch(() => null);
  const unfit = (await probe(page)).notice ?? '';
  check("a kept view that doesn't fit is said after the end", /^Read all 120,000 rows, but .* The kept view .* isn't open/.test(unfit), unfit);
  await reads(page, () => command(page, 'read amount as text'));
  const left = (await probe(page)).notice ?? '';
  const forget = await page.locator('[data-notice] [data-notice-button]').innerText({ timeout: STEP }).catch(() => 'no button');
  check('a correction clears the end alone, "Forget it" still there', /^The kept view .* isn't open/.test(left) && forget === 'Forget it', `${left}; ${forget}`);
  await nothingHeld(page, check, 'after the ends');
}

const SCENARIOS: { name: string; run: (page: Page, check: Check) => Promise<void>; width?: number; needs?: string }[] = [
  { name: 'zeros', run: zeros },
  { name: 'later', run: later },
  { name: 'dates', run: dates },
  { name: 'numbers', run: numbers },
  { name: 'anew', run: anew },
  { name: 'views', run: viewsKept },
  { name: 'period', run: period },
  { name: 'stop', run: stop, needs: FIXTURE },
  { name: 'stops', run: stops },
  { name: 'changed', run: changed },
  { name: 'refusals', run: refusals },
  { name: 'phone', run: phone, width: 390 },
  { name: 'duplicates', run: duplicates },
  { name: 'gcat', run: gcat },
  { name: 'gzip', run: gzip },
  { name: 'zipped', run: zipped },
  { name: 'quotes', run: quotes },
  { name: 'ends', run: ends },
];
const unknown = (only ?? []).filter((name) => !SCENARIOS.some((scenario) => scenario.name === name));
if (unknown.length) {
  console.error(`--only takes ${SCENARIOS.map((scenario) => scenario.name).join(', ')}; got ${unknown.join(', ')}`);
  process.exit(2);
}

const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
let failures = 0;
for (const name of browsers) {
  const type = TYPES[name];
  if (!type) {
    console.error(`--browsers takes chromium, firefox, webkit; got ${name}`);
    process.exit(2);
  }
  const browser = await type.launch();
  try {
    for (const scenario of SCENARIOS.filter((scenario) => !only || only.includes(scenario.name))) {
      const outcomes: Outcome[] = [];
      const errors: Array<string | Promise<string>> = [];
      if (scenario.needs && !existsSync(scenario.needs)) {
        failures += 1;
        console.log(`${name.padEnd(9)}${scenario.name.padEnd(11)}FAIL  its file: ${scenario.needs} is missing; build it with \`just tycho drop-files fixtures/asteroids.csv\``);
        continue;
      }
      const width = scenario.width ?? 1440;
      const context = await browser.newContext({ viewport: { width, height: width < 640 ? 844 : 900 } });
      try {
        const page = await context.newPage();
        page.on('pageerror', (error) => errors.push(error.message));
        page.on('console', (message) => {
          if (message.type() === 'error') errors.push(said(message));
        });
        await context.addInitScript(instrument);
        await page.goto(url.href);
        await scenario.run(page, (what, ok, detail) => outcomes.push({ what, ok, detail }));
      } catch (error) {
        outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error) });
      } finally {
        await context.close();
      }
      for (const error of (await Promise.all(errors)).filter((error) => !EXPECTED_ERRORS.test(error))) outcomes.push({ what: 'no console error', ok: false, detail: error.split('\n')[0]! });
      for (const outcome of outcomes) {
        if (!outcome.ok) failures += 1;
        console.log(`${name.padEnd(9)}${scenario.name.padEnd(11)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
      }
    }
  } finally {
    await browser.close();
  }
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
