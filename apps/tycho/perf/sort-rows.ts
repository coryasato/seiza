// What a sort draws while its copy builds, by hand, in Chromium: the
// placeholders between the table's sort and the first page of a built copy
// (`PLAN.md`, "The chips' wait"). Each file in a fresh page, once a sort resets the
// table at once (`?sort_rows=reset`, the way before) and once the copy is
// built off the table first (the default): each sort's line, from the
// command's Enter, says when the table took the sort (`tycho:sorted`), when
// the copy was in (`tycho:sort-built`, kept mode only), and when the
// viewport was filled after it (`tycho:viewport-filled`): placeholders are
// drawn from the sort to the fill. In kept mode the rows are the old ones
// until the sort; in reset mode the sort is at the press. Then, on ×3, a
// header's arrow pressed (the delegate's `sort`, refused as asked) must
// sort too, logged from a click.
//
// Usage: node apps/tycho/perf/sort-rows.ts [url] [--only x3,csv] [--mode reset|kept]

import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Browser, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const base = process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/';
const only = process.argv.includes('--only') ? process.argv[process.argv.indexOf('--only') + 1]!.split(',') : null;
const DROP = join(import.meta.dirname, '../data/drop');
const TIMEOUT = 120_000;
const LONG = 600_000;
const MOD = 'ControlOrMeta';

type CheckGlobal = {
  __tychoView?: { source: { name: string }; sort?: { column: string; direction: string } | null } | null;
  __tychoViews?: { tasks: unknown[] };
  __tychoWorkbench?: { status?: string | null; ingest?: string | null };
  __tychoTableLayout?: { left: number; top: number; rowHeight: number; columns: { name: string; x: number; width: number; arrow?: { x: number; width: number } | null }[] };
};

interface FileCase {
  name: string;
  file: string;
  setup: string[];
  sorts: string[];
}
const FILES: FileCase[] = [
  { name: 'x3', file: 'asteroids-x3.parquet', setup: [], sorts: ['sort H', 'sort full_name', 'sort H asc'] },
  { name: 'csv', file: 'asteroids-x6.csv', setup: ['filter H > 18'], sorts: ['sort H', 'sort full_name', 'sort H asc'] },
];

const busy = () => {
  const g = globalThis as CheckGlobal;
  const count = document.querySelector('[data-count]')?.textContent ?? '';
  return g.__tychoViews!.tasks.length > 0 || /Counting|Filtering|Reading/.test(count) || /Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
};
async function idle(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  await page.waitForFunction(`!(${busy.toString()})()`, null, { timeout: 120_000, polling: 100 }).catch(async (error: unknown) => {
    const state = await page.evaluate(() => {
      const g = globalThis as Record<string, unknown>;
      return JSON.stringify({ count: document.querySelector('[data-count]')?.textContent, view: (g.__tychoView as { sort?: unknown })?.sort, tasks: (g.__tychoViews as { tasks: unknown })?.tasks, built: g.__tychoBuilt, status: (g.__tychoWorkbench as { status?: unknown })?.status });
    });
    console.log(`  not idle: ${state}`);
    throw error;
  });
  await page.waitForTimeout(1000);
}

/** The page's clock now, and the cells the last frame drew: read at the ask,
 *  since the sampler drops its oldest samples on a long build. */
const askedAt = (page: Page): Promise<{ at: number; full: number }> =>
  page.evaluate(() => ({ at: performance.now(), full: ((globalThis as unknown as { __tychoCells?: unknown[] }).__tychoCells ?? []).length }));

/** Types `line` in the command bar; the page's clock and the cells drawn at its Enter. */
async function command(page: Page, line: string): Promise<{ at: number; full: number }> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  const at = await askedAt(page);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  return at;
}

/** Each frame's drawn cells, as the frame writes them (`?cells`: the
 *  loaded cells a frame drew, set every frame), with when it wrote them. */
const SAMPLER = () => {
  const g = globalThis as unknown as { __samples: [number, number][] };
  g.__samples = [];
  let cells: unknown[] | undefined;
  Object.defineProperty(globalThis, '__tychoCells', {
    configurable: true,
    get: () => cells,
    set: (value: unknown[]) => {
      cells = value;
      g.__samples.push([performance.now(), value?.length ?? 0]);
      if (g.__samples.length > 20_000) g.__samples.splice(0, 10_000);
    },
  });
};

interface Timed {
  /** When the table took the sort, from the Enter or the press. */
  sorted: number;
  /** When its copy was in (kept mode). */
  built: number | null;
  /** The first frame after the sort with the viewport's cells drawn again. */
  filled: number;
  /** Frames after the sort drawn short of the viewport's cells. */
  short: number;
  /** The fewest cells a frame drew between the ask and the sort. */
  fewest: number;
  /** The cells drawn at the ask. */
  full: number;
}

/** After `from`: the sort taken, the copy's arrival, and the frames after. */
async function timed(page: Page, asked: { at: number; full: number }, timeout = LONG): Promise<Timed> {
  const handle = await page.waitForFunction(
    ({ at: from, full }) => {
      const after = (name: string, t: number) => performance.getEntriesByName(name).find((e) => e.startTime > t)?.startTime ?? null;
      const notice = document.querySelector('[data-notice-text]')?.textContent;
      const sorted = after('tycho:sorted', from);
      if (sorted == null) return notice ? { notice } : null;
      const samples = (globalThis as unknown as { __samples: [number, number][] }).__samples;
      const enough = (n: number) => n >= full * 0.9;
      const waiting = samples.filter(([t]) => t > from && t <= sorted);
      const following = samples.filter(([t]) => t > sorted);
      const filled = following.find(([, n]) => enough(n));
      if (!filled) return null;
      const built = after('tycho:sort-built', from);
      return {
        sorted: sorted - from,
        built: built == null ? null : built - from,
        filled: filled[0] - from,
        short: following.filter(([t, n]) => t < filled[0] && !enough(n)).length,
        fewest: Math.min(full, ...waiting.map(([, n]) => n)),
        full,
      };
    },
    asked,
    { timeout, polling: 50 },
  );
  const t = (await handle.jsonValue()) as Timed | { notice: string };
  if ('notice' in t) throw new Error(`refused: ${t.notice}`);
  return t;
}

const ms = (n: number | null) => (n == null ? '     -' : n.toFixed(0).padStart(6));
const row = (t: Timed) => `${ms(t.built)} ${ms(t.sorted)} ${ms(t.filled)} ${ms(t.filled - t.sorted)} ${String(t.short).padStart(5)} ${`${t.fewest}/${t.full}`.padStart(9)}`;

async function run(browser: Browser, test: FileCase, mode: 'reset' | 'kept'): Promise<string[]> {
  const failures: string[] = [];
  const path = join(DROP, test.file);
  const url = new URL(base);
  url.searchParams.set('bench', '');
  url.searchParams.set('cells', '');
  if (mode === 'reset') url.searchParams.set('sort_rows', 'reset');
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(SAMPLER);
  const page = await context.newPage();
  const errors: string[] = [];
  page.on('console', (message) => message.type() === 'error' && errors.push(message.text()));
  try {
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(path);
    await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(path), { timeout: TIMEOUT });
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG, polling: 500 });
    await idle(page);
    for (const line of test.setup) {
      await command(page, line);
      await idle(page);
    }
    const rows = await page.evaluate(() => document.querySelector('[data-count]')?.textContent ?? '');
    for (const line of process.env.SORTS !== undefined ? process.env.SORTS.split(",").filter(Boolean) : test.sorts) {
      const asked = await command(page, line);
      const t = await timed(page, asked, Number(process.env.SORT_WAIT ?? LONG)).catch(async (error: unknown) => {
        const state = await page.evaluate(() => {
          const g = globalThis as Record<string, unknown>;
          return JSON.stringify({ view: (g.__tychoView as { sort?: unknown })?.sort, tasks: (g.__tychoViews as { tasks: unknown })?.tasks, built: g.__tychoBuilt, status: (g.__tychoWorkbench as { status?: unknown })?.status, notice: (g.__tychoWorkbench as { notice?: unknown })?.notice });
        });
        console.log(`  stuck at "${line}": ${state}`);
        throw error;
      });
      await idle(page);
      const sort = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.sort ?? null);
      console.log(
        `${test.name.padEnd(4)} ${mode.padEnd(5)} ${line.padEnd(15)} ${rows.slice(0, 26).padEnd(26)} ${row(t)}  ${sort ? `${sort.column} ${sort.direction}` : 'none'}`,
      );
      if (!sort) failures.push(`${test.name} ${mode}: "${line}" left no sort`);
      if (mode === 'kept' && t.fewest < t.full * 0.9) failures.push(`${test.name} kept: "${line}" drew ${t.fewest} of ${t.full} cells while its copy built`);
    }
    // A header's arrow, the delegate's sort.
    if (test.name === 'x3') {
      const at = await page.evaluate(() => {
        const probe = (globalThis as CheckGlobal).__tychoTableLayout!;
        const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
        // The first column drawn whole on the canvas with an arrow, not H.
        const c = probe.columns.find((c) => c.arrow && c.name !== 'H' && c.name !== 'full_name' && c.x >= 0 && c.x + c.width <= canvas.width);
        if (!c?.arrow) return null;
        return { name: c.name, x: canvas.left + probe.left + c.x + c.arrow.x + c.arrow.width / 2, y: canvas.top + probe.top - probe.rowHeight / 2 };
      });
      if (!at) failures.push(`${test.name} ${mode}: no header drawn whole with an arrow`);
      else {
        await page.mouse.move(at.x, at.y);
        await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
        const asked = await askedAt(page);
        await page.mouse.click(at.x, at.y);
        const t = await timed(page, asked, 90_000).catch(async (error: unknown) => {
          const state = await page.evaluate(() => {
            const g = globalThis as Record<string, unknown>;
            return JSON.stringify({ view: (g.__tychoView as { sort?: unknown })?.sort, tasks: (g.__tychoViews as { tasks: unknown })?.tasks, built: g.__tychoBuilt, status: (g.__tychoWorkbench as { status?: unknown })?.status, sorted: performance.getEntriesByName('tycho:sorted').length, builtMarks: performance.getEntriesByName('tycho:sort-built').map((e) => e.startTime), from: performance.now() });
          });
          console.log(`  stuck at ${at.name}'s arrow (pressed at ${asked.at.toFixed(0)}): ${state}`);
          throw error;
        });
        await idle(page);
        const sort = await page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.sort ?? null);
        const notice = await page.evaluate(() => document.querySelector('[data-notice-text]')?.textContent ?? '');
        console.log(`${test.name.padEnd(4)} ${mode.padEnd(5)} ${`${at.name}'s arrow`.padEnd(15)} ${''.padEnd(26)} ${row(t)}  ${sort ? `${sort.column} ${sort.direction}` : 'none'}${notice ? `  notice: ${notice}` : ''}`);
        if (sort?.column !== at.name) failures.push(`${test.name} ${mode}: ${at.name}'s arrow left the sort ${JSON.stringify(sort)}`);
        if (notice) failures.push(`${test.name} ${mode}: a notice after the arrow: ${notice}`);
      }
    }
    if (errors.length) failures.push(`${test.name} ${mode}: console errors: ${errors[0]!.slice(0, 160)}`);
  } finally {
    await context.close();
  }
  return failures;
}

const browser = await chromium.launch();
const failures: string[] = [];
try {
  console.log(`file mode  sort            rows in view                built sorted filled  short frames   fewest/full cells while it built (ms from Enter)`);
  for (const test of FILES) {
    if (only && !only.includes(test.name)) continue;
    if (!existsSync(join(DROP, test.file))) {
      console.log(`${test.name} skip: ${test.file} isn't built`);
      continue;
    }
    for (const mode of (process.argv.includes('--mode') ? [process.argv[process.argv.indexOf('--mode') + 1]] : ['reset', 'kept']) as ('reset' | 'kept')[]) {
      failures.push(...(await run(browser, test, mode).catch((error: unknown) => [`${test.name} ${mode}: ${error instanceof Error ? error.message : String(error)}`])));
    }
  }
} finally {
  await browser.close();
}
for (const failure of failures) console.log(`FAIL ${failure}`);
console.log(failures.length ? `\nFAIL: ${failures.length}` : '\nPASS');
process.exit(failures.length ? 1 : 0);
