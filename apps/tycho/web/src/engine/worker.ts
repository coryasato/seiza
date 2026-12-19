/**
 * DuckDB's worker, for Tycho's own calls: the functions in `calls.ts` post
 * to it (a read counter, a storage file's open) before they call the
 * engine's `registerFile`. A plugin with no fragment: its `attach` keeps
 * the worker the engine just made, and its `ended` takes it away and ends
 * every wait on it.
 *
 * **A call never starts an engine.** With no worker attached (none yet, or
 * between a stop and its retry) `attached` throws, before anything is
 * posted or the bridge is called: the bridge starts an engine at any call
 * that finds none, and that call must be the retry's warm-up, which Rust
 * sends (`seiza-duckdb`, `retry`).
 *
 * **A worker that ended says so as a stop.** Between the moment a worker
 * ends and the moment Rust hears of it, a call still reaches here (a file
 * dropped in that turn): it is refused under the engine's own name for a
 * stop, as the bridge's own call would be, so Rust reads it as the stop it
 * is (the recovery's) and never as a failure of the file.
 */

import type { EnginePlugin, PluginWorker } from '@seiza/duckdb/bridge';

/** One worker's life, as Tycho's calls hold it. */
export interface Attached {
  worker: PluginWorker;
  /** The worker stopped, or its load failed. */
  ended: boolean;
  /** Each wait on it, as the way to end it. */
  waits: Set<() => void>;
}

let current: Attached | null = null;
/** The last worker attached has ended, and none has been attached since. */
let gone = false;

/** The error a wait rejects with when its worker ends under it: the
 *  engine's own name for a stop (`ENGINE_STOPPED`, `@seiza/duckdb`), which
 *  Rust's `Engine::host_call` reports as one, once. */
export function stopped(): Error {
  const error = new Error("DuckDB's worker was stopped");
  error.name = STOPPED;
  return error;
}

const STOPPED = 'EngineStopped';

/** The worker of the engine now loading or loaded; throws with none: as a
 *  stop where the last one ended, plainly where none was ever attached. */
export function attached(): Attached {
  if (current) return current;
  const error = new Error("DuckDB isn't running; Retry starts it");
  if (gone) error.name = STOPPED;
  throw error;
}

/** `wait`, or a rejection as stopped once `at` ends, whichever is first;
 *  `giveUp` is called then, to end what the wait started. Rejects at once
 *  for a worker already ended. */
export function untilEnded<T>(at: Attached, wait: Promise<T>, giveUp?: () => void): Promise<T> {
  if (at.ended) {
    giveUp?.();
    wait.catch(() => {});
    return Promise.reject(stopped());
  }
  return new Promise<T>((resolve, reject) => {
    const end = () => {
      giveUp?.();
      reject(stopped());
    };
    at.waits.add(end);
    wait.then(resolve, reject).finally(() => at.waits.delete(end));
  });
}

export const worker: EnginePlugin = {
  name: 'worker',
  attach(given) {
    const at: Attached = { worker: given, ended: false, waits: new Set() };
    current = at;
    gone = false;
    return {
      ended() {
        at.ended = true;
        if (current === at) {
          current = null;
          gone = true;
        }
        for (const end of [...at.waits]) end();
      },
    };
  },
};
