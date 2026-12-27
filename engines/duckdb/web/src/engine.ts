/**
 * DuckDB-Wasm in a Web Worker. Only `bridge.ts` imports this, dynamically, on
 * the first bridge call, so this module, DuckDB's JS, its worker, and its
 * wasm are all separate requests that start after first paint.
 *
 * The bundles are self-hosted (Vite emits them into our dist/), never loaded
 * from a CDN: they must work under COEP, and load time must not depend on a
 * third party. The bundle is `base` (one thread), which needs wasm
 * exceptions: a browser without them has none to fall back to, and is told
 * so (`pickBundle`). The `threads` one isn't used.
 */

import { AsyncDuckDB, DuckDBDataProtocol, selectBundle, VoidLogger, type DuckDBBundle } from '@duckdb/duckdb-wasm';
import baseWorker from '@duckdb/duckdb-wasm/dist/duckdb-browser-base.worker.js?url';
import baseModule from '@duckdb/duckdb-wasm/dist/duckdb-base.wasm?url';
import type { FileInfo } from './bridge.ts';
import { extensionDir } from './extensions.ts';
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
 * HTTP files are read by byte range, never downloaded whole. DuckDB-Wasm's
 * own defaults may fetch a file whole: 1.32.0's any file (all 34 MB of the
 * asteroid sample to show its schema), 1.33.1-dev136.0's a small or
 * compressible one. With these settings it sizes the file with a
 * ranged HEAD (a 206, its `Content-Length` the size) and reads only what
 * queries need; a server without range support fails instead of silently
 * downloading everything, and so does a host whose HEAD isn't a 206 (the
 * engine's CLAUDE.md, gotchas: a host that reads such hosts answers DuckDB
 * from a plugin's fragment). See docs/DECISIONS.md, "Engine and bridge".
 */
const RANGE_READS_ONLY = { reliableHeadRequests: true, allowFullHTTPReads: false, forceFullHTTPReads: false };

/**
 * What DuckDB-Wasm 1.33.1-dev136.0 would do unasked, turned off
 * (docs/DECISIONS.md, "Engine and bridge", 2026-12-27). `opfs`: `db.open`
 * mounts the origin's private file system, for a database in memory too,
 * and leaves files of its own there, where a host may keep its; two opened
 * at once on one origin can fail (duckdb-wasm #2303). `spill`: what doesn't
 * fit DuckDB's memory limit goes to `js_buffer://tmp`, in the tab's memory
 * outside the wasm heap, where nothing counts it; off, such a query is
 * refused as out of memory.
 */
const NOTHING_KEPT = { opfs: { disabled: true }, spill: false };

/** What `registerFile` takes: a dropped `File` (or a `Blob` cut from one)
 *  or a URL's address, each to read, or a handle DuckDB takes as it is
 *  (bridge.ts, `Bridge`). */
export type FileSource = Blob | string | HandleSource;

/** A handle DuckDB-Wasm registers as it is given
 *  (`DuckDBDataProtocol.BROWSER_FSACCESS`), for a query to write: the
 *  engine passes `handle` on in DuckDB's register message and reads nothing
 *  of it. A `FileSystemFileHandle` is posted to the worker, which Safari
 *  refuses; a host that must write there passes a token of its own, which
 *  its plugin's fragment swaps in the worker for a handle it opened there
 *  (Tycho's `apps/tycho/web/src/engine/storage.ts`). */
export interface HandleSource {
  handle: unknown;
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
   * The host's word that the query may wait for others, passed to its
   * scheduler (`PluginLife.schedule`), which reads it: Tycho's runs it only
   * while no foreground query is in flight, so a page read waits for no more
   * than the one background slice already running. With no scheduler it
   * changes nothing. Off by default.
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
   * The host's plugins (`EnginePlugin`): code of its own that runs with
   * DuckDB's worker. A function that answers the list, called at each load
   * (the first call's, and each retry's) as the engine's own chunk arrives
   * and awaited before the worker is made, so a host imports its plugins
   * there and their source loads after the first frame, as the engine's does.
   * Each fragment runs in the worker's wrapper in the list's order, before
   * DuckDB's script; each `attach`, then each `inPlace`, in the same order.
   * One plugin's life may schedule the worker's queries (`PluginLife.schedule`).
   * A loader that rejects, a list that isn't one, a fragment or an
   * `attach` that throws, an `inPlace` that rejects, and a `schedule` that
   * isn't a function or is a second one each fail the load
   * as any failed load (never ready; a retry starts over, and calls this
   * again). Importing a chunk that failed again under a new address is the
   * loader's to do (`importAgain`, bridge.ts). None by default: the worker
   * then runs nothing of a host's.
   */
  plugins?: () => EnginePlugin[] | Promise<EnginePlugin[]>;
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

/**
 * A host's plugin: code of the host's own that runs with DuckDB's worker
 * (`EngineOptions.plugins`). The engine knows nothing of what one does:
 * it runs each fragment, hands each `attach` the worker, waits for each
 * `inPlace`, and says when the worker is gone.
 */
export interface EnginePlugin {
  /** Named in the error when it fails; one plugin a name. */
  name: string;
  /** Plain JS, run in the worker's wrapper before DuckDB's script, in a
   *  block of its own, in the list's order. One that throws fails the
   *  load under its plugin's name; one that doesn't parse stops the whole
   *  wrapper, and the load fails in the browser's words. */
  fragment?: string;
  /** Called on the page for each new worker (a first load, a retry, a
   *  restart), once it's made and before DuckDB's first message to it, in
   *  the list's order. One that throws fails the load. */
  attach?(worker: PluginWorker): PluginLife | void;
}

/** All a plugin gets of the worker: answers come back on a port it posts. */
export interface PluginWorker {
  postMessage(message: unknown, transfer?: Transferable[]): void;
}

/** What a plugin's `attach` answers: its life with that one worker. */
export interface PluginLife {
  /** Awaited once DuckDB is open and before the engine is ready, in the
   *  list's order; rejects with why the fragment isn't in place, which
   *  fails the load. A wait on the worker is the plugin's to bound. */
  inPlace?(): Promise<void>;
  /** The worker stopped, or its load failed: end every wait on it. Called
   *  once, for every plugin attached to that worker. */
  ended?(): void;
  /**
   * This worker's scheduler: every query the bridge sends to it (the
   * warm-up first) is handed here with `run`, which runs it, and its answer is
   * what this answers. `run` calls `between` before the query's first
   * slice and between each two, and goes on once it resolves: what a
   * scheduler holds back, it holds there. The core keeps the rest: the
   * query's cancel (`query.signal`, aborted; a `between` that rejects ends
   * the query with that rejection, canceled in DuckDB and rolled back as a
   * canceled query is, and a held query is the scheduler's to free at an
   * abort) and the slices' polling. One plugin's life at most
   * may have one, or the load fails; with none, every query runs at once.
   */
  schedule?<T>(query: ScheduledQuery, run: (between: () => Promise<void>) => Promise<T>): Promise<T>;
}

/** A query as its scheduler sees it (`PluginLife.schedule`). */
export interface ScheduledQuery {
  sql: string;
  /** `QueryOptions.background`, as the host sent it. */
  background: boolean;
  /** Aborted at the query's cancel: a query held here is freed by it. */
  signal: AbortSignal;
}

/** The plain scheduler: each query runs at once, never held. */
const runAtOnce = <T>(_query: ScheduledQuery, run: (between: () => Promise<void>) => Promise<T>): Promise<T> => run(noWait);
const noWait = (): Promise<void> => Promise.resolve();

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

/** `given`, what a host's loader answered, as a list of plugins; throws,
 *  with the plugin's name where one is known, if it isn't one. Checked
 *  before the worker is made. */
function pluginList(given: unknown): EnginePlugin[] {
  if (!Array.isArray(given)) throw new Error("DuckDB's plugins aren't a list");
  const names = new Set<string>();
  for (const plugin of given as unknown[]) {
    const { name, fragment, attach } = (plugin ?? {}) as Record<string, unknown>;
    if (typeof plugin !== 'object' || plugin === null || typeof name !== 'string' || !name) throw new Error("One of DuckDB's plugins has no name");
    if (names.has(name)) throw new Error(`plugin "${name}" is listed twice`);
    names.add(name);
    if (fragment !== undefined && typeof fragment !== 'string') throw new Error(`plugin "${name}": its fragment isn't a string`);
    if (attach !== undefined && typeof attach !== 'function') throw new Error(`plugin "${name}": its attach isn't a function`);
  }
  return given as EnginePlugin[];
}

const words = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** The load's failure in a browser without wasm exceptions. */
const NO_WASM_EXCEPTIONS = "This browser can't run DuckDB: it has no WebAssembly exception handling";

/** DuckDB-Wasm's `base` bundle, and it alone: given `threads` as well,
 *  `selectBundle` picks that one on any cross-origin isolated page. It
 *  rejects only for a browser without wasm exceptions, which every bundle
 *  needs, so the failure names the browser: no retry there can help. */
async function pickBundle(): Promise<DuckDBBundle> {
  try {
    return await selectBundle({ base: { mainModule: baseModule, mainWorker: baseWorker } });
  } catch (error) {
    throw new Error(NO_WASM_EXCEPTIONS, { cause: error });
  }
}

/** Starts DuckDB. If its worker stops after loading, the engine is dead,
 *  and every call rejects with `ENGINE_STOPPED` (bridge.ts then forgets it).
 *  `stopping`, aborted, stops it at any point, loading or loaded: the load
 *  then rejects with `ENGINE_STOPPED` too, never as a failed load. */
export async function startEngine(options: EngineOptions = {}, stopping?: AbortSignal): Promise<Engine> {
  if (stopping?.aborted) throw stopError(STOP_ASKED);
  performance.mark(ENGINE_START_MARK);
  // The host's plugins, asked for now, beside the bundle's selection, and
  // awaited before the worker is made. Here and not in bridge.ts, which is
  // in every host's first-paint set: a host with no plugins pays nothing
  // there for the slot.
  const loading: Promise<unknown> = (async () => {
    if (!options.plugins) return [];
    try {
      return await options.plugins();
    } catch (error) {
      throw new Error(`DuckDB's plugins didn't load: ${words(error)}`);
    }
  })();
  loading.catch(() => {}); // Reported where it's awaited, below.
  // Before anything loads, so a bad name fails here, not at the first LOAD.
  const extensions = `${extensionBase(options.extensionBase)}${extensionDir(options.extensionDir)}`;
  const bundle = await pickBundle();
  // A stop asked while the host's chunk is still on its way ends the wait.
  const stopAsked = new Promise<never>((_, reject) => stopping?.addEventListener('abort', () => reject(stopError(STOP_ASKED)), { once: true }));
  stopAsked.catch(() => {});
  if (stopping?.aborted) throw stopError(STOP_ASKED);
  const loaded = await Promise.race([loading, stopAsked]);
  // Again: a stop asked as the list arrived lost the race above, and the
  // listener added below never hears a signal already aborted.
  if (stopping?.aborted) throw stopError(STOP_ASKED);
  const plugins = pluginList(loaded);
  const worker = startWorker(bundle.mainWorker!, options.trustedTypes ?? false, plugins);
  // Each plugin's life with this worker, in the list's order, and their
  // end, told once: at a stop, or as the load fails.
  const lives: { name: string; life: PluginLife }[] = [];
  let pluginsEnded = false;
  const endPlugins = () => {
    if (pluginsEnded) return;
    pluginsEnded = true;
    for (const { life } of lives) {
      try {
        life.ended?.();
      } catch (error) {
        // A plugin's own fault, and never the stop's: said, and the rest
        // still told.
        reportError(error);
      }
    }
  };
  // Before DuckDB's first message: what an `attach` posts is the worker's
  // first, in the list's order.
  const pluginWorker: PluginWorker = { postMessage: (message, transfer = []) => worker.postMessage(message, transfer) };
  // The one plugin that schedules this worker's queries, if any.
  let scheduler: { name: string; schedule: NonNullable<PluginLife['schedule']> } | null = null;
  for (const plugin of plugins) {
    if (!plugin.attach) continue;
    let fault: string;
    try {
      const life = plugin.attach(pluginWorker);
      if (life) lives.push({ name: plugin.name, life });
      const schedule: unknown = life?.schedule;
      if (schedule === undefined) continue;
      if (typeof schedule !== 'function') fault = `plugin "${plugin.name}": its schedule isn't a function`;
      else if (scheduler) fault = `plugins "${scheduler.name}" and "${plugin.name}" both schedule DuckDB's queries`;
      else {
        scheduler = { name: plugin.name, schedule: schedule.bind(life) as NonNullable<PluginLife['schedule']> };
        continue;
      }
    } catch (error) {
      fault = `plugin "${plugin.name}" couldn't attach: ${words(error)}`;
    }
    worker.terminate();
    endPlugins();
    throw new Error(fault);
  }
  const schedule = scheduler?.schedule ?? runAtOnce;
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
      endPlugins();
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
          ...NOTHING_KEPT,
          ...(options.sliceMs === undefined ? {} : { query: { queryPollingInterval: options.sliceMs } }),
        });
        // DuckDB is open: each plugin says its fragment is in place, or
        // the engine is never ready.
        for (const { name, life } of lives) {
          if (!life.inPlace) continue;
          try {
            await life.inPlace();
          } catch (error) {
            throw new Error(`plugin "${name}" isn't in place: ${words(error)}`);
          }
        }
        await useSelfHostedExtensions(db, extensions);
      })(),
    );
  } catch (error) {
    worker.terminate();
    endPlugins();
    throw error;
  }
  ready = true;
  performance.mark(ENGINE_READY_MARK);

  return {
    registerFile: (name, source) =>
      guard(
        (async () => {
          if (typeof source === 'string') {
            // Its address alone: nothing is asked of its host here, and
            // DuckDB sizes the file itself as it first opens it.
            await db.registerFileURL(name, new URL(source, location.href).href, DuckDBDataProtocol.HTTP, false);
            return { name, size: null };
          }
          if (source instanceof Blob) {
            // Read through FileReader as DuckDB asks for byte ranges; never copied whole.
            await db.registerFileHandle(name, source, DuckDBDataProtocol.BROWSER_FILEREADER, true);
            return { name, size: source.size };
          }
          // As it is: what the handle is, DuckDB's worker (or a host's
          // fragment before it) reads, never the engine.
          await db.registerFileHandle(name, source.handle, DuckDBDataProtocol.BROWSER_FSACCESS, true);
          return { name, size: null };
        })(),
      ),
    // Every query through this worker's scheduler, a plugin's or the plain
    // one: the scheduler says when each slice may run, `runQuery` runs it.
    query: (sql, signal, options) => guard(schedule({ sql, background: options?.background ?? false, signal }, (between) => runQuery(db, sql, signal, between))),
    stop: () => {
      stop(STOP_ASKED);
      return workerFailed;
    },
    // Neither goes through the scheduler: no query, so nothing a scheduler
    // orders. The worker takes messages in order, so each lands
    // after everything a settled query posted, a canceled one's roll-back
    // included (`runQuery`).
    dropFile: (name) => guard(db.dropFile(name).then(() => {})),
    readFile: (name) =>
      guard(
        (async () => {
          // Asked of a name DuckDB doesn't hold, DuckDB-Wasm's
          // `copyFileToBuffer` makes a one-byte file under it and answers
          // that byte (1.32.0's and 1.33.1-dev136.0's both). `globFiles`
          // reads its argument as a pattern, but DuckDB-Wasm's file system
          // knows `*` alone (`?`, `[`, and `]` are themselves), and a name's
          // own `*` matches itself: the name is always among the answer if
          // it's held, and looked for there.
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
 * extension at once crashed DuckDB-Wasm 1.32.0's worker without an error event
 * (not settled on 1.33.1-dev136.0), and with autoload on, any query could start one. A query that needs an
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
 * Starts DuckDB's worker script inside a small classic worker: a line that
 * reports unhandled promise rejections as errors, each of the host's
 * plugins' fragments in the list's order (`pluginSource`), and DuckDB's
 * script, imported last. Nothing else: with no plugin the worker holds
 * nothing of a host's.
 *
 * DuckDB-Wasm doesn't reject `instantiate` when its worker fails (found on
 * 1.32.0; duckdb-wasm #2320, open): a worker script that doesn't load, or a
 * wasm fetch that fails (DuckDB fetches it in a promise nothing awaits),
 * would leave the load pending forever and
 * the UI on "Engine loading…". Both now fire `error` on the `Worker`. The
 * wrapper is a blob: URL, not a Vite worker entry, because Vite's dev server
 * serves workers as ES modules, and those can't `importScripts`. With
 * `trusted` (`EngineOptions.trustedTypes`), both script addresses pass
 * through the engine's Trusted Types policies.
 */
function startWorker(scriptUrl: string, trusted: boolean, plugins: EnginePlugin[]): Worker {
  const script = new URL(scriptUrl, location.href).href;
  const source =
    `self.addEventListener('unhandledrejection', (event) => self.reportError(event.reason));\n` +
    plugins.map(pluginSource).join('') +
    `importScripts(${trusted ? scriptPolicySource(script) : JSON.stringify(script)});\n`;
  // Not revoked: that could race the worker's own fetch of it; it's one small blob.
  const url = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
  return new Worker((trusted ? workerScriptUrl(url) : url) as string);
}

/** A plugin's fragment as the wrapper runs it: in a block of its own, and
 *  what it throws as it installs thrown again under its plugin's name, so
 *  the worker's `error` (the failed load's message) says whose it was. */
function pluginSource({ name, fragment }: EnginePlugin): string {
  if (fragment === undefined) return '';
  const whose = JSON.stringify(`plugin ${JSON.stringify(name)}: `);
  return `try {\n${fragment}\n} catch (error) {\n  throw new Error(${whose} + (error && error.message ? error.message : String(error)));\n}\n`;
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
 * runs before the first and between each two (the scheduler's: a query it
 * holds waits there).
 *
 * A canceled query's connection runs one more statement before it's
 * closed. DuckDB-Wasm 1.32.0's `cancelPendingQuery` dropped the pending
 * result and left the query's transaction open, and `disconnect` didn't
 * end it: a canceled `CREATE TABLE … AS` then held a write transaction
 * on its database for the rest of the session, under which nothing there was
 * checkpointed, so every later table was stored uncompressed and none was
 * freed when it was dropped. 1.33.1-dev136.0 rolls it back unasked; the
 * statement stays until a change of its own takes it out. The connection's next statement makes DuckDB
 * clean up the canceled one first, rolling it back (`docs/DECISIONS.md`,
 * "Engine and bridge"). So does a query its scheduler cut short, with no
 * cancel (a `between` that rejected between two slices): it's canceled in
 * DuckDB, then rolled back the same way.
 */
async function runQuery(db: AsyncDuckDB, sql: string, signal: AbortSignal, between: () => Promise<void>): Promise<Uint8Array> {
  await between();
  const conn = await db.connectInternal();
  const onAbort = () => void db.cancelPendingQuery(conn).catch(() => {});
  signal.addEventListener('abort', onAbort, { once: true });
  let cut = false;
  try {
    signal.throwIfAborted();
    // The schema message, once the result is ready…
    let header = await db.startPendingQuery(conn, sql, false);
    while (header === null) {
      signal.throwIfAborted();
      try {
        await between();
      } catch (error) {
        // Pending in DuckDB, cut short by the scheduler with no cancel:
        // canceled there, and rolled back below, as a canceled query is (a
        // cancel's own abort has already canceled it).
        if (!signal.aborted) {
          cut = true;
          void db.cancelPendingQuery(conn).catch(() => {});
        }
        throw error;
      }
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
    if (signal.aborted || cut) void db.runQuery(conn, ROLL_BACK_CANCELED).catch(() => {});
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
