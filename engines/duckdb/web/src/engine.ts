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
import type { FileInfo } from './bridge.ts';
import { extensionDir } from './extensions.ts';
import { Lanes } from './lanes.ts';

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
 * ranged HEAD (the Worker answers 206) and reads only what queries need; a
 * server without range support fails instead of silently downloading
 * everything. See docs/DECISIONS.md, "Engine and bridge".
 */
const RANGE_READS_ONLY = { reliableHeadRequests: true, allowFullHTTPReads: false, forceFullHTTPReads: false };

/** What `registerFile` takes: a dropped `File` or a URL, each to read, or a
 *  file of the origin's private file system, for a query to write
 *  (bridge.ts, `Bridge`). */
export type FileSource = File | string | FileSystemFileHandle;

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
   * The message `registerFile` rejects with when a URL's server answers its
   * range probe with `response` (anything but a 206), or undefined for the
   * generic one. A host whose server can refuse on purpose (a pause switch,
   * say) says so to its users here.
   */
  refusal?: (response: Response) => string | undefined;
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
}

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
  const worker = startWorker(bundle.mainWorker!);
  const countReads = readCounter(worker);
  // Rejects on the worker's first error, at load or any time after, or at a
  // stop asked for. Every call races it: DuckDB-Wasm never settles a pending
  // call when its worker dies, so without this a crash mid-query (out of
  // memory on a big file, a failed range read) would leave that query
  // pending forever, and so would a wedged worker's.
  let ready = false;
  let ended = false;
  let stop: (message: string) => void = () => {};
  const workerFailed = new Promise<never>((_, reject) => {
    // The `error` listener's body after loading, and a stop asked for at
    // any time: one stop, however many ask.
    stop = (message) => {
      if (ended) return;
      ended = true;
      reject(stopError(message));
      worker.terminate();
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
        await db.instantiate(mainModule);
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
          if (typeof source === 'string') {
            const url = new URL(source, location.href).href;
            const size = await remoteSize(url, options.refusal);
            const bytesRead = countReads(url);
            await db.registerFileURL(name, url, DuckDBDataProtocol.HTTP, false);
            return { name, size, bytesRead };
          }
          if (isFileHandle(source)) {
            // The worker opens it here (a sync access handle, which only a
            // file of the origin's private file system gives: a picked
            // file's is refused, and so is this call) and keeps it open
            // until the name is dropped. Its size before that, since the
            // open is exclusive.
            const { size } = await source.getFile();
            await db.registerFileHandle(name, source, DuckDBDataProtocol.BROWSER_FSACCESS, true);
            return { name, size, bytesRead: null };
          }
          // Read through FileReader as DuckDB asks for byte ranges; never copied whole.
          const bytesRead = source instanceof File ? countReads(fileKey(source)) : null;
          await db.registerFileHandle(name, source, DuckDBDataProtocol.BROWSER_FILEREADER, true);
          return { name, size: source.size, bytesRead };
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

/** Whether `source` is a `FileSystemFileHandle`, where the browser has them. */
function isFileHandle(source: FileSource): source is FileSystemFileHandle {
  return typeof FileSystemFileHandle !== 'undefined' && source instanceof FileSystemFileHandle;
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

/**
 * Checks that a remote file exists and can be read by byte range (DuckDB reads
 * remote files only that way), and returns its size from `Content-Range`.
 * Anything but a `206` fails here rather than at the first query: a missing
 * file, a server without range support, or an SPA fallback that answers every
 * path with `index.html` (Vite's dev and preview servers do).
 */
async function remoteSize(url: string, refusal: EngineOptions['refusal']): Promise<number | null> {
  let response: Response;
  try {
    response = await fetch(url, { headers: { Range: 'bytes=0-0' } });
  } catch {
    // A TypeError that says only "Failed to fetch" (or "Load failed").
    throw new Error("the network request failed. Check the connection, then try again");
  }
  // Only the headers are needed; a server that ignored the range would send it all.
  void response.body?.cancel();
  if (response.status !== 206) {
    const message = refusal?.(response);
    if (message !== undefined) throw new Error(message);
    throw new Error(`Can't read ${url}: expected a byte-range (206) response, got ${response.status} ${response.statusText}`);
  }
  const total = response.headers.get('Content-Range')?.match(/\/(\d+)$/)?.[1];
  return total === undefined ? null : Number(total);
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
 * (`readCounter`), and keeps a file opened past 2 GiB of heap whole
 * (`OPEN_FILE_SOURCE`).
 *
 * DuckDB-Wasm 1.32.0 doesn't reject `instantiate` when its worker fails: a
 * worker script that doesn't load, or a wasm fetch that fails (DuckDB fetches
 * it in a promise nothing awaits), would leave the load pending forever and
 * the UI on "Engine loading…". Both now fire `error` on the `Worker`. The
 * wrapper is a blob: URL, not a Vite worker entry, because Vite's dev server
 * serves workers as ES modules, and those can't `importScripts`.
 */
function startWorker(scriptUrl: string): Worker {
  const script = new URL(scriptUrl, location.href).href;
  const source =
    `self.addEventListener('unhandledrejection', (event) => self.reportError(event.reason));\n` +
    COUNT_READS_SOURCE +
    OPEN_FILE_SOURCE +
    `importScripts(${JSON.stringify(script)});\n`;
  // Not revoked: that could race the worker's own fetch of it; it's one small blob.
  return new Worker(URL.createObjectURL(new Blob([source], { type: 'text/javascript' })));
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
