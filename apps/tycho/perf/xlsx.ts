// A workbook through the page (`crate/src/xlsx.rs`, its reader
// `apps/tycho/xlsx/`, its worker `web/src/xlsx/`), in Chromium, Firefox, and
// WebKit, driven as a visitor drives it. What it reads: the cells the table
// drew (`?cells`), the view state, the notice, the file's facts, what DuckDB
// holds (through `?bench`'s bridge), the page's workers, and every request it
// made. The values are the test workbooks' cells by hand
// (`data/xlsx-table.ts`), which `just tycho xlsx-check` holds the reading to
// on native DuckDB.
//
// Each scenario is a fresh page, and ends with nothing left held: one schema
// of chunk tables, no chunk of a sheet still registered, no worker of a
// workbook running. Every one fails on a console error (a refusal of the
// connection policy among them) and on a request off the page's origin.
//
// 1. `cases`: every test workbook that opens, by the dialog and a drop in
//    turn: its rows, columns, types, and the cells of each row where a column
//    turns or an end is; its facts, the sheet and the header's row; and the
//    reader fetched once for them all, never before the first.
// 2. `refusals`: each workbook that isn't opened, over an open file, which
//    stays as it was: a password (under a CSV's name too), another kind by its
//    name or by what it holds, a compressed one, no workbook, one cut short,
//    one with no cell, one past the most by its size or by its strings', and
//    one whose zip says less of its strings than they are, ended by the
//    module's own most.
// 3. `unfetched`: no network, then a 404, before the reader was ever fetched:
//    said, the open file as it was; then it answers, and the next drop opens.
// 4. `held`: one chosen before DuckDB is locked: listed, held, then opened; and
//    one whose sheets are never listed, given up for the file dropped after it,
//    its worker ended.
// 5. `linked`: a link to a view followed, then a workbook dropped: the view
//    opened over it, the link gone, and a CSV dropped after opened plainly.
// 6. `load` (`data/drop/full-10.xlsx`, `just tycho xlsx-full-files 10`): a
//    percent while it loads; another file opened mid-load, its worker ended;
//    its worker dead mid-load, the rows before it kept and DuckDB up; DuckDB's
//    memory answered as full, the rows kept.
// 7. `stops` (the same sheet): DuckDB stopped mid-load (the file closes) and
//    after (the same sheet back, every row), every row in and stored
//    compressed.
// 8. `full`, by `--only full` alone, by hand and one browser at a time: A6's
//    sheets (`--files 10,50,strings`) timed, to their first rows and their
//    last, with the tab's memory before and at its most (macOS), and every row
//    held to native DuckDB's digest of what the workbook was made from.
//
// 9. `said`: what a sheet's opening says that isn't as the workbook shows it,
//    in its entry's lines and the facts, and the one thing in its notice: the
//    rows above a header (its press opens the editor at the header's row), a
//    column of mixed cells with the cell that did it, zeros, errors, what the
//    workbook hides and merges, blank rows, formulas saved with no result, and
//    a workbook under a CSV's name.
// 10. `corrects`: a sheet's corrections through its editor and the bar: a
//    column as dates, as numbers, as text, and as found, the strays counted
//    and quoted before the press and their cells empty after; `undo`; the
//    header's row and none, the views it closes; what a workbook refuses with
//    why; the corrections held across DuckDB's stop.
// 11. `sheets`: another sheet by the control beside the file's name and by
//    `read sheet`: the list in the workbook's order, a hidden one marked, a
//    chart not pressable; each sheet's views back as it was left; the log
//    going on, and `undo` stopping at the switch.
// 12. `stopped` (the full sheet): a correction's read stopped by the visitor,
//    its rows kept, and "Read the whole file" after it.
//
// 13. `kept`: a workbook's views kept as one entry, each of its sheet; opened
//    again at the sheet last in front, its header's row and its dates read as
//    they were, another sheet's views when it is pressed; a second tab on
//    another sheet closing nothing and adding its own; the same file without
//    a sheet, and without the header's row, said and opened.
// 14. `links`: a view's link naming its sheet: followed to its file, offered
//    over the workbook open on another sheet ("Open it there"), and a workbook
//    without that sheet opened without the view, said.
// 15. `saves`: an export named after its sheet, its entry saying which cells
//    the reading emptied in the columns it holds and nothing of a column left
//    out; the SQL over a Parquet file, its comment first.
//
// 16. `rereads`: how a sheet is read next, kept: a header's row kept that holds
//    nothing in this file found again as its sheet is pressed, and said once; a
//    link's header's row kept with its view for the next visit; a sheet left,
//    read under another header's row in a second tab, opened that way with that
//    tab's view; and a view another tab makes while a sheet still loads there
//    once it's read.
//
// 17. `asked`: another sheet asked for while an export is written: kept, and
//    its question unanswered, each said under its command; the export ending
//    first, and "Stop it", each opening it.
//
// 18. `trip`: the round trip: a workbook opened, its second sheet chosen and
//    filtered, and saved as an XLSX file, then grouped and saved again; each
//    saved file's cells by its XML, then opened in Tycho, its types, its rows,
//    and nothing said of it but its sheet.
//
// Against the preview by default (`just tycho preview`).
// Usage: node apps/tycho/perf/xlsx.ts [url] [--only cases,…] [--browsers chromium,…] [--files 10,…]

import { execFile } from 'node:child_process';
import { closeSync, copyFileSync, existsSync, ftruncateSync, mkdirSync, mkdtempSync, openSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { gzipSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { EXPECTED } from '../data/xlsx-expected.ts';
import { same, tableOf } from '../data/xlsx-table.ts';
import { error, num, workbook, zip } from '../data/xlsx_files.ts';
import { answerTo } from './answers.ts';
import { uncompressed } from './compressed.ts';
import { cellsIn, spelled } from './xlsx-cells.ts';

const DATA = join(import.meta.dirname, '../data');
const CASES = join(DATA, 'fixtures-src/xlsx');
const DROP = join(DATA, 'drop');
const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
for (const flag of ['bench', 'cells']) url.searchParams.set(flag, '');
const list = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1]!.split(',').filter(Boolean);
};
const only = list('only');
const browsers = list('browsers') ?? ['chromium', 'firefox', 'webkit'];
const files = list('files') ?? ['10'];
const stray = process.argv.slice(2).filter((arg) => arg.startsWith('--') && !['--only', '--browsers', '--files'].includes(arg));
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only …] [--browsers …] [--files …]`);
  process.exit(2);
}
const [STEP, LONG] = [20_000, 180_000];
/** What the page logs because a scenario stopped DuckDB, a fetch, or a worker on purpose. */
const EXPECTED_ERRORS = /test: the worker stopped|DuckDB's worker was stopped|^ErrorEvent$|EngineStopped|the engine stopped|tycho_xlsx|Failed to load resource|404/;
const scratch = mkdtempSync(join(tmpdir(), 'tycho-xlsx-'));
const write = (name: string, bytes: Uint8Array) => {
  writeFileSync(join(scratch, name), bytes);
  return join(scratch, name);
};

type Check = (what: string, ok: boolean, detail: string) => void;
interface Probe { state: string; name: string | null; rows: number | null; ingest: string | null; notice: string | null; message: string | null; status: string | null; recovery: string; engine: string }
type G = {
  __tychoWorkbench?: Probe;
  __tychoView?: { source: { kind: string }; columns: { name: string; type: string }[] };
  __tychoTable?: { first: number; end: number; pending: number };
  __tychoTableLayout?: { columns: { name: string }[] };
  __tychoCells?: { row: number; column: number; exact: string | null }[];
  __tychoBridge?: { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>; registerFile(name: string, source: unknown): Promise<unknown>; dropFile(name: string): Promise<void> };
  __tychoStopEngine?: () => void;
  /** The workers a workbook is read in that haven't ended. */
  __checkBooks?: Set<Worker>;
  __checkBooksMade?: number;
  /** The chunks of a sheet registered with DuckDB and not dropped. */
  __checkNames?: Set<string>;
  __checkSlow?: number;
  /** A workbook's worker is sent nothing, so it never answers. */
  __checkMute?: boolean;
  /** The clipboard's writes, in order. */
  __checkCopied?: string[];
  __checkFull?: boolean;
  /** A `COPY`'s answer held back while set. */
  __checkHeld?: boolean;
};

/** Before the page's scripts: its workbooks' workers and its chunks' names counted. */
function instrument() {
  const g = globalThis as G;
  g.__checkBooks = new Set();
  g.__checkBooksMade = 0;
  g.__checkNames = new Set();
  g.__checkCopied = [];
  if (navigator.clipboard) navigator.clipboard.writeText = async (text) => void g.__checkCopied!.push(text);
  const Real = Worker;
  globalThis.Worker = class extends Real {
    constructor(address: string | URL, options?: WorkerOptions) {
      super(address, options);
      if (options?.name === 'xlsx') {
        g.__checkBooks!.add(this);
        g.__checkBooksMade!++;
      }
    }
    override postMessage(message: unknown, options?: StructuredSerializeOptions | Transferable[]) {
      if (!g.__checkMute || !g.__checkBooks!.has(this)) super.postMessage(message, options as StructuredSerializeOptions);
    }
    override terminate() {
      if (!g.__checkBooks!.delete(this)) g.__checkNames!.clear();
      super.terminate();
    }
  };
  let bridge: G['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<G['__tychoBridge']>) {
      const { query, registerFile, dropFile } = given;
      given.query = async (...args) => {
        // wait: fixed, a chunk's CREATE slowed on ask, so steps land during the load
        if (g.__checkSlow && /^CREATE TABLE tycho_csv\./.test(args[0])) await new Promise((resolve) => setTimeout(resolve, g.__checkSlow));
        if (g.__checkFull && /^SELECT .*duckdb_memory\(\)/s.test(args[0]) && /\bbytes\b/.test(args[0])) args[0] = 'SELECT 2147483648::BIGINT AS bytes';
        const answer = await query.apply(given, args);
        // wait: poll
        if (/^COPY /.test(args[0])) while (g.__checkHeld) await new Promise((resolve) => setTimeout(resolve, 50));
        return answer;
      };
      given.registerFile = (name, source) => {
        if (name.endsWith('.sheet')) g.__checkNames!.add(name);
        return registerFile.call(given, name, source);
      };
      given.dropFile = (name) => {
        g.__checkNames!.delete(name);
        return dropFile.call(given, name);
      };
      bridge = given;
    },
  });
}

const probe = (page: Page) => page.evaluate(() => (globalThis as G).__tychoWorkbench!);
/** Waits for the probe to be as `test` says, a predicate over it as text
 *  made a function here: the page's policy refuses one evaluated there. */
const waitProbe = (page: Page, test: string, timeout = LONG) => page.waitForFunction(new Function(`const w = globalThis.__tychoWorkbench; return w ? (${test}) : false;`) as () => boolean, undefined, { timeout, polling: 50 });
// Read at once: a locator's own read waits half a minute for a notice that isn't there.
const noticeOf = async (page: Page) => (await page.evaluate(() => (document.querySelector('[data-notice-text]') as HTMLElement | null)?.innerText ?? '')).replace(/\s+/g, ' ').trim();
async function until<T>(read: () => Promise<T>, ok: (value: T) => boolean, page: Page, timeout = STEP): Promise<T> {
  for (const end = Date.now() + timeout; ; ) {
    const value = await read();
    if (ok(value) || Date.now() > end) return value;
    // wait: poll
    await page.waitForTimeout(50);
  }
}
const settled = (page: Page) => page.waitForFunction(() => { const g = globalThis as G; return g.__tychoWorkbench?.recovery === 'running' && g.__tychoTable?.pending === 0; }, null, { timeout: LONG, polling: 50 });

async function choose(page: Page, file: string, way: 'pick' | 'drop'): Promise<void> {
  if (way === 'pick' && (await page.locator('#first [data-action=pick]').isVisible())) {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    return chooser.setFiles(file);
  }
  const input = await page.evaluateHandle(() => document.body.appendChild(Object.assign(document.createElement('input'), { type: 'file', hidden: true })));
  await input.asElement()!.setInputFiles(file);
  await page.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add((input as HTMLInputElement).files![0]!);
    const at = document.querySelector('canvas') ?? document.body;
    for (const type of ['dragenter', 'dragover', 'drop']) at.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (input as HTMLInputElement).remove();
  }, input);
}
const nameOf = (file: string) => file.split('/').at(-1)!;
async function open(page: Page, file: string, way: 'pick' | 'drop' = 'drop'): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, LONG);
  const shown = await page.evaluate(() => performance.getEntriesByName('tycho:file-shown').length);
  await choose(page, file, way);
  await page.waitForFunction((shown) => performance.getEntriesByName('tycho:file-shown').length > shown, shown, { timeout: LONG });
  await waitProbe(page, `w.state === 'open' && w.name === ${JSON.stringify(nameOf(file))} && w.ingest !== 'loading'`);
  await settled(page);
}

let nextId = 1 << 22;
async function hand(page: Page, sql: string): Promise<string> {
  const said = await page.evaluate(([sql, id]) => (globalThis as G).__tychoBridge!.query(sql as string, id as number, { background: true }).then(() => 'it answered', String), [`SELECT error('read-hand:' || coalesce((${sql})::VARCHAR, '') || ':read-end')`, nextId++] as const);
  const value = /read-hand:([\s\S]*?):read-end/.exec(said)?.[1];
  if (value === undefined) throw new Error(`couldn't read by hand: ${said.slice(0, 300)}`);
  return value;
}
const schemas = async (page: Page) => (await hand(page, "SELECT string_agg(DISTINCT schema_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_csv'")).split(',').filter(Boolean);
async function nothingHeld(page: Page, check: Check, when: string, count = 1): Promise<void> {
  const held = await until(() => schemas(page), (held) => held.length === count, page);
  check(`${when}: ${count} schema of chunk tables`, held.length === count, held.join(', ') || 'none');
  const left = await until(() => page.evaluate(() => ({ books: (globalThis as G).__checkBooks!.size, names: [...(globalThis as G).__checkNames!] })), (left) => left.books === 0 && left.names.length === 0, page);
  check(`${when}: no worker of a workbook, and no chunk of one registered`, left.books === 0 && left.names.length === 0, `${left.books} workers, ${left.names.join(', ') || 'no names'}`);
}

/** What the table drew of row `row`, by its columns' names. */
async function rowAt(page: Page, row: number): Promise<Record<string, string | null>> {
  const seen = () => page.evaluate(() => (globalThis as G).__tychoTable!);
  const at = await seen();
  if (row < at.first || row >= at.end - 1) {
    await answerTo(page, `jump ${row + 1}`, LONG);
    await until(seen, (at) => at.first <= row && row < at.end && at.pending === 0, page);
  }
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  return page.evaluate((row) => {
    const g = globalThis as G;
    return Object.fromEntries((g.__tychoCells ?? []).filter((cell) => cell.row === row).map((cell) => [g.__tychoTableLayout!.columns[cell.column]?.name, cell.exact]));
  }, row);
}
async function facts(page: Page): Promise<Record<string, string>> {
  await page.click('#file-menu');
  await page.waitForSelector('[data-read-facts]', { timeout: STEP });
  const rows = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-read-facts] [data-fact]')].map((row) => [row.getAttribute('data-fact')!, row.querySelector('dd')!.textContent!.trim()])));
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-read-facts]', { state: 'detached', timeout: STEP });
  return rows;
}
const fetched = (page: Page) => page.evaluate(() => performance.getEntriesByType('resource').filter((entry) => /tycho_xlsx_bg/.test(entry.name)).length);

// ------------------------------------------------------------ the scenarios

const REFUSED = ['locked.xlsx', 'old.xls', 'cut-short.xlsx', 'not-a-workbook.xlsx', 'a-csv.xlsx'];
/** The rows of the longer workbooks where a column turns, an error is, or a value is late. */
const ROWS: Record<string, number[]> = {
  'turns.xlsx': [0, 8, 18, 28, 38, 118, 128, 139, 148, 149, 150, 151, 152, 153, 159],
  'mixed.xlsx': [0, 1498, 1499, 1500, 1501, 1502, 1999],
  'first-empty.xlsx': [0, 39, 40, 41, 59],
};
for (const program of ['google', 'libreoffice', 'numbers']) ROWS[`saved-mixed-${program}.xlsx`] = [0, 1499, 1500, 1501, 1502];

async function cases(page: Page, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, LONG);
  check('nothing reads a workbook before one is chosen', (await fetched(page)) === 0, `${await fetched(page)} fetched`);
  let cells = 0;
  for (const [at, name] of Object.keys(EXPECTED).filter((name) => !REFUSED.includes(name)).entries()) {
    await open(page, join(CASES, name), at % 2 ? 'drop' : 'pick');
    const want = tableOf(name);
    const view = await page.evaluate(() => (globalThis as G).__tychoView!);
    const by = (columns: { name: string; type: string }[]) => columns.map((column) => `${column.name} ${column.type}`).sort().join(', ');
    const rows = (await probe(page)).rows;
    if (rows !== want.rows.length || by(view.columns) !== by(want.columns)) check(`${name}: its rows and columns`, false, `${rows} rows of ${by(view.columns)}, for ${want.rows.length} of ${by(want.columns)}`);
    const misses: string[] = [];
    for (const row of ROWS[name] ?? want.rows.keys()) {
      const drawn = await rowAt(page, row);
      want.columns.forEach((column, x) => {
        if (!(column.name in drawn)) return void misses.push(`row ${row + 1} ${column.name}: not drawn`);
        cells++;
        const [got, wanted] = [drawn[column.name]!, want.rows[row]![x]!];
        // A cell with nothing in it is drawn as NULL's word.
        if (!same(got === 'NULL' && wanted === null ? null : got, wanted, column.type) && !(column.type === 'TIMESTAMP' && got === wanted?.replace(' 00:00:00', ''))) misses.push(`row ${row + 1} ${column.name}: ${JSON.stringify(got)}, for ${JSON.stringify(wanted)}`);
      });
    }
    if (misses.length) check(`${name}: its cells`, false, misses.slice(0, 5).join('; '));
    if (['title.xlsx', 'no-header.xlsx', 'sheets.xlsx'].includes(name)) {
      const read = await facts(page);
      const sheet = name === 'sheets.xlsx' ? 'Summary, 1 of 5' : 'Sheet1, the only one';
      const header = name === 'title.xlsx' ? '4 · 2 rows above it not shown' : want.header === null ? 'None' : `${want.header}`;
      check(`${name}: its facts`, read.Sheet === sheet && read['Header row'] === header, JSON.stringify(read));
    }
  }
  check('every cell drawn as written by hand', cells > 0, `${cells} cells of ${Object.keys(EXPECTED).length - REFUSED.length} workbooks`);
  check('its reader fetched once for them all', (await fetched(page)) === 1, `${await fetched(page)} times`);
  const kind = await page.evaluate(() => (globalThis as G).__tychoView!.source.kind);
  check('the view state says xlsx', kind === 'xlsx', kind);
  await nothingHeld(page, check, 'after the cases');
}

/** The refusals' files, written here or a test's, and what each must say. */
function refusals_(): [string, RegExp][] {
  const types = readFileSync(join(CASES, 'types.xlsx'));
  const copied = (from: string, name: string) => {
    copyFileSync(join(CASES, from), join(scratch, name));
    return join(scratch, name);
  };
  const huge = join(scratch, 'huge.xlsx');
  const fd = openSync(huge, 'w');
  ftruncateSync(fd, 1_200_000_000);
  closeSync(fd);
  writeFileSync(huge, types.subarray(0, 64), { flag: 'r+' });
  // Its directory says its strings are 2 GiB: refused by its word alone.
  const said = Buffer.from(types);
  const strings = said.lastIndexOf('xl/sharedStrings.xml');
  said.writeUInt32LE(2 ** 31, strings - 46 + 24);
  const other = /is a kind of workbook Tycho doesn't read\. Save it as \.xlsx from your spreadsheet app, then drop that file here\.$/;
  return [
    [join(CASES, 'locked.xlsx'), /^locked\.xlsx is protected by a password\. Save a copy without the password/],
    [copied('locked.xlsx', 'payroll.csv'), /^payroll\.csv is protected by a password/],
    [join(CASES, 'old.xls'), other],
    [copied('old.xls', 'budget.csv'), other],
    [write('budget.xlsb', types), other],
    [write('budget.ods', types), other],
    [write('binary.xlsx', zip([['xl/workbook.bin', '']])), other],
    [write('budget.xlsx.gz', gzipSync(types)), /is a compressed workbook\. Unzip it, then open the workbook inside\.$/],
    [join(CASES, 'not-a-workbook.xlsx'), /is named as a workbook and isn't one/],
    [join(CASES, 'a-csv.xlsx'), /is named as a workbook and isn't one/],
    [join(CASES, 'cut-short.xlsx'), /^cut-short\.xlsx ends early\. It may not have been downloaded whole\.$/],
    [write('nothing.xlsx', workbook([{ name: 'A', rows: [] }, { name: 'B', rows: [], state: 'hidden' }])), /^nothing\.xlsx has no sheet with a cell to read\.$/],
    [huge, /^huge\.xlsx is too large: Tycho reads a workbook whose file and text come to 1\.1 GB at most\./],
    [write('strings.xlsx', said), /^strings\.xlsx is too large/],
  ];
}

async function refusals(page: Page, check: Check): Promise<void> {
  await open(page, join(CASES, 'types.xlsx'));
  for (const [file, words] of refusals_()) {
    const name = nameOf(file);
    await choose(page, file, 'drop');
    const notice = await until(() => noticeOf(page), (text) => text.startsWith(name) && !/stays open/.test(text), page);
    const w = await probe(page);
    check(`${name}: refused in its words, the open file as it was`, words.test(notice) && w.state === 'open' && w.name === 'types.xlsx' && w.rows === 3, notice || `nothing said (${w.name})`);
  }
  await nothingHeld(page, check, 'after the refusals');
}

/** A zip that says less of its strings than they are: one of them runs on. */
async function lies(page: Page, check: Check): Promise<void> {
  const book = Buffer.from(zip(lying()));
  const at = book.lastIndexOf('xl/sharedStrings.xml');
  book.writeUInt32LE(100, at - 46 + 24);
  await open(page, join(CASES, 'types.xlsx'));
  await choose(page, write('lies.xlsx', book), 'drop');
  const notice = await until(() => noticeOf(page), (text) => text.startsWith('lies.xlsx') && !/stays open/.test(text), page, LONG);
  check('strings longer than the zip says end at a bound, the open file as it was', /^lies\.xlsx (couldn't be read: the browser ended|is damaged)/.test(notice) && (await probe(page)).rows === 3, notice || 'nothing said');
  await nothingHeld(page, check, 'after it');
}
function lying(): [string, string | Uint8Array][] {
  const main = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
  const office = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
  const pack = 'http://schemas.openxmlformats.org/package/2006/relationships';
  const text = Buffer.alloc(1_400_000_000, 'x');
  Buffer.from(`<sst xmlns="${main}"><si><t>`).copy(text);
  return [
    ['_rels/.rels', `<Relationships xmlns="${pack}"><Relationship Id="r1" Type="${office}/officeDocument" Target="xl/workbook.xml"/></Relationships>`],
    ['xl/workbook.xml', `<workbook xmlns="${main}" xmlns:r="${office}"><sheets><sheet name="S" sheetId="1" r:id="r1"/></sheets></workbook>`],
    ['xl/_rels/workbook.xml.rels', `<Relationships xmlns="${pack}"><Relationship Id="r1" Type="${office}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>`],
    ['xl/worksheets/sheet1.xml', `<worksheet xmlns="${main}"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row></sheetData></worksheet>`],
    ['xl/sharedStrings.xml', text],
  ];
}

async function unfetched(page: Page, check: Check): Promise<void> {
  const reader = /tycho_xlsx_bg/;
  await open(page, write('a.csv', Buffer.from('id,name\n1,one\n')));
  for (const [how, answer] of [['no network', 0], ['a 404', 404]] as const) {
    await page.route(reader, (route) => (answer ? route.fulfill({ status: answer }) : route.abort()));
    await choose(page, join(CASES, 'types.xlsx'), 'drop');
    const notice = await until(() => noticeOf(page), (text) => /couldn't fetch/.test(text), page);
    const w = await probe(page);
    check(`${how}: said, the open file as it was`, notice.startsWith("Tycho couldn't fetch what reads XLSX files. It is fetched the first time you open a workbook, and nothing answered.") && w.name === 'a.csv' && w.state === 'open', notice || 'nothing said');
    await page.unroute(reader);
    await choose(page, write('a.csv', Buffer.from('id,name\n1,one\n')), 'drop');
    await until(() => noticeOf(page), (text) => text === '', page);
  }
  await open(page, join(CASES, 'types.xlsx'));
  check('and once it answers the next drop opens', (await probe(page)).rows === 3, `${(await probe(page)).rows} rows`);
  await nothingHeld(page, check, 'after it');
}

async function held(page: Page, check: Check): Promise<void> {
  await waitMark(page, 'gpui:first-frame', 0, LONG);
  const locked = await page.evaluate(() => performance.getEntriesByName('tycho:engine-locked').length > 0);
  await choose(page, join(CASES, 'types.xlsx'), 'drop');
  await waitProbe(page, "w.state === 'open' && w.ingest !== 'loading'");
  await settled(page);
  check('one dropped before DuckDB is locked opens once it is', !locked && (await probe(page)).rows === 3, `${locked ? 'locked before the drop, ' : ''}${(await probe(page)).rows} rows`);
  await nothingHeld(page, check, 'after it');

  await page.evaluate(() => void ((globalThis as G).__checkMute = true));
  await choose(page, join(CASES, 'turns.xlsx'), 'drop');
  const listing = await until(() => page.evaluate(() => (globalThis as G).__checkBooks!.size), (books) => books === 1, page);
  // The next file's own worker, which sizes it as a workbook, is answered.
  await page.evaluate(() => void ((globalThis as G).__checkMute = false));
  await open(page, write('a.csv', Buffer.from('id,name\n1,one\n')));
  check('one given up as its sheets are listed: the file dropped after it opens', listing === 1 && (await probe(page)).rows === 1, `${listing} worker, then ${(await probe(page)).rows} rows`);
  await nothingHeld(page, check, 'after it');
}

async function linked(page: Page, check: Check): Promise<void> {
  await open(page, write('cities.csv', Buffer.from('city,country\nOslo,Norway\nLima,Peru\nRome,Italy\n')));
  await answerTo(page, 'filter city = Lima', LONG);
  await settled(page);
  await page.click('[data-share-open]');
  await page.click('#share [data-share=link]');
  const link = await until(() => page.evaluate(() => (globalThis as G).__checkCopied!.find((text) => text.includes('#view='))), Boolean, page);
  if (!link) return check('a link copied', false, 'none');
  const second = await page.context().newPage();
  await second.goto(`${url.href}${link.slice(link.indexOf('#'))}`);
  await second.waitForSelector('[data-link-block]', { timeout: STEP });
  const shown = () => second.evaluate(() => (globalThis as G & { __tychoTable?: { rows: number } }).__tychoTable?.rows ?? null);
  await open(second, join(CASES, 'text-only.xlsx'));
  const rows = await until(shown, (rows) => rows === 1, second);
  const block = await second.locator('[data-link-block]').count();
  check('the link\'s view opened over a workbook, and the link gone', rows === 1 && block === 0 && (await rowAt(second, 0)).city === 'Lima', `${rows} rows shown, ${block} blocks`);
  await open(second, write('others.csv', Buffer.from('city,country\nLima,Peru\nCusco,Peru\n')));
  const after = await until(shown, (rows) => rows === 2, second);
  check('a file dropped after opens plainly', after === 2, `${after} rows shown`);
  await nothingHeld(second, check, 'after it');
}

const FULL = 1_048_575;
const full = (name: string) => join(DROP, `full-${name}.xlsx`);
/** The full sheet dropped, its chunks slowed, some of its rows in. */
async function midLoad(page: Page): Promise<Probe> {
  await page.evaluate(() => void ((globalThis as G).__checkSlow = 150));
  await choose(page, full('10'), 'drop');
  await waitProbe(page, "w.name === 'full-10.xlsx' && w.ingest === 'loading' && w.rows > 60000");
  return probe(page);
}
const quick = (page: Page) => page.evaluate(() => void ((globalThis as G).__checkSlow = 0));
async function load(page: Page, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, LONG);
  await midLoad(page);
  const bar = (await page.locator('footer').last().innerText()).replace(/\s+/g, ' ');
  check('a percent while it loads', /loading [1-9]\d?% /.test(bar), bar.slice(0, 120));
  await open(page, join(CASES, 'types.xlsx'));
  await nothingHeld(page, check, 'another file opened mid-load');

  await midLoad(page);
  await page.evaluate(() => { for (const book of (globalThis as G).__checkBooks!) book.dispatchEvent(new ErrorEvent('error', { cancelable: true })); });
  await quick(page);
  await waitProbe(page, "w.ingest === 'stopped'");
  let w = await probe(page);
  const gone = await until(() => noticeOf(page), (text) => /ended what reads/.test(text), page);
  check('its worker dead mid-load: said, the rows before it kept, DuckDB up', /^Stopped reading after row [\d,]+: the browser ended what reads the sheet/.test(gone) && w.rows! > 60_000 && w.rows! < FULL && w.engine === 'ready', `${w.rows} rows; ${gone}`);
  await nothingHeld(page, check, 'after it');

  await midLoad(page);
  await page.evaluate(() => void ((globalThis as G).__checkFull = true));
  await waitProbe(page, "w.ingest === 'stopped'");
  await page.evaluate(() => void ((globalThis as G).__checkFull = false));
  w = await probe(page);
  const filled = await until(() => noticeOf(page), (text) => /limit/.test(text), page);
  check("DuckDB's limit met: the rows kept, in its words", /^Stopped reading after row [\d,]+: the rows so far take .* Tycho's limit for a file it reads in/.test(filled) && w.rows! > 60_000, `${w.rows} rows; ${filled}`);
  await nothingHeld(page, check, 'after it');
}

async function stops(page: Page, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, LONG);
  await midLoad(page);
  await page.evaluate(() => (globalThis as G).__tychoStopEngine!());
  const w = await until(() => probe(page), (w) => w.state !== 'open', page);
  await quick(page);
  check('DuckDB stopped mid-load: the file closes', w.state !== 'open', w.state);
  await page.click('#first [data-action=retry]');
  await waitProbe(page, "w.recovery === 'running' && w.engine === 'ready'");
  await nothingHeld(page, check, 'after it', 0);

  await open(page, full('10'));
  check('every row in', (await probe(page)).rows === FULL, `${(await probe(page)).rows}`);
  const { tables, loose } = await uncompressed((sql) => hand(page, sql));
  check('its tables stored compressed', loose.length === 0, loose.join(', ') || `${tables} read`);
  await page.evaluate(() => (globalThis as G).__tychoStopEngine!());
  await until(() => probe(page), (w) => w.recovery !== 'running', page);
  await waitProbe(page, "w.recovery === 'stopped' || w.recovery === 'closed' || (w.recovery === 'running' && w.engine === 'ready')");
  if ((await probe(page)).recovery === 'stopped') await page.click('[data-task-haze] [data-action=read-again]', { timeout: STEP });
  await waitProbe(page, "w.recovery === 'closed' || (w.recovery === 'running' && w.engine === 'ready')");
  await settled(page);
  const last = await rowAt(page, FULL - 1);
  check('DuckDB stopped after: the same sheet back, every row', (await probe(page)).rows === FULL && Object.keys(last).length > 0, `${(await probe(page)).rows} rows; ${JSON.stringify(last).slice(0, 120)}`);
  await nothingHeld(page, check, 'after it');
}

const run = promisify(execFile);
/** The largest of `browser`'s processes now, in MiB (macOS). */
async function largest(browser: string): Promise<number> {
  const { stdout } = await run('ps', ['-axo', 'pid=,command=']);
  const pids = stdout.split('\n').filter((line) => line.includes(`ms-playwright/${browser}`)).map((line) => line.trim().split(/\s+/)[0]!);
  const sizes = await Promise.all(pids.map((pid) => run('footprint', ['-p', pid, '-f', 'bytes']).then(({ stdout }) => Number(/Footprint: (\d+) B/.exec(stdout)?.[1] ?? 0) / 2 ** 20, () => 0)));
  return Math.max(0, ...sizes);
}
/** A digest of every column over the rows of `from`, each read as the kind
 *  the workbook was made with (`full-….columns`), whatever type holds it. */
const TYPE: Record<string, string> = { n: 'DOUBLE', f: 'DOUBLE', d: 'DATE', s: 'TIMESTAMP', h: 'TIME', b: 'BOOLEAN' };
const digest = (names: string[], letters: string, from: string) => `SELECT count(*) || ' ' || ${names.map((name, x) => `sum(hash("${name}"::${TYPE[letters[x]!] ?? 'VARCHAR'}))`).join(" || ' ' || ")} FROM ${from}`;
/** The workbook's rows as they were made, on native DuckDB. */
async function made(name: string): Promise<{ letters: string; want: string }> {
  const { DuckDBInstance } = await import('../data/node_modules/@duckdb/node-api/lib/index.js');
  const [letters, ...names] = readFileSync(join(DROP, `full-${name}.columns`), 'utf8').split('\n');
  const columns = names.map((_, x) => `'c${x}': '${TYPE[letters![x]!] ?? 'VARCHAR'}'`).join(', ');
  const native = await (await DuckDBInstance.create(':memory:')).connect();
  const from = `read_csv('${join(DROP, `full-${name}.csv`)}', header = false, auto_detect = false, delim = ',', quote = '"', escape = '"', new_line = '\\n', columns = {${columns}})`;
  const rows = (await native.runAndReadAll(digest(names.map((_, x) => `c${x}`), letters!, from))).getRows();
  return { letters: letters!, want: String(rows[0]![0]) };
}
async function fullSheets(page: Page, check: Check, browser: string): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, LONG);
  for (const name of files) {
    const before = await largest(browser);
    let [most, on] = [0, true];
    const watch = (async () => {
      while (on) {
        most = Math.max(most, await largest(browser));
        await page.waitForTimeout(200); // wait: poll
      }
    })();
    const from = Date.now();
    await choose(page, full(name), 'drop');
    await waitProbe(page, `w.state === 'open' && w.name === 'full-${name}.xlsx' && w.rows > 0`);
    const first = Date.now() - from;
    await waitProbe(page, "w.ingest !== 'loading'");
    const last = Date.now() - from;
    on = false;
    await watch;
    const w = await probe(page);
    const s = (ms: number) => (ms / 1000).toFixed(1);
    check(`full-${name}: every row`, w.rows === FULL && w.ingest === 'done', `first rows ${s(first)} s, last ${s(last)} s; the tab ${before.toFixed(0)} MiB before, ${most.toFixed(0)} at most; ${w.rows} rows`);
    await settled(page);
    const { letters, want } = await made(name);
    const names = await page.evaluate(() => (globalThis as G).__tychoView!.columns.map((column) => column.name));
    const tables = (await hand(page, "SELECT string_agg(schema_name || '.' || table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_csv'")).split(',');
    const got = await hand(page, digest(names, letters, `(${tables.map((table) => `SELECT ${names.map((column) => `"${column}"::VARCHAR AS "${column}"`).join(', ')} FROM tycho_csv.${table}`).join(' UNION ALL ')})`));
    check(`full-${name}: each the workbook's`, got === want, got === want ? `${tables.length} tables, by their digest` : `${got.slice(0, 200)}, for ${want.slice(0, 200)}`);
  }
}

/** The lines of the log's entry that opened the sheet shown, each as drawn. */
const said = (page: Page) => page.evaluate(() => [...document.querySelectorAll('[data-said]')].map((line) => line.querySelector('span')!.textContent!.replace(/\s+/g, ' ').trim() + (line.querySelector('button') ? ` [${line.querySelector('button')!.textContent}]` : '')));
const typesOf = (page: Page) => page.evaluate(() => Object.fromEntries(((globalThis as G).__tychoView?.columns ?? []).map((column) => [column.name, column.type])));
const editorOf = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector('[data-read-popup]');
    const text = (selector: string) => at?.querySelector(selector)?.textContent?.replace(/\s+/g, ' ').trim() ?? null;
    return { open: !!at, line: text('[data-line]'), cost: text('[data-read-cost]'), fault: text('[data-read-fault]'), all: at?.textContent?.replace(/\s+/g, ' ') ?? '', ready: at?.querySelector('[data-read-run]')?.getAttribute('aria-disabled') === 'false' };
  });
/** Runs `line` and waits for the read it starts to end; `opens`, for the
 *  sheet it opens in the shown one's place to be shown, and for the bar's
 *  answer to that. */
async function reads(page: Page, line: string, opens = false): Promise<string> {
  const shown = await page.evaluate(() => performance.getEntriesByName('tycho:file-shown').length);
  let answer = await answerTo(page, line, LONG);
  if (opens) {
    await page.waitForFunction((shown) => performance.getEntriesByName('tycho:file-shown').length > shown, shown, { timeout: LONG });
    answer = await until(() => page.evaluate(() => document.querySelector('[data-last-answer] [data-reply] > span')?.textContent ?? ''), (text) => /^Opened the sheet/.test(text), page);
  }
  await until(() => probe(page), (w) => w.recovery === 'running' && w.ingest !== 'loading', page, LONG);
  await settled(page);
  return answer;
}

async function saidOf(page: Page, check: Check): Promise<void> {
  await open(page, join(CASES, 'title.xlsx'));
  const above = "Columns are named from the sheet's row 4. 2 rows above it aren't shown, the first \"Regional sales report\".";
  let lines = await until(() => said(page), (lines) => lines.length > 0, page);
  check('title.xlsx: the rows above the header, in the entry', lines.length === 1 && lines[0] === `${above} [Read it differently…]`, JSON.stringify(lines));
  const notice = await until(() => noticeOf(page), (text) => text.length > 0, page);
  check('title.xlsx: and in the notice', notice === above, notice);
  const reply = await page.evaluate(() => document.querySelector('[data-command]')?.closest('li')?.textContent ?? '');
  check('its entry says which sheet opened', /Opened the sheet "Sheet1" · 4 rows · 3 columns/.test(reply.replace(/\s+/g, ' ')), reply.replace(/\s+/g, ' ').slice(0, 200));
  await page.click('[data-notice-button]');
  await page.waitForSelector('[data-read-popup] [data-read-header]', { timeout: STEP });
  const focused = await until(() => page.evaluate(() => document.activeElement?.hasAttribute('data-read-header') ?? false), Boolean, page);
  const editor = await editorOf(page);
  check("the notice's press opens the editor at the header's row", focused && /Row 4 holds: region, account, amount/.test(editor.all), editor.all.slice(0, 240));
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-read-popup]', { state: 'detached', timeout: STEP });

  const wants: [string, string[], Record<string, string>, RegExp | null][] = [
    ['mixed.xlsx', ['amount is text: 1 of its 2,000 cells isn\'t a number ("n/a", cell A1501). [Read it as numbers…]', 'due is text: 1 of its 2,000 cells isn\'t a date ("TBD", cell B1502). [Read it as dates…]'], { 'Text, not all of one kind': 'amount, due' }, null],
    ['types.xlsx', ['zip_number is text: its numbers are shown with zeros in front (00501).'], { 'Text, shown with zeros in front': 'zip_number' }, null],
    ['errors.xlsx', ['amount: 1 cell holds an error (#N/A), read as empty.'], { 'Errors, read as empty': 'amount: 1' }, null],
    ['hidden.xlsx', ['2 rows hidden in the workbook are shown.', 'cost is hidden in the workbook, and shown.'], { 'Hidden in the workbook, shown': '2 rows, cost' }, null],
    ['blank-row.xlsx', ['4 blank rows are left out.'], { 'Blank rows left out': '4' }, null],
    [
      'no-result.xlsx',
      ['sum is empty: its 5 formulas were saved with no result. Open the workbook in a spreadsheet app, save it, then drop it here again.', 'some: 1 formula was saved with no result, read as empty.'],
      { 'No saved result, read as empty': 'sum: 5 formulas, some: 1 formula' },
      /^"sum" is empty: its 5 formulas were saved with no result\. Open the workbook in a spreadsheet app, save it, then drop it here again\.$/,
    ],
    ['text-only.xlsx', [], {}, null],
  ];
  for (const [name, want, fact, noticed] of wants) {
    await open(page, join(CASES, name));
    lines = await until(() => said(page), (lines) => lines.length === want.length, page);
    check(`${name}: its entry's lines`, JSON.stringify(lines) === JSON.stringify(want), JSON.stringify(lines));
    const read = await facts(page);
    const facted = Object.entries(fact).every(([label, value]) => read[label] === value) && Object.keys(read).length === 2 + Object.keys(fact).length;
    check(`${name}: its facts`, facted, JSON.stringify(read));
    const notice = await until(() => noticeOf(page), (text) => (noticed ? noticed.test(text) : text === ''), page, 2_000);
    check(`${name}: its notice`, noticed ? noticed.test(notice) : notice === '', notice || 'none');
  }
  copyFileSync(join(CASES, 'types.xlsx'), join(scratch, 'orders.csv'));
  await open(page, join(scratch, 'orders.csv'));
  lines = await until(() => said(page), (lines) => lines.length === 2, page);
  check("a workbook under a CSV's name is said", lines[1] === '"orders.csv" holds a workbook, whatever its name says, and is read as XLSX.', JSON.stringify(lines));
  await nothingHeld(page, check, 'after what is said');
}

async function corrects(page: Page, check: Check): Promise<void> {
  await open(page, join(CASES, 'mixed.xlsx'));
  // The opening's line opens the editor with the column on "Read as dates".
  await page.click('[data-said] [data-read="as-dates"]');
  await page.waitForSelector('[data-read-popup]', { timeout: STEP });
  let editor = await until(() => editorOf(page), (editor) => editor.ready, page);
  check('the editor counts and quotes the strays before the press', editor.line === 'read due as dates' && /1 of the 2,000 cells of "due" isn't a date and will be empty: "TBD"\./.test(editor.all) && /^Reads the sheet again, about [\d.]+ s\.$/.test(editor.cost ?? ''), `${editor.line} · ${editor.cost} · ${editor.all.slice(0, 300)}`);
  await page.click('[data-read-run]');
  await until(() => typesOf(page), (types) => types.due === 'DATE', page, LONG);
  await settled(page);
  let row = await rowAt(page, 1500);
  let types = await typesOf(page);
  check('due as dates: a column of dates, its stray empty', types.due === 'DATE' && row.due === 'NULL' && (await rowAt(page, 0)).due === '2025-12-11', `${types.due}, row 1,501 ${row.due}`);
  let read = await facts(page);
  check('the facts say whose reading it is, and what it emptied', read['Read as dates by you'] === 'due · 1 cell empty ("TBD")' && read['Text, not all of one kind'] === 'amount', JSON.stringify(read));
  let lines = await said(page);
  check("the opening's lines are of the reading now", lines.length === 1 && lines[0]!.startsWith('amount is text'), JSON.stringify(lines));
  const entry = await page.evaluate(() => [...document.querySelectorAll('[data-read-line]')].map((line) => line.textContent));
  check("the read's entry says what it emptied", entry.some((line) => line === '"due" as dates: 1 cell isn\'t one ("TBD") and is empty.'), JSON.stringify(entry));
  // From the bar: numbers, text, found; and what is refused, with why.
  await reads(page, 'read amount as numbers');
  row = await rowAt(page, 1499);
  types = await typesOf(page);
  check('amount as numbers: its stray empty', types.amount === 'DOUBLE' && row.amount === 'NULL', `${types.amount}, row 1,500 ${row.amount}`);
  await reads(page, 'read amount as text, due as found');
  row = await rowAt(page, 1499);
  types = await typesOf(page);
  check('amount as text, due as found: every value as written', types.amount === 'VARCHAR' && types.due === 'VARCHAR' && row.amount === 'n/a' && (await rowAt(page, 1500)).due === 'TBD', JSON.stringify(types));
  for (const [line, why] of [
    ['read dates day first', /^A workbook stores a date as a date/],
    ['read numbers decimal comma', /^A workbook stores a number as a number/],
    ['read delimiter semicolon', /^A workbook has no delimiter/],
    ['read amount as dates', /^"amount" holds no date/],
    ['read seen as dates', /^"seen" holds dates already/],
    ['read header row 5000', /^The sheet's last row with a value is 2,001/],
  ] as const) {
    const answer = await answerTo(page, line, STEP);
    check(`${line}: refused with why`, why.test(answer), answer);
  }
  // `undo` of a read sets back what it changed.
  await reads(page, 'undo');
  types = await typesOf(page);
  check('undo brings the reading before back', types.amount === 'DOUBLE' && types.due === 'DATE', JSON.stringify(types));
  // The corrections hold across DuckDB's stop.
  await page.evaluate(() => (globalThis as G).__tychoStopEngine!());
  await waitProbe(page, "w.recovery !== 'running'", STEP).catch(() => undefined);
  await waitProbe(page, "w.state === 'open' && w.recovery === 'running' && w.rows === 2000");
  await settled(page);
  types = await typesOf(page);
  row = await rowAt(page, 1500);
  check("DuckDB stopped: the same sheet back, read as the visitor said", types.amount === 'DOUBLE' && types.due === 'DATE' && row.due === 'NULL', `${JSON.stringify(types)}, ${row.due}`);

  // The header's row: another, none, and one that names nothing.
  await open(page, join(CASES, 'title.xlsx'));
  await answerTo(page, 'group region', LONG);
  await page.click('#file-menu');
  await page.click('[data-read-open]');
  await page.waitForSelector('[data-read-popup] [data-read-header]', { timeout: STEP });
  await page.fill('[data-read-header]', '3');
  editor = await until(() => editorOf(page), (editor) => editor.fault !== null, page);
  check('a row that holds nothing is refused before the press', /^Row 3 holds nothing/.test(editor.fault ?? '') && !editor.ready && /That row holds nothing/.test(editor.all), `${editor.fault} · ${editor.all.slice(0, 200)}`);
  await page.fill('[data-read-header]', '5');
  editor = await until(() => editorOf(page), (editor) => editor.ready, page);
  check('another header row: what it holds, and what closes', editor.line === 'read header row 5' && /Row 5 holds: North, Ada Finch, 120\.5/.test(editor.all) && /^Reads the sheet anew, about [\d.]+ s\. This sheet's 2 views close; other sheets keep theirs\.$/.test(editor.cost ?? '') && /After the new header row is read/.test(editor.all), `${editor.line} · ${editor.cost}`);
  await page.click('[data-read-run]');
  await until(() => typesOf(page), (types) => 'North' in types, page, LONG);
  await settled(page);
  let w = await probe(page);
  read = await facts(page);
  check('read under row 5: its columns, its rows, and whose row it is', w.rows === 3 && read['Header row'] === '5 · 3 rows above it not shown · by you', `${w.rows} rows, ${JSON.stringify(read)}`);
  const views = await page.evaluate(() => [...document.querySelectorAll('[data-view-name]')].map((name) => name.textContent));
  check("a new header row closes the sheet's views", views.length === 1, JSON.stringify(views));
  await reads(page, 'read header none', true);
  w = await probe(page);
  types = await typesOf(page);
  check('with no header every row is data', w.rows === 7 && 'column0' in types, `${w.rows} rows, ${Object.keys(types).join(', ')}`);
  const none = await answerTo(page, 'undo', STEP);
  check("undo doesn't cross a new header row", /Nothing to undo on this sheet/.test(none), none);
  await reads(page, 'read as found', true);
  w = await probe(page);
  check('as found: the row the rule finds again', w.rows === 4 && 'region' in (await typesOf(page)), `${w.rows} rows`);
  // A row past what the start read, that holds nothing: refused once it is
  // read, under its command and in the notice, the sheet shown as it was.
  const gap = write('gap.xlsx', workbook([{ name: 'Sheet1', rows: [['id', 'name'], ...Array.from({ length: 120 }, (_, at) => (at === 88 ? null : [at + 1, `n${at + 1}`]))] }]));
  await open(page, gap);
  const before = (await probe(page)).rows;
  await page.evaluate((line) => void (globalThis as { __tychoCommand?: (text: string) => number }).__tychoCommand!(line), 'read header row 90');
  const refusal = 'gap.xlsx: row 90 of the sheet "Sheet1" holds nothing, so it can\'t name the columns.';
  const answered = await until(() => page.evaluate(() => document.querySelector('[data-last-answer] [data-reply] > span')?.textContent ?? ''), (text) => text === refusal, page);
  const noticed = await until(() => noticeOf(page), (text) => text === refusal, page);
  w = await probe(page);
  check('a header row that turns out empty is refused under its command, the sheet as it was', answered === refusal && noticed === refusal && w.rows === before && w.state === 'open', `${answered} · ${noticed} · ${w.rows} rows`);
  await nothingHeld(page, check, 'after the corrections');
}

async function sheets(page: Page, check: Check): Promise<void> {
  await open(page, join(CASES, 'sheets.xlsx'));
  const control = page.locator('[data-sheet-control]:visible');
  check('the sheet is beside the file\'s name', (await control.innerText()).trim() === 'Summary', await control.innerText());
  await control.click();
  await page.waitForSelector('[data-sheets]', { timeout: STEP });
  const listed = await page.evaluate(() => [...document.querySelectorAll('[data-sheets] [data-sheet]')].map((row) => `${row.getAttribute('data-sheet')}|${row.querySelector('span:last-child')?.textContent ?? ''}|${row.getAttribute('aria-checked')}|${row.hasAttribute('data-disabled') || (row as HTMLButtonElement).disabled === true}`));
  check("the list: the workbook's order, a hidden one marked, one with no cell not pressable", JSON.stringify(listed) === JSON.stringify(['Summary||true|false', "Q1 & Q2's||false|false", '売上||false|false', 'Lookup|hidden in the workbook|false|false', 'Config|hidden in the workbook|false|false', 'Notes|no cells|false|true']), JSON.stringify(listed));
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-sheets]', { state: 'detached', timeout: STEP });
  // Views on this sheet, then another sheet by a press.
  const before = await page.evaluate(() => (globalThis as G).__tychoWorkbench!.rows);
  await answerTo(page, 'group what', LONG);
  await settled(page);
  const shown = await page.evaluate(() => performance.getEntriesByName('tycho:file-shown').length);
  await control.click();
  await page.click(`[data-sheets] [data-sheet="Q1 & Q2's"]`);
  await page.waitForFunction((shown) => performance.getEntriesByName('tycho:file-shown').length > shown, shown, { timeout: LONG });
  await waitProbe(page, "w.state === 'open' && w.ingest !== 'loading'");
  await until(() => control.innerText(), (text) => text.trim() === "Q1 & Q2's", page);
  await settled(page);
  let row = await rowAt(page, 0);
  check('another sheet by a press: its rows', row.what === 'two quarters', JSON.stringify(row));
  let read = await facts(page);
  check('its facts say which', read.Sheet === "Q1 & Q2's, 2 of 5", JSON.stringify(read));
  await control.click();
  await page.waitForSelector('[data-sheets]', { timeout: STEP });
  const counted = await page.evaluate(() => document.querySelector('[data-sheets] [data-sheet="Summary"] span:last-child')?.textContent ?? '');
  check("the sheet left has its views counted", counted === '2 views', counted);
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-sheets]', { state: 'detached', timeout: STEP });
  const stops = await answerTo(page, 'undo', STEP);
  check('undo stops at the switch, and says so', /Nothing to undo on this sheet/.test(stops), stops);
  // By the bar, a hidden one; then back, its views as they were left.
  let answer = await reads(page, 'read sheet Lookup', true);
  row = await rowAt(page, 0);
  check('read sheet: a hidden one opens by its name', row.what === 'hidden' && answer === 'Opened the sheet "Lookup", 4 of 5.', `${answer} · ${JSON.stringify(row)}`);
  for (const [line, why] of [
    ['read sheet Notes', /^"Notes" has no cell to read\.$/],
    ['read sheet Lookup', /^"Lookup" is the sheet open now\.$/],
    ['read sheet April', /^No sheet named "April"\. The workbook's sheets: "Summary", "Q1 & Q2's", "売上", "Lookup", "Config"\.$/],
  ] as const) {
    answer = await answerTo(page, line, STEP);
    check(`${line}: refused`, why.test(answer), answer);
  }
  await reads(page, 'read sheet "Summary"', true);
  const names = await until(() => page.evaluate(() => [...document.querySelectorAll('[data-view-name]')].map((name) => name.textContent)), (names) => names.length >= 2, page, 5_000);
  const front = await page.evaluate(() => (globalThis as G).__tychoView?.columns.map((column) => column.name) ?? []);
  check('back on the first sheet: its views as it was left, the grouping in front', names.length === 2 && front.includes('count') && before !== null, `views ${JSON.stringify(names)}, in front ${front.join(', ')}`);
  const log = await page.evaluate(() => [...document.querySelectorAll('[data-command]')].map((line) => line.textContent));
  check('the log goes on across the switches', log.some((line) => line === 'read sheet "Lookup"') && log.some((line) => /^open /.test(line ?? '')), JSON.stringify(log.slice(0, 12)));
  // One sheet with cells: nothing beside the name.
  await open(page, join(CASES, 'chart-sheet.xlsx'));
  check('a workbook of one sheet with cells has no control', (await page.locator('[data-sheet-control]:visible').count()) === 0, 'drawn');
  await nothingHeld(page, check, 'after the sheets');
}


/** A workbook as a team keeps one: Orders under a line of title, a cell of
 *  each column that isn't of its kind, and March. `without` a sheet, or with
 *  its rows `short`, as next month's may be. */
const budget = (folder: string, o: { without?: string; short?: boolean } = {}) => {
  const rows = (o.short ? ['North'] : ['North', 'South', 'North', 'West', 'North']).map((region, y) => [region, y === 3 ? 'TBD' : num(46_000 + y, 'date'), y === 1 ? error('#N/A') : (y + 1) * 10]);
  const sheets = [
    { name: 'Orders', rows: [...(o.short ? [] : [['Budget, all regions'], null]), ['region', 'due', 'amount'], ...rows] },
    { name: 'March', rows: [['region', 'units'], ['North', 4], ['South', 7], ['East', 9]] },
    { name: 'Notes', rows: [['note'], ['plain']] },
  ];
  mkdirSync(join(scratch, folder), { recursive: true });
  return write(`${folder}/budget.xlsx`, workbook(sheets.filter((sheet) => sheet.name !== o.without)));
};
const KEY = 'tycho:views:workbook:budget.xlsx';
interface KeptEntry { v: number; kind: string; front?: string; views: { v: number; id: string; name?: string; source: { sheet: string; read?: { header?: number; as_dates?: string[] } }; filters?: unknown }[]; closed?: unknown[] }
const keptEntry = (page: Page) => page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? 'null') as KeptEntry | null, KEY);
const sheetOf = async (page: Page) => (await page.locator('[data-sheet-control]:visible').innerText({ timeout: STEP })).trim();
// A number a new view takes is drawn apart from its name, and is in the name of one brought back.
const viewNames = (page: Page) => page.evaluate(() => [...document.querySelectorAll('[data-view-name]')].map((name) => (name.textContent ?? '').replace(/(\S)\s*(\d+)$/, '$1 $2')));
const shownRows = (page: Page) => page.evaluate(() => (globalThis as { __tychoTable?: { rows: number } }).__tychoTable?.rows ?? null);
const typeOf = async (page: Page, column: string) => (await typesOf(page))[column];
/** What the sheets' list says beside each. */
async function sheetNotes(page: Page): Promise<Record<string, string>> {
  await page.click('[data-sheet-control]:visible');
  await page.waitForSelector('[data-sheets]', { timeout: STEP });
  const notes = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('[data-sheets] [data-sheet]')].map((row) => [row.getAttribute('data-sheet')!, row.querySelector('span:last-child')?.textContent ?? ''])));
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-sheets]', { state: 'detached', timeout: STEP });
  return notes;
}
/** The workbook dropped on a page of its own beside `page`. */
async function beside(page: Page, file: string, hash = ''): Promise<Page> {
  const other = await page.context().newPage();
  await other.goto(`${url.href}${hash}`);
  await open(other, file);
  return other;
}
const logged = (page: Page) => page.evaluate(() => document.querySelector('#log')?.textContent?.replace(/\s+/g, ' ') ?? '');

async function keptSheets(page: Page, check: Check): Promise<void> {
  const file = budget('this');
  await open(page, file);
  await answerTo(page, 'filter region = North', LONG);
  await reads(page, 'read due as dates');
  await answerTo(page, 'group region', LONG);
  await settled(page);
  // A pivot with a filter on a column its values make, left and come back to.
  await page.locator('[data-view-name]').first().click();
  await answerTo(page, 'group due across region', LONG);
  await settled(page);
  await answerTo(page, 'filter North > 0', LONG);
  await settled(page);
  const pivot = await shownRows(page);
  await reads(page, 'read sheet March', true);
  await reads(page, 'read sheet Orders', true);
  const back = await until(() => shownRows(page), (rows) => rows === pivot, page);
  const filters = await page.evaluate(() => JSON.stringify((globalThis as { __tychoView?: { filters?: unknown } }).__tychoView?.filters ?? null));
  check("a pivot left with its sheet comes back with its filter on a value's column", pivot === 3 && back === pivot && filters.includes('North'), `${back} of ${pivot} groups, ${filters}`);
  const row = page.locator('#views li[data-view]', { hasText: 'across' });
  await row.hover();
  // WebKit can take a press before its hover lands: two frames first
  // (`.claude/rules/perf-harness.md`, "What every app's scripts meet").
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await row.locator('[data-view-menu]').click();
  await page.waitForSelector('[data-row-menu][data-open]', { timeout: STEP });
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Close' }).first().click();
  await until(() => viewNames(page), (names) => names.length === 2, page);
  await page.locator('[data-view-name]').nth(1).click();
  await settled(page);
  await reads(page, 'read sheet March', true);
  await answerTo(page, 'filter units > 5', LONG);
  await settled(page);
  await page.click('[data-keep-switch]');
  const kept = await until(() => keptEntry(page), (entry) => entry?.views.length === 3, page);
  const of = (entry: KeptEntry | null) => (entry?.views ?? []).map((view) => view.source.sheet).sort().join();
  check('the switch keeps every sheet\'s views as one entry, each naming its sheet', kept?.v === 2 && kept.kind === 'xlsx' && of(kept) === 'March,Orders,Orders', JSON.stringify(kept?.views.map((view) => [view.v, view.id, view.name, view.source])));
  check('All rows of each sheet has an id of its own', new Set(kept?.views.map((view) => view.id)).size === 3 && kept!.views.filter((view) => view.id.startsWith('all-')).length === 2, JSON.stringify(kept?.views.map((view) => view.id)));

  // Another visit: at the sheet last in front, then the other's.
  const again = await beside(page, file);
  let rows = await until(() => shownRows(again), (rows) => rows === 2, again);
  check('opened again at the sheet last in front, its view as it was', (await sheetOf(again)) === 'March' && rows === 2, `${await sheetOf(again)}, ${rows} rows`);
  const notes = await sheetNotes(again);
  check("the other sheet's kept views are counted in the list", notes.Orders === '2 views', JSON.stringify(notes));
  await reads(again, 'read sheet Orders', true);
  let names = await until(() => viewNames(again), (names) => names.length === 2, again);
  check('pressed, its views come back, read as they were', names.length === 2 && (await typeOf(again, 'region')) !== undefined, JSON.stringify(names));
  await again.locator('[data-view-name]').first().click();
  rows = await until(() => shownRows(again), (rows) => rows === 3, again);
  check('its All rows filtered, and due read as dates', rows === 3 && (await typeOf(again, 'due')) === 'DATE', `${rows} rows, due ${await typeOf(again, 'due')}`);

  // A tab on each sheet: neither closes the other's, and each adds its own.
  const made = (await newView(again)).at(-1)!;
  const after = await until(() => keptEntry(again), (entry) => entry?.views.length === 4, again);
  check('a view made on one sheet is kept beside the other sheet\'s', of(after) === 'March,Orders,Orders,Orders' && !after?.closed?.length, `${of(after)}, ${after?.closed?.length ?? 0} closed`);
  const heard = await until(() => sheetNotes(page), (notes) => notes.Orders === '3 views', page);
  check('the tab on March counts it and shows its own sheet still', heard.Orders === '3 views' && (await sheetOf(page)) === 'March' && (await viewNames(page)).length === 1, `${JSON.stringify(heard)}, ${JSON.stringify(await viewNames(page))}`);
  await answerTo(page, 'filter region = East', LONG);
  await settled(page);
  const both = await until(() => keptEntry(page), (entry) => JSON.stringify(entry?.views.find((view) => view.source.sheet === 'March')).includes('East'), page);
  check('a change on March leaves the views of Orders kept', of(both) === 'March,Orders,Orders,Orders' && !both?.closed?.length, `${of(both)}, ${both?.closed?.length ?? 0} closed`);
  await reads(page, 'read sheet Orders', true);
  names = await until(() => viewNames(page), (names) => names.length === 3, page);
  check('the view the other tab made is there as its sheet is opened', names.includes(made), JSON.stringify(names));
  // A new header's row closes that sheet's views alone.
  await reads(page, 'read header row 1', true);
  const anew = await until(() => keptEntry(page), (entry) => entry?.views.length === 2, page);
  check("another header's row closes that sheet's views, and is kept", of(anew) === 'March,Orders' && anew?.views.find((view) => view.source.sheet === 'Orders')?.source.read?.header === 1, JSON.stringify(anew?.views.map((view) => view.source)));
  await reads(page, 'read header row 3', true);
  await until(() => keptEntry(page), (entry) => entry?.views.find((view) => view.source.sheet === 'Orders')?.source.read?.header === 3, page);
  await again.close();

  // The same name next month: no March, and nothing in row 3 of Orders.
  await reads(page, 'read sheet March', true);
  await newView(page);
  await until(() => keptEntry(page), (entry) => entry?.views.length === 3, page);
  const less = await beside(page, budget('next', { without: 'March', short: true }));
  const log = await until(() => logged(less), (log) => /isn't in this file/.test(log), less);
  const notice = await until(() => noticeOf(less), (notice) => /isn't open/.test(notice), less);
  check('a file without the sheet opens at another, and the log says so', (await sheetOf(less)) === 'Orders' && /The sheet "March" isn't in this file/.test(log), `${await sheetOf(less)} · ${log.slice(0, 300)}`);
  check("the sheet's view is said, and can be forgotten", /^The kept view ".+" isn't open\. This file doesn't have the sheet "March", or it has no cells\.$/.test(notice), notice);
  check("a header's row that holds nothing is found again, never a refusal", /Row 3 of the sheet "Orders" holds nothing in this file/.test(log) && (await facts(less))['Header row']?.startsWith('1') === true, `${JSON.stringify(await facts(less))}`);
  await less.click('[data-notice-button]');
  const forgot = await until(() => keptEntry(less), (entry) => entry?.views.length === 2, less);
  check('"Forget it" forgets that view alone', of(forgot) === 'March,Orders' && forgot?.closed?.length !== 0, `${of(forgot)}`);
  // Off, nothing of the workbook stays.
  await less.click('[data-keep-switch]');
  const off = await until(() => keptEntry(less), (entry) => entry === null, less);
  check('the switch off forgets every sheet\'s', off === null, JSON.stringify(off)?.slice(0, 200) ?? 'nothing');
  await nothingHeld(less, check, 'after the kept views');
}
/** "New view of all rows" pressed: the names then. */
async function newView(page: Page): Promise<string[]> {
  const count = (await viewNames(page)).length;
  await page.locator('[data-new-view]:visible').click();
  await page.locator('[data-plus-menu] [role=menuitem]').nth(3).click();
  const names = await until(() => viewNames(page), (names) => names.length === count + 1, page);
  await settled(page);
  return names;
}

/** Share's Copy link: the link, and what its line says once it's copied. */
async function linkOf(page: Page): Promise<{ hash: string; line: string }> {
  const before = await page.evaluate(() => (globalThis as G).__checkCopied!.length);
  await page.click('[data-share-open]');
  await page.click('#share [data-share=link]');
  const link = await until(() => page.evaluate((before) => (globalThis as G).__checkCopied![before], before), Boolean, page);
  const line = await page.locator('#share [data-share=link]').innerText();
  await page.keyboard.press('Escape');
  return { hash: link?.slice(link.indexOf('#')) ?? '', line: line.replace(/\s+/g, ' ') };
}
async function links(page: Page, check: Check): Promise<void> {
  const file = budget('this');
  await open(page, file);
  await reads(page, 'read sheet March', true);
  await answerTo(page, 'filter units > 5', LONG);
  await settled(page);
  const { hash, line } = await linkOf(page);
  check("a sheet's view has a link, which says what it holds", hash.startsWith('#view=') && /and the file's and the sheet's names\. Never the file\./.test(line), line);

  const followed = await page.context().newPage();
  await followed.goto(`${url.href}${hash}`);
  await followed.waitForSelector('[data-link-block]', { timeout: STEP });
  const block = (await followed.locator('[data-link-block]').innerText()).replace(/\s+/g, ' ');
  check('the first screen names the sheet', /budget\.xlsx, its sheet "March": choose that file/.test(block), block);
  await open(followed, file);
  let rows = await until(() => shownRows(followed), (rows) => rows === 2, followed);
  let names = await until(() => viewNames(followed), (names) => names.length === 2, followed);
  check('its file opens at that sheet, the view in front', (await sheetOf(followed)) === 'March' && rows === 2 && names.length === 2, `${await sheetOf(followed)}, ${rows} rows, ${JSON.stringify(names)}`);

  // Over the workbook open on another sheet.
  const over = await beside(page, file);
  check('opened plainly, it is on its first sheet', (await sheetOf(over)) === 'Orders', await sheetOf(over));
  await over.evaluate((hash) => void (location.hash = hash), hash);
  const offer = await until(() => noticeOf(over), (notice) => /is of the sheet/.test(notice), over);
  const button = (await over.locator('[data-notice-button]').innerText()).trim();
  check('over another sheet it is offered, never applied', /^The link's view ".+" is of the sheet "March"\.$/.test(offer) && button === 'Open it there' && (await sheetOf(over)) === 'Orders', `${offer} [${button}]`);
  const shown = await over.evaluate(() => performance.getEntriesByName('tycho:file-shown').length);
  await over.click('[data-notice-button]');
  await over.waitForFunction((shown) => performance.getEntriesByName('tycho:file-shown').length > shown, shown, { timeout: LONG });
  await waitProbe(over, "w.state === 'open' && w.ingest !== 'loading'");
  rows = await until(() => shownRows(over), (rows) => rows === 2, over);
  names = await until(() => viewNames(over), (names) => names.length === 2, over);
  check('"Open it there" opens the sheet with the view in front', (await sheetOf(over)) === 'March' && rows === 2 && names.length === 2, `${await sheetOf(over)}, ${rows} rows, ${JSON.stringify(names)}`);
  check('the link leaves the address', (await until(() => over.evaluate(() => location.hash), (hash) => !hash.includes('view='), over)).includes('view=') === false, await over.evaluate(() => location.hash));

  // A workbook without the sheet: open without the view, and said; over one
  // open, said with nothing to press.
  const less = budget('next', { without: 'March' });
  const lacks = await beside(page, less, hash);
  let notice = await until(() => noticeOf(lacks), (notice) => /no cells on a sheet of that name/.test(notice), lacks);
  check('a workbook without the sheet opens without the view, and says so', /is of the sheet "March", and budget\.xlsx has no cells on a sheet of that name\. It's open as All rows\./.test(notice) && (await viewNames(lacks)).length === 1, notice);
  await lacks.evaluate(() => void (location.hash = ''));
  await lacks.evaluate((hash) => void (location.hash = hash), hash);
  notice = await until(() => noticeOf(lacks), (notice) => /of that name\.$/.test(notice), lacks);
  check('over it open, the same is said, with no press', /of that name\.$/.test(notice) && (await lacks.locator('[data-notice-button]').count()) === 0, notice);

  // Another header's row rides in the link.
  await reads(page, 'read header none', true);
  const none = await linkOf(page);
  const headless = await beside(page, file, none.hash);
  const columns = await headless.evaluate(() => (globalThis as G).__tychoView!.columns.map((column) => column.name));
  check("the header's row comes with the link", (await sheetOf(headless)) === 'March' && columns.join() === 'column0,column1', `${await sheetOf(headless)}: ${columns.join()}`);
  await nothingHeld(headless, check, 'after the links');
}

const columnsOf = (page: Page) => page.evaluate(() => (globalThis as G).__tychoView!.columns.map((column) => column.name).join());
async function rereads(page: Page, check: Check): Promise<void> {
  const file = budget('this');
  await open(page, file);
  await page.click('[data-keep-switch]');
  await reads(page, 'read header row 1', true);
  await reads(page, 'read header row 3', true);
  await reads(page, 'read sheet March', true);
  await until(() => keptEntry(page), (entry) => entry?.views.some((view) => view.source.read?.header === 3) === true && entry.views.length === 2, page);
  // Next month's: March is there, and Orders has two rows, so nothing in row 3.
  const short = budget('next', { short: true });
  let next = await beside(page, short);
  check('next month\'s file opens at the sheet last in front', (await sheetOf(next)) === 'March', await sheetOf(next));
  await reads(next, 'read sheet Orders', true);
  const gone = /Row 3 of the sheet "Orders" holds nothing in this file/;
  check("a kept header's row that holds nothing is found again as its sheet is pressed", (await sheetOf(next)) === 'Orders' && gone.test(await logged(next)) && (await columnsOf(next)) === 'region,due,amount', `${await sheetOf(next)}: ${await columnsOf(next)}`);
  const row = await answerTo(next, 'read header row 9', LONG);
  check('one asked for now is refused still', /so row 9 can't name the columns/.test(row), row);
  await until(() => keptEntry(next), (entry) => entry?.views.every((view) => !view.source.read) === true, next);
  await next.close();
  next = await beside(page, short);
  check('said once: the next visit reads it as it was found', (await sheetOf(next)) === 'Orders' && !gone.test(await logged(next)), `${await sheetOf(next)}`);

  // Left here, then read under another header's row, with a view, there.
  await reads(next, 'read sheet March', true);
  await reads(page, 'read sheet Orders', true);
  await reads(page, 'read header none', true);
  const made = (await newView(page)).at(-1)!;
  await until(() => keptEntry(next), (entry) => entry?.views.some((view) => view.source.read?.header === 0) === true && entry.views.length === 3, next);
  await until(() => sheetNotes(next), (notes) => notes.Orders === '2 views', next);
  await reads(next, 'read sheet Orders', true);
  const names = await until(() => viewNames(next), (names) => names.length === 2, next);
  check("a sheet left opens as the other tab read it since, with that tab's view", (await columnsOf(next)) === 'column0,column1,column2' && names.includes(made) && !/isn't open/.test(await noticeOf(next)), `${await columnsOf(next)}, ${JSON.stringify(names)}, ${await noticeOf(next)}`);
  await next.click('[data-keep-switch]');
  await until(() => keptEntry(next), (entry) => entry === null, next);
  await next.close();

  // A link's header's row, followed to a file kept under the one found; the
  // first tab on another file, or it would keep its own views of this one.
  await open(page, join(CASES, 'text-only.xlsx'));
  const linker = await beside(page, file);
  await reads(linker, 'read header none', true);
  await answerTo(linker, 'filter column0 = North', LONG);
  await settled(linker);
  const { hash } = await linkOf(linker);
  await linker.close();
  let kept = await beside(page, file);
  await kept.click('[data-keep-switch]');
  await until(() => keptEntry(kept), (entry) => entry?.views.length === 1, kept);
  await kept.close();
  kept = await beside(page, file, hash);
  await until(() => viewNames(kept), (names) => names.length === 2, kept);
  await until(() => keptEntry(kept), (entry) => entry?.views.length === 2, kept);
  await kept.close();
  kept = await beside(page, file);
  const back = await until(() => viewNames(kept), (names) => names.length === 2, kept);
  check("a link's header's row is kept with its view", (await columnsOf(kept)) === 'column0,column1,column2' && back.length === 2 && !/isn't open/.test(await noticeOf(kept)), `${await columnsOf(kept)}, ${JSON.stringify(back)}, ${await noticeOf(kept)}`);
  await kept.close();

  // A view made in one tab while another still loads the sheet.
  const text = 'a text long enough to fill a piece of the sheet, and another '.repeat(3);
  const long = write('long.xlsx', workbook([{ name: 'Long', rows: [['id', 'text'], ...Array.from({ length: 30_000 }, (_, y) => [y, `${text}${y}`])] }, { name: 'March', rows: [['id'], [1]] }]));
  await open(page, long);
  await page.click('[data-keep-switch]');
  await until(() => page.evaluate(() => localStorage.getItem('tycho:views:workbook:long.xlsx')), Boolean, page);
  const loading = await page.context().newPage();
  await loading.goto(url.href);
  await waitMark(loading, 'tycho:engine-locked', 0, LONG);
  await loading.evaluate(() => void ((globalThis as G).__checkSlow = 1_200));
  await choose(loading, long, 'drop');
  await waitProbe(loading, "w.state === 'open' && w.ingest === 'loading'");
  await newView(page);
  const heard = await until(() => loading.evaluate(() => JSON.parse(localStorage.getItem('tycho:views:workbook:long.xlsx')!).views.length as number), (count) => count === 2, loading);
  const still = (await probe(loading)).ingest;
  await loading.evaluate(() => void ((globalThis as G).__checkSlow = 0));
  await waitProbe(loading, "w.ingest !== 'loading'");
  const both = await until(() => viewNames(loading), (names) => names.length === 2, loading);
  check('a view another tab makes while the sheet loads is there once it is read', heard === 2 && still === 'loading' && both.length === 2, `${heard} kept while ${still}, then ${JSON.stringify(both)}`);
  await nothingHeld(loading, check, 'after the readings');
}

async function saves(page: Page, check: Check): Promise<void> {
  await page.evaluate(() => Object.defineProperty(globalThis, 'showSaveFilePicker', { value: undefined, configurable: true }));
  await open(page, budget('this'));
  await reads(page, 'read due as dates');
  const save = async (line: string) => {
    const [download] = await Promise.all([page.waitForEvent('download', { timeout: LONG }), answerTo(page, line, LONG)]);
    const entry = await until(() => logged(page), (log) => log.includes(`Sent "${download.suggestedFilename()}"`), page);
    return { name: download.suggestedFilename(), text: readFileSync((await download.path())!, 'utf8'), entry };
  };
  const due = '"due": 1 cell of the file was read as empty ("TBD")';
  const amount = '"amount": 1 cell of the file was read as empty (#N/A)';
  let saved = await save('export csv');
  check("the file is named after its sheet", /^budget-orders-all-rows-.*\.csv$/.test(saved.name), saved.name);
  check('its entry says what was read as empty, a line a column', saved.entry.includes(due) && saved.entry.includes(amount), saved.entry.slice(-400));
  check('and the file holds those cells empty', /West,,40/.test(saved.text) && /South,2025-12-10,\r?\n|South,[0-9-]+,\r?\n/.test(saved.text), saved.text);
  await answerTo(page, 'hide due', LONG);
  await settled(page);
  const before = (await logged(page)).split(due).length;
  saved = await save('export jsonl');
  const log = await logged(page);
  check('a column left out is not said, in any format', /\.jsonl$/.test(saved.name) && before === 2 && log.split(due).length === 2 && log.split(amount).length === 3, `${saved.name}: due ${log.split(due).length - 1} time(s), amount ${log.split(amount).length - 1}`);

  await page.click('[data-share-open]');
  const item = (await page.locator('#share [data-share=sql]').innerText()).replace(/\s+/g, ' ');
  check('Copy as SQL says the step it needs first', item.includes('One SELECT over a Parquet file of this sheet, which you export first.'), item);
  const copies = await page.evaluate(() => (globalThis as G).__checkCopied!.length);
  await page.click('#share [data-share=sql]');
  const sql = (await until(() => page.evaluate((copies) => (globalThis as G).__checkCopied![copies], copies), Boolean, page)) ?? '';
  const lines = sql.split('\n');
  check('the SQL: its comment, then one SELECT over that file', lines.length === 3 && lines[0] === '-- This reads a Parquet file of the sheet "Orders" of "budget.xlsx", which you export first.' && lines[1]!.endsWith('Name that file budget-orders.parquet.') && lines[2]!.startsWith('SELECT "region", "amount" FROM read_parquet(\'budget-orders.parquet\')'), sql);
  await page.keyboard.press('Escape');
  await nothingHeld(page, check, 'after the exports');
}

async function asked(page: Page, check: Check): Promise<void> {
  await page.evaluate(() => Object.defineProperty(globalThis, 'showSaveFilePicker', { value: undefined, configurable: true }));
  await open(page, join(CASES, 'sheets.xlsx'));
  const control = page.locator('[data-sheet-control]:visible');
  const hold = (held: boolean) => page.evaluate((held) => void ((globalThis as G).__checkHeld = held), held);
  const send = (line: string) => page.evaluate((line) => void (globalThis as { __tychoCommand?: (text: string) => number }).__tychoCommand!(line), line);
  /** What the log says under its newest `line`. */
  const under = (line: string) => page.evaluate((line) => [...document.querySelectorAll('[data-last-answer]')].filter((at) => at.querySelector('[data-command]')?.textContent === line).map((at) => at.querySelector('[data-reply] > span')?.textContent ?? '').at(-1) ?? '', line);
  /** `sheet` asked for under an export whose `COPY` is held, its question up. */
  const ask = async (sheet: string) => {
    await hold(true);
    await send('export csv');
    await page.waitForFunction(() => ((globalThis as { __tychoViews?: { tasks: { kind: string; running: boolean }[] } }).__tychoViews?.tasks ?? []).some((task) => task.kind === 'export' && task.running), null, { timeout: STEP });
    await send(`read sheet ${sheet}`);
    return until(() => noticeOf(page), (text) => /Stop it\?/.test(text), page);
  };
  let question = await ask('Lookup');
  await page.click('[data-notice] [aria-label=Dismiss]');
  let said = await until(() => under('read sheet Lookup'), (text) => /^Not opened/.test(text), page);
  check('kept: its command says it was not opened', /Stop it\?/.test(question) && /^Not opened: (the export goes on|its question went unanswered)\.$/.test(said) && (await control.innerText()).trim() === 'Summary', `"${question}" · "${said}"`);
  await hold(false);
  await until(() => page.evaluate(() => ((globalThis as { __tychoViews?: { tasks: unknown[] } }).__tychoViews?.tasks ?? []).length), (count) => count === 0, page, LONG);
  const opened = async (what: string, step: () => Promise<unknown>) => {
    question = await ask('Lookup');
    await step();
    said = await until(() => under('read sheet Lookup'), (text) => /^Opened the sheet/.test(text), page, LONG);
    const shown = (await control.innerText()).trim();
    check(what, /Stop it\?/.test(question) && said === 'Opened the sheet "Lookup", 4 of 5.' && shown === 'Lookup', `"${question}" · "${said}" · ${shown}`);
    await hold(false);
    await settled(page);
  };
  await opened('the export ending first: it opens', () => hold(false));
  await reads(page, 'read sheet "Summary"', true);
  await opened('"Stop it": it opens', async () => {
    await page.click('[data-notice-button]');
    await hold(false);
  });
  await nothingHeld(page, check, 'after them');
}

async function trip(page: Page, check: Check, browser: string): Promise<void> {
  await page.evaluate(() => Object.defineProperty(globalThis, 'showSaveFilePicker', { value: undefined, configurable: true }));
  // Text that would read as numbers, days, a part of one, halves, and a hole.
  const sales = [['North', 'Ada', '00420', 46_000, 12.5], ['South', 'Bo', '01733', 46_001, 80], ['North', 'Cy', '00421', 46_002.25, 42.25], ['North', 'Ada', '00420', 46_003, null], ['West', 'Di', '09999', 46_004, 7], ['North', 'Ada', '00422', 46_005.5, 100]] as const;
  const file = write('sales.xlsx', workbook([
    { name: 'Notes', rows: [['note'], ['Not this one']] },
    { name: 'By month', rows: [['Sales, all regions'], ['region', 'account', 'code', 'sold', 'amount'], ...sales.map(([region, account, code, sold, amount]) => [region, account, code, num(sold, 'datetime'), amount])] },
  ]));
  await open(page, file, 'pick');
  await reads(page, 'read sheet "By month"', true);
  check('its second sheet chosen', (await sheetOf(page)) === 'By month' && (await shownRows(page)) === 6, `${await sheetOf(page)}, ${await shownRows(page)} rows`);

  // The writer spells a whole number `3.0`, which is the same number.
  const save = async (name: string, want: string[]) => {
    const [download] = await Promise.all([page.waitForEvent('download', { timeout: LONG }), answerTo(page, 'export xlsx', LONG)]);
    const saved = write(`trip-${browser}-${name}.xlsx`, readFileSync((await download.path())!));
    const got = cellsIn(readFileSync(saved)).map((row) => Array.from({ length: want[0]!.split(' | ').length }, (_, x) => spelled(row[x]).replace(/^(n:\d+)\.0$/, '$1')).join(' | '));
    // The title over the header left a notice with a press, which this takes the place of.
    const notice = await until(() => noticeOf(page), (text) => text.includes('to your downloads'), page);
    check(`${name}: the notice says it was saved`, notice.includes(`Sent "${download.suggestedFilename()}" to your downloads`) || notice.includes(`Sent ${download.suggestedFilename()} to your downloads`), notice);
    check(`${name}: ${download.suggestedFilename()} holds the view's cells`, /^sales-by-month-.*\.xlsx$/.test(download.suggestedFilename()) && JSON.stringify(got) === JSON.stringify(want), JSON.stringify(got));
    return saved;
  };
  await answerTo(page, 'filter region = North', LONG);
  await settled(page);
  const filtered = await save('filtered', ['t:region | t:account | t:code | t:sold | t:amount', 't:North | t:Ada | t:00420 | s:2025-12-09 00:00:00 | n:12.5', 't:North | t:Cy | t:00421 | s:2025-12-11 06:00:00 | n:42.25', 't:North | t:Ada | t:00420 | s:2025-12-12 00:00:00 | ', 't:North | t:Ada | t:00422 | s:2025-12-14 12:00:00 | n:100']);
  await answerTo(page, 'group account sum(amount)', LONG);
  await until(() => shownRows(page), (rows) => rows === 2, page, LONG);
  await settled(page);
  const grouped = await save('grouped', ['t:account | t:count | t:share | t:sum(amount)', 't:Ada | n:3 | n:75 | n:112.5', 't:Cy | n:1 | n:25 | n:42.25']);

  const again = async (saved: string, types: string, rows: (string | null)[][]) => {
    await open(page, saved);
    const columns = await page.evaluate(() => (globalThis as G).__tychoView!.columns);
    const drawn: (string | null)[][] = [];
    for (const y of rows.keys()) {
      const row = await rowAt(page, y);
      drawn.push(columns.map((column) => row[column.name] ?? null));
    }
    const got = columns.map((column) => `${column.name} ${column.type}`).join(', ');
    check(`${nameOf(saved)} opens as it was saved`, got === types && (await shownRows(page)) === rows.length && JSON.stringify(drawn) === JSON.stringify(rows), `${got}; ${await shownRows(page)} rows, ${JSON.stringify(drawn)}`);
    const [lines, notice] = [await said(page), await noticeOf(page)];
    check('and nothing is said of how it was read', lines.length === 0 && notice === '', JSON.stringify([lines, notice]));
  };
  await again(filtered, 'region VARCHAR, account VARCHAR, code VARCHAR, sold TIMESTAMP, amount DOUBLE', [['North', 'Ada', '00420', '2025-12-09 00:00:00', '12.5'], ['North', 'Cy', '00421', '2025-12-11 06:00:00', '42.25'], ['North', 'Ada', '00420', '2025-12-12 00:00:00', 'NULL'], ['North', 'Ada', '00422', '2025-12-14 12:00:00', '100.0']]);
  await again(grouped, 'account VARCHAR, count BIGINT, share BIGINT, sum(amount) DOUBLE', [['Ada', '3', '75', '112.5'], ['Cy', '1', '25', '42.25']]);
  await nothingHeld(page, check, 'after the trip');
}

async function stopped(page: Page, check: Check): Promise<void> {
  await open(page, full('10'));
  const rows = (await probe(page)).rows!;
  await page.evaluate(() => void ((globalThis as G).__checkSlow = 150));
  const names = await page.evaluate(() => (globalThis as G).__tychoView!.columns.map((column) => column.name));
  await page.evaluate((line) => void (globalThis as { __tychoCommand?: (text: string) => number }).__tychoCommand!(line), `read ${JSON.stringify(names[0])} as text`);
  await waitProbe(page, "w.recovery !== 'running'", STEP);
  await page.waitForSelector('[data-action="stop-read"], [data-stop-read]', { timeout: STEP }).catch(() => undefined);
  const stop = page.locator('[data-action="stop-read"], [data-stop-read]').first();
  await stop.click();
  const w = await until(() => probe(page), (w) => w.recovery === 'running' && w.ingest !== 'loading', page, LONG);
  const notice = await noticeOf(page);
  check('Stop keeps the rows read, read the new way', w.rows! > 0 && w.rows! < rows && /Stopped/.test(notice), `${w.rows} of ${rows} rows · ${notice}`);
  await page.evaluate(() => void ((globalThis as G).__checkSlow = 0));
  await page.click('[data-notice-button]');
  const whole = await until(() => probe(page), (w) => w.recovery === 'running' && w.ingest !== 'loading' && w.rows === rows, page, LONG);
  check('"Read the whole file" reads the rest', whole.rows === rows, `${whole.rows} rows`);
  await settled(page);
  await nothingHeld(page, check, 'after the stopped read');
}

const SCENARIOS: Record<string, (page: Page, check: Check, browser: string) => Promise<void>> = { cases, refusals, lies, unfetched, held, linked, load, stops, said: saidOf, corrects, sheets, stopped, kept: keptSheets, links, rereads, saves, asked, trip, full: fullSheets };
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
for (const name of only ?? []) if (!SCENARIOS[name]) throw new Error(`--only takes ${Object.keys(SCENARIOS).join(', ')}`);
if ((!only || only.some((name) => ['load', 'stops', 'stopped'].includes(name))) && !existsSync(full('10'))) throw new Error(`${full('10')} is missing: just tycho xlsx-full-files 10`);
let failures = 0;
for (const name of browsers) {
  const browser = await TYPES[name]!.launch();
  for (const [scenario, play] of Object.entries(SCENARIOS).filter(([scenario]) => (only ? only.includes(scenario) : scenario !== 'full'))) {
    const context = await browser.newContext({ viewport: { width: 3000, height: 900 } });
    const [errors, away]: [string[], string[]] = [[], []];
    const say = (what: string, ok: boolean, detail: string) => {
      if (!ok) failures++;
      console.log(`${name.padEnd(9)}${scenario.padEnd(10)}${ok ? 'ok  ' : 'FAIL'}  ${what}: ${detail}`);
    };
    context.on('request', (request) => {
      if (!/^(data|blob):/.test(request.url()) && new URL(request.url()).origin !== url.origin) away.push(request.url());
    });
    try {
      await context.addInitScript(instrument);
      const page = await context.newPage();
      page.on('pageerror', (error) => errors.push(error.message));
      page.on('console', (message) => void (message.type() === 'error' && errors.push(message.text())));
      await page.goto(url.href);
      await play(page, say, name);
    } catch (error) {
      say('the run finished', false, error instanceof Error ? (error.stack ?? '').split('\n').slice(0, 5).join(' / ') : String(error));
    } finally {
      await context.close();
    }
    say('no request left the origin', away.length === 0, away.slice(0, 3).join(', ') || 'none');
    for (const error of errors.filter((error) => !EXPECTED_ERRORS.test(error))) say('no console error', false, error.split('\n')[0]!);
  }
  await browser.close();
}
console.log(`\nThe files written here are left in ${scratch}.`);
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
