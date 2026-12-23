// The sweep by hand over the messy file (`data/messy_files.ts`): the app
// driven through the page as a visitor would, each value held to the file's
// own, read on native DuckDB with SQL written here and never the app's.
//
// `cells`: each messy file opened, its rows, columns, and types, then every
// row drawn and every cell's exact text (`?cells`) against the file's value.
// The page is large (3200 by 2400) and its rows Compact, so a screen holds
// many, and as many columns are shown at a time as fit. Three pages run at
// once, and Chromium draws on the GPU (its new headless mode). The CSV's own values
// are its text, an empty string kept apart from NULL, read as the type it
// means (`messy-expected.ts`), so what the app's reading loses is a
// difference here.
//
// It judges nothing for the reader: a difference is printed once a column,
// with how many cells differ and the first of them, and the run ends 1 where
// there are any. What each means is PLAN.md's "Found".
//
// Run on the release build (`just tycho preview`), after `just tycho
// messy-files`.
// Usage: node apps/tycho/perf/sweep.ts [url] [--files csv,parquet] [--browsers chromium,firefox,webkit]

import { createRequire } from 'node:module';
import { join } from 'node:path';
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
const files = list('files', ['csv', 'parquet']) as ('csv' | 'parquet')[];
const browsers = list('browsers', ['chromium', 'firefox', 'webkit']);
const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };

type Text = string | null;
type CheckGlobal = {
  __tychoWorkbench?: { state: string; name: string | null; ingest: string | null; rows: number };
  __tychoView?: { columns: { name: string; type: string }[] } | null;
  __tychoTable?: { rows: number; first: number; end: number; pending: number; failed: number };
  __tychoTableLayout?: { columns: { name: string; width: number }[] };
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

const work: (() => Promise<number>)[] = [];
for (const kind of files) {
  const columns = EXPECTED.filter((column) => !column.only || column.only === kind);
  const known: Truth = { columns, values: await truth(kind, columns) };
  for (const name of browsers) work.push(() => cells(name, kind, known));
}
let differ = 0;
await Promise.all(
  Array.from({ length: 3 }, async () => {
    for (let next = work.shift(); next; next = work.shift()) {
      const found = await next();
      differ += found;
    }
  }),
);
console.log(differ ? `${differ} differences` : "ok  every cell is the file's");
if (differ) process.exitCode = 1;
