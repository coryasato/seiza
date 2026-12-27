// Nested values through the page, in Chromium, Firefox, and WebKit
// (`just tycho nested [url]`): one set of nested values written here as a
// JSON Lines file and as a Parquet file, and the same steps run over both.
// What the Row tab should draw is worked out here from the values alone
// (`levelOf`), never read from the crate, and compared with the page's own
// elements.
//
// Scenarios, each in a fresh context, `.jsonl` and `.parquet` its two files
// (`--only tree` runs both, `--only tree.jsonl` one):
// 1. `tree`: the first row's trees as they open (an object's first level, a
//    short list, numbers as running text with their least and greatest),
//    then rows 1 to 4 with every twist opened against the file's values (an
//    object four deep, a list of objects, 768 numbers, "Show all 768" and
//    "Show less", an empty list beside a NULL, a text past the page's cut);
//    "Collapse all"; a twist left
//    open on the next row; each value's copy; a value past the tree's limit
//    in its line, and its copy; the tree by keyboard.
// 2. `late`: with the trees' answer held back: the row before, still drawn
//    faded, copies none of its nested values; the next row pressed
//    meanwhile, "Reading…", a copy that waits, the trees landing with
//    nothing moved, heard once and for the last row alone; the read refused,
//    its lines, its copies (a cut value's too), and Try again.
// 3. `features`: a filter, find, Keep and Leave out, the filter editor,
//    top, distinct, duplicates, and a pivot on a nested column; a sort on
//    one refused as typed and as JSON, and offered by no header's menu, nor
//    by the sort editor.
// 4. `groups`: grouped by a nested column, each group's "Show rows" as many
//    rows as it counted, a cut key's answered in words; the key in the Row
//    tab, by the file's kind.
// 5. `profile`: each nested column's lengths or keys in the column list.
// 6. `kept`: a kept view, All rows, and a link, each rewritten to sort by a
//    nested column, said and opened without it.
// 7. `remote` (the Parquet file alone, from a host here): a row allowed
//    draws its trees with no ask; a row whose grant ended with its page on
//    screen (`?bench`'s `__tychoEndGrants`) says what its read fetches, and
//    no query for it is sent, nor anything asked of the host, until the
//    press, by a copy neither; no query names the file ungranted.
// 8. `phone`: at 390 px by touch, the trees in the panels' sheet, a twist, a
//    copy, the next row, a value with no tree, nothing past the sheet's edge.
// After each, nothing left held in DuckDB.
//
// Scenarios run a few at a time, in all three browsers at once (`--at-once`,
// 4): every step waits on a condition, so a busy machine slows a run and
// changes no answer.
//
// Against the dev server by default; pass the preview's URL for the release
// build (`remote` needs it: the switch's form is the Worker's).
// Usage: node apps/tycho/perf/nested.ts [url] [--only tree,late.jsonl,…] [--browsers chromium,firefox,webkit] [--at-once n] [--quiet]

import { createReadStream, mkdtempSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { deflateSync, inflateSync } from 'node:zlib';
import { chromium, firefox, webkit, type Browser, type BrowserType, type ConsoleMessage, type Locator, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { answerTo } from './answers.ts';
import { panel } from './panels.ts';
import { turnSwitchOn } from './switch-on.ts';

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
const atOnce = Number(flag('at-once') ?? 4);
/** Only what failed, and each scenario's time. */
const quiet = process.argv.includes('--quiet');
const stray = process.argv.slice(2).filter((arg) => arg.startsWith('--') && !/^--(only|browsers|at-once|quiet)(=|$)/.test(arg));
if (stray.length || !(atOnce >= 1)) {
  console.error(`takes [url] [--only …] [--browsers …] [--at-once n] [--quiet]; got ${stray.join(', ') || flag('at-once')}`);
  process.exit(2);
}

const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
/** What the page logs because a scenario refused a read on purpose. */
const EXPECTED_ERRORS = /test: refused/;

// ------------------------------------------------------------ the values

/** A number by its own digits: what the file writes and the page draws. */
class Num {
  text: string;
  constructor(text: string | number) {
    this.text = String(text);
  }
}
type Value = null | string | Num | Value[] | { [key: string]: Value };
type Row = Record<string, Value>;

const isObject = (value: Value): value is { [key: string]: Value } => value !== null && typeof value === 'object' && !Array.isArray(value) && !(value instanceof Num);
/** A value as compact JSON, a number in its own digits. */
function json(value: Value): string {
  if (value === null) return 'null';
  if (typeof value === 'string') return JSON.stringify(value);
  if (value instanceof Num) return value.text;
  if (Array.isArray(value)) return `[${value.map(json).join(',')}]`;
  return `{${Object.entries(value).map(([key, item]) => `${JSON.stringify(key)}:${json(item)}`).join(',')}}`;
}

const ROWS = 240;
/** The table's and the Row tab's cut of a value (`crate/src/row.rs`). */
const CUT = 10_000;
/** 768 numbers, none repeated and none whole, so both files write each in
 *  the same digits. */
const EMBEDDING = Array.from({ length: 768 }, (_, k) => new Num((((k * 37) % 1999) - 999.5) / 1000));
/** Past the tree's 4,000,000 characters. */
const HUGE = Array.from({ length: 4_100 }, () => 'h'.repeat(1_000));
const HUGE_ROW = 4;
const LONG_ROW = 2;

const rowOf = (i: number): Row => ({
  id: new Num(i + 1),
  kind: i % 2 ? 'b' : 'a',
  deep: { customer: { plan: { limits: { seats: new Num(i), regions: i % 2 ? ['eu'] : ['us', 'eu'] } } } },
  calls: [
    { name: 'lookup', arguments: { query: `q${i % 3}` } },
    { name: 'reply', arguments: { query: null } },
  ],
  embedding: i === 0 ? EMBEDDING : EMBEDDING.slice(0, 4),
  empty: i % 2 ? [] : null,
  tags: i % 3 === 0 ? ['x', 'y'] : i % 3 === 1 ? [] : null,
  // Two texts of one number: two groups.
  scores: [new Num(i % 4 === 0 ? '-0.0' : '0.0')],
  notes: [{ text: i === LONG_ROW ? 'z'.repeat(11_000) : `note ${i % 6}` }],
  by_user: { [`user_${i}`]: new Num(i) },
  // A JSON column in both files, plain values among its nested ones.
  mixed: i % 4 === 0 ? { a: new Num(i) } : i % 4 === 1 ? new Num(12) : [new Num(i)],
  huge: i === HUGE_ROW ? HUGE : ['small'],
});
const VALUES = Array.from({ length: ROWS }, (_, i) => rowOf(i));
const NESTED = ['deep', 'calls', 'embedding', 'empty', 'tags', 'scores', 'notes', 'by_user', 'mixed', 'huge'];
/** What the Parquet file holds each column as. */
const TYPES: Record<string, string> = {
  id: 'BIGINT',
  kind: 'VARCHAR',
  deep: 'STRUCT(customer STRUCT(plan STRUCT(limits STRUCT(seats BIGINT, regions VARCHAR[]))))',
  calls: 'STRUCT("name" VARCHAR, arguments STRUCT(query VARCHAR))[]',
  embedding: 'DOUBLE[]',
  empty: 'VARCHAR[]',
  tags: 'VARCHAR[]',
  scores: 'DOUBLE[]',
  notes: 'STRUCT("text" VARCHAR)[]',
  by_user: 'MAP(VARCHAR, BIGINT)',
  mixed: 'JSON',
  huge: 'VARCHAR[]',
};

type Kind = 'jsonl' | 'parquet';
const scratch = mkdtempSync(join(tmpdir(), 'tycho-nested-'));
const FILE: Record<Kind, string> = { jsonl: join(scratch, 'nested-values.jsonl'), parquet: join(scratch, 'nested-values.parquet') };
/** Numbers that don't compress, in row groups of about 6 MB, for a remote
 *  row's figure. */
const REMOTE = join(scratch, 'nested-remote.parquet');

async function writeFiles(): Promise<void> {
  writeFileSync(FILE.jsonl, `${VALUES.map(json).join('\n')}\n`);
  // Native DuckDB, which `data/` installs (`just tycho data-deps`).
  const require = createRequire(join(import.meta.dirname, '../data/package.json'));
  const { DuckDBInstance } = require('@duckdb/node-api') as { DuckDBInstance: { create(path: string): Promise<{ connect(): Promise<{ run(sql: string): Promise<unknown> }> }> } };
  const db = await (await DuckDBInstance.create(':memory:')).connect();
  const lit = (text: string) => `'${text.replaceAll("'", "''")}'`;
  // No dictionary: DuckDB's writer keeps `-0.0` and `0.0` as one entry of it.
  const columns = Object.entries(TYPES).map(([name, type]) => `${name}: ${lit(type)}`).join(', ');
  await db.run(`COPY (SELECT * FROM read_json(${lit(FILE.jsonl)}, format = 'newline_delimited', columns = {${columns}}, maximum_object_size = 33554432)) TO ${lit(FILE.parquet)} (FORMAT parquet, DICTIONARY_SIZE_LIMIT 0)`);
  await db.run(
    `COPY (SELECT i AS id, ['t' || i, 'u'] AS tags, [{'text': repeat('w', 10500)}] AS notes, list_transform(range(768), lambda k: ((hash(i, k) % 2000003) / 1000001.0 - 1)::DOUBLE) AS embedding FROM range(4096) r(i)) TO ${lit(REMOTE)} (FORMAT parquet, ROW_GROUP_SIZE 2048)`,
  );
}

// ------------------------------------------------------------ what a tree should be

/** A level as it's read from the page and as it's worked out here. */
interface Level {
  /** A list of numbers: its running text, and "least … greatest …". */
  numbers?: string;
  ends?: string;
  lines?: Line[];
  /** The press for the rest of it. */
  more?: string;
}
interface Line {
  key: string;
  /** A leaf's text as drawn, or a nested value's count. */
  value: string;
  /** A nested value: whether its twist is open, and what's in it. */
  open?: boolean;
  level?: Level;
  more?: string;
}

const count = (n: number) => n.toLocaleString('en-US');
const allNumbers = (value: Value[]) => value.length > 0 && value.every((item) => item === null || item instanceof Num) && value.some((item) => item !== null);
const plural = (n: number, unit: string) => `${count(n)} ${unit}${n === 1 ? '' : 's'}`;
function countOf(value: Value[] | { [key: string]: Value }): string {
  if (Array.isArray(value)) return value.length === 0 ? 'no items' : plural(value.length, allNumbers(value) ? 'number' : 'item');
  const n = Object.keys(value).length;
  return n === 0 ? 'no fields' : plural(n, 'field');
}
/** `value`'s own level, everything inside it open or closed (`open`, by the
 *  keys to it). */
function levelOf(value: Value[] | { [key: string]: Value }, open: (path: string[]) => boolean, path: string[] = []): Level {
  if (Array.isArray(value) && allNumbers(value)) {
    const texts = value.map((item) => (item as Num).text);
    const ordered = [...texts].sort((a, b) => Number(a) - Number(b));
    return {
      numbers: `${texts.slice(0, 8).join(', ')}${texts.length > 8 ? ', …' : ''}`,
      ends: `least ${ordered[0]} greatest ${ordered.at(-1)}`,
      ...(texts.length > 8 ? { more: `Show all ${count(texts.length)}` } : {}),
    };
  }
  const entries: [string, Value][] = Array.isArray(value) ? value.map((item, at) => [String(at), item]) : Object.entries(value);
  return {
    lines: entries.slice(0, 100).map(([key, item]) => {
      if (item === null) return { key, value: 'NULL' };
      if (item instanceof Num) return { key, value: item.text };
      if (typeof item === 'string') {
        if (item.length <= 300) return { key, value: `"${item}"` };
        return { key, value: `"${item.slice(0, 300)}`, more: item.length > CUT ? `Show the first ${count(CUT)} characters` : `Show all ${count(item.length)} characters` };
      }
      if ((Array.isArray(item) ? item : Object.keys(item)).length === 0) return { key, value: countOf(item) };
      const at = [...path, key];
      const shown = open(at);
      return { key, value: countOf(item), open: shown, ...(shown ? { level: levelOf(item, open, at) } : {}) };
    }),
    ...(entries.length > 100 ? { more: entries.length <= 1_000 ? `Show all ${count(entries.length)}` : `Show ${count(Math.min(1_000, entries.length - 100))} more of ${count(entries.length)}` } : {}),
  };
}
/** Whether a value has a tree: a list or an object. */
const hasTree = (value: Value): value is Value[] | { [key: string]: Value } => Array.isArray(value) || isObject(value);

// ------------------------------------------------------------ the page

type Check = (what: string, ok: boolean, detail?: string) => void;
interface DrawnCell {
  row: number;
  column: number;
  exact: string | null;
}
interface TableProbe {
  rows: number;
  first: number;
  end: number;
  pending: number;
  selection: { head?: [number, number] } | null;
  scrollX?: number;
}
type CheckGlobal = {
  __tychoWorkbench?: { state: string; name: string | null; ingest: string | null; notice: string | null; status: string | null; recovery: string };
  __tychoView?: { columns: { name: string; type: string }[]; filters?: { column: string }[]; sort?: { column: string } | null } | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean; error?: string | null }[]; tasks: unknown[] };
  __tychoTable?: TableProbe;
  __tychoTableLayout?: { left: number; top: number; rowHeight: number; pinned?: number; columns: { name: string; x: number; width: number; hidden: boolean }[] };
  __tychoCells?: DrawnCell[];
  __tychoBuilt?: { views: { index: string | null; finished: string | null; waiting: string[]; copy: string | null; building: string | null; groups: string | null }[] };
  __tychoBridge?: { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array> };
  __tychoCommand?: (text: string) => void;
  __tychoEndGrants?: () => void;
  __tychoUngranted?: string[];
  /** While set, a trees' read is answered once `release` is called. */
  __checkHold?: { on: boolean; waiting: (() => void)[] };
  /** The trees' reads sent. */
  __checkTrees?: number;
  /** While set, a trees' read is refused. */
  __checkRefuse?: boolean;
  /** Each change of what the trees' live region says. */
  __checkHeard?: string[];
  __checkCopied?: string[];
};

/** Before the page's scripts: the trees' reads held or refused on ask, the
 *  clipboard's writes kept, and what the trees' live region said. */
function instrument() {
  const g = globalThis as CheckGlobal;
  g.__checkHeard = [];
  g.__checkCopied = [];
  g.__checkHold = { on: false, waiting: [] };
  let bridge: CheckGlobal['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<CheckGlobal['__tychoBridge']>) {
      const { query } = given;
      given.query = async (...args) => {
        // The trees' read: every value's length beside it (`nested/tree.rs`).
        const trees = /CAST\(length\(\w*j0\) AS BIGINT\)/.test(args[0]);
        if (trees) g.__checkTrees = (g.__checkTrees ?? 0) + 1;
        if (trees && g.__checkRefuse) throw new Error('test: refused');
        const answer = await query.apply(given, args);
        if (trees && g.__checkHold!.on) await new Promise<void>((resolve) => g.__checkHold!.waiting.push(resolve));
        return answer;
      };
      bridge = given;
    },
  });
  const clipboard = navigator.clipboard;
  const keep = (text: string) => void g.__checkCopied!.push(text);
  if (clipboard) {
    clipboard.writeText = async (text: string) => keep(text);
    clipboard.write = async (items: ClipboardItem[]) => {
      for (const item of items) if (item.types.includes('text/plain')) keep(await (await item.getType('text/plain')).text());
    };
  }
  let last = '';
  new MutationObserver(() => {
    const now = document.querySelector('[data-nested-said]')?.textContent?.trim() ?? '';
    if (now && now !== last) g.__checkHeard!.push(now);
    last = now;
  }).observe(document, { subtree: true, childList: true, characterData: true });
}

const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const table = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
const rowsOf = async (page: Page) => (await table(page))?.rows ?? -1;
const copied = (page: Page) => page.evaluate(() => [...(globalThis as CheckGlobal).__checkCopied!]);
const heard = (page: Page) => page.evaluate(() => [...(globalThis as CheckGlobal).__checkHeard!]);
const treesSent = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__checkTrees ?? 0);
const noticeText = (page: Page) => page.evaluate(() => (document.querySelector('[data-notice] [data-notice-text]') ?? document.querySelector('[data-notice]'))?.textContent ?? '');
/** Every live region's words now. */
const spoken = (page: Page) => page.evaluate(() => [...document.querySelectorAll('[aria-live], [role=status], [role=alert]')].map((region) => region.textContent ?? '').join(' | '));

/** Polls `read` until `ok` holds, or `timeout`; the last value either way. */
async function until<T>(page: Page, read: (page: Page) => Promise<T>, ok: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await read(page);
    if (ok(value) || Date.now() > end) return value;
    // wait: poll
    await page.waitForTimeout(50);
  }
}
const frames = (page: Page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

/** Waits until no task runs, nothing is counted or read, and the table has
 *  its viewport. */
async function idle(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const w = g.__tychoWorkbench;
      const t = g.__tychoTable;
      const failed = g.__tychoViews?.views.find((v) => v.current)?.error;
      return (
        !!w &&
        w.recovery === 'running' &&
        w.ingest !== 'loading' &&
        g.__tychoViews!.tasks.length === 0 &&
        !/Counting|Filtering|Reading/.test(document.querySelector('[data-count]')?.textContent ?? '') &&
        !/Filtering|Sorting|Reading/.test(w.status ?? '') &&
        (!!failed || (!!t && t.pending === 0))
      );
    },
    null,
    { timeout: TIMEOUT, polling: 50 },
  );
  await frames(page);
}

const tab = (page: Page, name: 'Log' | 'Row') => page.locator('#log [role=tab]', { hasText: name }).click();

/** What the page answers to `line`, sent as typed in the bar
 *  (`answers.ts`), once it's at rest. */
async function command(page: Page, line: string): Promise<string> {
  const answer = await answerTo(page, line, TIMEOUT);
  await idle(page);
  return answer;
}

/** `file` dropped on the page, and read whole. */
async function open(page: Page, file: string): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const shown = await page.evaluate(() => performance.getEntriesByName('tycho:file-shown').length);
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
    const at = document.querySelector('canvas') ?? document.body;
    for (const type of ['dragenter', 'dragover', 'drop']) at.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 200, clientY: 300 }));
    (input as HTMLInputElement).remove();
  }, input);
  await opened(page, file.split('/').at(-1)!, shown);
}
async function opened(page: Page, name: string, shown = 0): Promise<void> {
  await page.waitForFunction(
    ([shown, name]) => {
      const w = (globalThis as CheckGlobal).__tychoWorkbench;
      return performance.getEntriesByName('tycho:file-shown').length > (shown as number) && w?.state === 'open' && w.name === name && w.ingest !== 'loading';
    },
    [shown, name] as const,
    { timeout: TIMEOUT, polling: 50 },
  );
  await idle(page);
}

/** Where row `row`'s cell of its first column in sight is on the page. */
const firstCell = (page: Page, row: number) =>
  page.evaluate((row) => {
    const g = globalThis as CheckGlobal;
    const layout = g.__tychoTableLayout!;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    const scroll = g.__tychoTable?.scrollX ?? 0;
    const xOf = (c: { x: number }, at: number) => canvas.left + layout.left + c.x - (at < (layout.pinned ?? 0) ? 0 : scroll);
    const at = layout.columns.findIndex((c, at) => !c.hidden && c.width > 0 && xOf(c, at) >= canvas.left + layout.left);
    const column = layout.columns[at]!;
    return { x: xOf(column, at) + Math.min(30, column.width / 2), y: canvas.top + layout.top + layout.rowHeight * (row - g.__tychoTable!.first + 0.5) };
  }, row);
/** A press at `at`, once that point is the canvas and the pointer has
 *  rested two frames there (`.claude/rules/perf-harness.md`). */
async function pressAt(page: Page, at: { x: number; y: number }, button: 'left' | 'right' = 'left'): Promise<void> {
  await page.waitForFunction(([x, y]) => document.elementFromPoint(x!, y!)?.tagName === 'CANVAS', [at.x, at.y], { timeout: STEP });
  await page.mouse.move(at.x, at.y);
  await frames(page);
  const since = Date.now() - (pressed.get(page) ?? 0);
  // wait: fixed, what's left of the double press's 400 ms, so this press is a first
  if (since < 420) await page.waitForTimeout(420 - since);
  await page.mouse.click(at.x, at.y, { button });
  pressed.set(page, Date.now());
}
/** When each page's canvas was last pressed. */
const pressed = new WeakMap<Page, number>();
/** Row `row`'s cell of `name` made the active one, by a press on the row
 *  and the arrow keys: where it's drawn once it holds still. */
async function activate(page: Page, name: string, row: number): Promise<{ x: number; y: number }> {
  await pressAt(page, await firstCell(page, row));
  const names = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTableLayout!.columns.map((c) => c.name));
  const head = (await until(page, table, (t) => t?.selection?.head?.[0] === row))?.selection?.head;
  if (!head) throw new Error(`no active cell after a press at row ${row + 1}`);
  const delta = names.indexOf(name) - head[1];
  for (let k = 0; k < Math.abs(delta); k++) await page.keyboard.press(delta > 0 ? 'ArrowRight' : 'ArrowLeft');
  const at = () =>
    page.evaluate((row) => {
      const g = globalThis as CheckGlobal;
      const head = g.__tychoTable?.selection?.head;
      const layout = g.__tychoTableLayout!;
      const column = head ? layout.columns[head[1]] : undefined;
      if (!head || head[0] !== row || !column) return null;
      const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
      const scroll = head[1] < (layout.pinned ?? 0) ? 0 : (g.__tychoTable?.scrollX ?? 0);
      const x = canvas.left + layout.left + column.x - scroll + Math.min(30, column.width / 2);
      return { name: column.name, x, y: canvas.top + layout.top + layout.rowHeight * (row - g.__tychoTable!.first + 0.5), inside: x > canvas.left && x < canvas.right };
    }, row);
  let last = await until(page, at, (at) => at?.name === name && at.inside);
  for (let tries = 0; tries < 20; tries++) {
    await frames(page);
    const next = await at();
    if (next && last && next.x === last.x) break;
    last = next;
  }
  if (last?.name !== name) throw new Error(`the active cell isn't ${name}'s at row ${row + 1}: ${JSON.stringify(last)}`);
  return last;
}
/** The header of `name`, brought into sight by its cell. */
async function headerOf(page: Page, name: string): Promise<{ x: number; y: number }> {
  const cell = await activate(page, name, 0);
  return page.evaluate(
    ([name, x]) => {
      const { top, rowHeight } = (globalThis as CheckGlobal).__tychoTableLayout!;
      void name;
      return { x: (x as number) + 10, y: document.querySelector('#table-slot canvas')!.getBoundingClientRect().top + top - rowHeight / 2 };
    },
    [name, cell.x] as const,
  );
}
/** Row `row`'s cells drawn now, by their columns' names. */
const cellsOf = (page: Page, row: number): Promise<Record<string, string | null>> =>
  page.evaluate((row) => {
    const g = globalThis as CheckGlobal;
    const out: Record<string, string | null> = {};
    for (const cell of g.__tychoCells ?? []) {
      const column = g.__tychoTableLayout!.columns[cell.column];
      if (cell.row === row && column) out[column.name] = cell.exact;
    }
    return out;
  }, row);

async function menuItems(page: Page): Promise<string[]> {
  await page.waitForSelector('[data-menu]', { timeout: STEP });
  return (await page.locator('[data-menu]').last().getByRole('menuitem').allTextContents()).map((item) => item.trim());
}
async function runItem(page: Page, label: RegExp): Promise<void> {
  const item = page.locator('[data-menu]').last().getByRole('menuitem').filter({ hasText: label }).first();
  await item.click();
  // The menu's own end: an editor it opens is a `data-menu` too.
  await item.waitFor({ state: 'detached', timeout: STEP });
}
async function closeMenu(page: Page): Promise<void> {
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP });
}
async function showView(page: Page, name: string): Promise<void> {
  const target = (await views(page)).find((v) => v.name === name);
  if (!target) throw new Error(`no view "${name}" in ${(await views(page)).map((v) => v.name).join(', ')}`);
  await panel(page, 'columns', true);
  await page.click(`section[aria-label=Views] li[data-view="${target.id}"] [data-view-name]`);
  await until(page, views, (v) => v.some((view) => view.current && view.name === name));
  await idle(page);
}
/** Runs `line`, which opens a view of its own: that view in front. */
async function opensView(page: Page, line: string): Promise<void> {
  const before = (await views(page)).length;
  await command(page, line);
  const now = await until(page, views, (v) => v.length > before && !!v.at(-1)!.current, TIMEOUT);
  if (now.length <= before) throw new Error(`"${line}" opened no view: ${await spoken(page)}`);
  await idle(page);
}

let nextId = 1 << 22;
/** One value read by hand through `?bench`'s bridge, as its text. */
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
const schemasHeld = (page: Page, count: number) =>
  until(
    page,
    async (page) => (await hand(page, "SELECT string_agg(DISTINCT schema_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_csv'")).split(',').filter(Boolean),
    (schemas) => schemas.length === count,
  );

/** Nothing left held: every table of `tycho_view` one a view names, and one
 *  schema of chunk tables, the open file's (none for a Parquet file). */
async function nothingHeld(page: Page, check: Check): Promise<void> {
  await idle(page);
  const count = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench!.ingest !== null)) ? 1 : 0;
  const schemas = await schemasHeld(page, count);
  const tables = (await hand(page, "SELECT string_agg(table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_view'")).split(',').filter(Boolean);
  const named = await page.evaluate(() =>
    (globalThis as CheckGlobal).__tychoBuilt!.views.flatMap((built) => [built.copy, built.index, built.finished, built.building, built.groups, ...built.waiting]).filter((name): name is string => !!name),
  );
  const left = tables.filter((table) => !named.some((name) => name.split('.').at(-1) === table));
  check('nothing left held: each table one a view names', schemas.length === count && left.length === 0, `${left.join(', ') || `${tables.length} held, each named`}; chunk schemas ${schemas.length}`);
}

// ------------------------------------------------------------ the Row tab

/** Column `name`'s field. */
const fieldOf = (page: Page, name: string): Locator => page.locator(`#row-view [data-field]:is([aria-label="${name}"], [aria-label="${name}, hidden in the table"])`);

/** A field as the page draws it. */
interface Drawn {
  reading: boolean;
  /** A tree: its own count, whether it's open, and its level. */
  counted: string | null;
  open: boolean | null;
  level: Level | null;
  /** No tree: its text, the lines under it, and the row's press. */
  text: string | null;
  said: { text: string; error: boolean }[];
  press: string | null;
}
/** Column `name`'s field read from its elements, by their structure. */
const drawnOf = (page: Page, name: string): Promise<Drawn> =>
  fieldOf(page, name).evaluate((field) => {
    const words = (el: Element | null | undefined) => (el?.textContent ?? '').trim();
    const level = (at: Element): Level | null => {
      const kids = [...at.children];
      const more = kids.find((kid) => kid.matches('[data-nested-more]'));
      const numbers = kids.find((kid) => kid.querySelector(':scope > [data-nested-numbers]'));
      if (numbers) {
        const rest = numbers.querySelector(':scope > [data-nested-more]');
        return { numbers: words(numbers.querySelector('[data-nested-numbers]')), ends: [...(numbers.querySelector('[data-nested-ends]')?.children ?? [])].map(words).join(' '), ...(rest ? { more: words(rest) } : {}) };
      }
      const list = kids.find((kid) => kid.matches('ul'));
      if (!list) return null;
      return {
        lines: [...list.children].map((li) => {
          const twist = li.querySelector(':scope > [data-twist]');
          if (twist) {
            const open = twist.getAttribute('aria-expanded') === 'true';
            return { key: words(twist.children[1]), value: words(twist.children[2]), open, ...(open ? { level: level(li)! } : {}) };
          }
          const line = li.firstElementChild!;
          const rest = li.querySelector(':scope > [data-nested-more]');
          return { key: words(line.children[1]), value: words(line.children[2]), ...(rest ? { more: words(rest) } : {}) };
        }),
        ...(more ? { more: words(more) } : {}),
      };
    };
    const own = field.querySelector('[data-twist=own]');
    const tree = level(field);
    const body = field.children[1];
    const said = [...field.querySelectorAll('[data-nested-line]')].map((line) => ({ text: words(line), error: line.classList.contains('text-error') }));
    const reading = !!field.querySelector('[data-nested-reading]');
    const isTree = !!own || !!tree;
    return {
      reading,
      counted: own ? words(own) : isTree ? '' : null,
      open: own ? own.getAttribute('aria-expanded') === 'true' : null,
      level: tree,
      text: isTree || reading ? null : (body?.textContent ?? ''),
      said,
      press: field.querySelector('[data-nested-press]')?.textContent ?? null,
    };
  });

/** Row `row` drawn in the tab, its trees in. */
async function settled(page: Page, row: number): Promise<void> {
  await page.waitForFunction(
    (row) => {
      const fields = document.querySelector('#row-view');
      // Faded: the row before, still drawn.
      return document.querySelector('[data-row-head]')?.textContent === `Row ${(row + 1).toLocaleString('en-US')}` && !!fields?.querySelector('[data-field]') && !fields.classList.contains('opacity-60') && !fields.querySelector('[data-nested-reading]');
    },
    row,
    { timeout: TIMEOUT, polling: 50 },
  );
}
/** Row `row` shown in the tab, by a press in the table. */
async function showRow(page: Page, row: number): Promise<void> {
  await pressAt(page, await firstCell(page, row));
  await settled(page, row);
}
/** Row `row` shown with its trees in time: one read later than its row's 100
 *  ms lands closed, so the row is left and come back to until none did. */
async function showInTime(page: Page, row: number): Promise<void> {
  for (let tries = 0; tries < 20; tries++) {
    await showRow(page, row);
    if ((await page.locator('#row-view [data-twist=own][aria-expanded=false]').count()) === 0) return;
    await showRow(page, row === 0 ? 1 : 0);
  }
  throw new Error(`row ${row + 1}'s trees landed late twenty times`);
}
/** Every twist of column `name` opened, one at a time, its own first. */
async function openAll(page: Page, name: string): Promise<void> {
  const closed = fieldOf(page, name).locator('[data-twist][aria-expanded=false]');
  for (let left = 200; left > 0 && (await closed.count()) > 0; left--) {
    const before = await closed.count();
    const words = await closed.first().textContent();
    await closed.first().evaluate((twist) => (twist as HTMLElement).click());
    // Its level is asked of the app: another twist, or none, is first then.
    await until(page, async () => ({ left: await closed.count(), words: await closed.first().textContent({ timeout: 200 }).catch(() => null) }), (now) => now.left !== before || now.words !== words);
  }
}
/** "Copy this value" pressed in column `name`'s field: what was written,
 *  or null where nothing was, and what its button said. */
async function copyValue(page: Page, name: string): Promise<{ text: string | null; done: string | null }> {
  const before = (await copied(page)).length;
  const button = fieldOf(page, name).getByRole('button', { name: 'Copy this value' });
  // What it says of the copy before is gone first.
  await until(page, () => button.getAttribute('data-done'), (done) => done === null);
  await button.click();
  const done = await until(page, () => button.getAttribute('data-done'), (done) => done !== null);
  const now = await copied(page);
  return { text: now.length > before ? now.at(-1)! : null, done };
}
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const short = (value: unknown) => (JSON.stringify(value) ?? 'nothing').slice(0, 260);

/** What a cell with no tree shows. */
const plainText = (value: Value) => (value === null ? 'NULL' : value instanceof Num ? value.text : String(value));

// ------------------------------------------------------------ the scenarios

async function tree(page: Page, check: Check, kind: Kind, browser: string): Promise<void> {
  await open(page, FILE[kind]);
  await panel(page, 'log', true);
  await tab(page, 'Row');
  await showInTime(page, 0);
  const wrong: string[] = [];
  for (const name of NESTED) {
    const value = VALUES[0]![name]!;
    if (!hasTree(value)) continue;
    const drawn = await drawnOf(page, name);
    if (drawn.open !== true || drawn.counted !== countOf(value) || !same(drawn.level, levelOf(value, () => false))) wrong.push(`${name}: ${short(drawn)}`);
  }
  check("a row's trees as they open: an object's first level, a short list, numbers as running text over their least and greatest, all else closed", wrong.length === 0, wrong.join('; ') || 'row 1, 9 trees');
  // Everything opened, against the file's values.
  const misses: string[] = [];
  let trees = 0;
  for (const row of [0, 1, LONG_ROW, 3]) {
    if (row !== 1) await showRow(page, row);
    else {
      await showInTime(page, 1);
      const deep = await drawnOf(page, 'deep');
      const want = levelOf(VALUES[1]!.deep as { [key: string]: Value }, () => true);
      check('a twist left open is open on the next row, in that row\'s own values', same(deep.level, want), short(deep.level));
    }
    for (const name of NESTED) {
      const value = VALUES[row]![name]!;
      if (hasTree(value)) await openAll(page, name);
      const drawn = await drawnOf(page, name);
      if (!hasTree(value)) {
        if (drawn.level || drawn.text !== plainText(value) || drawn.said.length > 0) misses.push(`row ${row + 1} ${name}: ${short(drawn)}`);
        continue;
      }
      trees++;
      const empty = (Array.isArray(value) ? value : Object.keys(value)).length === 0;
      const right = empty ? drawn.text === countOf(value) && !drawn.level : drawn.counted === countOf(value) && same(drawn.level, levelOf(value, () => true));
      if (!right) misses.push(`row ${row + 1} ${name}: ${short(drawn)}, expected ${short(empty ? countOf(value) : levelOf(value, () => true))}`);
    }
  }
  check("every twist opened, each tree is the file's value: four deep, a list of objects, 768 numbers, an empty list beside a NULL, plain values with no tree", misses.length === 0, misses.slice(0, 3).join('; ') || `${trees} trees in 4 rows`);
  // The text past the page's cut.
  await showRow(page, LONG_ROW);
  await openAll(page, 'notes');
  const notes = fieldOf(page, 'notes');
  await notes.locator('[data-nested-more]').click();
  const long = await until(page, () => notes.locator('[data-nested-value]').first().textContent(), (text) => (text?.length ?? 0) > 301);
  const under = ((await notes.textContent()) ?? '').endsWith('The first 10,000 of 11,000 characters.');
  check('a text past the cut: its first 300 characters, then its first 10,000, said', long === `"${'z'.repeat(CUT)}` && under, `${long?.length} characters`);
  // Copies.
  const copies: string[] = [];
  for (const row of [LONG_ROW, 3]) {
    await showRow(page, row);
    for (const name of NESTED) {
      const value = VALUES[row]![name]!;
      if (value === null) continue;
      const { text, done } = await copyValue(page, name);
      if (text !== json(value) || done !== 'copied') copies.push(`row ${row + 1} ${name}: ${done} ${short(text)}`);
    }
  }
  await showInTime(page, 0);
  const numbers = await copyValue(page, 'embedding');
  if (numbers.text !== json(EMBEDDING)) copies.push(`row 1 embedding: ${short(numbers)}`);
  check("each value's copy is the whole value as JSON, its numbers in the file's digits", copies.length === 0, copies.slice(0, 3).join('; ') || 'rows 1, 3, and 4');
  // Every number.
  await fieldOf(page, 'embedding').locator('[data-nested-more]').click();
  const all = await until(page, () => drawnOf(page, 'embedding'), (drawn) => !drawn.level?.more);
  check('"Show all 768": every number, in order', all.level?.numbers === EMBEDDING.map((n) => n.text).join(', ') && !all.level?.more, `${all.level?.numbers?.split(', ').length} numbers`);
  // And back: "Show less" in its place, then "Collapse all" on a tree with
  // levels open inside, each with the focus still in its field and the
  // field's top in view.
  const inField = (name: string) =>
    page.evaluate((name) => {
      const at = document.activeElement?.closest('[data-field]');
      return at?.getAttribute('aria-label') === name && at.getBoundingClientRect().top >= document.querySelector('#row-view')!.getBoundingClientRect().top;
    }, name);
  const embeddingLabel = await fieldOf(page, 'embedding').getAttribute('aria-label');
  await fieldOf(page, 'embedding').locator('[data-show-less]').click();
  const less = await until(page, () => drawnOf(page, 'embedding'), (drawn) => !!drawn.level?.more);
  check('"Show less" gives back the first numbers and "Show all 768"', less.level?.more === 'Show all 768' && (await inField(embeddingLabel!)) && (await fieldOf(page, 'embedding').locator('[data-show-less]').count()) === 0, `${less.level?.numbers?.split(', ').length} numbers, "${less.level?.more}"`);
  const inside = fieldOf(page, 'deep');
  await openAll(page, 'deep');
  await inside.locator('[data-collapse-all]').click();
  const closed = await until(page, () => inside.locator('[data-twist][aria-expanded=true]').count(), (n) => n === 1);
  check('"Collapse all" closes every level but the first, and goes', closed === 1 && (await inside.locator('[data-collapse-all]').count()) === 0 && (await inField((await inside.getAttribute('aria-label'))!)), `${closed} open`);
  // Past the tree's limit.
  await showRow(page, HUGE_ROW);
  const huge = await drawnOf(page, 'huge');
  const line = `${count(json(HUGE).length)} characters: too long to open as a tree. Copy this value copies the first 10,000.`;
  check('a value past 4,000,000 characters has no tree, said, with no press', huge.level === null && huge.press === null && same(huge.said, [{ text: line, error: false }]), short(huge.said));
  const cut = await copyValue(page, 'huge');
  check('its copy writes the first 10,000 characters of what its cell shows', cut.text?.length === CUT && (huge.text ?? '').startsWith(cut.text), `${cut.text?.length} characters, ${short(cut.text?.slice(0, 20))}`);

  // By keyboard. WebKit steps to a button with Option held, as Safari does.
  await showRow(page, 1);
  const next = browser === 'webkit' ? 'Alt+Tab' : 'Tab';
  const focus = () =>
    page.evaluate(() => {
      const at = document.activeElement;
      const field = at?.closest('[data-field]')?.getAttribute('aria-label') ?? null;
      const what = at?.matches('[data-twist=own]') ? 'own' : at?.matches('[data-twist]') ? at.children[1]!.textContent : at?.matches('[data-nested-numbers]') ? 'numbers' : at?.matches('[data-field]') ? 'field' : (at?.getAttribute('aria-label') ?? at?.textContent ?? at?.tagName ?? '');
      return { field, what, open: at?.getAttribute('aria-expanded') ?? null };
    });
  let keys = 0;
  const step = async (key: string, want: { what: string; open?: string }) => {
    await page.keyboard.press(key);
    const now = await until(page, focus, (now) => now.what === want.what && (want.open === undefined || now.open === want.open), 3_000);
    if (now.what !== want.what || (want.open !== undefined && now.open !== want.open)) throw new Error(`by keyboard, ${key} after ${keys} keys: ${JSON.stringify(now)}, expected ${JSON.stringify(want)}`);
    keys++;
  };
  // `deep` closed inside, its own level open.
  const deep = fieldOf(page, 'deep');
  if ((await deep.locator('[data-twist=own]').getAttribute('aria-expanded')) === 'false') await deep.locator('[data-twist=own]').click();
  const customer = deep.locator('[data-twist]:not([data-twist=own])').first();
  if ((await customer.getAttribute('aria-expanded')) === 'true') await customer.click();
  await until(page, () => customer.getAttribute('aria-expanded'), (open) => open === 'false');
  // From another field: WebKit focuses the field a button is clicked in, and
  // its next Tab goes on from the button, so a focus given there is no move.
  await fieldOf(page, 'id').focus();
  await deep.focus();
  await step(next, { what: 'own', open: 'true' });
  await step(next, { what: 'Copy this value' });
  await step(next, { what: "deep's menu" });
  await step(next, { what: 'customer', open: 'false' });
  await step('Enter', { what: 'customer', open: 'true' });
  await step(next, { what: 'plan' });
  await step(browser === 'webkit' ? 'Alt+Shift+Tab' : 'Shift+Tab', { what: 'customer', open: 'true' });
  await step('Space', { what: 'customer', open: 'false' });
  // Its own level closed and opened: the button that takes its place has it.
  await deep.locator('[data-twist=own]').focus();
  await step('Enter', { what: 'own', open: 'false' });
  await step('Enter', { what: 'own', open: 'true' });
  await showInTime(page, 0);
  await fieldOf(page, 'embedding').locator('[data-nested-more]').focus();
  await step('Enter', { what: 'numbers' });
  check('by keyboard: Tab through a tree, Enter and Space on a twist, focus kept where a button goes away', true, `${keys} keys`);
  await nothingHeld(page, check);
}

/** The trees' reads held (their answers, in DuckDB they are done), then let
 *  go. */
const hold = (page: Page) => page.evaluate(() => void ((globalThis as CheckGlobal).__checkHold!.on = true));
const release = (page: Page) =>
  page.evaluate(() => {
    const held = (globalThis as CheckGlobal).__checkHold!;
    held.on = false;
    for (const go of held.waiting.splice(0)) go();
  });
const refuse = (page: Page, on: boolean) => page.evaluate((on) => void ((globalThis as CheckGlobal).__checkRefuse = on), on);

async function late(page: Page, check: Check, kind: Kind): Promise<void> {
  await open(page, FILE[kind]);
  await panel(page, 'log', true);
  await tab(page, 'Row');
  await showRow(page, 0);
  await openAll(page, 'deep');
  const said = (await heard(page)).length;
  await hold(page);
  // The row before is drawn, faded, for the 100 ms the next one's trees have:
  // its copy is pressed in the frame that fades it.
  const beforeFaded = (await copied(page)).length;
  const faded = await page.evaluate(
    () =>
      new Promise<string>((resolve) => {
        const list = document.querySelector('#row-view')!;
        const button = list.querySelector<HTMLElement>('[data-field][aria-label=deep] button[aria-label="Copy this value"]')!;
        const look = () => {
          if (!list.classList.contains('opacity-60')) return;
          seen.disconnect();
          button.click();
          new MutationObserver(() => button.dataset.done && resolve(button.dataset.done)).observe(button, { attributes: true });
        };
        const seen = new MutationObserver(look);
        seen.observe(list, { attributes: true });
        // wait: deadline
        setTimeout(() => resolve('never faded, or its button said nothing'), 5_000);
        document.querySelector<HTMLElement>('#log [data-row-step=next]')!.click();
      }),
  );
  check("the row before, faded while the next one reads, copies none of its nested values, said on the button", faded === 'failed' && (await copied(page)).length === beforeFaded, faded);
  await page.waitForSelector('#row-view [data-nested-reading]', { timeout: STEP });
  // The next row pressed while this one reads.
  await page.click('#log [data-row-step=next]');
  await page.waitForFunction(() => document.querySelector('[data-row-head]')?.textContent === 'Row 3' && document.querySelectorAll('#row-view [data-nested-reading]').length > 0 && !document.querySelector('#row-view')!.classList.contains('opacity-60'), null, { timeout: STEP });
  const reading = await Promise.all(NESTED.map((name) => drawnOf(page, name)));
  const waits = NESTED.filter((_, at) => reading[at]!.reading);
  const due = NESTED.filter((name) => hasTree(VALUES[LONG_ROW]![name]!));
  check('the next row pressed while one reads: its own fields, "Reading…" on each nested value', same(waits, due), waits.join(', '));
  // A copy waits for the read.
  const before = (await copied(page)).length;
  const button = fieldOf(page, 'notes').getByRole('button', { name: 'Copy this value' });
  await button.click();
  await frames(page);
  // wait: fixed, a copy that didn't wait would have been written by now
  await page.waitForTimeout(300);
  const early = (await copied(page)).length - before;
  const tops = () => page.evaluate(() => [...document.querySelectorAll('#row-view [data-field]')].map((field) => Math.round(field.getBoundingClientRect().top * 10) / 10));
  const was = await tops();
  await release(page);
  await settled(page, LONG_ROW);
  const now = await tops();
  check('the trees land in the lines that said "Reading…", with nothing moved', same(was, now), same(was, now) ? `${was.length} fields` : `${short(was)} → ${short(now)}`);
  const written = await until(page, copied, (all) => all.length > before);
  check('a copy pressed while the value reads waits, then writes it whole', early === 0 && written.at(-1) === json(VALUES[LONG_ROW]!.notes!), `${early} written before; ${written.at(-1)?.length} characters`);
  await openAll(page, 'deep');
  const deep = await drawnOf(page, 'deep');
  check("the trees are the last row pressed's", same(deep.level, levelOf(VALUES[LONG_ROW]!.deep as { [key: string]: Value }, () => true)), short(deep.level));
  await frames(page);
  const news = (await heard(page)).slice(said);
  check('heard once, for the row that stayed', same(news, ['Row 3’s nested values are read.']), short(news));

  // The read refused.
  await refuse(page, true);
  await page.click('#log [data-row-step=next]');
  await settled(page, 3);
  const first = await drawnOf(page, 'deep');
  const other = await drawnOf(page, 'embedding');
  check(
    'a read that fails: why and Try again once, under the first value; each other in one line; each its cell\'s text',
    /^Couldn't read this value whole: .+\.$/.test(first.said[0]?.text ?? '') && first.said[0]!.error && first.said[1]?.text === 'Copy this value copies this text.' && first.press === 'Try again' && same(other.said, [{ text: "Couldn't read this value whole.", error: true }, { text: 'Copy this value copies this text.', error: false }]) && other.press === null && !!other.text,
    `${short(first.said)}; ${short(other.said)}; presses ${first.press}, ${other.press}`,
  );
  const failedCopy = await copyValue(page, 'embedding');
  // A cut value's too, on the row before.
  await page.click('#log [data-row-step=previous]');
  await settled(page, LONG_ROW);
  const cut = await drawnOf(page, 'notes');
  const cutCopy = await copyValue(page, 'notes');
  check(
    'and its copy writes that text, a cut value\'s its first 10,000 characters, as its line says',
    failedCopy.text === other.text && failedCopy.done === 'copied' && same(cut.said, [{ text: 'The first 10,000 characters of a longer value. Copy this value copies these 10,000.', error: false }, { text: "Couldn't read this value whole.", error: true }]) && cutCopy.text?.length === CUT && cutCopy.text === cut.text?.slice(0, CUT),
    `${short(failedCopy)}; ${short(cut.said)}; ${cutCopy.text?.length} characters`,
  );
  await page.click('#log [data-row-step=next]');
  await settled(page, 3);
  await refuse(page, false);
  const pressesBefore = (await heard(page)).length;
  await fieldOf(page, 'deep').locator('[data-nested-press]').click();
  await until(page, () => page.locator('#row-view [data-nested-press]').count(), (n) => n === 0);
  await openAll(page, 'deep');
  const again = await drawnOf(page, 'deep');
  const pressed = (await heard(page)).slice(pressesBefore);
  check('Try again draws the trees, heard once', same(again.level, levelOf(VALUES[3]!.deep as { [key: string]: Value }, () => true)) && same(pressed, ['Row 4’s nested values are read.']), `${short(again.level)}; ${short(pressed)}`);

  await nothingHeld(page, check);
}

const REFUSED: Record<Kind, Record<string, string>> = {
  jsonl: { tags: "\"tags\" is kept as JSON: there's no order to sort it by.", deep: "\"deep\" is kept as JSON: there's no order to sort it by." },
  parquet: { tags: "\"tags\" holds lists: there's no order to sort them by.", deep: "\"deep\" holds objects: there's no order to sort them by." },
};

async function features(page: Page, check: Check, kind: Kind): Promise<void> {
  await open(page, FILE[kind]);
  await panel(page, 'log', true);
  await tab(page, 'Log');
  // A sort refused, as typed and as JSON.
  const sorts: string[] = [];
  for (const [name, why] of Object.entries(REFUSED[kind]))
    for (const line of [`sort ${name}`, `{"sort": {"column": "${name}", "direction": "desc"}}`]) {
      await command(page, line);
      const words = await until(page, spoken, (words) => words.includes(why));
      if (!words.includes(why) || (await view(page))?.sort) sorts.push(`${line}: ${words.slice(0, 200)}`);
      // The next refusal is another's words.
      await command(page, 'nulls kind');
    }
  check('a sort on a nested column refused, typed and as JSON, the view left unsorted', sorts.length === 0, sorts.join('; ') || Object.values(REFUSED[kind]).join(' '));
  // A header's menu and the editors.
  await pressAt(page, await headerOf(page, 'tags'), 'right');
  const header = await menuItems(page);
  check("a nested column's menu offers no sort, and its filter, grouping, duplicates, and profile", !header.some((item) => /sort/i.test(item)) && ['Filter this column', 'Group by this column', 'Find duplicates', 'Show its profile'].every((label) => header.some((item) => item.startsWith(label))), header.join(', '));
  await runItem(page, /^Filter this column/);
  const matched = page.locator('[data-matched-as]');
  await matched.waitFor({ timeout: STEP });
  const editor = await matched.evaluate((at) => (at.closest('[role=dialog], [data-menu], [role=group]') as HTMLElement).innerText.replace(/\s+/g, ' '));
  check("its filter's editor starts at contains, and says what it matches", /contains/.test(editor) && editor.includes(`Matched as the text its cells show, like ${kind === 'jsonl' ? '{"role":"user"}' : "{'role': user}"}.`), editor.slice(0, 200));
  await page.keyboard.press('Escape');
  await matched.waitFor({ state: 'detached', timeout: STEP });
  await page.click('#toolbar [data-tool=sort]');
  const sort = page.locator('[role=group][aria-label=Sort]');
  await sort.waitFor({ timeout: STEP });
  await sort.getByRole('combobox', { name: 'Column' }).click();
  await page.waitForSelector('[role=option]', { timeout: STEP });
  const offered = (await page.locator('[role=option]').allTextContents()).map((item) => item.replace(/^[^a-z]*/i, '').trim());
  check('the sort editor lists the columns with an order, no nested one', offered.length === 2 && offered.some((item) => /id$/.test(item)) && offered.some((item) => /kind$/.test(item)), offered.join(', '));
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await sort.waitFor({ state: 'detached', timeout: STEP });

  // What runs.
  await command(page, JSON.stringify({ filter: { column: 'deep', op: 'contains', value: kind === 'jsonl' ? '"seats":7,' : "'seats': 7," } }));
  check("a filter reads a nested cell's text", (await rowsOf(page)) === 1, `${await rowsOf(page)} rows`);
  await command(page, 'clear all');
  await pressAt(page, await firstCell(page, 0));
  await page.keyboard.press(`${MOD}+F`);
  await page.locator('#find input').focus();
  await page.keyboard.type('lookup');
  const found = await until(page, () => page.evaluate(() => document.querySelector('#find [role=status]')?.textContent ?? ''), (text) => /^[\d,]+ match(es)?$/.test(text), TIMEOUT);
  check("find reads a nested cell's text", found === `${ROWS} matches`, found);
  await page.keyboard.press('Escape');
  const withTags = VALUES.filter((row) => same(row.tags, ['x', 'y'])).length;
  for (const [label, want] of [
    [/^Keep rows with this value/, withTags],
    [/^Leave out rows with this value/, ROWS - withTags],
  ] as const) {
    await pressAt(page, await activate(page, 'tags', 0), 'right');
    await menuItems(page);
    await runItem(page, label);
    const rows = await until(page, rowsOf, (rows) => rows === want);
    await idle(page);
    check(`${label.source.slice(1)} on a nested cell`, rows === want, `${rows} rows`);
    await command(page, 'clear all');
  }
  const top = await command(page, 'top tags');
  check('top answers with its texts and their counts', (kind === 'jsonl' ? ['["x","y"]', '[]'] : ['[x, y]', '[]']).every((text) => top.includes(text)) && (top.match(/\b80\b/g) ?? []).length >= 2, top.slice(0, 200));
  const distinct = await command(page, 'distinct tags');
  check('distinct counts its texts', /\b2\b/.test(distinct), distinct.slice(0, 200));
  await opensView(page, 'duplicates tags');
  check('duplicates groups its texts', (await rowsOf(page)) === 3, `${await rowsOf(page)} groups`);
  await showView(page, 'All rows');
  await opensView(page, 'group tags across kind');
  check('a pivot keyed by it', (await rowsOf(page)) === 3, `${await rowsOf(page)} rows`);
  await nothingHeld(page, check);
}

async function groups(page: Page, check: Check, kind: Kind): Promise<void> {
  await open(page, FILE[kind]);
  await panel(page, 'log', true);
  await tab(page, 'Log');
  // Each group's "Show rows", and the key in the Row tab.
  for (const name of ['tags', 'scores']) {
    await showView(page, 'All rows');
    await opensView(page, `group ${name}`);
    const grouped = (await views(page)).at(-1)!;
    const sizes = new Map<string, number>();
    for (const row of VALUES) sizes.set(json(row[name]!), (sizes.get(json(row[name]!)) ?? 0) + 1);
    const groups = await rowsOf(page);
    const shown: string[] = [];
    let right = groups === sizes.size;
    for (let row = 0; row < groups; row++) {
      const counted = Number((await until(page, () => cellsOf(page, row), (cells) => !!cells.count)).count?.replaceAll(',', ''));
      const known = (await views(page)).length;
      await pressAt(page, await activate(page, name, row), 'right');
      const item = (await menuItems(page)).find((item) => /^Show [\d,]+ rows?/.test(item));
      if (!item) {
        right = false;
        shown.push(`${counted}: no item`);
        await closeMenu(page);
        continue;
      }
      await runItem(page, /^Show [\d,]+ rows?/);
      await until(page, views, (v) => v.length > known || !v.find((view) => view.id === grouped.id)?.current);
      const rows = await until(page, rowsOf, (rows) => rows === counted);
      await idle(page);
      right &&= rows === counted && item.includes(count(counted)) && [...sizes.values()].includes(counted);
      shown.push(`${counted} → ${rows}`);
      // Back to the groups.
      await panel(page, 'columns', true);
      await page.click(`section[aria-label=Views] li[data-view="${grouped.id}"] [data-view-name]`);
      await until(page, views, (v) => !!v.find((view) => view.id === grouped.id)?.current);
      await idle(page);
    }
    check(`grouped by ${name}: each group's "Show rows" is as many rows as it counted`, right, `${groups} groups of ${sizes.size}: ${shown.join(', ')}`);
    await tab(page, 'Row');
    await showInTime(page, 0);
    const key = await drawnOf(page, name);
    const cell = (await cellsOf(page, 0))[name] ?? 'NULL';
    const value = VALUES.map((row) => row[name]!).find((value) => json(value) === cell) ?? null;
    // A JSON column's key is JSON; a Parquet list's is held as its text.
    const right2 = kind === 'jsonl' ? (hasTree(value) && json(value) !== '[]' ? same(key.level, levelOf(value, () => false)) : key.text === (value === null ? 'NULL' : 'no items')) : key.level === null && key.text === cell && key.said.length === 0;
    check(`its key in the Row tab is ${kind === 'jsonl' ? 'a tree' : 'its text, with no tree'}`, right2, `${cell}: ${short(key)}`);
    await tab(page, 'Log');
  }
  // A key the page holds only the start of.
  await showView(page, 'All rows');
  await opensView(page, 'group notes');
  let cut = -1;
  for (let row = 0; row < (await rowsOf(page)) && cut < 0; row++) if ((await cellsOf(page, row)).count === '1') cut = row;
  await pressAt(page, await activate(page, 'notes', cut), 'right');
  const items = await menuItems(page);
  const foot = (await page.locator('[data-menu]').last().textContent()) ?? '';
  check('"Show rows" on a cut key answered in words', !items.some((item) => /^Show [\d,]+ row/.test(item)) && foot.includes("This group's key is longer than the 10,000 characters Tycho holds of it, so its rows can't be shown from here."), foot.slice(-160));
  await closeMenu(page);
  await nothingHeld(page, check);
}

const PROFILE: Record<string, { line: string; top?: string }> = {
  deep: { line: 'its one key, by the rows that hold it', top: 'customer' },
  calls: { line: '2 items in every row' },
  embedding: { line: '4 to 768 items, most have 4' },
  empty: { line: 'no items in any list' },
  tags: { line: '0 to 2 items, half have none' },
  scores: { line: '1 item in every row' },
  notes: { line: '1 item in every row' },
  huge: { line: '1 to 4,100 items, most have 1' },
  by_user: { line: '240 different keys, none in more than 1 row: it looks keyed by an id.' },
  mixed: { line: '1 item in every list' },
};

async function profile(page: Page, check: Check, kind: Kind): Promise<void> {
  await open(page, FILE[kind]);
  await panel(page, 'columns', true);
  const wrong: string[] = [];
  for (const [name, want] of Object.entries(PROFILE)) {
    await page.click(`#columns button[data-column]:is([aria-label="${name}"], [aria-label^="${name}, "])`);
    const read = () =>
      page.evaluate((name) => {
        const at = document.querySelector(`#columns [data-profile="${name}"]`);
        if (!at) return null;
        return { stage: at.getAttribute('data-stage') ?? '', text: ((at as HTMLElement).innerText ?? '').replace(/\s+/g, ' '), top: [...at.querySelectorAll('[data-top]')].map((span) => span.textContent ?? ''), line: at.querySelector('[data-top-line]')?.textContent?.trim() ?? '', reading: /reading/.test(at.querySelector('[data-line]')?.textContent ?? '') };
      }, name);
    const shown = await until(page, read, (at) => at?.stage === 'exact' && at.line !== '' && !at.reading, TIMEOUT);
    if (shown?.line !== want.line || shown.top.join() !== (want.top ?? '') || /Distinct|Sort/i.test(shown.text)) wrong.push(`${name}: ${short(shown)}`);
  }
  check("each nested column's profile: a list's lengths, an object's keys, one keyed by an id, with no distinct count and no sort", wrong.length === 0, wrong.join('; ') || `${Object.keys(PROFILE).length} columns`);
  await nothingHeld(page, check);
}

/** The view a link holds, and a link that holds `text` (`perf/kept.ts`). */
const unpack = (link: string) => inflateSync(Buffer.from(link.slice(link.indexOf('#view=') + 7).replace(/-/g, '+').replace(/_/g, '/'), 'base64')).toString('utf8');
const pack = (text: string) => `#view=a${deflateSync(Buffer.from(text, 'utf8'), { level: 9 }).toString('base64url')}`;

async function kept(page: Page, check: Check, kind: Kind): Promise<void> {
  await open(page, FILE[kind]);
  await panel(page, 'log', true);
  await tab(page, 'Log');
  await command(page, 'sort id desc');
  // Copy link's view, to be written again.
  await page.click('[data-share-open]');
  await page.click('#share [data-share=link]');
  const link = (await until(page, copied, (all) => /#view=/.test(all.at(-1) ?? ''))).at(-1) ?? '';
  await page.keyboard.press('Escape');
  // A second view, sorted, and both kept.
  await panel(page, 'columns', true);
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.locator('[data-plus-menu] [role=menuitem]').filter({ hasText: 'New view of all rows' }).click();
  await until(page, views, (v) => v.length === 2 && v[1]!.current);
  await idle(page);
  await command(page, 'sort id desc');
  await page.locator('[data-keep] [data-keep-switch]').first().click();
  const stored = () =>
    page.evaluate(() => {
      const key = Object.keys(localStorage).find((key) => key.startsWith('tycho:views:'));
      return key ? { key, text: localStorage.getItem(key)! } : null;
    });
  const entry = await until(page, stored, (entry) => (entry?.text.match(/"sort":/g) ?? []).length === 2);
  const toNested = (text: string) => text.replace(/("sort":\{[^}]*"column":)"id"/g, '$1"tags"');
  const rewritten = toNested(entry?.text ?? '');
  if (!entry || (rewritten.match(/"column":"tags"/g) ?? []).length !== 2) throw new Error(`the kept views' form isn't as expected: ${entry?.text}`);
  const why = `The view sorts by "tags", which ${REFUSED[kind].tags!.slice(7)}`;
  // Written before the next page's scripts, once the last one has stored its
  // own.
  await page.addInitScript(
    ([key, text]) => {
      if (sessionStorage.getItem('rewritten')) return;
      sessionStorage.setItem('rewritten', 'yes');
      localStorage.setItem(key!, text!);
    },
    [entry.key, rewritten],
  );
  await page.reload();
  await open(page, FILE[kind]);
  const all = await until(page, spoken, (words) => words.includes(why));
  const names = (await views(page)).map((v) => v.name).join(', ');
  check("a kept view that sorts by a nested column stays unopened, said with Forget it", /The kept view .+ isn't open\. /.test(all) && all.includes(why) && (await page.getByRole('button', { name: 'Forget it' }).count()) === 1 && names === 'All rows', `${names}; ${all.slice(0, 260)}`);
  await panel(page, 'log', true);
  await tab(page, 'Log');
  const log = (await page.locator('#log').innerText()).replace(/\s+/g, ' ');
  check('All rows opens without the sort, said', (await view(page))?.sort == null && `${log} ${all}`.includes(`All rows opened without what was kept of it. ${why}`), log.slice(0, 300));
  await page.getByRole('button', { name: 'Forget it' }).click();
  const left = await until(page, stored, (entry) => (entry?.text.match(/"column":"tags"/g) ?? []).length === 1);
  check('Forget it forgets that view alone', (left?.text.match(/"column":"tags"/g) ?? []).length === 1, `${left?.text.length} characters left`);

  // The link.
  const inside = unpack(link);
  const sorted = toNested(inside);
  if (sorted === inside) throw new Error(`the link's form isn't as expected: ${inside}`);
  const other = await page.context().newPage();
  await other.goto(`${url.href}${pack(sorted)}`);
  await other.locator('[data-link-block]').waitFor({ timeout: TIMEOUT });
  const [chooser] = await Promise.all([other.waitForEvent('filechooser', { timeout: STEP }), other.click('[data-link-block] [data-action=pick]')]);
  await chooser.setFiles(FILE[kind]);
  await opened(other, FILE[kind].split('/').at(-1)!);
  const words = await until(other, async () => `${await noticeText(other)} | ${await spoken(other)}`, (words) => words.includes(why));
  check("a link whose view sorts by one opens the file as All rows, said", words.includes(`${why} It's open as All rows.`) && (await view(other))?.sort == null && (await rowsOf(other)) === ROWS, words.slice(0, 300));
  await other.close();
  await nothingHeld(page, check);
}

// The remote file's host: ranges, cross-origin, each browser's own path, so
// what each asked is counted alone.
const asked = new Map<string, { requests: number; bytes: number }>();
const askedOf = (who: string) => asked.get(who) ?? asked.set(who, { requests: 0, bytes: 0 }).get(who)!;
const host = createServer((request, response) => {
  const who = (request.url ?? '').split('/')[1] ?? '';
  const size = statSync(REMOTE).size;
  const headers: Record<string, string | number> = {
    'Access-Control-Allow-Origin': '*',
    'Access-Control-Allow-Headers': 'Range',
    'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges, Last-Modified',
    'Last-Modified': 'Wed, 10 Dec 2026 08:00:00 GMT',
    'Accept-Ranges': 'bytes',
    'Cache-Control': 'no-store',
    'Content-Type': 'application/octet-stream',
  };
  if (request.method === 'OPTIONS') return void response.writeHead(204, headers).end();
  const wanted = /^bytes=(\d*)-(\d*)$/.exec(request.headers.range ?? '');
  const [, first = '', last = ''] = wanted ?? [];
  const start = !wanted ? 0 : first === '' ? size - Number(last) : Number(first);
  const stop = !wanted || first === '' || last === '' ? size - 1 : Math.min(Number(last), size - 1);
  response.writeHead(wanted ? 206 : 200, { ...headers, 'Content-Length': stop - start + 1, ...(wanted ? { 'Content-Range': `bytes ${start}-${stop}/${size}` } : {}) });
  const tally = askedOf(who);
  tally.requests++;
  if (request.method === 'HEAD') return void response.end();
  tally.bytes += stop - start + 1;
  createReadStream(REMOTE, { start, end: stop }).pipe(response);
});

async function remote(page: Page, check: Check, _kind: Kind, browser: string): Promise<void> {
  const name = REMOTE.split('/').at(-1)!;
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  // React has the box, so its keys are its own (`perf/remote.ts`).
  await page.waitForFunction(() => Object.keys(document.querySelector('#first [role=combobox]') ?? {}).some((key) => key.startsWith('__react')), null, { timeout: TIMEOUT });
  const box = page.locator('#first [role=combobox]');
  await box.fill(`http://127.0.0.1:${(host.address() as AddressInfo).port}/${browser}/${name}`);
  await box.press('Enter');
  await opened(page, name);
  await panel(page, 'log', true);
  await tab(page, 'Row');
  const asks = () => page.locator('#row-view [data-nested-press], [data-rows-ask-text]').count();
  await showRow(page, 0);
  const allowed = await drawnOf(page, 'tags');
  check("a remote file's row, allowed: its trees with no ask", allowed.counted === '2 items' && (await asks()) === 0, short(allowed));

  // Its grant ended, its page still on screen.
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoEndGrants!());
  await frames(page);
  const before = { ...askedOf(browser), sent: await treesSent(page) };
  await showRow(page, 1);
  await page.waitForSelector('#row-view [data-nested-press]', { timeout: STEP });
  const [tags, notes, embedding] = await Promise.all([drawnOf(page, 'tags'), drawnOf(page, 'notes'), drawnOf(page, 'embedding')]);
  const figure = tags.press?.replace(/^Read /, '') ?? '';
  const cutLine = 'The first 10,000 characters of a longer value. Copy this value copies these 10,000.';
  check(
    'its grant ended: what the read fetches and one press under the first value, a cut one its own line, no tree',
    /^about [\d.]+ MB$/.test(figure) && same(tags.said, [{ text: `Reading this row's nested values whole fetches ${figure}. Until then, Copy this value copies this text.`, error: false }]) && same(notes.said, [{ text: cutLine, error: false }]) && notes.press === null && embedding.press === null && [tags, notes, embedding].every((field) => field.level === null),
    `${short(tags.said)}; ${short(notes.said)}; ${tags.press}`,
  );
  const plain = await copyValue(page, 'tags');
  const cut = await copyValue(page, 'notes');
  check('a copy writes the text shown, a cut one its first 10,000 characters', plain.text === tags.text && plain.text === '[t1, u]' && cut.text?.length === CUT && cut.text === notes.text?.slice(0, CUT), `${short(plain)}; ${cut.text?.length} characters`);
  // wait: fixed, a read begun by the row or by its copies would have asked by now
  await page.waitForTimeout(800);
  const still = { ...askedOf(browser), sent: await treesSent(page) };
  check('no read sent, nor anything asked of the host, until the press, by a copy neither', same(before, still), `${still.sent - before.sent} reads, ${still.requests - before.requests} requests`);
  await fieldOf(page, 'tags').locator('[data-nested-press]').click();
  await until(page, () => page.locator('#row-view [data-nested-press]').count(), (n) => n === 0, TIMEOUT);
  const landed = await drawnOf(page, 'tags');
  await openAll(page, 'notes');
  const whole = await copyValue(page, 'notes');
  const fetched = askedOf(browser).bytes - before.bytes;
  const sent = (await treesSent(page)) - before.sent;
  const most = Number(/[\d.]+/.exec(figure)?.[0]) * 1.1e6;
  check('the press reads the row: its trees, its copy whole, no more fetched than it said', landed.counted === '2 items' && whole.text === `[{"text":"${'w'.repeat(10_500)}"}]` && sent === 1 && fetched <= most, `${sent} read; ${short(landed)}; ${whole.text?.length} characters; ${(fetched / 1e6).toFixed(1)} MB of ${figure}`);
  const ungranted = await page.evaluate(() => (globalThis as CheckGlobal).__tychoUngranted ?? null);
  check('no query named the file ungranted', ungranted !== null && ungranted.length === 0, ungranted === null ? 'no probe' : ungranted.slice(0, 2).join('; ').slice(0, 200) || 'none');
  await nothingHeld(page, check);
}

async function phone(page: Page, check: Check, kind: Kind, browser: string): Promise<void> {
  await open(page, FILE[kind]);
  const tap = async (at: Locator) => {
    // WebKit sends no click after a scripted tap (`perf/table.ts`).
    if (browser === 'webkit') await at.click();
    else await at.tap();
  };
  const cell = await firstCell(page, 0);
  await page.touchscreen.tap(cell.x, cell.y);
  await until(page, table, (t) => t?.selection?.head?.[0] === 0);
  await panel(page, 'log', true);
  await tap(page.locator('#log-sheet [role=tab]', { hasText: 'Row' }));
  await settled(page, 0);
  const wrong: string[] = [];
  for (const name of ['deep', 'calls', 'embedding', 'by_user']) {
    const value = VALUES[0]![name] as Value[] | { [key: string]: Value };
    const closed = fieldOf(page, name).locator('[data-twist][aria-expanded=false]');
    for (let left = 20; left > 0 && (await closed.count()) > 0; left--) {
      const before = await closed.count();
      const words = await closed.first().textContent();
      await tap(closed.first());
      await until(page, async () => ({ left: await closed.count(), words: await closed.first().textContent({ timeout: 200 }).catch(() => null) }), (now) => now.left !== before || now.words !== words);
    }
    const drawn = await drawnOf(page, name);
    if (!same(drawn.level, levelOf(value, () => true))) wrong.push(`${name}: ${short(drawn)}`);
  }
  check("at a phone the sheet's Row tab draws the same trees, opened by touch", wrong.length === 0, wrong.join('; ') || 'four columns');
  const wide = await page.evaluate(() => {
    const list = document.querySelector('#row-view')!;
    return { list: [list.scrollWidth, list.clientWidth], page: [document.documentElement.scrollWidth, innerWidth] };
  });
  check('nothing past the sheet\'s edge', wide.list[0]! <= wide.list[1]! && wide.page[0]! <= wide.page[1]!, JSON.stringify(wide));
  const copy = await copyValue(page, 'calls');
  check("a value's copy by touch", copy.text === json(VALUES[0]!.calls!), short(copy));
  await tap(page.locator('#log-sheet [data-row-step=next]'));
  await settled(page, 1);
  await openAll(page, 'deep');
  const next = await drawnOf(page, 'deep');
  for (let row = 2; row <= HUGE_ROW; row++) {
    await tap(page.locator('#log-sheet [data-row-step=next]'));
    await settled(page, row);
  }
  const huge = await drawnOf(page, 'huge');
  const fits = await page.evaluate(() => document.querySelector('#row-view')!.scrollWidth <= document.querySelector('#row-view')!.clientWidth);
  check('a value past the limit says so there, inside the sheet', huge.level === null && /too long to open as a tree/.test(huge.said[0]?.text ?? '') && fits, short(huge.said));
  check("Next row's tree", same(next.level, levelOf(VALUES[1]!.deep as { [key: string]: Value }, () => true)), short(next.level));
  await nothingHeld(page, check);
}

// ------------------------------------------------------------ the run

type Run = (page: Page, check: Check, kind: Kind, browser: string) => Promise<void>;
const BOTH: Kind[] = ['jsonl', 'parquet'];
const SCENARIOS: { name: string; run: Run; kinds: Kind[]; phone?: true; remote?: true }[] = [
  { name: 'features', run: features, kinds: BOTH },
  { name: 'groups', run: groups, kinds: BOTH },
  { name: 'tree', run: tree, kinds: BOTH },
  { name: 'late', run: late, kinds: BOTH },
  { name: 'kept', run: kept, kinds: BOTH },
  { name: 'profile', run: profile, kinds: BOTH },
  { name: 'phone', run: phone, kinds: BOTH, phone: true },
  { name: 'remote', run: remote, kinds: ['parquet'], remote: true },
];
const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };
const unknown = [...(only ?? []).filter((name) => !SCENARIOS.some((s) => s.name === name || s.kinds.some((kind) => `${s.name}.${kind}` === name))), ...browsers.filter((name) => !ENGINES[name])];
if (unknown.length) {
  console.error(`--only takes ${SCENARIOS.map((s) => s.name).join(', ')}, each with .jsonl or .parquet; --browsers chromium, firefox, webkit; got ${unknown.join(', ')}`);
  process.exit(2);
}

/** A console error's text; Firefox's "JSHandle@…" named by its constructor. */
function wordsOf(message: ConsoleMessage): string | Promise<string> {
  const text = message.text();
  if (!text.startsWith('JSHandle@')) return text;
  return Promise.all(message.args().map((arg) => arg.evaluate((value) => (value as object | null)?.constructor?.name ?? String(value))))
    .then((names) => names.join(' '))
    .catch(() => text);
}

const started = Date.now();
await writeFiles();
await new Promise<void>((resolve) => host.listen(0, '127.0.0.1', resolve));
const running: Record<string, Browser> = Object.fromEntries(await Promise.all(browsers.map(async (name) => [name, await ENGINES[name]!.launch()] as const)));
const jobs = SCENARIOS.flatMap((s) => s.kinds.filter((kind) => !only || only.includes(s.name) || only.includes(`${s.name}.${kind}`)).flatMap((kind) => browsers.map((browser) => ({ ...s, kind, browser }))));
let failures = 0;

async function runJob(job: (typeof jobs)[number]): Promise<void> {
  const began = Date.now();
  const outcomes: { what: string; ok: boolean; detail: string }[] = [];
  const errors: (string | Promise<string>)[] = [];
  const away: string[] = [];
  const context = await running[job.browser]!.newContext(job.phone ? { viewport: { width: 390, height: 844 }, hasTouch: true } : { viewport: { width: 1280, height: 720 } });
  context.on('request', (request) => {
    const at = request.url();
    if (!/^(data|blob):/.test(at) && new URL(at).origin !== url.origin && !(job.remote && new URL(at).hostname === '127.0.0.1')) away.push(at);
  });
  try {
    await context.addInitScript(instrument);
    if (job.remote) {
      // On a page of its own: the switch's cookie is the context's.
      const switching = await context.newPage();
      await turnSwitchOn(switching, url.origin);
      await switching.close();
    }
    const page = await context.newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(wordsOf(message));
    });
    await page.goto(url.href);
    await job.run(page, (what, ok, detail = '') => outcomes.push({ what, ok, detail }), job.kind, job.browser);
  } catch (error) {
    const at = error instanceof Error ? (error.stack ?? '').split('\n').flatMap((line) => /nested\.ts:(\d+)/.exec(line)?.[1] ?? []).slice(0, 4).join(' < ') : '';
    outcomes.push({ what: 'the run finished', ok: false, detail: `${error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error)} (line ${at})` });
  } finally {
    await context.close();
  }
  outcomes.push({ what: 'no request left the origin', ok: away.length === 0, detail: away.slice(0, 3).join(', ') || 'none' });
  for (const error of (await Promise.all(errors)).filter((error) => !EXPECTED_ERRORS.test(error))) outcomes.push({ what: 'no console error', ok: false, detail: error.split('\n')[0]! });
  const label = `${job.browser.padEnd(9)}${`${job.name}.${job.kind}`.padEnd(17)}`;
  for (const { what, ok, detail } of outcomes) {
    if (!ok) failures += 1;
    if (!ok || !quiet) console.log(`${label}${ok ? 'ok  ' : 'FAIL'}  ${what}: ${detail}`);
  }
  console.log(`${label}${((Date.now() - began) / 1000).toFixed(1)} s`);
}
await Promise.all(
  Array.from({ length: Math.min(atOnce, jobs.length) }, async () => {
    for (let job = jobs.shift(); job; job = jobs.shift()) await runJob(job);
  }),
);
await Promise.all(Object.values(running).map((browser) => browser.close()));
host.close();
console.log(`\nThe files written here are left in ${scratch}.`);
console.log(`${failures ? `FAIL: ${failures} check(s)` : 'PASS'}, ${((Date.now() - started) / 1000).toFixed(0)} s`);
process.exit(failures ? 1 : 0);
