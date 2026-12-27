// The engine's own browser checks: `seiza-duckdb` and `@seiza/duckdb` in the
// bare host (`engines/duckdb/host/`), on its release build, in Chromium,
// Firefox, and WebKit. No app's page and no app's file: every call goes
// through the Rust client (`__duckdbHost`, `host/crate/src/host.rs`), the
// data is written by SQL, and the script serves the build itself (so it can
// count a URL's requests at the server and put a policy on the page).
//
// A case is a fresh page:
//
// - start: nothing crosses the bridge before the first frame; the events
//   and the status in order; SELECT 42; a row of every type the Arrow
//   reader reads, and of the ones it names without reading, each as its
//   text; a result of several batches; a failed query in DuckDB's words; a
//   background query; a long query stopped within 200 ms of its cancel and
//   a query after it; an answer dropped unanswered (its query canceled, by
//   its id), and one kept (it runs); and nothing of DuckDB's in the
//   origin's private file system (`opfs` disabled; Chromium and Firefox).
// - memory: under a small `memory_limit`, a query that needs more is refused
//   as out of memory, never spilled (`spill` off), and the engine goes on.
// - unread: a URL whose host fails one range read: the query refused as a
//   read failure (`EngineError::is_read_failure`); the host well again, the
//   same name refused still, in Thrift's words, a read failure too; and the
//   address registered under a new name reads.
// - files: a Parquet file written by a `COPY` and read out (`readFile`),
//   dropped (`dropFile`: then no longer read out), a name DuckDB doesn't
//   hold dropped without an error; its bytes registered as a dropped `File`
//   and read (its size answered); and served by this script, registered by
//   its URL (its address alone: no size answered, and no request of it
//   between its registration and its first query) and read, every request
//   of it a ranged one; and a handle DuckDB takes as it is: a file of the
//   origin's private file system, its `FileSystemFileHandle` registered,
//   written by a `COPY`, dropped, and read back through the page's own
//   handle (Chromium and Firefox; not WebKit, where a Playwright context is
//   a private window with no storage, and Safari posts no handle to a
//   worker).
// - host: `Engine::host_call`, a function of the page's own sent through
//   the client: its answer handed back; a rejection handed back whole (the
//   very value thrown, an error's own name and fields); an `AbortError`
//   answered as canceled; then, the worker dead with nothing in flight, a
//   rejection named `EngineStopped` (a host's own wait, ended with its
//   worker) reported as one stop, the bridge made to forget the dead
//   engine (a retry then starts one new engine, where the dead one would
//   have refused its warm-up); refused while down, the function never
//   called; and after the retry the same stop heard through a bridge call
//   the function made: one stop again, no engine started before the retry.
// - chunk: the engine's chunk refused: `Failed`, the client down and
//   refusing calls without reaching the bridge; let through, a retry loads.
// - unable: a browser without wasm exceptions (`WebAssembly.validate` made to
//   refuse the module DuckDB-Wasm tries them with): `Failed` in words that
//   name the browser, no worker made, and the same after a retry.
// - stopped: the worker throws with nothing in flight: Rust hears at its
//   next call (refused as stopped), one stop reported, no engine started
//   until the retry.
// - heard: the same under `?heard` (`createBridge`'s `stopped` passed to
//   `Engine::stop_heard`): the stop reported with nothing asked.
// - asked: `Engine::stop` twice at once under a query in flight: the query
//   refused as stopped, one stop reported, a retry, and the new engine
//   still up a second later.
// - loading: `Engine::stop` while the engine loads: `Stopped`, never
//   `Failed`, no engine started until the retry.
// - lock: `?lock` (a lockdown of the host's own directory): `Ready` set only
//   at `Locked`, the lock read back, a `SET` refused, a file under the
//   directory written, read, and read out, one outside it refused.
// - trusted: the page served with a policy that requires Trusted Types and
//   names the engine's two, started with `?trusted`: it loads and answers.
//   Its control, the same policy without `?trusted`: `Failed` where the
//   browser has Trusted Types (said where it hasn't).
// - plugins: `?plugins=order` (the host's test plugins, `host/web/src/
//   plugins.ts`): the loader asked once; each fragment run in the list's
//   order before DuckDB's script is imported; each `attach`'s message the
//   worker's first, before any of DuckDB's; each `inPlace` asked once
//   DuckDB has had its messages, in order, before `Ready`; a plugin of a
//   name alone; then a stop: each `ended` once, and at the retry the
//   loader asked again and all of it again on the new worker.
// - hold: `?plugins=hold`: an `inPlace` that hasn't answered holds the
//   engine short of `Ready`, and its answer lets it through.
// - schedule: `?plugins=schedule,schedule`, a plugin whose life schedules the
//   worker's queries: every query handed to it in the order sent, the
//   warm-up first; a background query handed over as one, each slice asked
//   of it; a query it holds waits while others answer beside it, and its
//   cancel frees it within 200 ms; a write it cuts short between two
//   slices (its `between` rejects, no cancel) rolled back, a CHECKPOINT
//   answering after; at a stop it's told `ended`, and the
//   retry's worker has a new one. (Every other case runs with no
//   scheduler: start's queries, its background query, and its cancel.)
// - broken: every way a plugin fails a load, one a load, each `Failed`
//   (never `Ready`) in its own words, with the plugin's name where one is
//   known, and each retry asking the loader again: a loader that rejects,
//   a list that isn't one, a fragment that isn't a string, a name twice
//   (those four before any worker is made: no `attach`), a fragment that
//   throws, one that doesn't parse (the browser's words, no name), an
//   `attach` that throws, two plugins that schedule, a `schedule` that
//   isn't a function, an `inPlace` that rejects; every plugin attached
//   to the failed worker told `ended`; then a load with nothing wrong.
// (start also holds a worker with no plugin: nothing of a host's in it.)
//
// A console error fails its case unless the case broke the engine on
// purpose, and then only before its retry.
//
// Usage: node engines/duckdb/checks/engine.ts [--only chromium,firefox,webkit] [--case start,files,…]
// Run `just duckdb build` first.

import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { extname, join, normalize, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { TRUSTED_TYPES_POLICIES } from '../web/src/trusted-types.ts';

const DIST = fileURLToPath(new URL('../host/web/dist', import.meta.url));
const TIMEOUT = 60_000;
const ENGINE_START_MARK = 'duckdb:engine-start';
const FIRST_FRAME_MARK = 'gpui:first-frame';
/** The engine's chunk; a retry asks for it again under `?retry=<n>`. */
const ENGINE_CHUNK = /\/assets\/engine-[\w-]+\.js(\?|$)/;
/** Cancel must stop a query within this long, as Tycho's self-test holds it. */
const CANCEL_BUDGET_MS = 200;
/** What a browser without wasm exceptions is told (`engine.ts`). */
const UNABLE = "This browser can't run DuckDB: it has no WebAssembly exception handling";
const LONG_SQL = 'SELECT count(*) FROM range(10000000000)';

// --- The server -----------------------------------------------------------

interface DataRequest {
  method: string;
  path: string;
  range: string | null;
  status: number;
}

/** Files the cases put up, by name, and every request of them. */
const data = new Map<string, Uint8Array>();
const dataLog: DataRequest[] = [];
/** Files whose ranged `GET`s are answered 503, their `HEAD`s as ever. */
const unread = new Set<string>();

const MIME: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.wasm': 'application/wasm',
  '.ttf': 'font/ttf',
};

/** The policy the trusted cases' page is served with: Trusted Types
 *  required for scripts, the engine's two policies the only ones allowed. */
const POLICY = `require-trusted-types-for 'script'; trusted-types ${TRUSTED_TYPES_POLICIES.WORKER} ${TRUSTED_TYPES_POLICIES.SCRIPT}`;

function serveData(req: IncomingMessage, res: ServerResponse, name: string): void {
  const bytes = data.get(name);
  const entry: DataRequest = { method: req.method ?? '', path: name, range: req.headers.range ?? null, status: 404 };
  dataLog.push(entry);
  if (!bytes) {
    res.writeHead(404).end();
    return;
  }
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
  const headers: Record<string, string | number> = { 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Last-Modified': 'Thu, 29 Feb 2024 12:34:56 GMT' };
  if (!range) {
    entry.status = 200;
    res.writeHead(200, { ...headers, 'Content-Length': bytes.length });
    res.end(req.method === 'HEAD' ? undefined : bytes);
    return;
  }
  if (req.method === 'GET' && unread.has(name)) {
    entry.status = 503;
    res.writeHead(503).end();
    return;
  }
  const first = Number(range[1]);
  const last = Math.min(range[2] ? Number(range[2]) : bytes.length - 1, bytes.length - 1);
  if (first > last) {
    entry.status = 416;
    res.writeHead(416, { ...headers, 'Content-Range': `bytes */${bytes.length}` }).end();
    return;
  }
  entry.status = 206;
  res.writeHead(206, { ...headers, 'Content-Length': last - first + 1, 'Content-Range': `bytes ${first}-${last}/${bytes.length}` });
  res.end(req.method === 'HEAD' ? undefined : bytes.subarray(first, last + 1));
}

const server = createServer((req, res) => {
  const url = new URL(req.url ?? '/', 'http://x');
  res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
  res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
  res.setHeader('Cache-Control', 'no-store');
  if (url.pathname.startsWith('/data/')) return serveData(req, res, decodeURIComponent(url.pathname.slice('/data/'.length)));
  const path = url.pathname === '/' ? '/index.html' : decodeURIComponent(url.pathname);
  const file = join(DIST, normalize(path));
  // A missing file is a 404, never the page: a missing extension must be one
  // (the engine's rule 7).
  if (!file.startsWith(DIST + sep) || !existsSync(file) || !statSync(file).isFile()) {
    res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' }).end(`No such file: ${path}`);
    return;
  }
  if (path === '/index.html' && url.searchParams.has('policy')) res.setHeader('Content-Security-Policy', POLICY);
  res.writeHead(200, { 'Content-Type': MIME[extname(file)] ?? 'application/octet-stream' });
  res.end(req.method === 'HEAD' ? undefined : readFileSync(file));
});

// --- The page's side ------------------------------------------------------

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

interface LogEntry {
  kind: 'event' | 'status';
  name: string;
  message: string | null;
  at: number;
}

interface BridgeCall {
  call: string;
  what: string;
  id: number | null;
  outcome: string;
  message: string | null;
  at: number;
  endedAt: number | null;
}

interface Answered {
  fields: { name: string; type: string }[];
  rows: string[][];
}

type Refused = { refused: string; message: string; readFailure?: boolean };

type HostGlobal = {
  __duckdbHost?: {
    query(sql: string, background: boolean): { handle: number; answer: Promise<Answered> };
    cancel(handle: number): void;
    hold(sql: string, kept: boolean): number;
    release(handle: number): void;
    register(name: string, source: File | string): Promise<{ name: string; size: number | null }>;
    hostCall(send: () => unknown): Promise<unknown>;
    registerHandle(name: string, handle: unknown): Promise<unknown>;
    dropFile(name: string): Promise<void>;
    readFile(name: string): Promise<Uint8Array>;
    loadParquet(): Promise<void>;
    stop(): void;
    isDown(): boolean;
    retry(): void;
  };
  __duckdbHostLog?: LogEntry[];
  __duckdbHostStatus?: { name: string; message: string | null };
  __duckdbHostCalls?: BridgeCall[];
  /** What the host's test plugins did on the page (`?plugins`). */
  __duckdbHostPlugins?: string[];
  __duckdbHostPluginRelease?: () => void;
  /** Slices the `schedule` mode's scheduler let through. */
  __duckdbHostSlices?: number;
  /** Error events the page's workers have dispatched (`countWorkerErrors`). */
  __checkWorkerErrors?: number;
  /** Times the page was asked whether it has wasm exceptions (`takeExceptions`). */
  __checkExceptionsAsked?: number;
  /** Bytes a case keeps on the page between steps. */
  __checkBytes?: Uint8Array;
};

/** Counts the error events every worker the page makes dispatches to the
 *  page, so a case goes on once the page has heard a throw. */
function countWorkerErrors() {
  const g = globalThis as HostGlobal;
  g.__checkWorkerErrors = 0;
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(...args: ConstructorParameters<typeof Worker>) {
      super(...args);
      this.addEventListener('error', () => {
        g.__checkWorkerErrors = (g.__checkWorkerErrors ?? 0) + 1;
      });
    }
  };
}

const said = (error: unknown) => (error instanceof Error ? error.message.split('\n')[0]! : String(error));

const hostLog = (page: Page) => page.evaluate(() => (globalThis as HostGlobal).__duckdbHostLog ?? []);
const bridgeCalls = (page: Page) => page.evaluate(() => (globalThis as HostGlobal).__duckdbHostCalls ?? []);
const status = (page: Page) => page.evaluate(() => (globalThis as HostGlobal).__duckdbHostStatus ?? null);
const marks = (page: Page, name: string) => page.evaluate((name) => performance.getEntriesByName(name, 'mark').map((mark) => mark.startTime), name);
const now = (page: Page) => page.evaluate(() => performance.now());

/** Waits for the status to be `name`; fails in its own words. */
async function waitStatus(page: Page, name: string): Promise<void> {
  try {
    await page.waitForFunction((name) => (globalThis as HostGlobal).__duckdbHostStatus?.name === name, name, { timeout: TIMEOUT });
  } catch {
    const shown = await status(page).catch(() => null);
    throw new Error(`the status never turned ${name}: it is ${shown?.name ?? 'unpublished'}${shown?.message ? ` (${shown.message})` : ''}`);
  }
}

/** Waits for more than `before` events named `name`. */
async function waitEvent(page: Page, name: string, before = 0): Promise<void> {
  try {
    await page.waitForFunction(({ name, before }) => ((globalThis as HostGlobal).__duckdbHostLog ?? []).filter((entry) => entry.kind === 'event' && entry.name === name).length > before, { name, before }, { timeout: TIMEOUT });
  } catch {
    throw new Error(`no ${name} event came: heard ${(await hostLog(page)).map((entry) => entry.name).join(', ')}`);
  }
}

/** Awaits a wait of Playwright's; fails saying what never happened, with
 *  Playwright's own words after it. */
async function waitUntil(what: string, waiting: Promise<unknown>): Promise<void> {
  try {
    await waiting;
  } catch (error) {
    throw new Error(`${what} never happened (${said(error)})`);
  }
}

/** A query through `Engine::query`: its answer, or its refusal's name. */
const ask = (page: Page, sql: string, background = false): Promise<Answered | Refused> =>
  page.evaluate(
    async ({ sql, background }) => {
      try {
        return await (globalThis as HostGlobal).__duckdbHost!.query(sql, background).answer;
      } catch (error) {
        return { refused: error instanceof Error ? error.name : 'unknown', message: error instanceof Error ? error.message : String(error), readFailure: (error as { readFailure?: boolean } | null)?.readFailure };
      }
    },
    { sql, background },
  );

const browserName = (page: Page) => page.context().browser()?.browserType().name();

const cells = (answer: Answered | Refused): string => ('refused' in answer ? `${answer.refused}: ${answer.message.split('\n')[0]}` : answer.rows.map((row) => row.join(', ')).join(' | '));

/** `sql` answers one row of `expected`. */
async function reads(page: Page, what: string, sql: string, expected: string[]): Promise<Outcome> {
  const answer = await ask(page, sql);
  const ok = !('refused' in answer) && answer.rows.length === 1 && answer.rows[0]!.join('\u0000') === expected.join('\u0000');
  return { what, ok, detail: cells(answer) };
}

/** `sql` is refused as `name`, its message matching `message`. */
async function refuses(page: Page, what: string, sql: string, name: string, message: RegExp): Promise<Outcome> {
  const answer = await ask(page, sql);
  const ok = 'refused' in answer && answer.refused === name && message.test(answer.message);
  return { what, ok, detail: cells(answer) };
}

const fortyTwo = (page: Page, what = 'a query answers') => reads(page, what, 'SELECT 42 AS x', ['42']);

/** The names heard, in order: `event:<Name>` and `status:<name>`. */
const heard = (log: LogEntry[]) => log.map((entry) => `${entry.kind}:${entry.name}`);

const count = (log: LogEntry[], kind: string, name: string) => log.filter((entry) => entry.kind === kind && entry.name === name).length;

/** The case's console and page errors, and the spans of them that are the
 *  case's doing: from where it breaks the engine on purpose to its retry.
 *  One is open from the case's start; `retry` closes it, and a case that
 *  breaks the engine again after a retry opens another (`breaksAgain`), so
 *  an error between a retry and the next break is never excused. An error
 *  in a span may match the case's `expected`; any other fails it. */
const pageErrors: string[] = [];
const excused: [from: number, to: number][] = [];
let excusedFrom: number | null = 0;

/** Errors from here to the next retry are the case's doing. */
function breaksAgain(): void {
  excusedFrom = pageErrors.length;
}

const isExcused = (at: number) => (excusedFrom !== null && at >= excusedFrom) || excused.some(([from, to]) => at >= from && at < to);

/** `seiza_duckdb::retry`, then `Ready` again: a new `Loading` event and the
 *  status ready. Console errors are expected only until here. */
async function retry(page: Page): Promise<Outcome> {
  if (excusedFrom !== null) excused.push([excusedFrom, pageErrors.length]);
  excusedFrom = null;
  const before = { loading: count(await hostLog(page), 'event', 'Loading'), ready: count(await hostLog(page), 'event', 'Ready'), at: await now(page) };
  await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.retry());
  await waitEvent(page, 'Ready', before.ready);
  await waitStatus(page, 'ready');
  const log = await hostLog(page);
  const started = (await marks(page, ENGINE_START_MARK)).filter((at) => at >= before.at).length;
  return { what: 'a retry starts one new engine, ready', ok: count(log, 'event', 'Loading') === before.loading + 1 && started === 1, detail: `${started} started; ${heard(log.filter((entry) => entry.at >= before.at)).join(', ')}` };
}

/** No engine starts in the second after `since`, and the status holds. */
async function noneStarts(page: Page, since: number, held: string): Promise<Outcome> {
  // wait: fixed, no engine may start in this span
  await page.waitForTimeout(1_000);
  const started = (await marks(page, ENGINE_START_MARK)).filter((at) => at >= since).length;
  const shown = await status(page);
  return { what: 'no engine starts before the retry', ok: started === 0 && shown?.name === held, detail: `${started} started; status ${shown?.name}` };
}

/** The engine stays up past a second: no late report of an old stop. */
async function stillUp(page: Page): Promise<Outcome> {
  // wait: fixed, no late report may arrive in this span
  await page.waitForTimeout(1_000);
  const shown = await status(page);
  const down = await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.isDown());
  return { what: 'the new engine stays up', ok: shown?.name === 'ready' && !down, detail: `status ${shown?.name}, ${down ? 'down' : 'up'}` };
}

/** DuckDB's worker: the wrapper's, at a `blob:` address. The last made,
 *  since a stopped one may still be listed a moment. */
function duckdbWorker(page: Page) {
  const worker = page.workers().findLast((worker) => worker.url().startsWith('blob:'));
  if (!worker) throw new Error(`no DuckDB worker found among ${page.workers().length}`);
  return worker;
}

/** DuckDB's worker throws, and the page hears its error. */
async function throwInWorker(page: Page): Promise<void> {
  const worker = duckdbWorker(page);
  await worker.evaluate(() => {
    // wait: fixed, thrown in a later task, outside the evaluate
    setTimeout(() => {
      throw new Error('test: the worker stopped');
    });
  });
  await waitUntil('the page hearing the worker\'s error', page.waitForFunction(() => ((globalThis as HostGlobal).__checkWorkerErrors ?? 0) > 0, null, { timeout: TIMEOUT }));
}

// --- The cases ------------------------------------------------------------

/** A row of every type the Arrow reader reads (each width and unit), then
 *  the ones it names without reading. `[column SQL, Arrow type, text]`. */
const TYPES: [string, string, string][] = [
  // DuckDB sends an untyped NULL as Arrow's null type.
  ['NULL AS n', 'null', 'NULL'],
  ['true AS b', 'bool', 'true'],
  ['-8::TINYINT AS i8', 'int8', '-8'],
  ['-300::SMALLINT AS i16', 'int16', '-300'],
  ['-70000::INTEGER AS i32', 'int32', '-70000'],
  ['-9007199254740993::BIGINT AS i64', 'int64', '-9007199254740993'],
  ['200::UTINYINT AS u8', 'uint8', '200'],
  ['60000::USMALLINT AS u16', 'uint16', '60000'],
  ['4000000000::UINTEGER AS u32', 'uint32', '4000000000'],
  ['18446744073709551615::UBIGINT AS u64', 'uint64', '18446744073709551615'],
  ['1.5::FLOAT AS f32', 'float32', '1.5'],
  ['0.1::DOUBLE AS f64', 'float64', '0.1'],
  ['12.345::DECIMAL(10, 3) AS dec', 'decimal(10, 3)', '12.345'],
  ['-0.05::DECIMAL(4, 2) AS dec_small', 'decimal(4, 2)', '-0.05'],
  ['12345678901234567890.123456789::DECIMAL(38, 9) AS dec_wide', 'decimal(38, 9)', '12345678901234567890.123456789'],
  ["'héllo, \"x\"' AS s", 'utf8', 'héllo, "x"'],
  ["'\\xAA\\x00'::BLOB AS bin", 'binary', '\\xAA\\x00'],
  ["'a\\x27 ~'::BLOB AS bin_text", 'binary', 'a\\x27 ~'],
  ["DATE '2024-02-29' AS d", 'date32', '2024-02-29'],
  ["DATE '0044-03-15 (BC)' AS d_bc", 'date32', '0044-03-15 (BC)'],
  ["INTERVAL '14 months 3 days -90 minutes' AS span", 'interval', '1 year 2 months 3 days -01:30:00'],
  ['NULL::INTERVAL AS span_null', 'interval', 'NULL'],
  ["TIME '12:34:56.000001' AS t", 'time[us]', '12:34:56.000001'],
  ["TIMESTAMP_S '2024-02-29 12:34:56' AS ts_s", 'timestamp[s]', '2024-02-29 12:34:56'],
  ["TIMESTAMP_MS '2024-02-29 12:34:56.123' AS ts_ms", 'timestamp[ms]', '2024-02-29 12:34:56.123'],
  ["TIMESTAMP '2024-02-29 12:34:56.123456' AS ts", 'timestamp[us]', '2024-02-29 12:34:56.123456'],
  ["TIMESTAMP_NS '2024-02-29 12:34:56.123456789' AS ts_ns", 'timestamp[ns]', '2024-02-29 12:34:56.123456789'],
  ["TIMESTAMPTZ '2024-02-29 12:34:56+00' AS tstz", 'timestamp[us, UTC]', '2024-02-29 12:34:56 UTC'],
  ["TIMESTAMP '1969-12-31 23:59:59.5' AS before_epoch", 'timestamp[us]', '1969-12-31 23:59:59.5'],
  ['NULL::INTEGER AS null_int', 'int32', 'NULL'],
  ['[1, 2] AS list', 'list', '<list>'],
  ["{'a': 1} AS record", 'struct', '<struct>'],
  ["MAP {'k': 1} AS map", 'map', '<map>'],
];

async function startCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  const log = await hostLog(page);
  const calls = await bridgeCalls(page);
  const firstFrame = (await marks(page, FIRST_FRAME_MARK)).at(-1);
  const firstCall = calls[0];
  outcomes.push({
    what: 'nothing crosses the bridge before the first frame, and the warm-up is the first call',
    ok: firstFrame !== undefined && !!firstCall && firstCall.at >= firstFrame && firstCall.call === 'query' && firstCall.what === 'SELECT 42 AS x',
    detail: `first frame at ${firstFrame?.toFixed(0)} ms, ${firstCall?.call} "${firstCall?.what}" at ${firstCall?.at.toFixed(0)} ms`,
  });
  const order = heard(log).join(', ');
  outcomes.push({ what: 'the events and the status, in order', ok: order === 'status:loading, event:Loading, event:Ready, status:ready, event:ParquetReady', detail: order });
  outcomes.push({
    what: 'after the warm-up, the Parquet extension loaded and its footer cache set, and nothing else sent',
    ok: calls.map((call) => call.what).join(' | ') === 'SELECT 42 AS x | LOAD parquet | SET GLOBAL parquet_metadata_cache = true' && calls.every((call) => call.outcome === 'ok'),
    detail: calls.map((call) => `${call.what} (${call.outcome})`).join(' | '),
  });
  outcomes.push(await fortyTwo(page, 'SELECT 42'));
  const ofAHost = await duckdbWorker(page).evaluate(() => Object.keys(globalThis).filter((key) => key.startsWith('__')));
  const pageLog = await pluginLog(page);
  outcomes.push({ what: 'with no plugins given, the worker holds nothing of a host\'s', ok: ofAHost.length === 0 && pageLog === null, detail: `the worker's own "__" globals: ${ofAHost.join(', ') || 'none'}; the page's plugin log ${pageLog === null ? 'absent' : 'present'}` });

  const types = await ask(page, `SELECT ${TYPES.map(([sql]) => sql).join(', ')}`);
  if ('refused' in types) outcomes.push({ what: 'every type reads', ok: false, detail: cells(types) });
  else {
    const wrong = TYPES.flatMap(([, type, text], at) => {
      const field = types.fields[at];
      const shown = types.rows[0]?.[at];
      return field?.type === type && shown === text ? [] : [`${field?.name} is ${field?.type} "${shown}", expected ${type} "${text}"`];
    });
    if (types.fields.length !== TYPES.length) wrong.push(`${types.fields.length} columns, expected ${TYPES.length}`);
    outcomes.push({ what: 'every type reads as its text', ok: wrong.length === 0, detail: wrong.join('; ') || `${TYPES.length} columns` });
  }

  const many = await ask(page, 'SELECT i FROM range(5000) t(i)');
  outcomes.push({
    what: 'a result of several batches reads whole, in order',
    ok: !('refused' in many) && many.rows.length === 5000 && many.rows.every((row, at) => row[0] === String(at)),
    detail: 'refused' in many ? cells(many) : `${many.rows.length} rows, the last ${many.rows.at(-1)?.[0]}`,
  });
  outcomes.push(await refuses(page, 'a failed query is refused in DuckDB\'s words', 'SELECT nope', 'Engine', /nope/));
  const background = await ask(page, 'SELECT 7 AS x', true);
  outcomes.push({ what: 'a background query answers', ok: !('refused' in background) && background.rows[0]?.[0] === '7', detail: cells(background) });

  // A cancel: timed on the page, from the cancel to the rejection.
  const canceled = await page.evaluate(async (sql) => {
    const host = (globalThis as HostGlobal).__duckdbHost!;
    const sent = host.query(sql, false);
    // wait: fixed, the query runs this long before its cancel
    await new Promise((resolve) => setTimeout(resolve, 500));
    const at = performance.now();
    host.cancel(sent.handle);
    try {
      await sent.answer;
      return { name: 'answered', ms: performance.now() - at };
    } catch (error) {
      return { name: error instanceof Error ? error.name : 'unknown', ms: performance.now() - at };
    }
  }, LONG_SQL);
  outcomes.push({ what: `a long query stops within ${CANCEL_BUDGET_MS} ms of its cancel`, ok: canceled.name === 'Cancelled' && canceled.ms <= CANCEL_BUDGET_MS, detail: `${canceled.name} in ${canceled.ms.toFixed(1)} ms` });
  outcomes.push(await fortyTwo(page, 'a query after the cancel answers'));

  // An answer dropped unanswered cancels its query; a kept one runs. Each
  // held query is read among the calls made after its `hold` alone: the
  // cancel above sent the same SQL, and its entry would pass for one never
  // sent.
  let sentBefore = (await bridgeCalls(page)).length;
  await page.evaluate(async (sql) => {
    const host = (globalThis as HostGlobal).__duckdbHost!;
    const handle = host.hold(sql, false);
    // wait: fixed, the query runs this long before its answer is dropped
    await new Promise((resolve) => setTimeout(resolve, 300));
    host.release(handle);
  }, LONG_SQL);
  const settled = ({ sql, from }: { sql: string; from: number }) => {
    const sent = (globalThis as HostGlobal).__duckdbHostCalls!.slice(from).find((call) => call.call === 'query' && call.what === sql);
    return sent !== undefined && sent.outcome !== 'pending';
  };
  await waitUntil('the dropped answer\'s query sent and settled', page.waitForFunction(settled, { sql: LONG_SQL, from: sentBefore }, { timeout: TIMEOUT }));
  let after = (await bridgeCalls(page)).slice(sentBefore);
  const dropped = after.find((call) => call.call === 'query' && call.what === LONG_SQL)!;
  const itsCancel = after.find((call) => call.call === 'cancel' && call.id === dropped.id);
  outcomes.push({ what: 'an answer dropped unanswered cancels its query', ok: dropped.outcome === 'AbortError' && !!itsCancel, detail: `query ${dropped.id}: ${dropped.outcome}; ${itsCancel ? 'its cancel sent' : 'no cancel sent'}` });
  sentBefore += after.length;
  await page.evaluate(() => {
    const host = (globalThis as HostGlobal).__duckdbHost!;
    host.release(host.hold('SELECT 8 AS kept', true));
  });
  await waitUntil('the kept answer\'s query sent and settled', page.waitForFunction(settled, { sql: 'SELECT 8 AS kept', from: sentBefore }, { timeout: TIMEOUT }));
  after = (await bridgeCalls(page)).slice(sentBefore);
  const kept = after.find((call) => call.call === 'query' && call.what === 'SELECT 8 AS kept')!;
  const keptCancel = after.some((call) => call.call === 'cancel' && call.id === kept.id);
  outcomes.push({ what: 'a kept answer dropped runs its query', ok: kept.outcome === 'ok' && !keptCancel, detail: `query ${kept.id}: ${kept.outcome}; ${keptCancel ? 'a cancel sent' : 'no cancel sent'}` });
  outcomes.push(await fortyTwo(page, 'a query after both answers'));
  outcomes.push(await nothingStored(page));
  return outcomes;
}

/** What the origin's private file system holds: nothing, on an origin of
 *  this script's own, unless DuckDB mounted it (`opfs`). */
async function nothingStored(page: Page): Promise<Outcome> {
  if (browserName(page) === 'webkit') return { what: 'nothing of DuckDB\'s in the origin\'s storage: not in WebKit (a Playwright context is a private window with no storage)', ok: true, detail: 'left out' };
  const held = await page.evaluate(async () => {
    const names: string[] = [];
    const walk = async (directory: FileSystemDirectoryHandle, under: string): Promise<void> => {
      // `values()` is missing from this project's DOM types.
      for await (const entry of (directory as unknown as { values(): AsyncIterable<FileSystemHandle> }).values()) {
        names.push(`${under}${entry.name}`);
        if (entry.kind === 'directory') await walk(entry as FileSystemDirectoryHandle, `${under}${entry.name}/`);
      }
    };
    await walk(await navigator.storage.getDirectory(), '');
    return names;
  });
  return { what: 'nothing of DuckDB\'s in the origin\'s storage', ok: held.length === 0, detail: held.join(', ') || 'empty' };
}

/** A sorted copy that 128 MB doesn't hold and 512 MB does; with the spill
 *  on, 128 MB is enough. (A `GROUP BY` of 3 million is no test of it: its
 *  hash table is refused at 128 MB either way.) */
const SORTED_COPY = 'CREATE TABLE sorted AS SELECT i, hash(i) AS h FROM range(3000000) t(i) ORDER BY h';

async function memoryCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  const limited = await ask(page, "SET GLOBAL memory_limit = '128MB'");
  outcomes.push({ what: 'the memory limit is set small', ok: !('refused' in limited), detail: 'refused' in limited ? cells(limited) : '128 MB' });
  outcomes.push(await refuses(page, 'a query over it is refused as out of memory, never spilled', SORTED_COPY, 'Engine', /Out of Memory/));
  outcomes.push(await fortyTwo(page, 'the engine goes on'));
  // The control: with room it answers, so the refusal was the limit's.
  await ask(page, "SET GLOBAL memory_limit = '512MB'");
  outcomes.push(await reads(page, 'the control: with room, the same query answers', SORTED_COPY, ['3000000']));
  return outcomes;
}

const ROWS = 1000;
const ROWS_SQL = `SELECT i AS n, 'row ' || i AS s FROM range(${ROWS}) t(i)`;
const SUM = String((ROWS * (ROWS - 1)) / 2);
const TALLY = (name: string) => `SELECT count(*) AS rows, sum(n) AS total, max(s) AS last FROM '${name}'`;
const TALLIED = [String(ROWS), SUM, 'row 999'];

/** Writes the rows to `name` with a `COPY`, reads the file out, and keeps
 *  its bytes on the page: `{ size, magic }`, or the refusal. */
const writeAndReadOut = (page: Page, name: string, sql = ROWS_SQL): Promise<{ size: number; magic: string } | Refused> =>
  page.evaluate(
    async ({ name, sql }) => {
      const g = globalThis as HostGlobal;
      const host = g.__duckdbHost!;
      try {
        await host.query(`COPY (${sql}) TO '${name}' (FORMAT parquet)`, false).answer;
        const bytes = await host.readFile(name);
        g.__checkBytes = bytes.slice();
        const ascii = (part: Uint8Array) => String.fromCharCode(...part);
        return { size: bytes.length, magic: `${ascii(bytes.subarray(0, 4))}…${ascii(bytes.subarray(-4))}` };
      } catch (error) {
        return { refused: error instanceof Error ? error.name : 'unknown', message: error instanceof Error ? error.message : String(error) };
      }
    },
    { name, sql },
  );

/** A host call that answers nothing: `ok`, or its refusal. */
const tried = (page: Page, call: 'dropFile' | 'readFile', name: string) =>
  page.evaluate(
    async ({ call, name }) => {
      try {
        await (globalThis as HostGlobal).__duckdbHost![call](name);
        return 'ok';
      } catch (error) {
        return `${error instanceof Error ? error.name : 'unknown'}: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`;
      }
    },
    { call, name },
  );

/** Puts the page's kept bytes up on this script's server as `name`. */
async function putUp(page: Page, name: string): Promise<void> {
  data.set(name, Uint8Array.from(await page.evaluate(() => Array.from((globalThis as HostGlobal).__checkBytes!))));
}

/** Registers the file put up as `path` as `name`, by its URL. */
const registerUrl = (page: Page, name: string, path: string) =>
  page.evaluate(
    async ({ name, path }) => {
      try {
        return await (globalThis as HostGlobal).__duckdbHost!.register(name, new URL(`/data/${path}`, location.href).href);
      } catch (error) {
        return { refused: error instanceof Error ? error.name : 'unknown', message: error instanceof Error ? error.message : String(error) };
      }
    },
    { name, path },
  );

/** Registers the page's kept bytes as a dropped `File`. */
const registerKept = (page: Page, name: string) =>
  page.evaluate(async (name) => {
    const g = globalThis as HostGlobal;
    try {
      return await g.__duckdbHost!.register(name, new File([g.__checkBytes! as BlobPart], 'kept.parquet'));
    } catch (error) {
      return { refused: error instanceof Error ? error.name : 'unknown', message: error instanceof Error ? error.message : String(error) };
    }
  }, name);

async function filesCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  const written = await writeAndReadOut(page, 'made.parquet');
  if ('refused' in written) return [{ what: 'a file a COPY wrote is read out', ok: false, detail: `${written.refused}: ${written.message.split('\n')[0]}` }];
  outcomes.push({ what: 'a file a COPY wrote is read out whole (readFile)', ok: written.magic === 'PAR1…PAR1' && written.size > 8, detail: `${written.size} bytes, ${written.magic}` });
  outcomes.push(await reads(page, 'the written file reads from SQL', TALLY('made.parquet'), TALLIED));
  const droppedIt = await tried(page, 'dropFile', 'made.parquet');
  const gone = await tried(page, 'readFile', 'made.parquet');
  outcomes.push({ what: 'dropped (dropFile), it is no longer read out', ok: droppedIt === 'ok' && gone.startsWith('Engine:'), detail: `dropFile ${droppedIt}; readFile then ${gone}` });
  const unknown = await tried(page, 'dropFile', 'never-held.parquet');
  outcomes.push({ what: 'a name DuckDB does not hold drops without an error', ok: unknown === 'ok', detail: unknown });

  const file = await registerKept(page, 'dropped.parquet');
  outcomes.push({
    what: 'its bytes register as a dropped File, with its size',
    ok: !('refused' in file) && file.name === 'dropped.parquet' && file.size === written.size,
    detail: JSON.stringify(file),
  });
  outcomes.push(await reads(page, 'the dropped File reads', TALLY('dropped.parquet'), TALLIED));

  // By its URL: the bytes put up on this script's server.
  await putUp(page, 'made.parquet');
  dataLog.length = 0;
  const remote = await registerUrl(page, 'remote.parquet', 'made.parquet');
  const asRegistered = dataLog.length;
  // wait: fixed, no request of it may come in this span
  await page.waitForTimeout(300);
  const beforeQuery = dataLog.length;
  outcomes.push({
    what: 'a URL registers by its address alone: no size, and its host asked nothing until a query',
    ok: !('refused' in remote) && remote.size === null && asRegistered === 0 && beforeQuery === 0,
    detail: `${JSON.stringify(remote)}; ${asRegistered} requests as it registered, ${beforeQuery} before its first query`,
  });
  outcomes.push(await reads(page, 'the URL\'s file reads', TALLY('remote.parquet'), TALLIED));
  const unranged = dataLog.filter((request) => request.range === null);
  outcomes.push({
    what: 'every request of the URL is a ranged one, answered 206',
    ok: dataLog.length > 0 && unranged.length === 0 && dataLog.every((request) => request.status === 206),
    detail: `${dataLog.length} requests, all by the query: ${dataLog.map((request) => `${request.method} ${request.range} ${request.status}`).join('; ')}`,
  });

  // A handle DuckDB takes as it is: a file of the origin's private file
  // system, written in place.
  if (browserName(page) === 'webkit') {
    outcomes.push({ what: 'a handle registered and written: not in WebKit (a Playwright context is a private window with no storage, and Safari posts no handle to a worker)', ok: true, detail: 'left out' });
    return outcomes;
  }
  const handled = await page.evaluate(
    async ({ sql }) => {
      const host = (globalThis as HostGlobal).__duckdbHost!;
      const step = async (what: string, run: () => Promise<unknown>) => {
        try {
          await run();
        } catch (error) {
          throw new Error(`${what}: ${error instanceof Error ? `${error.name}: ${error.message.split('\n')[0]}` : String(error)}`);
        }
      };
      try {
        const directory = await navigator.storage.getDirectory();
        const handle = await directory.getFileHandle('duckdb-host-check.parquet', { create: true });
        await step('registered', () => host.registerHandle('handled.parquet', handle));
        await step('written', () => host.query(`COPY (${sql}) TO 'handled.parquet' (FORMAT parquet, USE_TMP_FILE false)`, false).answer);
        await step('dropped', () => host.dropFile('handled.parquet'));
        const bytes = new Uint8Array(await (await handle.getFile()).arrayBuffer());
        await directory.removeEntry('duckdb-host-check.parquet');
        const ascii = (part: Uint8Array) => String.fromCharCode(...part);
        return { size: bytes.length, magic: `${ascii(bytes.subarray(0, 4))}…${ascii(bytes.subarray(-4))}`, failed: null };
      } catch (error) {
        return { size: 0, magic: '', failed: error instanceof Error ? error.message : String(error) };
      }
    },
    { sql: ROWS_SQL },
  );
  outcomes.push({
    what: 'a handle of the origin\'s private file system registers as it is, and a COPY writes its file in place',
    ok: handled.failed === null && handled.magic === 'PAR1…PAR1' && handled.size === written.size,
    detail: handled.failed ?? `${handled.size} bytes, ${handled.magic}`,
  });
  return outcomes;
}

/** `sql` is refused, and the client calls it a read failure: one a file
 *  registered again under a new name can cure. */
async function failsToRead(page: Page, what: string, sql: string, message: RegExp): Promise<Outcome> {
  const answer = await ask(page, sql);
  const ok = 'refused' in answer && answer.refused === 'Engine' && answer.readFailure === true && message.test(answer.message);
  return { what, ok, detail: `${cells(answer)}${'refused' in answer ? ` (${answer.readFailure ? 'a read failure' : 'no read failure'})` : ''}` };
}

/** A file its open doesn't read whole: about 2 MB, most of it text that
 *  doesn't compress, so a query over its rows asks its host again. */
const LARGE_ROWS = 60_000;
const LARGE_SQL = `SELECT i AS n, md5(i::VARCHAR) AS s FROM range(${LARGE_ROWS}) t(i)`;
const LARGE_TALLY = (name: string) => `SELECT count(s) AS rows, sum(n) AS total, max(length(s)) AS longest FROM '${name}'`;
const LARGE_TALLIED = [String(LARGE_ROWS), String((LARGE_ROWS * (LARGE_ROWS - 1)) / 2), '32'];

async function unreadCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  const written = await writeAndReadOut(page, 'made.parquet', LARGE_SQL);
  if ('refused' in written) return [{ what: 'a file to serve is written', ok: false, detail: cells(written) }];
  await putUp(page, 'unread.parquet');
  await registerUrl(page, 'unread-1.parquet', 'unread.parquet');
  // The footer alone, so what fails after is a read of its rows.
  outcomes.push(await reads(page, 'the file opens', "SELECT count(*) AS n FROM 'unread-1.parquet'", [String(LARGE_ROWS)]));
  unread.add('unread.parquet');
  outcomes.push(await failsToRead(page, 'a range read its host refuses is a read failure', LARGE_TALLY('unread-1.parquet'), /Range request for/));
  unread.delete('unread.parquet');
  outcomes.push(await failsToRead(page, 'the host well again, the name still fails, in Thrift\'s words, and is known for one', LARGE_TALLY('unread-1.parquet'), /TProtocolException|don't know what type:|invalid TType/));
  await registerUrl(page, 'unread-2.parquet', 'unread.parquet');
  outcomes.push(await reads(page, 'the same address under a new name reads', LARGE_TALLY('unread-2.parquet'), LARGE_TALLIED));
  return outcomes;
}

/** `Engine::host_call` of a function that rejects as `thrown` builds it:
 *  what came back, read on the page. */
const hostRejects = (page: Page, kind: 'object' | 'named' | 'abort' | 'stopped') =>
  page.evaluate(async (kind) => {
    const host = (globalThis as HostGlobal).__duckdbHost!;
    const thrown: unknown =
      kind === 'object'
        ? { mine: true }
        : kind === 'named'
          ? Object.assign(new Error('the host says no'), { name: 'HostRefused', kind: 'status', status: 404 })
          : kind === 'abort'
            ? new DOMException('given up', 'AbortError')
            : Object.assign(new Error('test: the host\'s wait ended'), { name: 'EngineStopped' });
    try {
      await host.hostCall(() => Promise.reject(thrown));
      return { same: false, name: 'answered', message: '', fields: '' };
    } catch (error) {
      const read = error as { name?: string; message?: string; kind?: string; status?: number };
      return { same: error === thrown, name: String(read?.name), message: String(read?.message), fields: `${read?.kind} ${read?.status}` };
    }
  }, kind);

async function hostCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  const answered = await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.hostCall(() => Promise.resolve({ seven: 7 })).then(JSON.stringify, String));
  outcomes.push({ what: 'a host call answers what its function resolved to', ok: answered === '{"seven":7}', detail: answered });
  const object = await hostRejects(page, 'object');
  outcomes.push({ what: 'a rejection that is no error is handed back, the very value', ok: object.same, detail: object.same ? 'the same object' : `${object.name}: ${object.message}` });
  const named = await hostRejects(page, 'named');
  outcomes.push({ what: 'an error of the host\'s own is handed back whole, its name and fields', ok: named.same && named.name === 'HostRefused' && named.fields === 'status 404', detail: `${named.same ? 'the same error' : 'another'}: ${named.name}, ${named.fields}` });
  const abort = await hostRejects(page, 'abort');
  outcomes.push({ what: 'an AbortError is answered as canceled', ok: abort.name === 'Cancelled', detail: `${abort.name}: ${abort.message}` });
  outcomes.push(await fortyTwo(page, 'the engine is up after all three'));
  const before = count(await hostLog(page), 'status', 'stopped');
  outcomes.push({ what: 'none of them reported a stop', ok: before === 0, detail: `${before} reported` });

  // The worker dead, and nothing in flight to say so: the bridge holds the
  // dead engine, and Rust hasn't heard. A host's own wait says it.
  const thrownAt = await now(page);
  await throwInWorker(page);
  const stopped = await hostRejects(page, 'stopped');
  await waitStatus(page, 'stopped');
  const stops = count(await hostLog(page), 'status', 'stopped');
  const down = await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.isDown());
  outcomes.push({ what: 'a rejection named EngineStopped is a stop: answered as stopped, reported once, the client down', ok: stopped.name === 'Stopped' && stops === 1 && down, detail: `${stopped.name}: ${stopped.message}; ${stops} reported; ${down ? 'down' : 'up'}` });
  const told = (await bridgeCalls(page)).filter((call) => call.at >= thrownAt);
  outcomes.push({
    what: 'the bridge is asked to stop, which the dead engine refuses: it is forgotten',
    ok: told.length === 1 && told[0]!.call === 'stop' && told[0]!.outcome === 'EngineStopped',
    detail: told.map((call) => `${call.call} "${call.what}" (${call.outcome})`).join('; ') || 'no call',
  });
  const refused = await page.evaluate(async () => {
    let called = false;
    try {
      await (globalThis as HostGlobal).__duckdbHost!.hostCall(() => {
        called = true;
        return Promise.resolve();
      });
      return { called, name: 'answered', message: '' };
    } catch (error) {
      return { called, name: error instanceof Error ? error.name : 'unknown', message: error instanceof Error ? error.message : String(error) };
    }
  });
  outcomes.push({ what: 'down, a host call is refused and its function never called', ok: !refused.called && refused.name === 'Engine' && /isn't running/.test(refused.message), detail: `${refused.name}: ${refused.message}; ${refused.called ? 'called' : 'not called'}` });
  outcomes.push(await noneStarts(page, thrownAt, 'stopped'));
  outcomes.push(await retry(page));
  await waitEvent(page, 'ParquetReady', 1);
  outcomes.push(await fortyTwo(page, 'the new engine answers'));

  // The same stop, heard through a bridge call the host's function made:
  // the bridge has forgotten the engine by the time Rust hears.
  breaksAgain();
  const againAt = await now(page);
  await page.evaluate(() => {
    (globalThis as HostGlobal).__checkWorkerErrors = 0;
  });
  await throwInWorker(page);
  const through = await page.evaluate(() =>
    (globalThis as HostGlobal).__duckdbHost!.registerHandle('never.parquet', null).then(
      () => 'answered',
      (error: unknown) => (error instanceof Error ? `${error.name}: ${error.message.split('\n')[0]}` : String(error)),
    ),
  );
  await waitStatus(page, 'stopped');
  const stopsAgain = count(await hostLog(page), 'status', 'stopped');
  outcomes.push({ what: 'a stop heard through the function\'s own bridge call is one stop too', ok: through.startsWith('Stopped:') && stopsAgain === 2, detail: `${through}; ${stopsAgain} reported in all` });
  outcomes.push(await noneStarts(page, againAt, 'stopped'));
  outcomes.push(await retry(page));
  outcomes.push(await fortyTwo(page, 'the engine after it answers'));
  outcomes.push(await stillUp(page));
  return outcomes;
}

/** Paths of the engine's chunk refused in the chunk case. */
const refusedChunks: string[] = [];

/** Before the chunk case's page loads: the engine starts after the first
 *  frame, which may come before `goto` returns. */
async function refuseChunk(context: BrowserContext): Promise<void> {
  refusedChunks.length = 0;
  await context.route(ENGINE_CHUNK, (route) => {
    refusedChunks.push(new URL(route.request().url()).pathname);
    return route.abort('failed');
  });
}

async function chunkCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitStatus(page, 'failed');
  const log = await hostLog(page);
  const order = heard(log).join(', ');
  outcomes.push({ what: 'the chunk refused: Failed', ok: refusedChunks.length > 0 && order === 'status:loading, event:Loading, event:Failed, status:failed', detail: `refused ${refusedChunks.join(', ')}; ${order}; ${(await status(page))?.message}` });
  const before = (await bridgeCalls(page)).length;
  const down = await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.isDown());
  const refusal = await refuses(page, 'x', 'SELECT 1', 'Engine', /isn't running/);
  const reached = (await bridgeCalls(page)).length - before;
  outcomes.push({ what: 'down, the client refuses a call without reaching the bridge', ok: down && refusal.ok && reached === 0, detail: `${down ? 'down' : 'up'}; ${refusal.detail}; ${reached} calls reached the bridge` });
  await page.context().unroute(ENGINE_CHUNK);
  outcomes.push(await retry(page));
  outcomes.push(await fortyTwo(page));
  return outcomes;
}

/** The module DuckDB-Wasm tries wasm exceptions with (`selectBundle`, by
 *  wasm-feature-detect): one `try` with a `catch_all`. */
const EXCEPTIONS_PROBE = [0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 3, 2, 1, 0, 10, 8, 1, 6, 0, 6, 64, 25, 11, 11];

/** Makes the browser one without wasm exceptions: that module, and no
 *  other, is no longer valid. Counted, so a DuckDB-Wasm that asks another
 *  way fails the case rather than passing it by. */
async function takeExceptions(context: BrowserContext): Promise<void> {
  await context.addInitScript((probe) => {
    const g = globalThis as HostGlobal;
    g.__checkExceptionsAsked = 0;
    const validate = WebAssembly.validate.bind(WebAssembly);
    WebAssembly.validate = (source, ...rest) => {
      const bytes = ArrayBuffer.isView(source) ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength) : new Uint8Array(source);
      if (bytes.length !== probe.length || !probe.every((byte, at) => bytes[at] === byte)) return validate(source, ...rest);
      g.__checkExceptionsAsked = (g.__checkExceptionsAsked ?? 0) + 1;
      return false;
    };
  }, EXCEPTIONS_PROBE);
}

async function unableCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitStatus(page, 'failed');
  const shown = await status(page);
  const asked = await page.evaluate(() => (globalThis as HostGlobal).__checkExceptionsAsked ?? 0);
  outcomes.push({ what: 'without wasm exceptions: Failed, in words that name the browser', ok: asked > 0 && shown?.message === UNABLE, detail: `asked ${asked} time(s); ${shown?.name}: ${shown?.message}` });
  const order = heard(await hostLog(page)).join(', ');
  outcomes.push({ what: 'the events and the status of a failed load', ok: order === 'status:loading, event:Loading, event:Failed, status:failed', detail: order });
  await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.retry());
  await waitEvent(page, 'Failed', 1);
  await waitStatus(page, 'failed');
  const again = await status(page);
  const workers = page.workers().filter((worker) => worker.url().startsWith('blob:')).length;
  outcomes.push({ what: 'a retry says the same, and no worker is ever made', ok: again?.message === UNABLE && workers === 0, detail: `${again?.name}: ${again?.message}; ${workers} workers` });
  return outcomes;
}

/** The worker stopped with nothing in flight, then what each way of hearing
 *  it does. */
async function stoppedCase(page: Page, heardAtOnce: boolean): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  outcomes.push(await fortyTwo(page));
  const thrownAt = await now(page);
  await throwInWorker(page);
  if (heardAtOnce) {
    await waitStatus(page, 'stopped');
    const calls = (await bridgeCalls(page)).filter((call) => call.at >= thrownAt);
    outcomes.push({
      what: 'the stop is reported with nothing asked: one call sent for the dead worker to refuse',
      ok: calls.length === 1 && calls[0]!.outcome === 'EngineStopped',
      detail: calls.map((call) => `${call.call} "${call.what}" (${call.outcome})`).join('; '),
    });
  } else {
    // wait: fixed, nothing may report the stop in this span
    await page.waitForTimeout(500);
    const shown = await status(page);
    outcomes.push({ what: 'with nothing in flight and no `stopped` passed on, Rust has not heard', ok: shown?.name === 'ready', detail: `status ${shown?.name}` });
    outcomes.push(await refuses(page, 'its next call is refused as stopped', 'SELECT 1', 'Stopped', /test: the worker stopped/));
    await waitStatus(page, 'stopped');
  }
  const stops = count(await hostLog(page), 'status', 'stopped');
  const down = await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.isDown());
  outcomes.push({ what: 'one stop reported, the client down', ok: stops === 1 && down, detail: `${stops} reported; ${down ? 'down' : 'up'}; ${(await status(page))?.message}` });
  outcomes.push(await noneStarts(page, thrownAt, 'stopped'));
  outcomes.push(await retry(page));
  await waitEvent(page, 'ParquetReady', 1);
  outcomes.push(await fortyTwo(page, 'the new engine answers, its Parquet extension loaded again'));
  outcomes.push(await stillUp(page));
  return outcomes;
}

async function askedCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  const askedAt = await now(page);
  const inFlight = await page.evaluate(async (sql) => {
    const host = (globalThis as HostGlobal).__duckdbHost!;
    const sent = host.query(sql, false);
    host.stop();
    host.stop();
    try {
      await sent.answer;
      return 'answered';
    } catch (error) {
      return error instanceof Error ? `${error.name}: ${error.message}` : 'unknown';
    }
  }, LONG_SQL);
  outcomes.push({ what: 'a query in flight under the stop is refused as stopped', ok: inFlight.startsWith('Stopped:'), detail: inFlight });
  await waitStatus(page, 'stopped');
  outcomes.push(await noneStarts(page, askedAt, 'stopped'));
  const stops = count(await hostLog(page), 'status', 'stopped');
  outcomes.push({ what: 'two stops asked at once report one', ok: stops === 1, detail: `${stops} reported` });
  outcomes.push(await retry(page));
  outcomes.push(await fortyTwo(page));
  outcomes.push(await stillUp(page));
  // Asked once more on the new engine: its own stop, and its own retry.
  breaksAgain();
  await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.stop());
  await waitUntil('the second stop reported', page.waitForFunction(() => ((globalThis as HostGlobal).__duckdbHostLog ?? []).filter((entry) => entry.kind === 'status' && entry.name === 'stopped').length === 2, null, { timeout: TIMEOUT }));
  outcomes.push(await retry(page));
  outcomes.push(await fortyTwo(page, 'stopped again and retried, it answers'));
  return outcomes;
}

async function loadingCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitUntil('the engine starting', page.waitForFunction((name) => performance.getEntriesByName(name, 'mark').length > 0, ENGINE_START_MARK, { timeout: TIMEOUT }));
  const before = await page.evaluate(() => {
    const g = globalThis as HostGlobal;
    const shown = g.__duckdbHostStatus?.name;
    g.__duckdbHost!.stop();
    return { status: shown, at: performance.now() };
  });
  await waitStatus(page, 'stopped');
  const log = await hostLog(page);
  outcomes.push({
    what: 'stopped while it loads: Stopped, never Failed',
    ok: before.status === 'loading' && count(log, 'status', 'failed') === 0 && count(log, 'status', 'stopped') === 1 && count(log, 'status', 'ready') === 0,
    detail: `asked while ${before.status}; ${heard(log).join(', ')}; ${(await status(page))?.message}`,
  });
  outcomes.push(await noneStarts(page, before.at, 'stopped'));
  outcomes.push(await retry(page));
  outcomes.push(await fortyTwo(page));
  outcomes.push(await stillUp(page));
  return outcomes;
}

async function lockCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'Locked');
  await waitStatus(page, 'ready');
  const order = heard(await hostLog(page)).join(', ');
  // The status is set in the update that reports `Locked`, and its observer
  // (the host's log) runs as that update ends: after the event.
  outcomes.push({ what: 'Ready is set only at Locked', ok: order === 'status:loading, event:Loading, event:Ready, event:ParquetReady, event:Locked, status:ready', detail: order });
  const steps = (await bridgeCalls(page)).map((call) => call.what);
  outcomes.push({
    what: 'the lock\'s three statements sent after the extension loaded, then its read-back',
    ok: steps.slice(3, 6).join(' | ') === "SET allowed_directories = ['host/'] | SET enable_external_access = false | SET lock_configuration = true" && steps.length === 7 && /^SELECT current_setting\('enable_external_access'\)/.test(steps[6]!),
    detail: steps.map((step) => step.slice(0, 48)).join(' | '),
  });
  outcomes.push(await reads(page, 'the lock reads back on', "SELECT current_setting('enable_external_access') AS access, current_setting('lock_configuration') AS locked", ['false', 'true']));
  outcomes.push(await refuses(page, 'a SET is refused', 'SET threads = 2', 'Engine', /configuration has been locked/i));
  const written = await writeAndReadOut(page, 'host/made.parquet');
  outcomes.push({
    what: 'a file under the directory is written and read out',
    ok: !('refused' in written) && written.magic === 'PAR1…PAR1',
    detail: 'refused' in written ? `${written.refused}: ${written.message.split('\n')[0]}` : `${written.size} bytes, ${written.magic}`,
  });
  outcomes.push(await reads(page, 'and read from SQL', TALLY('host/made.parquet'), TALLIED));
  if (!('refused' in written)) {
    const inside = await registerKept(page, 'host/dropped.parquet');
    outcomes.push({ what: 'a File registered under the directory', ok: !('refused' in inside), detail: JSON.stringify(inside) });
    outcomes.push(await reads(page, 'reads', TALLY('host/dropped.parquet'), TALLIED));
    const outside = await registerKept(page, 'outside.parquet');
    outcomes.push({ what: 'a File registered outside it', ok: !('refused' in outside), detail: JSON.stringify(outside) });
    outcomes.push(await refuses(page, 'is refused its read', TALLY('outside.parquet'), 'Engine', /Permission Error/));
  }
  const shown = await status(page);
  outcomes.push({ what: 'the engine is Ready after', ok: shown?.name === 'ready', detail: `status ${shown?.name}` });
  return outcomes;
}

async function trustedCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  const policy = await page.evaluate(async () => (await fetch(location.href)).headers.get('Content-Security-Policy'));
  await waitStatus(page, 'ready');
  outcomes.push({ what: 'under a policy that requires Trusted Types, the engine loads', ok: policy === POLICY, detail: `served: ${policy}` });
  outcomes.push(await fortyTwo(page));
  return outcomes;
}

async function untrustedCase(page: Page): Promise<Outcome[]> {
  const has = await page.evaluate(() => 'trustedTypes' in globalThis);
  if (!has) {
    await waitStatus(page, 'ready');
    return [{ what: 'the control: this browser has no Trusted Types, so the policy asks nothing', ok: true, detail: 'ready without `?trusted`' }];
  }
  await waitStatus(page, 'failed');
  const shown = await status(page);
  return [{ what: 'the control: without `?trusted`, the same policy fails the load', ok: shown?.name === 'failed', detail: `${shown?.name}: ${shown?.message}` }];
}

const pluginLog = (page: Page) => page.evaluate(() => (globalThis as HostGlobal).__duckdbHostPlugins ?? null);
const workerLog = (page: Page) => duckdbWorker(page).evaluate(() => (globalThis as { __hostPluginLog?: string[] }).__hostPluginLog ?? []);

/** What one worker's fragments saw, in order, with `a` and `b` in place. */
const WORKER_SAW = 'fragment:a, fragment:b, import, message:a, message:b, message:duckdb, asked:a, asked:b';
/** What the page's side did for one load of them. */
const PAGE_DID = 'loader:order, attach:a, attach:b, inPlace:a, placed:a, inPlace:b, placed:b';

async function pluginsCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  let did = (await pluginLog(page)) ?? [];
  outcomes.push({ what: 'the loader asked once, then each attach and each inPlace in the list\'s order', ok: did.join(', ') === PAGE_DID, detail: did.join(', ') });
  let saw = (await workerLog(page)).join(', ');
  outcomes.push({ what: 'each fragment before DuckDB\'s script, each attach\'s message before DuckDB\'s first, each inPlace after', ok: saw === WORKER_SAW, detail: saw });
  const order = heard(await hostLog(page)).join(', ');
  outcomes.push({ what: 'the events and the status as with no plugin', ok: order === 'status:loading, event:Loading, event:Ready, status:ready, event:ParquetReady', detail: order });
  outcomes.push(await fortyTwo(page));

  const first = duckdbWorker(page);
  await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.stop());
  await waitStatus(page, 'stopped');
  did = (await pluginLog(page)) ?? [];
  const ended = did.slice(PAGE_DID.split(', ').length).join(', ');
  outcomes.push({ what: 'at a stop, each plugin is told ended, once', ok: ended === 'ended:a, ended:b', detail: ended });
  const before = did.length;
  outcomes.push(await retry(page));
  did = ((await pluginLog(page)) ?? []).slice(before);
  outcomes.push({ what: 'at the retry, the loader is asked again and each plugin attached to the new worker', ok: did.join(', ') === PAGE_DID, detail: did.join(', ') });
  const second = duckdbWorker(page);
  saw = (await workerLog(page)).join(', ');
  outcomes.push({ what: 'the new worker ran each fragment again, in order', ok: second !== first && saw === WORKER_SAW, detail: `${second === first ? 'the same worker' : 'a new worker'}: ${saw}` });
  outcomes.push(await fortyTwo(page, 'the new engine answers'));
  return outcomes;
}

async function holdCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitUntil('the first plugin asked whether it is in place', page.waitForFunction(() => ((globalThis as HostGlobal).__duckdbHostPlugins ?? []).includes('inPlace:a'), null, { timeout: TIMEOUT }));
  // wait: fixed, the engine may not turn ready in this span
  await page.waitForTimeout(1_000);
  const held = { status: (await status(page))?.name, log: heard(await hostLog(page)).join(', '), did: ((await pluginLog(page)) ?? []).join(', ') };
  outcomes.push({
    what: 'an inPlace that hasn\'t answered holds Ready, DuckDB open',
    ok: held.status === 'loading' && held.log === 'status:loading, event:Loading' && held.did === 'loader:hold, attach:a, attach:b, inPlace:a',
    detail: `status ${held.status}; ${held.log}; ${held.did}`,
  });
  await page.evaluate(() => (globalThis as HostGlobal).__duckdbHostPluginRelease!());
  await waitEvent(page, 'ParquetReady');
  const did = ((await pluginLog(page)) ?? []).join(', ');
  outcomes.push({ what: 'answered, the next inPlace is asked and the engine is ready', ok: did === PAGE_DID.replace('loader:order', 'loader:hold') && (await status(page))?.name === 'ready', detail: did });
  outcomes.push(await fortyTwo(page));
  return outcomes;
}

/** What the host's test scheduler holds (`host/web/src/plugins.ts`, `HELD`). */
const HELD = '/* HELD */';
/** What it cuts short at its second slice (`CUT`). */
const CUT = '/* CUT */';
/** A write long enough to span several slices. */
const CUT_SQL = `CREATE TABLE cut AS SELECT i, i * 2 AS j FROM range(100000000) t(i) ${CUT}`;
const scheduled = async (page: Page) => ((await pluginLog(page)) ?? []).filter((entry) => entry.startsWith('schedule:'));
const slices = (page: Page) => page.evaluate(() => (globalThis as HostGlobal).__duckdbHostSlices ?? 0);

async function scheduleCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitEvent(page, 'ParquetReady');
  const start = (await scheduled(page)).join(' | ');
  outcomes.push({
    what: 'every query, the warm-up first, handed to the plugin\'s scheduler in the order sent',
    ok: start === 'schedule:fg:SELECT 42 AS x | schedule:fg:LOAD parquet | schedule:fg:SET GLOBAL parquet_metadata_cache = true',
    detail: start,
  });
  const did = ((await pluginLog(page)) ?? []).filter((entry) => !entry.startsWith('schedule:')).join(', ');
  outcomes.push({ what: 'the scheduler attached after the plugins before it, a plugin as any other', ok: did === 'loader:schedule, attach:a, attach:b, attach:s, inPlace:a, placed:a, inPlace:b, placed:b', detail: did });
  const order = heard(await hostLog(page)).join(', ');
  outcomes.push({ what: 'the events and the status as with no plugin', ok: order === 'status:loading, event:Loading, event:Ready, status:ready, event:ParquetReady', detail: order });

  let before = (await scheduled(page)).length;
  const slicesBefore = await slices(page);
  const background = await ask(page, 'SELECT 7 AS x', true);
  const handed = (await scheduled(page)).slice(before).join(' | ');
  outcomes.push({ what: 'a background query answers, handed over as background', ok: !('refused' in background) && background.rows[0]?.[0] === '7' && handed === 'schedule:bg:SELECT 7 AS x', detail: `${cells(background)}; ${handed}` });
  const sliced = (await slices(page)) - slicesBefore;
  outcomes.push({ what: 'each of its slices asked of the scheduler first', ok: sliced >= 1, detail: `${sliced} let through` });

  // A query the scheduler holds before its first slice: it waits, others
  // answer beside it, and its cancel frees it.
  before = (await scheduled(page)).length;
  const held = await page.evaluate(
    async (sql) => {
      const host = (globalThis as HostGlobal).__duckdbHost!;
      const sent = host.query(sql, false);
      let outcome = 'pending';
      sent.answer.then(
        () => (outcome = 'answered'),
        (error: unknown) => (outcome = error instanceof Error ? error.name : 'unknown'),
      );
      // wait: fixed, the held query may not answer in this span
      await new Promise((resolve) => setTimeout(resolve, 500));
      const whileHeld = outcome;
      let beside = 'refused';
      try {
        const answer = await host.query('SELECT 42 AS x', false).answer;
        beside = answer.rows[0]?.[0] ?? 'none';
      } catch (error) {
        beside = error instanceof Error ? error.name : 'unknown';
      }
      const at = performance.now();
      host.cancel(sent.handle);
      try {
        await sent.answer;
        return { whileHeld, beside, name: 'answered', ms: performance.now() - at };
      } catch (error) {
        const ms = performance.now() - at;
        return { whileHeld, beside, name: error instanceof Error ? error.name : 'unknown', ms };
      }
    },
    `SELECT 1 AS x ${HELD}`,
  );
  const log = ((await pluginLog(page)) ?? []).slice(-6).join(', ');
  outcomes.push({ what: 'a query the scheduler holds waits, and others answer beside it', ok: held.whileHeld === 'pending' && held.beside === '42' && log.includes('held'), detail: `held: ${held.whileHeld}; beside it: ${held.beside}` });
  outcomes.push({ what: `its cancel frees it within ${CANCEL_BUDGET_MS} ms`, ok: held.name === 'Cancelled' && held.ms <= CANCEL_BUDGET_MS, detail: `${held.name} in ${held.ms.toFixed(1)} ms` });
  outcomes.push(await fortyTwo(page, 'a query after the cancel answers'));

  // A write the scheduler cuts short between its slices, with no cancel:
  // canceled in DuckDB and rolled back, so no write transaction is left
  // open (a CHECKPOINT answers) and no table made.
  const cut = await ask(page, CUT_SQL);
  const cutSaid = ((await pluginLog(page)) ?? []).includes('cut');
  outcomes.push({ what: 'a write the scheduler cuts short is refused in its words', ok: 'refused' in cut && /test: the scheduler cut it/.test(cut.message) && cutSaid, detail: cells(cut) });
  const checkpoint = await ask(page, 'CHECKPOINT');
  outcomes.push({ what: 'no write transaction is left open: a CHECKPOINT answers', ok: !('refused' in checkpoint), detail: 'refused' in checkpoint ? cells(checkpoint) : 'answered' });
  outcomes.push(await reads(page, 'the cut write left no table', "SELECT count(*) AS n FROM duckdb_tables() WHERE table_name = 'cut'", ['0']));

  // A stop and a retry: the new worker has a scheduler of its own.
  await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.stop());
  await waitStatus(page, 'stopped');
  const all = (await pluginLog(page)) ?? [];
  const ended = all.filter((entry) => entry.startsWith('ended:')).join(', ');
  outcomes.push({ what: 'at a stop, the scheduler is told ended as each plugin is', ok: ended === 'ended:a, ended:b, ended:s', detail: ended });
  before = all.length;
  outcomes.push(await retry(page));
  const again = ((await pluginLog(page)) ?? []).slice(before);
  outcomes.push({
    what: 'at the retry, a new scheduler attached and the new engine\'s queries handed to it',
    ok: again.includes('attach:s') && again.filter((entry) => entry.startsWith('schedule:')).join(' | ').startsWith('schedule:fg:SELECT 42 AS x'),
    detail: again.join(', '),
  });
  outcomes.push(await fortyTwo(page, 'the new engine answers'));
  return outcomes;
}

/** Each way a plugin fails a load, in the order the `broken` case's URL
 *  gives them: the failure's words, and what the page's side must have
 *  done for that load. */
const BROKEN: { mode: string; what: string; message: RegExp; did: string }[] = [
  { mode: 'loader', what: 'a loader that rejects', message: /^DuckDB's plugins didn't load: test: the loader$/, did: 'loader:loader' },
  { mode: 'nolist', what: 'a list that isn\'t one', message: /^DuckDB's plugins aren't a list$/, did: 'loader:nolist' },
  { mode: 'shape', what: 'a fragment that isn\'t a string', message: /^plugin "b": its fragment isn't a string$/, did: 'loader:shape' },
  { mode: 'twice', what: 'a name twice', message: /^plugin "a" is listed twice$/, did: 'loader:twice' },
  { mode: 'throws', what: 'a fragment that throws', message: /plugin "b": test: the fragment/, did: 'loader:throws, attach:a, attach:b, ended:a, ended:b' },
  // The browser's words, and no plugin's name: nothing ran to say whose.
  { mode: 'parse', what: 'a fragment that doesn\'t parse', message: /^DuckDB worker: (?!.*plugin ").+|^DuckDB's worker failed to load$/, did: 'loader:parse, attach:a, attach:b, ended:a, ended:b' },
  { mode: 'attach', what: 'an attach that throws', message: /^plugin "b" couldn't attach: test: the attach$/, did: 'loader:attach, attach:a, ended:a' },
  { mode: 'schedules', what: 'two schedulers', message: /^plugins "s" and "t" both schedule DuckDB's queries$/, did: 'loader:schedules, attach:a, attach:s, attach:t, ended:a, ended:s, ended:t' },
  { mode: 'noschedule', what: 'a schedule that isn\'t a function', message: /^plugin "s": its schedule isn't a function$/, did: 'loader:noschedule, attach:a, attach:s, ended:a, ended:s' },
  { mode: 'unplaced', what: 'an inPlace that rejects', message: /^plugin "b" isn't in place: test: not in place$/, did: 'loader:unplaced, attach:a, attach:b, inPlace:a, placed:a, ended:a, ended:b' },
];

async function brokenCase(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  let before = 0;
  for (const [at, { what, message, did }] of BROKEN.entries()) {
    if (at > 0) await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.retry());
    await waitEvent(page, 'Failed', at);
    await waitStatus(page, 'failed');
    const shown = await status(page);
    const all = (await pluginLog(page)) ?? [];
    const load = all.slice(before).join(', ');
    before = all.length;
    const log = await hostLog(page);
    const down = await page.evaluate(() => (globalThis as HostGlobal).__duckdbHost!.isDown());
    outcomes.push({
      what: `${what}: Failed, never Ready`,
      ok: shown?.name === 'failed' && message.test(shown.message ?? '') && load === did && count(log, 'event', 'Ready') === 0 && count(log, 'event', 'Failed') === at + 1 && down,
      detail: `${shown?.name}: ${shown?.message}; ${load}`,
    });
  }
  outcomes.push(await retry(page));
  const did = ((await pluginLog(page)) ?? []).slice(before).join(', ');
  outcomes.push({ what: 'the load after them, with nothing wrong, is whole', ok: did === PAGE_DID, detail: did });
  const saw = (await workerLog(page)).join(', ');
  outcomes.push({ what: 'its worker ran each fragment', ok: saw === WORKER_SAW, detail: saw });
  outcomes.push(await fortyTwo(page));
  return outcomes;
}

const BROKEN_CHUNK = /engine-[\w-]+\.js|dynamically imported module|Importing a module script failed|error loading dynamically imported|Failed to load resource|net::ERR_FAILED/;
/** Firefox logs the worker's error event as an object, which Playwright
 *  prints as its handle. */
const BROKEN_WORKER = /test: the worker stopped|DuckDB's worker was stopped|^ErrorEvent$|^JSHandle@object$|Uncaught/;
const BROKEN_POLICY = /TrustedScriptURL|Trusted Type|trusted-types|Content.Security.Policy|Refused to/i;
/** DuckDB-Wasm logs its worker's error itself ("error in duckdb worker"),
 *  with no message where the browser gives a script that didn't parse none. */
const BROKEN_PLUGIN = /test: the |plugin "|SyntaxError|Unexpected|error in duckdb worker|^Event$|^ErrorEvent$|^JSHandle@object$|Uncaught/;

/** The refused read, as DuckDB-Wasm logs it and as WebKit does. */
const BROKEN_READ = /Range request for \S+\/data\/unread\.parquet|status of 503/;

const CASES: { name: string; query: string; run: (page: Page) => Promise<Outcome[]>; before?: (context: BrowserContext) => Promise<void>; expected?: RegExp }[] = [
  { name: 'start', query: '', run: startCase },
  { name: 'memory', query: '', run: memoryCase },
  { name: 'files', query: '', run: filesCase },
  { name: 'unread', query: '', run: unreadCase, expected: BROKEN_READ },
  { name: 'host', query: '', run: hostCase, expected: BROKEN_WORKER },
  { name: 'chunk', query: '', run: chunkCase, before: refuseChunk, expected: BROKEN_CHUNK },
  { name: 'unable', query: '', run: unableCase, before: takeExceptions },
  { name: 'stopped', query: '', run: (page) => stoppedCase(page, false), expected: BROKEN_WORKER },
  { name: 'heard', query: '?heard', run: (page) => stoppedCase(page, true), expected: BROKEN_WORKER },
  { name: 'asked', query: '', run: askedCase, expected: BROKEN_WORKER },
  { name: 'loading', query: '', run: loadingCase, expected: BROKEN_WORKER },
  { name: 'lock', query: '?lock', run: lockCase },
  { name: 'trusted', query: '?policy&trusted', run: trustedCase },
  { name: 'untrusted', query: '?policy', run: untrustedCase, expected: BROKEN_POLICY },
  { name: 'plugins', query: '?plugins=order', run: pluginsCase, expected: BROKEN_WORKER },
  { name: 'hold', query: '?plugins=hold', run: holdCase },
  { name: 'schedule', query: '?plugins=schedule,schedule', run: scheduleCase, expected: BROKEN_WORKER },
  { name: 'broken', query: `?plugins=${BROKEN.map(({ mode }) => mode).join(',')}`, run: brokenCase, expected: BROKEN_PLUGIN },
];

// --- The run --------------------------------------------------------------

const BROWSERS: { name: string; type: BrowserType }[] = [
  { name: 'chromium', type: chromium },
  { name: 'firefox', type: firefox },
  { name: 'webkit', type: webkit },
];

/** `--flag a,b` or `--flag=a,b`. */
function list(flag: string): string[] | undefined {
  const at = process.argv.findIndex((arg) => arg === flag || arg.startsWith(`${flag}=`));
  if (at < 0) return undefined;
  const value = process.argv[at]!.includes('=') ? process.argv[at]!.slice(flag.length + 1) : process.argv[at + 1];
  return (value ?? '').split(',').filter(Boolean);
}

const FLAGS = ['--only', '--case'];
const stray = process.argv.slice(2).filter((arg, at, all) => (arg.startsWith('-') ? !FLAGS.includes(arg.split('=')[0]!) : !FLAGS.includes(all[at - 1] ?? '')));
if (stray.length) {
  console.error(`unknown argument ${stray.join(', ')}; takes [--only chromium,firefox,webkit] [--case ${CASES.map((each) => each.name).join(',')}]`);
  process.exit(2);
}
const pick = <T extends { name: string }>(flag: string, all: T[]): T[] => {
  const names = list(flag);
  if (!names) return all;
  const unknown = names.filter((name) => !all.some((each) => each.name === name));
  if (unknown.length || !names.length) {
    console.error(`${flag} takes ${all.map((each) => each.name).join(', ')}; got ${unknown.join(', ') || 'none'}`);
    process.exit(2);
  }
  return all.filter((each) => names.includes(each.name));
};
const browsers = pick('--only', BROWSERS);
const cases = pick('--case', CASES);

if (!existsSync(join(DIST, 'index.html'))) {
  console.error('engines/duckdb/host/web/dist has no build: run `just duckdb build` first');
  process.exit(2);
}

await new Promise<void>((resolve, reject) => {
  server.once('error', reject);
  server.listen(0, 'localhost', resolve);
});
const origin = `http://localhost:${(server.address() as AddressInfo).port}`;

let failures = 0;
const print = (browser: string, part: string, outcome: Outcome) => {
  if (!outcome.ok) failures += 1;
  console.log(`${browser.padEnd(9)}${part.padEnd(10)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
};

const startedAt = Date.now();
for (const { name, type } of browsers) {
  const browser = await type.launch();
  try {
    for (const { name: part, query, run, before, expected } of cases) {
      pageErrors.length = 0;
      excused.length = 0;
      excusedFrom = 0;
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      try {
        const page = await context.newPage();
        page.on('pageerror', (error) => pageErrors.push(error.message));
        page.on('console', (message) => {
          if (message.type() === 'error') pageErrors.push(message.text());
        });
        await context.addInitScript(countWorkerErrors);
        await before?.(context);
        await page.goto(`${origin}/${query}`);
        await waitUntil('the host publishing its calls', page.waitForFunction(() => !!(globalThis as HostGlobal).__duckdbHost, null, { timeout: TIMEOUT }));
        for (const outcome of await run(page)) print(name, part, outcome);
        // Between a break on purpose and its retry an error may be expected; anywhere else, nothing may err.
        const unexpected = pageErrors.filter((error, at) => !(expected && isExcused(at) && expected.test(error)));
        for (const error of unexpected) print(name, part, { what: 'no console error', ok: false, detail: error.split('\n')[0]! });
      } catch (error) {
        print(name, part, { what: 'the case finished', ok: false, detail: said(error) });
      } finally {
        await context.close();
      }
    }
  } finally {
    await browser.close();
  }
}
server.close();
console.log(`${failures ? `\nFAIL: ${failures} check(s)` : '\nPASS'} in ${((Date.now() - startedAt) / 1000).toFixed(0)} s`);
process.exit(failures ? 1 : 0);
