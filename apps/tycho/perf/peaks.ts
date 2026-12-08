// Each build's peak in DuckDB's memory against what it keeps, the ground
// a build's admission is estimated from (`docs/DECISIONS.md`, "Scope",
// 2026-11-30: a build starts only when its peak fits). By hand, in
// Chromium, since it needs the large files (`just tycho drop-files`).
//
// Each case in a fresh page (a fresh engine): its file opened, its setup's
// commands run and settled, then its build's command, the memory the budget
// counts and the in-memory tables polled every `--every` ms (500 by
// default) until it settles. Printed for each: the rows in view, the
// counted memory before, its peak, the tables' gain once built, the peak
// over what it keeps, and the readings taken while it built (a reading
// sent during a `CREATE` in the foreground waits for one of its slices).
// With `--estimate`, each case's estimate as the app makes it is read from
// the tasks' `estimate` (the largest its task carried: a pivot's grows
// from the grouping's reserve to its cells' once its values are read) and
// printed beside its peak, and a peak over its
// estimate fails, and so does a case refused at its admission (its peak
// is nothing: a sort's or a filter's said in the notice, a grouping's,
// `duplicates`', or "Show all rows"' on its view, read in the log). A view
// that failed otherwise fails its case, with or without `--estimate`.
//
// Usage: node apps/tycho/perf/peaks.ts [url] [--only cases] [--every ms] [--estimate]

import { existsSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Browser, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const only = process.argv.includes('--only') ? process.argv[process.argv.indexOf('--only') + 1]!.split(',') : null;
const every = process.argv.includes('--every') ? Number(process.argv[process.argv.indexOf('--every') + 1]) : 500;
const estimate = process.argv.includes('--estimate');
const DROP = join(import.meta.dirname, '../data/drop');
const TIMEOUT = 120_000;
const LONG = 600_000;
const MOD = 'ControlOrMeta';
const MIB = 1 << 20;
const COUNTED = (() => {
  const source = readFileSync(join(import.meta.dirname, '../../../engines/duckdb/crate/src/sql.rs'), 'utf8');
  const sql = source.match(/pub const MEMORY_SQL: &str =\s*"([^"]+)";/)?.[1];
  if (!sql) throw new Error("couldn't read MEMORY_SQL from the engine's sql.rs");
  return `coalesce((${sql}), 0)`;
})();
// The words every refusal at a build's admission ends with.
const FREE_SOME = (() => {
  const source = readFileSync(join(import.meta.dirname, '../crate/src/peak.rs'), 'utf8');
  const words = source.match(/pub const FREE_SOME: &str = "([^"]+)";/)?.[1];
  if (!words) throw new Error("couldn't read FREE_SOME from the crate's peak.rs");
  return words;
})();
const TABLES = "coalesce((SELECT sum(memory_usage_bytes) FROM duckdb_memory() WHERE tag = 'IN_MEMORY_TABLE'), 0)";

type CheckGlobal = {
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array> };
  __tychoView?: { source: { name: string } } | null;
  __tychoViews?: { views: { id: number; current: boolean; error?: boolean }[]; tasks: { kind: string; running: boolean; estimate?: number | null }[] };
  __tychoWorkbench?: { status?: string | null; ingest?: string | null; rows?: number | null };
};

interface Case {
  name: string;
  file: string;
  /** Run and settled before the build. */
  setup: string[];
  build: string;
  /** Refused at its admission (its estimate past what's free), so not
   *  measured: with `--estimate`, a pass only if refused. */
  refused?: true;
}
const CASES: Case[] = [
  { name: 'sort-x3', file: 'asteroids-x3.parquet', setup: [], build: 'sort H' },
  { name: 'sort-x3-text', file: 'asteroids-x3.parquet', setup: [], build: 'sort full_name' },
  { name: 'sort-x3-filtered', file: 'asteroids-x3.parquet', setup: ['filter class = MBA'], build: 'sort H' },
  { name: 'sort-x3-narrow', file: 'asteroids-x3.parquet', setup: ['filter H > 18'], build: 'sort H' },
  // A view with a condition: "Show all rows"' rows are read through its
  // grouping's `EXISTS`, which the copy and the index evaluate again.
  { name: 'sort-x3-pdes', file: 'asteroids-x3.parquet', setup: [], build: 'sort pdes' },
  { name: 'sort-x3-rows-all', file: 'asteroids-x3.parquet', setup: ['duplicates class', 'rows all'], build: 'sort pdes' },
  { name: 'index-x3', file: 'asteroids-x3.parquet', setup: [], build: 'filter H > 15' },
  { name: 'index-x3-text', file: 'asteroids-x3.parquet', setup: [], build: 'filter class = MBA' },
  { name: 'index-x3-rows-all',file: 'asteroids-x3.parquet', setup: ['duplicates class', 'rows all'], build: 'filter H > 15' },
  { name: 'sort-x3-rows-narrow', file: 'asteroids-x3.parquet', setup: ['duplicates class', 'rows all', 'filter H > 18'], build: 'sort H' },
  // Its grouping over 1.57 M groups (every pdes three times on ×3).
  { name: 'sort-x3-rows-many',file: 'asteroids-x3.parquet', setup: ['duplicates pdes', 'rows all'], build: 'sort H' },
  { name: 'index-x3-rows-many', file: 'asteroids-x3.parquet', setup: ['duplicates pdes', 'rows all'], build: 'filter H > 15' },
  { name: 'rows-all-x3', file: 'asteroids-x3.parquet', setup: ['duplicates class'], build: 'rows all' },
  { name: 'rows-all-x3-many', file: 'asteroids-x3.parquet', setup: ['duplicates pdes'], build: 'rows all' },
  // A grouping on the smaller file: its groups, not its rows, drive it
  // where they're many (1.57 M, every pdes three times).
  { name: 'group-x3-few', file: 'asteroids-x3.parquet', setup: [], build: 'group class count median(H)' },
  { name: 'group-x3-many', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes count avg(H)' },
  { name: 'group-x3-median', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes count median(H)' },
  // A pivot: its peak follows its row keys by its columns (`peak.rs`,
  // `PIVOT_CELL`), its values read before the build, then admitted by its
  // cells. Few row keys, and 1.57 M by a spread of few values and by one
  // over the cap (24 years, NULL's, "Other").
  { name: 'pivot-x3-few', file: 'asteroids-x3.parquet', setup: [], build: 'group class across first_obs by year median(H)' },
  { name: 'pivot-x3-many', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes across class' },
  { name: 'pivot-x3-capped', file: 'asteroids-x3.parquet', setup: [], build: 'group pdes across first_obs by year' },
  { name: 'duplicates-x3-few', file: 'asteroids-x3.parquet', setup: [], build: 'duplicates class' },
  { name: 'duplicates-x3-many', file: 'asteroids-x3.parquet', setup: [], build: 'duplicates pdes' },
  { name: 'duplicates-x3-wide', file: 'asteroids-x3.parquet', setup: [], build: 'duplicates full_name, pdes, class, H, a, e' },
  { name: 'sort-csv', file: 'asteroids-x6.csv', setup: ['filter H > 18'], build: 'sort H' },
  { name: 'sort-csv-wide', file: 'asteroids-x6.csv', setup: ['filter class = MBA'], build: 'sort H', refused: true },
  { name: 'index-x27', file: 'asteroids-x27.parquet', setup: [], build: 'filter H > 15' },
  { name: 'index-x27-text', file: 'asteroids-x27.parquet', setup: [], build: 'filter class = MBA' },
  { name: 'group-x27-few', file: 'asteroids-x27.parquet', setup: [], build: 'group class count median(H)' },
  { name: 'group-x27-many', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes count avg(H)' },
  { name: 'group-x27-median', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes count median(H)' },
  { name: 'pivot-x27-capped', file: 'asteroids-x27.parquet', setup: [], build: 'group pdes across first_obs by year' },
  { name: 'pivot-csv-many', file: 'asteroids-x6.csv', setup: [], build: 'group pdes across class' },
  { name: 'duplicates-x27-few', file: 'asteroids-x27.parquet', setup: [], build: 'duplicates class' },
  { name: 'duplicates-x27-many', file: 'asteroids-x27.parquet', setup: [], build: 'duplicates pdes' },
  { name: 'duplicates-x27-wide', file: 'asteroids-x27.parquet', setup: [], build: 'duplicates full_name, pdes, class, H, a, e' },
  { name: 'rows-all-x27', file: 'asteroids-x27.parquet', setup: ['group class count'], build: 'rows all' },
  { name: 'rows-all-x27-many', file: 'asteroids-x27.parquet', setup: ['duplicates pdes'], build: 'rows all' },
];

let nextId = 700_000;
async function both(page: Page): Promise<{ counted: number; tables: number }> {
  const message = await page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [`SELECT error('tycho-read:' || (${COUNTED})::VARCHAR || ' ' || (${TABLES})::VARCHAR || ':')`, nextId++] as const,
  );
  const match = message?.match(/tycho-read:(-?\d+) (-?\d+):/);
  if (!match) throw new Error(`couldn't read the memory: ${message}`);
  return { counted: Number(match[1]) / MIB, tables: Number(match[2]) / MIB };
}
async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}
const busy = () => {
  const g = globalThis as CheckGlobal;
  // A view that failed reads nothing more, though its count may still say
  // "Reading groups…" for good (PLAN.md).
  if (g.__tychoViews!.views.find((view) => view.current)?.error) return false;
  const count = document.querySelector('[data-count]')?.textContent ?? '';
  return g.__tychoViews!.tasks.length > 0 || /Counting|Filtering|Reading/.test(count) || /Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
};
async function idle(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  await page.waitForFunction(`!(${busy.toString()})()`, null, { timeout: LONG, polling: 100 }).catch(async (error: unknown) => {
    // What still looks busy, so a wait that never ends says why.
    const state = await page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      return JSON.stringify({ tasks: g.__tychoViews!.tasks, count: document.querySelector('[data-count]')?.textContent, status: g.__tychoWorkbench?.status });
    });
    throw new Error(`${error instanceof Error ? error.message.split('\n')[0] : String(error)}; still busy: ${state.slice(0, 400)}`);
  });
  await page.waitForTimeout(1500);
}
const f = (n: number) => n.toFixed(0).padStart(6);

async function run(browser: Browser, test: Case): Promise<string | null> {
  const path = join(DROP, test.file);
  if (!existsSync(path)) {
    console.log(`${test.name.padEnd(20)} skip: ${test.file} isn't built (just tycho drop-files ${test.file.replace('asteroids-', '')})`);
    return null;
  }
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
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
      if (await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.find((view) => view.current)?.error ?? false)) {
        throw new Error(`its setup's "${line}" failed, so its build isn't measured`);
      }
    }
    const rows = await page.evaluate(() => document.querySelector('[data-count]')?.textContent ?? '');
    // A setup step's notice dismissed, so the one read after is the build's.
    if (await page.$('[data-notice] [aria-label=Dismiss]')) await page.click('[data-notice] [aria-label=Dismiss]');
    const before = await both(page);
    const readings: { at: number; counted: number; tables: number }[] = [];
    let polling = true;
    const start = Date.now();
    const poller = (async () => {
      while (polling) {
        const sent = Date.now();
        const reading = await both(page).catch(() => null);
        if (reading) readings.push({ at: (Date.now() - start) / 1000, ...reading });
        const wait = every - (Date.now() - sent);
        if (wait > 0) await new Promise((done) => setTimeout(done, wait));
      }
    })();
    let estimated: number | null = null;
    // The largest estimate its task carries while it runs: a pivot's is
    // the grouping's reserve while its values are read, then its cells'.
    if (estimate) {
      await page.evaluate(() => {
        const g = globalThis as CheckGlobal & { __peaksEstimate?: number | null; __peaksTimer?: number };
        g.__peaksEstimate = null;
        g.__peaksTimer = setInterval(() => {
          for (const task of g.__tychoViews?.tasks ?? []) {
            if (task.estimate != null) g.__peaksEstimate = Math.max(g.__peaksEstimate ?? 0, task.estimate);
          }
        }, 20) as unknown as number;
      });
    }
    await command(page, test.build);
    if (estimate) {
      await page
        .waitForFunction(() => (globalThis as { __peaksEstimate?: number | null }).__peaksEstimate != null, null, { timeout: 10_000, polling: 50 })
        .catch(() => null);
    }
    await idle(page);
    if (estimate) {
      estimated = await page.evaluate(() => {
        const g = globalThis as { __peaksEstimate?: number | null; __peaksTimer?: number };
        clearInterval(g.__peaksTimer);
        return g.__peaksEstimate ?? null;
      });
    }
    const took = (Date.now() - start) / 1000;
    polling = false;
    await poller;
    const after = await both(page);
    const peak = Math.max(before.counted, ...readings.map((reading) => reading.counted));
    const peakTables = Math.max(before.tables, ...readings.map((reading) => reading.tables));
    const kept = after.tables - before.tables;
    const over = peak - before.counted;
    let notice = await page.evaluate(() => document.querySelector('[data-notice-text]')?.textContent ?? '');
    // A grouping's, `duplicates`', or "Show all rows"' refusal is said on
    // its view (its `error`, its words in the log's entry), not the notice.
    if (await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.find((view) => view.current)?.error ?? false)) {
      if (!(await page.$('#log'))) await page.click('header [data-action=log]');
      await page.waitForSelector('#log li[data-entry]', { timeout: TIMEOUT });
      const entries = await page.evaluate(() => [...document.querySelectorAll('#log li[data-entry]')].map((entry) => entry.textContent ?? ''));
      notice = `the view failed: ${entries.findLast((entry) => entry.includes(FREE_SOME)) ?? entries.at(-1) ?? ''}`;
    }
    const line =
      `${test.name.padEnd(20)} ${rows.slice(0, 34).padEnd(34)} ${f(before.counted)} ${f(peak)} ${f(over)} ${f(peakTables - before.tables)} ${f(kept)} ${(over / Math.max(kept, 1)).toFixed(1).padStart(6)} ${String(readings.length).padStart(4)} ${took.toFixed(1).padStart(6)}` +
      (estimated != null ? ` ${f(estimated / MIB)}${over > estimated / MIB ? ' OVER' : ''}` : '') +
      (notice ? `  notice: ${notice.slice(0, 120)}` : '') +
      (errors.length ? `  errors: ${errors[0]!.slice(0, 120)}` : '');
    console.log(line);
    if (process.argv.includes('--trace')) console.log('  ' + readings.map((r) => `${r.at.toFixed(1)}s ${r.counted.toFixed(0)}/${r.tables.toFixed(0)}`).join(' · '));
    // A build refused at its admission peaks at nothing: a pass only where
    // the case expects it, and one that should be refused fails if built.
    const refused = notice.includes(FREE_SOME);
    if (estimate && refused !== !!test.refused) {
      return refused ? `${test.name}: refused at its admission, so not measured` : `${test.name}: built, where its admission should refuse it`;
    }
    if (!refused && notice.startsWith('the view failed')) return `${test.name}: ${notice.slice(0, 200)}`;
    if (estimate && !refused && estimated == null) return `${test.name}: no estimate read from its task`;
    return estimated != null && over > estimated / MIB ? `${test.name}: peak ${over.toFixed(0)} MiB over its estimate of ${(estimated / MIB).toFixed(0)}` : null;
  } finally {
    await context.close();
  }
}

const browser = await chromium.launch();
const failures: string[] = [];
try {
  console.log(
    `${'case'.padEnd(20)} ${'rows in view'.padEnd(34)} before   peak   over  +tbls   kept  ratio  n    secs${estimate ? '    est' : ''}`,
  );
  for (const test of CASES) {
    if (only && !only.includes(test.name)) continue;
    const failed = await run(browser, test).catch((error: unknown) => `${test.name}: ${error instanceof Error ? error.message : String(error)}`);
    if (failed) {
      failures.push(failed);
      console.log(`  FAIL ${failed}`);
    }
  }
} finally {
  await browser.close();
}
console.log(failures.length ? `\nFAIL: ${failures.length}` : '\nPASS');
process.exit(failures.length ? 1 : 0);
