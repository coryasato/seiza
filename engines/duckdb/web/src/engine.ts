/**
 * DuckDB-Wasm in a Web Worker. Only `bridge.ts` imports this, dynamically, on
 * the first bridge call, so this module, DuckDB's JS, its worker, and its
 * wasm are all separate requests that start after first paint.
 *
 * The bundles are self-hosted (Vite emits them into our dist/), never loaded
 * from a CDN: they must work under COEP, and load time must not depend on a
 * third party. `selectBundle` picks EH (wasm exceptions) where the browser
 * supports it, MVP otherwise. The COI (threads) bundle isn't used.
 */

import { AsyncDuckDB, DuckDBDataProtocol, selectBundle, VoidLogger } from '@duckdb/duckdb-wasm';
import ehWorker from '@duckdb/duckdb-wasm/dist/duckdb-browser-eh.worker.js?url';
import mvpWorker from '@duckdb/duckdb-wasm/dist/duckdb-browser-mvp.worker.js?url';
import ehModule from '@duckdb/duckdb-wasm/dist/duckdb-eh.wasm?url';
import mvpModule from '@duckdb/duckdb-wasm/dist/duckdb-mvp.wasm?url';
import type { FileInfo, RemoteFacts } from './bridge.ts';
import { extensionDir } from './extensions.ts';
import { Lanes } from './lanes.ts';
import { TRUSTED_TYPES_POLICIES } from './trusted-types.ts';

/** `base`, if it's a path ending in `/`; Vite's `BASE_URL` without one. */
function extensionBase(base: string = import.meta.env.BASE_URL): string {
  if (!base.startsWith('/') || !base.endsWith('/')) throw new Error(`extensionBase must be a path that starts and ends with "/"; got "${base}"`);
  return base;
}

/** Set when the engine starts loading and when it's open. Rust reads both
 *  (`ENGINE_START_MARK` and `ENGINE_READY_MARK` in `seiza-duckdb`'s
 *  `bridge.rs`) for its events' times; a host's perf scripts can too. */
export const ENGINE_START_MARK = 'duckdb:engine-start';
export const ENGINE_READY_MARK = 'duckdb:engine-ready';

/**
 * HTTP files are read by byte range, never downloaded whole. With DuckDB-Wasm
 * 1.32.0's defaults, a URL is sized by a `bytes=0-0` GET whose answer it then
 * misreads (it looks for the total in Content-Length, not Content-Range), so
 * it falls back to downloading the entire file: all 34 MB of the asteroid
 * sample to show its schema. With these settings it sizes the file with a
 * ranged HEAD (a 206, its `Content-Length` the size) and reads only what
 * queries need; a server without range support fails instead of silently
 * downloading everything. A host whose HEAD isn't a 206 is sized by the
 * worker's wrapper instead (`REMOTE_SIZE_SOURCE`). See docs/DECISIONS.md,
 * "Engine and bridge".
 */
const RANGE_READS_ONLY = { reliableHeadRequests: true, allowFullHTTPReads: false, forceFullHTTPReads: false };

/** What `registerFile` takes: a dropped `File` or a URL (on any origin, as
 *  its address alone or a `RemoteSource`), each to read, or the path of a
 *  file of the origin's private file system, for a query to write
 *  (bridge.ts, `Bridge`). */
export type FileSource = File | string | RemoteSource | StoragePath;

/** A URL to read by range, with how long to wait for its host and a way to
 *  give the open up. The address alone is the same with neither. */
export interface RemoteSource {
  url: string;
  /** How long the host may take to answer what `registerFile` asks of it
   *  before the open is refused (`timeout`), in milliseconds, all of its
   *  requests together; `REMOTE_WAIT_MS` by default. */
  waitMs?: number;
  /** Aborted, gives the open up: `registerFile` rejects with an
   *  `AbortError` and the name is left unregistered, whenever it lands. */
  signal?: AbortSignal;
}

/** How long a URL's host may take to answer `registerFile`, by default. */
export const REMOTE_WAIT_MS = 30_000;

/** How many of a URL's first bytes `registerFile` hands back
 *  (`RemoteFacts.head`), and how many of its last (`tail`: a Parquet file's
 *  footer length and its magic). */
export const REMOTE_HEAD_BYTES = 16;
export const REMOTE_TAIL_BYTES = 8;

/**
 * Why `registerFile` refused a URL, as far as a page can tell:
 * - `network`: a request threw. The browser gives a page no reason: a host
 *   that isn't there, a network that's down, and a host that allows no
 *   other origin (no `Access-Control-Allow-Origin`, on its own answer or a
 *   redirect's) all read alike, and so does Chromium's refusal of a body
 *   compressed against the range it asked for.
 * - `status`: the host answered, with something other than a byte range
 *   (`status`: a 403, a 404, a 416, a 200 that ignored the range).
 * - `page`: the same, and the answer says it's an HTML page (a hub's page
 *   for a file, a sign-in wall) where a file was asked.
 * - `unsized`: the host answers ranges but gives the file's size neither
 *   way: its ranged `HEAD` isn't a 206, and its `GET`'s `Content-Range`
 *   isn't exposed to other origins.
 * - `timeout`: the host didn't answer within the wait.
 */
export type RemoteRefusalKind = 'network' | 'status' | 'page' | 'unsized' | 'timeout';

/** The name of the error `registerFile` rejects with when a URL's host
 *  can't be read by range (Rust: `EngineError::Remote`). Its `kind` and
 *  `status` are for the host to word; its message is the engine's own
 *  plain one, and never holds the address (a signed link's query is a
 *  secret). */
export const REMOTE_REFUSED = 'RemoteRefused';

export class RemoteRefused extends Error {
  override name = REMOTE_REFUSED;
  kind: RemoteRefusalKind;
  /** The host's status, for `status` and `page`; else null. */
  status: number | null;
  constructor(kind: RemoteRefusalKind, status: number | null = null) {
    super(REFUSAL_WORDS[kind](status));
    this.kind = kind;
    this.status = status;
  }
}

const REFUSAL_WORDS: Record<RemoteRefusalKind, (status: number | null) => string> = {
  network: () => "the request failed: the file's host can't be reached, or doesn't allow other sites to read it",
  status: (status) => `the file's host answered ${status} where a byte range (206) was asked`,
  page: (status) => `the file's host answered ${status} with an HTML page where a file was asked`,
  unsized: () => "the file's host gives no size: its ranged HEAD isn't a 206 and its Content-Range isn't exposed",
  timeout: () => "the file's host didn't answer in time",
};

/** A file of the origin's private file system, by its path from the root
 *  (`<dir>/<file>`): DuckDB's worker opens it there itself, since Safari
 *  won't post a `FileSystemFileHandle` to a worker. */
export interface StoragePath {
  storage: string;
}

export interface Engine {
  registerFile(name: string, source: FileSource): Promise<FileInfo>;
  query(sql: string, signal: AbortSignal, options?: QueryOptions): Promise<Uint8Array>;
  /** Stops the worker as its `error` event does (every call in flight
   *  rejected with `ENGINE_STOPPED`, the worker terminated), and rejects
   *  with that stop's error: the first stop's, whether this one or an
   *  earlier one ended it. */
  stop(): Promise<never>;
  dropFile(name: string): Promise<void>;
  readFile(name: string): Promise<Uint8Array>;
}

export interface QueryOptions {
  /**
   * Runs the query only while no foreground query is in flight: DuckDB-Wasm
   * runs pending queries a slice at a time, round-robin, and a background
   * query asks for its next slice only once the foreground ones have
   * answered. A page read then waits for no more than the one background
   * slice already running. It can wait as long as foreground queries keep
   * coming; the host says so where it shows the answer. Off by default.
   */
  background?: boolean;
}

export interface EngineOptions {
  /**
   * The directory under the host's Vite `base` DuckDB loads extensions from,
   * one name with no slashes; `duckdb-ext` by default. Give `duckdb()` and
   * `scripts/extensions.ts` the same name.
   */
  extensionDir?: string;
  /**
   * The path the extension directory sits under, ending in `/`: Vite's
   * `BASE_URL` by default. A host whose builds share one engine path set
   * apart from their own bases names it here (and serves it there).
   */
  extensionBase?: string;
  /**
   * How long DuckDB runs a query before it answers a poll, in milliseconds
   * (DuckDB-Wasm's `queryPollingInterval`), or undefined for DuckDB-Wasm's
   * own. One setting for every query: a page read sent while another query
   * runs waits for at most one slice of it, so a host that runs long
   * queries beside page reads (in the background, `QueryOptions`) sets a
   * short one. On Tycho's release build, 10 ms left a page read beside a
   * background query as fast as one alone (`docs/DECISIONS.md`, "Engine
   * and bridge", 2026-11-27).
   */
  sliceMs?: number;
  /**
   * Called once when a worker that loaded stops (it failed, or `stop` ended
   * it), with the stop's message: the moment it happens, where the calls
   * in flight, if any, only say so as they're rejected. A host passes it to
   * Rust's `Engine::stop_heard`, so a stop with nothing in flight is heard
   * at once rather than at the next call. Not called for a load that
   * fails or is stopped: its warm-up call is in flight and says so. Called
   * in a microtask, never inside the call that stopped the worker.
   */
  stopped?: (message: string) => void;
  /**
   * Pass the engine's two script addresses through its Trusted Types
   * policies (`TRUSTED_TYPES_POLICIES`, `trusted-types.ts`), for a host
   * whose page requires Trusted Types for scripts and names both in its
   * `trusted-types` directive: `new Worker` of the wrapper's `blob:` address
   * on the page, and `importScripts` of DuckDB's worker script in the
   * wrapper. Each policy passes only the address the engine built. Off by
   * default; in a browser without Trusted Types it changes nothing.
   */
  trustedTypes?: boolean;
  /**
   * Hears what DuckDB's worker fetched (a request that failed is none) and
   * what its page's connection policy refused there, which no page sees: a
   * worker's requests are in
   * the worker's own Resource Timing, never the page's, and a
   * `securitypolicyviolation` fires inside the worker alone. With it set,
   * the worker's wrapper observes its own timeline (buffered, so nothing
   * before the observer is lost) and listens for refusals, and posts each
   * to the page as a `WorkerReport` through a port of its own; nothing is
   * wrapped, and each worker started again (a restart) does the same.
   * Called on the page, in the order the worker posted them. Off by
   * default: without it the wrapper holds none of this. WebKit, the policy
   * enforced, fires no event for a connection refused in a worker, so a
   * host there hears none of those.
   */
  watch?: (report: WorkerReport) => void;
  /**
   * Called as DuckDB's wasm arrives, with its bytes so far (decoded, as
   * the worker compiles them), through DuckDB-Wasm's own instantiation
   * progress: at most every 20 ms while chunks come, and not at all where
   * they come faster (DuckDB-Wasm's own throttle), so a quick load may say
   * nothing; with 0 as each load starts. There is no total: the one
   * DuckDB-Wasm reads is the `Content-Length` of a compressed answer. Off
   * by default.
   */
  loading?: (bytes: number) => void;
}

/** What DuckDB's worker reported (`EngineOptions.watch`): a request its
 *  own timeline lists, by its address and its body's decoded size (the
 *  one size every browser gives alike; 0 for another origin's that
 *  doesn't allow its timing), or a connection its policy refused, with the
 *  address as the browser gives it (whole, text from outside) and the
 *  directive that refused it. */
export type WorkerReport = { kind: 'fetched'; url: string; size: number } | { kind: 'refused'; url: string; directive: string };

/** The name of the error every call rejects with once DuckDB's worker has
 *  stopped after loading (Rust: `EngineError::Stopped`). */
export const ENGINE_STOPPED = 'EngineStopped';

/** The message of a stop asked for (`stop`, or `stopping` aborted). */
const STOP_ASKED = "DuckDB's worker was stopped";

function stopError(message: string): Error {
  const error = new Error(message);
  error.name = ENGINE_STOPPED;
  return error;
}

/** Starts DuckDB. If its worker stops after loading, the engine is dead,
 *  and every call rejects with `ENGINE_STOPPED` (bridge.ts then forgets it).
 *  `stopping`, aborted, stops it at any point, loading or loaded: the load
 *  then rejects with `ENGINE_STOPPED` too, never as a failed load. */
export async function startEngine(options: EngineOptions = {}, stopping?: AbortSignal): Promise<Engine> {
  if (stopping?.aborted) throw stopError(STOP_ASKED);
  performance.mark(ENGINE_START_MARK);
  // Before anything loads, so a bad name fails here, not at the first LOAD.
  const extensions = `${extensionBase(options.extensionBase)}${extensionDir(options.extensionDir)}`;
  const bundle = await selectBundle({
    mvp: { mainModule: mvpModule, mainWorker: mvpWorker },
    eh: { mainModule: ehModule, mainWorker: ehWorker },
  });
  if (stopping?.aborted) throw stopError(STOP_ASKED);
  const worker = startWorker(bundle.mainWorker!, options.trustedTypes ?? false, options.watch !== undefined);
  // Its port posted first, before DuckDB's messages (`WATCH_SOURCE`).
  if (options.watch) watchWorker(worker, options.watch);
  const countReads = readCounter(worker);
  // Rejects on the worker's first error, at load or any time after, or at a
  // stop asked for. Every call races it: DuckDB-Wasm never settles a pending
  // call when its worker dies, so without this a crash mid-query (out of
  // memory on a big file, a failed range read) would leave that query
  // pending forever, and so would a wedged worker's.
  let ready = false;
  let ended = false;
  // Each storage open still waiting for the wrapper's answer, ended by a
  // stop (`openInWorker`).
  const opens = new Set<() => void>();
  let stop: (message: string) => void = () => {};
  const workerFailed = new Promise<never>((_, reject) => {
    // The `error` listener's body after loading, and a stop asked for at
    // any time: one stop, however many ask.
    stop = (message) => {
      if (ended) return;
      ended = true;
      reject(stopError(message));
      worker.terminate();
      for (const end of opens) end();
      // After the call that stopped it returns: `stop` may be Rust's,
      // inside an app update, and a host's `stopped` calls into Rust.
      if (ready) queueMicrotask(() => options.stopped?.(message));
    };
    worker.addEventListener('error', (event) => {
      event.preventDefault();
      if (!ready) {
        ended = true;
        reject(new Error(event.message ? `DuckDB worker: ${event.message}` : "DuckDB's worker failed to load"));
        return;
      }
      stop(event.message || "DuckDB's worker stopped");
    });
  });
  workerFailed.catch(() => {}); // Reported through the calls that race it.
  stopping?.addEventListener('abort', () => stop(STOP_ASKED), { once: true });
  const guard = <T>(call: Promise<T>): Promise<T> => Promise.race([call, workerFailed]);

  const db = new AsyncDuckDB(new VoidLogger(), worker);
  // Absolute: the worker's own URL is a blob: URL, which can't resolve paths.
  const mainModule = new URL(bundle.mainModule, location.href).href;
  try {
    await guard(
      (async () => {
        // 0 as this load starts, so a host never shows the last load's
        // figure for this one.
        const loading = options.loading;
        loading?.(0);
        await db.instantiate(mainModule, null, loading && (({ bytesLoaded }) => loading(bytesLoaded)));
        await db.open({
          filesystem: RANGE_READS_ONLY,
          ...(options.sliceMs === undefined ? {} : { query: { queryPollingInterval: options.sliceMs } }),
        });
        await checkOpens(worker);
        await useSelfHostedExtensions(db, extensions);
      })(),
    );
  } catch (error) {
    worker.terminate();
    throw error;
  }
  ready = true;
  performance.mark(ENGINE_READY_MARK);
  const lanes = new Lanes();

  return {
    registerFile: (name, source) =>
      guard(
        (async () => {
          if (typeof source === 'string' || 'url' in source) {
            const remote = typeof source === 'string' ? { url: source } : source;
            const url = new URL(remote.url, location.href).href;
            const { size, facts } = await probeRemote(url, remote.waitMs ?? REMOTE_WAIT_MS, remote.signal);
            const bytesRead = countReads(url);
            await db.registerFileURL(name, url, DuckDBDataProtocol.HTTP, false);
            if (remote.signal?.aborted) {
              // Given up while DuckDB registered it: nothing is left held.
              await db.dropFile(name);
              throw abortError();
            }
            return { name, size, bytesRead, remote: facts };
          }
          if ('storage' in source) {
            // The worker's wrapper opens it (a sync access handle, held
            // until the name is dropped), then DuckDB registers that handle
            // in place of the token (`STORAGE_SOURCE`).
            const { token, size } = await openInWorker(worker, source.storage, opens);
            try {
              await db.registerFileHandle(name, { [STORAGE_TOKEN]: token }, DuckDBDataProtocol.BROWSER_FSACCESS, true);
            } catch (error) {
              // Refused: the handle isn't DuckDB's, so the wrapper closes
              // it, and the host can still remove its file.
              worker.postMessage({ [STORAGE_CLOSE]: { token, refused: true } });
              throw error;
            }
            // DuckDB holds it now: the wrapper only forgets the token.
            worker.postMessage({ [STORAGE_CLOSE]: { token, refused: false } });
            return { name, size, bytesRead: null, remote: null };
          }
          // Read through FileReader as DuckDB asks for byte ranges; never copied whole.
          const bytesRead = source instanceof File ? countReads(fileKey(source)) : null;
          await db.registerFileHandle(name, source, DuckDBDataProtocol.BROWSER_FILEREADER, true);
          return { name, size: source.size, bytesRead, remote: null };
        })(),
      ),
    query: (sql, signal, options) => guard(lanes.run(options?.background ?? false, sql, signal, (between) => runQuery(db, sql, signal, between))),
    stop: () => {
      stop(STOP_ASKED);
      return workerFailed;
    },
    // Neither goes through `lanes`: no query, so nothing of a database's
    // commit (lanes.ts). The worker takes messages in order, so each lands
    // after everything a settled query posted, a canceled one's roll-back
    // included (`runQuery`).
    dropFile: (name) => guard(db.dropFile(name).then(() => {})),
    readFile: (name) =>
      guard(
        (async () => {
          // Asked of a name DuckDB doesn't hold, DuckDB-Wasm 1.32.0's
          // `copyFileToBuffer` makes a one-byte file under it and answers
          // that byte. `globFiles` reads its argument as a pattern, but
          // DuckDB-Wasm's file system knows `*` alone (`?`, `[`, and `]`
          // are themselves), and a name's own `*` matches itself: the name
          // is always among the answer if it's held, and looked for there.
          const held = await db.globFiles(name);
          if (!held.some((file) => file.fileName === name)) throw new Error(`DuckDB holds no file named "${name}"`);
          return db.copyFileToBuffer(name);
        })(),
      ),
  };
}


/**
 * Points DuckDB's extension loading at our origin. Parquet isn't built into
 * DuckDB-Wasm; by default DuckDB would fetch it from extensions.duckdb.org the
 * first time a query needs it. The engine self-hosts everything (its
 * CLAUDE.md), so the repository is the host's base plus its extension
 * directory, on its own origin. DuckDB
 * builds the URL as `<repository>/<version>/<platform>/<name>.duckdb_extension.wasm`.
 *
 * Autoload is off: an extension loads only through an explicit `LOAD`, which
 * Rust sends one at a time (`Engine::load_parquet`). Two failing loads of one
 * extension at once crash DuckDB-Wasm 1.32.0's worker without an error event,
 * and with autoload on, any query could start one. A query that needs an
 * extension nobody loaded fails with a clear error instead.
 */
async function useSelfHostedExtensions(db: AsyncDuckDB, path: string): Promise<void> {
  const repository = new URL(path, location.href).href.replaceAll("'", "''");
  const conn = await db.connectInternal();
  try {
    await db.runQuery(
      conn,
      `SET GLOBAL custom_extension_repository = '${repository}'; ` +
        `SET GLOBAL autoinstall_extension_repository = '${repository}'; ` +
        'SET GLOBAL autoinstall_known_extensions = true; SET GLOBAL autoload_known_extensions = false',
    );
  } finally {
    await db.disconnect(conn);
  }
}

const abortError = () => new DOMException('The open was given up', 'AbortError');

/**
 * Asks a URL's host what DuckDB's worker will ask of it, so a host that
 * can't be read fails here, told apart (`RemoteRefused`), and never at the
 * first query; and reads the file's two ends for the host of the engine,
 * which tells what the file is. Three requests, each sent with
 * `cache: 'reload'`:
 *
 * - **A ranged `HEAD`** (`Range: bytes=0-`), the worker's own sizing
 *   (`RANGE_READS_ONLY`): a 206's `Content-Length` is the file's size, as
 *   it lies, and is readable from any origin. An unranged HEAD isn't asked:
 *   its length may be a compressed body's.
 * - **A `GET` of the first bytes,** beside it: the file's head, and, where
 *   the HEAD wasn't a 206 (a host that answers it 200, or refuses HEAD: a
 *   link signed for GET), the size from its `Content-Range`, which the host
 *   must then expose. The worker's wrapper sizes such a host the same way
 *   (`REMOTE_SIZE_SOURCE`), so what registers here opens there. It must be
 *   a 206 either way: anything else is a missing file, a host without range
 *   support, or a page in the file's place (an SPA fallback's `index.html`
 *   among them).
 * - **A `GET` of the last bytes,** once the size is known.
 *
 * `cache: 'reload'` because Chromium answers a range from a whole
 * compressed body it has cached (one the page fetched whole from a host
 * that sent `Content-Encoding`), against the encoded length: the size reads
 * short and a read past it is a 416, the host asked nothing. A `GET` sent
 * this way replaces the entry (`docs/DECISIONS.md`, "Engine and bridge",
 * 2026-12-10).
 *
 * `waitMs` covers the three together; `signal` gives the open up
 * (an `AbortError`).
 */
async function probeRemote(url: string, waitMs: number, signal: AbortSignal | undefined): Promise<{ size: number; facts: RemoteFacts }> {
  if (signal?.aborted) throw abortError();
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, waitMs);
  const giveUp = () => controller.abort();
  signal?.addEventListener('abort', giveUp, { once: true });
  const ask = async (method: 'HEAD' | 'GET', range: string): Promise<Response> => {
    try {
      return await fetch(url, { method, headers: { Range: range }, cache: 'reload', signal: controller.signal });
    } catch {
      // Cut off, by the host of the engine or the wait; else a TypeError
      // that says only "Failed to fetch" (or "Load failed").
      if (signal?.aborted) throw abortError();
      throw new RemoteRefused(timedOut ? 'timeout' : 'network');
    }
  };
  /** A 206's body, at most `most` bytes of it; any other answer refused. */
  const bytes = async (response: Response, most: number): Promise<Uint8Array> => {
    if (response.status !== 206) {
      void response.body?.cancel();
      const page = response.ok && /^\s*(text\/html|application\/xhtml\+xml)\b/i.test(response.headers.get('Content-Type') ?? '');
      throw new RemoteRefused(page ? 'page' : 'status', response.status);
    }
    try {
      return new Uint8Array(await response.arrayBuffer()).subarray(0, most);
    } catch {
      if (signal?.aborted) throw abortError();
      throw new RemoteRefused(timedOut ? 'timeout' : 'network');
    }
  };
  try {
    // The HEAD's failure is the GET's to tell: a host may refuse HEAD
    // alone, and the GET then sizes the file.
    const [headed, first] = await Promise.all([ask('HEAD', 'bytes=0-').catch((error: unknown) => (error instanceof RemoteRefused ? null : Promise.reject(error))), ask('GET', `bytes=0-${REMOTE_HEAD_BYTES - 1}`)]);
    const head = await bytes(first, REMOTE_HEAD_BYTES);
    const length = headed?.status === 206 ? headed.headers.get('Content-Length') : null;
    const total = length ?? first.headers.get('Content-Range')?.match(/\/(\d+)$/)?.[1];
    if (total == null || !/^\d+$/.test(total)) throw new RemoteRefused('unsized');
    const size = Number(total);
    const tail = size <= REMOTE_HEAD_BYTES ? head.subarray(Math.max(0, head.length - REMOTE_TAIL_BYTES)) : await bytes(await ask('GET', `bytes=${Math.max(0, size - REMOTE_TAIL_BYTES)}-${size - 1}`), REMOTE_TAIL_BYTES);
    const lastModified = (headed?.status === 206 ? headed : first).headers.get('Last-Modified');
    return { size, facts: { lastModified, head, tail } };
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener('abort', giveUp);
    // Whatever is still in flight (a HEAD beside a GET that refused).
    controller.abort();
  }
}

/** The message `readCounter` sends the worker; the worker's wrapper keeps it
 *  from DuckDB. */
const COUNT_MESSAGE = '__duckdbCountReads';

/** How the worker's wrapper names a dropped file. The worker gets its own
 *  copy of the `File`, so identity can't match; these fields do. */
const fileKey = (file: File) => `file:${file.name}\0${file.size}\0${file.lastModified}`;

/**
 * Counts the bytes DuckDB reads from a registered file, for the perf panel's
 * "read X of Y". DuckDB reads inside its worker, with synchronous XHRs (by
 * byte range) for a URL and `FileReaderSync` on slices for a dropped file, so
 * the page never sees them. The worker's wrapper (`startWorker`) counts both
 * into a shared counter per file, which Rust reads with `Atomics.load`: the
 * counter rides on `registerFile`'s answer, so it needs no call of its own
 * (rule 2). Null without cross-origin isolation (no `SharedArrayBuffer`),
 * which every host has (it must send COOP/COEP; the engine's CLAUDE.md).
 */
function readCounter(worker: Worker): (key: string) => BigInt64Array | null {
  return (key) => {
    if (typeof SharedArrayBuffer === 'undefined') return null;
    const counter = new BigInt64Array(new SharedArrayBuffer(8));
    // Ordered before DuckDB's register message, so no read goes uncounted.
    worker.postMessage({ [COUNT_MESSAGE]: { key, counter } });
    return counter;
  };
}

/**
 * The worker's side of `readCounter`, run before DuckDB's script. Wraps
 * `XMLHttpRequest` (counting each GET's response body) and `FileReaderSync`
 * (counting each read of a slice of a counted file: `Blob.prototype.slice` is
 * wrapped to remember a slice's file). Runs as worker source, so it's plain JS.
 */
const COUNT_READS_SOURCE = `{
const counters = new Map();
const roots = new WeakMap();
const fileKey = (file) => 'file:' + file.name + '\\0' + file.size + '\\0' + file.lastModified;
const add = (key, bytes) => {
  const counter = key && counters.get(key);
  if (counter && bytes > 0) Atomics.add(counter, 0, BigInt(bytes));
};
self.addEventListener('message', (event) => {
  const message = event.data && event.data[${JSON.stringify(COUNT_MESSAGE)}];
  if (!message) return;
  event.stopImmediatePropagation();
  counters.set(message.key, message.counter);
});
const open = XMLHttpRequest.prototype.open;
XMLHttpRequest.prototype.open = function (method, url, ...rest) {
  this.__duckdbCountKey = String(method).toUpperCase() === 'GET' ? String(url) : null;
  return open.call(this, method, url, ...rest);
};
const send = XMLHttpRequest.prototype.send;
XMLHttpRequest.prototype.send = function (...args) {
  const result = send.apply(this, args);
  if (this.__duckdbCountKey && this.readyState === 4 && this.response) add(this.__duckdbCountKey, this.response.byteLength);
  return result;
};
const slice = Blob.prototype.slice;
Blob.prototype.slice = function (...args) {
  const part = slice.apply(this, args);
  roots.set(part, roots.get(this) ?? this);
  return part;
};
const read = FileReaderSync.prototype.readAsArrayBuffer;
FileReaderSync.prototype.readAsArrayBuffer = function (blob) {
  const bytes = read.call(this, blob);
  const root = roots.get(blob) ?? blob;
  if (root instanceof File) add(fileKey(root), bytes.byteLength);
  return bytes;
};
}
`;

/**
 * The worker's side of a URL's size, run before DuckDB's script, after
 * `COUNT_READS_SOURCE` (whose wrappers it calls). DuckDB-Wasm 1.32.0 sizes a
 * URL's file as it opens it with a synchronous ranged `HEAD` (`Range:
 * bytes=0-`), wants a 206 with `Content-Length`, and, with range-only reads
 * (`RANGE_READS_ONLY`), has no other way: a host that answers that HEAD 200
 * (Hugging Face's `resolve` addresses) or refuses HEAD (a link signed for
 * GET alone) fails every query, "Failed to open file". Where such a HEAD
 * isn't a 206 with a length, or throws, this asks a `GET` of the first byte
 * and, if that is a 206 whose `Content-Range` is readable, answers DuckDB
 * as the HEAD would have: a 206, the range's total as `Content-Length`, the
 * GET's `Last-Modified`. Otherwise the HEAD's own answer stands (or its
 * throw), and the open fails in DuckDB's words. `probeRemote` asks the
 * same of a host before a URL is registered, so one that registers opens.
 */
const REMOTE_SIZE_SOURCE = `{
const open = XMLHttpRequest.prototype.open;
const setRequestHeader = XMLHttpRequest.prototype.setRequestHeader;
const send = XMLHttpRequest.prototype.send;
XMLHttpRequest.prototype.open = function (method, url, ...rest) {
  // Synchronous HEADs alone: DuckDB's.
  this.__seizaHead = String(method).toUpperCase() === 'HEAD' && rest[0] === false ? { url: String(url), ranged: false } : null;
  return open.call(this, method, url, ...rest);
};
XMLHttpRequest.prototype.setRequestHeader = function (name, value) {
  if (this.__seizaHead && String(name).toLowerCase() === 'range') this.__seizaHead.ranged = true;
  return setRequestHeader.call(this, name, value);
};
XMLHttpRequest.prototype.send = function (...args) {
  const head = this.__seizaHead;
  if (!head || !head.ranged) return send.apply(this, args);
  let threw = null;
  try {
    send.apply(this, args);
    if (this.status === 206 && this.getResponseHeader('Content-Length') !== null) return;
  } catch (error) {
    threw = error;
  }
  let total = null;
  const get = new XMLHttpRequest();
  try {
    get.open('GET', head.url, false);
    get.setRequestHeader('Range', 'bytes=0-0');
    get.send(null);
    const range = get.status === 206 ? get.getResponseHeader('Content-Range') : null;
    total = range && /\\/(\\d+)$/.exec(range);
  } catch (error) {
    total = null;
  }
  if (!total) {
    if (threw) throw threw;
    return;
  }
  const answers = { 'content-length': total[1], 'last-modified': get.getResponseHeader('Last-Modified') };
  Object.defineProperty(this, 'status', { configurable: true, value: 206 });
  Object.defineProperty(this, 'getResponseHeader', { configurable: true, value: (name) => answers[String(name).toLowerCase()] ?? null });
};
}
`;

/** The message `checkOpens` sends the worker, with a port for the answer;
 *  the worker's wrapper keeps it from DuckDB. */
const OPEN_CHECK_MESSAGE = '__duckdbOpenCheck';

/**
 * A worker name that leaves part of `OPEN_FILE_SOURCE` out, for a check
 * that shows what it does (Tycho's `perf/heap.ts`): `without-wrapper`
 * leaves `openFile` as DuckDB-Wasm ships it, `without-patch` keeps the
 * guard alone. A host never names the worker.
 */
export const WITHOUT_PREFIX = 'seiza-duckdb:';

/** The property the wrapper sets on DuckDB-Wasm's runtime once it's
 *  installed: `patch`, or `guard` under `without-patch`; absent without
 *  the wrapper. A check reads it to know its control took effect, and the
 *  wrapper to install once. */
export const OPEN_FILE_MARK = '__seizaOpenFile';

/**
 * The worker's side of a file's open past 2 GiB of heap, run before DuckDB's
 * script. DuckDB-Wasm 1.32.0's runtime (`DUCKDB_RUNTIME.openFile`, which
 * DuckDB calls to open any registered file) mallocs 24 bytes and writes the
 * file's size, a data pointer, and a time into them as
 * `mod.HEAPF64[(ptr >> 3) + i]`: a signed shift, so for a pointer at or past
 * 2^31 the index is negative and the write does nothing. DuckDB then reads a
 * size nobody wrote, 0: a Parquet read fails ("file size: 0") and a
 * `CREATE TABLE … AS` over a CSV stores no rows and says nothing. A wasm
 * heap never shrinks, so once a build has taken it past 2 GiB, every open
 * after is a coin toss (`docs/DECISIONS.md`, "Engine and bridge",
 * 2026-12-04; fixed upstream on DuckDB-Wasm's main, in no release yet).
 *
 * - **The patch:** for the length of each `openFile` call, `mod.HEAPF64` is
 *   a view whose write at a negative index lands where it was meant (the
 *   index plus 2^29, the shift taken unsigned). It follows the heap if the
 *   call grows it (Emscripten assigns `Module.HEAPF64` anew), and the
 *   module's own array is put back after.
 * - **The guard:** after every open, each value the call wrote is read back
 *   where DuckDB reads it (the pointer taken unsigned). If one differs, the
 *   open fails as the runtime's own failures do (`duckdb_web_fail_with`,
 *   then a null answer), so a query fails loudly, never reads an empty file.
 * - **The self-check:** the main side asks once DuckDB is open
 *   (`checkOpens`); the answer is the reason the wrapper isn't in place
 *   (no runtime published, no `openFile` on it, no module seen, a `HEAPF64`
 *   it can't swap), and the engine fails to load with it rather than run
 *   unguarded. The module is taken from `testPlatformFeature`, which DuckDB
 *   calls as it opens.
 */
const OPEN_FILE_SOURCE = `{
const without = self.name.startsWith(${JSON.stringify(WITHOUT_PREFIX)}) ? self.name.slice(${WITHOUT_PREFIX.length}) : '';
let runtime = null;
let module = null;
let installFailed = null;
const SHIFT = 2 ** 29;
const MARK = ${JSON.stringify(OPEN_FILE_MARK)};
const unsigned = (index) => (index < 0 ? index + SHIFT : index);
const swapHeap = (mod, onWrite) => {
  let heap = mod.HEAPF64;
  const view = () =>
    new Proxy(heap, {
      set(_, key, value) {
        const index = typeof key === 'string' ? Number(key) : NaN;
        if (!Number.isInteger(index)) return Reflect.set(heap, key, value);
        onWrite(index, value);
        heap[without === 'without-patch' ? index : unsigned(index)] = value;
        return true;
      },
      get(_, key) {
        const value = Reflect.get(heap, key);
        return typeof value === 'function' ? value.bind(heap) : value;
      },
    });
  let current = view();
  Object.defineProperty(mod, 'HEAPF64', {
    configurable: true,
    enumerable: true,
    get: () => current,
    set(next) {
      heap = next;
      current = view();
    },
  });
  return () => {
    Object.defineProperty(mod, 'HEAPF64', { configurable: true, enumerable: true, writable: true, value: heap });
    return heap;
  };
};
const install = (given) => {
  if (given && given[MARK]) return;
  const open = given && given.openFile;
  const feature = given && given.testPlatformFeature;
  if (typeof open !== 'function') throw new Error("DuckDB-Wasm's runtime has no openFile");
  if (typeof feature !== 'function') throw new Error("DuckDB-Wasm's runtime has no testPlatformFeature to find its module by");
  given.testPlatformFeature = function (mod, ...rest) {
    if (mod && typeof mod === 'object' && 'HEAPF64' in mod) module = mod;
    return feature.call(this, mod, ...rest);
  };
  given.openFile = function (mod, ...rest) {
    const writes = new Map();
    const restore = swapHeap(mod, (index, value) => writes.set(index, value));
    let answer;
    let heap;
    try {
      answer = open.call(this, mod, ...rest);
    } finally {
      heap = restore();
    }
    for (const [index, value] of writes) {
      if (Object.is(heap[unsigned(index)], value)) continue;
      mod.ccall('duckdb_web_fail_with', null, ['string'], ['its size was lost opening it past 2 GiB of DuckDB\\'s memory']);
      // Freed as the open would have been closed: its 24 bytes, and the
      // buffer its second value points to, if any.
      const data = writes.get((answer >> 3) + 1);
      if (data) mod._free(data);
      mod._free(answer);
      return 0;
    }
    return answer;
  };
  given[MARK] = without === 'without-patch' ? 'guard' : 'patch';
};
Object.defineProperty(self, 'DUCKDB_RUNTIME', {
  configurable: true,
  get: () => runtime,
  set(given) {
    runtime = given;
    if (without === 'without-wrapper') return;
    try {
      install(given);
    } catch (error) {
      installFailed = error.message;
    }
  },
});
const openCheck = () => {
  if (without === 'without-wrapper') return null;
  if (installFailed) return installFailed;
  if (!runtime) return "DuckDB-Wasm published no runtime";
  if (!module) return "DuckDB-Wasm's module wasn't seen";
  if (typeof module.ccall !== 'function') return "DuckDB-Wasm's module has no ccall";
  try {
    // Swapped, assigned as a heap's growth assigns it, and put back: no
    // write reaches the heap.
    const own = module.HEAPF64;
    const restore = swapHeap(module, () => {});
    const swapped = module.HEAPF64 !== own;
    module.HEAPF64 = own;
    const back = restore();
    if (!swapped || back !== own || module.HEAPF64 !== own) return "DuckDB-Wasm's HEAPF64 couldn't be swapped and put back";
  } catch (error) {
    return "DuckDB-Wasm's HEAPF64 couldn't be swapped: " + error.message;
  }
  return null;
};
self.addEventListener('message', (event) => {
  const port = event.data && event.data[${JSON.stringify(OPEN_CHECK_MESSAGE)}];
  if (!port) return;
  event.stopImmediatePropagation();
  port.postMessage(openCheck());
});
}
`;

/** The messages `openInWorker` and a refused register send the worker's
 *  wrapper (`STORAGE_SOURCE`), which keeps them from DuckDB; and the key of
 *  the token DuckDB's register message carries in place of a handle. */
const STORAGE_OPEN = '__seizaStorageOpen';
const STORAGE_CLOSE = '__seizaStorageClose';
const STORAGE_TOKEN = '__seizaStorageToken';

/**
 * The worker's side of a file registered to write, run before DuckDB's
 * script. Safari 26.6 won't post a `FileSystemFileHandle` to a worker
 * ("The object can not be cloned"), so the worker opens the file itself,
 * by its path in the origin's private file system (`docs/DECISIONS.md`,
 * "Engine and bridge", 2026-12-10):
 *
 * - **The open** (`STORAGE_OPEN`, with a path, a token, and a port): walks
 *   `navigator.storage.getDirectory()` to the file, creating nothing, takes
 *   a sync access handle, keeps it under the token, and answers its size or
 *   the error's words.
 * - **The swap:** DuckDB-Wasm's own `REGISTER_FILE_HANDLE` message then
 *   arrives with `{ [STORAGE_TOKEN]: token }` as its handle; this listener,
 *   added before DuckDB's `onmessage`, puts the handle in its place, which
 *   DuckDB takes as it is (a `FileSystemSyncAccessHandle`). Synchronous, so
 *   DuckDB's messages keep their order. A token with no handle becomes
 *   null, which DuckDB refuses.
 * - **The close** (`STORAGE_CLOSE`), once the register has settled: the
 *   token is forgotten, and the handle closed if DuckDB refused it, as the
 *   bridge says (DuckDB's own record of what it holds is private).
 */
const STORAGE_SOURCE = `{
const opened = new Map();
const words = (error) => (error && error.name ? error.name + ': ' + error.message : String(error));
self.addEventListener('message', (event) => {
  const data = event.data;
  const open = data && data[${JSON.stringify(STORAGE_OPEN)}];
  if (open) {
    event.stopImmediatePropagation();
    (async () => {
      const parts = open.path.split('/');
      if (parts.some((part) => part === '' || part === '.' || part === '..')) throw new Error('not a path in the storage: "' + open.path + '"');
      let directory = await navigator.storage.getDirectory();
      for (const part of parts.slice(0, -1)) directory = await directory.getDirectoryHandle(part);
      const file = await directory.getFileHandle(parts[parts.length - 1]);
      const handle = await file.createSyncAccessHandle();
      let size;
      try {
        size = handle.getSize();
      } catch (error) {
        // Nothing would close it after a failed open.
        handle.close();
        throw error;
      }
      opened.set(open.token, handle);
      return size;
    })().then(
      (size) => open.port.postMessage({ size }),
      (error) => open.port.postMessage({ error: words(error) }),
    );
    return;
  }
  const close = data && data[${JSON.stringify(STORAGE_CLOSE)}];
  if (close) {
    event.stopImmediatePropagation();
    const handle = opened.get(close.token);
    opened.delete(close.token);
    if (handle && close.refused) handle.close();
    return;
  }
  if (data && data.type === 'REGISTER_FILE_HANDLE' && Array.isArray(data.data)) {
    const given = data.data[1];
    const token = given && typeof given === 'object' ? given[${JSON.stringify(STORAGE_TOKEN)}] : undefined;
    if (token === undefined) return;
    data.data[1] = opened.get(token) ?? null;
  }
});
}
`;

/** Each open asked of the worker's wrapper, for its token. */
let storageOpens = 0;

/** Asks the worker's wrapper to open `path` (`STORAGE_SOURCE`): its token
 *  and the file's size, or a rejection in the browser's words. Waiting, it
 *  sits in `opens`, which a stop runs to end it (the worker never answers
 *  then). */
function openInWorker(worker: Worker, path: string, opens: Set<() => void>): Promise<{ token: number; size: number }> {
  const token = ++storageOpens;
  const { port1, port2 } = new MessageChannel();
  const answer = new Promise<{ token: number; size: number }>((resolve, reject) => {
    const end = () => {
      opens.delete(end);
      port1.close();
      reject(stopError(STOP_ASKED));
    };
    opens.add(end);
    port1.onmessage = ({ data }: MessageEvent<{ size: number } | { error: string }>) => {
      opens.delete(end);
      port1.close();
      if ('error' in data) reject(new Error(`Couldn't open ${path} in the browser's storage: ${data.error}`));
      else resolve({ token, size: data.size });
    };
  });
  worker.postMessage({ [STORAGE_OPEN]: { path, token, port: port2 } }, [port2]);
  return answer;
}

/** How long `checkOpens` waits for the worker's answer. */
const OPEN_CHECK_MS = 10_000;

/** Asks the worker's wrapper whether `OPEN_FILE_SOURCE` is in place; rejects
 *  with the reason if it isn't. Asked once DuckDB is open. */
function checkOpens(worker: Worker): Promise<void> {
  const { port1, port2 } = new MessageChannel();
  const answer = new Promise<void>((resolve, reject) => {
    // The worker answers at once, DuckDB being open; a wrapper that never
    // ran never answers.
    const timer = setTimeout(() => {
      port1.close();
      reject(new Error("DuckDB couldn't be made to open files safely: its worker didn't answer the check"));
    }, OPEN_CHECK_MS);
    port1.onmessage = ({ data }: MessageEvent<string | null>) => {
      clearTimeout(timer);
      port1.close();
      if (data === null) resolve();
      else reject(new Error(`DuckDB couldn't be made to open files safely: ${data}`));
    };
  });
  worker.postMessage({ [OPEN_CHECK_MESSAGE]: port2 }, [port2]);
  return answer;
}

/**
 * Starts DuckDB's worker script inside a small classic worker that reports
 * unhandled promise rejections as errors, counts the bytes DuckDB reads
 * (`readCounter`), sizes a URL's file whose host answers no ranged HEAD
 * (`REMOTE_SIZE_SOURCE`), keeps a file opened past 2 GiB of heap whole
 * (`OPEN_FILE_SOURCE`), and opens a file to write by its path
 * (`STORAGE_SOURCE`); with `watch` (`EngineOptions.watch`), first of all,
 * it reports the worker's own requests and refusals (`WATCH_SOURCE`).
 *
 * DuckDB-Wasm 1.32.0 doesn't reject `instantiate` when its worker fails: a
 * worker script that doesn't load, or a wasm fetch that fails (DuckDB fetches
 * it in a promise nothing awaits), would leave the load pending forever and
 * the UI on "Engine loading…". Both now fire `error` on the `Worker`. The
 * wrapper is a blob: URL, not a Vite worker entry, because Vite's dev server
 * serves workers as ES modules, and those can't `importScripts`. With
 * `trusted` (`EngineOptions.trustedTypes`), both script addresses pass
 * through the engine's Trusted Types policies.
 */
function startWorker(scriptUrl: string, trusted: boolean, watch: boolean): Worker {
  const script = new URL(scriptUrl, location.href).href;
  const source =
    `self.addEventListener('unhandledrejection', (event) => self.reportError(event.reason));\n` +
    (watch ? WATCH_SOURCE : '') +
    COUNT_READS_SOURCE +
    REMOTE_SIZE_SOURCE +
    OPEN_FILE_SOURCE +
    STORAGE_SOURCE +
    `importScripts(${trusted ? scriptPolicySource(script) : JSON.stringify(script)});\n`;
  // Not revoked: that could race the worker's own fetch of it; it's one small blob.
  const url = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
  return new Worker((trusted ? workerScriptUrl(url) : url) as string);
}

/** The message `watchWorker` sends the worker, with the port its reports
 *  come back on; the worker's wrapper keeps it from DuckDB. */
const WATCH_MESSAGE = '__seizaWatch';

/**
 * The worker's side of `EngineOptions.watch`, run first in the wrapper, so
 * its listener is there before DuckDB's script is imported: each request
 * the worker's own timeline lists (a buffered observer, so the import's
 * own entry, made before it, is heard too) and each connection the
 * policy refuses there, posted to the page as a `WorkerReport` once its
 * port arrives (`WATCH_MESSAGE`, the page's first message), queued until
 * then. Nothing is wrapped. The timeline is cleared as it is read, so a
 * long read of a remote file never fills its buffer. Runs as worker
 * source, so it's plain JS.
 */
const WATCH_SOURCE = `{
const queue = [];
let port = null;
const post = (report) => (port ? port.postMessage(report) : queue.push(report));
self.addEventListener('message', (event) => {
  const given = event.data && event.data[${JSON.stringify(WATCH_MESSAGE)}];
  if (!given) return;
  event.stopImmediatePropagation();
  port = given;
  for (const report of queue.splice(0)) port.postMessage(report);
});
self.addEventListener('securitypolicyviolation', (event) =>
  post({ kind: 'refused', url: String(event.blockedURI || ''), directive: String(event.effectiveDirective || event.violatedDirective || '') }),
);
try {
  // A request that failed (the network cut) fetched nothing: its status
  // where the browser gives one, else no body and no bytes over the wire.
  const arrived = (entry) =>
    entry.responseStatus > 0 ? entry.responseStatus < 400 : (entry.decodedBodySize || 0) > 0 || (entry.transferSize || 0) > 0;
  new PerformanceObserver((list) => {
    for (const entry of list.getEntries()) if (arrived(entry)) post({ kind: 'fetched', url: entry.name, size: entry.decodedBodySize || 0 });
    performance.clearResourceTimings();
  }).observe({ type: 'resource', buffered: true });
} catch (error) {
  // No timeline in this worker: nothing to report of it.
}
}
`;

/** Hands the worker's wrapper the port its reports come on
 *  (`WATCH_SOURCE`), and passes each one on to `watch`. Posted before any
 *  of DuckDB's messages, which the wrapper keeps it from. */
function watchWorker(worker: Worker, watch: (report: WorkerReport) => void): void {
  const { port1, port2 } = new MessageChannel();
  port1.onmessage = ({ data }: MessageEvent<WorkerReport>) => {
    if (data && (data.kind === 'fetched' || data.kind === 'refused')) watch(data);
  };
  worker.postMessage({ [WATCH_MESSAGE]: port2 }, [port2]);
}

/** The browser's Trusted Types, where it has them (no lib types needed). */
interface TrustedTypes {
  createPolicy(name: string, rules: { createScriptURL: (input: string) => string }): { createScriptURL(input: string): unknown };
}

/** The page's policy and the `blob:` addresses it passes (each one
 *  `startWorker` made, once), made once a page: a name made twice throws.
 *  Kept on the global, not in this module, since a Retry after a failed
 *  chunk imports this module again under a new query (`bridge.ts`), a new
 *  instance whose own variables start empty. */
interface WorkerPolicy {
  policy: { createScriptURL(input: string): unknown };
  made: Set<string>;
}
const WORKER_POLICY_SLOT = Symbol.for(TRUSTED_TYPES_POLICIES.WORKER);

/** `url`, a `blob:` address `startWorker` just made, as the page's policy
 *  passes it; itself where the browser has no Trusted Types. */
function workerScriptUrl(url: string): unknown {
  const types = (globalThis as { trustedTypes?: TrustedTypes }).trustedTypes;
  if (!types) return url;
  const slot = globalThis as unknown as Record<symbol, WorkerPolicy | undefined>;
  let kept = slot[WORKER_POLICY_SLOT];
  if (!kept) {
    const made = new Set<string>();
    const policy = types.createPolicy(TRUSTED_TYPES_POLICIES.WORKER, {
      createScriptURL: (input) => {
        if (!made.delete(input)) throw new TypeError(`${TRUSTED_TYPES_POLICIES.WORKER} passes only a worker address the engine made`);
        return input;
      },
    });
    kept = slot[WORKER_POLICY_SLOT] = { policy, made };
  }
  kept.made.add(url);
  return kept.policy.createScriptURL(url);
}

/** The wrapper's expression for DuckDB's script `script`, through a
 *  policy the wrapper makes once (one worker, one policy) that passes that
 *  address alone; the address itself where the worker has no Trusted Types. */
function scriptPolicySource(script: string): string {
  const address = JSON.stringify(script);
  const name = JSON.stringify(TRUSTED_TYPES_POLICIES.SCRIPT);
  return (
    `(self.trustedTypes ? self.trustedTypes.createPolicy(${name}, { createScriptURL: (input) => { ` +
    `if (input !== ${address}) throw new TypeError(${JSON.stringify(`${TRUSTED_TYPES_POLICIES.SCRIPT} passes only DuckDB's own worker script`)}); return input; } })` +
    `.createScriptURL(${address}) : ${address})`
  );
}

/** What a canceled query's connection runs so DuckDB rolls it back
 *  (`runQuery`): any statement does. */
const ROLL_BACK_CANCELED = 'SELECT 1';

/**
 * Runs one query on its own connection, so queries can interleave and each
 * can be cancelled alone. DuckDB-Wasm executes a pending query in slices
 * (`pollPendingQuery`); a cancel lands between two slices, and `between`
 * runs before the first and between each two (a background query waits
 * there).
 *
 * A canceled query's connection runs one more statement before it's
 * closed. DuckDB-Wasm 1.32.0's `cancelPendingQuery` drops the pending
 * result and leaves the query's transaction open, and `disconnect` doesn't
 * end it: a canceled `CREATE TABLE … AS` then holds a write transaction
 * on its database for the rest of the session, under which nothing there is
 * checkpointed, so every later table is stored uncompressed and none is
 * freed when it's dropped. The connection's next statement makes DuckDB
 * clean up the canceled one first, rolling it back (`docs/DECISIONS.md`,
 * "Engine and bridge").
 */
async function runQuery(db: AsyncDuckDB, sql: string, signal: AbortSignal, between: () => Promise<void>): Promise<Uint8Array> {
  await between();
  const conn = await db.connectInternal();
  const onAbort = () => void db.cancelPendingQuery(conn).catch(() => {});
  signal.addEventListener('abort', onAbort, { once: true });
  try {
    signal.throwIfAborted();
    // The schema message, once the result is ready…
    let header = await db.startPendingQuery(conn, sql, false);
    while (header === null) {
      signal.throwIfAborted();
      await between();
      header = await db.pollPendingQuery(conn);
    }
    signal.throwIfAborted();
    // …then one message per record batch, until an empty chunk. The query
    // isn't pending any more, so DuckDB can't cancel it; stop fetching instead.
    const chunks = [header];
    for (;;) {
      signal.throwIfAborted();
      const chunk = await db.fetchQueryResults(conn);
      if (chunk === null) continue;
      if (chunk.length === 0) break;
      chunks.push(chunk);
    }
    return concat(chunks);
  } finally {
    signal.removeEventListener('abort', onAbort);
    // Posted before the disconnect, and the worker takes messages in order.
    if (signal.aborted) void db.runQuery(conn, ROLL_BACK_CANCELED).catch(() => {});
    void db.disconnect(conn).catch(() => {});
  }
}

function concat(chunks: Uint8Array[]): Uint8Array {
  if (chunks.length === 1) return chunks[0]!;
  const out = new Uint8Array(chunks.reduce((sum, chunk) => sum + chunk.length, 0));
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}
