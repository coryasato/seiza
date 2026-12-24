// The sweep by hand: the app driven through the page as a visitor would, over
// the messy file (`data/messy_files.ts`) and others, each value held to the
// file's own, read on native DuckDB with SQL written here and never the
// app's, or to the values by hand in `messy-expected.ts`.
//
// Its jobs, each in a page of its own in each browser (`--jobs`):
// - `cells` (messy CSV and Parquet): the file opened, its rows, columns, and
//   types, then every row drawn and every cell's exact text (`?cells`)
//   against the file's value. The page is large (3200 by 2400) and its rows
//   Compact, so a screen holds many, and as many columns are shown at a time
//   as fit. The CSV's own values are its text, an empty string kept apart
//   from NULL, read as the type it means, so what the app's reading loses is
//   a difference here.
// - `open` (messy CSV by the picker, the same as `.csv.gz` and the 1 GB CSV
//   by a drop): its rows counted, how it was read, a wrong guess corrected
//   from the column's menu, and the correction taken back.
// - `month` (messy, GCAT): a date column filtered to a month in the filter
//   editor, its count, its rows' dates, and the filter taken off.
// - `column` (messy, every column; GCAT, one of each kind; the 1 GB CSV,
//   sampled first): the profile, each figure, value, and count.
// - `repeats` (messy, every column; GCAT): "Find duplicates" from a column's
//   menu, its groups, and the rows of one.
// - `find` (messy, GCAT, the 1 GB CSV): a value found, its rows kept from its
//   cell's menu, sorted, and one read whole in the Row tab.
// - `keep` (messy): each odd value's rows kept, and left out, from its cell's
//   menu, and each filter of `messy-expected.ts` typed.
// - `sort` (messy): every column sorted both ways from its menu, the ids of
//   its first, middle, and last rows.
// - `looks` (messy CSV): the same places at 1440 by 900 and at 390 by 844,
//   dark and light, each a screenshot to read (`--shots <folder>`; without
//   it the job is skipped).
//
// It judges nothing for the reader: a difference is printed as it's met, and
// the run ends 1 where there are any. What each means is PLAN.md's "Found".
//
// Run on the release build (`just tycho preview`), after `just tycho
// messy-files` and `just tycho drop-files x6.csv` (without that one its jobs
// are skipped, and said). It writes `drop/messy.csv.gz` itself. A job over
// every column is split over several pages; six pages run at once, and the
// 1 GB CSV's one at a time after them.
// Usage: node apps/tycho/perf/sweep.ts [url] [--jobs open,month,...]
//   [--files csv,parquet,gz,gcat,x6] [--browsers chromium,firefox,webkit]
//   [--shots <folder>]

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { EXPECTED, type Shown } from '../data/messy-expected.ts';
import { answerTo } from './answers.ts';
import { panel } from './panels.ts';

const DATA = join(import.meta.dirname, '../data');
const ROWS = 6000;
const TIMEOUT = 60_000;
const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
url.searchParams.set('bench', '');
url.searchParams.set('cells', '');
const list = (name: string, all: string[]) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? all : process.argv[at + 1]!.split(',');
};
type File = 'csv' | 'parquet' | 'gz' | 'gcat' | 'x6';
const files = list('files', ['csv', 'parquet', 'gz', 'gcat', 'x6']) as File[];
const jobs = list('jobs', ['cells', 'open', 'month', 'column', 'repeats', 'find', 'keep', 'sort', 'looks']);
const shots = process.argv.includes('--shots') ? process.argv[process.argv.indexOf('--shots') + 1]! : null;
const browsers = list('browsers', ['chromium', 'firefox', 'webkit']);
const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };

type Text = string | null;
interface Layout {
  left: number;
  top: number;
  rowHeight: number;
  pinned?: number;
  cellsWidth: number;
  columns: { name: string; width: number; x: number; hidden: boolean; icon?: { x: number; width: number } | null }[];
}
type CheckGlobal = {
  __tychoWorkbench?: { state: string; name: string | null; ingest: string | null; rows: number; status?: string | null; recovery?: string; notice?: string | { text?: string } | null };
  __tychoView?: { columns: { name: string; type: string; hidden?: boolean }[]; source: { read?: unknown }; filters?: unknown[]; sort?: { column: string; direction: string } | null } | null;
  __tychoTable?: { rows: number; first: number; end: number; pending: number; failed: number; scrollX?: number; selection?: { head: [number, number] } | null };
  __tychoTableLayout?: Layout;
  __tychoViews?: { views: { id: number; name: string; kind: string; current: boolean; error?: string | null }[]; tasks: unknown[] };
  __sweepWrites?: (string | Promise<string>)[];
  __tychoCells?: { row: number; column: number; exact: string; shown: string }[];
};

// ---------------------------------------------------- the file's own values

interface Native {
  run(sql: string): Promise<unknown>;
  runAndReadAll(sql: string): Promise<{ getRows(): unknown[][] }>;
}
const require = createRequire(join(DATA, 'package.json'));
const { DuckDBInstance } = require('@duckdb/node-api') as { DuckDBInstance: { create(path: string): Promise<{ connect(): Promise<Native> }> } };
const db = await (await DuckDBInstance.create(':memory:')).connect();
await db.run("SET threads = 1; SET TimeZone = 'UTC'");
const quoted = (name: string) => `"${name.replaceAll('"', '""')}"`;

/** Every cell of `drop/messy.<kind>` as text, a column at a time. */
async function truth(kind: 'csv' | 'parquet', columns: Shown[]): Promise<Text[][]> {
  const file = `'${join(DATA, `drop/messy.${kind}`).replaceAll("'", "''")}'`;
  const from = kind === 'parquet' ? `read_parquet(${file})` : `read_csv(${file}, header = true, all_varchar = true, allow_quoted_nulls = false, delim = ',', quote = '"', escape = '"')`;
  const picked = columns.map((column) => `${quoted(column.readAs ?? column.name)}::${column.type}::VARCHAR`).join(', ');
  const rows = (await db.runAndReadAll(`SELECT ${picked} FROM ${from}`)).getRows() as Text[][];
  if (rows.length !== ROWS) throw new Error(`native DuckDB reads ${rows.length} rows of messy.${kind}`);
  return columns.map((_, at) => rows.map((row) => row[at]!));
}

/** A number's text as its sign and digits, with no exponent and no zeros
 *  that say nothing: equal only for the same number, digit for digit. */
function digits(text: string): string {
  const [, sign, whole, fraction = '', exponent = '0'] = /^(-?)(\d+)(?:\.(\d*))?(?:e([+-]?\d+))?$/i.exec(text) ?? [];
  if (whole === undefined) return text;
  const power = Number(exponent) - fraction.length;
  const all = (whole + fraction).replace(/^0+/, '');
  const significant = all.replace(/0+$/, '');
  return significant ? `${sign}${significant}e${power + all.length - significant.length}` : '0';
}

/** Whether a drawn cell's exact text is the file's value. The table writes
 *  NULL as the word, so a text of those letters isn't told from it here. */
function same(drawn: string | undefined, value: Text, type: string): boolean {
  if (drawn === undefined) return false;
  if (value === null) return drawn === 'NULL';
  if (type === 'DOUBLE') {
    const number = (text: string) => Number(text.replace(/^(-?)inf$/, '$1Infinity').replace('nan', 'NaN'));
    return Object.is(number(drawn), number(value));
  }
  if (/INT|^DECIMAL/.test(type) && type !== 'INTERVAL') return digits(drawn) === digits(value);
  if (type.startsWith('TIMESTAMP WITH')) return drawn === value.replace(/\+00$/, ' UTC');
  return drawn === value;
}

// ----------------------------------------------------------------- the page

const command = (page: Page, line: string) => answerTo(page, line, TIMEOUT);
const settled = (page: Page) =>
  page.waitForFunction(
    () => {
      const table = (globalThis as CheckGlobal).__tychoTable;
      return !!table && table.pending === 0;
    },
    null,
    { timeout: TIMEOUT, polling: 25 },
  );
const frames = (page: Page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

async function open(page: Page, path: string): Promise<void> {
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(path);
  await page.waitForFunction(
    (name) => {
      const at = (globalThis as CheckGlobal).__tychoWorkbench;
      return at?.state === 'open' && at.name === name && at.ingest !== 'loading';
    },
    path.split('/').at(-1)!,
    { timeout: TIMEOUT, polling: 50 },
  );
  await settled(page);
}

/** Every row's drawn cells of the columns shown now, by name. */
async function drawn(page: Page, into: Map<string, (string | undefined)[]>): Promise<void> {
  for (let row = 0; row < ROWS; ) {
    await command(page, `jump ${row + 1}`);
    await page.waitForFunction(
      (row) => {
        const table = (globalThis as CheckGlobal).__tychoTable;
        return !!table && table.pending === 0 && table.first <= row && row < table.end;
      },
      row,
      { timeout: TIMEOUT, polling: 25 },
    );
    await frames(page);
    const cells = await page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      return (g.__tychoCells ?? []).map((cell) => [cell.row, g.__tychoTableLayout!.columns[cell.column]!.name, cell.exact] as const);
    });
    let last = row;
    for (const [at, name, exact] of cells) {
      if (!into.has(name)) into.set(name, []);
      into.get(name)![at] = exact;
      last = Math.max(last, at);
    }
    // The last row may be cut by the table's foot: read again on the next.
    if (last <= row && row < ROWS - 1) throw new Error(`no row past ${row + 1} was drawn`);
    row = last >= ROWS - 1 ? ROWS : last;
  }
}

/** `names` in runs that fit the page beside each other, by their widths. */
async function runs(page: Page, names: string[]): Promise<string[][]> {
  const width = new Map(await page.evaluate(() => (globalThis as CheckGlobal).__tychoTableLayout!.columns.map(({ name, width }) => [name, width] as const)));
  const all: string[][] = [[]];
  let taken = 0;
  for (const name of names) {
    const wide = width.get(name) ?? 400;
    if (taken + wide > 3000 && all.at(-1)!.length > 0) {
      all.push([]);
      taken = 0;
    }
    all.at(-1)!.push(name);
    taken += wide;
  }
  return all;
}

interface Truth {
  columns: Shown[];
  values: Text[][];
}
/** One file in one engine: its lines, said together at its end. */
async function cells(name: string, kind: 'csv' | 'parquet', { columns, values }: Truth): Promise<number> {
  const browser = await ENGINES[name]!.launch(name === 'chromium' ? { channel: 'chromium' } : {});
  const where = `${name}, messy.${kind}`;
  const started = Date.now();
  const lines: string[] = [];
  let differ = 0;
  const say = (what: string, detail: string) => {
    differ++;
    lines.push(`DIFF  ${where}: ${what}: ${detail}`);
  };
  const page = await browser.newPage({ viewport: { width: 3200, height: 2400 } });
  page.on('pageerror', (error) => say('a page error', error.message));
  page.on('console', (message) => message.type() === 'error' && say('a console error', message.text().slice(0, 300)));
  try {
    await open(page, join(DATA, `drop/messy.${kind}`));
    const view = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView!.columns.map(({ name, type }) => ({ name, type })));
    const rows = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows);
    if (rows !== ROWS) say('its rows', `${rows}, the file has ${ROWS}`);
    const names = view.map((column) => column.name);
    const wanted = columns.map((column) => column.readAs ?? column.name);
    if (JSON.stringify(names) !== JSON.stringify(wanted)) say('its columns', JSON.stringify(names));
    const types = columns.flatMap((column, at) => (view[at]?.type === column.type ? [] : [`${JSON.stringify(column.name.slice(0, 24))} is ${view[at]?.type}, its values ${column.type}`]));
    if (types.length) lines.push(`      ${where}: read as other types: ${types.join('; ')}`);

    await panel(page, 'log', false);
    await panel(page, 'columns', false);
    await page.click('[data-density]');
    await page.click('[data-density-item=compact]');
    const all = new Map<string, (string | undefined)[]>();
    for (const shown of await runs(page, names)) {
      await command(page, JSON.stringify({ show: 'all' }));
      await command(page, JSON.stringify({ hide: names.filter((name) => !shown.includes(name)) }));
      await settled(page);
      await drawn(page, all);
    }
    let read = 0;
    for (const [at, column] of columns.entries()) {
      const got = all.get(names[at]!) ?? [];
      const wrong: number[] = [];
      for (let row = 0; row < ROWS; row++) {
        if (got[row] !== undefined) read++;
        if (!same(got[row], values[at]![row]!, column.type)) wrong.push(row);
      }
      if (wrong.length === 0) continue;
      // One of each pair of texts, so a column's kinds of difference show.
      const kinds = new Map<string, number>();
      for (const row of wrong) {
        const pair = `${JSON.stringify(got[row])?.slice(0, 80)} for ${JSON.stringify(values[at]![row])?.slice(0, 80)}`;
        if (kinds.size < 4 && !kinds.has(pair)) kinds.set(pair, row + 1);
      }
      say(`${JSON.stringify(column.name.slice(0, 24))}, ${wrong.length} cells`, [...kinds].map(([pair, id]) => `id ${id}: ${pair}`).join('; '));
    }
    lines.push(`      ${where}: ${read} of ${ROWS * columns.length} cells read in ${((Date.now() - started) / 1000).toFixed(0)} s`);
  } catch (error) {
    say('stopped', error instanceof Error ? error.message.slice(0, 600) : String(error));
    lines.push(`      ${where}: the first screen says: ${await page.locator('#first').innerText({ timeout: 2000 }).catch(() => 'nothing')}`);
  }
  await browser.close();
  console.log(lines.join('\n'));
  return differ;
}

// ------------------------------------------------------ the page, as driven

const STEP = 15_000;
/** The 1 GB CSV's load and its builds. */
const LONG = 300_000;

/** `get()` once `ok` holds of it, or as it is after `timeout`. */
async function until<T>(page: Page, get: () => Promise<T>, ok: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  let value = await get();
  while (!ok(value) && Date.now() < end) {
    // wait: poll
    await page.waitForTimeout(40);
    value = await get();
  }
  return value;
}

/** Waits until the page has nothing under way, read three times running: a
 *  press's work can begin a frame or two after it. */
async function rest(page: Page, timeout = TIMEOUT): Promise<void> {
  const end = Date.now() + timeout;
  for (let still = 0; still < 3; ) {
    const busy = await page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      const w = g.__tychoWorkbench;
      const count = document.querySelector('#toolbar [data-count]')?.textContent ?? '';
      const failed = g.__tychoViews?.views.find((view) => view.current)?.error;
      if (!w || w.state !== 'open') return `the file is ${w?.state}`;
      if (w.recovery !== undefined && w.recovery !== 'running') return `DuckDB is ${w.recovery}`;
      if (w.ingest === 'loading') return 'the file is loading';
      if (g.__tychoViews!.tasks.length) return 'a task runs';
      if (/Counting|Filtering|Reading/.test(count) || /Filtering|Sorting|Reading/.test(w.status ?? '')) return `it says ${count} ${w.status}`;
      return failed || g.__tychoTable?.pending === 0 ? null : 'a page is read';
    });
    still = busy ? 0 : still + 1;
    if (busy && Date.now() > end) throw new Error(`not at rest in ${timeout / 1000} s: ${busy}`);
    // wait: poll
    await page.waitForTimeout(30);
  }
  await frames(page);
}

/** A command sent as typed in the bar, its answer, and the page at rest. */
async function act(page: Page, line: string | object, timeout = TIMEOUT): Promise<string> {
  const answer = await answerTo(page, typeof line === 'string' ? line : JSON.stringify(line), timeout);
  await rest(page, timeout);
  return answer;
}

const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView!);
const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const countOf = (page: Page) => page.evaluate(() => document.querySelector('#toolbar [data-count]')?.textContent?.trim() ?? '');
const numbered = (text: string) => Number(/([\d,]+)/.exec(text)?.[1]?.replaceAll(',', '') ?? NaN);
const noticeOf = (page: Page) =>
  page.evaluate(() => {
    const notice = (globalThis as CheckGlobal).__tychoWorkbench?.notice;
    return typeof notice === 'string' ? notice : (notice?.text ?? '');
  });

async function openFile(page: Page, path: string, how: 'picker' | 'drop'): Promise<number> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const started = Date.now();
  if (how === 'picker') {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(path);
  } else {
    const input = await page.evaluateHandle(() => {
      const input = document.createElement('input');
      input.type = 'file';
      input.hidden = true;
      document.body.append(input);
      return input;
    });
    await input.asElement()!.setInputFiles(path);
    await page.evaluate((input) => {
      const transfer = new DataTransfer();
      transfer.items.add((input as HTMLInputElement).files![0]!);
      for (const type of ['dragenter', 'dragover', 'drop']) document.body.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 200, clientY: 300 }));
      (input as HTMLInputElement).remove();
    }, input);
  }
  await page.waitForFunction(
    (name) => {
      const at = (globalThis as CheckGlobal).__tychoWorkbench;
      return at?.state === 'open' && at.name === name && at.ingest !== 'loading';
    },
    basename(path),
    { timeout: LONG, polling: 50 },
  );
  await rest(page, LONG);
  return (Date.now() - started) / 1000;
}

/** Where the table's columns and rows are drawn, in the page's pixels. */
const placed = (page: Page) =>
  page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const layout = g.__tychoTableLayout!;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    const scroll = g.__tychoTable?.scrollX ?? 0;
    const pinned = layout.pinned ?? 0;
    const left = canvas.left + layout.left;
    return {
      top: canvas.top + layout.top,
      bottom: canvas.bottom,
      rowHeight: layout.rowHeight,
      first: g.__tychoTable!.first,
      left: left + layout.columns.slice(0, pinned).reduce((sum, column) => sum + (column.hidden ? 0 : column.width), 0),
      right: Math.min(canvas.right, left + layout.cellsWidth),
      scroll,
      columns: layout.columns.map((column, at) => ({ name: column.name, hidden: column.hidden, pinned: at < pinned, x: left + column.x - (at < pinned ? 0 : scroll), width: column.width, icon: column.icon ? column.icon.x + column.icon.width / 2 : 12 })),
    };
  });

/** `name`'s column scrolled into sight with the wheel, as a visitor would:
 *  where it's drawn. */
async function sight(page: Page, name: string) {
  for (let tries = 0; tries < 60; tries++) {
    const at = await placed(page);
    const column = at.columns.find((column) => column.name === name && !column.hidden);
    if (!column) throw new Error(`no column ${JSON.stringify(name.slice(0, 40))} shown`);
    const over = column.x + Math.min(column.width, at.right - at.left) - at.right;
    const under = at.left - column.x;
    if (column.pinned || (over <= 1 && under <= 3)) return { ...at, column };
    await page.mouse.move((at.left + at.right) / 2, (at.top + at.bottom) / 2);
    await page.mouse.wheel(over > 1 ? Math.min(1200, over + 2) : -Math.min(1200, under + 2), 0);
    const moved = await until(page, () => placed(page), (now) => now.scroll !== at.scroll, 500);
    await frames(page);
    // At the end of the scroll, its start in sight is all there is.
    if (moved.scroll === at.scroll && under <= 3 && column.x + 80 < at.right) return { ...at, column };
  }
  const { left, right, scroll, columns } = await placed(page);
  const { x, width } = columns.find((column) => column.name === name)!;
  throw new Error(`the table never scrolled to ${JSON.stringify(name.slice(0, 40))}: at ${x}, ${width} wide, in ${left} to ${right}, scrolled ${scroll}`);
}

/** A press on the canvas: the pointer there two frames first (WebKit), and
 *  past the double of a last press at the same place (`.claude/rules/perf-harness.md`). */
const pressed = new WeakMap<Page, { at: number; x: number; y: number }>();
async function press(page: Page, x: number, y: number, how: 'left' | 'right' | 'double' = 'left'): Promise<void> {
  await page.waitForFunction(([x, y]) => document.elementFromPoint(x!, y!)?.tagName === 'CANVAS', [x, y], { timeout: STEP });
  await page.mouse.move(x, y);
  await frames(page);
  const last = pressed.get(page);
  const since = last && Math.hypot(last.x - x, last.y - y) < 20 ? Date.now() - last.at : 430;
  // wait: fixed, what's left of the double press's 400 ms, so this is a first
  if (since < 430) await page.waitForTimeout(430 - since);
  if (how === 'double') await page.mouse.dblclick(x, y);
  else await page.mouse.click(x, y, { button: how });
  pressed.set(page, { at: Date.now(), x, y });
}

const menuItems = async (page: Page) => {
  await page.waitForSelector('[data-menu]', { timeout: STEP });
  return (await page.locator('[data-menu]').last().getByRole('menuitem').allTextContents()).map((item) => item.replace(/\s+/g, ' ').trim());
};
async function runItem(page: Page, label: RegExp): Promise<void> {
  const item = page.locator('[data-menu]').last().getByRole('menuitem').filter({ hasText: label }).first();
  await item.click({ timeout: STEP });
  await item.waitFor({ state: 'detached', timeout: STEP });
}
async function closeMenu(page: Page): Promise<void> {
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP });
}
/** `name`'s menu from its header's icon. */
async function columnMenu(page: Page, name: string): Promise<string[]> {
  const at = await sight(page, name);
  await press(page, at.column.x + at.column.icon, at.top - at.rowHeight / 2);
  return menuItems(page);
}
/** The menu of `name`'s cell in the view's row `row` (from 0). */
async function cellMenu(page: Page, name: string, row: number): Promise<string[]> {
  await showRow(page, row);
  const at = await sight(page, name);
  await press(page, at.column.x + Math.min(40, at.column.width / 2), at.top + at.rowHeight * (row - at.first + 0.5), 'right');
  return menuItems(page);
}
async function showRow(page: Page, row: number): Promise<void> {
  await act(page, `jump ${row + 1}`);
  const at = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!);
  if (row < at.first || row >= at.end) throw new Error(`jump ${row + 1} shows rows ${at.first + 1} to ${at.end}`);
}
/** `name`'s drawn cells' exact text, by the view's row. */
async function cellsOf(page: Page, name: string): Promise<Map<number, string>> {
  await sight(page, name);
  await frames(page);
  return new Map(
    await page.evaluate((name) => {
      const g = globalThis as CheckGlobal;
      return (g.__tychoCells ?? []).filter((cell) => g.__tychoTableLayout!.columns[cell.column]?.name === name).map((cell) => [cell.row, cell.exact] as const);
    }, name),
  );
}
const dismiss = async (page: Page) => {
  if (await page.$('[data-menu]')) await closeMenu(page).catch(() => {});
};

// ------------------------------------------------------- the files, natively

const drop = (name: string) => join(DATA, 'drop', name);
const PATHS: Record<File, string> = { csv: drop('messy.csv'), gz: drop('messy.csv.gz'), parquet: drop('messy.parquet'), gcat: join(DATA, 'gcat.parquet'), x6: drop('asteroids-x6.csv') };
const literal = (text: string) => `'${text.replaceAll("'", "''")}'`;
// The large CSV's quotes, and its text in `pdes`, start past the rows the
// native sniffer reads.
const X6 = `read_csv(${literal(PATHS.x6)}, header = true, delim = ',', quote = '"', escape = '"', types = {'pdes': 'VARCHAR'})`;
const rowsOf = async (sql: string) => (await db.runAndReadAll(sql)).getRows() as unknown[][];
const oneOf = async (sql: string) => (await rowsOf(sql))[0]!.map((value) => (value === null ? null : String(value)));

interface Known {
  kind: 'csv' | 'parquet';
  table: string;
  columns: (Shown & { read: string })[];
}
/** The messy file as a native table, its columns under the names the page
 *  gives them and the types their values mean. */
async function messy(kind: 'csv' | 'parquet'): Promise<Known> {
  const columns = EXPECTED.filter((column) => !column.only || column.only === kind).map((column) => ({ ...column, read: column.readAs ?? column.name }));
  const from = kind === 'parquet' ? `read_parquet(${literal(PATHS.parquet)})` : `read_csv(${literal(PATHS.csv)}, header = true, all_varchar = true, allow_quoted_nulls = false, delim = ',', quote = '"', escape = '"')`;
  const table = `messy_${kind}`;
  await db.run(`CREATE TABLE ${table} AS SELECT ${columns.map((column) => `${quoted(column.read)}::${column.type} AS ${quoted(column.read)}`).join(', ')} FROM ${from}`);
  return { kind, table, columns };
}
/** The rows whose value of `column` is `value`, as a visitor means it: a
 *  number's by its value, any other's by its text. */
const equal = (column: { read: string; type: string }, value: Text) => {
  const name = quoted(column.read);
  if (value === null) return `${name} IS NULL`;
  if (column.type === 'DOUBLE') return `${name} = ${literal(value)}::DOUBLE`;
  if (column.type.startsWith('TIMESTAMP WITH')) return `${name} = ${literal(value.replace(' UTC', '+00'))}::TIMESTAMPTZ`;
  return `${name}::VARCHAR = ${literal(value)}`;
};
const short = (text: unknown) => JSON.stringify(text)?.slice(0, 90) ?? 'nothing';

// ------------------------------------------------------------------ the jobs

type Say = (what: string, detail: string) => void;
interface Visit {
  page: Page;
  browser: string;
  file: File;
  /** This page's share of a job's columns, which are split over several. */
  mine: <T>(all: T[]) => T[];
  /** A difference, and what isn't one but is worth reading. */
  diff: Say;
  note: Say;
}

/** How it was read, from the file's menu. */
async function facts(page: Page): Promise<string> {
  await page.click('#file-menu');
  await page.waitForSelector('[data-read-facts]', { timeout: STEP });
  const read = await page.evaluate(() => [...document.querySelectorAll('[data-read-facts] [data-fact]')].map((row) => `${row.getAttribute('data-fact')}: ${row.querySelector('dd')!.textContent!.trim()}`).join('; '));
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-read-facts]', { state: 'detached', timeout: STEP });
  return read;
}
const logText = async (page: Page) => (await page.locator('#log li[data-entry]').allInnerTexts()).map((entry) => entry.replace(/\s+/g, ' ').trim());

async function openJob({ page, file, diff, note }: Visit): Promise<void> {
  const took = await openFile(page, PATHS[file], file === 'csv' ? 'picker' : 'drop');
  const large = file === 'x6';
  const rows = large ? Number((await oneOf(`SELECT count(*) FROM ${X6}`))[0]) : ROWS;
  const count = await countOf(page);
  if (count !== `${rows.toLocaleString('en-US')} rows`) diff('its rows', `${count}, the file has ${rows}`);
  await panel(page, 'log', true);
  note(`open in ${took.toFixed(1)} s`, `${await facts(page)} | log: ${(await logText(page)).join(' / ').slice(0, 900)}`);

  // A wrong guess: the 20-digit id read as a number. On the 1 GB file, whose
  // guesses are right, an id asked as text.
  const [name, first, asRead] = large ? ['spkid', '20000001', 'BIGINT'] : ['order_no', '99999999999999990000', 'DOUBLE'];
  const typeOf = async () => (await view(page)).columns.find((column) => column.name === name)?.type;
  if ((await typeOf()) !== asRead) note(`${name}'s type as read`, String(await typeOf()));
  const items = await columnMenu(page, name!);
  if (!items.some((item) => item.startsWith('Read as text…'))) diff(`${name}'s menu has no "Read as text…"`, items.join(', '));
  await runItem(page, /^Read as text…/);
  await page.waitForSelector('[data-read-popup] [data-read-run][aria-disabled=false]', { timeout: STEP });
  const cost = await page.textContent('[data-read-popup] [data-read-cost]');
  const again = Date.now();
  await page.click('[data-read-popup] [data-read-run]');
  if (!(await until(page, async () => (await typeOf()) === 'VARCHAR', Boolean, LONG))) diff('read as text', `its type is ${await typeOf()}`);
  await rest(page, LONG);
  const taken = (Date.now() - again) / 1000;
  await act(page, 'jump 1');
  const cell = (await cellsOf(page, name!)).get(0);
  if (cell !== first) diff(`${name} read as text`, `row 1 is ${short(cell)}, the file has ${first}`);
  if ((await countOf(page)) !== count) diff('its rows, read again', await countOf(page));
  note(`${name} read as text in ${taken.toFixed(1)} s`, `${cost} | ${(await logText(page)).at(-1)} | ${await facts(page)}`);
  const said = await act(page, 'undo', LONG);
  await until(page, async () => (await typeOf()) === asRead, Boolean, LONG);
  await rest(page, LONG);
  const back = await view(page);
  if ((await typeOf()) !== asRead || back.source.read) diff('the correction taken back', `${await typeOf()}, ${JSON.stringify(back.source.read)}`);
  if ((await countOf(page)) !== count) diff('its rows, taken back', await countOf(page));
  note('taken back', `${said} | ${(await logText(page)).at(-1)}`);
}

/** The filter editor opened from the toolbar, `name` and `op` chosen. */
async function editorOn(page: Page, name: string, op: string): Promise<void> {
  await page.click('#toolbar [data-tool=filter]');
  const editor = page.locator('[data-menu] [role=group][aria-label=Filter]');
  await editor.waitFor({ timeout: STEP });
  await editor.getByLabel('Column', { exact: true }).click();
  await page.getByRole('option', { name, exact: true }).click();
  await page.waitForSelector('[role=listbox]', { state: 'hidden', timeout: STEP });
  await editor.getByLabel('Operator', { exact: true }).click();
  await page.getByRole('option', { name: op, exact: true }).click();
  await page.waitForSelector('[role=listbox]', { state: 'hidden', timeout: STEP });
}

async function monthJob({ page, file, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const total = (await countOf(page)).replace(' rows', '');
  const table = file === 'gcat' ? `read_parquet(${literal(PATHS.gcat)})` : known[file]!.table;
  const asks = file === 'gcat' ? [['launch_date', '1970-03'], ['launch_time', '1970-03']] : [['day', '2025-03'], ['at', '2025-03'], ['odd day', '2025-03']];
  for (const [name, month] of asks as [string, string][]) {
    const wanted = (await oneOf(`SELECT count(*) FROM ${table} WHERE isfinite(${quoted(name)}) AND ${quoted(name)}::DATE BETWEEN '${month}-01' AND '${month}-31'`))[0];
    const words = `${Number(wanted).toLocaleString('en-US')} of ${total} rows`;
    const type = (await view(page)).columns.find((column) => column.name === name)?.type;
    if (type === 'VARCHAR') {
      diff(`${name} in ${month}`, `it's text, so no filter by a month: ${wanted} rows hold one`);
      continue;
    }
    // From the first of the month to its last day, as a visitor types it.
    await editorOn(page, name, 'is between');
    const editor = page.locator('[data-menu] [role=group][aria-label=Filter]');
    await editor.getByLabel('From', { exact: true }).fill(`${month}-01`);
    await editor.getByLabel('To', { exact: true }).fill(`${month}-31`);
    const line = await editor.locator('[data-line]').textContent();
    await editor.getByRole('button', { name: 'Apply' }).click();
    await until(page, async () => (await view(page)).filters?.length ?? 0, (n) => n === 1);
    await rest(page);
    const count = await countOf(page);
    if (count !== words) diff(`${name} in ${month}, from the editor`, `${count}, not ${words} (${line})`);
    const drawn = [...(await cellsOf(page, name)).values()];
    const outside = drawn.filter((text) => !text.startsWith(month));
    if (outside.length || !drawn.length) diff(`${name}'s cells under the filter`, `${drawn.length} drawn, ${outside.length} outside: ${outside.slice(0, 3)}`);
    // Taken off from its row in the chip's list.
    await page.click('#toolbar [data-tool=filter]');
    await page.locator('[data-menu]').getByRole('button', { name: /^Remove the filter/ }).click();
    await until(page, async () => (await view(page)).filters?.length ?? 0, (n) => n === 0);
    await dismiss(page);
    await rest(page);
    if ((await countOf(page)) !== `${total} rows`) diff('the filter taken off', await countOf(page));
    // And as an assistant would write it, by the month.
    const said = await act(page, { filter: { column: name, period: 'month', op: '=', value: `${month}-01` } });
    if ((await countOf(page)) !== words) diff(`${name} in ${month}, by its period`, `${await countOf(page)}, not ${words} (${said})`);
    await act(page, 'clear all');
    note(`${name} in ${month}`, `${count}; ${line}`);
  }
}

interface Figures {
  nulls: number;
  distinct: number;
  nonfinite: number;
  lo?: Text;
  hi?: Text;
  median?: Text;
  mean?: Text;
  top?: [Text, number][];
  repeated?: number;
}
const NUMBER = /INT|^DECIMAL|^DOUBLE/;
const isNumber = (type: string) => NUMBER.test(type) && type !== 'INTERVAL';
const isTime = (type: string) => /^(DATE|TIMESTAMP)/.test(type);
/** A column's figures from the file, in SQL by hand. */
async function figuresOf(from: string, name: string, type: string): Promise<Figures> {
  const c = quoted(name);
  const finite = type === 'DOUBLE' || isTime(type) ? `isfinite(${c})` : 'true';
  const nonfinite = type === 'DOUBLE' ? `(NOT isfinite(${c}) OR isnan(${c}))` : isTime(type) ? `NOT isfinite(${c})` : 'false';
  const numeric = isNumber(type) || isTime(type);
  const [nulls, distinct, odd, lo, hi, median, mean] = await oneOf(
    `SELECT count(*) FILTER (${c} IS NULL), count(DISTINCT ${c}) FILTER (${finite}), count(*) FILTER (${c} IS NOT NULL AND ${nonfinite}),
      ${numeric ? `min(${c}) FILTER (${finite}), max(${c}) FILTER (${finite}), median(${c}) FILTER (${finite}), ${isNumber(type) ? `avg(${c}) FILTER (${finite})` : 'NULL'}` : 'NULL, NULL, NULL, NULL'} FROM ${from}`,
  );
  const groups = `SELECT ${c}::VARCHAR AS v, count(*) AS n FROM ${from} GROUP BY 1`;
  const top = numeric ? undefined : ((await rowsOf(`SELECT v, n FROM (${groups}) WHERE v IS NOT NULL ORDER BY n DESC, v LIMIT 6`)).map(([v, n]) => [v, Number(n)]) as [Text, number][]);
  const repeated = Number((await oneOf(`SELECT count(*) FROM (${groups}) WHERE n > 1`))[0]);
  return { nulls: Number(nulls), distinct: Number(distinct), nonfinite: Number(odd), lo, hi, median, mean, top, repeated };
}
const drawnProfile = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector('#columns [data-profile]');
    if (!at) return null;
    const figures: Record<string, string> = {};
    for (const row of at.querySelectorAll('dl > div')) figures[row.querySelector('dt')!.textContent!] = row.querySelector('dd')!.textContent!;
    return {
      stage: at.getAttribute('data-stage')!,
      busy: at.getAttribute('aria-busy') === 'true',
      line: at.querySelector('[data-line]')?.textContent ?? '',
      figures,
      range: [...(at.querySelector('[data-range]')?.children ?? [])].map((end) => end.textContent ?? ''),
      top: [...at.querySelectorAll('[data-top]')].map((value) => [value.textContent ?? '', value.parentElement!.lastElementChild!.textContent ?? '']),
      topLine: at.querySelector('[data-top-line]')?.textContent ?? '',
      lead: at.querySelector('[data-lead]')?.textContent ?? '',
      note: at.querySelector(':scope > span')?.textContent ?? '',
    };
  });

/** Whether a figure as written (two decimals, or three figures under 1) is
 *  `value` so rounded; a whole number digit for digit. */
function rounds(written: string | undefined, value: Text | undefined): boolean {
  if (written === undefined || value === undefined || value === null) return written === '…' || written === undefined;
  const plain = written.replaceAll(',', '');
  if (/^-?\d+$/.test(value)) return digits(plain) === digits(value) || (value.length > 16 && Number(plain) === Number(value));
  const [a, b] = [Number(plain), Number(value)];
  return Math.abs(a - b) <= Math.max(0.00501, Math.abs(b) * 1e-12) && (Math.abs(b) >= 1 || Math.abs(a - b) <= Math.abs(b) * 0.00501);
}

async function columnJob({ page, file, mine, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], file === 'x6' ? 'drop' : 'picker');
  await panel(page, 'columns', true);
  const shown = (await view(page)).columns;
  const from = file === 'gcat' ? `read_parquet(${literal(PATHS.gcat)})` : file === 'x6' ? X6 : known[file]!.table;
  const names =
    file === 'gcat' ? ['mass_kg', 'apogee_km', 'satcat_no', 'launch_date', 'launch_time', 'crewed', 'owner', 'name', 'alt_names'] : file === 'x6' ? ['H', 'first_obs', 'class', 'neo', 'full_name'] : known[file]!.columns.map((column) => column.read);
  for (const name of mine(names)) {
    const index = shown.findIndex((column) => column.name === name);
    const hand = file === 'gcat' || file === 'x6' ? null : known[file]!.columns.find((column) => column.read === name)!;
    const type = hand?.type ?? shown[index]!.type;
    const title = name.replace(/\s/g, ' ').slice(0, 24);
    await page.evaluate(() => {
      const seen: string[] = [];
      (globalThis as { __sweepStages?: string[] }).__sweepStages = seen;
      new MutationObserver(() => {
        const at = document.querySelector('#columns [data-profile]');
        if (!at) return;
        const now = `${at.getAttribute('data-stage')} "${at.querySelector('[data-line]')?.textContent}" ${[...at.querySelectorAll('dl > div')].map((row) => row.textContent).join(', ')}`;
        if (seen.at(-1) !== now) seen.push(now);
      }).observe(document.querySelector('#columns')!, { subtree: true, childList: true, characterData: true, attributes: true });
    });
    await page.click(`#columns button[data-column="${index}"]`);
    const at = await until(page, () => drawnProfile(page), (at) => at?.stage === 'failed' || (at?.stage === 'exact' && !at.busy), LONG);
    if (at?.stage !== 'exact') {
      diff(`${title}'s profile`, `${at?.stage}: ${at?.line}`);
      continue;
    }
    if (file === 'x6') {
      const stages = await page.evaluate(() => (globalThis as { __sweepStages?: string[] }).__sweepStages!);
      const sample = stages.filter((stage) => stage.startsWith('sample')).at(-1);
      if (!sample) diff(`${title}: no sample drawn first`, stages.join(' → '));
      else note(`${title}'s sample`, sample);
    }
    const native = await figuresOf(from, name, type);
    if (hand) {
      // The values by hand, over DuckDB's own where the two are written
      // down as different (a median of nanoseconds).
      for (const key of ['nulls', 'distinct', 'lo', 'hi', 'median', 'mean', 'repeated'] as const) if (hand[key] !== undefined) (native as unknown as Record<string, unknown>)[key] = hand[key];
      native.nonfinite = hand.nonfinite ?? 0;
    }
    const wrong: string[] = [];
    const count = (label: string, want: number) => {
      const written = at.figures[label];
      if (written === 'all unique' ? want !== native.nulls && want < 2 : numbered(written ?? '') !== want) wrong.push(`${label} ${short(written)} for ${want}`);
    };
    count('Nulls', native.nulls);
    count('Distinct', native.distinct);
    if (native.nonfinite || at.figures['Infinite or NaN']) count('Infinite or NaN', native.nonfinite);
    const day = (text: Text | undefined) => (text ? text.replace(/^(\S+)( \(BC\))?.*$/, '$1$2') : text);
    if (isNumber(type)) {
      if (!rounds(at.figures.Median, native.median)) wrong.push(`Median ${short(at.figures.Median)} for ${native.median}`);
      if (native.mean && !rounds(at.figures.Mean, native.mean)) wrong.push(`Mean ${short(at.figures.Mean)} for ${native.mean}`);
      if (native.lo && (digits(at.range[0] ?? '') !== digits(native.lo) || digits(at.range[1] ?? '') !== digits(native.hi!))) wrong.push(`range ${at.range.join(' to ')} for ${native.lo} to ${native.hi}`);
    } else if (isTime(type)) {
      if (at.figures.Median !== day(native.median)) wrong.push(`Median ${short(at.figures.Median)} for ${native.median}`);
      if (at.range[0] !== day(native.lo) || at.range[1] !== day(native.hi)) wrong.push(`range ${at.range.join(' to ')} for ${native.lo} to ${native.hi}`);
    } else {
      // Ties are the page's to order: each value's own count, most first.
      const all = new Map(await rowsOf(`SELECT coalesce(${quoted(name)}::VARCHAR, ''), count(*) FROM ${from} WHERE ${quoted(name)} IS NOT NULL GROUP BY 1`) as [string, bigint][]);
      const each = at.top.every(([value, words]) => [...all].some(([text, n]) => Number(n) === numbered(words!) && (value === text || (value!.endsWith('…') && text.startsWith(value!.slice(0, -1))))));
      if (!each || JSON.stringify(at.top.map(([, words]) => numbered(words!))) !== JSON.stringify(native.top!.map(([, n]) => n))) wrong.push(`values ${short(at.top)} for ${short(native.top)}`);
      if (new Set(at.top.map(([value]) => value!.trim())).size < at.top.length) note(`${title}: values drawn alike`, JSON.stringify(at.top));
      if (at.top.some(([value]) => value!.trim() === '')) note(`${title}: a value drawn as nothing`, JSON.stringify(at.top));
      const repeats = /^([\d,]+) values? repeats?/.exec(at.lead)?.[1];
      if (at.lead && (repeats ? numbered(repeats) : 0) !== native.repeated) wrong.push(`lead ${short(at.lead)} for ${native.repeated}`);
    }
    if (wrong.length) diff(`${title}'s profile (${shown[index]!.type}, its values ${type})`, wrong.join('; '));
    if (file !== 'csv' && file !== 'parquet') note(`${title}'s profile`, `${at.line}; ${JSON.stringify(at.figures)} ${at.range.join(' to ')} ${JSON.stringify(at.top)} ${at.lead}`);
    await page.click(`#columns button[data-column="${index}"]`);
  }
}

async function repeatsJob({ page, file, mine, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  const from = file === 'gcat' ? `read_parquet(${literal(PATHS.gcat)})` : known[file]!.table;
  const columns = file === 'gcat' ? ['name', 'cospar', 'launch_date'].map((read) => ({ read, type: read === 'launch_date' ? 'DATE' : 'VARCHAR' })) : known[file]!.columns;
  for (const { read: name, type } of mine<{ read: string; type: string }>(columns)) {
    const title = name.replace(/\s/g, ' ').slice(0, 24);
    const c = quoted(name);
    const key = type === 'DOUBLE' ? c : `${c}::VARCHAR`;
    const groups = (await rowsOf(`SELECT ${key}::VARCHAR, count(*) AS n FROM ${from} GROUP BY ${key} HAVING n > 1 ORDER BY n DESC, ${c === key ? c : `min(${c})`} NULLS LAST`)) as [Text, bigint][];
    await columnMenu(page, name);
    const before = (await views(page)).length;
    await runItem(page, /^Find duplicates$/);
    const now = await until(page, () => views(page), (all) => all.length > before && all.at(-1)!.current, TIMEOUT);
    if (now.length === before) {
      diff(`${title}: no view of duplicates`, await noticeOf(page));
      continue;
    }
    await rest(page);
    const count = await countOf(page);
    if ((numbered(count) || 0) !== groups.length) diff(`${title}'s repeated values`, `${count}, the file has ${groups.length}`);
    if (groups.length) {
      const keys = await cellsOf(page, name);
      const counts = await cellsOf(page, 'count');
      const top = Math.min(4, groups.length);
      const got = Array.from({ length: top }, (_, row) => `${keys.get(row)}: ${numbered(counts.get(row) ?? '')}`);
      // Ties are one order here and may be another's there: the counts, and
      // each drawn key among the file's with that count.
      const all = new Set(groups.map(([value, n]) => `${value === null ? 'NULL' : type.startsWith('TIMESTAMP WITH') ? value.replace(/\+00$/, ' UTC') : value}: ${n}`));
      const stray = got.filter((line) => !all.has(line));
      if (stray.length && isNumber(type)) {
        const numbers = new Set(groups.map(([value, n]) => `${value === null ? 'NULL' : digits(value)}: ${n}`));
        for (const line of [...stray]) if (numbers.has(`${digits(line.split(': ')[0]!)}: ${line.split(': ')[1]}`)) stray.splice(stray.indexOf(line), 1);
      }
      if (stray.length) diff(`${title}'s groups`, `${short(stray)}, the file's ${short(groups.slice(0, 4).map(([value, n]) => `${value}: ${n}`))}`);
      const drawn = Array.from({ length: Math.min(20, groups.length) }, (_, row) => keys.get(row) ?? '').filter(Boolean);
      if (new Set(drawn.map((text) => text.trim())).size < drawn.length) note(`${title}: groups drawn alike`, JSON.stringify(drawn));
      // The first group's rows.
      const items = await cellMenu(page, name, 0);
      const item = items.find((item) => /^Show [\d,]+ rows?$/.test(item));
      if (!item) {
        diff(`${title}: no "Show rows" on its first group`, items.join(', '));
        await closeMenu(page);
      } else {
        const opened = (await views(page)).length;
        await runItem(page, /^Show [\d,]+ rows?$/);
        await until(page, () => views(page), (all) => all.length > opened && all.at(-1)!.current, TIMEOUT);
        await rest(page);
        const rows = await countOf(page);
        if (numbered(rows) !== Number(groups[0]![1]) || numbered(item) !== Number(groups[0]![1])) diff(`${title}: the rows of ${short(keys.get(0))}`, `the menu says "${item}", the view ${rows}, the file ${groups[0]![1]}`);
      }
    }
    // Back to the file's rows, the views opened closed.
    await panel(page, 'columns', true);
    for (const opened of (await views(page)).slice(1).reverse()) {
      await page.hover(`#views li[data-view="${opened.id}"]`);
      await page.click(`#views li[data-view="${opened.id}"] [data-view-menu]`);
      await page.locator('[data-row-menu] [role=menuitem]', { hasText: /^Close/ }).first().click();
      await until(page, () => views(page), (all) => !all.some((view) => view.id === opened.id));
      await page.waitForSelector('[data-row-menu]', { state: 'detached', timeout: STEP });
    }
    await rest(page);
    // The menu "Find duplicates" was pressed in must not be back.
    if (await page.$('[data-menu]')) {
      diff(`${title}: a menu opens by itself as its duplicates' view is closed`, (await menuItems(page)).slice(0, 2).join(', '));
      await closeMenu(page);
    }
  }
}

/** Every field of the Row tab, its value as drawn. */
const rowTab = (page: Page) =>
  page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>('#row-view [data-field]')].map((field) => ({ index: Number(field.dataset.field), text: field.children[1]?.textContent ?? '', more: field.querySelector('[data-show-all]')?.textContent ?? '' })),
  );

async function findJob({ page, file, mine, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], file === 'x6' ? 'drop' : 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const large = file === 'x6';
  const from = file === 'gcat' ? `read_parquet(${literal(PATHS.gcat)})` : large ? X6 : known[file]!.table;
  const shown = (await view(page)).columns;
  const columns = file === 'gcat' || large ? shown.map((column) => ({ read: column.name, type: column.type })) : known[file]!.columns;
  const terms: [string, string][] = large
    ? [['Ceres', 'H']]
    : file === 'gcat'
      ? [['sputnik 2', 'launch_date'], ['Hubble', 'mass_kg']]
      : [
          ['Ticket 42:', 'id'],
          ['new york', 'price'],
          ['caf\u00e9', 'score'],
          ['cafe\u0301', 'day'],
          ['שלום', 'id'],
          ['👨‍👩‍👧', 'price'],
          ['long long', 'id'],
          ['quote " and', 'at'],
          ['line two', 'id'],
          ['1e300', 'id'],
          ['99999999999999990005', 'id'],
          ['18446744073709551615', 'id'],
          ['12026', 'id'],
          ...(file === 'parquet' ? ([['30 days', 'id'], ['08:30:00.5', 'id'], ['.123456788', 'id'], ['\\xFF', 'id'], ['-00000000176f', 'id']] as [string, string][]) : []),
        ];
  for (const [term, by] of mine(terms)) {
    const flags = columns.map((column) => `coalesce(contains(lower(${quoted(column.read)}::VARCHAR), lower(${literal(term)})), false)`);
    const wanted = Number((await oneOf(`SELECT sum(${flags.map((flag) => `(${flag})::INT`).join(' + ')}) FROM ${from}`))[0]);
    await page.locator('#toolbar').getByRole('button', { name: /^Find/ }).click();
    const input = page.locator('#find input');
    await input.fill(term);
    const said = () => page.evaluate(() => document.querySelector('#find [role=status]')?.textContent ?? '');
    const text = await until(page, said, (text) => /match|of \d/.test(text), LONG);
    if ((/^No match/.test(text) ? 0 : numbered(text)) !== wanted) diff(`find ${short(term)}`, `${text}, the file's cells hold ${wanted}`);
    if (!/\d/.test(text)) {
      await page.keyboard.press('Escape');
      continue;
    }
    await input.press('Enter');
    const landed = await until(page, said, (text) => /^1 of /.test(text), LONG);
    await rest(page, LONG);
    if (!/^1 of /.test(landed)) diff(`find ${short(term)}: a step`, landed);
    const head = await page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      const head = g.__tychoTable?.selection?.head;
      return head ? { row: head[0], name: g.__tychoTableLayout!.columns[head[1]]!.name } : null;
    });
    if (!head) {
      diff(`find ${short(term)}: a step selects no cell`, landed);
      await page.keyboard.press('Escape');
      continue;
    }
    // The first match in the file's order: its row, its first column.
    const first = await oneOf(`SELECT n FROM (SELECT (row_number() OVER ())::BIGINT - 1 AS n, * FROM ${from}) WHERE ${flags.join(' OR ')} ORDER BY n LIMIT 1`);
    if (String(head.row) !== first[0]) diff(`find ${short(term)}: its first match`, `row ${head.row + 1}, the file's is ${Number(first[0]) + 1}`);
    await page.locator('#find').getByRole('button', { name: 'Close find' }).click();
    // Its rows kept, sorted, and the first read whole.
    const cell = (await cellsOf(page, head.name)).get(head.row);
    const column = columns.find((column) => column.read === head.name)!;
    if (cell === undefined || !cell.toLowerCase().includes(term.toLowerCase())) note(`find ${short(term)} lands on`, `${head.name} ${short(cell)}`);
    const items = await cellMenu(page, head.name, head.row);
    if (!items.some((item) => item.startsWith('Keep rows'))) {
      diff(`${head.name}'s cell ${short(cell)}: no Keep in its menu`, items.join(', '));
      await closeMenu(page);
      continue;
    }
    const value = (await rowsOf(`SELECT ${quoted(head.name)}::VARCHAR FROM ${from} LIMIT 1 OFFSET ${head.row}`))[0]![0] as Text;
    const kept = Number((await oneOf(`SELECT count(*) FROM ${from} WHERE ${equal(column, value)}`))[0]);
    await runItem(page, /^Keep rows with this value$/);
    await until(page, async () => (await view(page)).filters?.length ?? 0, (n) => n === 1, 2000);
    await rest(page, LONG);
    const count = await countOf(page);
    if (numbered(count) !== kept) diff(`${head.name} kept by ${short(cell)}`, `${count}, the file has ${kept}; ${JSON.stringify((await view(page)).filters)?.slice(0, 200)}; ${await noticeOf(page)}`);
    const sorts = (await columnMenu(page, by)).filter((item) => item.startsWith('Sort '));
    await runItem(page, new RegExp(`^${sorts.at(-1)!}`));
    await until(page, async () => (await view(page)).sort?.direction, (direction) => direction === 'desc', LONG);
    await rest(page, LONG);
    if (kept && numbered(count) === kept) {
      const type = columns.find((column) => column.read === by)!.type;
      const nan = type === 'DOUBLE' ? `coalesce(isnan(${quoted(by)}), false), ` : '';
      const row = (await rowsOf(`SELECT ${columns.map((column) => `${quoted(column.read)}::VARCHAR`).join(', ')} FROM (SELECT row_number() OVER () AS n__, * FROM ${from}) WHERE ${equal(column, value)} ORDER BY ${quoted(by)} IS NULL, ${nan}${quoted(by)} DESC, n__ LIMIT 1`))[0]! as Text[];
      await showRow(page, 0);
      const at = await sight(page, head.name);
      await press(page, at.column.x + Math.min(40, at.column.width / 2), at.top + at.rowHeight / 2, 'double');
      await page.waitForSelector('#row-view [data-field]', { timeout: STEP });
      const fields = await until(page, () => rowTab(page), (fields) => fields.length === columns.length && fields[0]!.text !== '');
      const off = fields.flatMap((field) => {
        const want = row[field.index]!;
        const type = columns[field.index]!.type;
        // A tab draws at most 10,000 characters of a value.
        const ok = want !== null && want.length > 10_000 ? field.text === want.slice(0, 10_000) : same(field.text, want, type);
        return ok ? [] : [`${columns[field.index]!.read.slice(0, 20)} ${short(field.text)} for ${short(want)}`];
      });
      if (off.length) diff(`${short(term)}: the row read whole, sorted by ${by}`, off.join('; ').slice(0, 900));
      const long = fields.find((field) => field.index === shown.findIndex((column) => column.name === head.name))!;
      const copy = page.locator(`#row-view [data-field="${long.index}"] button[aria-label="Copy this value"]`);
      await page.hover(`#row-view [data-field="${long.index}"]`);
      const writes = () => page.evaluate(async () => Promise.all((globalThis as CheckGlobal).__sweepWrites ?? []));
      const had = (await writes()).length;
      await copy.click();
      const copied = (await until(page, writes, (all) => all.length > had)).at(-1);
      if (copied !== row[long.index]) diff(`${short(term)}: "Copy this value"`, `${copied?.length} characters ${short(copied)}, the file's ${row[long.index]?.length} ${short(row[long.index])}`);
      if (long.more) note(`${short(term)}: read whole`, `${long.more}, copied ${copied?.length} characters`);
      await panel(page, 'log', false);
    }
    await act(page, 'clear all', LONG);
  }
}

async function keepJob({ page, file, mine, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const { table } = known[file]!;
  const columns = mine(known[file]!.columns);
  for (const column of columns) {
    const title = column.read.replace(/\s/g, ' ').slice(0, 24);
    for (const [id, value] of Object.entries(column.cells)) {
      const row = Number(id) - 1;
      const kept = Number((await oneOf(`SELECT count(*) FROM ${table} WHERE ${equal(column, value)}`))[0]);
      for (const [way, item, want] of [
        ['kept', /^Keep rows with this value$/, kept],
        ['left out', /^Leave out rows with this value$/, ROWS - kept],
      ] as const) {
        const items = await cellMenu(page, column.read, row);
        if (!items.some((text) => item.test(text))) {
          diff(`${title}, ${short(value)} ${way}: not in its cell's menu`, items.join(', '));
          await closeMenu(page);
          continue;
        }
        await runItem(page, item);
        await until(page, async () => (await view(page)).filters?.length ?? 0, (n) => n === 1, 2000);
        await rest(page);
        const at = await view(page);
        const count = await countOf(page);
        const got = at.filters?.length ? numbered(count) : NaN;
        if (got !== want) diff(`${title}, ${short(value)} ${way}`, `${count}, the file has ${want}; ${JSON.stringify(at.filters)?.slice(0, 200)}; ${await noticeOf(page)}`);
        if (at.filters?.length) await act(page, 'clear all');
        // A refusal's notice lies over the last rows until it's closed.
        const notice = page.locator('[data-notice] button[aria-label]');
        if (await notice.count()) await notice.last().click();
      }
    }
  }
  for (const column of columns) {
    const title = column.read.replace(/\s/g, ' ').slice(0, 24);
    for (const [op, value, want] of column.filters) {
      const written = value === null ? { column: column.read, op } : { column: column.read, op, value: isNumber(column.type) && typeof value === 'string' ? Number(value) : value };
      // A number past 2^53 can't be a JSON number here: its text.
      if (isNumber(column.type) && typeof value === 'string' && !Number.isSafeInteger(Number(value)) && /^\d+$/.test(value)) written.value = value;
      const named = /^\w+$/.test(column.read) ? column.read : quoted(column.read);
      const line = Array.isArray(value) && isNumber(column.type) ? `filter ${named} ${op} ${value.join(op === 'between' ? ' and ' : ', ')}` : column.type === 'VARCHAR' || value === null || Array.isArray(value) ? JSON.stringify({ filter: written }) : `filter ${named} ${op} ${/^[\w.-]+$/.test(value) ? value : quoted(String(value))}`;
      const answer = await act(page, line).catch((error: Error) => error.message);
      const at = await view(page);
      const count = await countOf(page);
      if (!at.filters?.length) diff(`${title} ${op} ${short(value)}: refused`, answer);
      else if (numbered(count) !== want) diff(`${title} ${op} ${short(value)}`, `${count}, the file has ${want} (${answer})`);
      if (at.filters?.length) await act(page, 'clear all');
    }
  }
  note('its filters', `${columns.reduce((n, column) => n + column.filters.length, 0)} typed, ${columns.reduce((n, column) => n + Object.keys(column.cells).length, 0)} cells kept and left out`);
}

async function sortJob({ page, file, mine, diff }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  await act(page, 'pin id');
  const { table, columns } = known[file]!;
  for (const column of mine(columns)) {
    const title = column.read.replace(/\s/g, ' ').slice(0, 24);
    const c = quoted(column.read);
    for (const direction of ['asc', 'desc'] as const) {
      const sorts = (await columnMenu(page, column.read)).filter((item) => item.startsWith('Sort '));
      if (sorts.length !== 2) {
        diff(`${title}: its menu's sorts`, sorts.join(', ') || 'none');
        await closeMenu(page);
        break;
      }
      await runItem(page, new RegExp(`^${sorts[direction === 'asc' ? 0 : 1]!}`));
      const at = await until(page, async () => (await view(page)).sort, (sort) => sort?.column === column.read && sort.direction === direction);
      if (at?.direction !== direction) diff(`${title} ${direction}`, `the view's sort is ${JSON.stringify(at)}; ${await noticeOf(page)}`);
      await rest(page);
      const nan = column.type === 'DOUBLE' ? `coalesce(isnan(${c}), false), ` : '';
      const order = (await rowsOf(`SELECT id FROM ${table} ORDER BY ${c} IS NULL, ${nan}${c} ${direction}, id`)).map(([id]) => Number(id));
      const wrong: string[] = [];
      let read = 0;
      for (const row of [0, ROWS / 2, ROWS - 1]) {
        await showRow(page, row);
        for (const [at, id] of await cellsOf(page, 'id')) {
          read++;
          if (Number(id) !== order[at]) wrong.push(`row ${at + 1} is id ${id}, not ${order[at]}`);
        }
      }
      if (wrong.length || read < 30) diff(`${title} sorted ${direction}`, `${wrong.length} of ${read} rows read: ${wrong.slice(0, 3).join('; ')}`);
      if (JSON.stringify(order.slice(0, 3)) !== JSON.stringify((direction === 'asc' ? column.asc : column.desc).slice(0, 3)) && column[direction].length >= 3) diff(`${title}: the SQL here and the ids by hand`, `${order.slice(0, 3)} and ${column[direction]}`);
    }
  }
}

/** One walk through the messy CSV's odd places, a screenshot at each, at
 *  one width in one theme. */
async function looks(name: string, phone: boolean, dark: boolean): Promise<number> {
  const browser = await ENGINES[name]!.launch(name === 'chromium' ? { channel: 'chromium' } : {});
  const where = `${name}-${phone ? 'phone' : 'wide'}-${dark ? 'dark' : 'light'}`;
  const context = await browser.newContext({ viewport: phone ? { width: 390, height: 844 } : { width: 1440, height: 900 }, hasTouch: phone, colorScheme: dark ? 'dark' : 'light' });
  const page = await context.newPage();
  const lines: string[] = [];
  let shot = 0;
  // Playwright's WebKit adds a `<style>` for a screenshot, which the page's
  // policy refuses: that one error, then, isn't the page's.
  let shooting = false;
  const look = async (what: string) => {
    await frames(page);
    // wait: fixed, a popup's or a sheet's 200 ms transition, which a screenshot would catch half drawn
    await page.waitForTimeout(300);
    shooting = true;
    await page.screenshot({ path: join(shots!, `${where}-${String(++shot).padStart(2, '0')}-${what}.png`) });
    await frames(page);
    shooting = false;
  };
  const step = async (what: string, run: () => Promise<unknown>) => {
    try {
      await run();
    } catch (error) {
      lines.push(`DIFF  looks, ${where}: ${what}: ${(error as Error).message.split('\n')[0]}`);
      await page.screenshot({ path: join(shots!, `${where}-stopped-${what}.png`) }).catch(() => {});
      for (let tries = 0; tries < 3; tries++) await page.keyboard.press('Escape');
    }
  };
  const side = phone ? '#log-sheet' : '#columns';
  const tab = (label: string) => page.click(`#log-sheet [role=tab]:has-text("${label}")`);
  const shut = async () => {
    await panel(page, 'log', false).catch(() => page.keyboard.press('Escape'));
    if (!phone) await panel(page, 'columns', false);
    else await page.waitForSelector('#log-sheet', { state: 'detached', timeout: STEP });
  };
  page.on('pageerror', (error) => lines.push(`DIFF  looks, ${where}: a page error: ${error.message}`));
  page.on('console', (message) => message.type() === 'error' && !(shooting && message.text().startsWith('Refused to apply a stylesheet')) && lines.push(`DIFF  looks, ${where}: a console error: ${message.text().slice(0, 300)}`));
  try {
    await page.goto(url.href);
    await openFile(page, PATHS.csv, 'picker');
    await look('open');
    await step('facts', async () => {
      if (phone) await page.locator('header button[aria-label^="Views: "]:visible').click();
      else await page.click('#file-menu');
      await page.waitForSelector('[data-read-facts]', { timeout: STEP });
      await look('facts');
      await page.click('[data-read-facts] [data-read-open]');
      await page.waitForSelector('[data-read-editor]', { timeout: STEP });
      await look('read-editor');
      await page.keyboard.press('Escape');
      await page.waitForSelector('[data-read-popup]', { state: 'detached', timeout: STEP });
    });
    for (const column of ['city', 'say "hi"', 'story', 'at', 'last, first'])
      await step(`profile of ${column}`, async () => {
        await panel(page, phone ? 'log' : 'columns', true);
        if (phone) await tab('Columns');
        const index = (await view(page)).columns.findIndex((other) => other.name === column);
        await page.click(`${side} button[data-column="${index}"]`);
        await page.waitForSelector(`${side} [data-profile]:is([data-stage=exact], [data-stage=failed])[aria-busy=false]`, { timeout: STEP });
        await look(`profile-${column.replace(/\W+/g, '-')}`);
        await page.click(`${side} button[data-column="${index}"]`);
      });
    await step('the panels closed', shut);
    await step('a month', async () => {
      await editorOn(page, 'day', 'is between');
      const editor = page.locator('[data-menu] [role=group][aria-label=Filter]');
      await editor.getByLabel('From', { exact: true }).fill('2025-03-01');
      await editor.getByLabel('To', { exact: true }).fill('2025-03-31');
      await look('month-editor');
      await editor.getByRole('button', { name: 'Apply' }).click();
      await until(page, async () => (await view(page)).filters?.length ?? 0, (n) => n === 1);
      await rest(page);
      await look('month');
      await act(page, 'clear all');
    });
    await step("a checklist's values", async () => {
      await editorOn(page, 'city', 'is any of');
      await page.waitForSelector('[data-preview=values]', { timeout: STEP });
      await look('checklist');
      await page.locator('[data-menu]').getByRole('button', { name: 'Cancel' }).click();
      await page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP });
    });
    await step('the largest scores', async () => {
      await act(page, 'pin score');
      await act(page, 'sort score desc');
      await look('sorted');
      await act(page, 'clear all');
      await act(page, 'unpin score');
    });
    await step('a cell', async () => {
      await cellMenu(page, 'story', 7);
      await look('cell-menu');
      await runItem(page, /^Focus row in panel$/);
      await page.waitForSelector('#row-view [data-field]', { timeout: STEP });
      await look('row');
      await shut();
    });
    await step('a value too long to keep', async () => {
      await cellMenu(page, 'story', 4321);
      await runItem(page, /^Keep rows with this value$/);
      await rest(page);
      await look('long-kept');
      await act(page, 'clear all').catch(() => {});
    });
    await step('find', async () => {
      await page.locator('#toolbar').getByRole('button', { name: /^Find/ }).click();
      await page.locator('#find input').fill('new york');
      await page.locator('#find input').press('Enter');
      await until(page, () => page.evaluate(() => document.querySelector('#find [role=status]')?.textContent ?? ''), (text) => /^1 of /.test(text));
      await look('find');
      await page.locator('#find').getByRole('button', { name: 'Close find' }).click();
    });
    await step('duplicates', async () => {
      await act(page, 'duplicates city');
      await rest(page);
      await look('duplicates');
    });
  } catch (error) {
    lines.push(`DIFF  looks, ${where}: stopped: ${(error as Error).message.slice(0, 400)}`);
    await page.screenshot({ path: join(shots!, `${where}-stopped.png`) }).catch(() => {});
  }
  await browser.close();
  lines.push(`      looks, ${where}: ${shot} screenshots`);
  console.log(lines.join('\n'));
  return lines.filter((line) => line.startsWith('DIFF')).length;
}

// ------------------------------------------------------------------ the runs

const known: Record<string, Known> = {};
for (const kind of ['csv', 'parquet'] as const) known[kind] = await messy(kind);
if (!existsSync(PATHS.csv)) throw new Error('no drop/messy.csv: just tycho messy-files');
if (files.includes('gz') && jobs.includes('open')) writeFileSync(PATHS.gz, gzipSync(readFileSync(PATHS.csv)));
const JOBS: Record<string, { over: File[]; parts: number; run: (visit: Visit, known: Record<string, Known>) => Promise<void> }> = {
  open: { over: ['csv', 'gz', 'x6'], parts: 1, run: openJob },
  month: { over: ['csv', 'parquet', 'gcat'], parts: 1, run: monthJob },
  column: { over: ['csv', 'parquet', 'gcat', 'x6'], parts: 2, run: columnJob },
  repeats: { over: ['csv', 'parquet', 'gcat'], parts: 3, run: repeatsJob },
  find: { over: ['csv', 'parquet', 'gcat', 'x6'], parts: 3, run: findJob },
  keep: { over: ['csv', 'parquet'], parts: 4, run: keepJob },
  sort: { over: ['csv', 'parquet'], parts: 4, run: sortJob },
};

/** One job over one file in one engine, in a page of its own: its lines,
 *  said together at its end. */
async function visit(job: string, file: File, name: string, part: number, parts: number): Promise<number> {
  const browser = await ENGINES[name]!.launch(name === 'chromium' ? { channel: 'chromium' } : {});
  const where = `${job}, ${name}, ${basename(PATHS[file])}${parts > 1 ? ` ${part + 1}/${parts}` : ''}`;
  const started = Date.now();
  const lines: string[] = [];
  let differ = 0;
  const diff: Say = (what, detail) => {
    differ++;
    lines.push(`DIFF  ${where}: ${what}: ${detail}`);
  };
  const note: Say = (what, detail) => void lines.push(`      ${where}: ${what}: ${detail}`);
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  page.on('pageerror', (error) => diff('a page error', error.message));
  page.on('console', (message) => message.type() === 'error' && diff('a console error', message.text().slice(0, 300)));
  // Each text the page writes to the clipboard, kept.
  await page.addInitScript(() => {
    const kept: (string | Promise<string>)[] = [];
    (globalThis as CheckGlobal).__sweepWrites = kept;
    const writeText = Clipboard.prototype.writeText;
    Clipboard.prototype.writeText = function (text) {
      kept.push(text);
      return writeText.call(this, text);
    };
    const write = Clipboard.prototype.write;
    Clipboard.prototype.write = function (items) {
      for (const item of items) if (item.types.includes('text/plain')) kept.push(item.getType('text/plain').then((blob) => blob.text()));
      return write.call(this, items);
    };
  });
  try {
    await page.goto(url.href);
    await JOBS[job]!.run({ page, browser: name, file, mine: (all) => all.filter((_, at) => at % parts === part), diff, note }, known);
  } catch (error) {
    diff('stopped', error instanceof Error ? error.message.slice(0, 600) : String(error));
    if (shots) await page.screenshot({ path: join(shots, `stopped-${job}-${name}-${file}.png`) }).catch(() => {});
  }
  await browser.close();
  lines.push(`      ${where}: ${((Date.now() - started) / 1000).toFixed(0)} s, ${differ} differences`);
  console.log(lines.join('\n'));
  return differ;
}

if (shots) mkdirSync(shots, { recursive: true });
const work: (() => Promise<number>)[] = [];
const alone: (() => Promise<number>)[] = [];
if (jobs.includes('cells'))
  for (const kind of ['csv', 'parquet'] as const) {
    if (!files.includes(kind)) continue;
    const columns = EXPECTED.filter((column) => !column.only || column.only === kind);
    const values: Truth = { columns, values: await truth(kind, columns) };
    for (const name of browsers) work.push(() => cells(name, kind, values));
  }
for (const [job, { over, parts: split }] of Object.entries(JOBS)) {
  if (!jobs.includes(job)) continue;
  for (const file of over.filter((file) => files.includes(file))) {
    if (!existsSync(PATHS[file])) {
      console.log(`skip  ${job}, ${basename(PATHS[file])}: not built`);
      continue;
    }
    // GCAT's and the 1 GB CSV's asks are few: one page.
    const parts = file === 'gcat' || file === 'x6' ? 1 : split;
    for (const name of browsers) for (let part = 0; part < parts; part++) (file === 'x6' ? alone : work).push(() => visit(job, file, name, part, parts));
  }
}
if (jobs.includes('looks')) {
  if (shots) for (const name of browsers) for (const phone of [false, true]) for (const dark of [false, true]) work.push(() => looks(name, phone, dark));
  else console.log('skip  looks: no --shots <folder>');
}
let differ = 0;
const run = (queue: (() => Promise<number>)[], pages: number) =>
  Promise.all(
    Array.from({ length: pages }, async () => {
      for (let next = queue.shift(); next; next = queue.shift()) {
        const found = await next();
        differ += found;
      }
    }),
  );
await run(work, 6);
await run(alone, 1);
console.log(differ ? `${differ} differences` : "ok  every value is the file's");
if (differ) process.exitCode = 1;
