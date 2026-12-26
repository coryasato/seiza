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
//   by a drop): its rows counted, how it was read, the ids too long for a
//   number said and whole, a column read otherwise from its menu, and that
//   taken back.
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
// - `whole` (`nested-long`, `nested-wide`, and `embeddings`, JSON Lines): rows
//   read whole in the Row tab, each nested value opened to its last line and
//   copied, against the file's own lines.
// - `labels` (messy Parquet): a label's balance, nulls, and repeated rows,
//   from the profile and from typed questions.
// - `failures` (messy Parquet): the rows of one label, sorted by a score, the
//   worst stepped through in the Row tab, every value of each.
// - `categories` (messy Parquet): those rows grouped by why, a mean, least,
//   greatest, and median of each, and the rows behind a group.
// - `hub` (two Parquet files on huggingface.co, 21 MB and 2.1 GB): the ask,
//   the page allowed, the file opened from its address, its first and last
//   rows, a label's balance, and what the status bar says was read.
// - `pasted` (messy CSV and Parquet): "Copy context", then the actions an
//   assistant would write from it pasted in the bar, each column named as the
//   context names it.
// - `looks`, `answers`, and `reads`: walks through the same places at 1440 by
//   900 and at 390 by 844, dark and light, each a screenshot to read (`--shots
//   <folder>`; without it they are skipped): `looks` (messy CSV) the jobs up
//   to `sort`, `answers` (messy CSV) the four after it, `reads` the six above.
//
// A difference is printed as it's met, and the run ends 1 where there are any.
// What the messy file loses by a limit `README.md` names is printed as one and
// fails nothing, each by its exact rows (`LIMITS`).
//
// `--messy` (`just tycho messy`) is the check: every job over the messy file,
// in Chromium unless `--browsers` names others. The rest is run by hand.
//
// Run on the release build (`just tycho preview`), after `just tycho
// messy-files`, `just tycho nested-files`, and `just tycho drop-files x6.csv`
// (a file that isn't built has its jobs skipped, and said). `hub` and `reads`
// need the network: `hub` also fetches the smaller file whole and reads parts
// of the larger one, on native DuckDB, into temp directories listed at the end. It writes `drop/messy.csv.gz` itself. A job over
// every column is split over several pages; six pages run at once (`--pages`),
// and the 1 GB CSV's, the two large JSON Lines files', and WebKit's `away` (its
// profiles share one file storage), one at a time after them. Never more than
// six pages in all: twelve slow each other to half, so a run split by browser
// is three processes of `--pages 2`.
// Usage: node apps/tycho/perf/sweep.ts [url] [--jobs open,month,...]
//   [--files csv,parquet,gz,gcat,x6,embeddings,wide,long,imdb,fineweb]
//   [--browsers chromium,firefox,webkit] [--pages 6] [--shots <folder>]

import { createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { createInterface } from 'node:readline';
import { gzipSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type ConsoleMessage, type Page } from '@playwright/test';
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
type File = 'csv' | 'parquet' | 'gz' | 'gcat' | 'x6' | 'embeddings' | 'wide' | 'long' | 'imdb' | 'fineweb';
// The check over the messy file alone (`just tycho messy`): every job that
// reads it, in Chromium unless named.
const onlyMessy = process.argv.includes('--messy');
const files = list('files', onlyMessy ? ['csv', 'parquet', 'gz'] : ['csv', 'parquet', 'gz', 'gcat', 'x6', 'embeddings', 'wide', 'long', 'imdb', 'fineweb']) as File[];
const jobs = list('jobs', ['cells', 'open', 'month', 'column', 'repeats', 'find', 'keep', 'sort', 'total', 'group', 'back', 'away', 'whole', 'labels', 'failures', 'categories', 'hub', 'pasted', 'looks', 'answers', 'reads']);
const shots = process.argv.includes('--shots') ? process.argv[process.argv.indexOf('--shots') + 1]! : null;
const browsers = list('browsers', onlyMessy ? ['chromium'] : ['chromium', 'firefox', 'webkit']);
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

/** The pages being left (`leave`). */
const leaving = new WeakSet<Page>();
/** Leaves the page for a blank one. WebKit says a range DuckDB was still
 *  reading failed as its page goes: that line is the leaving's (`cutOff`), and
 *  any other, or the same at any other time, is the page's. */
async function leave(page: Page): Promise<void> {
  leaving.add(page);
  await page.goto('about:blank');
  leaving.delete(page);
}
const cutOff = (message: ConsoleMessage) => leaving.has(message.page()!) && /^FAIL WITH: Error: Range request for .* failed with error: NetworkError/.test(message.text());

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
const PATHS: Record<File, string> = { csv: drop('messy.csv'), gz: drop('messy.csv.gz'), parquet: drop('messy.parquet'), gcat: join(DATA, 'gcat.parquet'), x6: drop('asteroids-x6.csv'),
  embeddings: drop('embeddings.jsonl'), wide: drop('nested-wide.jsonl'), long: drop('nested-long.jsonl'),
  // Two public datasets, each at the commit it was read at, so its rows hold
  // still: 21 MB, and 2.1 GB.
  imdb: 'https://huggingface.co/datasets/stanfordnlp/imdb/resolve/e6281661ce1c48d982bc483cf8a173c1bbeb5d31/plain_text/train-00000-of-00001.parquet',
  fineweb: 'https://huggingface.co/datasets/HuggingFaceFW/fineweb/resolve/9bb295ddab0e05d785b879661af7260fed5140fc/data/CC-MAIN-2013-20/000_00000.parquet',
};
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
/** A text value as Tycho lists it: in quotes where it's empty, has white
 *  space at an end, or is in quotes of its own. */
const listed = (text: string) => (text === '' || text !== text.trim() || (text.length > 1 && text.startsWith('"') && text.endsWith('"')) ? quoted(text) : text);
/** The same on the page's one line. */
const lined = (text: string) => listed(text).replace(/\r\n|\n|\r/g, '¶');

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

  // The 20-digit id, kept as text and said, asked as a number: a double's
  // digits. On the 1 GB file, whose numbers are short, an id asked as text.
  const [name, first, asRead, asked, other] = large ? ['spkid', '20000001', 'BIGINT', 'text', 'VARCHAR'] : ['order_no', '99999999999999990000', 'VARCHAR', 'numbers', 'DOUBLE'];
  const item = `Read as ${asked}…`;
  const typeOf = async () => (await view(page)).columns.find((column) => column.name === name)?.type;
  if ((await typeOf()) !== asRead) diff(`${name}'s type as read`, String(await typeOf()));
  if (!large) {
    const line = 'order_no is read as text: its whole numbers are too long for a number to keep every digit';
    if (!(await logText(page)).some((entry) => entry.includes(line))) diff("the opening's line on order_no", (await logText(page)).join(' / '));
    const drawn = (await cellsOf(page, name!)).get(0);
    if (drawn !== first) diff('order_no as read', `row 1 is ${short(drawn)}, the file has ${first}`);
  }
  const items = await columnMenu(page, name!);
  if (!items.some((each) => each.startsWith(item))) diff(`${name}'s menu has no "${item}"`, items.join(', '));
  await runItem(page, new RegExp(`^${item}`));
  await page.waitForSelector('[data-read-popup] [data-read-run][aria-disabled=false]', { timeout: STEP });
  const cost = await page.textContent('[data-read-popup] [data-read-cost]');
  const again = Date.now();
  await page.click('[data-read-popup] [data-read-run]');
  if (!(await until(page, async () => (await typeOf()) === other, Boolean, LONG))) diff(`read as ${asked}`, `its type is ${await typeOf()}`);
  await rest(page, LONG);
  const taken = (Date.now() - again) / 1000;
  await act(page, 'jump 1');
  const cell = (await cellsOf(page, name!)).get(0);
  if (large ? cell !== first : Number(cell) !== Number(first)) diff(`${name} read as ${asked}`, `row 1 is ${short(cell)}, the file has ${first}`);
  if ((await countOf(page)) !== count) diff('its rows, read again', await countOf(page));
  note(`${name} read as ${asked} in ${taken.toFixed(1)} s`, `${cost} | ${(await logText(page)).at(-1)} | ${await facts(page)}`);
  const said = await act(page, 'undo', LONG);
  await until(page, async () => (await typeOf()) === asRead, Boolean, LONG);
  await rest(page, LONG);
  const back = await view(page);
  if ((await typeOf()) !== asRead || back.source.read) diff('the correction taken back', `${await typeOf()}, ${JSON.stringify(back.source.read)}`);
  if ((await countOf(page)) !== count) diff('its rows, taken back', await countOf(page));
  await act(page, 'jump 1');
  const restored = (await cellsOf(page, name!)).get(0);
  if (restored !== first) diff(`${name}, taken back`, `row 1 is ${short(restored)}, the file has ${first}`);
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
  // Past what a double holds: a figure of whole numbers to its 15 digits.
  if (/e\+/.test(plain)) return Number(plain) === Number(Number(value).toPrecision(15));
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
    // Ids too long for a number are the page's text, with no range.
    const text = hand !== null && isNumber(hand.type) && shown[index]!.type === 'VARCHAR';
    const type = text ? 'VARCHAR' : (hand?.type ?? shown[index]!.type);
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
      for (const key of text ? (['nulls', 'distinct', 'repeated'] as const) : (['nulls', 'distinct', 'lo', 'hi', 'median', 'mean', 'repeated'] as const)) if (hand[key] !== undefined) (native as unknown as Record<string, unknown>)[key] = hand[key];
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
      const each = at.top.every(([value, words]) => [...all].some(([text, n]) => Number(n) === numbered(words!) && (value === lined(text) || (value!.endsWith('…') && lined(text).startsWith(value!.slice(0, -1))))));
      if (!each || JSON.stringify(at.top.map(([, words]) => numbered(words!))) !== JSON.stringify(native.top!.map(([, n]) => n))) wrong.push(`values ${short(at.top)} for ${short(native.top)}`);
      if (new Set(at.top.map(([value]) => value!)).size < at.top.length) diff(`${title}: values drawn alike`, JSON.stringify(at.top));
      if (at.top.some(([value]) => value!.trim() === '')) diff(`${title}: a value drawn as nothing`, JSON.stringify(at.top));
      const [, repeats] = /^(?:([\d,]+) values?|Only)(?: and)?(?: NULL)? repeats?/.exec(at.lead) ?? [];
      const nulls = /NULL/.test(at.lead) ? 1 : 0;
      if (at.lead && (repeats ? numbered(repeats) : 0) + nulls !== native.repeated) wrong.push(`lead ${short(at.lead)} for ${native.repeated}`);
    }
    if (wrong.length) diff(`${title}'s profile (${shown[index]!.type}, its values ${type})`, wrong.join('; '));
    if (file !== 'csv' && file !== 'parquet') note(`${title}'s profile`, `${at.line}; ${JSON.stringify(at.figures)} ${at.range.join(' to ')} ${JSON.stringify(at.top)} ${at.lead}`);
    await page.click(`#columns button[data-column="${index}"]`);
  }
}

async function repeatsJob({ page, file, mine, diff }: Visit, known: Record<string, Known>): Promise<void> {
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
      const all = new Set(groups.map(([value, n]) => `${value === null ? 'NULL' : type.startsWith('TIMESTAMP WITH') ? value.replace(/\+00$/, ' UTC') : type === 'VARCHAR' || type === 'BLOB' ? listed(value) : value}: ${n}`));
      const stray = got.filter((line) => !all.has(line));
      if (stray.length && isNumber(type)) {
        const numbers = new Set(groups.map(([value, n]) => `${value === null ? 'NULL' : digits(value)}: ${n}`));
        for (const line of [...stray]) if (numbers.has(`${digits(line.split(': ')[0]!)}: ${line.split(': ')[1]}`)) stray.splice(stray.indexOf(line), 1);
      }
      if (stray.length) diff(`${title}'s groups`, `${short(stray)}, the file's ${short(groups.slice(0, 4).map(([value, n]) => `${value}: ${n}`))}`);
      const drawn = Array.from({ length: Math.min(20, groups.length) }, (_, row) => keys.get(row) ?? '').filter(Boolean);
      if (new Set(drawn).size < drawn.length) diff(`${title}: groups drawn alike`, JSON.stringify(drawn));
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
  const types = new Map((await view(page)).columns.map(({ name, type }) => [name, type]));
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
      // A column the page reads as text (a CSV's ids too long for a number)
      // has no order.
      if (types.get(column.read) === 'VARCHAR' && /^[<>]|^between$/.test(op)) continue;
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
 *  and the types their values mean (ids the page reads as text, text), and
 *  its rows' count. */
async function relation(page: Page, file: File, known: Record<string, Known>): Promise<{ from: string; columns: Column[]; rows: number }> {
  const read = (await view(page)).columns;
  if (file !== 'gcat') return { from: known[file]!.table, columns: known[file]!.columns.map((column, at) => ({ read: column.read, type: isNumber(column.type) && read[at]!.type === 'VARCHAR' ? 'VARCHAR' : column.type, page: read[at]!.type })), rows: ROWS };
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
  // A menu open again by itself as its view closes takes the wheel from
  // the steps after it.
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
        const off = unlike(got.get(name) ?? [], want.map((row) => row[at]!), (got, want) => figured(got ?? undefined, at === 0 && want !== null ? listed(want) : want, at === 0 ? 'VARCHAR' : at === 1 ? 'BIGINT' : sumOf(total)));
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
        const found = groups.find(([value, n, sum]) => (value === null ? key === 'NULL' : same(key, column.type === 'VARCHAR' || column.type === 'BLOB' ? listed(value) : value, column.type) || (column.type === 'DOUBLE' && Number(key) === Number(value))) && got.get('count')![row] === n && figured(got.get(`sum(${total})`)?.[row], sum, sumOf(total)));
        if (!found) wrong.push(`${short(key)} ${got.get('count')![row]} ${got.get(`sum(${total})`)?.[row]}`);
      }
      if (wrong.length) diff(`grouped by ${title}: groups not the file's`, `${wrong.length} of ${drawn.length}: ${wrong.slice(0, 5).join('; ')}, the file's ${groups.slice(0, 5).map((group) => `${short(group[0])} ${group[1]} ${group[2]}`).join('; ')}`);
      const foot = await totals(page);
      const sum = (await oneOf(`SELECT sum(${total}) FROM ${from}`))[0]!;
      if (numbered(foot.count ?? '') !== rows || !near(plain(foot[`sum(${total})`] ?? ''), Number(sum), 1e-9)) diff(`grouped by ${title}: its totals`, `${JSON.stringify(foot)} for ${rows} and ${sum}`);
      // The NULL group's rows, or the last one's drawn.
      const row = drawn.indexOf('NULL') >= 0 ? drawn.indexOf('NULL') : drawn.length - 1;
      const behind = await rowsBehind(page, name, row);
      if (behind?.back) diff(`grouped by ${title}`, 'the menu open again by itself');
      if (!behind || String(behind.rows) !== got.get('count')![row] || numbered(behind.item) !== behind.rows) diff(`grouped by ${title}: the rows of ${short(drawn[row])}`, `${behind ? `"${behind.item}" opens ${behind.rows}` : 'none offered'}, the group has ${got.get('count')![row]}`);
      // Intervals, held as text, sorted by their lengths.
      if (column.type === 'INTERVAL') {
        for (const direction of ['asc', 'desc']) {
          await act(page, `sort ${name} ${direction}`);
          const want = (await rowsOf(`SELECT ${by} FROM ${from} GROUP BY ${by} ORDER BY any_value(${c}) ${direction} NULLS LAST, ${by} LIMIT 20`)).map(([value]) => value ?? 'NULL');
          const read = (await table(page, 20)).get(name);
          if (JSON.stringify(read) !== JSON.stringify(want)) diff(`grouped by ${title}, sorted ${direction}`, `${read?.join(', ')} for ${want.join(', ')}`);
          else note(`grouped by ${title}, sorted ${direction}`, want.join(', '));
        }
        for (let sorts = 0; sorts < 2; sorts++) await act(page, 'undo');
      }
      await shut(page);
    }

    // Its values summed up by another key.
    const other = gcat ? 'orbit' : name === 'label' ? 'category' : 'label';
    const functions = summariesOf(column.type);
    const said = await opens(page, () => act(page, { group: { keys: [other], summaries: functions.map((f) => `${f}(${name})`) } }));
    if (said !== null) diff(`${title} summed up by ${other}`, said);
    else {
      // NaN is in no summary but a count of what isn't null.
      const v = column.type === 'DOUBLE' ? `nullif(${c}, 'nan'::DOUBLE)` : c;
      const sql = (f: string) => (f === 'distinct' ? `count(DISTINCT ${column.type === 'INTERVAL' ? `${c}::VARCHAR` : v})` // A mean or a median of what the page reads as doubles is a double.
        : `${f}(${f === 'count' ? c : v}${column.page === 'DOUBLE' && (f === 'avg' || f === 'median') ? '::DOUBLE' : ''})`);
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
    if (new Set(headers).size < headers.length) diff(`${over} across ${title}: headers alike`, headers.map(short).join(', '));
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
      if (behind?.back) diff(`${over} across ${title}`, 'the menu open again by itself');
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
  if (file === 'csv') note('id read as text', await act(page, { read: { columns: [{ column: 'id', as: 'text' }] } }));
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
          ['label', 'count', 'NY', 'ny', '"NY "', 'New York', 'NULL'].map((read, at) => ({ read, type: at ? 'BIGINT' : 'VARCHAR' })),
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

// ------------------------------------------- the ML engineer's, and an
// assistant's: a row read whole, labels, failures, a hub, pasted actions

type Json = null | string | boolean | Digits | Json[] | { [key: string]: Json };
/** A JSON Lines file's lines at `rows` (from 0), and how many it has: read
 *  once a run, however many browsers ask. */
const held = new Map<File, Promise<{ count: number; lines: Map<number, Record<string, Json>> }>>();
function linesOf(file: File): Promise<{ count: number; lines: Map<number, Record<string, Json>> }> {
  if (!held.has(file))
    held.set(
      file,
      (async () => {
        // Its rows as recorded when it was built, held to its lines here.
        const rows = (JSON.parse(readFileSync(join(DATA, 'MANIFEST.json'), 'utf8')) as Record<string, { rows: number }>)[`drop/${basename(PATHS[file])}`]!.rows;
        const wanted = new Set(file === 'long' ? [...Array(rows).keys()] : [0, 1, Math.floor(rows / 2), rows - 1]);
        const lines = new Map<number, Record<string, Json>>();
        let count = 0;
        for await (const line of createInterface({ input: createReadStream(PATHS[file]), crlfDelay: Infinity })) {
          if (!line) continue;
          if (wanted.has(count)) lines.set(count, parsed(line) as Record<string, Json>);
          count++;
        }
        return { count, lines };
      })(),
    );
  return held.get(file)!;
}

/** The Row tab at the view's row `row`, its values and its trees in. */
async function rowSettled(page: Page, row: number): Promise<void> {
  await page.waitForFunction(
    (row) => {
      const fields = document.querySelector('#row-view');
      return document.querySelector('[data-row-head]')?.textContent === `Row ${(row + 1).toLocaleString('en-US')}` && !!fields?.querySelector('[data-field]') && !fields.classList.contains('opacity-60') && !fields.querySelector('[data-nested-reading]');
    },
    row,
    { timeout: STEP, polling: 30 },
  );
}
/** The Row tab opened on `name`'s cell of the view's row `row`. */
async function openRow(page: Page, name: string, row: number): Promise<void> {
  await showRow(page, row);
  const at = await sight(page, name);
  await press(page, at.column.x + Math.min(40, at.column.width / 2), at.top + at.rowHeight * (row - at.first + 0.5), 'double');
  await rowSettled(page, row);
}
async function nextRow(page: Page, row: number): Promise<void> {
  await page.click('[data-row-step=next]');
  await rowSettled(page, row);
}

/** A tree as it's drawn, every twist of it open. */
interface Tree {
  numbers?: string;
  ends?: string;
  lines?: { key: string; value: string; note?: string; tree?: Tree | null }[];
}
/** Field `index`'s tree, each twist and each "Show all" in it pressed. */
async function wholeTree(page: Page, index: number): Promise<{ tree: Tree | null; text: string; said: string[]; presses: number }> {
  const field = page.locator(`#row-view [data-field="${index}"]`);
  let presses = 0;
  for (; presses < 300; presses++) {
    const mark = () => field.evaluate((field) => [field.querySelectorAll('[data-twist][aria-expanded=false], [data-nested-more]').length, field.querySelectorAll('li').length, field.textContent!.length] as const);
    const before = await mark();
    if (before[0] === 0) break;
    await field.locator('[data-twist][aria-expanded=false], [data-nested-more]').first().evaluate((button) => (button as HTMLElement).click());
    const after = await until(page, mark, (now) => String(now) !== String(before));
    if (String(after) === String(before)) throw new Error('a press in a tree changes nothing');
  }
  return {
    presses,
    ...(await field.evaluate((field) => {
      const words = (at: Element | null | undefined) => at?.textContent ?? '';
      const level = (at: Element): Tree | null => {
        const kids = [...at.children];
        const numbers = kids.find((kid) => kid.querySelector(':scope > [data-nested-numbers]'));
        if (numbers) return { numbers: words(numbers.querySelector('[data-nested-numbers]')), ends: [...(numbers.querySelector('[data-nested-ends]')?.children ?? [])].map(words).join(' ') };
        const list = kids.find((kid) => kid.matches('ul'));
        if (!list) return null;
        return {
          lines: [...list.children].map((li) => {
            const twist = li.querySelector(':scope > [data-twist]');
            if (twist) return { key: words(twist.children[1]), value: words(twist.children[2]), tree: level(li) };
            const line = li.children[0]!;
            return { key: words(line.children[1]), value: words(line.children[2]), note: words(li.children[1]) };
          }),
        };
      };
      return { tree: level(field), text: words(field.children[1]), said: [...field.querySelectorAll('[data-nested-line]')].map(words) };
    })),
  };
}
const isNested = (value: Json | undefined): value is Json[] | { [key: string]: Json } => value !== null && typeof value === 'object' && !(value instanceof Digits);
const plainOf = (value: Json | undefined): string => (value === null || value === undefined ? 'NULL' : value instanceof Digits ? value.digits : String(value));
/** Where `tree` isn't the file's `value`, by the keys to it. */
function treeOff(tree: Tree | null | undefined, value: Json, path = ''): string[] {
  if (!isNested(value)) return [`${path}: no nested value`];
  const entries: [string, Json][] = Array.isArray(value) ? value.map((item, at) => [String(at), item]) : Object.entries(value);
  if (!entries.length) return tree ? [`${path}: a tree for an empty value`] : [];
  if (!tree) return [`${path}: no tree`];
  if (tree.numbers !== undefined) {
    const got = tree.numbers.split(', ');
    const want = entries.map(([, item]) => plainOf(item));
    const finite = want.map(Number).sort((a, b) => a - b);
    const ends = tree.ends?.match(/^least (\S+) greatest (\S+)$/);
    const off = got.length !== want.length ? [`${path}: ${got.length} numbers for ${want.length}`] : got.flatMap((text, at) => (digits(text) === digits(want[at]!) ? [] : [`${path}[${at}]: ${text} for ${want[at]}`]));
    if (!ends || Number(ends[1]) !== finite[0] || Number(ends[2]) !== finite.at(-1)) off.push(`${path}: ends ${short(tree.ends)}`);
    return off;
  }
  const lines = tree.lines ?? [];
  const off: string[] = [];
  const given = new Map(entries);
  // A key this row hasn't and others have is NULL.
  for (const { key, value } of lines) if (!given.has(key) && value !== 'NULL') off.push(`${path}.${key}: ${short(value)}, not in the file`);
  for (const [key, item] of entries) {
    const at = `${path}.${key}`;
    const line = lines.find((line) => line.key === key || (key === '' && line.key === '""'));
    if (!line) off.push(`${at}: not drawn`);
    else if (isNested(item)) off.push(...(Object.keys(item).length ? treeOff(line.tree, item, at) : /^no (items|fields)$/.test(line.value) ? [] : [`${at}: ${short(line.value)} for an empty value`]));
    else if (typeof item === 'string') {
      const text = [...item];
      if (text.length > 10_000 ? line.value !== `"${text.slice(0, 10_000).join('')}` : line.value !== `"${item}"`) off.push(`${at}: ${line.value.length} characters ${short(line.value)} for ${item.length} ${short(item)}`);
    } else if (item instanceof Digits ? digits(line.value) !== digits(item.digits) : line.value !== plainOf(item)) off.push(`${at}: ${short(line.value)} for ${plainOf(item)}`);
  }
  return off;
}
/** Where two JSON values aren't one, numbers by their digits. */
function jsonOff(got: Json | undefined, want: Json | undefined, path = ''): string[] {
  if (isNested(got) && isNested(want) && Array.isArray(got) === Array.isArray(want)) {
    const [a, b] = [got as Record<string, Json>, want as Record<string, Json>];
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((key) => (b[key] === undefined && a[key] === null ? [] : jsonOff(a[key], b[key], `${path}.${key}`)));
  }
  const alike = got instanceof Digits && want instanceof Digits ? digits(got.digits) === digits(want.digits) : got === want;
  return alike ? [] : [`${path}: ${short(got instanceof Digits ? got.digits : got)} for ${short(want instanceof Digits ? want.digits : want)}`];
}

/** L1: a JSON Lines file opened and rows of it read whole. */
async function wholeJob({ page, file, diff, note }: Visit): Promise<void> {
  const took = await openFile(page, PATHS[file], 'drop');
  const { count: lines, lines: truth } = await linesOf(file);
  if (numbered(await countOf(page)) !== lines) diff('its rows', `${await countOf(page)}, the file has ${lines} lines`);
  await panel(page, 'log', true);
  note(`open in ${took.toFixed(1)} s`, `${await facts(page)} | log: ${(await logText(page)).join(' / ').slice(0, 600)}`);
  await panel(page, 'columns', false);
  const columns = (await view(page)).columns;
  const keys = [...new Set([...truth.values()].flatMap((line) => Object.keys(line)))];
  if (JSON.stringify(columns.map(({ name }) => name)) !== JSON.stringify(keys)) diff('its columns', columns.map(({ name }) => name).join(', ').slice(0, 300));
  note('its nested columns', columns.filter(({ name }) => [...truth.values()].some((line) => isNested(line[name]))).map(({ name, type }) => `${name} ${type.slice(0, 80)}`).join('; '));
  let read = 0;
  for (const [at, [row, line]] of [...truth].entries()) {
    // Its nested cells in the table, where the page holds them whole.
    if (at === 0 || file === 'long') {
      await showRow(page, row);
      for (const { name } of columns.filter(({ name }) => isNested(line[name]))) {
        const cell = (await cellsOf(page, name)).get(row);
        if (cell === undefined) diff(`row ${row + 1}'s ${name} cell`, 'not drawn');
        else if (cell.length < 9_000) {
          let value: Json | undefined;
          try {
            value = parsed(cell) as Json;
          } catch {
            diff(`row ${row + 1}'s ${name} cell`, `not JSON: ${short(cell)}`);
            continue;
          }
          const off = jsonOff(value, line[name]);
          if (off.length) diff(`row ${row + 1}'s ${name} cell`, off.slice(0, 4).join('; '));
        }
      }
    }
    await openRow(page, columns[0]!.name, row);
    const fields = await rowTab(page);
    if (fields.length !== columns.length) diff(`row ${row + 1} in the Row tab`, `${fields.length} fields for ${columns.length}`);
    const plainOff = fields.flatMap(({ index, text }) => {
      const { name } = columns[index]!;
      const want = line[name];
      if (isNested(want)) return [];
      read++;
      const right = want instanceof Digits ? digits(text) === digits(want.digits) : typeof want === 'string' ? text === [...want].slice(0, 10_000).join('') : text === plainOf(want);
      return right ? [] : [`${name} ${short(text)} for ${short(plainOf(want))}`];
    });
    if (plainOff.length) diff(`row ${row + 1} read whole`, plainOff.join('; ').slice(0, 900));
    for (const { index } of fields) {
      const { name } = columns[index]!;
      const want = line[name];
      if (!isNested(want)) continue;
      read++;
      const title = `row ${row + 1}'s ${name}`;
      const { tree, text, said, presses } = await wholeTree(page, index);
      if (said.length) note(title, `no tree: ${said.join(' ')} (${text.length} characters drawn)`);
      else {
        const off = Object.keys(want).length || tree ? treeOff(tree, want) : /^no (items|fields)$/.test(text) ? [] : [`empty, drawn ${short(text)}`];
        if (off.length) diff(`${title} as a tree`, `${off.length}: ${off.slice(0, 5).join('; ')}`);
        if (at === 0 || file === 'long') note(title, `${presses} presses to open it whole`);
      }
      const field = page.locator(`#row-view [data-field="${index}"]`);
      await field.hover();
      const copied = await clipboard(page, () => field.getByRole('button', { name: 'Copy this value' }).click());
      let copy: Json | undefined;
      try {
        copy = parsed(copied ?? '') as Json;
      } catch {
        // Past the tree's limit the page says its copy is the start alone.
        (said.some((line) => /copies the first/.test(line)) ? note : diff)(`${title} copied`, `not JSON, ${copied?.length} characters: ${short(copied)}`);
        continue;
      }
      const off = jsonOff(copy, want);
      if (off.length) diff(`${title} copied`, `${off.length}: ${off.slice(0, 5).join('; ')}`);
    }
  }
  note('read whole', `${truth.size} rows, ${read} values`);
}

/** A row of the Row tab against the file's `want`, by column: what's off. */
async function rowOff(page: Page, columns: (Shown & { read: string })[], want: Text[]): Promise<Map<string, string>> {
  const off = new Map<string, string>();
  for (const { index, text } of await rowTab(page)) {
    const value = want[index]!;
    if (value !== null && value.length > 10_000 ? text !== value.slice(0, 10_000) : !same(text, value, columns[index]!.type)) off.set(columns[index]!.read, `${short(text)} for ${short(value)}`);
  }
  return off;
}
const orderOf = (by: string, direction: 'ASC' | 'DESC') => `${quoted(by)} IS NULL, coalesce(isnan(${quoted(by)}), false), ${quoted(by)} ${direction}, id`;

/** L2: the balance of a label, nulls, and rows that repeat, typed. */
async function labelsJob({ page, file, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  const { table } = known[file]!;
  /** A question typed, its answer holding each of `want`'s counts. */
  const ask = async (line: string, want: number[]) => {
    const said = await act(page, line);
    const counts = new Set(said.match(/[\d,]*\d/g) ?? []);
    const missing = want.filter((n) => !counts.has(grouped(n)));
    (missing.length ? diff : note)(line, `${said.replace(/\s+/g, ' ')}${missing.length ? `, the file's ${want.join(', ')}` : ''}`);
  };
  const one = async (sql: string) => Number((await oneOf(sql))[0]);
  const balance = async (column: string, where = 'true') => (await rowsOf(`SELECT count(*) FROM ${table} WHERE ${where} GROUP BY ${quoted(column)} ORDER BY (${quoted(column)} IS NULL), 1 DESC`)).map(([n]) => Number(n));
  await ask('top label', await balance('label'));
  await ask('top category', await balance('category'));
  for (const column of ['label', 'score', 'story', 'category']) {
    await ask(`nulls ${column}`, [await one(`SELECT count(*) FROM ${table} WHERE ${quoted(column)} IS NULL`)]);
    await ask(`distinct ${column}`, [await one(`SELECT count(DISTINCT ${quoted(column)}) FROM ${table}${column === 'score' ? ' WHERE NOT isnan(score)' : ''}`)]);
  }
  // Under a filter: the balance among the rows of one category.
  await act(page, 'filter category = refusal');
  await ask('top label', await balance('label', "category = 'refusal'"));
  await act(page, 'clear all');
  // Rows that repeat, over one column and over several together.
  for (const columns of [['story'], ['ID_1'], ['label', 'category'], ['label', 'category', 'score', 'price']]) {
    const sql = `SELECT count(*) AS n FROM ${table} GROUP BY ${columns.map(quoted).join(', ')} HAVING n > 1`;
    const [groups, most] = (await oneOf(`SELECT count(*), max(n) FROM (${sql})`)).map(Number);
    const refused = await opens(page, () => act(page, `duplicates ${columns.join(', ')}`));
    if (refused !== null) {
      diff(`duplicates of ${columns.join(', ')}`, refused);
      continue;
    }
    const count = await countOf(page);
    const first = (await cellsOf(page, 'count')).get(0);
    if (numbered(count) !== groups || numbered(first ?? '') !== most) diff(`duplicates of ${columns.join(', ')}`, `${count}, the first ${first} times, the file has ${groups}, ${most} times`);
    else note(`duplicates of ${columns.join(', ')}`, `${count}, the first ${first} times`);
    await shut(page);
  }
}

/** L3: the failures kept, the worst score first, stepped through. */
async function failuresJob({ page, file, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const { table, columns } = known[file]!;
  const rows = (rest: string) => texts(columns.map((column) => column.read), `FROM ${table} WHERE label = 'bad' ${rest}`);
  await cellMenu(page, 'label', 140);
  await runItem(page, /^Keep rows with this value$/);
  await until(page, async () => (await view(page)).filters?.length ?? 0, (n) => n === 1);
  await rest(page);
  for (const direction of ['asc', 'desc'] as const) {
    const sorts = (await columnMenu(page, 'score')).filter((item) => item.startsWith('Sort '));
    await runItem(page, new RegExp(`^${sorts[direction === 'asc' ? 0 : 1]!}`));
    await until(page, async () => (await view(page)).sort?.direction, (now) => now === direction);
    await rest(page);
    await showRow(page, 0);
    const want = await rows(`ORDER BY ${orderOf('score', direction === 'asc' ? 'ASC' : 'DESC')}`);
    if (numbered(await countOf(page)) !== want.length) diff(`the failures sorted ${direction}`, `${await countOf(page)}, the file has ${want.length}`);
    await openRow(page, 'score', 0);
    const off = new Map<string, { n: number; first: string }>();
    const steps = 25;
    for (let row = 0; row < steps; row++) {
      if (row) await nextRow(page, row);
      for (const [column, what] of await rowOff(page, columns, want[row]!)) off.set(column, { n: (off.get(column)?.n ?? 0) + 1, first: off.get(column)?.first ?? `row ${row + 1}: ${what}` });
    }
    for (const [column, { n, first }] of off) diff(`${steps} rows stepped through, score ${direction}: ${titled(column)}`, `${n} rows, ${first}`);
    const scores = [...(await cellsOf(page, 'score')).entries()].sort(([a], [b]) => a - b).slice(0, 3).map(([, text]) => text);
    note(`score ${direction}`, `${await countOf(page)}, ${scores.join(', ')}…`);
    await panel(page, 'log', false);
  }
  // Without the scores that aren't there.
  await act(page, 'filter score not null');
  const kept = (await rows('AND score IS NOT NULL')).length;
  if (numbered(await countOf(page)) !== kept) diff('the failures with a score', `${await countOf(page)}, the file has ${kept}`);
}

/** L4: the failures grouped by category, and one category's rows read. */
async function categoriesJob({ page, file, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const { table: from, columns } = known[file]!;
  await act(page, 'filter label = bad');
  const refused = await opens(page, () => act(page, { group: { keys: ['category'], summaries: ['count', 'avg(score)', 'min(score)', 'max(score)', 'median(price)'] } }));
  if (refused !== null) return diff('the failures by category', refused);
  const want = (await rowsOf(`SELECT category, count(*)::VARCHAR, ${['avg', 'min', 'max'].map((f) => `(${f}(score) FILTER (NOT isnan(score)))::VARCHAR`).join(', ')}, median(price)::VARCHAR FROM ${from} WHERE label = 'bad' GROUP BY 1 ORDER BY count(*) DESC, 1 NULLS LAST`)) as Text[][];
  const got = await table(page, 10);
  // `share` is the page's own column, beside the count.
  got.delete('share');
  if (got.size !== 6) return diff('the failures by category', `its columns: ${[...got.keys()].join(', ')}`);
  const off = [...got.values()].flatMap((cells, at) => unlike(cells, want.map((row) => row[at]!), (got, want) => (at ? figured(got ?? undefined, want, at === 1 ? 'BIGINT' : 'DOUBLE') : got === (want ?? 'NULL'))) ?? []);
  if (off.length) diff('the failures by category', off.join('; '));
  note('the failures by category', [...got].map(([name, cells]) => `${name}: ${cells.join(', ')}`).join(' | '));
  note('its totals', JSON.stringify(await totals(page)));
  // The largest category's rows, the lowest score first.
  const items = await cellMenu(page, 'category', 0);
  const behind = await opens(page, () => runItem(page, /^Show [\d,]+ rows?$/));
  if (behind !== null) return diff("a category's rows", `${behind}; ${items.join(', ')}`);
  await act(page, 'sort score asc');
  const rows = await texts(columns.map((column) => column.read), `FROM ${from} WHERE label = 'bad' AND category = ${literal(want[0]![0]!)} ORDER BY ${orderOf('score', 'ASC')}`);
  if (numbered(await countOf(page)) !== rows.length) diff("a category's rows", `${await countOf(page)}, the file has ${rows.length}`);
  await openRow(page, 'score', 0);
  for (let row = 0; row < 8; row++) {
    if (row) await nextRow(page, row);
    const id = (await rowTab(page)).find(({ index }) => columns[index]!.read === 'id')!.text;
    if (id !== rows[row]![columns.findIndex((column) => column.read === 'id')]) diff(`a category's row ${row + 1}`, `id ${id}`);
  }
}

/** What the status bar says was read of a remote file. */
const whereFrom = async (page: Page) => (await page.locator('footer [data-where-from]:visible').first().innerText({ timeout: STEP })).replace(/\s+/g, ' ');
/** A dataset's rows natively: the small one downloaded once, the large one
 *  read by range as DuckDB does. */
const hubs = new Map<File, Promise<{ from: string; rows: number }>>();
const hubTruth = (file: File) => {
  if (!hubs.has(file))
    hubs.set(
      file,
      (async () => {
        const folder = mkdtempSync(join(tmpdir(), 'tycho-sweep-hub-'));
        left.push(folder);
        let from = '';
        if (file === 'imdb') {
          const answer = await fetch(PATHS.imdb);
          if (!answer.ok) throw new Error(`the host answered ${answer.status}`);
          const path = join(folder, 'imdb.parquet');
          writeFileSync(path, Buffer.from(await answer.arrayBuffer()));
          from = `read_parquet(${literal(path)})`;
        } else {
          await db.run(`SET extension_directory = ${literal(folder)}`);
          await db.run('INSTALL httpfs');
          await db.run('LOAD httpfs');
          from = `read_parquet(${literal(PATHS[file])})`;
        }
        return { from, rows: Number((await oneOf(`SELECT count(*) FROM ${from}`))[0]) };
      })(),
    );
  return hubs.get(file)!;
};

/** L5: a dataset on a hub, opened by its address. */
async function hubJob({ page, file, diff, note }: Visit): Promise<void> {
  const { from, rows } = await hubTruth(file);
  const name = basename(PATHS[file]);
  const type = async (line: string) => {
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
    const input = page.locator('#first [role=combobox]');
    await input.click();
    await input.fill(line);
    await input.press('Enter');
  };
  // As a visitor meets it: the address typed, the ask read, and allowed.
  await type(PATHS[file]);
  const allow = page.locator('[data-ask-allow]');
  await allow.waitFor({ timeout: STEP });
  note('the ask', (await page.locator('[data-ask]').first().innerText()).replace(/\s+/g, ' ').slice(0, 700));
  await Promise.all([page.waitForURL((to) => to.hash.length > 1, { timeout: TIMEOUT }), allow.click()]);
  await until(page, () => page.locator('footer [data-where-from]:visible').first().innerText({ timeout: 500 }).catch(() => ''), (text) => /Read from/.test(text), TIMEOUT);
  note('allowed, and open', `${await whereFrom(page)}; ${await countOf(page)}`);
  // The page with its probes, the switch still on. Left once its count of
  // what's read rests, though a long range can still be out then (`leave`).
  let last = '';
  await until(page, async () => [last, (last = await whereFrom(page))], ([before, now]) => before === now && now !== '' && !/· (\d+(\.\d)?) kB · /.test(now!), STEP);
  // wait: fixed, no read begun in this span after the last
  await page.waitForTimeout(2000);
  await leave(page);
  await page.goto(url.href);
  const started = Date.now();
  await type(PATHS[file]);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoWorkbench?.state === 'open' && (globalThis as CheckGlobal).__tychoWorkbench!.name === name, name, { timeout: TIMEOUT, polling: 50 });
  await panel(page, 'log', true);
  const asked = page.locator('[data-rows-ask-text]');
  const settledOr = async () => {
    await until(page, async () => (await asked.count()) > 0 || (await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable?.pending === 0 && !(globalThis as CheckGlobal).__tychoViews!.tasks.length)), Boolean, LONG);
    if (await asked.count()) {
      note('asked first', `${(await asked.innerText()).replace(/\s+/g, ' ')} [${(await page.locator('[data-rows-ask] button').allInnerTexts().catch(() => [])).join(', ')}]`);
      return false;
    }
    await rest(page, LONG);
    return true;
  };
  const shown = await settledOr();
  note(`open in ${((Date.now() - started) / 1000).toFixed(1)} s`, `${await countOf(page)}; ${await whereFrom(page)}; log: ${(await logText(page)).join(' / ').slice(0, 400)}`);
  if (numbered(await countOf(page)) !== rows) diff('its rows', `${await countOf(page)}, the file has ${rows}`);
  const columns = (await rowsOf(`SELECT column_name, column_type FROM (DESCRIBE SELECT * FROM ${from})`)) as [string, string][];
  const read = (await view(page)).columns.map((column) => [column.name, column.type]);
  if (JSON.stringify(read) !== JSON.stringify(columns)) diff('its columns', `${JSON.stringify(read)} for ${JSON.stringify(columns)}`);
  if (!shown) return;
  const cellsHeld = async (what: string, offset: number) => {
    for (const [column, type] of columns.slice(0, 6)) {
      const cells = [...(await cellsOf(page, column))].filter(([row]) => row >= offset).sort(([a], [b]) => a - b).slice(0, 8);
      const want = await texts([column], `FROM (SELECT * FROM ${from} LIMIT 8 OFFSET ${cells[0]?.[0] ?? 0})`);
      const off = unlike(cells.map(([, text]) => (text.length > 9_000 ? want[0]![0]! : text)), want.slice(0, cells.length).map((row) => row[0]!), (got, value) => (value !== null && value.length > 9_000) || same(got ?? undefined, value, type));
      if (off || !cells.length) diff(`${what}: ${column}`, off ?? 'no cell drawn');
    }
    note(what, await whereFrom(page));
  };
  await cellsHeld('its first rows', 0);
  await act(page, `jump ${rows}`, LONG).catch((error: Error) => note('jump to its end', error.message));
  if (await settledOr()) await cellsHeld('its last rows', rows - 8);
  await act(page, 'jump 1', LONG).catch(() => {});
  // One row read whole.
  const long = columns.find(([name]) => name === 'text')![0];
  await openRow(page, long, 0);
  const field = page.locator(`#row-view [data-field="${columns.findIndex(([name]) => name === long)}"]`);
  await field.hover();
  const copied = await clipboard(page, () => field.getByRole('button', { name: 'Copy this value' }).click(), TIMEOUT);
  const [text] = await oneOf(`SELECT ${quoted(long)} FROM ${from} LIMIT 1`);
  if (copied !== text) diff("its first row's text copied", `${copied?.length} characters for ${text?.length}`);
  note('one row read whole', await whereFrom(page));
  if (file === 'imdb') {
    // The balance of its label, and its failures' text.
    const said = await act(page, 'top label', LONG);
    const balance = (await rowsOf(`SELECT count(*) FROM ${from} GROUP BY label ORDER BY 1 DESC`)).map(([n]) => grouped(Number(n)));
    (balance.every((n) => said.includes(n)) ? note : diff)('top label', `${said.replace(/\s+/g, ' ')}, the file's ${balance.join(', ')}; ${await whereFrom(page)}`);
    await act(page, 'filter label = 1', LONG);
    const kept = (await oneOf(`SELECT count(*) FROM ${from} WHERE label = 1`))[0];
    if (numbered(await countOf(page)) !== Number(kept)) diff('one label kept', `${await countOf(page)}, the file has ${kept}`);
    if (await settledOr()) note('one label kept', `${await countOf(page)}; ${await whereFrom(page)}`);
    await act(page, 'clear all', LONG);
  }
  if (file === 'fineweb') {
    // What a look at its long text says before it reads it, unpressed.
    await panel(page, 'columns', true);
    const at = columns.findIndex(([name]) => name === long);
    await page.click(`#columns button[data-column="${at}"]`);
    // wait: fixed, whatever starts unasked is drawn by then
    await page.waitForTimeout(1500);
    note(`${long}'s profile`, `${(await page.locator('#columns [data-profile]').innerText({ timeout: 2000 }).catch(() => 'none')).replace(/\s+/g, ' ')}; ${await whereFrom(page)}`);
    await page.click(`#columns button[data-column="${at}"]`);
    await panel(page, 'columns', false);
  }
  // What a step over every row says before it reads it: on the large file,
  // more than may be read unasked.
  const by = columns.find(([, type]) => type !== 'VARCHAR')![0];
  const said = await answerTo(page, `sort ${by} desc`, TIMEOUT).catch((error: Error) => error.message.slice(0, 300));
  if (file === 'imdb') await rest(page, LONG);
  // wait: fixed, an ask is drawn a frame or two after its command's answer
  await page.waitForTimeout(1500);
  note(`sort ${by} desc`, `${said.replace(/\s+/g, ' ')} | ${await noticeOf(page)} | ${(await page.locator('#tasks').innerText({ timeout: 1000 }).catch(() => '')).replace(/\s+/g, ' ')} | ${await whereFrom(page)}`);
}

/** `line` put in the command bar as a paste is, then Enter (unless not to). */
async function paste(page: Page, line: string, enter = true): Promise<void> {
  const input = page.locator('#command-bar [role=combobox]');
  for (let tries = 0; !(await input.count()); tries++) {
    if (tries === 5) throw new Error("the command bar didn't open");
    await page.keyboard.press('ControlOrMeta+K');
    await input.waitFor({ timeout: 2000 }).catch(() => {});
  }
  await input.focus();
  await page.evaluate((text) => {
    const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]')!;
    input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.setSelectionRange(text.length, text.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste', data: text }));
  }, line);
  if (enter) await page.keyboard.press('Enter');
}
interface Told {
  file: { name: string; kind: string; rows: number; columns: number };
  columns: { n: number; name: string; cut?: true; type: string; min?: number | string; max?: number | string; nulls?: number }[];
  sample?: { columns: string[]; rows: (string | null)[][] };
}
/** "Copy context" from Share, its text and the JSON of the file in it. */
async function context(page: Page, rows: boolean): Promise<{ text: string; json: string; told: Told }> {
  const item = `#share [data-share=${rows ? 'context-rows' : 'context'}]`;
  await page.click('[data-share-open]');
  await page.waitForSelector(item, { state: 'visible', timeout: STEP });
  const text = await clipboard(page, () => page.click(item));
  await page.keyboard.press('Escape');
  await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
  if (text === null) throw new Error('no context on the clipboard');
  const json = text.slice(text.indexOf('## The file\n')).split('----------\n')[1] ?? '';
  return { text, json, told: JSON.parse(json) as Told };
}

/** An assistant's route: the context copied, and actions written from it
 *  alone, each pasted in the bar. */
async function pastedJob({ page, file, diff, note }: Visit, known: Record<string, Known>): Promise<void> {
  await openFile(page, PATHS[file], 'picker');
  await panel(page, 'log', false);
  await panel(page, 'columns', false);
  const { table: from, columns } = known[file]!;
  const send = async (action: object, timeout = TIMEOUT) => {
    const answer = await answerTo(page, JSON.stringify(action), timeout, (line) => paste(page, line));
    // One refused leaves the bar open.
    if (await page.locator('#command-bar [role=combobox]').count()) await page.keyboard.press('Escape');
    await rest(page);
    return answer.replace(/\s+/g, ' ');
  };
  let { json, told } = await context(page, false);
  if (file === 'parquet')
    for (const end = Date.now() + STEP; !told.columns.some((column) => column.min !== undefined) && Date.now() < end; ) ({ json, told } = await context(page, false));
  note('the context', `${told.columns.length} columns, ${json.length} characters; ${told.columns.map((column) => `${column.n} ${short(column.name.slice(0, 24))} ${column.type}${column.min === undefined ? '' : ` ${column.min} to ${column.max}`}${column.nulls === undefined ? '' : `, ${column.nulls} null`}`).join('; ')}`);
  if (told.file.rows !== ROWS || told.columns.length !== columns.length) diff('the context: its file', JSON.stringify(told.file));
  for (const [at, column] of columns.entries()) {
    const said = told.columns[at]!;
    const title = `the context: ${titled(column.read)}`;
    if (said.n !== at + 1 || (said.cut ? !column.read.startsWith(said.name.replace(/…$/, '')) : said.name !== column.read)) diff(title, `${said.n} ${short(said.name)}`);
    if (said.nulls !== undefined && said.nulls !== column.nulls) diff(`${title}'s nulls`, `${said.nulls} for ${column.nulls}`);
    // A number's own digits, as the JSON writes them.
    const own = (parsed(json) as { columns: { min?: Digits | string; max?: Digits | string }[] }).columns[at]!;
    for (const [end, want] of [[own.min, column.lo], [own.max, column.hi]] as const)
      if (end !== undefined && want !== undefined && (end instanceof Digits ? digits(end.digits) !== digits(want) : end !== want)) diff(`${title}'s range`, `${end instanceof Digits ? end.digits : end} for ${want}`);
  }
  /** A column as an assistant writes it: its name, or its number if cut. */
  const ref = (name: string) => {
    const at = columns.findIndex((column) => column.read === name);
    const said = told.columns[at]!;
    return said.cut ? said.n : said.name;
  };
  // Every column named in an action: kept where it isn't NULL, and pinned.
  for (const column of columns) {
    const title = `pasted, ${titled(column.read)}`;
    // The long name's column is past what may be pinned, and the page says so.
    const wide = column.read === LONG_NAME;
    const answer = await send({ actions: [{ filter: { column: ref(column.read), op: 'not null' } }, ...(wide ? [] : [{ pin: { column: ref(column.read) } }])] });
    const at = await view(page);
    const count = numbered(await countOf(page)) || 0;
    if (at.filters?.length !== 1 || count !== ROWS - column.nulls) diff(title, `${await countOf(page)} for ${ROWS - column.nulls}: ${answer}`);
    if (!wide && (await placed(page)).columns.find((shown) => shown.pinned)?.name !== column.read) diff(`${title}: pinned`, answer);
    await send({ actions: [{ clear: 'all' }, ...(wide ? [] : [{ unpin: { column: ref(column.read) } }])] });
  }
  // One job of each kind.
  const one = async (sql: string) => Number((await oneOf(sql))[0]);
  const rowsAre = async (what: string, action: object, sql: string) => {
    const answer = await send(action);
    const want = await one(sql);
    ((numbered(await countOf(page)) || 0) === want ? note : diff)(what, `${await countOf(page)} for ${want}: ${answer}`);
  };
  const says = async (what: string, action: object, want: number[]) => {
    const answer = await send(action);
    (want.every((n) => answer.includes(grouped(n))) ? note : diff)(what, `${answer}, the file's ${want.join(', ')}`);
  };
  const opened = async (what: string, action: object, want: number) => {
    let answer = '';
    const refused = await opens(page, async () => (answer = await send(action)));
    if (refused !== null) return diff(what, `${refused} ${answer}`), false;
    ((numbered(await countOf(page)) || 0) === want ? note : diff)(what, `${await countOf(page)} for ${want}: ${answer}; ${JSON.stringify(await totals(page)).slice(0, 300)}`);
    return true;
  };
  await rowsAre('a month', { actions: [{ clear: 'all' }, { filter: { column: 'at', period: 'month', op: '=', value: '2025-03-01' } }] }, `SELECT count(*) FROM ${from} WHERE date_trunc('month', "at") = '2025-03-01'`);
  await rowsAre('a value with a line break, sorted', { actions: [{ clear: 'all' }, { filter: { column: ref('say "hi"'), op: '=', value: 'line one\nline two' } }, { sort: { column: ref('line\nbreak'), direction: 'desc' } }, { hide: [ref('last, first'), 'nothing'] }, { jump: { row: 3 } }] }, `SELECT count(*) FROM ${from} WHERE "say ""hi""" = 'line one' || chr(10) || 'line two'`);
  const third = (await cellsOf(page, 'id')).get(2);
  const wanted = (await oneOf(`SELECT id FROM ${from} WHERE "say ""hi""" = 'line one' || chr(10) || 'line two' ORDER BY "line${'\n'}break" DESC, id LIMIT 1 OFFSET 2`))[0];
  if (third !== wanted) diff('a value with a line break, sorted: its third row', `id ${third} for ${wanted}`);
  await send({ show: 'all' });
  await rowsAre('a value with a space after it', { actions: [{ clear: 'all' }, { filter: { column: 'city', op: 'in', value: ['NY ', 'New York'] } }] }, `SELECT count(*) FROM ${from} WHERE city IN ('NY ', 'New York')`);
  await says('the most common', { actions: [{ clear: 'all' }, { top: { column: 'city' } }] }, [2500, 1500, 1000, 500]);
  await says('the nulls', { nulls: { column: ref('note') } }, [1200]);
  await says('the different values', { distinct: { column: ref(LONG_NAME) } }, [50]);
  await send({ find: 'Ticket 42:' });
  const found = await until(page, () => page.evaluate(() => document.querySelector('#find [role=status]')?.textContent ?? ''), (text) => /match|of \d/.test(text));
  (/^(1 match|1 of 1)/.test(found) ? note : diff)('a text found', `${found}, the file has 1`);
  if (await page.locator('#find').count()) await page.locator('#find').getByRole('button', { name: 'Close find' }).click();
  if (await opened('repeated pairs', { duplicates: [ref('note'), 'select'] }, await one(`SELECT count(*) FROM (SELECT 1 FROM ${from} GROUP BY note, "select" HAVING count(*) > 1)`))) await send({ undo: {} });
  const long = ref(LONG_NAME);
  if (await opened('grouped by the long name', { group: { keys: [{ column: long }], summaries: ['count', 'sum(price)', 'max(line\nbreak)'] } }, 50)) {
    if (await opened("one group's rows", { rows: [7] }, 120)) await send({ undo: {} });
    await send({ undo: {} });
  }
  // Its cut name is refused with the way on, its number taken.
  const cut = await send({ group: { keys: ['label'], summaries: [`sum(${told.columns[columns.findIndex((column) => column.read === LONG_NAME)]!.name})`] } });
  (/its number/.test(cut) ? note : diff)('the long name, cut, in a summary', cut);
  if (await opened('the long name in a summary', { group: { keys: ['label'], summaries: [`sum(${long})`] } }, 3)) {
    const drawn = (await table(page, 3)).get(`sum(${LONG_NAME})`);
    const want = (await rowsOf(`SELECT sum(${quoted(LONG_NAME)})::VARCHAR FROM ${from} GROUP BY label ORDER BY count(*) DESC`)).map(([sum]) => grouped(Number(sum)));
    if (drawn?.map((sum) => grouped(numbered(sum ?? ''))).join() !== want.join()) diff('the long name summed', `${drawn?.join()} for ${want.join()}`);
  }
  while ((await views(page)).length > 1) await send({ undo: {} });
  if (await opened('a pivot', { group: { keys: ['label'], across: 'city', summaries: ['sum(price)'] } }, 3)) {
    if (await opened("a pivot row's rows", { rows: ['good'] }, 4200)) await send({ undo: {} });
    await send({ undo: {} });
  }
  if (file === 'csv') {
    await rowsAre('an id too long for a number', { filter: { column: 'order_no', op: '=', value: '99999999999999990005' } }, 'SELECT 1');
    await send({ clear: 'all' });
    note('read as text', await send({ read: { columns: [{ column: 'id', as: 'text' }] } }));
    await until(page, async () => (await view(page)).columns.find((column) => column.name === 'id')?.type, (type) => type === 'VARCHAR', LONG);
    await rest(page, LONG);
    await rowsAre('an id read as text', { filter: { column: 'id', op: '=', value: '42' } }, 'SELECT 1');
    await send({ clear: 'all' });
  }
  const sql = await send({ sql: {} });
  if (!/SELECT|FROM/.test(sql)) note('the view as SQL', sql.slice(0, 300));
  const [saved] = await Promise.all([page.waitForEvent('download', { timeout: TIMEOUT }).catch(() => null), send({ export: 'csv' })]);
  const path = await saved?.path();
  if (!path) diff('saved as a CSV', `no file: ${await noticeOf(page)}`);
  else {
    const rows = await one(`SELECT count(*) FROM read_csv(${literal(path)}, header = true, all_varchar = true, quote = '"', escape = '"')`);
    (rows === ROWS ? note : diff)('saved as a CSV', `${saved!.suggestedFilename()}, ${rows} rows`);
  }
  // With rows of the file in it: each cell the file's own.
  const { told: withRows } = await context(page, true);
  const five = await texts(columns.map((column) => column.read), `FROM ${from} LIMIT 5`);
  for (const [at, column] of columns.entries()) {
    // Its columns are the view's, in the view's order: a name cut is told
    // by its start.
    const place = withRows.sample?.columns.findIndex((name) => name === column.read || (name.length >= 100 && column.read.startsWith(name.replace(/…$/, '')))) ?? -1;
    const off = unlike((withRows.sample?.rows ?? []).map((row) => row[place]!), five.map((row) => row[at]!), (got, want) => (want === null ? got === null : got != null && (same(got, want, column.type) || (got.length >= 100 && want.startsWith(got.replace(/…$/, ''))))));
    if (off) diff(`the context's sample rows: ${titled(column.read)}`, off);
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
  const focusRow = async (name: string, row: number) => {
    await cellMenu(page, name, row);
    await runItem(page, /^Focus row in panel$/);
    await rowSettled(page, row);
  };
  /** The places of L1 to L5 and of an assistant's route. */
  const reads = async () => {
    await step('a nested row', async () => {
      await shut();
      await look('nested-cells');
      await focusRow('events', 0);
      await look('nested-row');
      await page.locator('#row-view [data-twist][aria-expanded=false]:visible').first().click();
      await frames(page);
      await page.locator('#row-view [data-nested-more]:visible').first().click();
      await look('nested-open');
      await shut();
    });
    await step('the failures', async () => {
      await page.goto('about:blank');
      await page.goto(url.href);
      await openFile(page, PATHS.parquet, 'picker');
      await act(page, { actions: [{ filter: { column: 'label', op: '=', value: 'bad' } }, { sort: { column: 'score', direction: 'asc' } }, { pin: { column: 'score' } }] });
      await shut();
      await look('failures');
      await focusRow('story', 0);
      await look('failure-row');
      await nextRow(page, 1);
      await look('failure-next');
      await shut();
    });
    await step('by category', async () => {
      const refused = await opens(page, () => act(page, { group: { keys: ['category'], summaries: ['avg(score)', 'max(score)'] } }));
      if (refused !== null) throw new Error(refused);
      await shut();
      await look('categories');
      await act(page, 'undo');
      await act(page, 'clear all');
    });
    await step('the context', async () => {
      await page.click('[data-share-open]');
      await page.waitForSelector('#share [data-share=context]', { state: 'visible', timeout: STEP });
      await clipboard(page, () => page.click('#share [data-share=context]'));
      await look('context');
      await page.keyboard.press('Escape');
      await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
    });
    await step('a pasted action', async () => {
      await paste(page, JSON.stringify({ actions: [{ clear: 'all' }, { filter: { column: 'say "hi"', op: '=', value: 'line one\nline two' } }, { sort: { column: 'line\nbreak', direction: 'desc' } }, { hide: ['last, first'] }] }), false);
      await look('pasted');
      await paste(page, JSON.stringify({ group: { keys: ['label'], summaries: [`sum(${LONG_NAME.slice(0, 120)})`] } }));
      await look('pasted-refused');
      for (let tries = 0; tries < 2; tries++) await page.keyboard.press('Escape');
    });
    await step('a hub', async () => {
      await page.goto('about:blank');
      await page.goto(url.href);
      await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
      const input = page.locator('#first [role=combobox]');
      await input.click();
      await input.fill(PATHS.imdb);
      await input.press('Enter');
      await page.locator('[data-ask-allow]').waitFor({ timeout: STEP });
      await look('hub-ask');
      await Promise.all([page.waitForURL((to) => to.hash.length > 1, { timeout: TIMEOUT }), page.locator('[data-ask-allow]').click()]);
      await until(page, () => countOf(page), (text) => text === '25,000 rows', TIMEOUT);
      // wait: fixed, the first rows' read over the network, on a page with no probes
      await page.waitForTimeout(3000);
      await look('hub-open');
    });
  };
  page.on('pageerror', (error) => lines.push(`DIFF  ${where}: a page error: ${error.message}`));
  page.on('console', (message) => message.type() === 'error' && !(shooting && message.text().startsWith('Refused to apply a stylesheet')) && lines.push(`DIFF  ${where}: a console error: ${message.text().slice(0, 300)}`));
  try {
    await page.goto(url.href);
    await openFile(page, job === 'reads' ? PATHS.long : PATHS.csv, 'picker');
    await look('open');
    if (job === 'reads') await reads();
    else if (job === 'answers') {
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
            await cellMenu(page, '"NY "', 0);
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
  whole: { over: ['embeddings', 'wide', 'long'], parts: 1, run: wholeJob },
  labels: { over: ['parquet'], parts: 1, run: labelsJob },
  failures: { over: ['parquet'], parts: 1, run: failuresJob },
  categories: { over: ['parquet'], parts: 1, run: categoriesJob },
  hub: { over: ['imdb', 'fineweb'], parts: 1, run: hubJob },
  pasted: { over: ['csv', 'parquet'], parts: 1, run: pastedJob },
};

/** What the messy file loses by a limit `README.md` names, each with the
 *  rows it's in: another count, column, or value is a difference. */
const ZEROS = /^(the rows as (csv|parquet|jsonl)|the (csv|parquet|jsonl) opened again): last, first: 510 of 4200: row \d+: "(-0\.0" for "0\.0|0\.0" for "-0\.0)"$/;
const LIMITS: Record<string, [RegExp, string][]> = {
  total: [[/^19 rows filtered and sorted, .*: last, first: 2 of 19: row 11: "0\.0" for "-0\.0"$/, 'two zeros DuckDB calls equal']],
  away: [
    [ZEROS, 'two zeros DuckDB calls equal'],
    [/^(the rows as parquet|the parquet opened again): span: 1050 of 4200: row 19: "30 days" for "1 month"$/, 'two intervals DuckDB calls equal'],
    [/^the (csv|jsonl) opened again: nanos: 3150 of 4200: /, 'a time read to the microsecond'],
    [/^the jsonl opened again: odd day: 2100 of 4200: /, 'odd dates beside infinite ones, read as times'],
    [/^the jsonl opened again: at: 4200 of 4200: /, 'a zoned time opened as a time at UTC'],
    [/^the pivot's jsonl opened again: not opened: .* has keys that differ only by their case: "NY", "ny"\./, 'keys that differ by case'],
  ],
};

/** One job over one file in one engine, in a page of its own: its lines,
 *  said together at its end. */
async function visit(job: string, file: File, name: string, part: number, parts: number): Promise<number> {
  const where = `${job}, ${name}, ${basename(PATHS[file])}${parts > 1 ? ` ${part + 1}/${parts}` : ''}`;
  const started = Date.now();
  const lines: string[] = [];
  let differ = 0;
  const diff: Say = (what, detail) => {
    const limit = file === 'csv' || file === 'parquet' ? LIMITS[job]?.find(([form]) => form.test(`${what}: ${detail}`)) : undefined;
    if (limit) return void lines.push(`limit ${where}: ${what}: ${limit[1]}`);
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
    context.on('console', (message) => message.type() === 'error' && !cutOff(message) && diff('a console error', message.text().slice(0, 300)));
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
    if (!/^https:/.test(PATHS[file]) && !existsSync(PATHS[file])) {
      console.log(`skip  ${job}, ${basename(PATHS[file])}: not built`);
      continue;
    }
    // GCAT's and the 1 GB CSV's asks are few: one page.
    const parts = file === 'gcat' || file === 'x6' ? 1 : split;
    for (const name of browsers) for (let part = 0; part < parts; part++) (file === 'x6' || file === 'embeddings' || file === 'wide' || (job === 'away' && name === 'webkit') ? alone : work).push(() => visit(job, file, name, part, parts));
  }
}
for (const walk of ['looks', 'answers', 'reads'].filter((walk) => jobs.includes(walk))) {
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
await run(work, Number(list('pages', ['6'])[0]));
await run(alone, 1);
if (left.length) console.log(`left: ${left.join(' ')}`);
console.log(differ ? `${differ} differences` : "ok  every value is the file's");
if (differ) process.exitCode = 1;
