// How a written file leaves DuckDB, tried below the app, by hand: the
// routes an export could take at the pinned DuckDB-Wasm, under the lockdown,
// before any of it is built. Through `?bench`'s bridge for every query, in a
// page that opened the file as a visitor's; what the bridge couldn't do when
// this was written (its four calls then; `dropFile` and `readFile` came of
// it) is sent to DuckDB's worker as DuckDB-Wasm's own messages by an init
// script (`hookWorker`: the worker caught as the engine starts it, each
// message answered by its id).
//
// The routes, each a `COPY (SELECT …) TO 'tycho/<name>' (FORMAT …)`:
//
// - `buffer`: the file written to DuckDB-Wasm's own file system (its wasm
//   heap), read out whole (`COPY_FILE_TO_BUFFER`), and dropped (`DROP_FILE`).
// - `opfs`: a file of the origin's private file system, its handle
//   registered under the lockdown's directory (`REGISTER_FILE_HANDLE`,
//   `BROWSER_FSACCESS`), written by the `COPY`, dropped (which closes the
//   worker's handle), then read by the page as a `File`. Written with
//   `USE_TMP_FILE false` (`copySql`; `--tmp-file` is its control).
// - `opfs-name`: the same file registered by DuckDB-Wasm's own `opfs://`
//   name (`REGISTER_OPFS_FILE_NAME`), which isn't under `tycho/`.
// - `rows`: no file: the rows read in ranges through `query`, as a page
//   read is, priced as the route that adds no call (the CSV writer it would
//   need isn't written; the time is the reads' alone).
//
// The visitor's picked file (`showSaveFilePicker`) can't be scripted: a
// headless browser has no dialog. Its answer is DuckDB-Wasm's source
// (`prepareFileHandleAsync` asks the handle for `createSyncAccessHandle`,
// which only a file of the origin's private file system has).
//
// Passes (`--only`):
//
// - `routes` (the default): each route and format once, on a small write:
//   whether it writes, where the bytes are (DuckDB's files, its counted
//   memory by tag, the worker's heap), how they reach the page, that the
//   file read back holds the rows, and what is left after the drop.
// - `sizes`: one fresh page a case: a route and format at each of `--mb`
//   megabytes written from each of `--files`: the write's seconds, DuckDB's
//   counted memory and the worker's heap polled through it, the file's size
//   as it grows (whether a write's progress can be known), the hand-over's
//   seconds, and how it ends (saved, an error of the query, a stopped
//   worker, the page gone, no answer in 30 minutes).
// - `stop`: a write canceled midway, and what is left: the file, DuckDB's
//   memory, the storage's entry.
// - `left`: a page closed mid-write to the origin's storage, and what the
//   next page finds there.
// - `written`: each format written from the odd values (`ODD`), the sample,
//   a header that starts with a byte-order mark, and a view with no rows,
//   and saved to `--out-dir`, to be opened on native DuckDB.
//
// It judges nothing but that a file read back holds the rows asked. Each
// line goes to `results/raw/` too (gitignored). Chromium by default;
// `--browsers chromium,firefox,webkit`. `--persistent` runs each browser on
// a profile on disk (a Playwright context is otherwise a private window's),
// each in a temp directory of its own, listed at the end and left there.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/export-routes.ts [url] [--only routes,sizes,stop,left,written] [--out-dir <directory>]
//   [--browsers …] [--files gcat,x3,x27,fixture,x6csv] [--formats csv,parquet]
//   [--routes buffer,opfs,opfs-name,rows] [--mb 10,50,100,…] [--every ms]
//   [--parquet "<COPY options>"] [--options "<COPY options, both formats>"] [--tmp-file] [--persistent]
// (through `just`, an option's value with a space in it is split: call node)

import { appendFileSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page, type Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { MEMORY_SQL, MIB } from './duckdb-side.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const TIMEOUT = 120_000;
const LONG = 1_800_000;
const MB = 1_000_000;
const every = Number(flag('every') ?? 250);
const passes = list('only') ?? ['routes'];
const browsers = list('browsers') ?? ['chromium'];
const formats = (list('formats') ?? ['csv', 'parquet']) as Format[];
const routes = (list('routes') ?? ['buffer', 'opfs', 'opfs-name', 'rows']) as Route[];
const megabytes = (list('mb') ?? ['10', '50', '100', '200']).map(Number);
const parquetOptions = flag('parquet') ?? 'COMPRESSION zstd';
/** `COPY` options added to both formats (`--options "USE_TMP_FILE false"`). */
const copyOptions = flag('options') ?? '';
const persistent = process.argv.includes('--persistent');
const tmpFile = process.argv.includes('--tmp-file');
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
const FILES: Record<string, string> = {
  gcat: join(DATA, 'gcat.parquet'),
  x3: join(DATA, 'drop/asteroids-x3.parquet'),
  x27: join(DATA, 'drop/asteroids-x27.parquet'),
  fixture: join(DATA, 'fixtures/asteroids.csv'),
  x6csv: join(DATA, 'drop/asteroids-x6.csv'),
};
const files = list('files') ?? ['gcat'];
for (const [what, given, known] of [
  ['--browsers', browsers, Object.keys(BROWSERS)],
  ['--files', files, Object.keys(FILES)],
  ['--formats', formats, ['csv', 'parquet']],
  ['--routes', routes, ['buffer', 'opfs', 'opfs-name', 'rows']],
  ['--only', passes, ['routes', 'sizes', 'stop', 'left', 'written']],
] as const) {
  const bad = given.filter((name) => !(known as readonly string[]).includes(name));
  if (bad.length) {
    console.error(`${what} takes ${known.join(', ')}; got ${bad.join(', ')}`);
    process.exit(2);
  }
}
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `export-routes-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(join(import.meta.dirname, 'results/raw'), { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);
const COUNTED = `coalesce((${MEMORY_SQL}), 0)`;
const TAGS = "SELECT coalesce(string_agg(tag || '=' || memory_usage_bytes, ',' ORDER BY tag), '') FROM duckdb_memory() WHERE memory_usage_bytes > 0";

type Format = 'csv' | 'parquet';
type Route = 'buffer' | 'opfs' | 'opfs-name' | 'rows';
type Bridge = {
  query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
  registerFile(name: string, source: File | string): Promise<unknown>;
  cancel(id: number): void;
};
interface Raw {
  type?: string;
  error?: string;
  ms: number;
  /** A buffer's length (the buffer kept in `__exportHeld`), or the answer as JSON. */
  bytes?: number;
  data?: unknown;
}
interface Copy {
  done: boolean;
  ms: number;
  error: string | null;
}
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __tychoView?: { source: { name: string } } | null;
  __tychoWorkbench?: { ingest?: string | null };
  __exportLog?: { files: string[]; creates: string[] };
  __exportWorkers?: globalThis.Worker[];
  __exportRaw?: (type: string, data: unknown) => Promise<Raw>;
  __exportHeld?: Uint8Array | null;
  __exportHandles?: Record<string, FileSystemFileHandle>;
  __exportCopy?: Copy;
};
type WorkerGlobal = {
  DUCKDB_RUNTIME?: { openFile: (mod: { HEAPU8: Uint8Array }, ...rest: unknown[]) => number; _files?: Map<string, { getSize?: () => number }> };
  __exportModule?: { HEAPU8: Uint8Array };
  /** Each of the runtime's file calls since it was last taken: how many, and the bytes its writes and reads moved. */
  __exportCalls?: Record<string, { calls: number; bytes: number }>;
};

/** In place before the app: DuckDB's worker caught as the engine starts it
 *  (the blob one), `__exportRaw` to send it one of DuckDB-Wasm's own
 *  messages and take its answer, and the app's registrations and CSV
 *  chunks logged from its bridge. */
function hookWorker(): void {
  const g = globalThis as unknown as CheckGlobal;
  g.__exportWorkers = [];
  g.__exportHandles = {};
  g.__exportLog = { files: [], creates: [] };
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(script: string | URL, options?: WorkerOptions) {
      super(script, options);
      if (String(script).startsWith('blob:')) g.__exportWorkers!.push(this);
    }
  };
  // Past any id DuckDB-Wasm's own bindings count up to.
  let next = 2 ** 40;
  g.__exportRaw = (type, data) =>
    new Promise((resolve) => {
      const worker = g.__exportWorkers!.at(-1);
      if (!worker) return resolve({ error: "DuckDB's worker wasn't caught", ms: 0 });
      const id = next++;
      const start = performance.now();
      // wait: deadline
      const timer = setTimeout(() => {
        worker.removeEventListener('message', on);
        resolve({ error: 'no answer in 10 minutes', ms: performance.now() - start });
      }, 600_000);
      const on = (event: MessageEvent) => {
        const answer = event.data as { requestId?: number; type?: string; data?: unknown } | null;
        if (!answer || answer.requestId !== id) return;
        clearTimeout(timer);
        worker.removeEventListener('message', on);
        const ms = performance.now() - start;
        if (answer.type === 'ERROR') {
          const error = answer.data as { message?: string } | string;
          resolve({ error: typeof error === 'string' ? error : (error?.message ?? 'an error'), ms });
        } else if (answer.data instanceof Uint8Array) {
          g.__exportHeld = answer.data;
          resolve({ type: answer.type, ms, bytes: answer.data.byteLength });
        } else {
          resolve({ type: answer.type, ms, data: answer.data });
        }
      };
      worker.addEventListener('message', on);
      worker.postMessage({ messageId: id, type, data });
    });
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query, registerFile } = given;
      given.query = (...args) => {
        if (args[1] < 900_000 && /^CREATE TABLE tycho_csv\./.test(args[0])) g.__exportLog!.creates.push(args[0]);
        return query.apply(given, args);
      };
      given.registerFile = (name, source) => {
        g.__exportLog!.files.push(name);
        return registerFile.call(given, name, source);
      };
      bridge = given;
    },
  });
}

let nextId = 980_000;
interface Sent {
  ms: number;
  error: string | null;
  bytes: number;
}
const send = (page: Page, sql: string, background = false): Promise<Sent> =>
  page.evaluate(
    ([sql, id, background]) => {
      const start = performance.now();
      return (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number, { background: background as boolean }).then(
        (bytes) => ({ ms: performance.now() - start, error: null, bytes: bytes.byteLength }),
        (error: unknown) => ({ ms: performance.now() - start, error: error instanceof Error ? error.message : String(error), bytes: 0 }),
      );
    },
    [sql, nextId++, background] as const,
  );
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow); else the query's own error. */
async function read(page: Page, sql: string): Promise<{ value: string } | { error: string }> {
  const { error } = await send(page, `SELECT error('export-value:' || coalesce((${sql})::VARCHAR, '') || ':export-end')`);
  const value = error?.match(/export-value:([\s\S]*?):export-end/)?.[1];
  return value === undefined ? { error: error ?? 'it answered' } : { value };
}
const must = async (page: Page, sql: string) => {
  const answer = await read(page, sql);
  if ('error' in answer) throw new Error(`couldn't read: ${answer.error.slice(0, 300)}`);
  return answer.value;
};
const counted = async (page: Page) => Number(await must(page, `SELECT ${COUNTED}`)) / MIB;
const raw = (page: Page, type: string, data: unknown): Promise<Raw> => page.evaluate(([type, data]) => (globalThis as CheckGlobal).__exportRaw!(type as string, data), [type, data] as const);
const line1 = (text: string | null | undefined) => (text ?? '').split('\n').find((line) => line.trim())?.trim().slice(0, 220) ?? '';
const f = (n: number | null | undefined, digits = 0) => (n == null || Number.isNaN(n) ? '–' : n.toFixed(digits));

/** `parts` as one `UNION ALL`, as the engine's `sql::union_all` writes it. */
function unionAll(parts: string[]): string {
  const tree = (runs: string[][]): string => {
    if (runs.length === 1) return runs[0]!.join(' UNION ALL ');
    const split = Math.ceil(runs.length / 2);
    const [left, right] = [runs.slice(0, split), runs.slice(split)];
    const l = left.length === 1 ? left[0]!.join(' UNION ALL ') : `SELECT * FROM (${tree(left)})`;
    return `${l} UNION ALL SELECT * FROM (${tree(right)})`;
  };
  if (parts.length <= 16) return parts.join(' UNION ALL ');
  return tree(Array.from({ length: Math.ceil(parts.length / 16) }, (_, i) => parts.slice(i * 16, i * 16 + 16)));
}

async function duckdbWorker(page: Page): Promise<Worker> {
  for (const worker of page.workers()) {
    if (await worker.evaluate(() => typeof (globalThis as WorkerGlobal).DUCKDB_RUNTIME === 'object').catch(() => false)) return worker;
  }
  throw new Error("DuckDB's worker wasn't found");
}
/** The worker's wasm heap, in MiB: its module caught from the runtime's
 *  `openFile` (every file's open, the export's own included). */
const heapMib = (worker: Worker) =>
  worker
    .evaluate(() => (globalThis as WorkerGlobal).__exportModule?.HEAPU8.buffer.byteLength ?? null)
    .then((bytes) => (bytes === null ? null : bytes / (1 << 20)))
    .catch(() => null);

/** Each `--persistent` profile's directory: said at the end, never deleted here. */
const profiles: string[] = [];

interface Opened {
  context: BrowserContext;
  page: Page;
  worker: Worker;
  /** The file's rows as a relation: the Parquet file by its registered
   *  name, a CSV as the union of its chunk tables. */
  rows: string;
  /** The same for a range of the file's row numbers, or null for a CSV. */
  range: ((from: number, to: number) => string) | null;
  seconds: number;
  crashed: () => boolean;
  close: () => Promise<void>;
}
/** `path` opened as a visitor's, in a page of its own. */
async function open(type: BrowserType, path: string): Promise<Opened> {
  const viewport = { width: 1440, height: 900 };
  let context: BrowserContext;
  let close: () => Promise<void>;
  if (persistent) {
    const profile = mkdtempSync(join(tmpdir(), 'tycho-export-'));
    profiles.push(profile);
    context = await type.launchPersistentContext(profile, { viewport });
    close = () => context.close();
  } else {
    const browser = await type.launch();
    context = await browser.newContext({ viewport });
    close = () => browser.close();
  }
  await context.addInitScript(hookWorker);
  const page = context.pages()[0] ?? (await context.newPage());
  let crashed = false;
  page.on('crash', () => (crashed = true));
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const worker = await duckdbWorker(page);
  await worker.evaluate(() => {
    const g = globalThis as WorkerGlobal;
    const runtime = g.DUCKDB_RUNTIME!;
    const opened = runtime.openFile;
    runtime.openFile = function (mod, ...rest) {
      g.__exportModule ??= mod;
      return opened.call(this, mod, ...rest);
    };
    // Every file call DuckDB makes of the runtime, counted by its name.
    g.__exportCalls = {};
    const calls = runtime as unknown as Record<string, unknown>;
    for (const key of Object.keys(calls)) {
      const call = calls[key];
      if (typeof call !== 'function' || !/File|Directory|glob/i.test(key) || key === 'getFileInfo') continue;
      calls[key] = function (this: unknown, ...args: unknown[]) {
        const answer = (call as (...args: unknown[]) => unknown).apply(this, args);
        const entry = (g.__exportCalls![key] ??= { calls: 0, bytes: 0 });
        entry.calls += 1;
        if ((key === 'writeFile' || key === 'readFile') && typeof answer === 'number') entry.bytes += answer;
        return answer;
      };
    }
  });
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  const start = Date.now();
  await chooser.setFiles(path);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(path), { timeout: TIMEOUT });
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoWorkbench?.ingest !== 'loading', null, { timeout: LONG, polling: 250 });
  const seconds = (Date.now() - start) / 1000;
  // wait: to convert (the export log holding the open's entries)
  await page.waitForTimeout(1500);
  const log = await page.evaluate(() => (globalThis as CheckGlobal).__exportLog!);
  let rows: string;
  let range: Opened['range'] = null;
  if (path.endsWith('.parquet')) {
    const name = log.files.findLast((file) => file.endsWith('.parquet'));
    if (!name) throw new Error("the Parquet file's registered name wasn't logged");
    rows = `read_parquet('${name}')`;
    range = (from, to) => `SELECT * EXCLUDE (file_row_number) FROM read_parquet('${name}', file_row_number = true) WHERE file_row_number >= ${from} AND file_row_number < ${to}`;
  } else {
    const tables = [...new Set(log.creates.map((sql) => sql.match(/^CREATE TABLE (\S+) AS /)![1]!))];
    if (!tables.length) throw new Error("the CSV's chunk tables weren't logged");
    rows = `(${unionAll(tables.map((table) => `SELECT * FROM ${table}`))})`;
  }
  return { context, page, worker, rows, range, seconds, crashed: () => crashed, close };
}

/** The runtime's file calls since the last ask, as text. */
const takeCalls = (worker: Worker) =>
  worker
    .evaluate(() => {
      const g = globalThis as WorkerGlobal;
      const calls = g.__exportCalls ?? {};
      g.__exportCalls = {};
      return Object.entries(calls)
        .map(([name, { calls, bytes }]) => `${name}×${calls}${bytes ? ` (${bytes} bytes)` : ''}`)
        .join(', ');
    })
    .catch(() => '');

let fileNumber = 0;
/** `direct` writes with `USE_TMP_FILE false`: DuckDB otherwise writes a
 *  file that exists (a registered handle does) to a temp file in its heap
 *  and moves it over the name, which DuckDB-Wasm's runtime answers by
 *  renaming its own entry: the storage's file is left empty and the `COPY`
 *  says nothing. `--tmp-file` leaves it on, the control. */
const copySql = (rows: string, limit: number | null, name: string, format: Format, direct = false) =>
  `COPY (SELECT * FROM ${rows}${limit === null ? '' : ` LIMIT ${limit}`}) TO '${name}' (FORMAT ${format}${format === 'parquet' && parquetOptions ? `, ${parquetOptions}` : ''}${direct && !tmpFile ? ', USE_TMP_FILE false' : ''}${copyOptions ? `, ${copyOptions}` : ''})`;
const readBack = (name: string, format: Format) => (format === 'csv' ? `read_csv('${name}')` : `read_parquet('${name}')`);

/** The storage's file for a route: made in the page, its handle kept, and
 *  given to DuckDB's worker under `name`. */
async function stage(page: Page, route: Route, name: string, entry: string): Promise<Raw> {
  if (route === 'opfs') {
    return page.evaluate(
      async ([name, entry]) => {
        const g = globalThis as CheckGlobal;
        try {
          const root = await navigator.storage.getDirectory();
          const handle = await root.getFileHandle(entry!, { create: true });
          g.__exportHandles![name!] = handle;
          // 3: DuckDB-Wasm's `DuckDBDataProtocol.BROWSER_FSACCESS`.
          return await g.__exportRaw!('REGISTER_FILE_HANDLE', [name, handle, 3, true]);
        } catch (error) {
          return { error: `${(error as Error).name}: ${(error as Error).message}`, ms: 0 };
        }
      },
      [name, entry] as const,
    );
  }
  if (route === 'opfs-name') {
    const registered = await raw(page, 'REGISTER_OPFS_FILE_NAME', [name]);
    // DuckDB-Wasm made the file; the page's own handle to it, to read it by.
    await page.evaluate(
      async ([name, entry]) => {
        const root = await navigator.storage.getDirectory();
        (globalThis as CheckGlobal).__exportHandles![name!] = await root.getFileHandle(entry!);
      },
      [name, entry] as const,
    ).catch(() => {});
    return registered;
  }
  return { ms: 0 };
}

/** The staged file as the page reads it once DuckDB let go: its size, and
 *  (with `into`) registered through the bridge under that name to be read
 *  back. The buffer route's bytes are the ones `COPY_FILE_TO_BUFFER` left. */
async function taken(page: Page, route: Route, name: string, into: string | null): Promise<{ bytes: number | null; error: string | null; ms: number }> {
  return page.evaluate(
    async ([route, name, into]) => {
      const g = globalThis as CheckGlobal;
      const start = performance.now();
      try {
        let file: File;
        if (route === 'buffer') {
          if (!g.__exportHeld) return { bytes: null, error: 'no buffer was handed over', ms: 0 };
          file = new File([g.__exportHeld as BlobPart], 'export');
          g.__exportHeld = null;
        } else {
          const handle = g.__exportHandles![name!];
          if (!handle) return { bytes: null, error: 'no handle was kept', ms: 0 };
          file = await handle.getFile();
        }
        if (into) await g.__tychoBridge!.registerFile(into, file);
        return { bytes: file.size, error: null, ms: performance.now() - start };
      } catch (error) {
        return { bytes: null, error: `${(error as Error).name}: ${(error as Error).message}`, ms: performance.now() - start };
      }
    },
    [route, name, into] as const,
  );
}

/** What the origin's private file system holds, and its quota. */
const storage = (page: Page) =>
  page.evaluate(async () => {
    const entries: string[] = [];
    let error: string | null = null;
    try {
      const root = await navigator.storage.getDirectory();
      for await (const [name, handle] of (root as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) {
        const size = handle.kind === 'file' ? (await (handle as FileSystemFileHandle).getFile()).size : null;
        entries.push(`${name}${size === null ? '/' : ` ${size}`}`);
      }
    } catch (e) {
      error = `${(e as Error).name}: ${(e as Error).message}`;
    }
    const estimate = await navigator.storage.estimate().catch(() => null);
    const persisted = await navigator.storage.persisted?.().catch(() => null);
    return { entries, error, quota: estimate?.quota ?? null, usage: estimate?.usage ?? null, persisted: persisted ?? null };
  });
const removeEntry = (page: Page, entry: string) =>
  page.evaluate(
    (entry) =>
      navigator.storage
        .getDirectory()
        .then((root) => root.removeEntry(entry))
        .then(
          () => null,
          (error: Error) => `${error.name}: ${error.message}`,
        ),
    entry,
  );

/** The file's size as it is being written, by the route: DuckDB's own file
 *  by its glob, the storage's by the worker's handle and by the page's. */
async function sizeNow(opened: Opened, route: Route, name: string): Promise<{ glob: number | null; handle: number | null; page: number | null }> {
  const { page, worker } = opened;
  if (route === 'buffer') {
    const infos = await raw(page, 'GLOB_FILE_INFOS', name);
    const info = (infos.data as { fileSize?: number }[] | undefined)?.[0];
    return { glob: info?.fileSize ?? null, handle: null, page: null };
  }
  const handle = await worker.evaluate((name) => (globalThis as WorkerGlobal).DUCKDB_RUNTIME?._files?.get(name)?.getSize?.() ?? null, name).catch(() => null);
  const seen = await page
    .evaluate(
      (name) =>
        (globalThis as CheckGlobal).__exportHandles![name]
          ?.getFile()
          .then((file) => file.size)
          .catch(() => null) ?? null,
      name,
    )
    .catch(() => null);
  return { glob: null, handle, page: seen };
}

interface Written {
  copy: Copy;
  /** DuckDB's counted memory and the worker's heap: before, the highest polled, and after. */
  counted: { before: number; peak: number; after: number };
  heap: { before: number | null; peak: number | null; after: number | null };
  /** The file's sizes polled while it was written: how many readings, how
   *  many of them grew, and the last. */
  growth: { readings: number; grew: number; last: number | null; by: 'glob' | 'handle' | 'page' | null; pageReadings: number; pageGrew: number };
  ended: 'answered' | 'crashed' | 'closed' | 'no answer';
}
/** Sends the `COPY` in the background lane, as a build is sent, and polls
 *  beside it. `midway`, if given, is called once the file has grown.
 *  Without `poll`, nothing is asked of DuckDB beside the write (its file
 *  calls are then the `COPY`'s alone), and the peaks are the ends'. */
async function write(opened: Opened, sql: string, route: Route, name: string, midway?: (id: number) => Promise<void>, poll = true): Promise<Written> {
  const { page, worker } = opened;
  const before = { counted: await counted(page), heap: await heapMib(worker) };
  const id = nextId++;
  await page.evaluate(
    ([sql, id]) => {
      const g = globalThis as CheckGlobal;
      const start = performance.now();
      g.__exportCopy = { done: false, ms: 0, error: null };
      void g.__tychoBridge!.query(sql as string, id as number, { background: true }).then(
        () => (g.__exportCopy = { done: true, ms: performance.now() - start, error: null }),
        (error: unknown) => (g.__exportCopy = { done: true, ms: performance.now() - start, error: error instanceof Error ? error.message : String(error) }),
      );
    },
    [sql, id] as const,
  );
  let peakCounted = before.counted;
  let peakHeap = before.heap;
  const sizes: number[] = [];
  /** The storage's file as the page's own handle reads it, with no call to the worker. */
  const pageSizes: number[] = [];
  let by: Written['growth']['by'] = null;
  let called = false;
  let copy: Copy | null = null;
  const started = Date.now();
  for (;;) {
    if (opened.crashed() || page.isClosed()) break;
    copy = await page.evaluate(() => (globalThis as CheckGlobal).__exportCopy!).catch(() => null);
    if (copy?.done || Date.now() - started > LONG) break;
    if (!poll) {
      // wait: poll
      await new Promise((resolve) => setTimeout(resolve, 20));
      continue;
    }
    // wait: deadline
    const now = await Promise.race([counted(page).catch(() => null), new Promise<null>((resolve) => setTimeout(() => resolve(null), 5000))]);
    if (now !== null) peakCounted = Math.max(peakCounted, now);
    const heap = await heapMib(worker);
    if (heap !== null) peakHeap = Math.max(peakHeap ?? 0, heap);
    const size = await sizeNow(opened, route, name).catch(() => null);
    const reading = size?.glob ?? size?.handle ?? size?.page ?? null;
    if (size?.page != null) pageSizes.push(size.page);
    if (reading !== null) {
      by = size!.glob !== null ? 'glob' : size!.handle !== null ? 'handle' : 'page';
      sizes.push(reading);
    }
    if (midway && !called && (reading ?? 0) > 0) {
      called = true;
      await midway(id);
    }
    // wait: poll
    await new Promise((resolve) => setTimeout(resolve, every));
  }
  const ended: Written['ended'] = opened.crashed() ? 'crashed' : page.isClosed() ? 'closed' : copy?.done ? 'answered' : 'no answer';
  const gone = ended === 'crashed' || ended === 'closed';
  const heapAfter = gone ? null : await heapMib(worker);
  if (heapAfter !== null) peakHeap = Math.max(peakHeap ?? 0, heapAfter);
  // A write still out holds the lane: nothing more is asked of DuckDB.
  const after = gone || ended === 'no answer' || (copy?.error && /EngineStopped|stopped/i.test(copy.error)) ? Number.NaN : await counted(page).catch(() => Number.NaN);
  if (!Number.isNaN(after)) peakCounted = Math.max(peakCounted, after);
  return {
    copy: copy?.done ? copy : { done: false, ms: Date.now() - started, error: ended === 'crashed' ? 'the page crashed' : ended === 'closed' ? 'the page was closed' : `no answer in ${LONG / 60_000} minutes` },
    counted: { before: before.counted, peak: peakCounted, after },
    heap: { before: before.heap, peak: peakHeap, after: heapAfter },
    growth: { readings: sizes.length, grew: sizes.filter((size, i) => i > 0 && size > sizes[i - 1]!).length, last: sizes.at(-1) ?? null, by, pageReadings: pageSizes.length, pageGrew: pageSizes.filter((size, i) => i > 0 && size > pageSizes[i - 1]!).length },
    ended,
  };
}

/** One route and format, start to end: staged, written, handed over, read
 *  back, dropped. Returns what happened at each step. */
async function export1(opened: Opened, route: Exclude<Route, 'rows'>, format: Format, limit: number | null, verify: boolean) {
  const { page, worker } = opened;
  const n = ++fileNumber;
  const entry = `tycho-export-${n}.${format}`;
  const name = route === 'opfs-name' ? `opfs://${entry}` : `tycho/export-${n}.${format}`;
  const steps: Record<string, unknown> = { route, format, name };
  const staged = await stage(page, route, name, entry);
  if (staged.error) return { ...steps, staged: line1(staged.error), outcome: 'not staged' };
  const tagsBefore = verify ? await must(page, TAGS) : null;
  await takeCalls(worker);
  const written = await write(opened, copySql(opened.rows, limit, name, format, route !== 'buffer'), route, name, undefined, !verify);
  steps.calls = await takeCalls(worker);
  Object.assign(steps, {
    writeSeconds: written.copy.ms / 1000,
    countedBefore: written.counted.before,
    countedPeak: written.counted.peak,
    countedAfterWrite: written.counted.after,
    heapBefore: written.heap.before,
    heapPeak: written.heap.peak,
    growth: written.growth,
  });
  if (written.ended === 'crashed') return { ...steps, outcome: 'the page crashed' };
  // Still writing: nothing is dropped or read under it, and the page is closed with it.
  if (written.ended === 'no answer') return { ...steps, error: written.copy.error, outcome: 'no answer' };
  /** The storage's entry removed, on every way out past the write. */
  const unstage = async () => {
    if (route === 'buffer') return;
    const removed = await removeEntry(page, entry).catch((error: unknown) => String(error));
    if (removed) steps.removeError = removed;
  };
  if (written.copy.error) {
    const stopped = /EngineStopped/.test(written.copy.error) || /worker.*stopped/i.test(written.copy.error);
    if (!stopped) {
      await raw(page, 'DROP_FILE', name);
      await unstage();
    }
    return { ...steps, error: line1(written.copy.error), outcome: stopped ? 'a stopped worker' : 'an error of the query' };
  }
  if (verify) {
    const infos = await raw(page, 'GLOB_FILE_INFOS', name);
    steps.fileInfo = infos.error ? line1(infos.error) : infos.data;
    const beside = await raw(page, 'GLOB_FILE_INFOS', 'tycho/*export*');
    steps.beside = ((beside.data as { fileName: string; fileSize?: number }[] | null) ?? []).map((file) => `${file.fileName} ${file.fileSize ?? '?'}`);
    steps.tagsBefore = tagsBefore;
    steps.tagsHeld = await must(page, TAGS);
  }
  // The hand-over.
  let handMs = 0;
  if (route === 'buffer') {
    const buffer = await raw(page, 'COPY_FILE_TO_BUFFER', name);
    if (buffer.error) {
      await raw(page, 'DROP_FILE', name);
      return { ...steps, error: line1(buffer.error), outcome: opened.crashed() ? 'the page crashed' : 'the hand-over failed' };
    }
    handMs += buffer.ms;
    steps.heapAfterCopyOut = await heapMib(worker);
  }
  const dropped = await raw(page, 'DROP_FILE', name);
  handMs += dropped.ms;
  if (dropped.error) steps.dropError = line1(dropped.error);
  const back = `tycho/back-${n}.${format}`;
  const file = await taken(page, route, name, verify ? back : null);
  handMs += file.ms;
  Object.assign(steps, { handSeconds: handMs / 1000, bytes: file.bytes, heapAfter: await heapMib(worker), countedAfter: await counted(page).catch(() => null) });
  if (file.error) {
    await unstage();
    return { ...steps, error: line1(file.error), outcome: 'the hand-over failed' };
  }
  if (verify) {
    const expected = await must(page, `SELECT count(*) FROM (SELECT * FROM ${opened.rows}${limit === null ? '' : ` LIMIT ${limit}`})`);
    const got = await read(page, `SELECT count(*) FROM ${readBack(back, format)}`);
    steps.rows = Number(expected);
    steps.readBack = 'value' in got ? Number(got.value) : line1(got.error);
    steps.tagsAfter = await must(page, TAGS);
    const left = await raw(page, 'GLOB_FILE_INFOS', name);
    steps.leftInDuckdb = left.error ? line1(left.error) : ((left.data as unknown[] | null)?.length ?? 0);
  }
  await unstage();
  return { ...steps, outcome: verify && steps.readBack !== steps.rows ? 'read back short' : 'saved' };
}

let failures = 0;
const say = (browser: string, text: string) => console.log(`${browser.padEnd(9)}${text}`);

async function routesPass(name: string, type: BrowserType): Promise<void> {
  const opened = await open(type, FILES.gcat!);
  try {
    const { page } = opened;
    const store = await storage(page);
    record({ pass: 'routes', browser: name, storage: store, persistent });
    say(name, `storage: ${store.error ?? `quota ${f((store.quota ?? 0) / MIB)} MiB, usage ${f((store.usage ?? 0) / MIB, 1)} MiB, persisted ${store.persisted}, entries ${store.entries.length}`}`);
    for (const route of routes) {
      for (const format of formats) {
        if (route === 'rows') {
          if (format !== formats[0]) continue;
          const total = Number(await must(page, `SELECT count(*) FROM ${opened.rows}`));
          const size = 65_536;
          let ms = 0;
          let bytes = 0;
          let error: string | null = null;
          for (let from = 0; from < total && !error; from += size) {
            const answer = await send(page, opened.range!(from, from + size));
            ms += answer.ms;
            bytes += answer.bytes;
            error = answer.error;
          }
          record({ pass: 'routes', browser: name, route, rows: total, seconds: ms / 1000, arrowBytes: bytes, error });
          say(name, `rows     –        ${error ? `error: ${line1(error)}` : `${total} rows read in ranges of ${size}: ${f(ms / 1000, 2)} s, ${f(bytes / MB, 1)} MB of Arrow (no file written)`}`);
          continue;
        }
        const result = await export1(opened, route, format, null, true);
        record({ pass: 'routes', browser: name, ...result });
        const r = result as Record<string, unknown>;
        if (r.outcome === 'read back short') failures++;
        say(
          name,
          `${route.padEnd(9)}${format.padEnd(9)}${r.outcome}` +
            (r.staged ? `: ${r.staged}` : '') +
            (r.error ? `: ${r.error}` : '') +
            (r.bytes != null
              ? `: ${f((r.bytes as number) / MB, 2)} MB, ${r.rows} rows, read back ${r.readBack}; write ${f(r.writeSeconds as number, 2)} s, hand-over ${f(r.handSeconds as number, 3)} s; heap ${f(r.heapBefore as number)} → ${f(r.heapPeak as number)} → ${f(r.heapAfter as number)} MiB; left in DuckDB ${r.leftInDuckdb}`
              : ''),
        );
        if (r.fileInfo) say(name, `         file: ${JSON.stringify(r.fileInfo).slice(0, 300)}`);
        if (r.calls) say(name, `         the runtime's file calls in the write: ${r.calls}`);
        if (r.beside) say(name, `         DuckDB's files then: ${(r.beside as string[]).join(', ')}`);
        if (r.tagsHeld) say(name, `         counted while held: ${r.tagsHeld}  (before: ${r.tagsBefore}; after: ${r.tagsAfter})`);
        if (r.dropError || r.removeError) say(name, `         drop: ${r.dropError ?? 'ok'}; remove: ${r.removeError ?? 'ok'}`);
      }
    }
    const after = await storage(page);
    say(name, `storage after: ${after.error ?? `${after.entries.length} entries${after.entries.length ? ` (${after.entries.join(', ')})` : ''}`}`);
  } finally {
    await opened.close();
  }
}

/** The rows of `opened`'s file that write about `mb` megabytes as `format`:
 *  from a sample's bytes a row. */
async function rowsFor(opened: Opened, format: Format, mb: number): Promise<{ limit: number; total: number; whole: boolean }> {
  const { page } = opened;
  const total = Number(await must(page, `SELECT count(*) FROM ${opened.rows}`));
  const sample = Math.min(total, 100_000);
  const name = `tycho/sample-${++fileNumber}.${format}`;
  const wrote = await send(page, copySql(opened.rows, sample, name, format));
  if (wrote.error) throw new Error(`the sample's write failed: ${line1(wrote.error)}`);
  const buffer = await raw(page, 'COPY_FILE_TO_BUFFER', name);
  await raw(page, 'DROP_FILE', name);
  await page.evaluate(() => void ((globalThis as CheckGlobal).__exportHeld = null));
  if (buffer.error || !buffer.bytes) throw new Error(`the sample's hand-over failed: ${line1(buffer.error)}`);
  const limit = Math.round((mb * MB) / (buffer.bytes / sample));
  return { limit: Math.min(limit, total), total, whole: limit >= total };
}

async function sizesPass(name: string, type: BrowserType): Promise<void> {
  for (const file of files) {
    for (const format of formats) {
      for (const route of routes) {
        if (route === 'rows' || route === 'opfs-name') continue;
        for (const mb of megabytes) {
          let opened: Opened | null = null;
          try {
            opened = await open(type, FILES[file]!);
            const heldBefore = await counted(opened.page);
            const { limit, total, whole } = await rowsFor(opened, format, mb);
            const result = (await export1(opened, route, format, limit, false)) as Record<string, unknown>;
            record({ pass: 'sizes', browser: name, file, mb, limit, total, openSeconds: opened.seconds, held: heldBefore, ...result });
            const growth = result.growth as Written['growth'] | undefined;
            say(
              name,
              `${file.padEnd(8)}${format.padEnd(8)}${route.padEnd(7)}${String(mb).padStart(5)} MB asked${whole ? ' (the whole file)' : ''}: ${result.outcome}` +
                (result.error ? `: ${result.error}` : '') +
                `; ${limit} rows` +
                (result.bytes != null ? `, ${f((result.bytes as number) / MB, 1)} MB` : '') +
                `; write ${f(result.writeSeconds as number, 1)} s, hand-over ${f(result.handSeconds as number, 2)} s` +
                `; counted ${f(result.countedBefore as number)} → ${f(result.countedPeak as number)} MiB` +
                `; heap ${f(result.heapBefore as number)} → ${f(result.heapPeak as number)} → ${f(result.heapAfter as number)} MiB` +
                (growth ? `; size seen growing ${growth.grew} of ${growth.readings} readings (${growth.by ?? 'none'})${growth.pageReadings ? `, by the page's own handle ${growth.pageGrew} of ${growth.pageReadings}` : ''}` : ''),
            );
            // Past the first failure of a route, the larger sizes fail the same way.
            if (result.outcome !== 'saved') break;
          } catch (error) {
            failures++;
            record({ pass: 'sizes', browser: name, file, format, route, mb, error: String(error) });
            say(name, `${file.padEnd(8)}${format.padEnd(8)}${route.padEnd(7)}${String(mb).padStart(5)} MB asked: the run failed: ${line1(String(error))}`);
            break;
          } finally {
            await opened?.close().catch(() => {});
          }
        }
      }
    }
  }
}

async function stopPass(name: string, type: BrowserType): Promise<void> {
  for (const file of files) {
    for (const format of formats) {
      for (const route of routes) {
        if (route === 'rows' || route === 'opfs-name') continue;
        const opened = await open(type, FILES[file]!);
        try {
          const { page } = opened;
          const n = ++fileNumber;
          const entry = `tycho-export-${n}.${format}`;
          const target = `tycho/export-${n}.${format}`;
          const staged = await stage(page, route, target, entry);
          if (staged.error) {
            say(name, `${file.padEnd(8)}${format.padEnd(8)}${route.padEnd(7)}not staged: ${line1(staged.error)}`);
            continue;
          }
          let canceledAt: number | null = null;
          const written = await write(opened, copySql(opened.rows, null, target, format, route !== 'buffer'), route, target, async (id) => {
            canceledAt = Date.now();
            await page.evaluate((id) => (globalThis as CheckGlobal).__tychoBridge!.cancel(id), id);
          });
          const left = await raw(page, 'GLOB_FILE_INFOS', target);
          const dropped = await raw(page, 'DROP_FILE', target);
          const file1 = route === 'opfs' ? await taken(page, route, target, null) : null;
          const removed = route === 'opfs' ? await removeEntry(page, entry) : null;
          const after = await counted(page).catch(() => null);
          const again = await send(page, 'SELECT 1');
          const result = {
            canceled: canceledAt !== null,
            answer: line1(written.copy.error) || 'it finished before the cancel',
            seconds: written.copy.ms / 1000,
            leftInDuckdb: left.error ? line1(left.error) : left.data,
            dropError: dropped.error ? line1(dropped.error) : null,
            storageBytes: file1?.bytes ?? null,
            removeError: removed,
            countedBefore: written.counted.before,
            countedAfter: after,
            engineAnswers: again.error === null,
          };
          record({ pass: 'stop', browser: name, file, format, route, ...result });
          say(
            name,
            `${file.padEnd(8)}${format.padEnd(8)}${route.padEnd(7)}${result.canceled ? 'canceled' : 'not canceled'} after ${f(result.seconds, 1)} s: ${result.answer}; left in DuckDB ${JSON.stringify(result.leftInDuckdb).slice(0, 160)}; drop ${result.dropError ?? 'ok'}` +
              (route === 'opfs' ? `; the storage's file ${result.storageBytes} bytes, removed ${result.removeError ?? 'ok'}` : '') +
              `; counted ${f(result.countedBefore)} → ${f(result.countedAfter)} MiB; the engine ${result.engineAnswers ? 'answers' : 'does not answer'}`,
          );
        } finally {
          await opened.close().catch(() => {});
        }
      }
    }
  }
}

async function leftPass(name: string, type: BrowserType): Promise<void> {
  const file = files[0]!;
  const opened = await open(type, FILES[file]!);
  try {
    const { page, context } = opened;
    const n = ++fileNumber;
    const entry = `tycho-export-${n}.csv`;
    const target = `tycho/export-${n}.csv`;
    const staged = await stage(page, 'opfs', target, entry);
    if (staged.error) {
      say(name, `left: not staged: ${line1(staged.error)}`);
      return;
    }
    let closedAt: number | null = null;
    await write(opened, copySql(opened.rows, null, target, 'csv', true), 'opfs', target, async () => {
      closedAt = Date.now();
      await page.close();
    }).catch(() => null);
    const next = await context.newPage();
    await next.goto(url.href);
    await waitMark(next, 'tycho:engine-locked', 0, TIMEOUT);
    const found = await storage(next);
    const removed = await removeEntry(next, entry);
    const after = await storage(next);
    record({ pass: 'left', browser: name, file, closed: closedAt !== null, found, removed, after });
    say(name, `left: the page ${closedAt !== null ? 'closed mid-write' : "wasn't closed mid-write (the write finished first)"}; the next page finds ${found.error ?? (found.entries.join(', ') || 'nothing')}; removed ${removed ?? 'ok'}; then ${after.entries.length} entries, usage ${f((after.usage ?? 0) / MB, 1)} MB`);
  } finally {
    await opened.close().catch(() => {});
  }
}

/** The odd values read back on native DuckDB: one row a case (a NULL beside an empty
 *  string, a quote, a line break, infinite dates, a zoned timestamp, an id
 *  of 18 digits, a decimal's zeros, NaN, and cells a spreadsheet takes for
 *  formulas). */
const ODD = `SELECT * FROM (VALUES
 (1, 'plain', NULL::VARCHAR, DATE '2024-03-05', TIMESTAMP '2024-03-05 12:34:56.789', TIMESTAMPTZ '2024-03-05 12:34:56+02', 123456789012345678::BIGINT, 1.50::DECIMAL(10,2), 0.1::DOUBLE, true, '=1+1'),
 (2, '', 'a,b', DATE 'infinity', TIMESTAMP 'infinity', NULL, NULL, NULL, 'nan'::DOUBLE, false, '+1'),
 (3, 'say "hi"', E'line\\nbreak', DATE '-infinity', NULL, NULL, -1, 10.00, 'inf'::DOUBLE, NULL, '@x'),
 (4, ' lead', E'tab\\there', NULL, NULL, NULL, 0, 0.05, 1e300, NULL, '-5')
) v(id, s, s2, d, ts, tstz, big, dec, dbl, b, formula)`;

/** `written`: each format written by DuckDB-Wasm and saved to `--out-dir`,
 *  to be opened on native DuckDB: the odd values, the sample whole, a
 *  header that starts with a byte-order mark, and a view with no rows. */
async function writtenPass(name: string, type: BrowserType): Promise<void> {
  const dir = flag('out-dir');
  if (!dir) throw new Error('`written` needs --out-dir <directory>');
  mkdirSync(dir, { recursive: true });
  const opened = await open(type, FILES.gcat!);
  try {
    const { page } = opened;
    const cases: [string, string, Format][] = [
      ['odd', `(${ODD})`, 'csv'],
      ['odd', `(${ODD})`, 'parquet'],
      ['gcat', opened.rows, 'csv'],
      ['gcat', opened.rows, 'parquet'],
      ['bom', `(SELECT id AS "﻿id", s FROM (${ODD}))`, 'csv'],
      ['none', `(SELECT * FROM (${ODD}) WHERE false)`, 'csv'],
      ['none', `(SELECT * FROM (${ODD}) WHERE false)`, 'parquet'],
    ];
    for (const [label, rows, format] of cases) {
      const target = `tycho/written-${++fileNumber}.${format}`;
      const wrote = await send(page, copySql(rows, null, target, format));
      if (wrote.error) {
        failures++;
        say(name, `${label}.${format}: the write failed: ${line1(wrote.error)}`);
        continue;
      }
      const buffer = await raw(page, 'COPY_FILE_TO_BUFFER', target);
      await raw(page, 'DROP_FILE', target);
      if (buffer.error) {
        failures++;
        say(name, `${label}.${format}: the hand-over failed: ${line1(buffer.error)}`);
        continue;
      }
      const base64 = await page.evaluate(() => {
        const g = globalThis as CheckGlobal;
        const bytes = g.__exportHeld!;
        g.__exportHeld = null;
        let text = '';
        for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
        return btoa(text);
      });
      const path = join(dir, `${name}-${label}.${format}`);
      writeFileSync(path, Buffer.from(base64, 'base64'));
      record({ pass: 'written', browser: name, label, format, bytes: buffer.bytes, path: basename(path) });
      say(name, `${label}.${format}: ${buffer.bytes} bytes → ${basename(path)}`);
    }
  } finally {
    await opened.close();
  }
}

console.log(`Results: ${out}\n`);
for (const name of browsers) {
  const type = BROWSERS[name]!;
  for (const pass of passes) {
    try {
      if (pass === 'routes') await routesPass(name, type);
      if (pass === 'sizes') await sizesPass(name, type);
      if (pass === 'stop') await stopPass(name, type);
      if (pass === 'left') await leftPass(name, type);
      if (pass === 'written') await writtenPass(name, type);
    } catch (error) {
      failures++;
      say(name, `FAIL ${pass}: ${error instanceof Error ? line1(error.message) : String(error)}`);
    }
  }
}
if (profiles.length) console.log(`\nProfiles left on disk (${profiles.length}), each a directory this run made; remove them when done:\n${profiles.map((dir) => `  ${dir}`).join('\n')}`);
console.log(failures ? `\nFAIL: ${failures}` : '\nDone (it judges only that a file read back holds its rows).');
process.exit(failures ? 1 : 0);
