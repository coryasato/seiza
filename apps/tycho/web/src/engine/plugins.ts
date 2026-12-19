/**
 * Tycho's plugins of the engine (`createBridge`'s `plugins`), in the one
 * list that orders them: each fragment runs in DuckDB's worker in this
 * order, before DuckDB's script. A chunk of its own, imported by the
 * bridge's loader (`main.ts`) as the engine loads, so none of it is in the
 * entry or asked for before the first frame (`perf/smoke.ts`). Tycho's own
 * calls that go with them (`calls.ts`) are in the same chunk.
 *
 * - **The watch is first:** its listener hears every refusal and its port
 *   is the worker's first message.
 * - **The 0-byte open** leans on no other fragment.
 * - **The remote size's is after the read counter's:** it calls the
 *   counter's wrappers of `XMLHttpRequest`, so its own `GET` is counted.
 * - **The storage's** leans on no other, and **the worker** has no
 *   fragment: it keeps the worker for the calls.
 * - **The lanes** have no fragment either: they schedule each worker's
 *   queries on the page (`lanes.ts`), the one plugin that may.
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';
import { lanes } from './lanes.ts';
import { openFile } from './open-file.ts';
import { reads } from './reads.ts';
import { remoteSize } from './remote.ts';
import { storage } from './storage.ts';
import { watch, type WorkerReport } from './watch.ts';
import { worker } from './worker.ts';

export { registerCounted, registerRemote, registerWritable } from './calls.ts';
export type { FileInfo, RemoteSource } from './calls.ts';

export function plugins(heard: (report: WorkerReport) => void): EnginePlugin[] {
  return [watch(heard), openFile, reads, remoteSize, storage, worker, lanes];
}
