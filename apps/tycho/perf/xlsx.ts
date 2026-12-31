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
// Against the preview by default (`just tycho preview`).
// Usage: node apps/tycho/perf/xlsx.ts [url] [--only cases,…] [--browsers chromium,…] [--files 10,…]

import { execFile } from 'node:child_process';
import { closeSync, copyFileSync, existsSync, ftruncateSync, mkdtempSync, openSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { gzipSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { EXPECTED } from '../data/xlsx-expected.ts';
import { same, tableOf } from '../data/xlsx-table.ts';
import { workbook, zip } from '../data/xlsx_files.ts';
import { answerTo } from './answers.ts';
import { uncompressed } from './compressed.ts';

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
        return query.apply(given, args);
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
const noticeOf = async (page: Page) => (await page.locator('[data-notice-text]').innerText().catch(() => '')).replace(/\s+/g, ' ').trim();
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
      check(`${name}: its facts`, read.Sheet === sheet && read['Header row'] === (want.header === null ? 'None' : `${want.header}`), JSON.stringify(read));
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

const SCENARIOS: Record<string, (page: Page, check: Check, browser: string) => Promise<void>> = { cases, refusals, lies, unfetched, held, linked, load, stops, full: fullSheets };
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
for (const name of only ?? []) if (!SCENARIOS[name]) throw new Error(`--only takes ${Object.keys(SCENARIOS).join(', ')}`);
if ((!only || only.some((name) => ['load', 'stops'].includes(name))) && !existsSync(full('10'))) throw new Error(`${full('10')} is missing: just tycho xlsx-full-files 10`);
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
