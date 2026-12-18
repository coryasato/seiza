/**
 * Tycho's plugins of the engine (`createBridge`'s `plugins`), in the one
 * list that orders them: each fragment runs in DuckDB's worker in this
 * order, before DuckDB's script. A chunk of its own, imported by the
 * bridge's loader (`main.ts`) as the engine loads, so none of it is in the
 * entry or asked for before the first frame (`perf/smoke.ts`).
 *
 * - **The watch is first:** its listener hears every refusal and its port
 *   is the worker's first message.
 * - **The 0-byte open** leans on no other fragment.
 */

import type { EnginePlugin } from '@seiza/duckdb/bridge';
import { openFile } from './open-file.ts';
import { watch, type WorkerReport } from './watch.ts';

export function plugins(heard: (report: WorkerReport) => void): EnginePlugin[] {
  return [watch(heard), openFile];
}
