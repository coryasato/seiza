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
// the storage's `estimate` (a quota given), and its `getDirectory` (refused,
// as a private window of Firefox or Safari refuses it).
//
// shapes (the sample, GCAT):
//  1. Share's items: each format's rows and "about" a size, CSV's "A
//     spreadsheet opens it"; "Copy as SQL" puts one SELECT on the clipboard,
//     its line and the live region "Copied the view as SQL".
//  2. CSV from Share, downloaded: the mark first, then byte for byte what
//     native DuckDB writes of the copied SQL; the log's entry "Saved … to
//     Downloads · …" with "Save again", the live region saying it; "Save
//     again" downloads it again, alike.
//  3. `export parquet` typed: the bar's preview ("Saves … · 71,431 rows ·
//     about …"), Enter, downloaded: the copied SQL's rows in order, its
//     types, zstd; the CSV's kept copy gone ("Save again" off its entry,
//     the note that says so), one file left in the storage.
//  4. A view filtered, sorted, with columns hidden and one moved by a drag:
//     CSV and Parquet, their headers the view's columns as drawn, their rows
//     the copied SQL's, in the sort's order.
//  5. `undo` steps over an export's entry; `sql` puts the view's SQL in the
//     log; the clipboard refused, "Copy as SQL" says so and the log has it.
//  6. A grouped view (no totals row) and one by a period key (a date in the
//     Parquet file), and a pivot: each format against the copied SQL.
//  7. A pasted action of a sort and an export refused, naming the step;
//     `{"export": "csv"}` pasted alone runs.
//  8. The save dialog stubbed: a picked file gets the CSV with its mark and
//     the stored copy goes at once ("Saved picked-…"); a cancel logs
//     nothing and leaves nothing.
//  9. No room (the quota stubbed at 5 MB, no copy kept): CSV's item says so before the
//     press and opens the panel (its facts, the refusal, no name input,
//     "Copy as SQL"), the switch to Parquet enables Save, which saves it;
//     `export csv` typed is refused in the bar.
// 10. The kept copy gone at the file's close (another file opened), and a
//     reload's sweep removes a file no tab holds and leaves one a second
//     open tab holds under its lock.
// odd (files the check writes): the odd values' CSV byte for byte what
//     native DuckDB writes (`=1+1` as it is, NULL beside ""), a view with no
//     rows (a header alone; a Parquet file with its schema), a pivot's spread
//     names (an empty value, one that reads as the key's name), a CSV read
//     with a correction (its column text in the Parquet file) whose Parquet
//     item has no size ("smaller than the CSV"), a CSV still loading refused,
//     and a source changed on disk failing the export; with the log closed,
//     a save said in the notice (plain) and that failure (the error's tone),
//     each with the file's name.
// long (`data/drop/asteroids-x3.parquet`, 4.7 M rows, its CSV ~630 MB):
//     "More rows than a spreadsheet opens"; a CSV written with its bar in
//     bytes, the leaving prompt armed (a `beforeunload` read, not pressed);
//     a view switched mid-write, the write going on; each way to close the
//     exporting view or open another file asked first and kept (the row
//     menu, the list's Close all, the Engine tab's Close and Close all, the
//     bar's "Choose a file" and the sample, `undo`, a drop held), then
//     "Stop it and close"; Stop mid-write, with the log closed, saying
//     nothing in the notice; a second export waiting on the
//     first; an export waiting on a sort's copy, its file in the sort's
//     order; in a page loaded again (WebKit's crash, `PLAN.md`'s Bugs),
//     DuckDB stopped mid-write (the log closed, its failure said in the
//     notice after the recovery's words) and an export asked while it
//     restarts; a view under a haze and a failed grouping refused; the
//     prompt off after each. Nothing left held after each.
// nostore (getDirectory refused): GCAT's CSV built in memory and saved, no
//     bar; ×3's refused over 100 MB, its item and panel saying so.
// phone (390×760, touch): Share the top bar's icon, its menu a sheet; an
//     export from it saved.
// Every scenario: no request leaves the origin, no console error, and at
// its end nothing held (the storage's `tycho-export/` and DuckDB's
// `tycho/export*` names) but a kept copy.
//
// Needs `data/gcat.parquet` (`just tycho data`) and, for `long` and
// `nostore`, `data/drop/asteroids-x3.parquet` (`just tycho drop-files
// x3.parquet`); `data/`'s native DuckDB (`just tycho data-deps`). Against
// the dev server by default (`just tycho dev`); pass the preview's URL for
// the release build.
// Usage: node apps/tycho/perf/export.ts [url] [--only shapes,odd,long,nostore,phone] [--browsers chromium,firefox,webkit]

import { copyFileSync, existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { read as readDuckDB } from './duckdb-side.ts';

const require = createRequire(join(import.meta.dirname, '../data/package.json'));
/** What this check uses of `@duckdb/node-api`, which `data/` installs. */
interface Native {
  run(sql: string): Promise<unknown>;
  runAndReadAll(sql: string): Promise<{ getRows(): unknown[][] }>;
}
const { DuckDBInstance } = require('@duckdb/node-api') as { DuckDBInstance: { create(path: string): Promise<{ connect(): Promise<Native> }> } };

const args = process.argv.slice(2);
const url = new URL(args.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1]!.split(',') : null;
};
const SCENARIOS = flag('--only') ?? ['shapes', 'odd', 'long', 'nostore', 'phone'];
const BROWSERS = flag('--browsers') ?? ['chromium', 'firefox', 'webkit'];
const TIMEOUT = 60_000;
const STEP = 15_000;
const LONG = 300_000;
const MOD = 'ControlOrMeta';
const DATA = join(import.meta.dirname, '../data');
const GCAT = join(DATA, 'gcat.parquet');
const X3 = join(DATA, 'drop/asteroids-x3.parquet');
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
  __tychoView?: { source: { name: string; kind: string }; columns: { name: string; hidden?: boolean }[] } | null;
  __tychoViews?: { views: Listed[]; tasks: Task[] };
  __tychoWorkbench?: { state?: string; ingest?: string | null };
  __tychoTableLayout?: { left: number; top: number; rowHeight: number; columns: { name: string; x: number; width: number; icon?: { x: number; width: number } | null }[] };
  __tychoStopEngine?: () => void;
  __xPicker?: 'absent' | 'file' | 'cancel';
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
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => (g.__xPicker === 'absent' ? undefined : picker) });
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
      };
    }),
  );
const exportEntries = async (page: Page) => (await log(page)).filter((entry) => /^export /.test(entry.command ?? ''));
const ENDED = /^(Saved |Sent |Stopped\.|Couldn't write |Couldn't measure )/;
/** The newest export entry once it has ended (saved, stopped, failed). */
async function ended(page: Page, count: number, timeout = LONG): Promise<Entry> {
  const entries = await until(`an export's entry ending (the ${count}th)`, () => exportEntries(page), (e) => e.length >= count && ENDED.test(e[count - 1]!.reply), timeout);
  return entries[count - 1]!;
}

async function ensureLog(page: Page): Promise<void> {
  if (!(await page.$('#log'))) await page.click('header [data-action=log]');
  await page.waitForSelector('#log', { timeout: STEP });
  // The Log tab, if another is shown.
  const tab = page.locator('[role=tab]', { hasText: /^Log$/ });
  if (await tab.count()) await tab.first().click();
}

async function closeLog(page: Page): Promise<void> {
  if (await page.$('#log')) await page.click('header [data-action=log]');
  await page.waitForSelector('#log', { state: 'detached', timeout: STEP });
}

/** The notice over the table's foot: its tone and words, or null. */
const noticeNow = (page: Page) =>
  page.evaluate(() => {
    const el = document.querySelector('[data-notice]');
    return el ? { tone: el.getAttribute('data-notice') ?? '', text: el.querySelector('[data-notice-text]')?.textContent ?? '' } : null;
  });
/** An export's end as the notice says it. */
const EXPORT_NOTICE = /^(Saved |Sent |Couldn't write |Couldn't measure )/;

async function openBar(page: Page): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    if (await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null)) return;
    if (tries === 5) throw new Error("the command bar didn't open");
  }
}
const barText = async (page: Page) => (await page.textContent('#command-bar').catch(() => null)) ?? '';
/** Types `line`, then Enter: the bar's text after (an answer keeps it open). */
async function command(page: Page, line: string, { keep = false } = {}): Promise<string> {
  await openBar(page);
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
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
  await page.keyboard.press('Escape');
  await page.waitForSelector('#share', { state: 'detached', timeout: STEP }).catch(() => {});
}
const shareLine = (page: Page, item: string) => page.textContent(`#share [data-share=${item}] [data-share-line]`).then((text) => text ?? '');
/** The items' lines once both formats' estimates are in. */
async function shareLines(page: Page): Promise<{ csv: string; parquet: string }> {
  await shareOpen(page);
  const read = async () => ({ csv: await shareLine(page, 'csv'), parquet: await shareLine(page, 'parquet') });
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
  await page.waitForTimeout(500);
}
async function openSample(page: Page): Promise<void> {
  await page.click('#first [data-action=sample]');
  await page.waitForFunction(() => (globalThis as unknown as G).__tychoView?.source.kind === 'sample', null, { timeout: TIMEOUT });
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
  return sql.replace(/read_(parquet|csv)\('((?:[^']|'')*)'/g, (_all, kind: string, name: string) => {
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
/**
 * A saved file against the copied SQL's rows on native DuckDB. `order`:
 * `total` compares the rows in order; a column's name, the rows as a
 * multiset and that column's sequence; `none`, the multiset alone.
 */
async function compare(file: string, format: 'csv' | 'parquet', sql: string, files: Record<string, string>, order: string): Promise<Compared> {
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
async function saved(ctx: Ctx, what: string, format: 'csv' | 'parquet', start: () => Promise<unknown>, files: Record<string, string>, order: string, copied?: string): Promise<{ path: string; entry: Entry } | null> {
  const { page, check } = ctx;
  const count = (await exportEntries(page)).length + 1;
  const sql = copied ?? (await copySql(page));
  const file = await download(page, ctx.dir, start).catch((error: Error) => {
    check(`${what}: saved`, false, error.message.split('\n')[0]!);
    return null;
  });
  if (!file) return null;
  const entry = await ended(page, count);
  const compared = await compare(file.path, format, sql, files, order);
  check(`${what}: ${file.name}`, compared.ok && /^Saved /.test(entry.reply), `${compared.detail}; entry "${entry.reply}"`);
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
  check("Share's items", /^71,431 rows · about [\d.]+ MB · A spreadsheet opens it$/.test(lines.csv) && /^71,431 rows · about [\d.]+ MB$/.test(lines.parquet), `CSV "${lines.csv}"; Parquet "${lines.parquet}"`);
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
    check('its entry offers "Save again"', /^Saved gcat-all-rows\.csv to Downloads · [\d.]+ MB$/.test(csv.entry.reply) && !!csv.entry.saveAgain, `"${csv.entry.reply}", ${csv.entry.saveAgain ? `"${csv.entry.saveAgain}"` : 'no Save again'}`);
    const heard = await until('the live region', () => page.textContent('[data-export-news]').then((t) => t ?? ''), (t) => /^Saved /.test(t)).catch(() => 'nothing');
    check('the live region says it was saved', /^Saved gcat-all-rows\.csv/.test(heard), heard);
    const again = await download(page, ctx.dir, () => page.click(`#log li[data-entry="${csv.entry.id}"] [data-save-again] button`));
    check('"Save again" downloads it again, alike', readFileSync(again.path).equals(readFileSync(csv.path)) && again.name === 'gcat-all-rows.csv', `${again.name}, ${statSync(again.path).size} bytes`);
    await nothingHeld(page, check, 'a kept copy', 1);
  }

  // 3. `export parquet` typed, its preview first.
  let preview = '';
  const parquet = await saved(ctx, '`export parquet` typed', 'parquet', async () => {
    await openBar(page);
    await page.keyboard.type('export parquet');
    preview = await until('the preview', () => barText(page), (t) => /Saves gcat-all-rows\.parquet/.test(t)).catch(() => barText(page));
    await page.keyboard.press('Enter');
  }, files, 'total');
  check("the bar's preview", /Saves gcat-all-rows\.parquet · 71,431 rows · about [\d.]+ MB/.test(preview), preview.trim().slice(0, 140));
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
  await page.waitForTimeout(1500);
  const before = await drawn(page);
  await page.locator('#table-slot canvas').click({ position: { x: 300, y: 300 } });
  await moveColumn(page, 1, 3);
  const after = await until('a column moved', () => drawn(page), (d) => d.join() !== before.join()).catch(() => drawn(page));
  check('a view filtered, sorted, two columns hidden, one moved', after.join() !== before.join() && !after.includes('jcat') && !after.includes('cospar'), `drawn ${after.slice(0, 5).join(', ')}…`);
  await noTasks(page);
  for (const format of ['csv', 'parquet'] as const) {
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
    await page.waitForTimeout(500);
    const csvSaved = await saved(ctx, `${what} as CSV`, 'csv', () => command(page, 'export csv'), files, keyColumn);
    const parquetSaved = await saved(ctx, `${what} as Parquet`, 'parquet', () => command(page, 'export parquet'), files, keyColumn);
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
  check('a picked file: the CSV with its mark, the stored copy gone', /^Saved picked-gcat-all-rows\.csv · [\d.]+ MB$/.test(pickedEntry.reply) && picked.size > 1_000_000 && picked.head.join() === MARK.join() && !pickedEntry.saveAgain, `"${pickedEntry.reply}"; ${picked.size} bytes, head ${picked.head.join(',')}`);
  await nothingHeld(page, check, 'after a picked file');
  await page.evaluate(() => ((globalThis as unknown as G).__xPicker = 'cancel'));
  const entries = (await log(page)).length;
  await command(page, 'export csv');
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

  // A pivot's spread names.
  await open(page, pivotFile);
  name = await g(page, (x) => x.__tychoView!.source.name);
  await command(page, 'group k across cat sum(v)');
  await noTasks(page);
  await page.waitForTimeout(500);
  const heads = await drawn(page);
  const pivot = await saved(ctx, 'a pivot with odd values as CSV', 'csv', () => command(page, 'export csv'), { [name]: pivotFile }, 'none');
  if (pivot) {
    const header = readFileSync(pivot.path, 'utf8').slice(1).split('\n')[0]!;
    const names = String(await one(`SELECT string_agg(column_name, '|') FROM (DESCRIBE SELECT * FROM ${csvTable(pivot.path)})`)).split('|').slice(1);
    check("a pivot's spread named as the table heads them", names.join('|') === heads.join('|'), `file ${header}; table ${heads.join(', ')}`);
  }
  await saved(ctx, 'that pivot as Parquet', 'parquet', () => command(page, 'export parquet'), { [name]: pivotFile }, 'none');

  // A CSV read with a correction.
  await open(page, codes);
  name = await g(page, (x) => x.__tychoView!.source.name);
  await command(page, 'read code as text');
  await page.waitForFunction(() => (globalThis as unknown as G).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG });
  await noTasks(page);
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
  const saveNotice = await until('the save in the notice', () => noticeNow(page), (n) => /^Saved /.test(n?.text ?? '')).catch(() => noticeNow(page));
  check('a save said in the notice, the log closed', saveNotice?.tone === 'plain' && /^Saved changing-[\w-]+\.csv to Downloads · [\d.]+ MB$/.test(saveNotice.text), `${saveNotice?.tone}: "${saveNotice?.text}"`);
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
  const failNotice = await until('the failure in the notice', () => noticeNow(page), (n) => /^Couldn't write /.test(n?.text ?? ''), LONG).catch(() => noticeNow(page));
  check('a failure said in the notice, the log closed', failNotice?.tone === 'error' && /^Couldn't write changing-[\w-]+\.csv: .+ Nothing was saved\.$/.test(failNotice.text), `${failNotice?.tone}: "${(failNotice?.text ?? '').slice(0, 160)}"`);
  await ensureLog(page);
  const failed = await ended(page, count).catch((error: Error) => ({ reply: error.message }) as Entry);
  check('a source changed on disk fails the export', /^Couldn't write [^:]+: .+ Nothing was saved\.$/.test(failed.reply), failed.reply.slice(0, 160));
  await nothingHeld(page, check, 'after a failed write');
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

  // An export waiting on a sort's copy.
  await openBar(page);
  await page.keyboard.type('sort H asc');
  await page.keyboard.press('Enter');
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
  const downNotice = await until('the recovery\'s notice with the failure', () => noticeNow(page), (n) => /started again\. Couldn't write [^:]+\.csv: DuckDB stopped\. Nothing was saved\.$/.test(n?.text ?? ''), LONG).catch(() => noticeNow(page));
  check('DuckDB stopped mid-write: the failure in the notice, through the recovery', /started again\. Couldn't write [^:]+\.csv: DuckDB stopped\. Nothing was saved\.$/.test(downNotice?.text ?? ''), `${downNotice?.tone}: "${downNotice?.text}"`);
  await ensureLog(page);
  const down = await ended(page, before, TIMEOUT);
  check('DuckDB stopped mid-write: the export fails', /^Couldn't write [^:]+\.csv: DuckDB stopped\. Nothing was saved\.$/.test(down.reply), down.reply);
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
  await openSample(page);
  await ensureLog(page);
  const name = await g(page, (x) => x.__tychoView!.source.name);
  const seen: boolean[] = [];
  const watching = setInterval(() => void exportTasks(page).then((t) => t.forEach((task) => seen.push(task.progress !== null))).catch(() => {}), 50);
  const memory = await saved(ctx, 'no storage: built in memory', 'csv', () => command(page, 'export csv'), { [name]: GCAT }, 'total');
  clearInterval(watching);
  check('no bar for a file built in memory', seen.every((bar) => !bar), `${seen.length} readings, ${seen.filter(Boolean).length} with a bar`);
  if (memory) check('its entry, with nothing to save again', !memory.entry.saveAgain, memory.entry.reply);
  await open(page, X3);
  const lines = await shareLines(page);
  check('over 100 MB: the item says so', /over the 100 MB a private window can save/.test(lines.csv), lines.csv);
  await page.click('#share [data-share=csv]');
  const refusal = await page.textContent('#share [data-export-refusal]').catch(() => '');
  check('its panel', /^Too large to save from a private window/.test(refusal ?? ''), (refusal ?? '').slice(0, 120));
  await shareClose(page);
  const said = await command(page, 'export csv');
  check('`export csv` refused for the cap', /Can't export: A private window keeps no files/.test(said), said.trim().slice(0, 140));
  check('no storage held', (await held(page)).duckdb === 0, '');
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

const RUNS: Record<string, { run: (ctx: Ctx) => Promise<void>; noStorage?: boolean; needs?: string }> = {
  shapes: { run: shapes },
  odd: { run: odd },
  long: { run: long, needs: X3 },
  nostore: { run: nostore, noStorage: true, needs: X3 },
  phone: { run: phone },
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
    const check: Check = (what, ok, detail) => outcomes.push({ what, ok, detail });
    if (spec.needs && !existsSync(spec.needs)) {
      check('its file', false, `${basename(spec.needs)} is missing: just tycho drop-files x3.parquet`);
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
    for (const outcome of outcomes) {
      if (!outcome.ok) failures += 1;
      console.log(`${browser.padEnd(9)}${scenario.padEnd(8)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}${outcome.detail ? `: ${outcome.detail}` : ''}`);
    }
  }
}
console.log(`\nLeft on disk (${left.length}), each a directory this run made (profiles, downloads, test files); remove them when done:\n${left.map((dir) => `  ${dir}`).join('\n')}`);
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
