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
// - `total` (messy, every column; GCAT): what's selected totaled and copied:
//   a column by its header, blocks across unlike columns, whole rows by the
//   gutter, every cell, and again under a filter and a sort.
// - `group` (messy, every column; GCAT): each column as a key with another's
//   sum, summed up by another key, and spread as a pivot, dates by a period,
//   the totals row, and the rows behind a group and a pivot's cells; once
//   through the group editor.
// - `back` (messy, GCAT): views of every kind kept, the tab closed, the file
//   dropped again, and each view's link followed by another visitor.
// - `away` (messy, GCAT): the rows filtered and sorted, a grouping, and a
//   pivot saved as CSV, Parquet, and JSONL and read on native DuckDB, the
//   copied SQL run there, and each file opened again. Its files stay in a
//   folder of the system's temp directory, listed at the end.
// - `looks` and `answers` (messy CSV): two walks through the same places at
//   1440 by 900 and at 390 by 844, dark and light, each a screenshot to read
//   (`--shots <folder>`; without it they are skipped): `looks` the jobs up to
//   `sort`, `answers` the four after it.
//
// It judges nothing for the reader: a difference is printed as it's met, and
// the run ends 1 where there are any. What each means is PLAN.md's "Found".
//
// Run on the release build (`just tycho preview`), after `just tycho
// messy-files` and `just tycho drop-files x6.csv` (without that one its jobs
// are skipped, and said). It writes `drop/messy.csv.gz` itself. A job over
// every column is split over several pages; six pages run at once, and the
// 1 GB CSV's, and WebKit's `away` (its profiles share one file storage), one
// at a time after them. Never two sweeps at once: twelve pages slow each
// other to half.
// Usage: node apps/tycho/perf/sweep.ts [url] [--jobs open,month,...]
//   [--files csv,parquet,gz,gcat,x6] [--browsers chromium,firefox,webkit]
//   [--shots <folder>]

import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { EXPECTED, LONG_NAME, type Shown } from '../data/messy-expected.ts';
import { Digits, parsed } from '../data/jsonl-lines.ts';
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
const jobs = list('jobs', ['cells', 'open', 'month', 'column', 'repeats', 'find', 'keep', 'sort', 'total', 'group', 'back', 'away', 'looks', 'answers']);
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
  __tychoView?: { columns: { name: string; type: string; hidden?: boolean }[]; source: { read?: unknown }; filters?: unknown[]; sort?: { column: string; direction: string } | null; of?: { grouping?: { across?: { of: number | null; values: unknown[] | null; other?: boolean } | null } } | null } | null;
  __tychoTable?: { rows: number; first: number; end: number; pending: number; failed: number; scrollX?: number; selection?: { kind?: string; head: [number, number] } | null; sort?: unknown };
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
async function drawn(page: Page, into: Map<string, (string | undefined)[]>, rows = ROWS): Promise<void> {
  for (let row = 0; row < rows; ) {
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
    if (last <= row && row < rows - 1) throw new Error(`no row past ${row + 1} was drawn`);
    row = last >= rows - 1 ? rows : last;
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

/** `path` opened, its rows in: how long it took. A file that may be refused
 *  (`refusable`) is waited for until it opens or something is said. */
async function openFile(page: Page, path: string, how: 'picker' | 'drop', refusable = false): Promise<number> {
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
    ([name, refusable]) => {
      const at = (globalThis as CheckGlobal).__tychoWorkbench;
      return (at?.state === 'open' && at.name === name && at.ingest !== 'loading') || (refusable && !!at?.notice);
    },
    [basename(path), refusable] as const,
    { timeout: refusable ? STEP : LONG, polling: 50 },
  );
  // Refused, the page is where it was, or its first screen with no file.
  if (!refusable || (await page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench?.name)) === basename(path)) await rest(page, LONG);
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
/** What a job that needs more than its page is given: another page of the
 *  same visitor's (or of `someone` else's), and a folder for its files. */
interface Rig {
  page(someone?: boolean): Promise<Page>;
  folder: string;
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

// ------------------------------------------- the jobs, totals to files saved

interface Column {
  read: string;
  /** The type its values mean, and the one the page reads it as. */
  type: string;
  page?: string;
}
const titled = (name: string) => name.replace(/\s/g, ' ').slice(0, 24);
const grouped = (n: number) => n.toLocaleString('en-US');

/** A file's rows as one native relation, its columns under the page's names
 *  and the types their values mean, and its rows' count. */
async function relation(page: Page, file: File, known: Record<string, Known>): Promise<{ from: string; columns: Column[]; rows: number }> {
  const read = (await view(page)).columns;
  if (file !== 'gcat') return { from: known[file]!.table, columns: known[file]!.columns.map((column, at) => ({ read: column.read, type: column.type, page: read[at]!.type })), rows: ROWS };
  const from = `read_parquet(${literal(PATHS.gcat)})`;
  const columns = (await rowsOf(`SELECT column_name, column_type FROM (DESCRIBE SELECT * FROM ${from})`)) as [string, string][];
  if (JSON.stringify(read.map((column) => column.name)) !== JSON.stringify(columns.map(([name]) => name))) throw new Error('the page names the columns of GCAT otherwise');
  return { from, columns: columns.map(([read, type]) => ({ read, type, page: type })), rows: Number((await oneOf(`SELECT count(*) FROM ${from}`))[0]) };
}
/** `columns` of `sql`'s rows as text, a row at a time. */
const texts = async (columns: string[], rest: string) => (await rowsOf(`SELECT ${columns.map((name) => `${quoted(name)}::VARCHAR`).join(', ')} ${rest}`)) as Text[][];

/** Up to four kinds of difference between two columns of values, or null. */
function unlike(got: (Text | undefined)[], want: Text[], alike: (got: Text | undefined, want: Text) => boolean): string | null {
  const wrong = want.flatMap((value, row) => (alike(got[row], value) ? [] : [row]));
  if (!wrong.length && got.length === want.length) return null;
  const kinds = new Map<string, number>();
  for (const row of wrong) {
    const pair = `${short(got[row])} for ${short(want[row])}`;
    if (kinds.size < 4 && !kinds.has(pair)) kinds.set(pair, row + 1);
  }
  return `${wrong.length} of ${want.length}${got.length === want.length ? '' : ` (${got.length} there)`}: ${[...kinds].map(([pair, row]) => `row ${row}: ${pair}`).join('; ')}`;
}

/** A spreadsheet's tab-separated text as rows of cells. */
function pasted(text: string): string[][] {
  const rows: string[][] = [[]];
  let at = 0;
  for (;;) {
    let cell = '';
    if (text[at] === '"') {
      for (at++; at < text.length; at++) {
        if (text[at] !== '"') cell += text[at];
        else if (text[at + 1] === '"') cell += text[at++];
        else break;
      }
      at++;
    } else for (; at < text.length && text[at] !== '\t' && text[at] !== '\n'; at++) cell += text[at];
    rows.at(-1)!.push(cell);
    if (at >= text.length) return rows;
    if (text[at] === '\n') rows.push([]);
    at++;
  }
}
const writes = (page: Page) => page.evaluate(async () => Promise.all(((globalThis as CheckGlobal).__sweepWrites ?? []).map((text) => Promise.resolve(text).catch((error: Error) => `the copy failed: ${error.message}`))));
/** What `press` puts on the clipboard, or null where it puts nothing. */
async function clipboard(page: Page, press: () => Promise<unknown>, timeout = STEP): Promise<string | null> {
  const had = (await writes(page)).length;
  await press();
  const all = await until(page, () => writes(page), (all) => all.length > had, timeout);
  return all.length > had ? all.at(-1)! : null;
}
const copyKeys = (page: Page) => page.keyboard.press('ControlOrMeta+C');

const selected = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoTable?.selection ?? null);
/** `name`'s column selected by a press on its header, past its icon. */
async function pickColumn(page: Page, name: string): Promise<void> {
  const at = await sight(page, name);
  const index = at.columns.findIndex((column) => column.name === name);
  await press(page, at.column.x + Math.min(at.column.width / 2 + 10, 150), at.top - at.rowHeight / 2);
  const now = await until(page, () => selected(page), (now) => now?.kind === 'columns' && now.head[1] === index);
  if (now?.kind !== 'columns' || now.head[1] !== index) throw new Error(`${titled(name)}'s header pressed selects ${JSON.stringify(now)}`);
}
/** A block from `a`'s cell to `b`'s, `rows` of the view's rows from its
 *  first: a press, then a Shift-press. */
async function pickBlock(page: Page, a: string, b: string, rows: number): Promise<void> {
  await showRow(page, 0);
  const from = await sight(page, a);
  await press(page, from.column.x + Math.min(40, from.column.width / 2), from.top + from.rowHeight / 2);
  const to = await sight(page, b);
  await page.keyboard.down('Shift');
  await press(page, to.column.x + Math.min(40, to.column.width / 2), to.top + to.rowHeight * (rows - 0.5));
  await page.keyboard.up('Shift');
  const now = await until(page, () => selected(page), (now) => now?.kind === 'cells' && now.head[0] === rows - 1);
  if (now?.head[0] !== rows - 1) throw new Error(`a block of ${rows} rows from ${titled(a)} to ${titled(b)} selects ${JSON.stringify(now)}`);
}

interface Readout {
  lead: string;
  figures: Record<string, { text: string; exact: string }>;
}
/** The status bar's readout once it has held still for half a second. */
async function readout(page: Page): Promise<Readout> {
  const read = () =>
    page.evaluate(() => {
      const at = document.querySelector('[data-readout]');
      if (!at) return null;
      const figures: Record<string, { text: string; exact: string }> = {};
      for (const figure of at.querySelectorAll<HTMLElement>('[data-figure]')) {
        const text = figure.lastElementChild?.textContent ?? '';
        figures[figure.dataset.figure!] = { text, exact: figure.getAttribute('title') ?? text };
      }
      return { lead: at.querySelector('[data-readout-head]')?.getAttribute('title') ?? '', figures };
    });
  const end = Date.now() + TIMEOUT;
  let last = '';
  let since = Date.now();
  for (;;) {
    const now = await read();
    const text = JSON.stringify(now);
    if (text !== last) [last, since] = [text, Date.now()];
    else if (now && !now.lead.includes('reading…') && Date.now() - since > 500) return now;
    if (Date.now() > end) throw new Error(`the readout never settled: ${text}`);
    // wait: poll
    await page.waitForTimeout(50);
  }
}

const near = (a: number, b: number, within = 1e-12) => Object.is(a, b) || Math.abs(a - b) <= within * Math.max(Math.abs(a), Math.abs(b));
const plain = (text: string) => Number(text.replaceAll(',', '').replace(/^(-?)inf$/, '$1Infinity').replace('nan', 'NaN'));

/** The readout over `columns` of the rows of `from`, against SQL by hand:
 *  what differs. */
async function readoutOff(at: Readout, head: string, from: string, columns: Column[]): Promise<string[]> {
  const off: string[] = [];
  const odd = ({ read, type }: Column) => (type === 'DOUBLE' ? `(isnan(${quoted(read)}) OR isinf(${quoted(read)}))` : isTime(type) ? `NOT isfinite(${quoted(read)})` : 'false');
  const counts = await oneOf(
    `SELECT count(*), ${columns.map((column) => `count(*) FILTER (${quoted(column.read)} IS NULL)`).join(' + ')}, ${columns.map((column) => `count(*) FILTER (${quoted(column.read)} IS NOT NULL AND ${odd(column)})`).join(' + ')} FROM ${from}`,
  );
  const [rows, nulls, nonfinite] = counts.map(Number) as [number, number, number];
  const parts = at.lead.split(' · ');
  const said = (word: RegExp) => numbered(parts.find((part) => word.test(part)) ?? '0');
  const cells = `${grouped(rows * columns.length)} cells`;
  if (!at.lead.startsWith(`${head}${head ? ' · ' : ''}${cells}`)) off.push(`head ${short(at.lead)} for ${short(`${head}${head ? ' · ' : ''}${cells}`)}`);
  if (said(/^[\d,]+ nulls?$/) !== nulls) off.push(`its nulls in ${short(at.lead)} for ${nulls}`);
  const numbers = columns.filter(({ type }) => isNumber(type));
  const times = columns.filter(({ type }) => isTime(type));
  if ((numbers.length || times.length) && said(/infinite or NaN$/) !== nonfinite) off.push(`its infinite or NaN in ${short(at.lead)} for ${nonfinite}`);
  const figure = (name: string, right: (exact: string) => boolean, want: Text) => {
    const written = at.figures[name];
    if (want === null ? written && written.text !== '—' : !written || !right(written.exact)) off.push(`${name} ${short(written?.exact)} for ${want}`);
  };
  if (numbers.length) {
    const exact = numbers.every(({ type, page }) => type !== 'DOUBLE' && page !== 'DOUBLE');
    const each = numbers.map((column) => `SELECT ${quoted(column.read)}::${exact ? 'DECIMAL(38,2)' : 'DOUBLE'} AS x FROM ${from} WHERE ${quoted(column.read)} IS NOT NULL AND NOT ${odd(column)}`).join(' UNION ALL ');
    const [sum, least, most, count] = await oneOf(`SELECT sum(x), min(x), max(x), count(x) FROM (${each})`);
    const mean = sum === null ? null : exact ? (await oneOf(`SELECT (${literal(sum!)}::DECIMAL(38,2)::DOUBLE / ${count})::VARCHAR`))[0]! : String(Number(sum) / Number(count));
    const right = (want: Text) => (written: string) => (exact ? digits(written.replaceAll(',', '')) === digits(want!) : near(plain(written), Number(want), 1e-9));
    figure('Sum', right(sum!), sum!);
    figure('Avg', (written) => near(plain(written), Number(mean)), mean);
    figure('Min', right(least!), least!);
    figure('Max', right(most!), most!);
    if (columns.some(({ type }) => !isNumber(type)) && said(/^[\d,]+ numbers?$/) !== Number(count)) off.push(`its numbers in ${short(at.lead)} for ${count}`);
  } else if (times.length === 1) {
    const [column] = times as [Column];
    const c = quoted(column.read);
    const [first, last] = (await oneOf(`SELECT (min(${c}) FILTER (isfinite(${c})))::VARCHAR, (max(${c}) FILTER (isfinite(${c})))::VARCHAR FROM ${from}`)) as [Text, Text];
    figure('Earliest', (written) => same(written, first, column.type), first);
    figure('Latest', (written) => same(written, last, column.type), last);
  } else if (!times.length && Object.keys(at.figures).length) off.push(`figures ${JSON.stringify(at.figures)} for text`);
  return off;
}
const asSaid = (at: Readout) => `${at.lead} | ${Object.entries(at.figures).map(([name, { text, exact }]) => `${name} ${text}${text === exact ? '' : ` (${exact})`}`).join(', ')}`;

/** What a copy holds of a value: NULL as nothing, as its README says. */
const copiedAs = (type: string) => (got: Text | undefined, want: Text) => (want === null ? got === '' : same(got ?? undefined, want, type));

async function totalJob({ page, file, mine, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const { from, columns, rows } = await relation(page, file, known);
  const picked = file === 'gcat' ? columns.filter(({ read }) => ['mass_kg', 'launch_date', 'launch_time', 'crewed', 'satcat_no', 'alt_names'].includes(read)) : columns;
  /** The selection copied by its keys, against rows of values. */
  const copyOff = async (what: string, of: Column[], want: Text[][]) => {
    const text = await clipboard(page, () => copyKeys(page), TIMEOUT);
    if (text === null) return diff(`${what}, copied`, `nothing: ${await noticeOf(page)}`);
    const got = pasted(text);
    if (got.some((row) => row.length !== of.length)) return diff(`${what}, copied`, `a row of ${got.find((row) => row.length !== of.length)!.length} cells for ${of.length}: ${short(text)}`);
    for (const [at, column] of of.entries()) {
      const off = unlike(got.map((row) => row[at]!), want.map((row) => row[at]!), copiedAs(column.type));
      if (off) diff(`${what}, copied: ${titled(column.read)}`, off);
    }
  };
  // A column whole, by its header: its figures, then its copy.
  for (const column of mine(picked)) {
    await pickColumn(page, column.read);
    const at = await readout(page);
    const off = await readoutOff(at, column.read, from, [column]);
    if (off.length) diff(`${titled(column.read)}, the column selected`, `${off.join('; ')} | ${asSaid(at)}`);
    else note(`${titled(column.read)} selected`, asSaid(at));
    await copyOff(titled(column.read), [column], await texts([column.read], `FROM ${from}`));
  }
  if (mine([0, 1, 2, 3]).includes(0)) {
    const names = columns.map(({ read }) => read);
    const between = (a: string, b: string) => columns.slice(names.indexOf(a), names.indexOf(b) + 1);
    // Blocks, one across unlike columns; whole rows; every cell.
    const blocks = file === 'gcat' ? [['mass_kg', 'mass_kg'], ['launch_date', 'launch_time']] : [['price', 'last, first'], ['select', 'city'], ['line\nbreak', 'price'], ['score', 'day'], ['odd day', 'at'], ['id', LONG_NAME]];
    const over = async (what: string, order: string, where: string) => {
      const numberedRows = `(SELECT * FROM (SELECT row_number() OVER () AS n__, * FROM ${from}) WHERE ${where} ORDER BY ${order} LIMIT 19)`;
      for (const [a, b] of blocks as [string, string][]) {
        const of = between(a, b).length ? between(a, b) : between(b, a);
        await pickBlock(page, of[0]!.read, of.at(-1)!.read, 19);
        const at = await readout(page);
        const off = await readoutOff(at, '', numberedRows, of);
        const title = `${what}, ${titled(a)} to ${titled(b)}`;
        if (off.length) diff(title, `${off.join('; ')} | ${asSaid(at)}`);
        else note(title, asSaid(at));
        await copyOff(title, of, await texts(of.map(({ read }) => read), `FROM ${numberedRows}`));
      }
    };
    await over('19 rows', 'n__', 'true');
    // Whole rows, by the gutter's numbers.
    await showRow(page, 0);
    const place = await placed(page);
    const gutter = await page.evaluate(() => document.querySelector('#table-slot canvas')!.getBoundingClientRect().left + 10);
    await press(page, gutter, place.top + place.rowHeight / 2);
    await page.keyboard.down('Shift');
    await press(page, gutter, place.top + place.rowHeight * 4.5);
    await page.keyboard.up('Shift');
    const five = await readout(page);
    if (!five.lead.startsWith(`5 rows · ${grouped(5 * columns.length)} cells`)) diff('five whole rows', asSaid(five));
    else note('five whole rows', asSaid(five));
    await copyOff('five whole rows', columns, await texts(names, `FROM ${from} LIMIT 5`));
    // Every cell; its copy is past what the keys take.
    await page.keyboard.press('ControlOrMeta+A');
    const all = await readout(page);
    const allOff = await readoutOff(all, 'Every cell', from, columns);
    if (allOff.length) diff('every cell', `${allOff.join('; ')} | ${asSaid(all)}`);
    else note('every cell', asSaid(all));
    const taken = await clipboard(page, () => copyKeys(page), 2000);
    note('every cell copied', taken === null ? `nothing: ${await noticeOf(page)}` : `${taken.length} characters`);
    await page.keyboard.press('Escape');
    // Under a filter and a sort.
    const [filter, sort, where, order] = file === 'gcat' ? [{ column: 'orbit', op: '=', value: 'Medium Earth' }, { column: 'mass_kg', direction: 'desc' }, "orbit = 'Medium Earth'", 'mass_kg DESC NULLS LAST, n__'] : [{ column: 'city', op: '=', value: 'NY' }, { column: 'price', direction: 'desc' }, "city = 'NY'", 'price DESC, n__'];
    await act(page, { actions: [{ filter }, { sort }] });
    await over('19 rows filtered and sorted', order!, where!);
    const total = columns.find(({ read }) => read === (file === 'gcat' ? 'mass_kg' : 'price'))!;
    await pickColumn(page, total.read);
    const under = await readout(page);
    const underOff = await readoutOff(under, total.read, `(SELECT * FROM ${from} WHERE ${where})`, [total]);
    if (underOff.length) diff(`${total.read} under a filter`, underOff.join('; '));
    else note(`${total.read} under a filter`, asSaid(under));
    note('its rows', grouped(rows));
  }
}

/** `run`, which opens a view in front: null once it's there and at rest, or
 *  the words said where none came. */
async function opens(page: Page, run: () => Promise<unknown>): Promise<string | null> {
  const had = new Set((await views(page)).map((view) => view.id));
  const said = await run();
  const now = await until(page, () => views(page), (all) => all.some((view) => view.current && !had.has(view.id)), 4000);
  const front = now.find((view) => view.current)!;
  if (had.has(front.id)) return `${typeof said === 'string' ? said : ''} ${await noticeOf(page)}`.trim();
  await rest(page);
  const failed = (await views(page)).find((view) => view.current)?.error;
  return failed ? `it failed: ${JSON.stringify(failed)}` : null;
}
/** The view in front closed by `undo` of the step that opened it. */
async function shut(page: Page): Promise<void> {
  const had = (await views(page)).length;
  await act(page, 'undo');
  const now = await until(page, () => views(page), (all) => all.length < had);
  if (now.length >= had) throw new Error(`undo left ${now.map((view) => view.name).join(', ')}`);
  await rest(page);
}
/** The first `most` rows of the shown grouping, a column's drawn texts at a
 *  time, by its header. */
async function table(page: Page, most: number): Promise<Map<string, string[]>> {
  const rows = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!.rows);
  if (rows) await showRow(page, 0);
  const all = new Map<string, string[]>();
  for (const { name } of (await view(page)).columns) {
    const cells = await cellsOf(page, name);
    all.set(name, Array.from({ length: Math.min(rows, most) }, (_, row) => cells.get(row) ?? '(not drawn)'));
  }
  return all;
}
/** The totals row, by the header each total is under. */
async function totals(page: Page): Promise<Record<string, string>> {
  const { columns } = await placed(page);
  const cells = await page.evaluate(() => [...document.querySelectorAll<HTMLElement>('#totals [data-total]')].map((cell) => ({ text: cell.title || cell.dataset.total!, left: cell.getBoundingClientRect().left, width: cell.getBoundingClientRect().width })));
  return Object.fromEntries(cells.map(({ text, left, width }) => [columns.find((column) => !column.hidden && Math.abs(column.x - left) <= 1 && Math.abs(column.width - width) <= 1)?.name ?? `(under no column at ${left})`, text]));
}
/** Whether a figure drawn is native DuckDB's `want`, text of `type`. */
function figured(got: string | undefined, want: Text, type: string): boolean {
  if (got === undefined) return false;
  if (want === null) return got === 'NULL';
  if (type === 'DOUBLE') return near(plain(got), plain(want), 1e-9);
  return isNumber(type) ? digits(got.replaceAll(',', '')) === digits(want) : same(got, want, type);
}
const summariesOf = (type: string) => (isNumber(type) ? ['sum', 'avg', 'min', 'max', 'median', 'distinct', 'count'] : isTime(type) ? ['min', 'max', 'median', 'distinct', 'count'] : ['distinct', 'count']);

/** A cell's rows opened from its menu, and the view closed again: what the
 *  menu offered and the rows it opened, or null where it offers none. */
async function rowsBehind(page: Page, name: string, row: number): Promise<{ item: string; rows: number; back?: boolean } | null> {
  await cellMenu(page, name, row);
  const offered = /^Show (this |these )?[\d,]+ rows?$|^Show this cell's rows$/;
  const items = await until(page, () => menuItems(page), (items) => items.some((item) => offered.test(item)), 1000);
  const item = items.find((item) => offered.test(item));
  if (!item) {
    await closeMenu(page);
    return null;
  }
  const refused = await opens(page, () => runItem(page, offered));
  if (refused !== null) return { item: `${item}, then: ${refused}`, rows: NaN };
  const count = await countOf(page);
  await shut(page);
  // The menu can open again by itself as its view closes (PLAN.md, "Found"),
  // and takes the wheel from the steps after it.
  const back = (await page.locator('[data-menu]').count()) > 0;
  if (back) await dismiss(page);
  return { item, rows: numbered(count) || 0, back };
}

async function groupJob({ page, file, mine, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const { from, columns, rows } = await relation(page, file, known);
  const typeOf = (name: string) => columns.find(({ read }) => read === name)!.type;
  /** What a sum or another figure of it is exact in. */
  const sumOf = (name: string) => (columns.find(({ read }) => read === name)!.page === 'DOUBLE' ? 'DOUBLE' : typeOf(name));
  const gcat = file === 'gcat';
  const total = gcat ? 'mass_kg' : 'price';

  // Through the editor, as a visitor does it: a key and a sum, then a pivot.
  if (mine([0, 1, 2, 3, 4, 5])[0] === 0) {
    await panel(page, 'columns', true);
    const [key, spread] = gcat ? ['country', 'orbit'] : ['city', 'label'];
    const editor = page.locator('[data-group-editor]');
    const choose = async (label: string | RegExp, option: string) => {
      await editor.getByLabel(label, typeof label === 'string' ? { exact: true } : {}).first().click();
      await page.getByRole('option').filter({ has: page.getByText(option, { exact: true }) }).first().click();
      await page.waitForSelector('[role=listbox]', { state: 'hidden', timeout: STEP });
    };
    const refused = await opens(page, async () => {
      await page.click('section[aria-label=Views] [data-new-view]');
      await page.locator('[data-plus-menu] [role=menuitem]').first().click();
      await editor.waitFor({ timeout: STEP });
      await choose('Key', key!);
      await editor.getByRole('button', { name: 'Add a value' }).click();
      await choose('Function', 'sum of');
      await choose(/^The column, /, total);
      note('the editor\'s line', (await editor.locator('[data-line]').textContent()) ?? '');
      await editor.getByRole('button', { name: 'Group', exact: true }).click();
    });
    if (refused !== null) diff('grouped by the editor', refused);
    else {
      const want = (await rowsOf(`SELECT ${quoted(key!)}, count(*)::VARCHAR, sum(${total})::VARCHAR FROM ${from} GROUP BY 1 ORDER BY count(*) DESC, 1 NULLS LAST LIMIT 12`)) as Text[][];
      const got = await table(page, 12);
      for (const [at, name] of [key!, 'count', `sum(${total})`].entries()) {
        const off = unlike(got.get(name) ?? [], want.map((row) => row[at]!), (got, want) => figured(got ?? undefined, want, at === 0 ? 'VARCHAR' : at === 1 ? 'BIGINT' : sumOf(total)));
        if (off) diff(`grouped by the editor: ${name}`, off);
      }
      note('grouped by the editor', `${await countOf(page)}; ${JSON.stringify(await totals(page))}`);
      await shut(page);
    }
    const none = await opens(page, async () => {
      await page.click('section[aria-label=Views] [data-new-view]');
      await page.locator('[data-plus-menu] [role=menuitem]').first().click();
      await editor.waitFor({ timeout: STEP });
      await choose('Key', key!);
      await choose('Pivot column', spread!);
      const said = await until(page, async () => (await editor.locator('[data-spread]:not([data-reading])').allTextContents()).join(' '), (text) => text !== '');
      note("the pivot's line", said);
      await editor.getByRole('button', { name: 'Pivot', exact: true }).click();
    });
    if (none !== null) diff('pivoted by the editor', none);
    else {
      note('pivoted by the editor', `${await countOf(page)}; ${(await view(page)).columns.map(({ name }) => name).join(', ')}; ${JSON.stringify(await totals(page))}`);
      await shut(page);
    }
    await panel(page, 'columns', false);
  }

  const keys = gcat ? columns.filter(({ read }) => ['orbit', 'owner', 'launch_date'].includes(read)) : columns;
  for (const column of mine(keys)) {
    const name = column.read;
    const title = titled(name);
    const c = quoted(name);
    // Its values as keys: each group's rows, and another column's total.
    // An interval's by its text, since DuckDB calls a month 30 days.
    const by = column.type === 'INTERVAL' ? `${c}::VARCHAR` : c;
    const groups = (await rowsOf(`SELECT ${by}::VARCHAR, count(*)::VARCHAR, sum(${total})::VARCHAR FROM ${from} GROUP BY ${by} ORDER BY count(*) DESC, ${by} NULLS LAST`)) as [Text, string, Text][];
    const refused = await opens(page, () => act(page, { group: { keys: [name], summaries: ['count', `sum(${total})`] } }));
    if (refused !== null) diff(`grouped by ${title}`, refused);
    else {
      const count = await countOf(page);
      if (numbered(count) !== groups.length) diff(`grouped by ${title}: its groups`, `${count}, the file has ${groups.length}`);
      const got = await table(page, 20);
      const wrong: string[] = [];
      // Ties are the page's to order: each drawn group among the file's.
      const drawn = got.get(name) ?? got.values().next().value!;
      for (const [row, key] of drawn.entries()) {
        const found = groups.find(([value, n, sum]) => (value === null ? key === 'NULL' : same(key, value, column.type) || (column.type === 'DOUBLE' && Number(key) === Number(value))) && got.get('count')![row] === n && figured(got.get(`sum(${total})`)?.[row], sum, sumOf(total)));
        if (!found) wrong.push(`${short(key)} ${got.get('count')![row]} ${got.get(`sum(${total})`)?.[row]}`);
      }
      if (wrong.length) diff(`grouped by ${title}: groups not the file's`, `${wrong.length} of ${drawn.length}: ${wrong.slice(0, 5).join('; ')}, the file's ${groups.slice(0, 5).map((group) => `${short(group[0])} ${group[1]} ${group[2]}`).join('; ')}`);
      const foot = await totals(page);
      const sum = (await oneOf(`SELECT sum(${total}) FROM ${from}`))[0]!;
      if (numbered(foot.count ?? '') !== rows || !near(plain(foot[`sum(${total})`] ?? ''), Number(sum), 1e-9)) diff(`grouped by ${title}: its totals`, `${JSON.stringify(foot)} for ${rows} and ${sum}`);
      // The NULL group's rows, or the last one's drawn.
      const row = drawn.indexOf('NULL') >= 0 ? drawn.indexOf('NULL') : drawn.length - 1;
      const behind = await rowsBehind(page, name, row);
      if (behind?.back) note(`grouped by ${title}`, 'the menu open again by itself');
      if (!behind || String(behind.rows) !== got.get('count')![row] || numbered(behind.item) !== behind.rows) diff(`grouped by ${title}: the rows of ${short(drawn[row])}`, `${behind ? `"${behind.item}" opens ${behind.rows}` : 'none offered'}, the group has ${got.get('count')![row]}`);
      await shut(page);
    }

    // Its values summed up by another key.
    const other = gcat ? 'orbit' : name === 'label' ? 'category' : 'label';
    const functions = summariesOf(column.type);
    const said = await opens(page, () => act(page, { group: { keys: [other], summaries: functions.map((f) => `${f}(${name})`) } }));
    if (said !== null) diff(`${title} summed up by ${other}`, said);
    else {
      const sql = (f: string) => (f === 'distinct' ? `count(DISTINCT ${column.type === 'INTERVAL' ? `${c}::VARCHAR` : c})` // A mean or a median of what the page reads as doubles is a double.
        : `${f}(${c}${column.page === 'DOUBLE' && (f === 'avg' || f === 'median') ? '::DOUBLE' : ''})`);
      const want = (await rowsOf(`SELECT ${quoted(other)}, ${functions.map((f) => `(${sql(f)})::VARCHAR`).join(', ')} FROM ${from} GROUP BY 1 ORDER BY count(*) DESC, 1 NULLS LAST LIMIT 12`)) as Text[][];
      const whole = (await rowsOf(`SELECT ${functions.map((f) => `(${sql(f)})::VARCHAR`).join(', ')} FROM ${from}`))[0] as Text[];
      const got = await table(page, 12);
      const foot = await totals(page);
      const wrong: string[] = [];
      for (const [at, f] of functions.entries()) {
        const type = f === 'avg' || (f === 'median' && isNumber(column.type)) ? 'DOUBLE' : f === 'distinct' || f === 'count' ? 'BIGINT' : f === 'median' && column.type === 'DATE' ? 'TIMESTAMP' : column.page === 'DOUBLE' ? 'DOUBLE' : column.type;
        const header = `${f}(${name})`;
        const cells = got.get(header);
        if (!cells) {
          wrong.push(`no column ${short(header)} (${[...got.keys()].map((name) => short(name)).join(', ')})`);
          continue;
        }
        const off = unlike(cells, want.map((row) => row[at + 1]!), (got, want) => figured(got ?? undefined, want, type));
        if (off) wrong.push(`${f}: ${off}`);
        if (!figured(foot[header], whole[at]!, type)) wrong.push(`${f}'s total ${short(foot[header])} for ${whole[at]}`);
      }
      if (wrong.length) diff(`${title} summed up by ${other}`, wrong.join('; '));
      await shut(page);
    }

    // Spread as a pivot, then the rows of three of its cells.
    const hand = gcat ? null : known[file]!.columns.find(({ read }) => read === name)!.pivot;
    const month = hand?.month ?? (gcat && isTime(column.type));
    const over = gcat ? 'country' : name === 'label' ? 'category' : 'label';
    const failed = await opens(page, () => act(page, { group: { keys: [over], across: month ? { column: name, period: 'month' } : name } }));
    if (failed !== null) {
      diff(`${over} across ${title}`, failed);
      continue;
    }
    const across = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoView!.of?.grouping?.across ?? null))!;
    const headers = (await view(page)).columns.map((shown) => shown.name).slice(2);
    const values = across.values ?? [];
    const shown = values.filter((value) => value !== null).length;
    const foot = await totals(page);
    if (hand) {
      const [nulls, others] = [numbered(foot.NULL ?? '0'), numbered(foot.Other ?? '0')];
      if (shown !== hand.columns || nulls !== hand.null || others !== hand.other) diff(`${over} across ${title}: its columns`, `${shown} values, NULL ${nulls}, "Other" ${others}, for ${hand.columns}, ${hand.null}, and ${hand.other}: ${headers.slice(0, 8).map(short).join(', ')}`);
    }
    if (new Set(headers.map((header) => header.trim())).size < headers.length) note(`${over} across ${title}: headers alike but for a space`, headers.map(short).join(', '));
    // Each cell drawn, the file's rows of its key and value.
    const value = month ? `date_trunc('month', ${column.type.startsWith('TIMESTAMP WITH') ? `${c}::TIMESTAMP` : c})::DATE` : c;
    const crossed = (await rowsOf(`SELECT ${quoted(over)}, ${value}::VARCHAR, count(*) FROM ${from} GROUP BY ALL`)) as [Text, Text, bigint][];
    const type = month ? 'DATE' : column.type;
    const isValue = (at: number, text: Text) => text !== null && values[at] !== null && (type === 'BOOLEAN' ? String(values[at]) === text : isNumber(type) && type !== 'DOUBLE' ? digits(headers[at]!) === digits(text) : type === 'DOUBLE' ? near(plain(String(values[at])), plain(text), 0) || Number(values[at]) === Number(text) : same(String(values[at]), text, type));
    const got = await table(page, 12);
    const wrong: string[] = [];
    for (const [row, key] of got.get(over)!.entries())
      for (const [at, header] of headers.entries()) {
        const want = crossed.filter(([k, text]) => (k ?? 'NULL') === key && (at >= values.length ? text !== null && !values.some((_, at) => isValue(at, text)) : values[at] === null ? text === null : isValue(at, text))).reduce((sum, [, , n]) => sum + Number(n), 0);
        const cell = got.get(header)![row]!;
        if (Number(cell) !== want) wrong.push(`${short(key)}, ${short(header)}: ${cell} for ${want}`);
      }
    if (wrong.length) diff(`${over} across ${title}: its cells`, `${wrong.length}: ${wrong.slice(0, 5).join('; ')}`);
    for (const header of [...new Set([headers.find((_, at) => values[at] !== null && at < values.length), values.includes(null) ? headers[values.indexOf(null)] : undefined, across.other ? headers.at(-1) : undefined])]) {
      if (header === undefined) continue;
      const row = got.get(header)!.findIndex((cell) => Number(cell) > 0);
      if (row < 0) continue;
      const behind = await rowsBehind(page, header, row);
      if (behind?.back) note(`${over} across ${title}`, 'the menu open again by itself');
      if (!behind || behind.rows !== Number(got.get(header)![row])) diff(`${over} across ${title}: the rows of ${short(header)}`, `${behind ? `"${behind.item}" opens ${behind.rows}` : 'none offered'}, the cell says ${got.get(header)![row]}`);
    }
    note(`${over} across ${title}`, `${shown} of ${across.of} values${across.other ? ' and "Other"' : ''}: ${headers.slice(0, 7).map(short).join(', ')}`);
    await shut(page);
  }

  // Dates by a period.
  const periods: [string, string][] = gcat ? [['launch_date', 'year'], ['launch_time', 'hour']] : [['day', 'year'], ['day', 'quarter'], ['day', 'week'], ['day', 'weekday'], ['at', 'month'], ['at', 'hour'], ['at', 'day'], ['odd day', 'year'], ['odd day', 'month'], ...(file === 'parquet' ? ([['nanos', 'hour'], ['nanos', 'month']] as [string, string][]) : [])];
  for (const [name, period] of mine(periods)) {
    const c = `${quoted(name)}${typeOf(name).startsWith('TIMESTAMP') ? '::TIMESTAMP' : ''}`;
    const value = period === 'hour' ? `hour(${c})` : period === 'weekday' ? `isodow(${c})` : `date_trunc('${period}', ${c})::DATE`;
    const groups = new Set(((await rowsOf(`SELECT (${value})::VARCHAR, count(*) FROM ${from} GROUP BY 1`)) as [Text, bigint][]).map(([value, n]) => `${value ?? 'NULL'}: ${n}`));
    const refused = await opens(page, () => act(page, { group: { keys: [{ column: name, period }] } }));
    if (refused !== null) {
      diff(`${name} by ${period}`, refused);
      continue;
    }
    const got = await table(page, 20);
    const [keys] = got.values();
    const stray = keys!.map((key, row) => `${key}: ${got.get('count')![row]}`).filter((line) => !groups.has(line));
    const count = await countOf(page);
    if (numbered(count) !== groups.size || stray.length) diff(`${name} by ${period}`, `${count}, the file has ${groups.size}; not the file's: ${stray.slice(0, 5).join('; ')}, the file's ${[...groups].slice(0, 5).join('; ')}`);
    const behind = await rowsBehind(page, got.keys().next().value!, 0);
    if (String(behind?.rows) !== got.get('count')![0]) diff(`${name} by ${period}: the rows of ${keys![0]}`, `${JSON.stringify(behind)}, the group has ${got.get('count')![0]}`);
    await shut(page);
  }
}

/** The view in front as it's compared across visits: its state, its first
 *  rows as drawn, and its columns' widths. */
async function shot(page: Page): Promise<{ state: string; cells: string; widths: string }> {
  await rest(page);
  await until(
    page,
    () =>
      page.evaluate(() => {
        const g = globalThis as CheckGlobal;
        const names = (columns: { name: string; hidden?: boolean }[] = []) => columns.filter((column) => !column.hidden).map((column) => column.name).join('|');
        const sorted = !g.__tychoView?.sort || !!g.__tychoView.of || !!g.__tychoTable?.sort;
        return names(g.__tychoView?.columns) === names(g.__tychoTableLayout?.columns) && sorted && (g.__tychoTable?.rows === 0 || !!g.__tychoCells?.length);
      }),
    Boolean,
  );
  await rest(page);
  return page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const state = structuredClone(g.__tychoView!) as { source: { rows?: number } };
    delete state.source.rows;
    const first = g.__tychoTable!.first;
    const cells = (g.__tychoCells ?? []).filter((cell) => cell.row >= first && cell.row < first + 12).map((cell) => `${cell.row}:${cell.column}:${cell.exact}`).sort();
    return { state: JSON.stringify(state), cells: JSON.stringify(cells), widths: g.__tychoTableLayout!.columns.map((column) => `${column.name}=${Math.round(column.width)}`).join() };
  });
}
/** The view named `name` in front, by its row in the list. */
async function show(page: Page, name: string): Promise<void> {
  const target = (await views(page)).find((view) => view.name === name);
  if (!target) throw new Error(`no view ${short(name)} in ${(await views(page)).map((view) => view.name).join(', ')}`);
  if (!target.current) await page.click(`section[aria-label=Views] li[data-view="${target.id}"] [data-view-name]`);
  await until(page, () => views(page), (all) => all.find((view) => view.current)?.id === target.id);
  await rest(page);
}
const firstApart = (a: string, b: string) => {
  const at = [...a].findIndex((c, at) => c !== b[at]);
  return `${short(a.slice(Math.max(0, at - 40)))} then ${short(b.slice(Math.max(0, at - 40)))}`;
};

async function backJob({ page, file, diff, note }: Visit, _known: Record<string, Known>, rig: Rig): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', true);
  const keep = page.locator('[data-keep] [data-keep-switch]').first();
  await keep.click();
  await until(page, () => keep.getAttribute('aria-checked'), (on) => on === 'true');
  // Views of every kind, their filters and keys the odd names and values.
  const made: [string, object][] =
    file === 'gcat'
      ? [
          ['by orbit', { group: { keys: ['orbit'], summaries: ['sum(mass_kg)'] } }],
          ['by country across orbit', { group: { keys: ['country'], across: 'orbit' } }],
          ['duplicates', { duplicates: ['name'] }],
        ]
      : [
          ['a grouping', { group: { keys: ['say "hi"', 'note'], summaries: ['sum(price)', 'median(day)'] } }],
          ['a pivot', { group: { keys: ['label'], across: 'last, first' } }],
          ['a pivot by month', { group: { keys: ['city'], across: { column: 'at', period: 'month' } } }],
          ['duplicates', { duplicates: ['note', 'select'] }],
        ];
  if (file === 'csv') note('order_no read as text', await act(page, { read: { columns: [{ column: 'order_no', as: 'text' }] } }));
  for (const [what, action] of made) {
    await show(page, 'All rows');
    const refused = await opens(page, () => act(page, action));
    if (refused !== null) diff(`${what}: not made`, refused);
  }
  // One of the rows, copied, renamed, and changed; then All rows itself.
  await show(page, 'All rows');
  await opens(page, async () => {
    await page.click('section[aria-label=Views] [data-new-view]');
    await page.locator('[data-plus-menu] [role=menuitem]').filter({ hasText: /^Duplicate/ }).first().click();
  });
  const copy = (await views(page)).find((view) => view.current)!;
  await page.hover(`#views li[data-view="${copy.id}"]`);
  await frames(page);
  await page.click(`#views li[data-view="${copy.id}"] [data-view-menu]`);
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Rename' }).click();
  const field = page.locator('#views input[aria-label^="Rename "]');
  const renamed = 'Odd ones, "mine" 👨‍👩‍👧 é';
  await field.fill(renamed);
  await field.press('Enter');
  await until(page, () => views(page), (all) => all.some((view) => view.name === renamed));
  const steps =
    file === 'gcat'
      ? [{ filter: { column: 'launch_date', op: 'between', value: ['1970-03-01', '1970-03-31'] } }, { pin: { column: 'mass_kg' } }, { hide: ['cospar'] }]
      : [{ filter: { column: 'line\nbreak', op: '>', value: '9007199254740994' } }, { filter: { column: 'say "hi"', op: 'in', value: ['a\r\nb', 'cafe\u0301', 'NULL', 'quote " and , comma'] } }, { pin: { column: 'say "hi"' } }, { hide: ['nothing', 'story'] }];
  for (const step of steps) note('a step', await act(page, step));
  await show(page, 'All rows');
  for (const step of file === 'gcat' ? [{ filter: { column: 'orbit', op: '=', value: 'Medium Earth' } }, { sort: { column: 'launch_date', direction: 'desc' } }] : [{ filter: { column: 'city', op: '=', value: 'NY ' } }, { sort: { column: 'last, first', direction: 'desc' } }]) note('a step', await act(page, step));
  await show(page, renamed);

  const order = (await views(page)).map((view) => view.name);
  const was = new Map<string, Awaited<ReturnType<typeof shot>>>();
  const links = new Map<string, string | null>();
  for (const name of order) {
    await show(page, name);
    was.set(name, await shot(page));
    links.set(
      name,
      await clipboard(page, async () => {
        await page.click('[data-share-open]');
        await page.waitForSelector('#share [data-share=link]', { state: 'visible', timeout: STEP });
        await page.click('#share [data-share=link]');
      }),
    );
    const line = await page.textContent('#share [data-share=link] [data-share-line]').catch(() => '');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
    if (!links.get(name)) diff(`${short(name)}: no link`, line ?? '');
  }
  await show(page, renamed);
  // wait: fixed, the write of the last change, coalesced after its frame
  await page.waitForTimeout(1000);
  await page.close();

  const compare = async (what: string, on: Page, name: string, before: string) => {
    const [then, now] = [was.get(before)!, await shot(on)];
    // A sum of doubles added in another order differs in its last digits.
    const drawn = (cells: string) => cells.replace(/-?\d+\.\d+/g, (digits) => String(Number(Number(digits).toPrecision(12))));
    for (const part of ['state', 'cells', 'widths'] as const) if (now[part] !== then[part] && (part !== 'cells' || drawn(now.cells) !== drawn(then.cells))) diff(`${what}, ${short(name)}: its ${part}`, firstApart(then[part], now[part]));
  };
  // The tab closed, the file dropped again.
  const again = await rig.page();
  await again.goto(url.href);
  await waitMark(again, 'tycho:engine-locked', 0, TIMEOUT);
  note('the first screen', (await again.locator('[data-kept-files]').innerText({ timeout: STEP }).catch(() => 'lists nothing')).replace(/\s+/g, ' '));
  await openFile(again, PATHS[file], 'drop');
  const back = await until(again, () => views(again), (all) => all.length === order.length, TIMEOUT);
  if (JSON.stringify(back.map((view) => view.name)) !== JSON.stringify(order) || back.find((view) => view.current)?.name !== renamed) diff('its views, come back', `${back.map((view) => view.name + (view.current ? '*' : '')).join(', ')} for ${order.join(', ')}; ${await noticeOf(again)}`);
  await panel(again, 'columns', true);
  await panel(again, 'log', false);
  for (const name of order.filter((name) => back.some((view) => view.name === name))) {
    await show(again, name);
    await compare('come back', again, name, name);
  }
  note('come back', `${back.length} views; ${await noticeOf(again)}`);
  await again.close();

  // Each view's link followed by someone else, who has the file.
  for (const [name, link] of links) {
    if (!link) continue;
    const at = new URL(link);
    at.search = url.search;
    const other = await rig.page(true);
    await other.goto(at.href);
    await waitMark(other, 'tycho:engine-locked', 0, TIMEOUT);
    const block = (await other.locator('[data-link-block]').innerText({ timeout: STEP }).catch(() => 'nothing')).replace(/\s+/g, ' ');
    const [chooser] = await Promise.all([other.waitForEvent('filechooser', { timeout: STEP }), other.click('[data-link-block] [data-action=pick]')]);
    await chooser.setFiles(PATHS[file]);
    const all = await until(other, () => other.evaluate(() => (globalThis as CheckGlobal).__tychoViews?.views ?? []), (all) => all.length === 2 && all[1]!.current, TIMEOUT);
    if (!all[1]?.current) diff(`the link of ${short(name)}`, `${all.map((view) => view.name).join(', ')}; ${await noticeOf(other)}; its block: ${block}`);
    else {
      await rest(other);
      await panel(other, 'columns', true);
      await panel(other, 'log', false);
      if (all[1].name !== (name === 'All rows' ? 'All rows 2' : name)) diff(`the link of ${short(name)}: its name`, all[1].name);
      await compare('the link followed', other, name, name);
    }
    note(`the link of ${short(name)}`, `${link.length} characters; ${block.slice(0, 300)}`);
    await other.context().close();
  }
}

/** A saved file's rows as text, each value read as the type it means, in
 *  the file's order. Its columns are read by their places (`at`), since
 *  native DuckDB finds a name without regard to case; a JSON Lines file is
 *  parsed here, its keys as written. */
async function savedRows(path: string, columns: Column[], at: number[]): Promise<Text[][]> {
  const ending = path.split('.').at(-1)!;
  if (ending === 'parquet') return placedRows(at.map((place) => `(#${place + 1})::VARCHAR`), `read_parquet(${literal(path)})`);
  let file = path;
  if (ending === 'jsonl') {
    file = `${path}.csv`;
    const field = (value: unknown) => (value === null ? '' : `"${(value instanceof Digits ? value.digits : String(value)).replaceAll('"', '""')}"`);
    const lines = readFileSync(path, 'utf8').trimEnd().split('\n').map((line) => Object.values(parsed(line) as object).map(field).join(','));
    writeFileSync(file, `${Object.keys(parsed(readFileSync(path, 'utf8').split('\n', 1)[0]!) as object).map((_, at) => `c${at}`).join(',')}\n${lines.join('\n')}\n`);
  }
  return placedRows(at.map((place, each) => `TRY_CAST(#${place + 1} AS ${columns[each]!.type})::VARCHAR`), `read_csv(${literal(file)}, header = true, all_varchar = true, allow_quoted_nulls = false, delim = ',', quote = '"', escape = '"')`);
}
const placedRows = async (values: string[], from: string) => (await rowsOf(`SELECT ${values.join(', ')} FROM ${from}`)) as Text[][];
/** The view's copied SQL, reading each file where it lies. */
const onDisk = (sql: string, path: string) => sql.replace(/read_(parquet|csv|json)\('((?:[^']|'')*)'/g, (_all, kind: string) => `read_${kind}(${literal(path)}`);

async function awayJob({ page, file, diff, note }: Visit, known: Record<string, Known>, rig: Rig): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const { from, columns } = await relation(page, file, known);
  const gcat = file === 'gcat';
  const saved: string[] = [];
  /** A pivot's saved files, opened again at the end. */
  const pivots: string[] = [];
  /** `format` pressed in Share, its download kept. */
  const save = async (format: string) => {
    await page.click('[data-share-open]');
    await page.waitForSelector(`#share [data-share=${format}]`, { state: 'visible', timeout: STEP });
    const line = await until(page, async () => (await page.textContent(`#share [data-share=${format}] [data-share-line]`)) ?? '', (line) => /about|smaller/.test(line), 5000);
    const [download] = await Promise.all([page.waitForEvent('download', { timeout: TIMEOUT }), page.click(`#share [data-share=${format}]`)]);
    const path = join(rig.folder, `${saved.length + 1}-${download.suggestedFilename()}`);
    await download.saveAs(path);
    saved.push(path);
    await page.waitForSelector('#share', { state: 'detached', timeout: STEP }).catch(() => page.keyboard.press('Escape'));
    await rest(page);
    note(`saved as ${format}`, `${download.suggestedFilename()}, ${grouped(readFileSync(path).length)} bytes, the menu said "${line}"; ${await noticeOf(page)}`);
    return path;
  };
  const hold = (what: string, of: Column[], got: Text[][], want: Text[][]) => {
    for (const [at, column] of of.entries()) {
      const off = unlike(got.map((row) => row[at]!), want.map((row) => row[at]!), (got, want) => got === want || (got !== undefined && got !== null && want !== null && isNumber(column.type) && (column.page === 'DOUBLE' ? Object.is(plain(got), plain(want)) || (near(plain(got), plain(want), 1e-12) && plain(want) !== 0) : digits(got) === digits(want))));
      if (off) diff(`${what}: ${titled(column.read)}`, off);
    }
  };
  /** Where each of `of` is among the view's shown columns. */
  const places = async (of: Column[]) => {
    const shown = (await view(page)).columns.filter((column) => !column.hidden).map((column) => column.name);
    return of.map((column) => shown.indexOf(column.read));
  };
  const sqlOf = async (what: string, of: Column[], want: Text[][], by?: string) => {
    const sql = await clipboard(page, async () => {
      await page.click('[data-share-open]');
      await page.waitForSelector('#share [data-share=sql]', { state: 'visible', timeout: STEP });
      await page.click('#share [data-share=sql]');
    });
    await page.keyboard.press('Escape');
    await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
    if (!sql) return diff(`${what}: its SQL`, 'nothing on the clipboard');
    try {
      const got = (await rowsOf(`SELECT ${(await places(of)).map((at) => `(#${at + 1})::VARCHAR`).join(', ')} FROM (${onDisk(sql, PATHS[file]).replace(/;\s*$/, '')}\n)`)) as Text[][];
      // Rows alike in what they're sorted by come in no order the SQL names:
      // that column in its order, then the rows whatever theirs.
      const place = of.findIndex(({ read }) => read === by);
      const flat = (rows: Text[][]) => rows.map((row) => JSON.stringify(row)).sort().join('\n');
      if (by && flat(got) === flat(want)) {
        if (got.some((row, at) => row[place] !== want[at]![place])) diff(`${what}, its SQL run in DuckDB`, `out of ${by}'s order`);
        else note(`${what}, its SQL run in DuckDB`, `the view's rows${JSON.stringify(got) === JSON.stringify(want) ? ', in its order' : ', those alike in the sort in another order'}`);
      } else hold(`${what}, its SQL run in DuckDB`, of, got, want);
    } catch (error) {
      diff(`${what}: its SQL run in DuckDB`, `${(error as Error).message.slice(0, 300)} | ${sql.slice(0, 300)}`);
    }
  };

  // The rows, filtered and sorted, one column hidden.
  const [filter, sort, where, order, hidden] = gcat
    ? [{ column: 'orbit', op: '=', value: 'Medium Earth' }, { column: 'launch_date', direction: 'desc' }, "orbit = 'Medium Earth'", 'launch_date DESC NULLS LAST, n__', 'cospar']
    : [{ column: 'label', op: '=', value: 'good' }, { column: 'price', direction: 'desc' }, "label = 'good'", 'price DESC, n__', 'one value'];
  await act(page, { actions: [{ filter }, { sort }, { hide: [hidden] }] });
  const shown = columns.filter(({ read }) => read !== hidden);
  const want = await texts(shown.map(({ read }) => read), `FROM (SELECT row_number() OVER () AS n__, * FROM ${from}) WHERE ${where} ORDER BY ${order}`);
  if (numbered(await countOf(page)) !== want.length) diff('the view', `${await countOf(page)}, the file has ${want.length}`);
  await sqlOf('the rows', shown, want, sort!.column);
  const files: Record<string, string> = {};
  for (const format of ['csv', 'parquet', 'jsonl']) {
    files[format] = await save(format);
    hold(`the rows as ${format}`, shown, await savedRows(files[format]!, shown, await places(shown)), want);
    if (format === 'jsonl') for (const [at, line] of readFileSync(files.jsonl!, 'utf8').trimEnd().split('\n').entries()) JSON.parse(line) ?? diff('the rows as jsonl', `line ${at + 1} is null`);
    if (format === 'parquet') {
      const types = (await rowsOf(`SELECT column_name, column_type FROM (DESCRIBE SELECT * FROM read_parquet(${literal(files.parquet!)}))`)) as [string, string][];
      const off = types.flatMap(([name, type], at) => (name === shown[at]?.read && type === shown[at].page ? [] : [`${short(name)} ${type} for ${short(shown[at]?.read)} ${shown[at]?.page}`]));
      if (off.length || types.length !== shown.length) diff('the rows as parquet: its types', off.join('; '));
    }
  }
  await act(page, 'clear all');

  // A grouping and a pivot.
  const shapes: [string, object, Column[], string][] = gcat
    ? [
        ['a grouping', { group: { keys: ['orbit'], summaries: ['count', 'sum(mass_kg)'] } }, [{ read: 'orbit', type: 'VARCHAR' }, { read: 'count', type: 'BIGINT' }, { read: 'sum(mass_kg)', type: 'DOUBLE', page: 'DOUBLE' }], `SELECT orbit, count(*), sum(mass_kg) FROM ${from} GROUP BY 1 ORDER BY 2 DESC, 1 NULLS LAST`],
      ]
    : [
        [
          'a grouping',
          { group: { keys: ['say "hi"', 'note'], summaries: ['count', 'sum(price)', 'max(day)'] } },
          [{ read: 'say "hi"', type: 'VARCHAR' }, { read: 'note', type: 'VARCHAR' }, { read: 'count', type: 'BIGINT' }, { read: 'sum(price)', type: 'DECIMAL(38,2)', page: file === 'csv' ? 'DOUBLE' : undefined }, { read: 'max(day)', type: 'DATE' }],
          `SELECT "say ""hi""", note, count(*), sum(price), max(day) FROM ${from} GROUP BY 1, 2 ORDER BY 3 DESC, 1 NULLS LAST, 2 NULLS LAST`,
        ],
        [
          'a pivot',
          { group: { keys: ['label'], across: 'city' } },
          ['label', 'count', 'NY', 'ny', 'NY ', 'New York', 'NULL'].map((read, at) => ({ read, type: at ? 'BIGINT' : 'VARCHAR' })),
          `SELECT label, count(*), ${["= 'NY'", "= 'ny'", "= 'NY '", "= 'New York'", 'IS NULL'].map((test) => `count(*) FILTER (city ${test})`).join(', ')} FROM ${from} GROUP BY 1 ORDER BY 2 DESC, 1 NULLS LAST`,
        ],
      ];
  for (const [what, action, of, sql] of shapes) {
    const refused = await opens(page, () => act(page, action));
    if (refused !== null) {
      diff(what, refused);
      continue;
    }
    const rows = (await rowsOf(`SELECT ${of.map((_, at) => `(#${at + 1})::VARCHAR`).join(', ')} FROM (${sql})`)) as Text[][];
    note(`${what}'s columns`, (await view(page)).columns.map(({ name }) => short(name)).join(', '));
    await sqlOf(what, of, rows);
    for (const format of ['csv', 'parquet', 'jsonl'])
      try {
        const path = await save(format);
        if (what === 'a pivot') pivots.push(path);
        hold(`${what} as ${format}`, of, await savedRows(path, of, await places(of)), rows);
      } catch (error) {
        diff(`${what} as ${format}`, (error as Error).message.slice(0, 300));
      }
    await shut(page);
  }

  // Each file of the rows opened again, every cell read.
  await page.setViewportSize({ width: 3200, height: 2400 });
  for (const [format, path] of Object.entries(files)) {
    await openFile(page, path, 'drop');
    await panel(page, 'log', false);
    await panel(page, 'columns', false);
    if (format === 'csv') {
      await page.click('[data-density]');
      await page.click('[data-density-item=compact]');
    }
    const read = (await view(page)).columns;
    const names = shown.map((column) => column.read);
    if (numbered(await countOf(page)) !== want.length) diff(`the ${format} opened again: its rows`, `${await countOf(page)} for ${want.length}`);
    if (JSON.stringify(read.map(({ name }) => name)) !== JSON.stringify(names)) diff(`the ${format} opened again: its columns`, read.map(({ name }) => short(name)).join(', '));
    const others = shown.flatMap((column, at) => (read[at]?.type === column.type ? [] : [`${titled(column.read)} ${read[at]?.type} for ${column.type}`]));
    if (others.length) note(`the ${format} opened again: read as other types`, others.join('; '));
    const all = new Map<string, (string | undefined)[]>();
    for (const some of await runs(page, read.map(({ name }) => name))) {
      await act(page, { show: 'all' });
      const rest = read.map(({ name }) => name).filter((name) => !some.includes(name));
      if (rest.length) await act(page, { hide: rest });
      await drawn(page, all, want.length);
    }
    for (const [at, column] of shown.entries()) {
      const off = unlike(all.get(read[at]?.name ?? '') ?? [], want.map((row) => row[at]!), (got, want) => same(got ?? undefined, want, column.type));
      if (off) diff(`the ${format} opened again: ${titled(column.read)}`, off);
    }
  }
  // A pivot's headers are values: whether each file of it opens, and as what.
  for (const path of pivots) {
    const what = `the pivot's ${path.split('.').at(-1)} opened again`;
    await openFile(page, path, 'drop', true).catch(() => {});
    if ((await page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench?.name)) !== basename(path)) diff(what, `not opened: ${await noticeOf(page)}`);
    else note(what, `${await countOf(page)}; ${(await view(page)).columns.map(({ name }) => short(name)).join(', ')}`);
  }
}

/** In each page before the app: each text the page writes to the clipboard,
 *  kept; and no save dialog, which a script can't answer: a file saved is a
 *  download. */
const heard = () => {
  const kept: (string | Promise<string>)[] = [];
  (globalThis as CheckGlobal).__sweepWrites = kept;
  // The empty page a tab starts on has none.
  if (typeof Clipboard === 'undefined') return;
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
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, value: undefined });
};

/** One of two walks through the messy CSV's odd places (Q1 to Q5's, or with
 *  `answers` Q6 to Q9's), a screenshot at each, at one width in one theme. */
async function looks(job: string, name: string, phone: boolean, dark: boolean): Promise<number> {
  const browser = await ENGINES[name]!.launch(name === 'chromium' ? { channel: 'chromium' } : {});
  const where = `${job}-${name}-${phone ? 'phone' : 'wide'}-${dark ? 'dark' : 'light'}`;
  const context = await browser.newContext({ viewport: phone ? { width: 390, height: 844 } : { width: 1440, height: 900 }, hasTouch: phone, colorScheme: dark ? 'dark' : 'light' });
  await context.addInitScript(heard);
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
      lines.push(`DIFF  ${where}: ${what}: ${(error as Error).message.split('\n')[0]}`);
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
  page.on('pageerror', (error) => lines.push(`DIFF  ${where}: a page error: ${error.message}`));
  page.on('console', (message) => message.type() === 'error' && !(shooting && message.text().startsWith('Refused to apply a stylesheet')) && lines.push(`DIFF  ${where}: a console error: ${message.text().slice(0, 300)}`));
  try {
    await page.goto(url.href);
    await openFile(page, PATHS.csv, 'picker');
    await look('open');
    if (job === 'answers') {
      const views = async () => {
        if (phone) await page.locator('header button[aria-label^="Views: "]:visible').click();
        else await panel(page, 'columns', true);
      };
      await step('a block', async () => {
        await shut();
        await pickBlock(page, 'id', 'one value', 12);
        await look('block');
      });
      await step('a column', async () => {
        await act(page, 'pin unsigned');
        await pickColumn(page, 'unsigned');
        await look('column');
        await act(page, 'unpin unsigned');
      });
      await step('the group editor', async () => {
        await views();
        await page.locator('[data-new-view]:visible').first().click();
        await page.locator('[data-plus-menu] [role=menuitem]:visible').first().click();
        const editor = page.locator('[data-group-editor]');
        await editor.waitFor({ timeout: STEP });
        await look('editor');
        await editor.getByLabel('Pivot column', { exact: true }).first().click();
        await look('editor-list');
        await page.getByRole('option').filter({ has: page.getByText('city', { exact: true }) }).first().click();
        await until(page, async () => (await editor.locator('[data-spread]:not([data-reading])').allTextContents()).join(' '), (text) => text !== '');
        await look('editor-pivot');
        for (let tries = 0; tries < 2; tries++) await page.keyboard.press('Escape');
        await shut();
      });
      for (const [what, action] of [
        ['grouping', { group: { keys: ['say "hi"', 'note'], summaries: ['sum(price)', 'max(day)'] } }],
        ['totals', { group: { keys: ['label'], summaries: ['sum(line\nbreak)', 'max(line\nbreak)', 'median(last, first)'] } }],
        ['pivot', { group: { keys: ['label'], across: 'city' } }],
        ['pivot-numbers', { group: { keys: ['label'], across: 'last, first' } }],
        ['pivot-month', { group: { keys: ['city'], across: { column: 'at', period: 'month' } } }],
      ] as [string, object][])
        await step(what, async () => {
          // Each over All rows: the views made before it closed.
          for (let tries = 0; tries < 6 && (await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.length)) > 1; tries++) await act(page, 'undo');
          const refused = await opens(page, () => act(page, action));
          if (refused !== null) throw new Error(refused);
          await shut();
          await look(what);
          if (what === 'pivot') {
            await cellMenu(page, 'NY ', 0);
            await look('pivot-menu');
            await runItem(page, /^Show (this |these )?[\d,]+ rows?$/);
            await rest(page);
            await look('pivot-rows');
          }
        });
      await step('Share', async () => {
        await page.click('[data-share-open]');
        await page.waitForSelector('#share [data-share=csv]', { state: 'visible', timeout: STEP });
        await look('share');
        await page.keyboard.press('Escape');
        await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
      });
      await step('kept, and a link', async () => {
        await views();
        const keep = page.locator('[data-keep] [data-keep-switch]:visible').first();
        await keep.click();
        await until(page, () => keep.getAttribute('aria-checked'), (on) => on === 'true');
        await look('views');
        await shut();
        const link = await clipboard(page, async () => {
          await page.click('[data-share-open]');
          await page.waitForSelector('#share [data-share=link]', { state: 'visible', timeout: STEP });
          await page.click('#share [data-share=link]');
        });
        // wait: fixed, the write of the last change, coalesced after its frame
        await page.waitForTimeout(1000);
        await page.goto('about:blank');
        await page.goto(url.href);
        await page.waitForSelector('[data-kept-files]', { timeout: TIMEOUT });
        await look('first-kept');
        // Left while DuckDB loads, WebKit says the load it cut off failed.
        await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
        if (!link) throw new Error('no link on the clipboard');
        await page.goto('about:blank');
        await page.goto(link);
        await page.waitForSelector('[data-link-block]', { timeout: TIMEOUT });
        await look('first-link');
        await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
      });
    } else {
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
    }
  } catch (error) {
    lines.push(`DIFF  ${where}: stopped: ${(error as Error).message.slice(0, 400)}`);
    await page.screenshot({ path: join(shots!, `${where}-stopped.png`) }).catch(() => {});
  }
  await browser.close();
  lines.push(`      ${where}: ${shot} screenshots`);
  console.log(lines.join('\n'));
  return lines.filter((line) => line.startsWith('DIFF')).length;
}

// ------------------------------------------------------------------ the runs

const known: Record<string, Known> = {};
/** The folders of saved files, listed at the end and left there. */
const left: string[] = [];
for (const kind of ['csv', 'parquet'] as const) known[kind] = await messy(kind);
if (!existsSync(PATHS.csv)) throw new Error('no drop/messy.csv: just tycho messy-files');
if (files.includes('gz') && jobs.includes('open')) writeFileSync(PATHS.gz, gzipSync(readFileSync(PATHS.csv)));
const JOBS: Record<string, { over: File[]; parts: number; run: (visit: Visit, known: Record<string, Known>, rig: Rig) => Promise<void> }> = {
  open: { over: ['csv', 'gz', 'x6'], parts: 1, run: openJob },
  month: { over: ['csv', 'parquet', 'gcat'], parts: 1, run: monthJob },
  column: { over: ['csv', 'parquet', 'gcat', 'x6'], parts: 2, run: columnJob },
  repeats: { over: ['csv', 'parquet', 'gcat'], parts: 3, run: repeatsJob },
  find: { over: ['csv', 'parquet', 'gcat', 'x6'], parts: 3, run: findJob },
  keep: { over: ['csv', 'parquet'], parts: 4, run: keepJob },
  sort: { over: ['csv', 'parquet'], parts: 4, run: sortJob },
  total: { over: ['csv', 'parquet', 'gcat'], parts: 4, run: totalJob },
  group: { over: ['csv', 'parquet', 'gcat'], parts: 6, run: groupJob },
  back: { over: ['csv', 'parquet', 'gcat'], parts: 1, run: backJob },
  away: { over: ['csv', 'parquet', 'gcat'], parts: 1, run: awayJob },
};

/** One job over one file in one engine, in a page of its own: its lines,
 *  said together at its end. */
async function visit(job: string, file: File, name: string, part: number, parts: number): Promise<number> {
  const where = `${job}, ${name}, ${basename(PATHS[file])}${parts > 1 ? ` ${part + 1}/${parts}` : ''}`;
  const started = Date.now();
  const lines: string[] = [];
  let differ = 0;
  const diff: Say = (what, detail) => {
    differ++;
    lines.push(`DIFF  ${where}: ${what}: ${detail}`);
  };
  const note: Say = (what, detail) => void lines.push(`      ${where}: ${what}: ${detail}`);
  const options = { viewport: { width: 1440, height: 900 } };
  // WebKit has storage for an export on a profile on disk alone.
  const folder = job === 'away' ? mkdtempSync(join(tmpdir(), 'tycho-sweep-')) : '';
  if (folder) left.push(folder);
  const kept = folder && name === 'webkit' ? await webkit.launchPersistentContext(join(folder, 'profile'), options) : null;
  const browser = kept ? null : await ENGINES[name]!.launch(name === 'chromium' ? { channel: 'chromium' } : {});
  const visitor = async (context: BrowserContext) => {
    context.on('weberror', (error) => diff('a page error', error.error().message));
    context.on('console', (message) => message.type() === 'error' && diff('a console error', message.text().slice(0, 300)));
    await context.addInitScript(heard);
    context.setDefaultTimeout(STEP);
    return context;
  };
  const context = await visitor(kept ?? (await browser!.newContext(options)));
  const rig: Rig = { folder, page: async (someone) => (someone ? await visitor(await browser!.newContext(options)) : context).newPage() };
  const page = await context.newPage();
  try {
    await page.goto(url.href);
    await JOBS[job]!.run({ page, browser: name, file, mine: (all) => all.filter((_, at) => at % parts === part), diff, note }, known, rig);
  } catch (error) {
    diff('stopped', error instanceof Error ? error.message.slice(0, 600) : String(error));
    if (shots) await page.screenshot({ path: join(shots, `stopped-${job}-${name}-${file}-${part}.png`) }).catch(() => {});
  }
  await context.close();
  await browser?.close();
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
    for (const name of browsers) for (let part = 0; part < parts; part++) (file === 'x6' || (job === 'away' && name === 'webkit') ? alone : work).push(() => visit(job, file, name, part, parts));
  }
}
for (const walk of ['looks', 'answers'].filter((walk) => jobs.includes(walk))) {
  if (shots) for (const name of browsers) for (const phone of [false, true]) for (const dark of [false, true]) work.push(() => looks(walk, name, phone, dark));
  else console.log(`skip  ${walk}: no --shots <folder>`);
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
if (left.length) console.log(`left: ${left.join(' ')}`);
console.log(differ ? `${differ} differences` : "ok  every value is the file's");
if (differ) process.exitCode = 1;
