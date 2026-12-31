// How what reads a workbook could be loaded, tried on the release build
// with nothing of the app changed (the notes, `docs/research/tycho-excel.md`
// at the repo root). By hand; gates nothing. Its passes (`--only`):
//
// - `start`: DuckDB's start to its lock in cold contexts, `--runs` of each:
//   as it stands; with `LOAD excel` before the lock, for every visitor; and
//   that with the three extensions fetched ahead, side by side, as the
//   first frame is drawn. The same again with each extension's answer
//   `--delay` ms away. Run it with nothing else running.
// - `fails`: the extension a 404, and one that never answers: whether the
//   start goes on without it, plainly and with the fetch ahead given up on.
// - `beside`: a second DuckDB in the page beside the first, the Excel
//   extension loaded and its lock on, a workbook read in it, with `--file`
//   (a 1 GB CSV) open in the first: its time, the tab's whole memory
//   (Chromium), and the first engine's rows after.
// - `again`: DuckDB started again under `--file`: to its lock, and to the
//   file's last row, which is what a workbook that failed to open would
//   cost the file that was open.
//
// Usage: node apps/tycho/perf/xlsx-load.ts [url] [--only start,fails,…]
//        [--browsers chromium,firefox,webkit] [--runs n] [--delay ms]
//        [--file path] [--port n] [--out file]

import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, firefox, webkit, type Browser, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { tabFootprint } from './limits-side.ts';
import { ensureExtension, loadBeforeLock, startProxy, type ExcelLoad, type Proxy } from './xlsx-extension.ts';

const upstream = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const RAW = join(import.meta.dirname, 'results/raw');
const XLSX = join(import.meta.dirname, '../data/fixtures-src/xlsx');
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
const browsers = (flag('browsers') ?? 'chromium,firefox,webkit').split(',');
const passes = (flag('only') ?? 'start,fails,beside,again').split(',');
const runs = Number(flag('runs') ?? 7);
const delay = Number(flag('delay') ?? 100);
const bigFile = flag('file') ?? join(import.meta.dirname, '../data/drop/asteroids-x6.csv');
const out = flag('out') ?? join(RAW, `xlsx-load-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
const TIMEOUT = 90_000;
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;
const spread = (values: number[]) => `${median(values).toFixed(0)} ms (${Math.min(...values).toFixed(0)}–${Math.max(...values).toFixed(0)})`;

type Global = {
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array>; registerFile(name: string, source: File): Promise<unknown> };
  __excelLoad?: ExcelLoad[];
  __tychoWorkbench?: { engine?: string; rows?: number; ingest?: string; recovery?: string; status?: string | null };
  __tychoStopEngine?: () => void;
  __ahead?: Promise<boolean>;
};

/** The extensions fetched as the first frame is drawn, side by side; the
 *  Excel one's `LOAD` is sent only if its fetch came, within `giveUp` ms. */
function fetchAhead(giveUp: number): void {
  const g = globalThis as unknown as Global;
  let settle: (came: boolean) => void;
  g.__ahead = new Promise((done) => (settle = done));
  new PerformanceObserver((list, observer) => {
    if (!list.getEntriesByName('gpui:first-frame').length) return;
    observer.disconnect();
    const get = (name: string) =>
      fetch(`/duckdb-ext/v2.0.1/wasm_eh/${name}.duckdb_extension.wasm`, { signal: AbortSignal.timeout(giveUp) }).then(
        async (answer) => (await answer.arrayBuffer(), answer.ok),
        () => false,
      );
    void get('parquet');
    void get('json');
    void get('excel').then(settle);
  }).observe({ entryTypes: ['mark'] });
  // `loadBeforeLock`'s own wrap is set over this one's: a `LOAD excel` waits for the fetch.
  const inner = Object.getOwnPropertyDescriptor(globalThis, '__tychoBridge')!;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: inner.get,
    set(bridge: NonNullable<Global['__tychoBridge']>) {
      const { query } = bridge;
      bridge.query = async (sql, id, ...rest) => {
        if (sql === 'LOAD excel' && !(await g.__ahead)) return query.call(bridge, 'SELECT 1', id, ...rest);
        return query.call(bridge, sql, id, ...rest);
      };
      inner.set!.call(globalThis, bridge);
    },
  });
}

interface Opened {
  page: Page;
  close(): Promise<void>;
}
async function fresh(browser: Browser, proxy: Proxy, way: 'plain' | 'load' | 'ahead', giveUp = 5000): Promise<Opened> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  page.setDefaultTimeout(TIMEOUT);
  if (way !== 'plain') await page.addInitScript(loadBeforeLock);
  if (way === 'ahead') await page.addInitScript(fetchAhead, giveUp);
  proxy.served.length = 0;
  await page.goto(new URL('?bench', proxy.url).href);
  return { page, close: () => context.close() };
}
const locked = (page: Page, ms = TIMEOUT) => waitMark(page, 'tycho:engine-locked', 0, ms);
const started = (page: Page) =>
  page.evaluate(() => {
    const last = (name: string) => performance.getEntriesByName(name).at(-1)!.startTime;
    return { ms: last('tycho:engine-locked') - last('duckdb:engine-start'), load: (globalThis as Global).__excelLoad?.at(-1) ?? null };
  });

async function start(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  for (const wait of [0, delay]) {
    proxy.delay = wait;
    const times: Record<string, number[]> = { plain: [], load: [], ahead: [] };
    const loads: number[] = [];
    let requests = '';
    for (let run = 0; run < runs; run++) {
      for (const way of ['plain', 'load', 'ahead'] as const) {
        const { page, close } = await fresh(browser, proxy, way);
        await locked(page);
        const { ms, load } = await started(page);
        times[way]!.push(ms);
        if (way === 'load' && load?.ms) loads.push(load.ms);
        if (way === 'ahead' && run === 0) requests = proxy.served.map(({ path, status }) => `${path.split('/').at(-1)!.split('.')[0]} ${status}`).join(', ');
        record({ pass: 'start', browser: name, delay: wait, way, run, ms, load, served: proxy.served.length });
        await close();
      }
    }
    console.log(`${name}, extensions ${wait} ms away: as it stands ${spread(times.plain!)}; LOAD excel before the lock ${spread(times.load!)}, the LOAD ${spread(loads)}; all three fetched ahead ${spread(times.ahead!)} [${requests}]`);
  }
  proxy.delay = 0;
}

async function fails(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  for (const excel of ['missing', 'held'] as const) {
    for (const way of ['load', 'ahead'] as const) {
      proxy.excel = excel;
      const { page, close } = await fresh(browser, proxy, way, 3000);
      const came = await locked(page, 12_000).then(() => true, () => false);
      const load = came ? (await started(page)).load : null;
      console.log(`${name}, the extension ${excel === 'missing' ? 'a 404' : 'never answered'}, ${way === 'load' ? 'LOAD alone' : 'fetched ahead, given up at 3 s'}: ${came ? `locked after ${(await started(page)).ms.toFixed(0)} ms${load?.error ? `, LOAD: ${load.error.split('\n')[0]!.slice(0, 90)}` : ''}` : 'NOT locked in 12 s'}`);
      record({ pass: 'fails', browser: name, excel, way, came, load });
      await close();
    }
  }
  proxy.excel = 'served';
}

/** `file` opened through the first screen's own button, to its last row. */
async function openFile(page: Page, file: string): Promise<number> {
  const at = Date.now();
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await loaded(page);
  return (Date.now() - at) / 1000;
}
const loaded = (page: Page) => page.waitForFunction(() => (globalThis as Global).__tychoWorkbench?.ingest === 'done', null, { timeout: TIMEOUT });
const probe = (page: Page) => page.evaluate(() => (globalThis as Global).__tychoWorkbench ?? null);

async function beside(browser: Browser, name: string, proxy: Proxy, chunk: string): Promise<void> {
  const { page, close } = await fresh(browser, proxy, 'plain');
  await locked(page);
  const footprint = tabFootprint(browser);
  const empty = await footprint();
  const seconds = await openFile(page, bigFile);
  const before = await footprint();
  const rows = (await probe(page))?.rows;
  const book = readFileSync(join(XLSX, 'types.xlsx')).toString('base64');
  const second = await page.evaluate(
    async ([chunk, book]) => {
      const g = globalThis as unknown as { __second?: { stop(): Promise<never>; query(sql: string, signal: AbortSignal): Promise<Uint8Array> } };
      const { startEngine } = (await import(chunk!)) as { startEngine(options: object): Promise<NonNullable<typeof g.__second> & { registerFile(name: string, file: File): Promise<unknown> }> };
      const from = performance.now();
      const engine = await startEngine({ trustedTypes: true, sliceMs: 10 });
      const signal = new AbortController().signal;
      for (const sql of ['LOAD parquet', 'LOAD excel', "SET GLOBAL allowed_directories = ['tycho/']", 'SET GLOBAL enable_external_access = false', 'SET GLOBAL lock_configuration = true']) await engine.query(sql, signal);
      const ready = performance.now() - from;
      await engine.registerFile('tycho/book.xlsx', new File([Uint8Array.from(atob(book!), (c) => c.charCodeAt(0))], 'book.xlsx'));
      await engine.query("CREATE TABLE book AS FROM read_xlsx('tycho/book.xlsx')", signal);
      g.__second = engine;
      return { ready, read: performance.now() - from };
    },
    [chunk, book] as const,
  );
  const both = await footprint();
  const still = await page.evaluate(() => (globalThis as Global).__tychoBridge!.query('SELECT 1', 981_000).then(() => 'answers', String));
  await page.evaluate(() => (globalThis as unknown as { __second: { stop(): Promise<never> } }).__second.stop().catch(() => {}));
  await page.waitForTimeout(1500); // wait: fixed, a worker's memory is given back some time after it ends, and nothing says when
  const after = await footprint();
  const mib = (value: number | null) => (value === null ? 'not read' : `${value.toFixed(0)} MiB`);
  console.log(`${name}, a second DuckDB beside ${rows} rows (opened in ${seconds.toFixed(1)} s): locked ${second.ready.toFixed(0)} ms, the workbook read ${second.read.toFixed(0)} ms after the ask; the first ${still}, ${(await probe(page))?.rows} rows. The tab: ${mib(empty)} before the file, ${mib(before)} with it, ${mib(both)} with both, ${mib(after)} once the second ended`);
  record({ pass: 'beside', browser: name, seconds, ...second, still, empty, before, both, after });
  await close();
}

async function again(browser: Browser, name: string, proxy: Proxy): Promise<void> {
  const { page, close } = await fresh(browser, proxy, 'plain');
  await locked(page);
  const seconds = await openFile(page, bigFile);
  const from = await page.evaluate(() => {
    const at = performance.now();
    (globalThis as Global).__tychoStopEngine!();
    return at;
  });
  // A file slow to open waits for the offer's press; a quick one comes back by itself.
  const offer = page.locator('[data-action=read-again]:visible').first();
  const pressed = await offer.click({ timeout: 15_000 }).then(() => true, () => false);
  await page.waitForFunction((from) => (performance.getEntriesByName('tycho:engine-locked').at(-1)?.startTime ?? 0) > from, from);
  const lock = (await page.evaluate(() => performance.getEntriesByName('tycho:engine-locked').at(-1)!.startTime)) - from;
  await page.waitForFunction(() => (globalThis as Global).__tychoWorkbench?.recovery === 'running', null, { timeout: TIMEOUT });
  await loaded(page);
  const whole = (await page.evaluate(() => performance.now())) - from;
  console.log(`${name}, DuckDB started again under a file that opened in ${seconds.toFixed(1)} s: locked ${lock.toFixed(0)} ms after the stop, its last row back ${(whole / 1000).toFixed(1)} s after${pressed ? ', once its offer was pressed' : ''}`);
  record({ pass: 'again', browser: name, seconds, lock, whole });
  await close();
}

await ensureExtension();
const chunk = /engine-[\w-]+\.js/.exec(readFileSync(join(import.meta.dirname, '../web/dist/assets', readIndex()), 'utf8'))![0];
function readIndex(): string {
  return /assets\/(index-[\w-]+\.js)/.exec(readFileSync(join(import.meta.dirname, '../web/dist/index.html'), 'utf8'))![1]!;
}
const proxy = await startProxy(upstream, Number(flag('port') ?? 4395 + 20));
try {
  for (const name of browsers) {
    const browser = await TYPES[name]!.launch();
    try {
      if (passes.includes('start')) await start(browser, name, proxy);
      if (passes.includes('fails')) await fails(browser, name, proxy);
      if (passes.includes('beside')) await beside(browser, name, proxy, `/assets/${chunk}`);
      if (passes.includes('again')) await again(browser, name, proxy);
    } finally {
      await browser.close();
    }
  }
} finally {
  proxy.close();
}
