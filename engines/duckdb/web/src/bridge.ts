/**
 * The Rust ↔ JS bridge. Only six calls cross it (the engine's CLAUDE.md,
 * rule 2): `registerFile`, `query`, `cancel`, `stop`, `dropFile`, and
 * `readFile`. Rust's side is `seiza-duckdb`
 * (`engines/duckdb/crate/src/bridge.rs`).
 *
 * Creating the bridge loads nothing. DuckDB (its JS, worker, and wasm) loads
 * on the first call, which the host makes after first paint, so nothing
 * about the engine can delay it.
 */

import type { Engine, EngineOptions, FileSource, QueryOptions } from './engine.ts';

export type { EngineOptions as BridgeOptions, EnginePlugin, FileSource, HandleSource, PluginLife, PluginWorker, QueryOptions, ScheduledQuery } from './engine.ts';

export interface FileInfo {
  name: string;
  /** Bytes, where the engine knows them with nothing asked: a `File`'s
   *  own. Null for a URL (DuckDB sizes it itself, at its first open) and
   *  for a handle. */
  size: number | null;
}

export interface Bridge {
  /** Makes a dropped `File` (or a `Blob` cut from one) or a URL readable
   *  from SQL as `name`. A URL may be on any origin, and is registered by
   *  its address alone: the engine asks its host nothing, so a host that
   *  can't be read by range fails at the first query, in DuckDB's words. A
   *  host that wants it told apart sooner asks first, in code of its own.
   *  Or registers a handle DuckDB takes as it is (`{ handle }`,
   *  `HandleSource`), for a query to write: a `COPY … TO '<name>' (…,
   *  USE_TMP_FILE false)` sent through `query` then writes it in place,
   *  outside DuckDB's memory (without the option it answers as done and the
   *  file stays empty). DuckDB holds it until `dropFile(name)`. The file is
   *  the host's: to make, to name, and to remove. */
  registerFile(name: string, source: FileSource): Promise<FileInfo>;
  /** Runs `sql`; resolves to the whole result as Arrow IPC stream bytes.
   *  Rejects with an `AbortError` if `cancel(requestId)` is called first.
   *  `options.background` is passed to the host's scheduler, if it has
   *  one (engine.ts, `QueryOptions`, `PluginLife.schedule`). */
  query(sql: string, requestId: number, options?: QueryOptions): Promise<Uint8Array>;
  /** Stops the query with this id. Unknown or finished ids are ignored. */
  cancel(requestId: number): void;
  /** Stops DuckDB's worker, loaded or still loading (locking, or wedged:
   *  it needn't answer), as its `error` event would: every call in flight
   *  rejects with `EngineStopped`, and so does this, with the first stop's
   *  message. Resolves, stopping nothing and starting nothing, when no
   *  engine is held (none started yet, a failed load, even one failing as
   *  it's asked, or a stop already told). The engine is then forgotten as
   *  any stopped one is: at this refusal, so its caller must be the one
   *  that tells Rust (Rust's `Engine::stop`), as any call's is. */
  stop(): Promise<void>;
  /** Un-registers `name`: the worker closes its handle to a registered
   *  file, and a file a `COPY` wrote to DuckDB's own file system is freed.
   *  A name DuckDB doesn't hold resolves too. A host calls it for every
   *  name it wrote to, however the write ended (answered, failed, or
   *  canceled: a canceled query has let go by the time its rejection is
   *  heard); after a stop there is nothing to drop. */
  dropFile(name: string): Promise<void>;
  /** A file in DuckDB's own file system, whole: what a `COPY … TO '<name>'`
   *  wrote when nothing was registered as `name`. Such a file is a buffer
   *  in the worker's heap, which DuckDB's memory doesn't count, and by the
   *  time it's read out the heap has grown by several times its size, for
   *  the worker's life: a host caps what it writes this way, and drops the
   *  name after (`dropFile`). The bytes are a copy of the page's own. A
   *  name DuckDB doesn't hold rejects. */
  readFile(name: string): Promise<Uint8Array>;
}

/** The name of the error every call rejects with once DuckDB's worker has
 *  stopped (`ENGINE_STOPPED` in engine.ts, which loads only on first use). */
const ENGINE_STOPPED = 'EngineStopped';

/**
 * `load`, a dynamic import, as a function that imports its chunk again
 * under a new address once it has failed. A browser remembers a failed
 * dynamic import (Chromium does): importing the same URL again fails at
 * once, without a request, so a retry would never ask the server. The
 * chunk's address is read from the failure (Chromium and Firefox name the
 * module in the message; Safari's doesn't, and then the plain import is
 * tried again) and asked for under `?retry=<n>`, a new instance of the
 * module: what must outlive it is kept outside it. The bridge imports its
 * own chunk this way; a host's `plugins` loader does the same for its own.
 */
export function importAgain<T>(load: () => Promise<T>): () => Promise<T> {
  let failedChunk: string | null = null;
  let retries = 0;
  return () => {
    const imported: Promise<T> = failedChunk ? import(/* @vite-ignore */ `${failedChunk}?retry=${++retries}`) : load();
    imported.catch((error: unknown) => {
      const chunk = /dynamically imported module: (\S+?\.[jt]s)\b/.exec(error instanceof Error ? error.message : '')?.[1];
      if (chunk) failedChunk = chunk;
    });
    return imported;
  };
}

export function createBridge(options: EngineOptions = {}): Bridge {
  let engine: Promise<Engine> | null = null;
  // Aborted by `stop`: stops `engine`, loading or loaded.
  let stopping = new AbortController();
  // A load that fails is forgotten, so the next call starts a new one. So is
  // an engine whose worker stopped, but only once a call has been told
  // (rejected with `EngineStopped`): Rust then sends nothing until its
  // Retry, whose call starts the new engine. Forgetting it sooner would let
  // any stray call start one unseen.
  // Its own chunk's failure alone is read for an address to ask again: a
  // start that fails later (a host's plugins' chunk among it) names other
  // modules.
  const importEngine = importAgain(() => import('./engine.ts'));
  const load = () => {
    if (!engine) {
      const controller = new AbortController();
      stopping = controller;
      const started: Promise<Engine> = importEngine().then(({ startEngine }) => startEngine(options, controller.signal));
      started.catch(() => {
        if (engine === started) engine = null;
      });
      engine = started;
    }
    return engine;
  };
  const tell = async <T>(current: Promise<Engine>, run: (loaded: Engine) => Promise<T>): Promise<T> => {
    try {
      return await run(await current);
    } catch (error) {
      if (error instanceof Error && error.name === ENGINE_STOPPED && engine === current) engine = null;
      throw error;
    }
  };
  const call = <T>(run: (loaded: Engine) => Promise<T>): Promise<T> => tell(load(), run);
  // Per request, so a cancel that arrives while the engine is still loading
  // still takes effect.
  const inFlight = new Map<number, AbortController>();

  return {
    registerFile(name, source) {
      return call((loaded) => loaded.registerFile(name, source));
    },
    async query(sql, requestId, queryOptions) {
      const controller = new AbortController();
      inFlight.set(requestId, controller);
      try {
        return await call((loaded) => {
          controller.signal.throwIfAborted();
          return loaded.query(sql, controller.signal, queryOptions);
        });
      } finally {
        inFlight.delete(requestId);
      }
    },
    dropFile(name) {
      return call((loaded) => loaded.dropFile(name));
    },
    readFile(name) {
      return call((loaded) => loaded.readFile(name));
    },
    cancel(requestId) {
      inFlight.get(requestId)?.abort(new DOMException('Query cancelled', 'AbortError'));
    },
    async stop() {
      // Never `load`: a stop with no engine held starts none.
      const current = engine;
      if (!current) return;
      // A load stops where it is, rejecting as stopped; a loaded engine
      // stops at once, and `stop` gives its error.
      stopping.abort();
      try {
        await tell(current, (loaded) => loaded.stop());
      } catch (error) {
        // A load that failed as it was asked: there was no worker to stop,
        // and its own call says it failed.
        if (error instanceof Error && error.name === ENGINE_STOPPED) throw error;
      }
    },
  };
}
