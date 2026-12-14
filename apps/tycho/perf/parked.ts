// What the views that aren't shown hold of their tables' pages, in Chromium,
// on a large Parquet file: a view scrolled far holds many loaded pages (up
// to the table's budget, 64 MiB), and once another view is shown it gives
// them up but for its viewport's (`Workbench::unload_parked`). By hand,
// since it needs the ~1 GB file (`just tycho drop-files x27.parquet`); run
// it after a change to how a view is parked or shown
// (`crate/src/workbench/viewing.rs`), or to the table's paging.
//
// 1. 20 views of the file's rows, each scrolled (wheel flings, a pause for
//    its reads between them), its loaded pages and their bytes read while
//    it's shown (`?bench`'s `__tychoPages`, which fills `__tychoCache`).
// 2. With the last shown: every other view holds at most `PARKED_PAGES`
//    pages, and all of them together under `PARKED_MIB`.
// 3. A view shown again is where it was left: the same top row, to the
//    fraction (`__tychoTable.top`), and its rows drawn.
// No console errors.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build, and another file's path to use it instead.
// It prints the app's own memory (`__tychoWasmMemory`, which only grows)
// with the file opened and at the end: with `--views 100` (and fewer
// flings, `--flings 6`, so it ends sooner), what the ceiling's views cost.
// Usage: node apps/tycho/perf/parked.ts [url] [file.parquet] [--views n] [--flings n]

import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const file = process.argv.slice(2).find((arg) => arg.endsWith('.parquet')) ?? join(import.meta.dirname, '../data/drop/asteroids-x27.parquet');
const flag = process.argv.indexOf('--views');
/** The views made, All rows among them. */
const VIEWS = flag > 0 ? Number(process.argv[flag + 1]) : 20;
const TIMEOUT = 60_000;
const MIB = 1 << 20;
const flingsFlag = process.argv.indexOf('--flings');
/** The flings each view is scrolled by, each a page of rows or more. */
const FLINGS = flingsFlag > 0 ? Number(process.argv[flingsFlag + 1]) : 24;
/** The most pages a view that isn't shown keeps: its viewport's and the
 *  prefetch around them. */
const PARKED_PAGES = 6;
/** The most every view that isn't shown holds together. */
const PARKED_MIB = 32;

interface Cached {
  id: number;
  pages: number;
  bytes: number;
}

type CheckGlobal = {
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean }[]; current: number };
  __tychoTable?: { rows: number; top: number; first: number; loaded: number; pending: number };
  __tychoPages?: () => void;
  __tychoCache?: Cached[];
  __tychoWasmMemory?: WebAssembly.Memory;
};

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

/** Each view's loaded pages, asked of the app now. */
async function cache(page: Page): Promise<Cached[]> {
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoPages!());
  const handle = await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoCache, null, { timeout: TIMEOUT });
  return (await handle.jsonValue()) as Cached[];
}

const table = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoTable!);
const current = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.current);

/** Waits until the shown table has its viewport's rows and no read out. */
async function settled(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const t = (globalThis as CheckGlobal).__tychoTable;
      return !!t && t.pending === 0 && t.loaded > 0;
    },
    null,
    { timeout: TIMEOUT },
  );
}

/** Scrolls the shown table down by wheel, its reads landing between. */
async function scroll(page: Page): Promise<void> {
  const box = (await page.locator('#table-slot').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  for (let fling = 0; fling < FLINGS; fling++) {
    await page.mouse.wheel(0, 40_000);
    // wait: to convert (the fling applied: the table's top moved)
    await page.waitForTimeout(120);
    await settled(page);
  }
}

/** Opens the left panel, where the views list is. */
async function showViews(page: Page): Promise<void> {
  if (!(await page.locator('#views').isVisible())) await page.click('header [data-action=columns]');
  await page.waitForSelector('#views', { state: 'visible', timeout: TIMEOUT });
}

/** A new view of the file's rows, shown. */
async function newView(page: Page, count: number): Promise<void> {
  await page.click('section[aria-label=Views] [data-new-view]');
  await page.click('[data-plus-menu] [role=menuitem]:has-text("New view of all rows")');
  await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count, { timeout: TIMEOUT });
}

const mib = (bytes: number) => `${(bytes / MIB).toFixed(1)} MiB`;
/** The app's wasm memory, which grows and never shrinks. */
const heap = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWasmMemory?.buffer.byteLength ?? 0);

async function run(page: Page, outcomes: Outcome[]): Promise<void> {
  const check = (what: string, ok: boolean, detail: string) => outcomes.push({ what, ok, detail });
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  await settled(page);
  await showViews(page);
  const opened = await heap(page);

  // 1. Each view scrolled, and what it holds while it's shown.
  const shown: Cached[] = [];
  const tops = new Map<number, number>();
  for (let made = 1; made <= VIEWS; made++) {
    if (made > 1) {
      await newView(page, made);
      await settled(page);
    }
    await scroll(page);
    const id = await current(page);
    const held = (await cache(page)).find((view) => view.id === id)!;
    shown.push(held);
    tops.set(id, (await table(page)).top);
  }
  const shownBytes = shown.reduce((sum, view) => sum + view.bytes, 0);
  const least = Math.min(...shown.map((view) => view.pages));
  check(
    `${VIEWS} views made and scrolled`,
    shown.length === VIEWS && least > PARKED_PAGES,
    `each held ${least} to ${Math.max(...shown.map((view) => view.pages))} pages while shown, ${mib(shownBytes)} in all had each kept them`,
  );

  // 2. What they hold once another is shown.
  // wait: to convert (each parked view down to `PARKED_PAGES`)
  await page.waitForTimeout(4000);
  const last = await current(page);
  const parked = (await cache(page)).filter((view) => view.id !== last);
  const parkedBytes = parked.reduce((sum, view) => sum + view.bytes, 0);
  const most = Math.max(...parked.map((view) => view.pages));
  check(
    `a view that isn't shown keeps at most ${PARKED_PAGES} pages`,
    parked.length === VIEWS - 1 && most <= PARKED_PAGES,
    `${parked.length} views, ${Math.min(...parked.map((view) => view.pages))} to ${most} pages each`,
  );
  check(`together they hold under ${Math.max(PARKED_MIB, VIEWS)} MiB`, parkedBytes < Math.max(PARKED_MIB, VIEWS) * MIB, `${mib(parkedBytes)}, against ${mib(shownBytes - shown.at(-1)!.bytes)} while each was shown`);

  console.log(`the app's memory: ${mib(opened)} with the file opened, ${mib(await heap(page))} with ${VIEWS} views made and scrolled`);

  // 3. A view shown again is where it was left.
  const back = shown[Math.floor(VIEWS / 2)]!.id;
  await page.click(`#views li[data-view="${back}"] button`);
  await page.waitForFunction((back) => (globalThis as CheckGlobal).__tychoViews!.current === back, back, { timeout: TIMEOUT });
  await settled(page);
  const again = await table(page);
  check('a view shown again is where it was left', again.top === tops.get(back) && again.loaded > 0, `top row ${again.top}, left at ${tops.get(back)}; ${again.loaded} rows drawn`);
}

if (!existsSync(file)) {
  console.error(`${file} isn't built: run \`just tycho drop-files x27.parquet\`, or pass a Parquet file's path.`);
  process.exit(1);
}

const browser = await chromium.launch();
const errors: string[] = [];
const outcomes: Outcome[] = [];
try {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  await page.goto(url.href);
  await run(page, outcomes);
} catch (error) {
  outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n')[0]! : String(error) });
} finally {
  await browser.close();
}
for (const error of errors) outcomes.push({ what: 'no console error', ok: false, detail: error });
let failures = 0;
for (const outcome of outcomes) {
  if (!outcome.ok) failures += 1;
  console.log(`${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
