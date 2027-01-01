// Export and the view as SQL through the page, in Chromium, Firefox, and
// WebKit, driven as a visitor drives them (Share's menu, the command bar, a
// paste, the log's and the task list's buttons, the questions where they're
// asked) and read back from the probes (`?bench`), the DOM, the browser's
// storage, and each saved file, read on native DuckDB (`@duckdb/node-api`,
// `data/`'s) against the rows the view's own copied SQL gives there over the
// same file (`export-check` holds that SQL to the view's rows).
//
// Each browser runs on a profile on disk (WebKit's storage needs one), a
// temp directory listed at the end and never deleted, as the downloads' and
// the test files' are. An init script stands in for what a script can't
// press or a check must set: the save dialog (`showSaveFilePicker`: absent
// for the download's path, a file of the origin's private file system under
// `picked/`, or a cancel), the clipboard's `writeText` (kept, or refused),
// the storage's `estimate` (a quota given), its `getDirectory` (refused,
// as a private window of Firefox or Safari refuses it), a picked file's
// writes (slowed, or failing part way), `URL.createObjectURL` (refused),
// and `?bench`'s bridge: the size estimates' reads failed, a `COPY`'s
// answer held back, a CSV's chunks slowed.
//
// shapes (the sample, GCAT):
//  1. Share's items: each format's rows and "about" a size, CSV's "A
//     spreadsheet opens it"; "Copy as SQL" puts one SELECT on the clipboard,
//     its line and the live region "Copied the view as SQL".
//  2. CSV from Share, downloaded: the mark first, then byte for byte what
//     native DuckDB writes of the copied SQL; the log's entry "Sent … to
//     your downloads · …" with "Save again", the live region saying it; "Save
//     again" downloads it again, alike.
//     Then JSONL from Share and typed (its preview): no mark, each line
//     parsed, an object of the view's columns in order, every value the
//     copied SQL's digit for digit; its values written as text counted in
//     its entry, above "Save again", and in the notice, as native DuckDB
//     counts them.
//  3. `export parquet` typed: the bar's preview ("Saves … · 71,431 rows ·
//     about …"), Enter, downloaded: the copied SQL's rows in order, its
//     types, zstd; the CSV's kept copy gone ("Save again" off its entry,
//     the note that says so), one file left in the storage.
//  4. A view filtered, sorted, with columns hidden and one moved by a drag:
//     each format, their headers the view's columns as drawn, their rows
//     the copied SQL's, in the sort's order.
//  5. `undo` steps over an export's entry; `sql` puts the view's SQL in the
//     log; the clipboard refused, "Copy as SQL" says so and the log has it.
//  6. A grouped view (no totals row) and one by a period key (a date in the
//     Parquet file), and a pivot: each format against the copied SQL.
//  7. A pasted action of a sort and an export refused, naming the step;
//     `{"export": "csv"}` pasted alone runs, and `{"export": "jsonl"}`; a
//     view with no infinity saved with no line of values written as text.
//  8. The save dialog stubbed: a picked file gets the CSV with its mark and
//     the stored copy goes at once ("Saved picked-…"); the dialog offers
//     each format's own ending; a cancel logs nothing and leaves nothing.
//  9. No room (the quota stubbed at 5 MB, no copy kept): CSV's item says so before the
//     press and opens the panel (its facts, the refusal, no name input,
//     "Copy as SQL"), JSONL's panel offers Parquet, and the switch to
//     Parquet enables Save, which saves it;
//     `export csv` typed is refused in the bar.
// 10. The kept copy gone at the file's close (another file opened), and a
//     reload's sweep removes a file no tab holds and leaves one a second
//     open tab holds under its lock.
// odd (files the check writes): the odd values' CSV byte for byte what
//     native DuckDB writes (`=1+1` as it is, NULL beside ""), a view with no
//     rows (a header alone; a Parquet file with its schema; a JSONL file of
//     0 bytes), five lines of
//     160 kB as JSONL (their memory reserved by their own text), four rows
//     of a JSON Lines and of a CSV file as Parquet, a pivot's spread
//     names (an empty value, one that reads as the key's name), a pivot of
//     `NY` and `ny` (its JSONL said not to open again in Share and the bar,
//     and refused; its CSV and Parquet file opened), a CSV read
//     with a correction (its column text in the Parquet file) whose Parquet
//     item has no size ("smaller than the CSV"), a CSV still loading refused,
//     and a source changed on disk failing the export, as CSV and as JSONL,
//     its file and views kept; with the log closed, a save said in the
//     notice (plain) and that failure (the error's tone), each with the
//     file's name; and three columns of NaN and infinity as JSONL: a line
//     each in the entry (Export 17), the notice whole over the table's
//     foot, at 1440 px and at a phone's width.
// lines (`data/drop/nested-*.parquet`, `data/fixtures-src/jsonl/`): nested
//     Parquet files as JSONL (structs, maps, lists of objects); JSONL files
//     saved and opened again, their columns and types the same, and the
//     same bytes when saved again; dates with an infinity dates again;
//     GCAT's file opened again and sorted by its apogee, a number.
// order (`data/drop/asteroids-x3.parquet`): a sort by a header's arrow,
//     then an export at once: the sort's entry above the export's from its
//     press, both in their places as each ends.
// long (`data/drop/asteroids-x3.parquet`, 4.7 M rows, its CSV ~630 MB):
//     "More rows than a spreadsheet opens"; a CSV written with its bar in
//     bytes, the leaving prompt armed (a `beforeunload` read, not pressed);
//     a view switched mid-write, the write going on; each way to close the
//     exporting view or open another file asked first and kept (the row
//     menu, the list's Close all, the Engine tab's Close and Close all, the
//     bar's "Choose a file" and the sample, `undo`, a drop held), then
//     "Stop it and close"; Stop mid-write, with the log closed, saying
//     nothing in the notice; a second export waiting on the
//     first; a JSONL file stopped mid-write; an export waiting on a sort's copy, its file in the sort's
//     order; in a page loaded again (WebKit's crash, `PLAN.md`'s Bugs),
//     DuckDB stopped mid-write (the log closed, its failure said in the
//     notice after the recovery's words) and an export asked while it
//     restarts; a view under a haze and a failed grouping refused; the
//     prompt off after each. Nothing left held after each.
// nostore (getDirectory refused): GCAT's CSV built in memory and saved, no
//     bar; ×3's refused over 100 MB, its item and panel saying so.
// books (XLSX; the sample, a file of odd values, and ×3): its module not
//     coming, said with nothing made, and asked again; from Share, typed, and
//     pasted, filtered and sorted with columns hidden, a grouping, a period,
//     and a pivot: each file's cells as its XML holds them against the copied
//     SQL's rows; its size measured at the export, and once the module is in,
//     in Share's line; what its cells couldn't hold, a line a column and in
//     the notice (Excel 15); a view with no rows; more rows than a sheet
//     holds said in Share, its panel, and the bar (Excel 14); one stopped as
//     it is written, nothing left.
// bookends (XLSX, ×3 filtered to a sheet; its ends): stopped as its module is
//     fetched and as its size is measured, no row sent for it after; DuckDB
//     stopped under it as it is written; what writes it failing, said in
//     words, and ended by the browser with nothing said, its Stop still
//     ending it; its view closed, asked first; after each no worker of its
//     own is left, nothing is held, and the next is written whole.
// phone (390×760, touch): Share the top bar's icon, its menu a sheet; an
//     export from it saved.
// ends (the sample; its machine's ends): a download's entry and notice
//     "Sent … to your downloads"; the same view saved twice more at once,
//     each under a name of its own, dated; a canceled dialog answering its command
//     and keeping the last export's notice; "Save again" failing said in
//     its entry, the copy kept; a picked file's write failing part way
//     (failed, its stored file and lock let go, no prompt); the menu's
//     estimate failed, measured at its turn on the storage route (Export
//     11's line and entry), and its measuring read failing too (Export
//     12's words); a view closed while its dialog is open, answered when
//     the dialog answers. A JSONL's count held back: its words in the
//     entry and on its task's line, its Stop leaving no file; one that
//     fails, the file saved and said uncounted (Export 18).
// stops (×3): DuckDB stopped under an export with a second behind it (both
//     failed, the second never started); a save to the picked file, its
//     writes slowed: its row with no Stop (Export 10), its view's close
//     asking nothing, DuckDB stopped under it, the file saved whole.
// correct (`data/fixtures/asteroids.csv`, each `COPY`'s answer held back so
//     the export still writes): a correction under two exports asking
//     first, "Stop it" stopping both and reading the file again; kept, the
//     export going on ("Not read again: the export goes on."); its export
//     ending on its own, the correction run; another question meeting it
//     ("its question went unanswered"); "Read the whole file" after a
//     stopped read, kept, its notice and button back.
// nostore also: the menu's estimate failed, measured first (its line), the
//     download throwing (`URL.createObjectURL` refused) failing it, and ×3
//     measured at its turn and refused past the cap, as JSONL too, whose
//     small file is built and counted as CSV's is.
// Every scenario: no request leaves the origin, no console error, and at
// its end nothing held (the storage's `tycho-export/` and DuckDB's
// `tycho/export*` names) but a kept copy.
//
// Needs `data/gcat.parquet` (`just tycho data`) and, for `long`, `nostore`,
// and `stops`, `data/drop/asteroids-x3.parquet` (`just tycho drop-files
// x3.parquet`), for `correct` the CSV fixture (`just tycho drop-files
// fixtures/asteroids.csv`), for `lines` the nested test files (`just tycho
// nested-files nested-`); `data/`'s native DuckDB (`just tycho data-deps`). Against
// the dev server by default (`just tycho dev`); pass the preview's URL for
// the release build.
// Usage: node apps/tycho/perf/export.ts [url] [--only shapes,odd,lines,order,long,nostore,phone,books,bookends,ends,stops,correct] [--browsers chromium,firefox,webkit]

import { copyFileSync, existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page, type Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { Digits, iso, NUMBER, parsed, WORDS, zeroed } from '../data/jsonl-lines.ts';
import { arrows, read as readDuckDB } from './duckdb-side.ts';
import { panel } from './panels.ts';
import { cellsIn, spelled as cellSpelled } from './xlsx-cells.ts';

const require = createRequire(join(import.meta.dirname, '../data/package.json'));
/** What this check uses of `@duckdb/node-api`, which `data/` installs. */
interface Native {
  run(sql: string): Promise<unknown>;
  runAndReadAll(sql: string): Promise<{ getRows(): unknown[][]; columnNames(): string[]; columnTypes(): DuckType[] }>;
}
/** A column's type as `@duckdb/node-api` gives it: a nested one's parts. */
interface DuckType {
  alias?: string;
  valueType?: DuckType;
  length?: number;
  keyType?: DuckType;
  entryNames?: string[];
  entryTypes?: DuckType[];
  toString(): string;
}
const { DuckDBInstance } = require('@duckdb/node-api') as { DuckDBInstance: { create(path: string): Promise<{ connect(): Promise<Native> }> } };

const args = process.argv.slice(2);
const url = new URL(args.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1]!.split(',') : null;
};
const SCENARIOS = flag('--only') ?? ['shapes', 'odd', 'lines', 'order', 'long', 'nostore', 'phone', 'books', 'bookends', 'ends', 'stops', 'correct'];
const BROWSERS = flag('--browsers') ?? ['chromium', 'firefox', 'webkit'];
const TIMEOUT = 60_000;
const STEP = 15_000;
const LONG = 300_000;
const MOD = 'ControlOrMeta';
const DATA = join(import.meta.dirname, '../data');
const GCAT = join(DATA, 'gcat.parquet');
const X3 = join(DATA, 'drop/asteroids-x3.parquet');
const FIXTURE = join(DATA, 'fixtures/asteroids.csv');
const NESTED = join(DATA, 'drop/nested-typed.parquet');
const MARK = [0xef, 0xbb, 0xbf];
/** What a refused copy's line says (`share.tsx`). */
const CLIP_REFUSED = 'The browser refused the clipboard. The SQL is in the log.';
const COPY_GONE = (() => {
  const words = readFileSync(join(import.meta.dirname, '../crate/src/export.rs'), 'utf8').match(/pub const COPY_GONE: &str = "([^"]+)";/)?.[1];
  if (!words) throw new Error("couldn't read COPY_GONE from crate/src/export.rs");
  return words;
})();

// ---------------------------------------------------------------- the page

interface Task {
  id: number;
  kind: string;
  view: number;
  label: string;
  running: boolean;
  waiting: string | null;
  reads: string;
  stopping: boolean;
  progress: { done: number; whole: number } | null;
}
interface Listed {
  id: number;
  name: string;
  current: boolean;
  fixed?: boolean;
  error?: string | null;
}
type G = {
  __tychoBridge?: unknown;
  __tychoView?: { source: { name: string; kind: string }; columns: { name: string; type?: string; hidden?: boolean }[] } | null;
  __tychoViews?: { views: Listed[]; tasks: Task[] };
  __tychoWorkbench?: { state?: string; ingest?: string | null; recovery?: string };
  __tychoTableLayout?: { left: number; top: number; rowHeight: number; columns: { name: string; x: number; width: number; icon?: { x: number; width: number } | null }[] };
  __tychoStopEngine?: () => void;
  __xPicker?: 'absent' | 'file' | 'cancel' | 'hold';
  /** The file name ends the last save dialog offered. */
  __xPickTypes?: string[];
  /** Answers a held dialog (`__xPicker` 'hold'), with the place picked. */
  __xPickRelease?: () => void;
  /** A picked file's writes: each chunk waits this many ms first. */
  __xWriteSlow?: number;
  /** A picked file's writes fail past this many bytes. */
  __xWriteFailAt?: number | null;
  /** `URL.createObjectURL` throws: a download can't be made. */
  __xBlobThrow?: boolean;
  /** The size estimates' reads failed (`__xEstimateFails` times, then
   *  answered). */
  __xEstimate?: 'fail' | null;
  __xEstimateFails?: number;
  __xEstimateSeen?: number;
  /** A `COPY`'s answer held back while set (DuckDB has written it all). */
  __xSlowCopy?: boolean;
  /** A JSONL's count of its values written as text, held back while set,
   *  or failed. */
  __xCount?: 'hold' | 'fail' | null;
  /** A workbook's rows read for its size: their answer held back while set. */
  __xSizing?: boolean;
  /** The streamed queries sent for workbooks: for a size, and for a file. */
  __xStreams?: { sizes: number; files: number };
  /** Each CSV chunk's `CREATE` waits this many ms first, while set. */
  __xSlowChunks?: number;
  __xClip?: string[];
  __xClipRefuse?: boolean;
  __xQuota?: number | null;
  __xDir?: () => Promise<FileSystemDirectoryHandle>;
  __xDropInput?: HTMLInputElement;
};

/** In every page before the app: the stand-ins this check sets. */
function stubs(noStorage: boolean): void {
  const g = globalThis as unknown as G;
  g.__xPicker = 'absent';
  g.__xClip = [];
  g.__xClipRefuse = false;
  g.__xQuota = null;
  const storage = navigator.storage;
  const realDir = storage?.getDirectory?.bind(storage);
  const realEstimate = storage?.estimate?.bind(storage);
  if (realDir) g.__xDir = realDir;
  if (storage) {
    storage.getDirectory = () => (noStorage ? Promise.reject(new DOMException('Security error when calling GetDirectory', 'SecurityError')) : realDir!());
    storage.estimate = async () => {
      const real = realEstimate ? await realEstimate() : {};
      return g.__xQuota == null ? real : { quota: g.__xQuota, usage: 0 };
    };
  }
  const picker = async ({ suggestedName }: { suggestedName: string }) => {
    if (g.__xPicker === 'cancel') throw new DOMException('The user aborted a request.', 'AbortError');
    const dir = await (await realDir!()).getDirectoryHandle('picked', { create: true });
    return dir.getFileHandle(`picked-${suggestedName}`, { create: true });
  };
  const held = async (options: { suggestedName: string; types?: { accept: Record<string, string[]> }[] }) => {
    g.__xPickTypes = (options.types ?? []).flatMap((type) => Object.values(type.accept).flat());
    if (g.__xPicker !== 'hold') return picker(options);
    await new Promise<void>((resolve) => (g.__xPickRelease = resolve));
    return picker(options);
  };
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => (g.__xPicker === 'absent' ? undefined : held) });
  // A picked file's writable, slowed or made to fail part way, its bytes
  // passed on to the real one.
  g.__xWriteSlow = 0;
  g.__xWriteFailAt = null;
  const handle = (globalThis as { FileSystemFileHandle?: { prototype: { createWritable?: (...args: unknown[]) => Promise<FileSystemWritableFileStream>; name: string } } }).FileSystemFileHandle?.prototype;
  const realCreate = handle?.createWritable;
  if (handle && realCreate)
    handle.createWritable = async function (this: { name: string }, ...args: unknown[]) {
      const real = await realCreate.apply(this, args);
      if (!this.name.startsWith('picked-') || (!g.__xWriteSlow && g.__xWriteFailAt == null)) return real;
      let seen = 0;
      const write = async (chunk: BufferSource) => {
        seen += chunk.byteLength;
        if (g.__xWriteFailAt != null && seen > g.__xWriteFailAt) throw new DOMException('The disk is full.', 'QuotaExceededError');
        // wait: fixed, the slow disk's delay per chunk
        if (g.__xWriteSlow) await new Promise((resolve) => setTimeout(resolve, g.__xWriteSlow));
        await real.write(chunk);
      };
      const stream = new WritableStream<BufferSource>({ write, close: () => real.close(), abort: (why) => real.abort(why) });
      return Object.assign(stream, { write }) as unknown as FileSystemWritableFileStream;
    };
  g.__xBlobThrow = false;
  const realUrl = URL.createObjectURL.bind(URL);
  URL.createObjectURL = (blob: Blob | MediaSource) => {
    if (g.__xBlobThrow) throw new DOMException('The check refused the download.', 'NotAllowedError');
    return realUrl(blob);
  };
  // `?bench`'s bridge, wrapped as it's set: the estimates' reads, a
  // `COPY`'s answer, and a CSV's chunks, each held back or failed on ask.
  g.__xEstimate = null;
  g.__xEstimateFails = 0;
  g.__xEstimateSeen = 0;
  g.__xSlowCopy = false;
  g.__xSlowChunks = 0;
  g.__xCount = null;
  g.__xSizing = false;
  g.__xStreams = { sizes: 0, files: 0 };
  type Bridge = { query(sql: string, ...rest: unknown[]): Promise<unknown> };
  let bridge: Bridge | undefined;
  // wait: fixed, the fixture's held-back delay
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = async (sql, ...rest) => {
        if (/^SELECT count\(\*\)::BIGINT AS n, coalesce\(sum\(|FROM parquet_metadata\(/.test(sql)) {
          g.__xEstimateSeen! += 1;
          if (g.__xEstimate === 'fail' && g.__xEstimateFails! > 0) {
            g.__xEstimateFails! -= 1;
            throw new Error('The check refused this read.');
          }
        }
        if (g.__xSlowChunks && /^CREATE TABLE tycho_csv\./.test(sql)) await wait(g.__xSlowChunks);
        const counts = / AS n0_0\b/.test(sql);
        if (counts && g.__xCount === 'fail') throw new Error('The check refused this read.');
        const streams = sql.startsWith('/*tycho:rows ');
        const sizes = streams && / LIMIT \d+$/.test(sql);
        if (streams) g.__xStreams![sizes ? 'sizes' : 'files'] += 1;
        const answer = await query.call(given, sql, ...rest);
        if (sizes) while (g.__xSizing) await wait(50);
        if (counts) while (g.__xCount === 'hold') await wait(50);
        if (/^COPY /.test(sql)) while (g.__xSlowCopy) await wait(50);
        return answer;
      };
      bridge = given;
    },
  });
  const clipboard = navigator.clipboard;
  if (clipboard)
    clipboard.writeText = (text: string) => {
      if (g.__xClipRefuse) return Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError'));
      g.__xClip!.push(text);
      return Promise.resolve();
    };
}

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}
type Check = (what: string, ok: boolean, detail: string) => void;

const g = <T>(page: Page, fn: (g: G) => T): Promise<T> => page.evaluate(`(${fn.toString()})(globalThis)`) as Promise<T>;
const views = (page: Page) => g(page, (x) => x.__tychoViews!.views);
const tasks = (page: Page) => g(page, (x) => x.__tychoViews!.tasks);
const exportTasks = async (page: Page) => (await tasks(page)).filter((task) => task.kind === 'export');

async function until<T>(what: string, get: () => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  let value = await get();
  while (!test(value)) {
    if (Date.now() > end) throw new Error(`${what}: still ${JSON.stringify(value)?.slice(0, 300)}`);
    // wait: poll
    await new Promise((resolve) => setTimeout(resolve, 100));
    value = await get();
  }
  return value;
}

interface Entry {
  id: number;
  command: string | null;
  reply: string;
  replyKind: string;
  current: boolean;
  saveAgain: string | null;
  /** The lines of its values written as text, those above "Save again". */
  wrote: string[];
}
const log = (page: Page): Promise<Entry[]> =>
  page.$$eval('#log li[data-entry]', (items) =>
    items.map((item) => {
      const el = item as HTMLElement;
      return {
        id: Number(el.dataset.entry),
        command: el.querySelector('[data-command]')?.textContent ?? el.querySelector('[data-words]')?.textContent ?? null,
        reply: el.children[1]?.textContent ?? '',
        replyKind: el.dataset.reply ?? '',
        current: el.hasAttribute('data-current'),
        saveAgain: el.querySelector('[data-save-again]')?.textContent ?? null,
        wrote: [...el.querySelectorAll('[data-wrote-line]')].filter((line) => !el.querySelector('[data-save-again]') || !!(line.compareDocumentPosition(el.querySelector('[data-save-again]')!) & Node.DOCUMENT_POSITION_FOLLOWING)).map((line) => line.textContent ?? ''),
      };
    }),
  );
const exportEntries = async (page: Page) => (await log(page)).filter((entry) => /^export /.test(entry.command ?? ''));
const ENDED = /^(Saved |Sent |Stopped\.|Couldn't write |Couldn't measure |"[^"]+" changed since )/;
/** The newest export entry once it has ended (saved, stopped, failed). */
async function ended(page: Page, count: number, timeout = LONG): Promise<Entry> {
  const entries = await until(`an export's entry ending (the ${count}th)`, () => exportEntries(page), (e) => e.length >= count && ENDED.test(e[count - 1]!.reply), timeout);
  return entries[count - 1]!;
}

async function ensureLog(page: Page): Promise<void> {
  await panel(page, 'log', true);
  await page.waitForSelector('#log', { timeout: STEP });
  // The Log tab, if another is shown.
  const tab = page.locator('[role=tab]', { hasText: /^Log$/ });
  if (await tab.count()) await tab.first().click();
}

async function closeLog(page: Page): Promise<void> {
  await panel(page, 'log', false);
  await page.waitForSelector('#log', { state: 'detached', timeout: STEP });
}

/** The notice over the table's foot: its tone and words, or null. */
const noticeNow = (page: Page) =>
  page.evaluate(() => {
    const el = document.querySelector('[data-notice]');
    return el ? { tone: el.getAttribute('data-notice') ?? '', text: el.querySelector('[data-notice-text]')?.textContent ?? '' } : null;
  });
/** An export's end as the notice says it. */
const EXPORT_NOTICE = /^(Saved |Sent |Couldn't write |Couldn't measure |"[^"]+" changed since )/;

async function openBar(page: Page): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    if (await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null)) return;
    if (tries === 5) throw new Error("the command bar didn't open");
  }
}
/** Read at once: a bar that closed has none, and Playwright would wait 30 s for it. */
const barText = (page: Page) => page.evaluate(() => document.querySelector('#command-bar')?.textContent ?? '');
/** Types `line`, then Enter: the bar's text after (an answer keeps it open). */
async function command(page: Page, line: string, { keep = false } = {}): Promise<string> {
  await openBar(page);
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar's answer)
  await page.waitForTimeout(300);
  const said = await barText(page);
  if (!keep && (await page.$('#command-bar [role=combobox]'))) await page.keyboard.press('Escape');
  return said;
}
/** A paste into the open bar as the browser delivers one (`command.ts`). */
async function paste(page: Page, text: string): Promise<string> {
  await openBar(page);
  await page.evaluate((text) => {
    const input = document.activeElement as HTMLInputElement;
    input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.setSelectionRange(text.length, text.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste', data: text }));
  }, text);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar's answer)
  await page.waitForTimeout(400);
  const said = await barText(page);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  return said;
}

async function shareOpen(page: Page): Promise<void> {
  if (await page.$('#share')) return;
  await page.click('[data-share-open]');
  await page.waitForSelector('#share [data-share=sql]', { timeout: STEP });
}
async function shareClose(page: Page): Promise<void> {
  if (!(await page.$('#share'))) return;
  // A popup is drawn before it takes focus: an Escape sent sooner goes to
  // the page, and the menu stays.
  await page.waitForFunction(() => !!document.querySelector('#share')?.contains(document.activeElement), null, { timeout: 2000 }).catch(() => page.focus('#share button').catch(() => {}));
  await page.keyboard.press('Escape');
  await page.waitForSelector('#share', { state: 'detached', timeout: STEP }).catch(() => {});
}
const shareLine = (page: Page, item: string) => page.textContent(`#share [data-share=${item}] [data-share-line]`).then((text) => text ?? '');
/** The items' lines once both formats' estimates are in. */
async function shareLines(page: Page): Promise<{ csv: string; xlsx: string; parquet: string; jsonl: string }> {
  await shareOpen(page);
  const read = async () => ({ csv: await shareLine(page, 'csv'), xlsx: await shareLine(page, 'xlsx'), parquet: await shareLine(page, 'parquet'), jsonl: await shareLine(page, 'jsonl') });
  // An item's size joins its line once its estimate is read.
  return until("Share's items estimated", read, (lines) => /about|smaller|over the|more than/i.test(lines.csv) && /about|smaller|over the|more than/i.test(lines.parquet));
}

/** "Copy as SQL" from Share: the text the clipboard took (Share left
 *  open with `open`). */
async function copySql(page: Page, { open = false } = {}): Promise<string> {
  await shareClose(page);
  const before = await g(page, (x) => x.__xClip!.length);
  await shareOpen(page);
  await page.click('#share [data-share=sql]');
  const clip = await until('the clipboard written', () => g(page, (x) => x.__xClip!), (clip) => clip.length > before);
  if (!open) await shareClose(page);
  return clip.at(-1)!;
}

/** `action`'s download, saved under `dir`: its path and its name. */
async function download(page: Page, dir: string, action: () => Promise<unknown>, timeout = LONG): Promise<{ path: string; name: string }> {
  const [got] = await Promise.all([page.waitForEvent('download', { timeout }), action()]);
  const name = got.suggestedFilename();
  const path = join(dir, `${Date.now()}-${name}`);
  await got.saveAs(path);
  return { path, name };
}

/** The storage's export files, and DuckDB's export names. */
async function held(page: Page): Promise<{ stored: string[]; duckdb: number }> {
  const stored = await page.evaluate(async () => {
    const real = (globalThis as unknown as G).__xDir;
    if (!real) return [];
    try {
      const dir = await (await real()).getDirectoryHandle('tycho-export', { create: true });
      const names: string[] = [];
      for await (const name of (dir as unknown as { keys(): AsyncIterable<string> }).keys()) names.push(name);
      return names;
    } catch {
      return [];
    }
  });
  const duckdb = Number(await readDuckDB(page, "SELECT count(*) FROM glob('tycho/export*')"));
  return { stored, duckdb };
}
/** Nothing held, but `kept` stored copies. */
async function nothingHeld(page: Page, check: Check, what: string, kept = 0): Promise<void> {
  const h = await until('the export let go', () => held(page), (h) => h.stored.length === kept && h.duckdb === 0, 8000).catch(() => held(page));
  check(`${what}: nothing left held`, h.stored.length === kept && h.duckdb === 0, `the storage's tycho-export/ ${h.stored.length ? h.stored.join(', ') : 'empty'} (${kept} kept expected); DuckDB's export names ${h.duckdb}`);
}

/** Whether leaving now raises the browser's prompt: a `beforeunload` read. */
const prompts = (page: Page) =>
  page.evaluate(() => {
    const event = new Event('beforeunload', { cancelable: true });
    dispatchEvent(event);
    return event.defaultPrevented;
  });

async function dropFile(page: Page, file: string): Promise<void> {
  await page.evaluate(() => {
    const x = globalThis as unknown as G;
    if (!x.__xDropInput) {
      const input = document.createElement('input');
      input.type = 'file';
      input.hidden = true;
      document.body.append(input);
      x.__xDropInput = input;
    }
  });
  const input = await page.evaluateHandle(() => (globalThis as unknown as G).__xDropInput!);
  await input.asElement()!.setInputFiles(file);
  await page.evaluate(() => {
    const file = (globalThis as unknown as G).__xDropInput!.files![0]!;
    const transfer = new DataTransfer();
    transfer.items.add(file);
    for (const type of ['dragenter', 'dragover', 'drop'])
      document.querySelector('canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
  });
}
const shownCount = (page: Page) => page.evaluate(() => performance.getEntriesByName('tycho:file-shown', 'mark').length);
/** Drops `file` and waits for it to show, and a CSV's load to end unless `loading`. */
async function open(page: Page, file: string, { loading = false } = {}): Promise<void> {
  const before = await shownCount(page);
  await dropFile(page, file);
  await page.waitForFunction((before) => performance.getEntriesByName('tycho:file-shown', 'mark').length > before, before, { timeout: TIMEOUT });
  if (!loading) await page.waitForFunction(() => (globalThis as unknown as G).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG });
  // wait: to convert (the file's table drawn)
  await page.waitForTimeout(500);
}
async function openSample(page: Page): Promise<void> {
  await page.click('#first [data-action=sample]');
  await page.waitForFunction(() => (globalThis as unknown as G).__tychoView?.source.kind === 'sample', null, { timeout: TIMEOUT });
  // wait: to convert (the sample's table drawn)
  await page.waitForTimeout(500);
}

/** Until no task is listed. */
const noTasks = (page: Page, timeout = LONG) => until('no task left', () => tasks(page), (t) => t.length === 0, timeout);
/** The running export's bytes, once it has written some. */
const writing = (page: Page, over = 1) =>
  until('an export writing', () => exportTasks(page), (t) => t.some((task) => task.running && (task.progress?.done ?? 0) >= over), TIMEOUT).then((t) => t.find((task) => task.running)!);

async function stopTask(page: Page, id: number): Promise<void> {
  if (!(await page.$('#tasks'))) await page.click('header [data-tasks]');
  await page.click(`#tasks [data-task-stop="${id}"]`);
}

/** The view's columns as the table draws them: hidden ones left out. */
const drawn = (page: Page) => g(page, (x) => x.__tychoView!.columns.filter((column) => !column.hidden).map((column) => column.name));

/** A header dragged from column `from` to after column `to` (`command.ts`). */
async function moveColumn(page: Page, from: number, to: number): Promise<void> {
  const l = await page.evaluate(() => {
    const probe = (globalThis as unknown as G).__tychoTableLayout!;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    return { ...probe, left: probe.left + canvas.left, top: probe.top + canvas.top };
  });
  const [a, b] = [l.columns[from]!, l.columns[to]!];
  const grab = Math.min(Math.max(a.icon ? a.icon.x + a.icon.width + 6 : 12, a.width / 2), a.width - 12);
  const y = l.top - l.rowHeight / 2;
  const at = { x: l.left + a.x + grab, y };
  const frames = () => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await page.mouse.move(at.x, at.y);
  await frames();
  await page.mouse.down();
  await page.mouse.up();
  // wait: fixed, past the double press's window
  await page.waitForTimeout(450);
  await page.mouse.move(at.x, at.y);
  await frames();
  await page.mouse.down();
  const end = { x: l.left + b.x + (b.width * 3) / 4, y };
  for (let step = 1; step <= 8; step++) await page.mouse.move(at.x + ((end.x - at.x) * step) / 8, y);
  await page.mouse.up();
  await page.mouse.move(1, 1);
}

// ---------------------------------------------------------- native DuckDB

const native = await (await DuckDBInstance.create(':memory:')).connect();
await native.run("SET threads = 1; SET TimeZone = 'UTC'");
type Cell = string | number | boolean | null;
const rows = async (sql: string): Promise<Cell[][]> => (await native.runAndReadAll(sql)).getRows().map((row) => row.map((cell: unknown) => (typeof cell === 'bigint' ? Number(cell) : cell === null || typeof cell !== 'object' ? (cell as Cell) : String(cell))));
const one = async (sql: string) => (await rows(sql))[0]?.[0] ?? null;
const lit = (text: string) => `'${text.replaceAll("'", "''")}'`;
const ident = (text: string) => `"${text.replaceAll('"', '""')}"`;

/** The copied SQL with each file named in it read where it lies. */
function onDisk(sql: string, files: Record<string, string>): string {
  return sql.replace(/read_(parquet|csv|json)\('((?:[^']|'')*)'/g, (_all, kind: string, name: string) => {
    const path = files[name.replaceAll("''", "'")];
    if (!path) throw new Error(`the copied SQL reads ${name}, which the check didn't open`);
    return `read_${kind}(${lit(path)}`;
  });
}

let scratch = '';
let made = 0;
/** A CSV file read as text, with its row number, as a table. */
const csvTable = (path: string) => `(SELECT row_number() OVER () AS __n, * FROM read_csv(${lit(path)}, header = true, all_varchar = true, delim = ',', quote = '"', escape = '"', allow_quoted_nulls = false, null_padding = false))`;

interface Compared {
  ok: boolean;
  detail: string;
}
/** Whether a type holds others, each read by its own rule. */
const nested = (type: DuckType) => !!(type.valueType || type.entryTypes);
/** `type` with every leaf text: a value cast to it keeps DuckDB's digits
 *  through `to_json`, which respells a number's. */
function textType(type: DuckType): string {
  if (type.keyType) return `MAP(VARCHAR, ${textType(type.valueType!)})`;
  if (type.valueType) return `${textType(type.valueType)}[${type.length ?? ''}]`;
  if (type.entryTypes) return `STRUCT(${type.entryTypes.map((each, at) => `${ident(type.entryNames![at]!)} ${textType(each)}`).join(', ')})`;
  return 'VARCHAR';
}
/** What a line holds for a value of `type`, from DuckDB's text of it (a
 *  nested value's, its leaves'), by the rule each type is written by. */
function lineValue(given: unknown, type: DuckType): unknown {
  if (given === null || given === undefined) return null;
  if (type.keyType) return Object.fromEntries(Object.entries(given as object).map(([key, each]) => [key, lineValue(each, type.valueType!)]));
  if (type.valueType) return (given as unknown[]).map((each) => lineValue(each, type.valueType!));
  if (type.entryTypes) return Object.fromEntries(type.entryNames!.map((key, at) => [key, lineValue((given as Record<string, unknown>)[key], type.entryTypes![at]!)]));
  const [text, name] = [String(given), type.toString()];
  if (type.alias === 'JSON') return parsed(text);
  if (name === 'BOOLEAN') return text === 'true';
  if (NUMBER.test(name)) return WORDS[text] ?? new Digits(zeroed(text));
  return name.startsWith('TIMESTAMP') ? iso(text) : text;
}
/** A line's value as text, a number's digits told from a string of them. */
const spelled = (value: unknown) => JSON.stringify(value, (_key, each: unknown) => (each instanceof Digits ? { '#': each.digits } : each));
/** A JSONL line's key as native DuckDB names the view's column: the second
 *  of two that differ only by case ends in `_1`. */
const asRead = (key: string, at: number, keys: string[]): string => (keys.slice(0, at).some((other) => other.toLowerCase() === key.toLowerCase()) ? `${key}_1` : key);

type Wanted = { names: string[]; lines: string[][] };
/** The last of them, kept: one view is saved several ways in a row. */
let lastWanted: { sql: string; wanted: Wanted } | null = null;
/** `sql`'s rows on native DuckDB, each value as a line should hold it. The
 *  files a check reads don't change under one name. */
async function wantedLines(sql: string): Promise<Wanted> {
  if (lastWanted?.sql === sql) return lastWanted.wanted;
  const shape = await native.runAndReadAll(`SELECT * FROM (${sql}) LIMIT 0`);
  const [names, types] = [shape.columnNames(), shape.columnTypes()];
  const values = types.map((type, at) => (nested(type) ? `CAST(to_json(CAST(#${at + 1} AS ${textType(type)})) AS VARCHAR)` : `CAST(#${at + 1} AS VARCHAR)`));
  const read = (await native.runAndReadAll(`SELECT ${values.join(', ')} FROM (${sql})`)).getRows() as (string | null)[][];
  const wanted = { names, lines: read.map((row) => row.map((text, at) => spelled(lineValue(text !== null && nested(types[at]!) ? JSON.parse(text) : text, types[at]!)))) };
  lastWanted = { sql, wanted };
  return wanted;
}
/** A JSONL file against the copied SQL's rows: every line parsed, its keys
 *  the view's columns in order, each value digit for digit; `order` as
 *  `compare`'s. */
async function compareLines(file: string, query: string, order: string): Promise<Compared> {
  const want = await wantedLines(query);
  const written = readFileSync(file, 'utf8').split('\n');
  if (written.pop() !== '') return { ok: false, detail: "its last line doesn't end" };
  if (written[0]?.startsWith('\ufeff')) return { ok: false, detail: 'A MARK first' };
  const got: string[][] = [];
  for (const [at, line] of written.entries()) {
    let object: Record<string, unknown>;
    try {
      object = parsed(line) as Record<string, unknown>;
    } catch (error) {
      return { ok: false, detail: `line ${at + 1} isn't JSON (${(error as Error).message}): ${line.slice(0, 160)}` };
    }
    const keys = Object.keys(object);
    if (keys.map(asRead).join('\0') !== want.names.join('\0')) return { ok: false, detail: `line ${at + 1}'s keys are ${keys.join(', ')}, the view's columns ${want.names.join(', ')}` };
    got.push(Object.values(object).map(spelled));
  }
  return judged(got, want, order, 'lines');
}
/** `got`'s rows against `want`'s, each value spelled alike. */
function judged(got: string[][], want: Wanted, order: string, what: string): Compared {
  if (got.length !== want.lines.length) return { ok: false, detail: `${got.length} ${what} of ${want.lines.length} rows` };
  const joined = (lines: string[][]) => lines.map((line) => line.join('\0'));
  const differs = (a: string[], b: string[]) => a.findIndex((line, at) => line !== b[at]);
  const [mine, theirs] = [joined(got), joined(want.lines)];
  const off = order === 'total' ? differs(mine, theirs) : differs([...mine].sort(), [...theirs].sort());
  if (off >= 0) return { ok: false, detail: order === 'total' ? `line ${off + 1}: ${mine[off]?.replaceAll('\0', ',').slice(0, 200)}, for ${theirs[off]?.replaceAll('\0', ',').slice(0, 200)}` : "the rows aren't the copied SQL's" };
  let ordered = '';
  if (order !== 'total' && order !== 'none') {
    const column = want.names.indexOf(order);
    const at = differs(got.map((line) => line[column]!), want.lines.map((line) => line[column]!));
    if (column < 0 || at >= 0) return { ok: false, detail: `out of ${order}'s order at line ${at + 1}` };
    ordered = `, in ${order}'s order`;
  }
  return { ok: true, detail: `${got.length.toLocaleString('en-US')} ${what}, every value the copied SQL's${order === 'total' ? ', in order' : ordered}` };
}
/** A cell as `compareSheet` says both sides: a number by its value, a time to
 *  ten microseconds, since a day's number as a double is off by one of them at
 *  most (`data/xlsx-write-check.ts` holds the microsecond). */
function plainCell(cell: string): string {
  if (cell.startsWith('n:')) return `n:${Number(cell.slice(2))}`;
  const time = /^([sh]:)(?:(.{10}) )?(\d\d):(\d\d):(\d\d)(?:\.(\d+))?$/.exec(cell);
  if (!time) return cell;
  const [, kind, day, hours, minutes, seconds, part = ''] = time;
  const micros = ((Number(hours) * 60 + Number(minutes)) * 60 + Number(seconds)) * 1_000_000 + Number(part.padEnd(6, '0').slice(0, 6));
  return `${kind}${day ? (Date.parse(`${day}T00:00:00Z`) / 86_400_000) * 8_640_000_000 + Math.round(micros / 10) : Math.round(micros / 10)}`;
}
/** What a cell holds for DuckDB's `text` of a value of `type`
 *  (`data/xlsx-values.ts`, by hand, holds the module to the same). */
function cellOf(text: string | null, type: string): string {
  if (text === null || text === '') return '';
  if (type === 'BOOLEAN') return `b:${text}`;
  if (NUMBER.test(type)) {
    const digits = text.replace(/^-/, '').replace(/^(\d+)\.(\d*?)0*$/, (_, whole: string, part: string) => `${whole}.${part}`).replace(/\.$/, '');
    const count = digits.includes('.') ? digits.replace('.', '').replace(/^0+/, '').length : digits.replace(/0+$/, '').length;
    return /^-?(nan|inf)$/.test(text) || (!/^(FLOAT|DOUBLE)$/.test(type) && count > 15) ? `t:${text}` : plainCell(`n:${text}`);
  }
  const day = /^(\d{4})-\d\d-\d\d/.exec(text)?.[0];
  const known = !!day && day >= '1900-03-01' && !text.includes('(BC)');
  if (type === 'DATE') return known ? `d:${text}` : `t:${text}`;
  if (type.startsWith('TIMESTAMP')) return known ? plainCell(`s:${text.replace(/\+00$/, '').replace(/(\.\d{6})\d+$/, '$1')}`) : `t:${text}`;
  if (type === 'TIME') return text === '24:00:00' ? `t:${text}` : plainCell(`h:${text}`);
  return `t:${text.slice(0, 32_767).replace(/[\ud800-\udbff]$/, '')}`;
}
/** A workbook against the copied SQL's rows: its header, and each cell as its
 *  XML holds it. */
async function compareSheet(file: string, query: string, order: string): Promise<Compared> {
  const shape = await native.runAndReadAll(`SELECT * FROM (${query}) LIMIT 0`);
  const [names, types] = [shape.columnNames(), shape.columnTypes().map((type) => (type.alias === 'JSON' ? 'JSON' : type.toString()))];
  const texts = (await native.runAndReadAll(`SELECT ${names.map((_, at) => `CAST(#${at + 1} AS VARCHAR)`).join(', ')} FROM (${query})`)).getRows() as (string | null)[][];
  const want = { names, lines: texts.map((row) => row.map((text, at) => cellOf(text, types[at]!))) };
  const [head = [], ...cells] = cellsIn(readFileSync(file));
  const header = head.map((cell) => cell?.text ?? '');
  if (header.map(asRead).join('\0') !== names.join('\0')) return { ok: false, detail: `its header is ${header.join(', ').slice(0, 200)}, the view's columns ${names.join(', ').slice(0, 200)}` };
  // A row with nothing in it isn't in the file, the last ones neither.
  const got = Array.from({ length: Math.max(cells.length, want.lines.length) }, (_, row) => names.map((_, at) => plainCell(cellSpelled(cells[row]?.[at]))));
  return judged(got, want, order, 'rows');
}

/**
 * A saved file against the copied SQL's rows on native DuckDB. `order`:
 * `total` compares the rows in order; a column's name, the rows as a
 * multiset and that column's sequence; `none`, the multiset alone.
 */
type Format = 'csv' | 'xlsx' | 'parquet' | 'jsonl';
async function compare(file: string, format: Format, sql: string, files: Record<string, string>, order: string): Promise<Compared> {
  if (format === 'jsonl') return compareLines(file, onDisk(sql, files), order);
  if (format === 'xlsx') return compareSheet(file, onDisk(sql, files), order);
  const bytes = readFileSync(file);
  const expected = join(scratch, `expected-${++made}.${format}`);
  const query = onDisk(sql, files);
  await native.run(`COPY (${query}) TO ${lit(expected)} (${format === 'csv' ? 'FORMAT csv' : 'FORMAT parquet, COMPRESSION zstd'})`);
  const said: string[] = [];
  let ok = true;
  if (format === 'csv') {
    const marked = MARK.every((byte, at) => bytes[at] === byte);
    const body = bytes.subarray(marked ? 3 : 0);
    const want = readFileSync(expected);
    said.push(marked ? 'the mark first' : 'NO MARK');
    ok &&= marked;
    const header = body.subarray(0, body.indexOf(10)).toString();
    const wantHeader = want.subarray(0, want.indexOf(10)).toString();
    if (header !== wantHeader) {
      ok = false;
      said.push(`header ${JSON.stringify(header.slice(0, 120))} for ${JSON.stringify(wantHeader.slice(0, 120))}`);
    }
    if (order === 'total') {
      const same = body.equals(want);
      ok &&= same;
      said.push(same ? `byte for byte native DuckDB's (${body.length.toLocaleString('en-US')} bytes)` : `${body.length} bytes, native ${want.length}: they differ`);
      return { ok, detail: said.join('; ') };
    }
    const got = join(scratch, `got-${made}.csv`);
    writeFileSync(got, body);
    const [a, b] = [csvTable(got), csvTable(expected)];
    return tables(a, b, order, said, ok);
  }
  const codecs = (await rows(`SELECT DISTINCT compression FROM parquet_metadata(${lit(file)})`)).map((row) => String(row[0]));
  const zstd = codecs.length > 0 && codecs.every((codec) => codec === 'ZSTD');
  ok &&= zstd || codecs.length === 0;
  said.push(codecs.length ? `codec ${codecs.join(',')}` : 'no row groups');
  const types = async (path: string) => (await rows(`DESCRIBE SELECT * FROM read_parquet(${lit(path)})`)).map((row) => `${row[0]} ${row[1]}`).join(', ');
  const [gotTypes, wantTypes] = [await types(file), await types(expected)];
  if (gotTypes !== wantTypes) {
    ok = false;
    said.push(`columns ${gotTypes} for ${wantTypes}`);
  }
  const table = (path: string) => `(SELECT file_row_number + 1 AS __n, * EXCLUDE (file_row_number) FROM read_parquet(${lit(path)}, file_row_number = true))`;
  return tables(table(file), table(expected), order, said, ok);
}
async function tables(a: string, b: string, order: string, said: string[], ok: boolean): Promise<Compared> {
  const count = Number(await one(`SELECT count(*) FROM ${a}`));
  const want = Number(await one(`SELECT count(*) FROM ${b}`));
  const missing = Number(await one(`SELECT count(*) FROM (SELECT * EXCLUDE __n FROM ${b} EXCEPT ALL SELECT * EXCLUDE __n FROM ${a})`));
  const extra = Number(await one(`SELECT count(*) FROM (SELECT * EXCLUDE __n FROM ${a} EXCEPT ALL SELECT * EXCLUDE __n FROM ${b})`));
  ok &&= count === want && missing === 0 && extra === 0;
  said.push(`${count.toLocaleString('en-US')} rows of ${want.toLocaleString('en-US')}${missing || extra ? `, ${missing} missing, ${extra} extra` : ', the same rows'}`);
  if (order !== 'none') {
    const columns = order === 'total' ? '*' : `__n, ${ident(order)}`;
    const out = Number(await one(`SELECT count(*) FROM (SELECT ${columns} FROM ${a} EXCEPT ALL SELECT ${columns} FROM ${b})`));
    ok &&= out === 0;
    said.push(out ? `${out} rows out of order` : order === 'total' ? 'in order' : `in ${order}'s order`);
  }
  return { ok, detail: said.join('; ') };
}

// --------------------------------------------------------------- scenarios

interface Ctx {
  page: Page;
  context: BrowserContext;
  check: Check;
  dir: string;
  browser: string;
  /** A console error the scenario provokes: not a failure. */
  allow: (pattern: RegExp) => void;
}

/** An export from `start` saved by download, compared, its entry read. */
async function saved(ctx: Ctx, what: string, format: Format, start: () => Promise<unknown>, files: Record<string, string>, order: string, copied?: string): Promise<{ path: string; entry: Entry } | null> {
  const { page, check } = ctx;
  const count = (await exportEntries(page)).length + 1;
  const sql = copied ?? (await copySql(page));
  // An export that ends with no download says why in its entry: that fails
  // the step at once, in its words, never the download's wait.
  let over = false;
  const refused = (async () => {
    while (!over) {
      const reply = (await exportEntries(page).catch(() => []))[count - 1]?.reply ?? '';
      if (/^(Stopped\.|Couldn't |"[^"]+" changed since )/.test(reply)) throw new Error(`no download: ${reply}`);
      // wait: poll
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    return null;
  })();
  refused.catch(() => {});
  const file = await Promise.race([download(page, ctx.dir, start), refused]).finally(() => (over = true)).catch((error: Error) => {
    check(`${what}: saved`, false, error.message.split('\n')[0]!);
    return null;
  });
  if (!file) return null;
  const entry = await ended(page, count);
  const compared = await compare(file.path, format, sql, files, order);
  check(`${what}: ${file.name}`, compared.ok && /^(Saved|Sent) /.test(entry.reply), `${compared.detail}; entry "${entry.reply}"`);
  return { path: file.path, entry };
}

async function shapes(ctx: Ctx): Promise<void> {
  const { page, check } = ctx;
  await openSample(page);
  await ensureLog(page);
  const name = await g(page, (x) => x.__tychoView!.source.name);
  const files = { [name]: GCAT };

  // 1. Share's items, and "Copy as SQL".
  const lines = await shareLines(page);
  check("Share's items", /^71,431 rows · about [\d.]+ MB · A spreadsheet opens it$/.test(lines.csv) && lines.xlsx === '71,431 rows · its size is measured when you export · A plain new workbook: values on one sheet' && /^71,431 rows · about [\d.]+ MB$/.test(lines.parquet) && /^71,431 rows · about [\d.]+ MB · One object on each line$/.test(lines.jsonl), `CSV "${lines.csv}"; XLSX "${lines.xlsx}"; Parquet "${lines.parquet}"; JSONL "${lines.jsonl}"`);
  await shareClose(page);
  const sql = await copySql(page, { open: true });
  const copiedRows = Number(await one(`SELECT count(*) FROM (${onDisk(sql, files)})`));
  const copyLine = await shareLine(page, 'sql');
  const news = await until('the live region', () => page.textContent('[data-export-news]').then((t) => t ?? ''), (t) => !!t).catch(() => '');
  check('"Copy as SQL": one SELECT on the clipboard', /^SELECT /.test(sql) && copiedRows === 71431 && copyLine === 'Copied the view as SQL' && news === 'Copied the view as SQL', `${JSON.stringify(sql.slice(0, 80))}…, ${copiedRows} rows natively; its line "${copyLine}", the live region "${news}"`);
  await shareClose(page);

  // 2. CSV from Share, downloaded; "Save again".
  const csv = await saved(ctx, 'CSV from Share', 'csv', async () => {
    await shareOpen(page);
    await page.click('#share [data-share=csv]');
  }, files, 'total');
  if (csv) {
    check('its entry offers "Save again"', /^Sent "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv" to your downloads · [\d.]+ MB$/.test(csv.entry.reply) && !!csv.entry.saveAgain, `"${csv.entry.reply}", ${csv.entry.saveAgain ? `"${csv.entry.saveAgain}"` : 'no Save again'}`);
    const heard = await until('the live region', () => page.textContent('[data-export-news]').then((t) => t ?? ''), (t) => /^Sent /.test(t)).catch(() => 'nothing');
    check('the live region says it was handed over', /^Sent "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv" to your downloads/.test(heard), heard);
    const again = await download(page, ctx.dir, () => page.click(`#log li[data-entry="${csv.entry.id}"] [data-save-again] button`));
    check('"Save again" downloads it again, alike', readFileSync(again.path).equals(readFileSync(csv.path)) && csv.entry.reply.startsWith(`Sent "${again.name}"`), `${again.name}, ${statSync(again.path).size} bytes`);
    await nothingHeld(page, check, 'a kept copy', 1);
  }

  // JSONL from Share, downloaded, its values written as text said in its
  // entry and in the notice (Export 16).
  const lined = await saved(ctx, 'JSONL from Share', 'jsonl', async () => {
    await shareOpen(page);
    await page.click('#share [data-share=jsonl]');
  }, files, 'total');
  const infinite = Number(await one(`SELECT count(*) FROM read_parquet(${lit(GCAT)}) WHERE isinf(apogee_km)`));
  const asText = `"apogee_km": ${infinite} values written as text (Infinity)`;
  if (lined) {
    check('its values written as text, counted above "Save again" (Export 16)', infinite > 0 && lined.entry.wrote.join() === asText && !!lined.entry.saveAgain && /-gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.jsonl$/.test(lined.path), `${JSON.stringify(lined.entry.wrote)}, ${infinite} natively`);
    const told = await noticeNow(page);
    check('and in the notice', new RegExp(`^Sent "gcat-all-rows-\\d{4}-\\d\\d-\\d\\d-\\d{6}\\.jsonl" to your downloads · [\\d.]+ MB\\. ${asText.replace(/[()]/g, '\\$&')}\\.$`).test(told?.text ?? '') && told?.tone === 'plain', `${told?.tone}: "${told?.text}"`);
  }
  let typedPreview = '';
  await saved(ctx, '`export jsonl` typed', 'jsonl', async () => {
    await openBar(page);
    await page.keyboard.type('export jsonl');
    typedPreview = await until('the preview', () => barText(page), (t) => /Saves gcat-all-rows-\[date and time\]\.jsonl/.test(t)).catch(() => barText(page));
    await page.keyboard.press('Enter');
  }, files, 'total');
  check("its preview in the bar", /Saves gcat-all-rows-\[date and time\]\.jsonl · 71,431 rows · about [\d.]+ MB/.test(typedPreview), typedPreview.trim().slice(0, 140));

  // 3. `export parquet` typed, its preview first.
  let preview = '';
  const parquet = await saved(ctx, '`export parquet` typed', 'parquet', async () => {
    await openBar(page);
    await page.keyboard.type('export parquet');
    preview = await until('the preview', () => barText(page), (t) => /Saves gcat-all-rows-\[date and time\]\.parquet/.test(t)).catch(() => barText(page));
    await page.keyboard.press('Enter');
  }, files, 'total');
  check("the bar's preview", /Saves gcat-all-rows-\[date and time\]\.parquet · 71,431 rows · about [\d.]+ MB/.test(preview), preview.trim().slice(0, 140));
  if (csv && parquet) {
    const csvEntry = (await log(page)).find((entry) => entry.id === csv.entry.id);
    check('the next export frees the kept copy', !csvEntry?.saveAgain && (csvEntry?.reply ?? '').includes(COPY_GONE), `the CSV's entry: "${csvEntry?.reply}"${csvEntry?.saveAgain ? ', Save again still there' : ''}`);
    await nothingHeld(page, check, 'after the second export', 1);
  }

  // 4. Filtered, sorted, columns hidden and one moved.
  await command(page, 'filter inclination_deg >= 90');
  await command(page, 'sort launch_date desc');
  await command(page, 'hide jcat, cospar');
  await noTasks(page);
  // wait: to convert (the table drawn with its filter, sort, and hidden columns)
  await page.waitForTimeout(1500);
  const before = await drawn(page);
  await page.locator('#table-slot canvas').click({ position: { x: 300, y: 300 } });
  await moveColumn(page, 1, 3);
  const after = await until('a column moved', () => drawn(page), (d) => d.join() !== before.join()).catch(() => drawn(page));
  check('a view filtered, sorted, two columns hidden, one moved', after.join() !== before.join() && !after.includes('jcat') && !after.includes('cospar'), `drawn ${after.slice(0, 5).join(', ')}…`);
  await noTasks(page);
  for (const format of ['csv', 'parquet', 'jsonl'] as const) {
    const result = await saved(ctx, `that view as ${format}`, format, () => command(page, `export ${format}`), files, 'launch_date');
    if (!result) continue;
    const names = format === 'csv' ? String(await one(`SELECT string_agg(column_name, ',') FROM (DESCRIBE SELECT * FROM ${csvTable(result.path.replace(/$/, ''))})`)) : '';
    if (format === 'csv') {
      const header = names.split(',').slice(1);
      check('its header is the view as drawn', header.join() === after.join(), header.slice(0, 5).join(', ') + '…');
    }
  }

  // 5. `undo` over an export's entry; `sql`; the clipboard refused.
  // The move is the step before the exports: `undo` takes it back.
  const beforeUndo = await log(page);
  await command(page, 'undo');
  const undone = await until('undo', () => log(page), (entries) => entries.some((entry) => entry.current && /^hide /.test(entry.command ?? ''))).catch(() => log(page));
  const current = undone.find((entry) => entry.current);
  const back = await drawn(page);
  check('`undo` steps over the exports to the move', /^hide /.test(current?.command ?? '') && undone.length === beforeUndo.length && back.join() === before.join(), `current: ${current?.command}; ${undone.length} entries; drawn ${back.slice(0, 3).join(', ')}…`);
  const sqlSaid = await command(page, 'sql');
  const sqlEntry = (await log(page)).at(-1);
  check('`sql` puts the view\'s SQL in the log', sqlEntry?.command === 'sql' && /SELECT /.test(sqlEntry.reply), `${JSON.stringify(sqlEntry?.reply.slice(0, 80))}… (${sqlSaid.trim().slice(0, 40)})`);
  await page.evaluate(() => ((globalThis as unknown as G).__xClipRefuse = true));
  const entriesBefore = (await log(page)).length;
  await shareOpen(page);
  await page.click('#share [data-share=sql]');
  const refusedLine = await until('the refusal', () => shareLine(page, 'sql'), (t) => t === CLIP_REFUSED).catch(() => shareLine(page, 'sql'));
  const inLog = await until('the SQL in the log', () => log(page), (e) => e.length > entriesBefore).catch(() => log(page));
  check('the clipboard refused: said, and the SQL in the log', refusedLine === CLIP_REFUSED && inLog.at(-1)?.command === 'sql' && /SELECT /.test(inLog.at(-1)!.reply), `"${refusedLine}"; the log's last: ${inLog.at(-1)?.command}`);
  await page.evaluate(() => ((globalThis as unknown as G).__xClipRefuse = false));
  await shareClose(page);

  // 6. Grouped, by a period, a pivot.
  for (const [line, keyColumn, what] of [
    ['group orbit sum(mass_kg)', 'none', 'a grouped view'],
    ['group launch_date by year count', 'none', 'a period key'],
    ['group country across orbit_class', 'none', 'a pivot'],
  ] as const) {
    await command(page, 'clear all');
    await command(page, line);
    await noTasks(page);
    // wait: to convert (the grouped view drawn)
    await page.waitForTimeout(500);
    const csvSaved = await saved(ctx, `${what} as CSV`, 'csv', () => command(page, 'export csv'), files, keyColumn);
    const parquetSaved = await saved(ctx, `${what} as Parquet`, 'parquet', () => command(page, 'export parquet'), files, keyColumn);
    await saved(ctx, `${what} as JSONL`, 'jsonl', () => command(page, 'export jsonl'), files, keyColumn);
    if (what === 'a period key' && parquetSaved) {
      const type = String(await one(`SELECT column_type FROM (DESCRIBE SELECT * FROM read_parquet(${lit(parquetSaved.path)})) LIMIT 1`));
      check('a period key is a date in the Parquet file', type === 'DATE', type);
    }
    if (what === 'a grouped view' && csvSaved) {
      const total = Number(await one(`SELECT count(*) FROM ${csvTable(csvSaved.path)} WHERE lower(coalesce(orbit, '')) LIKE '%total%'`).catch(() => 0));
      check('no totals row', total === 0, `${total} rows named total`);
    }
    // `undo` of the step that opened it closes it.
    await command(page, 'undo');
    await until('back to All rows', () => views(page), (v) => v.length === 1);
  }
  await command(page, 'clear all');
  await noTasks(page);

  // 7. Pasted and typed together.
  const both = await paste(page, JSON.stringify({ actions: [{ sort: { column: 'name' } }, { export: 'csv' }] }));
  check('a pasted action with an export refused, naming it', /Step 2 of 2, export csv: export runs on a line of its own/.test(both), both.trim().slice(0, 140));
  await saved(ctx, '`{"export": "csv"}` pasted alone', 'csv', () => paste(page, '{"export": "csv"}'), files, 'total');

  await saved(ctx, '`{"export": "jsonl"}` pasted alone', 'jsonl', () => paste(page, '{"export": "jsonl"}'), files, 'total');
  // A view whose rows have no NaN or infinity says nothing of them.
  await command(page, 'filter apogee_km < 1000');
  await noTasks(page);
  const plain = await saved(ctx, 'a view with no infinity as JSONL', 'jsonl', () => command(page, 'export jsonl'), files, 'total');
  if (plain) {
    const told = await noticeNow(page);
    check('no line of values written as text, in its entry or the notice', plain.entry.wrote.length === 0 && /^Sent "gcat-[\w-]+\.jsonl" to your downloads · [\d.]+ MB$/.test(told?.text ?? ''), `${JSON.stringify(plain.entry.wrote)}; "${told?.text}"`);
  }
  await command(page, 'clear all');
  await noTasks(page);

  // 8. The save dialog.
  await page.evaluate(() => ((globalThis as unknown as G).__xPicker = 'file'));
  const count = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  const pickedEntry = await ended(page, count);
  const picked = await page.evaluate(async () => {
    const dir = await (await (globalThis as unknown as G).__xDir!()).getDirectoryHandle('picked');
    const file = await (await dir.getFileHandle('picked-gcat-all-rows.csv')).getFile();
    return { size: file.size, head: [...new Uint8Array(await file.slice(0, 3).arrayBuffer())] };
  }).catch((error: Error) => ({ size: 0, head: [] as number[], error: error.message }));
  check('a picked file: the CSV with its mark, the stored copy gone', /^Saved "picked-gcat-all-rows\.csv" · [\d.]+ MB$/.test(pickedEntry.reply) && picked.size > 1_000_000 && picked.head.join() === MARK.join() && !pickedEntry.saveAgain, `"${pickedEntry.reply}"; ${picked.size} bytes, head ${picked.head.join(',')}`);
  await nothingHeld(page, check, 'after a picked file');
  await page.evaluate(() => ((globalThis as unknown as G).__xPicker = 'cancel'));
  const offered: string[] = [];
  for (const format of ['csv', 'xlsx', 'parquet', 'jsonl']) {
    await page.evaluate(() => ((globalThis as unknown as G).__xPickTypes = undefined));
    await command(page, `export ${format}`);
    offered.push(await until('the dialog', () => page.evaluate(() => (globalThis as unknown as G).__xPickTypes?.join() ?? ''), (types) => !!types).catch(() => 'none'));
  }
  check("the save dialog offers each format's own ending", offered.join() === '.csv,.xlsx,.parquet,.jsonl', offered.join());
  const entries = (await log(page)).length;
  await command(page, 'export csv');
  // wait: fixed, nothing may be logged in this span
  await page.waitForTimeout(1500);
  check('a canceled dialog logs nothing', (await log(page)).length === entries && (await exportTasks(page)).length === 0, `${(await log(page)).length - entries} new entries`);
  await nothingHeld(page, check, 'after a cancel');
  await page.evaluate(() => ((globalThis as unknown as G).__xPicker = 'absent'));

  // 9. No room (after the picked file, so no copy is kept: a kept copy
  // counts as free).
  const viewSql = await copySql(page);
  await page.evaluate(() => ((globalThis as unknown as G).__xQuota = 5_000_000));
  await shareClose(page);
  await shareOpen(page);
  const tight = await until('the room read again', () => shareLine(page, 'csv'), (t) => /free in this browser's storage/.test(t)).catch(() => shareLine(page, 'csv'));
  const label = await page.textContent('#share [data-share=csv] span span');
  check('no room: the item says so before the press', /^About [\d.]+ MB, more than the [\d.]+ MB free in this browser's storage\. See the ways around it\.$/.test(tight) && label === 'Export as CSV…', `"${label}": "${tight}"`);
  await page.click('#share [data-share=csv]');
  await page.waitForSelector('#share [data-export-panel=csv]', { timeout: STEP });
  const panel = await page.evaluate(() => {
    const p = document.querySelector('#share [data-export-panel]')!;
    return {
      facts: [...p.querySelectorAll('[data-export-facts] li')].map((li) => li.textContent),
      refusal: p.querySelector('[data-export-refusal]')?.textContent ?? '',
      inputs: p.querySelectorAll('input, textarea').length,
      sql: !!p.parentElement!.querySelector('[data-export-sql]'),
      save: p.parentElement!.querySelector('[data-export-save]')!.getAttribute('aria-disabled'),
    };
  });
  check("the refusing panel: its facts, the refusal, no name, Copy as SQL", panel.facts.length === 4 && /^Not enough room in this browser's storage/.test(panel.refusal) && panel.inputs === 0 && panel.sql && panel.save === 'true', `${panel.facts.join(' | ')}; "${panel.refusal.slice(0, 90)}…"; ${panel.inputs} inputs`);
  const formats = await page.locator('#share [data-format]').allTextContents();
  check('the switch holds the four formats', formats.join() === 'CSV,XLSX,Parquet,JSONL', formats.join());
  await page.click('#share [data-format=jsonl]');
  const jsonlPanel = await page.textContent('#share [data-export-panel=jsonl]');
  check("JSONL's panel: refused too, Parquet offered with its size", /one object on each line/.test(jsonlPanel ?? '') && /or switch to Parquet \(about [\d.]+ MB\)\. To take all of it as JSONL,/.test(jsonlPanel ?? ''), (jsonlPanel ?? '').slice(0, 420));
  await page.click('#share [data-format=parquet]');
  const enabled = await page.getAttribute('#share [data-export-save]', 'aria-disabled');
  check('the switch to Parquet enables Save', enabled === null, `aria-disabled ${enabled}`);
  await saved(ctx, 'Parquet saved from the panel', 'parquet', () => page.click('#share [data-export-save]'), files, 'total', viewSql);
  const refused = await command(page, 'export csv');
  check('`export csv` refused in the bar for room', /Can't export: Needs about [\d.]+ MB and the browser's storage has [\d.]+ MB free/.test(refused), refused.trim().slice(0, 140));
  await page.evaluate(() => ((globalThis as unknown as G).__xQuota = null));

  // 10. The kept copy at the file's close; the sweep at start.
  await saved(ctx, 'one more, kept', 'csv', () => command(page, 'export csv'), files, 'total');
  await nothingHeld(page, check, 'a kept copy', 1);
  const small = join(ctx.dir, 'small.csv');
  writeFileSync(small, 'a,b\n1,2\n');
  await open(page, small);
  await nothingHeld(page, check, "the kept copy at the file's close");
  const other = await ctx.context.newPage();
  await other.goto('about:blank');
  await other.goto(url.href);
  await waitMark(other, 'tycho:engine-locked', 0, TIMEOUT);
  // A file another tab holds, and one no tab holds.
  await other.evaluate(async () => {
    const dir = await navigator.storage.getDirectory().then((root) => root.getDirectoryHandle('tycho-export', { create: true }));
    await dir.getFileHandle('othertab-1.csv', { create: true });
    await dir.getFileHandle('lefttab-1.csv', { create: true });
    void navigator.locks.request('tycho-export/othertab-1.csv', () => new Promise(() => {}));
  });
  await page.reload();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const swept = await until('the sweep', () => held(page), (h) => !h.stored.includes('lefttab-1.csv')).catch(() => held(page));
  check("a reload's sweep: a left file removed, another tab's kept", !swept.stored.includes('lefttab-1.csv') && swept.stored.includes('othertab-1.csv'), swept.stored.join(', ') || 'empty');
  await other.close();
  await page.reload();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await nothingHeld(page, check, 'the other tab closed, after a reload');
}

async function odd(ctx: Ctx): Promise<void> {
  const { page, check, dir } = ctx;
  // The odd values, as export-check writes them; a pivot's odd names; a CSV
  // with a correction to make; one that loads for a while.
  const oddFile = join(dir, 'odd.parquet');
  await native.run(`COPY (
    SELECT * FROM (VALUES
      (1, NULL, NULL::DECIMAL(10,2), NULL::TIMESTAMPTZ, NULL::DATE, NULL::DOUBLE),
      (2, '', 1.50, '2024-03-05 12:34:56.789+00'::TIMESTAMPTZ, '2024-03-05'::DATE, 'nan'::DOUBLE),
      (3, '=1+1', 0.10, '2024-03-05 00:00:00+00'::TIMESTAMPTZ, 'infinity'::DATE, 'inf'::DOUBLE),
      (4, 'say "hi", then
leave', -2.00, NULL, '1999-12-31'::DATE, -0.5),
      (5, '+1', 3.25, NULL, NULL, 1e300),
      (6, '-x', NULL, NULL, NULL, NULL),
      (7, '@a', NULL, NULL, NULL, NULL)
    ) AS t(id, "text, quoted", amount, "at", "day", ratio)
  ) TO ${lit(oddFile)} (FORMAT parquet)`);
  const pivotFile = join(dir, 'pivot.parquet');
  await native.run(`COPY (SELECT * FROM (VALUES ('a', '', 1), ('a', 'k', 2), ('b', 'x', 3), ('b', NULL, 4), ('c', 'k', 5)) AS t(k, cat, v)) TO ${lit(pivotFile)} (FORMAT parquet)`);
  const twinsFile = join(dir, 'twins.parquet');
  await native.run(`COPY (SELECT * FROM (VALUES ('a', 'NY', 1), ('a', 'ny', 2), ('b', 'NY', 3), ('b', 'LA', 4), ('c', 'ny', 5), ('c', 'NY', 6)) AS t(k, city, v)) TO ${lit(twinsFile)} (FORMAT parquet)`);
  const codes = join(dir, 'codes.csv');
  writeFileSync(codes, 'code,amount\n' + Array.from({ length: 200 }, (_, i) => `${String(i + 1).padStart(3, '0')},${i}`).join('\n') + '\n');
  const big = join(dir, 'big.csv');
  writeFileSync(big, 'id,name,value\n' + Array.from({ length: 1_500_000 }, (_, i) => `${i},object number ${i},${i / 7}`).join('\n') + '\n');

  await open(page, oddFile);
  await ensureLog(page);
  let name = await g(page, (x) => x.__tychoView!.source.name);
  await saved(ctx, 'the odd values as CSV', 'csv', () => command(page, 'export csv'), { [name]: oddFile }, 'total');
  const oddCsv = (await exportEntries(page)).length;
  void oddCsv;
  await saved(ctx, 'the odd values as Parquet', 'parquet', () => command(page, 'export parquet'), { [name]: oddFile }, 'total');
  await saved(ctx, 'the odd values as JSONL', 'jsonl', () => command(page, 'export jsonl'), { [name]: oddFile }, 'total');
  const formula = await download(page, dir, () => command(page, 'export csv'));
  await ended(page, (await exportEntries(page)).length);
  const text = readFileSync(formula.path, 'utf8');
  check('a cell that starts with = written as it is', /\n3,=1\+1,/.test(text) && /\n2,"",/.test(text) && /\n1,,/.test(text), JSON.stringify(text.split('\n').slice(0, 4).join('⏎')).slice(0, 160));

  // A view with no rows.
  await command(page, 'filter id > 100');
  await noTasks(page);
  const empty = await saved(ctx, 'a view with no rows as CSV', 'csv', () => command(page, 'export csv'), { [name]: oddFile }, 'total');
  if (empty) {
    const lines = readFileSync(empty.path, 'utf8').split('\n').filter(Boolean);
    check('a header alone', lines.length === 1, `${lines.length} lines`);
  }
  await saved(ctx, 'a view with no rows as Parquet', 'parquet', () => command(page, 'export parquet'), { [name]: oddFile }, 'total');
  const none = await saved(ctx, 'a view with no rows as JSONL', 'jsonl', () => command(page, 'export jsonl'), { [name]: oddFile }, 'total');
  if (none) check('an empty file', statSync(none.path).size === 0 && none.entry.wrote.length === 0, `${statSync(none.path).size} bytes; "${none.entry.reply}"`);

  // A few very wide lines: a file under 1 MB, admitted by its own rows'
  // text and never by a whole vector's.
  const wideFile = join(dir, 'wide-lines.parquet');
  await native.run(`COPY (SELECT i AS id, CASE WHEN i <= 5 THEN repeat(md5(i::VARCHAR), 5000) ELSE 'short' END AS transcript FROM range(1, 2501) t(i)) TO ${lit(wideFile)} (FORMAT parquet)`);
  await open(page, wideFile);
  await command(page, 'filter id <= 5');
  await noTasks(page);
  const wideCount = (await exportEntries(page)).length;
  const wideLines = await download(page, dir, () => command(page, 'export jsonl')).catch(() => null);
  const wideEnd = await ended(page, wideCount + 1);
  const wideRows = wideLines ? readFileSync(wideLines.path, 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line) as { id: number; transcript: string }) : [];
  check('five lines of 160 kB as JSONL, not refused for memory', wideRows.length === 5 && wideRows.every((row) => row.transcript.length === 160_000), `${wideRows.length} lines; "${wideEnd.reply}"`);

  // A file of a few rows as Parquet, whose tables in DuckDB are whole blocks:
  // once refused for thousands of MiB, each row taken as wide as its blocks.
  const few = Array.from({ length: 4 }, (_, i) => ({ id: i, name: `row ${i}`, value: i / 4, tags: ['a', 'b'] }));
  const fewLines = join(dir, 'few.jsonl');
  writeFileSync(fewLines, few.map((row) => JSON.stringify(row)).join('\n') + '\n');
  const fewCsv = join(dir, 'few.csv');
  writeFileSync(fewCsv, 'id,name,value\n' + few.map((row) => `${row.id},${row.name},${row.value}`).join('\n') + '\n');
  for (const [what, file] of [['JSON Lines', fewLines], ['CSV', fewCsv]] as const) {
    await open(page, file);
    name = await g(page, (x) => x.__tychoView!.source.name);
    await saved(ctx, `four rows of a ${what} file as Parquet, not refused for memory`, 'parquet', () => command(page, 'export parquet'), { [name]: file }, 'total');
  }

  // A pivot's spread names.
  await open(page, pivotFile);
  name = await g(page, (x) => x.__tychoView!.source.name);
  await command(page, 'group k across cat sum(v)');
  await noTasks(page);
  // wait: to convert (the pivot drawn)
  await page.waitForTimeout(500);
  const heads = await drawn(page);
  const pivot = await saved(ctx, 'a pivot with odd values as CSV', 'csv', () => command(page, 'export csv'), { [name]: pivotFile }, 'none');
  if (pivot) {
    const header = readFileSync(pivot.path, 'utf8').slice(1).split('\n')[0]!;
    const names = String(await one(`SELECT string_agg(column_name, '|') FROM (DESCRIBE SELECT * FROM ${csvTable(pivot.path)})`)).split('|').slice(1);
    check("a pivot's spread named as the table heads them", names.join('|') === heads.join('|'), `file ${header}; table ${heads.join(', ')}`);
  }
  // Two of a pivot's headers that differ only by case: the JSONL keeps both
  // and says before it's written that Tycho can't open it again; the CSV
  // and the Parquet file open.
  await open(page, twinsFile);
  await ensureLog(page);
  name = await g(page, (x) => x.__tychoView!.source.name);
  await command(page, 'group k across city sum(v)');
  await noTasks(page);
  const twinsNote = `Tycho can't open it again: "NY" and "ny" differ only by case. It opens the CSV and the Parquet file`;
  const twinLines = await until("Share's items", () => shareLines(page), (l) => l.jsonl.includes('about')).catch(() => shareLines(page));
  await shareClose(page);
  check('a pivot of NY and ny: its JSONL item says it can\'t be opened again, the others nothing', twinLines.jsonl.endsWith(` · ${twinsNote}`) && !/again/.test(twinLines.csv + twinLines.parquet), JSON.stringify(twinLines));
  await openBar(page);
  await page.keyboard.type('export jsonl');
  const twinPreview = await until('the preview', () => barText(page), (t) => t.includes(twinsNote)).catch(() => barText(page));
  check('and so does the bar, before the press', twinPreview.includes(twinsNote), twinPreview.trim().slice(0, 220));
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  const twins: Record<string, string> = {};
  for (const format of ['jsonl', 'csv', 'parquet'] as const) {
    const file = await saved(ctx, `that pivot as ${format}`, format, () => command(page, `export ${format}`), { [name]: twinsFile }, 'none');
    if (file) twins[format] = file.path;
  }
  if (twins.jsonl) check('its keys as the table heads them', Object.keys(JSON.parse(readFileSync(twins.jsonl, 'utf8').split('\n')[0]!) as object).filter((key) => /^ny$/i.test(key)).sort().join() === 'NY,ny', readFileSync(twins.jsonl, 'utf8').split('\n')[0]!);
  for (const format of ['csv', 'parquet'] as const) {
    if (!twins[format]) continue;
    await open(page, twins[format]);
    const heads = await drawn(page);
    check(`its ${format} opens again, both columns in it`, heads.filter((head) => /^ny(_1)?$/i.test(head)).length === 2, heads.join(', '));
  }
  if (twins.jsonl) {
    await dropFile(page, twins.jsonl);
    const why = await until('the refusal', () => page.evaluate(() => document.body.innerText), (t) => /differ only by their case/.test(t), TIMEOUT).catch(() => '');
    check('its JSONL is refused, as said', /keys that differ only by their case/.test(why), why ? why.match(/[^\n]*differ only by their case[^\n]*/)![0] : 'no refusal');
  }
  await open(page, pivotFile);
  await ensureLog(page);
  name = await g(page, (x) => x.__tychoView!.source.name);
  await command(page, 'group k across cat sum(v)');
  await noTasks(page);
  await saved(ctx, 'that pivot as Parquet', 'parquet', () => command(page, 'export parquet'), { [name]: pivotFile }, 'none');

  // A CSV read with a correction.
  await open(page, codes);
  name = await g(page, (x) => x.__tychoView!.source.name);
  await command(page, 'read code as text');
  await page.waitForFunction(() => (globalThis as unknown as G).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG });
  await noTasks(page);
  // wait: to convert (Share's estimates answered)
  await page.waitForTimeout(800);
  const corrected = await shareLines(page);
  await shareClose(page);
  check("a Parquet item of a CSV has no size", /^200 rows · Smaller than the CSV$/i.test(corrected.parquet) || /smaller than the CSV/i.test(corrected.parquet), `"${corrected.parquet}"`);
  const typed = await saved(ctx, 'a CSV read with a correction, as Parquet', 'parquet', () => command(page, 'export parquet'), { [name]: codes }, 'total');
  if (typed) {
    const first = await rows(`SELECT typeof(code), code FROM read_parquet(${lit(typed.path)}) LIMIT 1`);
    check('the corrected column is text, its zeros kept', first[0]?.[0] === 'VARCHAR' && first[0]?.[1] === '001', JSON.stringify(first[0]));
  }

  // A CSV still loading.
  await open(page, big, { loading: true });
  const loading = await command(page, 'export csv');
  const loadingNow = await g(page, (x) => x.__tychoWorkbench?.ingest);
  check('a CSV still loading refused', /still loading/i.test(loading) || loadingNow !== 'loading', `${loading.trim().slice(0, 120)} (ingest ${loadingNow})`);
  await page.waitForFunction(() => (globalThis as unknown as G).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG });

  // A source changed on disk.
  const changing = join(dir, 'changing.parquet');
  copyFileSync(GCAT, changing);
  await open(page, changing);
  // Its end in the notice, the log closed: a save, then a failure.
  const before = (await exportEntries(page)).length;
  await closeLog(page);
  await download(page, dir, () => command(page, 'export csv'));
  const saveNotice = await until('the save in the notice', () => noticeNow(page), (n) => /^Sent /.test(n?.text ?? '')).catch(() => noticeNow(page));
  check('a save said in the notice, the log closed', saveNotice?.tone === 'plain' && /^Sent "changing-[\w-]+\.csv" to your downloads · [\d.]+ MB$/.test(saveNotice.text), `${saveNotice?.tone}: "${saveNotice?.text}"`);
  await ensureLog(page);
  await ended(page, before + 1);
  writeFileSync(changing, readFileSync(pivotFile));
  // DuckDB's worker says so as it fails the read.
  // WebKit's: a missing blob, once the file was read whole by an export
  // before the change.
  ctx.allow(/NotReadableError|could not be read|FileReaderSync|NS_ERROR_FAILURE|NotFoundError|WebKitBlobResource/);
  const count = (await exportEntries(page)).length + 1;
  await closeLog(page);
  await command(page, 'export csv');
  const changed = `"changing.parquet" changed since it was opened, so it can't be exported: open it as it is now.`;
  const failNotice = await until('the failure in the notice', () => noticeNow(page), (n) => /^Couldn't write | changed since /.test(n?.text ?? ''), LONG).catch(() => noticeNow(page));
  check('a failure said in the notice, the log closed', failNotice?.tone === 'error' && failNotice.text === changed, `${failNotice?.tone}: "${(failNotice?.text ?? '').slice(0, 160)}"`);
  await ensureLog(page);
  const failed = await ended(page, count).catch((error: Error) => ({ reply: error.message }) as Entry);
  check('a source changed on disk fails the export, said so', failed.reply === changed, failed.reply.slice(0, 160));
  const viewsBefore = (await views(page)).length;
  await command(page, 'export jsonl');
  const lined = await ended(page, count + 1).catch((error: Error) => ({ reply: error.message }) as Entry);
  const still = await g(page, (x) => x.__tychoView?.source.name);
  check('as JSONL too, the file and its views kept', lined.reply === changed && still === 'changing.parquet' && (await views(page)).length === viewsBefore, `"${lined.reply.slice(0, 160)}"; ${still} open`);
  await nothingHeld(page, check, 'after a failed write');

  // Three columns of NaN and infinity: a line each, and a notice that
  // wraps rather than cut its end.
  const runs = join(dir, 'train-runs-2026-q4-sweep-07.parquet');
  await native.run(`COPY (SELECT i AS step, CASE WHEN i % 5 = 0 THEN 'nan'::DOUBLE WHEN i % 7 = 0 THEN '-inf'::DOUBLE ELSE i / 3 END AS grad_norm, CASE WHEN i % 4 = 0 THEN 'nan'::DOUBLE ELSE i / 9 END AS loss, CASE WHEN i = 8 THEN 'inf'::DOUBLE ELSE i END AS perplexity FROM range(4000) t(i)) TO ${lit(runs)} (FORMAT parquet)`);
  const [norm, loss] = (await rows(`SELECT count(*) FILTER (NOT isfinite(grad_norm)), count(*) FILTER (NOT isfinite(loss)) FROM read_parquet(${lit(runs)})`))[0]!.map((n) => Number(n).toLocaleString('en-US'));
  await open(page, runs);
  await ensureLog(page);
  await download(page, dir, () => command(page, 'export jsonl'));
  const several = (await until('its entry', () => exportEntries(page), (e) => /^Sent /.test(e.at(-1)?.reply ?? ''))).at(-1)!;
  check('several columns: a line each in the entry (Export 17)', several.wrote.join('|') === `"grad_norm": ${norm} values written as text (NaN, -Infinity)|"loss": ${loss} values written as text (NaN)|"perplexity": 1 value written as text (Infinity)`, JSON.stringify(several.wrote));
  await closeLog(page);
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: width === 390 ? 760 : 900 });
    // wait: to convert (the notice laid out at the new width)
    await page.waitForTimeout(500);
    const said = await noticeNow(page);
    const drawn = await page.$eval('[data-notice-text]', (el) => ({ cut: el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1, lines: Math.round(el.clientHeight / 18) }));
    check(`the notice names the first and counts the rest, whole at ${width} px`, /^Sent "train-runs-2026-q4-sweep-07-all-rows-\d{4}-\d\d-\d\d-\d{6}\.jsonl" to your downloads · [\d.]+ kB\. "grad_norm" and 2 more columns have values written as text\.$/.test(said?.text ?? '') && !drawn.cut && drawn.lines <= (width === 390 ? 8 : 3), `${drawn.lines} lines${drawn.cut ? ', CUT' : ''}: "${said?.text}"`);
  }
  await page.setViewportSize({ width: 1440, height: 900 });
}

/** The shown view's columns, each with its type. */
const typed = (page: Page) => g(page, (x) => x.__tychoView!.columns.map((column) => `${column.name} ${column.type}`));

/** Saves the shown view of `from` as JSONL and opens that file: its path and
 *  the name Tycho opened it under. */
async function reopened(ctx: Ctx, what: string, from: string): Promise<{ path: string; name: string } | null> {
  const { page } = ctx;
  const name = await g(page, (x) => x.__tychoView!.source.name);
  const file = await saved(ctx, `${what} as JSONL`, 'jsonl', () => command(page, 'export jsonl'), { [name]: from }, 'total');
  if (!file) return null;
  await open(page, file.path);
  return { path: file.path, name: await g(page, (x) => x.__tychoView!.source.name) };
}

/** Nested values from a Parquet file, and a JSONL file opened again. */
async function lines(ctx: Ctx): Promise<void> {
  const { page, check, dir } = ctx;
  // A struct, a map, and a list of objects, at every depth (WebKit's stack).
  for (const file of ['nested-typed', 'nested-lists', 'nested-text']) {
    const path = join(DATA, `drop/${file}.parquet`);
    await open(page, path);
    await ensureLog(page);
    await saved(ctx, `${file}.parquet as JSONL`, 'jsonl', () => command(page, 'export jsonl'), { [`${file}.parquet`]: path }, 'total');
  }

  // A JSONL file's own view: the same columns and types once opened again,
  // the same rows, and the same bytes when saved again.
  for (const file of ['sniff', 'words', 'nested-text', 'nested-lists']) {
    const path = join(DATA, `fixtures-src/jsonl/${file}.jsonl`);
    await open(page, path);
    await ensureLog(page);
    const before = await typed(page);
    const again = await reopened(ctx, `${file}.jsonl`, path);
    if (!again) continue;
    const after = await typed(page);
    check(`${file}.jsonl opened again: the same columns and types`, after.join() === before.join() && after.length > 0, after.join() === before.join() ? after.join(', ').slice(0, 200) : `was ${before.join(', ')}; is ${after.join(', ')}`);
    const twice = await saved(ctx, `${file}.jsonl, opened again, as JSONL`, 'jsonl', () => command(page, 'export jsonl'), { [again.name]: again.path }, 'total');
    if (twice) check('its bytes the same', readFileSync(twice.path).equals(readFileSync(again.path)), `${statSync(twice.path).size} bytes, ${statSync(again.path).size} before`);
  }

  // An infinite date is a date again.
  const dates = join(dir, 'dates.parquet');
  await native.run(`COPY (SELECT * FROM (VALUES (1, DATE '2026-01-05', 'infinity'::DATE), (2, 'infinity'::DATE, 'infinity'::DATE), (3, '-infinity'::DATE, NULL), (4, NULL, 'infinity'::DATE)) AS t(id, until, forever)) TO ${lit(dates)} (FORMAT parquet)`);
  await open(page, dates);
  await ensureLog(page);
  const dated = await reopened(ctx, 'dates with an infinity', dates);
  if (dated) {
    const after = await typed(page);
    const kept = await one(`SELECT count(*) FROM (${onDisk(await copySql(page), { [dated.name]: dated.path }).replace(/;\s*$/, '')} EXCEPT ALL SELECT * FROM read_parquet(${lit(dates)}))`);
    check('each date column a date again, its infinities with it', after.slice(1).join() === 'until DATE,forever DATE' && kept === 0, `${after.join(', ')}; ${kept} rows differ`);
  }

  // GCAT's file: its apogee a number, sorted as one.
  await open(page, GCAT);
  await ensureLog(page);
  const gcat = await reopened(ctx, 'GCAT', GCAT);
  if (gcat) {
    const apogee = (await typed(page)).find((column) => column.startsWith('apogee_km '));
    await command(page, 'sort apogee_km desc');
    await noTasks(page);
    const sorted = await saved(ctx, 'GCAT opened again, its apogee largest first,', 'jsonl', () => command(page, 'export jsonl'), { [gcat.name]: gcat.path }, 'apogee_km');
    if (sorted) {
      const values = readFileSync(sorted.path, 'utf8').split('\n').filter(Boolean).map((line) => (JSON.parse(line) as { apogee_km: number | string | null }).apogee_km);
      const want = Number(await one(`SELECT count(*) FROM read_parquet(${lit(GCAT)}) WHERE isinf(apogee_km)`));
      const first = values.findIndex((value) => value !== 'Infinity');
      const numbers = values.slice(first).filter((value) => value !== null);
      const falling = numbers.every((value, at) => typeof value === 'number' && (at === 0 || value <= (numbers[at - 1] as number)));
      check('its infinities on top, then every number falling, no apogee last', apogee === 'apogee_km DOUBLE' && first === want && falling && values.slice(first + numbers.length).every((value) => value === null), `${apogee}; ${first} infinities of ${want}, ${numbers.length.toLocaleString('en-US')} numbers from ${numbers[0]}`);
      check('counted again as written as text', sorted.entry.wrote.join() === `"apogee_km": ${want} values written as text (Infinity)`, JSON.stringify(sorted.entry.wrote));
    }
  }
  await nothingHeld(page, check, 'a kept copy', 1);
}

/** A header's arrow, then an export at once: the log keeps their order. */
async function order(ctx: Ctx): Promise<void> {
  const { page, check, dir } = ctx;
  await open(page, X3);
  await ensureLog(page);
  // The first arrow, clear of the log's panel.
  const arrow = (await until("a header's arrow", () => arrows(page), (all) => all.length > 0))[0]!;
  await page.mouse.move(arrow.x, arrow.y);
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const said = async () => (await log(page)).map((entry) => `${entry.id} ${entry.command}`).join(', ');
  const opened = await said();
  const saving = download(page, dir, async () => {
    await page.mouse.click(arrow.x, arrow.y);
    await command(page, 'export parquet');
  }).catch(() => null);
  const asked = await until('both entries', said, (s) => /export parquet$/.test(s)).catch(said);
  const waits = (await tasks(page)).some((task) => task.kind === 'export' && !task.running);
  const want = new RegExp(`^${opened.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}, \\d+ sort ${arrow.name} \\w+, \\d+ export parquet$`);
  check("an arrow's sort, then an export: the sort's entry first, from its press", want.test(asked) && waits, `${asked}${waits ? '' : '; the export already running'}`);
  const seen = new Set([asked]);
  const watching = setInterval(() => void said().then((s) => seen.add(s)).catch(() => {}), 100);
  const file = await saving;
  await noTasks(page);
  clearInterval(watching);
  const end = await log(page);
  check('both stay where they were asked as each ends', !!file && seen.size === 1 && /^4,702,569 rows/.test(end.at(-2)?.reply ?? '') && /^Sent /.test(end.at(-1)?.reply ?? ''), `${[...seen].join(' → ')}; "${end.at(-2)?.reply}", "${end.at(-1)?.reply}"`);
}

async function long(ctx: Ctx): Promise<void> {
  const { page, check, dir } = ctx;
  await open(page, X3);
  await ensureLog(page);
  const lines = await shareLines(page);
  await shareClose(page);
  check("past a spreadsheet's rows", /More rows than a spreadsheet opens/.test(lines.csv), lines.csv);

  // A second view, exported, the questions asked and kept.
  if (!(await page.$('section[aria-label=Views]'))) await page.click('header [data-action=columns]');
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
  const second = await until('a second view', () => views(page), (v) => v.length === 2).then((v) => v.find((view) => !view.fixed)!);
  // wait: to convert (the second view shown and drawn)
  await page.waitForTimeout(800);
  await command(page, 'export csv');
  const task = await writing(page, 20_000_000);
  await page.click('header [data-tasks]');
  const line = await page.textContent(`#tasks [data-task="${task.id}"]`);
  const bar = await page.$(`#tasks [data-task="${task.id}"] .bg-accent`);
  check('its bar, in bytes', !!bar && /[\d.]+ of about [\d.]+ MB/.test(line ?? ''), (line ?? '').trim());
  await page.keyboard.press('Escape');
  check('leaving raises the prompt while it writes', await prompts(page), 'beforeunload prevented');
  const grows = async (what: string) => {
    const at = (await exportTasks(page)).find((t) => t.running)?.progress?.done ?? 0;
    const later = await until(`${what}: the write going on`, () => exportTasks(page), (t) => (t.find((x) => x.running)?.progress?.done ?? 0) > at, 10_000).catch(() => []);
    return later.length > 0;
  };
  // A view switched mid-write.
  await page.click(`#views li[data-view] button >> nth=0`);
  await until('All rows shown', () => views(page), (v) => v.find((x) => x.current)!.fixed === true);
  check('a view switched mid-write, the write going on', await grows('after the switch'), '');
  // The row menu.
  await page.click(`#views li[data-view="${second.id}"] [data-view-menu]`);
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: /^Close/ }).first().click();
  const rowAsk = await page.textContent('[data-row-menu] [data-export-ask]').catch(() => null);
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Keep writing' }).click();
  check("the row menu's Close asks first; Keep", rowAsk === 'An export is being written. Stop it?' && (await views(page)).length === 2 && (await grows('kept')), `${rowAsk}`);
  // The list's Close all.
  await page.click('[data-views-menu]');
  await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
  const allAsk = await page.textContent('[data-views-list-menu] [data-close-all-ask]').catch(() => null);
  await page.locator('[data-views-list-menu] [role=menuitem]', { hasText: /^Keep/ }).click();
  check("the list's Close all says it stops it; Keep", /closing stops it/.test(allAsk ?? '') && (await views(page)).length === 2, `${allAsk}`);
  // The Engine tab: Close and Close all.
  await page.click('section[aria-label=Views] [data-memory]');
  await page.waitForSelector(`#engine [data-engine-view="${second.id}"]`, { timeout: STEP });
  await page.click(`#engine [data-engine-view="${second.id}"] button[aria-label^="Close "]`);
  const engineAsk = await page.getAttribute(`#engine [data-engine-view="${second.id}"] [data-export-ask]`, 'aria-label').catch(() => null);
  await page.click(`#engine [data-engine-view="${second.id}"] [data-export-ask] button:has-text("Keep")`);
  await page.click('#engine [data-close-all]');
  const engineAll = await page.getAttribute('#engine [data-close-all-ask]', 'aria-label').catch(() => null);
  await page.click('#engine [data-close-all-ask] button:has-text("Keep")');
  check("the Engine tab's Close and Close all ask first; Keep", engineAsk === 'An export is being written. Stop it?' && /closing stops it/.test(engineAll ?? '') && (await views(page)).length === 2, `${engineAsk}; ${engineAll}`);
  await ensureLog(page);
  // The bar's rows.
  for (const action of ['pick', 'sample'] as const) {
    await openBar(page);
    const chooser = page.waitForEvent('filechooser', { timeout: 1500 }).then(() => true, () => false);
    await page.click(`#command-bar [data-action=${action}]`);
    const asked = await page.textContent(`#command-bar [data-action=${action}][data-export-ask]`).catch(() => null);
    const opened = await chooser;
    await page.keyboard.press('Escape');
    check(`the bar's ${action === 'pick' ? '"Choose a file"' : 'sample'} asks first`, /Stop it\?/.test(asked ?? '') && !opened && (await grows('kept')), `${asked}`);
  }
  // `undo` of the view's opening, and a drop: the notice, dismissed.
  await page.click(`#views li[data-view="${second.id}"] button >> nth=0`);
  await until('the second view shown', () => views(page), (v) => v.find((x) => x.current)!.id === second.id);
  await command(page, 'undo');
  const undoAsk = await until('the notice', () => page.textContent('[data-notice-text]').catch(() => ''), (t) => !!t).catch(() => '');
  await page.click('[data-notice] button[aria-label=Dismiss]');
  check('`undo` of its opening asks in the notice; dismissed, it goes on', undoAsk === 'An export is being written. Stop it?' && (await views(page)).length === 2 && (await grows('dismissed')), `${undoAsk}`);
  const small = join(dir, 'drop.csv');
  writeFileSync(small, 'a\n1\n');
  const shown = await shownCount(page);
  await dropFile(page, small);
  const dropAsk = await until('the notice', () => page.textContent('[data-notice-text]').catch(() => ''), (t) => t === 'An export is being written. Stop it?').catch(() => '');
  await page.click('[data-notice] button[aria-label=Dismiss]');
  // wait: fixed, the held drop may not show in this span
  await page.waitForTimeout(800);
  check('a drop held and asked; dismissed, it goes on', dropAsk === 'An export is being written. Stop it?' && (await shownCount(page)) === shown && (await grows('dismissed')), `${dropAsk}`);
  // Stop it and close.
  const count = (await exportEntries(page)).length;
  await page.click(`#views li[data-view="${second.id}"] [data-view-menu]`);
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: /^Close/ }).first().click();
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Stop it and close' }).click();
  const stoppedClose = await ended(page, count, TIMEOUT);
  check('"Stop it and close": closed, stopped', stoppedClose.reply === 'Stopped. Nothing was saved.' && (await views(page)).length === 1, stoppedClose.reply);
  await noTasks(page, TIMEOUT);
  await nothingHeld(page, check, 'after "Stop it and close"');
  check('the prompt off after it', !(await prompts(page)), '');

  // Stop mid-write; a second waiting on the first. Pressed once the CSV's
  // estimate is read, so the first has its bar (`writing` reads it): without
  // one it says only its bytes so far, and the wait matched the second.
  await until("the CSV's estimate", () => shareLines(page), (l) => /about [\d.]+ MB/.test(l.csv), LONG);
  await shareClose(page);
  await command(page, 'export csv');
  await command(page, 'export parquet');
  const first = await writing(page, 5_000_000);
  const [, waiting] = await until('the second waiting', () => exportTasks(page), (t) => t.length === 2);
  const waitEntry = (await exportEntries(page)).at(-1);
  check('a second export waits on the first', !waiting!.running && /^Waiting its turn to write /.test(waitEntry?.reply ?? ''), `${waiting!.waiting}; "${waitEntry?.reply}"`);
  const n = (await exportEntries(page)).length;
  await closeLog(page);
  const priorNotice = await noticeNow(page);
  await stopTask(page, first.id);
  await stopTask(page, waiting!.id).catch(async () => stopTask(page, (await writing(page)).id));
  await noTasks(page, TIMEOUT);
  // Read once both entries say they stopped: the notice is published in
  // the same frame as their replies.
  await ensureLog(page);
  const a = await ended(page, n - 1, TIMEOUT);
  const b = await ended(page, n, TIMEOUT);
  const stopNotice = await noticeNow(page);
  const unchanged = stopNotice?.text === priorNotice?.text && stopNotice?.tone === priorNotice?.tone;
  check('a Stop says nothing in the notice, the log closed', unchanged && !EXPORT_NOTICE.test(stopNotice?.text ?? ''), `before "${priorNotice?.text ?? 'none'}", after "${stopNotice?.text ?? 'none'}"`);
  check('Stop mid-write: nothing saved', a.reply === 'Stopped. Nothing was saved.' && b.reply === 'Stopped. Nothing was saved.', `"${a.reply}"; "${b.reply}"`);
  await noTasks(page, TIMEOUT);
  await page.keyboard.press('Escape');
  await nothingHeld(page, check, 'after two Stops');

  // A JSONL file stopped part way, its values counted by then.
  await ensureLog(page);
  const nth = (await exportEntries(page)).length + 1;
  await command(page, 'export jsonl');
  const lineTask = await writing(page, 5_000_000);
  await stopTask(page, lineTask.id);
  const lineEnd = await ended(page, nth, TIMEOUT);
  check('a JSONL file stopped mid-write: nothing saved', lineEnd.reply === 'Stopped. Nothing was saved.' && lineEnd.wrote.length === 0, `at ${lineTask.progress!.done.toLocaleString('en-US')} bytes: "${lineEnd.reply}"`);
  await noTasks(page, TIMEOUT);
  await page.keyboard.press('Escape');
  await nothingHeld(page, check, 'after its Stop');

  // An export waiting on a sort's copy.
  await openBar(page);
  await page.keyboard.type('sort H asc');
  await page.keyboard.press('Enter');
  // wait: to convert (the sort listed in the tasks)
  await page.waitForTimeout(100);
  const sortedFile = download(page, dir, () => command(page, 'export parquet'));
  const queue = await until('the sort and the export', () => tasks(page), (t) => t.some((x) => x.kind === 'sort' && x.running) && t.some((x) => x.kind === 'export' && !x.running), TIMEOUT).catch(() => tasks(page));
  check('an export waits on its view\'s sort', queue.some((x) => x.kind === 'sort' && x.running) && queue.some((x) => x.kind === 'export' && !x.running), queue.map((x) => `${x.kind}${x.running ? ' running' : ' waiting'}`).join(', '));
  const sorted = await sortedFile.catch(() => null);
  if (sorted) {
    // Ascending, its NULLs last: no value after a larger one or a NULL.
    const out = Number(
      await one(`SELECT count(*) FROM (SELECT file_row_number AS n, H, lag(H) OVER (ORDER BY file_row_number) AS before FROM read_parquet(${lit(sorted.path)}, file_row_number = true)) WHERE n > 0 AND (before > H OR (before IS NULL AND H IS NOT NULL))`),
    );
    const total = Number(await one(`SELECT count(*) FROM read_parquet(${lit(sorted.path)})`));
    check("its file in the sort's order", out === 0 && total === 4702569, `${total.toLocaleString('en-US')} rows, ${out} out of H's order`);
  } else check("its file in the sort's order", false, 'nothing saved');
  await noTasks(page);
  await nothingHeld(page, check, 'after the sorted export', 1);

  // DuckDB stopped mid-write; an export asked while it restarts. In a page
  // loaded again first: WebKit's page crashed now and then as DuckDB's
  // wasm was made again in its new worker with the sorted export's ~2 GB
  // still held (a fault in JavaScriptCore; `PLAN.md`'s Bugs).
  await page.reload();
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await open(page, X3);
  await ensureLog(page);
  const before = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  await writing(page, 5_000_000);
  await closeLog(page);
  await page.evaluate(() => (globalThis as unknown as G).__tychoStopEngine!());
  const restarting = await command(page, 'export csv');
  // With the log closed, the failure stays in the notice through the
  // recovery's, which says it after its own words.
  const downNotice = await until('the recovery\'s notice with the failure', () => noticeNow(page), (n) => /started again\. Couldn't write [^":]+\.csv: DuckDB stopped\. Nothing was saved\.$/.test(n?.text ?? ''), LONG).catch(() => noticeNow(page));
  check('DuckDB stopped mid-write: the failure in the notice, through the recovery', /started again\. Couldn't write [^":]+\.csv: DuckDB stopped\. Nothing was saved\.$/.test(downNotice?.text ?? ''), `${downNotice?.tone}: "${downNotice?.text}"`);
  await ensureLog(page);
  const down = await ended(page, before, TIMEOUT);
  check('DuckDB stopped mid-write: the export fails', /^Couldn't write [^:]+\.csv": DuckDB stopped\. Nothing was saved\.$/.test(down.reply), down.reply);
  check('an export asked while DuckDB restarts refused', /DuckDB is starting again/.test(restarting), restarting.trim().slice(0, 120));
  // Back once Share's items take a press again.
  await until('DuckDB back', async () => {
    await shareClose(page);
    await shareOpen(page);
    return page.getAttribute('#share [data-share=csv]', 'aria-disabled');
  }, (disabled) => disabled === null, LONG);
  await shareClose(page);
  await noTasks(page);
  await nothingHeld(page, check, 'after DuckDB stopped');
  check('the prompt off after it', !(await prompts(page)), '');

  // A view under a haze; a failed grouping.
  await command(page, 'clear');
  await command(page, 'group full_name count');
  // wait: to convert (the grouping listed in the tasks)
  await page.waitForTimeout(300);
  const hazed = await command(page, 'export csv');
  const making = (await tasks(page)).find((t) => t.kind === 'group');
  check('a view whose rows are being made refused', !!making && /being read|being made|still/i.test(hazed) && (await exportTasks(page)).length === 0, `${hazed.trim().slice(0, 120)}${making ? '' : ' (the grouping had ended)'}`);
  if (making) await stopTask(page, making.id);
  await page.keyboard.press('Escape');
  await noTasks(page, TIMEOUT);
  if ((await views(page)).length > 1) await command(page, 'undo');
  await page.evaluate(() => {
    const at = new URL(location.href);
    at.searchParams.set('peak_line_mib', '1');
    history.replaceState(null, '', at);
  });
  await command(page, 'group class count');
  const failedView = await until('the grouping refused', () => views(page), (v) => v.some((x) => !!x.error), TIMEOUT).catch(() => views(page));
  const failedSaid = await command(page, 'export csv');
  check('a failed grouping has nothing to save', failedView.some((x) => !!x.error) && (await exportTasks(page)).length === 0 && /Nothing ran|can't|no rows|couldn't/i.test(failedSaid), `${failedSaid.trim().slice(0, 120)}; ${failedView.find((x) => x.error)?.error?.slice(0, 60)}`);
  await page.evaluate(() => {
    const at = new URL(location.href);
    at.searchParams.delete('peak_line_mib');
    history.replaceState(null, '', at);
  });
  await nothingHeld(page, check, 'at the end');
}

async function nostore(ctx: Ctx): Promise<void> {
  const { page, check } = ctx;
  // Its estimate failed: pressed with none known, it measures first.
  await failEstimates(page, () => openSample(page));
  await ensureLog(page);
  const name = await g(page, (x) => x.__tychoView!.source.name);
  const seen: boolean[] = [];
  const watching = setInterval(() => void exportTasks(page).then((t) => t.forEach((task) => seen.push(task.progress !== null))).catch(() => {}), 50);
  const taskLines = watch(page);
  const memory = await saved(ctx, 'no storage: built in memory', 'csv', () => command(page, 'export csv'), { [name]: GCAT }, 'total');
  clearInterval(watching);
  taskLines.stop();
  check('no bar for a file built in memory', seen.every((bar) => !bar), `${seen.length} readings, ${seen.filter(Boolean).length} with a bar`);
  check('before its estimate, it measures first (Export 11)', taskLines.lines.includes('Measuring its size first: a file built in memory is kept under 100 MB'), JSON.stringify(taskLines.lines));
  if (memory) check('its entry, with nothing to save again', !memory.entry.saveAgain, memory.entry.reply);
  // The download refused as its bytes are handed over: failed, nothing
  // left, no prompt.
  await set(page, { __xBlobThrow: true });
  ctx.allow(/The check refused the download/);
  let count = (await exportEntries(page)).length + 1;
  await command(page, 'export parquet');
  const threw = await ended(page, count, TIMEOUT);
  check('its download throwing fails the export', /^Couldn't write "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.parquet": .+ Nothing was saved\.$/.test(threw.reply) && (await noTasks(page, STEP).then(() => true, () => false)) && !(await prompts(page)), threw.reply);
  await set(page, { __xBlobThrow: false });
  // JSONL: built in memory as CSV is, its values counted.
  count = (await exportEntries(page)).length + 1;
  const built = await download(page, ctx.dir, () => command(page, 'export jsonl')).catch(() => null);
  const counted = await ended(page, count, TIMEOUT);
  check('as JSONL: built, and its values written as text counted', !!built && statSync(built.path).size > 1e6 && /^Sent "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.jsonl"/.test(counted.reply) && counted.wrote.length === 1, `"${counted.reply}"; ${JSON.stringify(counted.wrote)}`);
  // XLSX: built by its writer, held there, and handed to the download.
  const book = await saved(ctx, 'as XLSX, no storage', 'xlsx', () => command(page, 'export xlsx'), { [name]: GCAT }, 'total');
  if (book) check('nothing to save again', !book.entry.saveAgain, book.entry.reply);
  // ×3 with no estimate known: measured at its turn, refused past the cap.
  await failEstimates(page, () => open(page, X3));
  count = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  const over = await ended(page, count, LONG);
  check('measured at its turn, refused past the cap', /^Couldn't write [^:]+\.csv": a private window keeps no files, and a file built in memory is kept under 100 MB: this one is about [\d.]+ MB\. Nothing was saved\.$/.test(over.reply), over.reply);
  // A failed estimate is read again once what it'd write changes.
  await command(page, 'hide H');
  await command(page, 'show H');
  const lines = await shareLines(page);
  check('over 100 MB: the item says so', /over the 100 MB a private window can save/.test(lines.csv), lines.csv);
  await page.click('#share [data-share=csv]');
  const refusal = await page.textContent('#share [data-export-refusal]').catch(() => '');
  check('its panel', /^Too large to save from a private window/.test(refusal ?? ''), (refusal ?? '').slice(0, 120));
  await shareClose(page);
  check('over 100 MB: the JSONL item says so', /over the 100 MB a private window can save/.test(lines.jsonl), lines.jsonl);
  for (const format of ['csv', 'jsonl']) {
    const said = await command(page, `export ${format}`);
    check(`\`export ${format}\` refused for the cap`, /Can't export: A private window keeps no files/.test(said), said.trim().slice(0, 140));
  }
  check('no storage held', (await held(page)).duckdb === 0, '');
}

/** A view saved as a workbook. */
async function books(ctx: Ctx): Promise<void> {
  const { page, context, check, dir } = ctx;
  await openSample(page);
  await ensureLog(page);
  const name = await g(page, (x) => x.__tychoView!.source.name);
  const files = { [name]: GCAT };

  // 1. Its module not coming: said, nothing made, and asked again at the next.
  ctx.allow(/Failed to load resource|tycho_xlsx|NetworkError|due to access control|Load failed|Failed to fetch/);
  await context.route('**/tycho_xlsx_bg-*.wasm', (route) => route.abort());
  let count = (await exportEntries(page)).length + 1;
  await command(page, 'export xlsx');
  const unfetched = await ended(page, count, TIMEOUT);
  check("its writer not coming fails it in words", /^Couldn't write "gcat-all-rows-[\d-]+\.xlsx": XLSX support couldn't be loaded, and it needs the network the first time it's used\. Nothing was saved\.$/.test(unfetched.reply), unfetched.reply);
  await nothingHeld(page, check, 'after it');
  await context.unroute('**/tycho_xlsx_bg-*.wasm');

  // 2. From Share: loaded (the module held until its line is read), measured,
  // written, each step said.
  const steps = watch(page);
  const loading = () => steps.lines.some((line) => /^Loading XLSX support/.test(line));
  await context.route('**/tycho_xlsx_bg-*.wasm', async (route) => {
    await until('the line of its loading', async () => loading(), (said) => said, STEP).catch(() => {});
    await route.continue();
  });
  const first = await saved(ctx, 'XLSX from Share', 'xlsx', async () => {
    await shareOpen(page);
    await page.click('#share [data-share=xlsx]');
  }, files, 'total');
  steps.stop();
  await context.unroute('**/tycho_xlsx_bg-*.wasm');
  check('Tasks says XLSX support is loading while it is', loading(), steps.lines.join(' | ').slice(0, 300));
  if (first) {
    const infinite = Number(await one(`SELECT count(*) FROM read_parquet(${lit(GCAT)}) WHERE isinf(apogee_km)`));
    check('what its cells couldn\'t hold, a line a column above "Save again"', first.entry.wrote.join() === `"apogee_km": ${infinite} values written as text (inf)` && !!first.entry.saveAgain, JSON.stringify(first.entry.wrote));
    const told = await noticeNow(page);
    check('and in the notice', new RegExp(`^Sent "gcat-all-rows-[\\d-]+\\.xlsx" to your downloads · [\\d.]+ MB\\. "apogee_km": ${infinite} values written as text \\(inf\\)\\.$`).test(told?.text ?? '') && told?.tone === 'plain', `${told?.tone}: "${told?.text}"`);
    check('it was measured before it was written', steps.replies.some((reply) => /^Measuring /.test(reply)) || steps.lines.some((line) => /^Measuring /.test(line)), steps.replies.join(' | ').slice(0, 300));
    // Its module in, the menu sizes the next from its first rows.
    await shareOpen(page);
    const sized = await until('its size in the menu', () => shareLine(page, 'xlsx'), (line) => /about/.test(line)).catch(() => shareLine(page, 'xlsx'));
    await shareClose(page);
    const about = Number(/about ([\d.]+) MB/.exec(sized)?.[1]) * 1e6;
    const size = statSync(first.path).size;
    check('its size said before the press, near the file', /^71,431 rows · about [\d.]+ MB · A plain new workbook: values on one sheet$/.test(sized) && about > size * 0.7 && about < size * 1.5, `"${sized}" for ${(size / 1e6).toFixed(1)} MB`);
    await nothingHeld(page, check, 'a kept copy', 1);
  }

  // A size given up as its writer opens leaves no worker running: each
  // column hidden or shown is another view to size, sent as the last one's
  // worker starts.
  const idle = page.workers().length;
  let started = 0;
  for (let round = 0; round < 8; round += 1) {
    const worker = page.waitForEvent('worker', { timeout: STEP }).then(() => (started += 1), () => 0);
    await page.evaluate((line) => void (globalThis as unknown as { __tychoCommand: (text: string) => number }).__tychoCommand(line), round % 2 ? 'show jcat' : 'hide jcat');
    await worker;
  }
  await shareOpen(page);
  await until('the last view sized', () => shareLine(page, 'xlsx'), (line) => /about/.test(line)).catch(() => {});
  await shareClose(page);
  const left = await until('the sizing workers gone', async () => page.workers().length, (n) => n <= idle, STEP).catch(() => page.workers().length);
  check('sizes given up leave no worker running', left <= idle && started === 8, `${idle} workers before, ${started} started, ${left} after`);

  // 3. Typed, its preview first; pasted alone.
  let preview = '';
  await saved(ctx, '`export xlsx` typed', 'xlsx', async () => {
    await openBar(page);
    await page.keyboard.type('export xlsx');
    preview = await until('the preview', () => barText(page), (text) => /Saves gcat-all-rows-\[date and time\]\.xlsx/.test(text)).catch(() => barText(page));
    await page.keyboard.press('Enter');
  }, files, 'total');
  check("the bar's preview", /Saves gcat-all-rows-\[date and time\]\.xlsx · 71,431 rows · about [\d.]+ MB/.test(preview), preview.trim().slice(0, 140));
  await command(page, 'filter inclination_deg >= 90');
  await command(page, 'sort launch_date desc');
  await command(page, 'hide jcat, cospar');
  await noTasks(page);
  await saved(ctx, '`{"export": "xlsx"}` pasted, filtered, sorted, two columns hidden', 'xlsx', () => paste(page, '{"export": "xlsx"}'), files, 'launch_date');

  // 4. A grouping, a period's dates, and a pivot.
  for (const [line, what] of [
    ['group orbit sum(mass_kg)', 'a grouped view'],
    ['group launch_date by year count', 'a period key'],
    ['group country across orbit_class', 'a pivot'],
  ] as const) {
    await command(page, 'clear all');
    await command(page, line);
    await noTasks(page);
    await saved(ctx, `${what} as XLSX`, 'xlsx', () => command(page, 'export xlsx'), files, 'none');
    await command(page, 'undo');
    await until('back to All rows', () => views(page), (v) => v.length === 1);
  }

  // 5. Odd values, and no rows.
  const oddFile = join(dir, 'odd-cells.parquet');
  await native.run(`COPY (SELECT * FROM (VALUES
      (1, NULL, 1.5::DECIMAL(10,2), 9007199254740993, '2024-03-05 12:34:56.789'::TIMESTAMP, '1776-07-04'::DATE, 'nan'::DOUBLE, ['x', NULL]),
      (2, '', -2::DECIMAL(10,2), 42, '2024-03-05 00:00:00.000001'::TIMESTAMP, '2024-03-05'::DATE, 0.1::DOUBLE, []),
      (3, '=1+1', NULL, -7, NULL, 'infinity'::DATE, '-inf'::DOUBLE, NULL),
      (4, '  two' || chr(10) || 'lines & <b> _x0041_ 👍  ', 0.1::DECIMAL(10,2), 100000000000000000, '1899-01-01 06:00:00'::TIMESTAMP, '9999-12-31'::DATE, 1e300::DOUBLE, ['a, b']),
      (5, repeat('👍', 20000), NULL, NULL, NULL, NULL, NULL, NULL)
    ) AS t(id, note, amount, tracking_id, seen, founded, ratio, tags)) TO ${lit(oddFile)} (FORMAT parquet)`);
  await open(page, oddFile);
  await ensureLog(page);
  const oddName = await g(page, (x) => x.__tychoView!.source.name);
  const oddSaved = await saved(ctx, 'odd values as XLSX', 'xlsx', () => command(page, 'export xlsx'), { [oddName]: oddFile }, 'total');
  if (oddSaved) {
    const wrote = [
      '"note": 1 text cut to 32,767 characters, the most a cell holds; 1 empty text left as nothing, which a cell can\'t tell apart',
      '"tracking_id": 1 number of more than 15 digits written as text',
      '"seen": 1 date before March 1900 written as text; 1 time finer than the millisecond a sheet shows',
      '"founded": 1 date before March 1900 written as text; 1 date past 9999 or infinite written as text',
      '"ratio": 2 values written as text (nan, -inf)',
    ];
    check('a line a column, the cut text first (Excel 15)', oddSaved.entry.wrote.join('\n') === wrote.join('\n'), JSON.stringify(oddSaved.entry.wrote));
    const told = await noticeNow(page);
    check('the notice says the loss, and where the rest is', (told?.text ?? '').endsWith('. 1 text in "note" was cut to the 32,767 characters a cell holds, and 4 columns have values written as text: the log has them.'), told?.text ?? 'none');
  }
  await command(page, 'filter id > 100');
  await noTasks(page);
  await saved(ctx, 'a view with no rows as XLSX', 'xlsx', () => command(page, 'export xlsx'), { [oddName]: oddFile }, 'total');

  // 6. More rows than a sheet holds: said in Share, its panel, and the bar;
  // filtered to fit, saved; and one stopped as it's written.
  await open(page, X3);
  await ensureLog(page);
  const many = await shareLines(page);
  check('more rows than a sheet holds: said before the press (Excel 14)', many.xlsx === '4,702,569 rows, more than the 1,048,575 a sheet holds. See the ways around it.', many.xlsx);
  await page.click('#share [data-share=xlsx]');
  const panel = (await page.textContent('#share [data-export-refusal]').catch(() => '')) ?? '';
  check('its panel offers the smallest format that fits', /^Too many rows for a sheet/.test(panel) && /Filter the view, or switch to Parquet \(about [\d.]+ MB\)\./.test(panel), panel);
  await shareClose(page);
  const refused = await command(page, 'export xlsx');
  check('`export xlsx` refused in the bar', refused.includes("Can't export: 4,702,569 rows, more than the 1,048,575 a sheet holds."), refused.trim().slice(0, 140));
  await command(page, 'filter H < 16');
  await noTasks(page, LONG);
  count = (await exportEntries(page)).length + 1;
  await command(page, 'export xlsx');
  const task = await until('its rows being written', () => exportTasks(page), (tasks) => tasks.some((task) => (task.progress?.done ?? 0) > 0), TIMEOUT).catch(() => []);
  check('its bytes in its bar as they are written', task.length === 1, task[0]?.reads ?? 'no bar');
  if (task[0]) await stopTask(page, task[0].id);
  const stopped = await ended(page, count, TIMEOUT);
  check('stopped as it is written', stopped.reply === 'Stopped. Nothing was saved.', stopped.reply);
  await noTasks(page, TIMEOUT);
  await nothingHeld(page, check, 'after the Stop');
}

/** The worker a workbook is written in, once there is one; `SheetWriter` is
 *  the module's, which the reader's worker has too, and reads nothing here. */
async function bookWriter(page: Page, before: Worker[]): Promise<Worker> {
  return until('what writes the workbook', async () => page.workers().find((worker) => !before.includes(worker)), (worker) => !!worker, STEP).then((worker) => worker!);
}

/** Every way an XLSX export ends but by being saved. */
async function bookends(ctx: Ctx): Promise<void> {
  const { page, context, check, browser } = ctx;
  await open(page, X3);
  await ensureLog(page);
  const name = await g(page, (x) => x.__tychoView!.source.name);
  const opened = await secondView(page);
  await command(page, 'filter H < 16');
  await noTasks(page, LONG);
  const idle = page.workers();
  const settled = async (what: string) => {
    await noTasks(page, TIMEOUT);
    await nothingHeld(page, check, what);
    const workers = await until('its worker gone', async () => page.workers().length, (n) => n <= idle.length, STEP).catch(() => page.workers().length);
    check(`${what}: no worker of its own left`, workers <= idle.length, `${idle.length} before, ${workers} after`);
    check(`${what}: the prompt off`, !(await prompts(page)), '');
  };
  const writes = (task: Task) => (task.progress?.done ?? 0) > 0;
  /** An export asked, `step` taken once its task `is` there, and how it ended. */
  const ends = async (at: string, is: (task: Task) => boolean, step: (task: Task) => Promise<unknown>) => {
    const count = (await exportEntries(page)).length + 1;
    await command(page, 'export xlsx');
    const task = await until(at, async () => (await exportTasks(page))[0], (task) => !!task && is(task), TIMEOUT);
    await step(task!);
    return (await ended(page, count, TIMEOUT)).reply;
  };
  const streams = () => g(page, (x) => ({ ...x.__xStreams! }));

  // Stopped as its module is fetched: the module lands later, and starts nothing.
  let go = () => {};
  const gate = new Promise<void>((resolve) => (go = resolve));
  await context.route('**/tycho_xlsx_bg-*.wasm', async (route) => {
    await gate;
    await route.continue();
  });
  let reply = await ends('its module being fetched', (task) => /^Loading XLSX support/.test(task.reads), (task) => stopTask(page, task.id).finally(go));
  check('stopped as its module is fetched', reply === 'Stopped. Nothing was saved.', reply);
  await context.unroute('**/tycho_xlsx_bg-*.wasm');
  await settled('stopped as its module is fetched');
  check('no row was read for it', (await streams()).files === 0, JSON.stringify(await streams()));

  // Stopped as its size is measured, on a view not sized yet.
  await set(page, { __xSizing: true });
  await page.evaluate(() => void (globalThis as unknown as { __tychoCommand: (text: string) => number }).__tychoCommand('hide albedo'));
  const files = (await streams()).files;
  reply = await ends('its size being measured', (task) => /^Measuring /.test(task.reads), async (task) => {
    await stopTask(page, task.id);
    await set(page, { __xSizing: false });
  }).catch(async (error: Error) => {
    await set(page, { __xSizing: false });
    return error.message;
  });
  check('stopped as its size is measured', reply === 'Stopped. Nothing was saved.', reply);
  check('no row was sent to a file after it', (await streams()).files === files, JSON.stringify(await streams()));
  await settled('stopped as its size is measured');

  // What writes it failing, and ended with nothing said.
  const before = page.workers();
  reply = await ends('its rows being written', writes, async () => {
    const writer = await bookWriter(page, before);
    // wait: fixed, thrown once the evaluation has answered
    await writer.evaluate(() => void setTimeout(() => { throw new Error('the check ended it'); }, 0)).catch(() => {});
  });
  check('what writes it failing fails it in words', /^Couldn't write "[^"]+\.xlsx": what writes an XLSX file stopped\. Nothing was saved\.$/.test(reply), reply);
  await settled('what writes it failed');
  reply = await ends('its rows being written', writes, async (task) => {
    const writer = await bookWriter(page, before);
    await writer.evaluate(() => self.close()).catch(() => {});
    await stopTask(page, task.id);
  });
  check('what writes it gone with nothing said: its Stop ends it', reply === 'Stopped. Nothing was saved.', reply);
  await settled('what writes it gone');

  // Its view closed.
  reply = await ends('its rows being written', writes, async () => {
    await page.click(`#views li[data-view="${opened}"] [data-view-menu]`);
    await page.locator('[data-row-menu] [role=menuitem]', { hasText: /^Close/ }).first().click();
    await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Stop it and close' }).click();
  });
  check('"Stop it and close": closed, stopped', reply === 'Stopped. Nothing was saved.' && (await views(page)).length === 1, reply);
  await settled('its view closed');

  // DuckDB stopped under it, which makes a new worker of its own.
  await command(page, 'filter H < 16');
  await noTasks(page, LONG);
  reply = await ends('its rows being written', writes, () => page.evaluate(() => (globalThis as unknown as G).__tychoStopEngine!()));
  check('DuckDB stopped under it', /^Couldn't write "[^"]+\.xlsx": DuckDB stopped\. Nothing was saved\.$/.test(reply), reply);
  await duckdbBack(page);
  await settled('DuckDB stopped under it');
  await saved(ctx, `${browser}'s next, after all of them,`, 'xlsx', () => command(page, 'export xlsx'), { [name]: X3 }, 'total');
}

async function phone(ctx: Ctx): Promise<void> {
  const { page, check } = ctx;
  await page.setViewportSize({ width: 390, height: 760 });
  await openSample(page);
  const name = await g(page, (x) => x.__tychoView!.source.name);
  const icon = await page.getAttribute('[data-share-open]', 'aria-label');
  await page.click('[data-share-open]');
  await page.waitForSelector('#share [data-share=csv]', { timeout: STEP });
  const title = await page.textContent('#share h2, #share [id*=title]').catch(() => '');
  check("at a phone, Share is the top bar's icon, its menu a sheet", icon === 'Share this view' && /Share this view/.test(title ?? (await page.textContent('#share')) ?? ''), `${icon}; ${title}`);
  await page.keyboard.press('Escape');
  await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
  const sql = await copySql(page);
  const file = await download(page, ctx.dir, async () => {
    await page.click('[data-share-open]');
    await page.click('#share [data-share=parquet]');
  });
  const compared = await compare(file.path, 'parquet', sql, { [name]: GCAT }, 'total');
  check(`saved from the sheet: ${file.name}`, compared.ok, compared.detail);
}

/** Sets the stand-ins' switches (`stubs`). */
const set = (page: Page, values: Partial<G>) => page.evaluate((values) => Object.assign(globalThis, values), values as Record<string, unknown>);
/** Every reply an export's entries and the export tasks' lines take, from
 *  now until `stop()`, read every 10 ms: a small file's measuring can end
 *  within 50. */
function watch(page: Page): { replies: string[]; lines: string[]; stop: () => void } {
  const replies: string[] = [];
  const lines: string[] = [];
  const timer = setInterval(() => {
    void exportEntries(page)
      .then((entries) => entries.forEach((entry) => replies.includes(entry.reply) || replies.push(entry.reply)))
      .catch(() => {});
    void exportTasks(page)
      .then((tasks) => tasks.forEach((task) => lines.includes(task.reads) || lines.push(task.reads)))
      .catch(() => {});
  }, 10);
  return { replies, lines, stop: () => clearInterval(timer) };
}
/** The menu's estimates fail for what `step` changes, then the reads
 *  after them are let through: the export's own read at its turn. */
async function failEstimates(page: Page, step: () => Promise<unknown>): Promise<void> {
  await set(page, { __xEstimate: 'fail', __xEstimateFails: 100, __xEstimateSeen: 0 });
  await step();
  await until('the estimates failed', () => g(page, (x) => x.__xEstimateSeen!), (n) => n > 0, TIMEOUT);
  // wait: to convert (the step's estimates all answered)
  await page.waitForTimeout(500);
  await set(page, { __xEstimate: null, __xEstimateFails: 0 });
}
/** This tab's locks held on the storage's export files. */
const locksHeld = (page: Page) =>
  page.evaluate(async () => ((await navigator.locks.query()).held ?? []).map((lock) => lock.name ?? '').filter((name) => name.startsWith('tycho-export/')));
/** A press on a DOM control in the page's own task, with no pointer: the
 *  command bar stays open, so the answer it shows can be read. */
const pressInPage = (page: Page, selector: string) => page.$eval(selector, (el) => (el as HTMLElement).click());
/** Types `line` in the bar and presses Enter, the bar left open. */
async function typeKept(page: Page, line: string): Promise<void> {
  await openBar(page);
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
}
/** Until the bar shows `pattern`; its text. */
const barSays = (page: Page, what: string, pattern: RegExp, timeout = STEP) => until(what, () => barText(page), (text) => pattern.test(text), timeout).catch(() => barText(page));
/** A second view of the file, shown: its id. */
async function secondView(page: Page): Promise<number> {
  if (!(await page.$('section[aria-label=Views]'))) await page.click('header [data-action=columns]');
  const before = (await views(page)).length;
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
  const listed = await until('a new view', () => views(page), (v) => v.length === before + 1);
  // wait: to convert (the new view shown and drawn)
  await page.waitForTimeout(800);
  return listed.find((view) => view.current)!.id;
}
/** Until Share's items take a press again (DuckDB back). */
async function duckdbBack(page: Page): Promise<void> {
  await until(
    'DuckDB back',
    async () => {
      await shareClose(page);
      await shareOpen(page);
      return page.getAttribute('#share [data-share=csv]', 'aria-disabled');
    },
    (disabled) => disabled === null,
    LONG,
  );
  await shareClose(page);
}

// The export's machine through the page, on the sample: a download said
// handed over, a canceled dialog keeping the notice, "Save again" failing,
// a picked file's write failing part way, the measuring step (its size
// read late, or its estimate failed), and a view closed during its dialog.
async function ends(ctx: Ctx): Promise<void> {
  const { page, check, dir } = ctx;
  ctx.allow(/The check refused this read/);
  await openSample(page);
  await shareLines(page);
  await shareClose(page);

  // A download: its entry and notice say it was handed over.
  await closeLog(page).catch(() => {});
  await download(page, dir, () => command(page, 'export csv'));
  let sent = await until('the notice', () => noticeNow(page), (n) => EXPORT_NOTICE.test(n?.text ?? '')).catch(() => noticeNow(page));
  check('a download is said handed over, in the notice', sent?.tone === 'plain' && /^Sent "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv" to your downloads · [\d.]+ MB$/.test(sent.text), `${sent?.tone}: "${sent?.text}"`);

  // The same view twice more, one press after the other: every download has
  // a name of its own, dated on this machine's clock.
  await ensureLog(page);
  const before = (await exportEntries(page)).length;
  const got: string[] = [];
  const hear = (file: { suggestedFilename(): string }) => void got.push(file.suggestedFilename());
  page.on('download', hear);
  await command(page, 'export csv');
  await command(page, 'export csv');
  await ended(page, before + 2, TIMEOUT);
  const names = [sent?.text.match(/"([^"]+)"/)?.[1] ?? '', ...(await until('both downloads', async () => got, (all) => all.length === 2, TIMEOUT).catch(() => got))];
  page.off('download', hear);
  const [, y, mo, d, h, mi, sec] = (names[1]?.match(/-(\d{4})-(\d\d)-(\d\d)-(\d\d)(\d\d)(\d\d)/) ?? []).map(Number);
  const age = Math.abs(Date.now() - new Date(y!, mo! - 1, d, h, mi, sec).getTime());
  check('the same view saved again: three names, dated now', new Set(names).size === 3 && names.every((name) => /^gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(-\d+)?\.csv$/.test(name)) && age < 120_000, `${names.join(', ')}; ${Math.round(age / 1000)} s ago`);
  sent = await noticeNow(page);

  // A canceled dialog: its command answered, nothing logged, the last
  // export's notice kept.
  await ensureLog(page);
  const entries = (await log(page)).length;
  await set(page, { __xPicker: 'cancel' });
  const canceled = await command(page, 'export csv');
  // wait: fixed, nothing may be logged in this span
  await page.waitForTimeout(800);
  const kept = await noticeNow(page);
  check('a canceled dialog keeps the last export\'s notice', /Canceled: nothing was saved\./.test(canceled) && kept?.text === sent?.text && (await log(page)).length === entries, `bar "${canceled.trim().slice(0, 80)}"; notice "${kept?.text}"; ${(await log(page)).length - entries} new entries`);
  await set(page, { __xPicker: 'absent' });

  // "Save again" failing: said in its entry, the copy still kept.
  const keptEntry = (await exportEntries(page)).at(-1)!;
  await set(page, { __xBlobThrow: true });
  await page.click(`#log li[data-entry="${keptEntry.id}"] [data-save-again] button`);
  const again = await until('Save again failing said', () => exportEntries(page), (e) => /Couldn't save it again/.test(e.at(-1)?.reply ?? '')).then((e) => e.at(-1)!).catch(async () => (await exportEntries(page)).at(-1)!);
  check('"Save again" failing is said in its entry, the copy kept', /^Sent "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv" to your downloads · [\d.]+ MB\. Couldn't save it again: .+\.$/.test(again.reply) && !!again.saveAgain, `"${again.reply}"${again.saveAgain ? '' : ', Save again gone'}`);
  await set(page, { __xBlobThrow: false });
  ctx.allow(/The check refused the download/);
  // Pressed again, it works: the entry's own words back.
  await download(page, dir, () => page.click(`#log li[data-entry="${keptEntry.id}"] [data-save-again] button`));
  const worked = await until('its words back', () => exportEntries(page), (e) => /^Sent "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv" to your downloads · [\d.]+ MB$/.test(e.at(-1)?.reply ?? '')).then((e) => e.at(-1)!).catch(async () => (await exportEntries(page)).at(-1)!);
  check('"Save again" working after a failure takes the failure back', /^Sent "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv" to your downloads · [\d.]+ MB$/.test(worked.reply) && worked.replyKind !== 'error', `"${worked.reply}" (${worked.replyKind})`);

  // A picked file's write failing part way: failed, its stored file and
  // lock let go, no prompt on leaving.
  await set(page, { __xPicker: 'file', __xWriteFailAt: 1_000_000 });
  let count = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  const cut = await ended(page, count, TIMEOUT);
  check('a picked file failing mid-copy fails the export', /^Couldn't write "gcat-all-rows\.csv": .+ Nothing was saved\.$/.test(cut.reply), cut.reply);
  await nothingHeld(page, check, 'after a picked file failed');
  const locks = await locksHeld(page);
  check('its lock let go, and no prompt on leaving', locks.length === 0 && !(await prompts(page)), `locks ${locks.join(', ') || 'none'}`);
  await set(page, { __xPicker: 'absent', __xWriteFailAt: null });

  // The measuring step: the menu's estimate failed, so the export measures
  // at its turn on the storage route (Export 11's line and entry), then is
  // written. (An estimate read late lands first: the admission waits
  // behind it in the background lane.)
  await failEstimates(page, () => command(page, 'hide name'));
  count = (await exportEntries(page)).length + 1;
  const seen = watch(page);
  await download(page, dir, () => command(page, 'export csv'));
  const measured = await ended(page, count, TIMEOUT);
  seen.stop();
  check("after a failed estimate, the storage route measures at its turn, its line saying why, and saves", seen.lines.includes("Measuring its size first: it's written only if it fits in this browser's storage") && seen.replies.some((r) => /^Measuring "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv" before it's written$/.test(r)) && /^Sent /.test(measured.reply), `lines ${JSON.stringify(seen.lines)}; replies ${JSON.stringify(seen.replies)}`);
  // Its measuring read failing too (Export 12's words).
  await set(page, { __xEstimate: 'fail', __xEstimateFails: 100 });
  await command(page, 'show name');
  // wait: to convert (__xEstimateSeen rising)
  await page.waitForTimeout(500);
  count = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  const unmeasured = await ended(page, count, TIMEOUT);
  check('a measuring read that fails fails the export', /^Couldn't measure the size of "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.csv": .+ Nothing was saved\.$/.test(unmeasured.reply), unmeasured.reply);
  await set(page, { __xEstimate: null, __xEstimateFails: 0 });
  await nothingHeld(page, check, 'after the measuring step', 1);

  // A JSONL's count, held back: said while it runs, its Stop leaving no
  // file; failed, the file saved and said uncounted.
  await set(page, { __xCount: 'hold' });
  count = (await exportEntries(page)).length + 1;
  const counting = watch(page);
  await command(page, 'export jsonl');
  const held = await until('the count', () => exportEntries(page), (e) => /^Counting /.test(e[count - 1]?.reply ?? '')).then((e) => e[count - 1]!.reply).catch(async () => (await exportEntries(page))[count - 1]?.reply ?? '');
  await until("the count's line", async () => counting.lines, (l) => l.some((line) => /^Counting /.test(line))).catch(() => null);
  counting.stop();
  check('counting is said in the entry and on the task', /^Counting any NaN and infinity in "gcat-all-rows-\d{4}-\d\d-\d\d-\d{6}(?:-\d+)?\.jsonl" before it's written$/.test(held) && counting.lines.includes("Counting any NaN and infinity first: they're written as text"), `"${held}"; ${JSON.stringify(counting.lines)}`);
  await stopTask(page, (await exportTasks(page))[0]!.id);
  await set(page, { __xCount: null });
  const uncountedStop = await ended(page, count, TIMEOUT);
  check('stopped as it counts: nothing saved', uncountedStop.reply === 'Stopped. Nothing was saved.' && uncountedStop.wrote.length === 0, uncountedStop.reply);
  await noTasks(page, TIMEOUT);
  await page.keyboard.press('Escape');
  await set(page, { __xCount: 'fail' });
  count = (await exportEntries(page)).length + 1;
  await download(page, dir, () => command(page, 'export jsonl'));
  const uncounted = await ended(page, count, TIMEOUT);
  const words = "Any NaN or infinity was written as text. They weren't counted.";
  await closeLog(page);
  const uncountedNotice = await noticeNow(page);
  check('a count that fails: the file saved, said uncounted (Export 18)', /^Sent /.test(uncounted.reply) && uncounted.wrote.join() === words && !!uncountedNotice?.text.endsWith(` MB. ${words}`), `"${uncounted.reply}"; ${JSON.stringify(uncounted.wrote)}; notice "${uncountedNotice?.text}"`);
  await set(page, { __xCount: null });
  await ensureLog(page);
  await nothingHeld(page, check, 'after the counts', 1);

  // A view closed while its dialog is open: its command answered, nothing
  // logged or queued.
  const second = await secondView(page);
  await page.click('section[aria-label=Views] [data-memory]');
  await page.waitForSelector(`#engine [data-engine-view="${second}"]`, { timeout: STEP });
  await set(page, { __xPicker: 'hold' });
  // The log's newest entry: none after it once it's done (a close's own
  // entry aside, which isn't an export's).
  const newest = Math.max(0, ...(await log(page)).map((entry) => entry.id));
  await typeKept(page, 'export csv');
  // wait: to convert (the picker held: __xPickRelease set)
  await page.waitForTimeout(500);
  await pressInPage(page, `#engine [data-engine-view="${second}"] button[aria-label^="Close "]`);
  await until('its view closed', () => views(page), (v) => v.length === 1);
  // The dialog answers once it's closed (a real one is modal).
  await page.evaluate(() => (globalThis as unknown as G).__xPickRelease?.());
  const closed = await barSays(page, 'the bar answering', /Nothing was saved: its view was closed\./);
  await page.keyboard.press('Escape');
  // wait: fixed, nothing may be logged in this span
  await page.waitForTimeout(800);
  check('a view closed during its dialog answers its command', /Nothing was saved: its view was closed\./.test(closed) && (await exportTasks(page)).length === 0 && !(await exportEntries(page)).some((entry) => entry.id > newest), `bar "${closed.trim().slice(0, 100)}"; ${(await exportEntries(page)).filter((entry) => entry.id > newest).length} new export entries`);
  await set(page, { __xPicker: 'absent' });
  await nothingHeld(page, check, 'at the end', 1);
}

// The ends DuckDB's stop and a save past DuckDB meet, on ×3: DuckDB stopped
// under an export with another behind it; a large save to the file picked
// with no Stop, its view closed with nothing asked, and DuckDB stopped
// under it, the save going on.
async function stops(ctx: Ctx): Promise<void> {
  const { page, check } = ctx;
  await open(page, X3);
  await ensureLog(page);
  await until("the CSV's estimate", () => shareLines(page), (l) => /about [\d.]+ MB/.test(l.csv), LONG);
  await shareClose(page);

  // DuckDB stopped under an export with a second behind it.
  const n = (await exportEntries(page)).length + 1;
  const seen = watch(page);
  await command(page, 'export csv');
  await command(page, 'export parquet');
  await writing(page, 5_000_000);
  await until('the second waiting', () => exportTasks(page), (t) => t.length === 2 && t.some((task) => !task.running));
  await page.evaluate(() => (globalThis as unknown as G).__tychoStopEngine!());
  const a = await ended(page, n, TIMEOUT);
  const b = await ended(page, n + 1, TIMEOUT);
  seen.stop();
  check('DuckDB stopped under two exports: both fail', /^Couldn't write [^:]+\.csv": DuckDB stopped\. Nothing was saved\.$/.test(a.reply) && /^Couldn't write [^:]+\.parquet": DuckDB stopped\. Nothing was saved\.$/.test(b.reply), `"${a.reply}"; "${b.reply}"`);
  check('the one behind never started', !seen.replies.some((r) => /^Writing [^ ]+\.parquet/.test(r)), JSON.stringify(seen.replies));
  await duckdbBack(page);
  await noTasks(page);
  await nothingHeld(page, check, 'after DuckDB stopped under two');
  check('the prompt off after it', !(await prompts(page)), '');

  // A save to the file picked, past DuckDB: no Stop, its view's close asks
  // nothing, DuckDB's stop leaves it. Its writes slowed, so it's caught.
  const second = await secondView(page);
  await set(page, { __xPicker: 'file', __xWriteSlow: 4 });
  const m = (await exportEntries(page)).length + 1;
  await command(page, 'export parquet');
  const saving = await until('its save', () => exportEntries(page), (e) => /^Saving /.test(e[m - 1]?.reply ?? ''), LONG).then((e) => e[m - 1]!).catch(async () => (await exportEntries(page))[m - 1]);
  const task = (await exportTasks(page))[0];
  await page.click('header [data-tasks]');
  const stopButton = task ? await page.$(`#tasks [data-task-stop="${task.id}"]`) : null;
  await page.keyboard.press('Escape');
  check('its saving row (Export 10): no Stop', /^Saving "[^"]+\.parquet" · copying .+ to the file you picked$/.test(saving?.reply ?? '') && !!task && !stopButton, `"${saving?.reply}"; ${task ? `task ${task.reads}` : 'no task'}${stopButton ? ', a Stop' : ''}`);
  check('its saving task line names the file bare, as a task does', /^Saving [^"]+\.parquet · copying .+ to the file you picked$/.test(task?.reads ?? ''), `"${task?.reads}"`);
  await page.click(`#views li[data-view="${second}"] [data-view-menu]`);
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: /^Close/ }).first().click();
  // wait: to convert (the row menu's export ask, or the view closed)
  await page.waitForTimeout(400);
  const asked = await page.$('[data-row-menu] [data-export-ask]');
  if (asked) await page.keyboard.press('Escape');
  const listed = await views(page);
  check('its view closed meanwhile, asking nothing', !asked && listed.length === 1, `${asked ? 'asked; ' : ''}${listed.length} views`);
  await page.evaluate(() => (globalThis as unknown as G).__tychoStopEngine!());
  const savedEnd = await ended(page, m, LONG);
  const picked = await page.evaluate(async () => {
    const dir = await (await (globalThis as unknown as G).__xDir!()).getDirectoryHandle('picked');
    const names: string[] = [];
    for await (const name of (dir as unknown as { keys(): AsyncIterable<string> }).keys()) names.push(name);
    const name = names.find((n) => n.endsWith('.parquet'))!;
    const file = await (await dir.getFileHandle(name)).getFile();
    return { name, size: file.size, tail: new TextDecoder().decode(await file.slice(file.size - 4).arrayBuffer()) };
  }).catch((error: Error) => ({ name: '', size: 0, tail: error.message }));
  check('DuckDB stopped under its save: it goes on, whole', /^Saved "picked-[^ ]+\.parquet" · [\d.]+ MB$/.test(savedEnd.reply) && picked.size > 50_000_000 && picked.tail === 'PAR1', `"${savedEnd.reply}"; ${picked.name} ${picked.size} bytes, ends ${picked.tail}`);
  await set(page, { __xPicker: 'absent', __xWriteSlow: 0 });
  await duckdbBack(page);
  await noTasks(page);
  await nothingHeld(page, check, 'after its save');
  check('the prompt off after it', !(await prompts(page)), '');
}

// A correction under an export asks first (the CSV fixture), each `COPY`'s
// answer held back so the export is still writing: Stop runs it, stopping
// both; kept, the export goes on; met by its export ending on its own (the
// correction runs), by another question (unanswered), and asked by "Read
// the whole file" and kept (its notice and button back).
async function correct(ctx: Ctx): Promise<void> {
  const { page, check, dir } = ctx;
  await open(page, FIXTURE);
  await ensureLog(page);
  await shareLines(page);
  await shareClose(page);
  const typeOf = (column: string) => g(page, (x) => x.__tychoView!.columns.find((c) => c.name === 'spkid')?.type ?? '').then((t) => `${column}:${t}`);
  const idle = () => until('at rest', () => g(page, (x) => ({ ingest: x.__tychoWorkbench?.ingest, recovery: x.__tychoWorkbench?.recovery, tasks: x.__tychoViews!.tasks.length })), (w) => w.ingest !== 'loading' && w.recovery === 'running' && w.tasks === 0, LONG);

  // Under two exports, Stop: both stopped, the read run.
  await set(page, { __xSlowCopy: true });
  const n = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  await command(page, 'export parquet');
  await until('one writing, one waiting', () => exportTasks(page), (t) => t.length === 2 && t.some((task) => task.running) && t.some((task) => !task.running), TIMEOUT);
  const typed = await typeOf('spkid');
  const asked = await command(page, 'read spkid as text');
  const notice = await noticeNow(page);
  check('a correction under an export asks first', /An export is being written\. Stop it\?/.test(asked) && notice?.text === 'An export is being written. Stop it?', `bar "${asked.trim().slice(0, 80)}"; notice "${notice?.text}"`);
  await page.click('[data-notice] [data-notice-button]');
  await set(page, { __xSlowCopy: false });
  const a = await ended(page, n, TIMEOUT);
  const b = await ended(page, n + 1, TIMEOUT);
  await idle();
  const retyped = await typeOf('spkid');
  check('"Stop it": both stopped, the file read again', a.reply === 'Stopped. Nothing was saved.' && b.reply === 'Stopped. Nothing was saved.' && retyped !== typed, `"${a.reply}"; "${b.reply}"; ${typed} → ${retyped}`);
  await nothingHeld(page, check, 'after a correction stopped two');

  // Kept: the export goes on, the bar says so.
  await set(page, { __xSlowCopy: true });
  let m = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  await writing(page, 0).catch(() => null);
  await typeKept(page, 'read spkid as found');
  await barSays(page, 'the question', /Stop it\?/);
  await pressInPage(page, '[data-notice] button[aria-label=Dismiss]');
  const keptSaid = await barSays(page, 'kept', /Not read again: the export goes on\./);
  await page.keyboard.press('Escape');
  await download(page, dir, () => set(page, { __xSlowCopy: false }));
  const keptEnd = await ended(page, m, TIMEOUT);
  check('kept, the export goes on and the bar says so', /Not read again: the export goes on\./.test(keptSaid) && /^Sent /.test(keptEnd.reply) && (await typeOf('spkid')) === retyped, `bar "${keptSaid.trim().slice(0, 80)}"; "${keptEnd.reply}"`);
  await idle();

  // Met by its export ending on its own: the correction runs.
  await set(page, { __xSlowCopy: true });
  m = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  await writing(page, 0).catch(() => null);
  await command(page, 'read spkid as found');
  await download(page, dir, () => set(page, { __xSlowCopy: false }));
  await ended(page, m, TIMEOUT);
  await idle();
  const ranAfter = await typeOf('spkid');
  check('its export ending on its own, the correction runs', ranAfter !== retyped && (await noticeNow(page))?.text !== 'An export is being written. Stop it?', `${retyped} → ${ranAfter}`);

  // Met by another question: said unanswered.
  await set(page, { __xSlowCopy: true });
  m = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  await writing(page, 0).catch(() => null);
  await typeKept(page, 'read spkid as text');
  await barSays(page, 'the question', /Stop it\?/);
  const small = join(dir, 'drop.csv');
  writeFileSync(small, 'a\n1\n');
  await dropFile(page, small);
  const unanswered = await barSays(page, 'unanswered', /Not read again: its question went unanswered\./);
  await page.keyboard.press('Escape');
  await page.click('[data-notice] button[aria-label=Dismiss]');
  await download(page, dir, () => set(page, { __xSlowCopy: false }));
  await ended(page, m, TIMEOUT);
  check('met by another question, it says it went unanswered', /Not read again: its question went unanswered\./.test(unanswered) && (await typeOf('spkid')) === ranAfter, `bar "${unanswered.trim().slice(0, 80)}"`);
  await idle();

  // "Read the whole file" after a stopped read, kept: its notice and its
  // button back.
  await set(page, { __xSlowChunks: 250 });
  await command(page, 'read spkid as text');
  await until('reading again', () => g(page, (x) => x.__tychoWorkbench?.recovery), (r) => r === 'rereading', TIMEOUT);
  await page.waitForSelector('[data-task-haze] [data-action=stop-read]', { timeout: STEP });
  // wait: to convert (some chunks read past the haze's Stop)
  await page.waitForTimeout(600);
  await page.click('[data-task-haze] [data-action=stop-read]');
  await set(page, { __xSlowChunks: 0 });
  await until('stopped', () => g(page, (x) => x.__tychoWorkbench?.recovery), (r) => r === 'running', TIMEOUT);
  const stoppedRead = await until('its notice', () => noticeNow(page), (n) => /^Stopped reading after row/.test(n?.text ?? ''));
  await set(page, { __xSlowCopy: true });
  m = (await exportEntries(page)).length + 1;
  await command(page, 'export csv');
  await writing(page, 0).catch(() => null);
  await page.click('[data-notice] [data-notice-button]');
  const asking = await until('the question', () => noticeNow(page), (n) => n?.text === 'An export is being written. Stop it?').catch(() => noticeNow(page));
  await page.click('[data-notice] button[aria-label=Dismiss]');
  const back = await until('its notice back', () => noticeNow(page), (n) => n?.text === stoppedRead?.text).catch(() => noticeNow(page));
  const button = await page.textContent('[data-notice] [data-notice-button]').catch(() => null);
  check('"Read the whole file" kept: its notice and button back', asking?.text === 'An export is being written. Stop it?' && back?.text === stoppedRead?.text && button === 'Read the whole file', `"${asking?.text}" → "${back?.text}", button ${button}`);
  // Pressed again, then a drop held in its place: kept, its notice back.
  await page.click('[data-notice] [data-notice-button]');
  await until('the question', () => noticeNow(page), (n) => n?.text === 'An export is being written. Stop it?');
  const shown = await shownCount(page);
  await dropFile(page, join(dir, 'drop.csv'));
  // wait: to convert (the drop's question in the notice)
  await page.waitForTimeout(800);
  await page.click('[data-notice] button[aria-label=Dismiss]');
  const backAgain = await until('its notice back', () => noticeNow(page), (n) => n?.text === stoppedRead?.text).catch(() => noticeNow(page));
  const buttonAgain = await page.textContent('[data-notice] [data-notice-button]').catch(() => null);
  check('a drop held in its place, kept: its notice and button back', backAgain?.text === stoppedRead?.text && buttonAgain === 'Read the whole file' && (await shownCount(page)) === shown, `"${backAgain?.text}", button ${buttonAgain}`);
  await download(page, dir, () => set(page, { __xSlowCopy: false }));
  await ended(page, m, TIMEOUT);
  await nothingHeld(page, check, 'at the end', 1);
}

const RUNS: Record<string, { run: (ctx: Ctx) => Promise<void>; noStorage?: boolean; needs?: string }> = {
  shapes: { run: shapes },
  odd: { run: odd },
  lines: { run: lines, needs: NESTED },
  order: { run: order, needs: X3 },
  long: { run: long, needs: X3 },
  nostore: { run: nostore, noStorage: true, needs: X3 },
  phone: { run: phone },
  books: { run: books, needs: X3 },
  bookends: { run: bookends, needs: X3 },
  ends: { run: ends },
  stops: { run: stops, needs: X3 },
  correct: { run: correct, needs: FIXTURE },
};
const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };

scratch = mkdtempSync(join(tmpdir(), 'tycho-export-'));
const left: string[] = [scratch];
let failures = 0;
for (const browser of BROWSERS) {
  for (const scenario of SCENARIOS) {
    const spec = RUNS[scenario];
    if (!spec) throw new Error(`no scenario ${scenario}`);
    const outcomes: Outcome[] = [];
    // Each as it's judged, so a run that waits says after what.
    const check: Check = (what, ok, detail) => {
      outcomes.push({ what, ok, detail });
      console.log(`${browser.padEnd(9)}${scenario.padEnd(8)}${ok ? 'ok  ' : 'FAIL'}  ${what}${detail ? `: ${detail}` : ''}`);
    };
    if (spec.needs && !existsSync(spec.needs)) {
      check('its file', false, `${basename(spec.needs)} is missing: just tycho ${spec.needs === NESTED ? 'nested-files nested-' : spec.needs === FIXTURE ? 'drop-files fixtures/asteroids.csv' : 'drop-files x3.parquet'}`);
    } else {
      const profile = mkdtempSync(join(tmpdir(), `tycho-export-${browser}-${scenario}-`));
      left.push(profile);
      const context = await ENGINES[browser]!.launchPersistentContext(profile, { viewport: { width: 1440, height: 900 }, acceptDownloads: true });
      const errors: string[] = [];
      const allowed: RegExp[] = [];
      const away: string[] = [];
      context.on('request', (request) => {
        const at = new URL(request.url());
        if (/^https?:$/.test(at.protocol) && at.origin !== url.origin) away.push(request.url());
      });
      try {
        await context.addInitScript(stubs, !!spec.noStorage);
        const page = context.pages()[0] ?? (await context.newPage());
        page.on('pageerror', (error) => errors.push(error.message));
        page.on('console', (message) => {
          if (message.type() === 'error') errors.push(message.text());
        });
        await page.goto(url.href);
        await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
        await spec.run({ page, context, check, dir: profile, browser, allow: (pattern) => allowed.push(pattern) });
      } catch (error) {
        check('the run finished', false, error instanceof Error ? error.message.split('\n').slice(0, 3).join(' ') : String(error));
      } finally {
        await context.close().catch(() => {});
      }
      for (const error of errors) if (!allowed.some((pattern) => pattern.test(error))) check('no console error', false, error.slice(0, 200));
      check('no request left the origin', away.length === 0, away.slice(0, 3).join(', '));
    }
    failures += outcomes.filter((outcome) => !outcome.ok).length;
  }
}
console.log(`\nLeft on disk (${left.length}), each a directory this run made (profiles, downloads, test files); remove them when done:\n${left.map((dir) => `  ${dir}`).join('\n')}`);
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
