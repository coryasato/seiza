// What the measurements of DuckDB's limits share (`limits.ts`,
// `groupings.ts`): DuckDB's own limit and its spill set as a page starts,
// and what a run takes of the tab, read from inside DuckDB's worker.
//
// Both settings go through `?bench`'s bridge, ahead of the lockdown's
// `SET allowed_directories` (after which the lock refuses a `SET`), so the
// release build is measured as it is: `temp_directory` alone turns the
// spill on, whatever `db.open` was told.

import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import type { Browser, Page, Worker } from '@playwright/test';

export const MIB = 1 << 20;

/** `memory_limit` in MiB, and the spill's cap in MiB (0: no spill). */
export interface Settings {
  limit: number | null;
  spill: number;
}
/** The statements `settings` are, sent before the lock. */
export const statements = ({ limit, spill }: Settings): string[] => [
  ...(limit === null ? [] : [`SET GLOBAL memory_limit = '${limit}MiB'`]),
  ...(spill === 0 ? [] : ["SET GLOBAL temp_directory = 'js_buffer://tmp'", `SET GLOBAL max_temp_directory_size = '${spill}MiB'`]),
];

type Query = (sql: string, id: number, options?: { background?: boolean }) => Promise<Uint8Array>;
type SideGlobal = { __beforeLock?: string[] };
/** An init script: each of `before` sent ahead of the lock, its error kept
 *  in `__beforeLock`. */
export function sendBeforeLock(before: string[]): void {
  const g = globalThis as unknown as SideGlobal & { __beforeLock: string[] };
  g.__beforeLock = [];
  let bridge: { query: Query } | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: { query: Query }) {
      const query = given.query;
      given.query = async (...args) => {
        if (/^SET allowed_directories/.test(args[0])) {
          for (const [at, sql] of before.entries()) {
            await query.call(given, sql, 890_000 + at).catch((error: unknown) => void g.__beforeLock.push(`${sql}: ${error instanceof Error ? error.message : String(error)}`));
          }
        }
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}
/** Fails unless every statement sent before the lock was taken. */
export async function settled(page: Page): Promise<void> {
  const refused = await page.evaluate(() => (globalThis as unknown as SideGlobal).__beforeLock ?? ['the init script did not run']);
  if (refused.length) throw new Error(`before the lock: ${refused.join('; ')}`);
}

/** What the worker holds and has held, in bytes: its wasm heap (which never
 *  shrinks), the spill's buffers now and at their most, and the two together
 *  at their most. */
export interface Held {
  heap: number;
  buffers: number;
  mostBuffers: number;
  most: number;
}
type WorkerGlobal = {
  DUCKDB_RUNTIME?: Record<string, unknown> & { _jsBuffers?: { files: Map<string, { chunks: Uint8Array[] }> } };
  __held?: { module: { HEAPU8: Uint8Array } | null; mostBuffers: number; most: number; read(): Held };
};
/** DuckDB's worker, every call of its runtime wrapped to keep the most the
 *  heap and the buffers reach (the spill is written through them). */
export async function watchWorker(page: Page): Promise<Worker> {
  for (const worker of page.workers()) {
    const found = await worker
      .evaluate(() => {
        const g = globalThis as WorkerGlobal;
        const runtime = g.DUCKDB_RUNTIME;
        if (typeof runtime !== 'object') return false;
        const held: NonNullable<WorkerGlobal['__held']> = {
          module: null,
          mostBuffers: 0,
          most: 0,
          read() {
            let buffers = 0;
            for (const file of runtime._jsBuffers?.files.values() ?? []) for (const chunk of file.chunks) buffers += chunk.byteLength;
            const heap = held.module?.HEAPU8.buffer.byteLength ?? 0;
            held.mostBuffers = Math.max(held.mostBuffers, buffers);
            held.most = Math.max(held.most, heap + buffers);
            return { heap, buffers, mostBuffers: held.mostBuffers, most: held.most };
          },
        };
        g.__held = held;
        for (const [name, call] of Object.entries(runtime)) {
          if (typeof call !== 'function') continue;
          runtime[name] = function (this: unknown, ...args: unknown[]) {
            const first = args[0] as { HEAPU8?: Uint8Array } | undefined;
            if (first?.HEAPU8 instanceof Uint8Array) held.module ??= first as { HEAPU8: Uint8Array };
            const answer = (call as (...args: unknown[]) => unknown).apply(this, args);
            if (name === 'writeFile') held.read();
            return answer;
          };
        }
        return true;
      })
      .catch(() => false);
    if (found) return worker;
  }
  throw new Error("DuckDB's worker wasn't found");
}
export const heldIn = (worker: Worker): Promise<Held> => within(ANSWER_MS, "DuckDB's worker", worker.evaluate(() => (globalThis as WorkerGlobal).__held!.read()));

/** How long a statement that isn't a build may go unanswered: a wedged
 *  worker sends no error. */
export const ANSWER_MS = 120_000;
/** `promise`, or a failure naming `what` once `ms` pass without it. */
export async function within<T>(ms: number, what: string, promise: Promise<T>): Promise<T> {
  let deadline: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      promise,
      // wait: deadline
      new Promise<never>((_, reject) => (deadline = setTimeout(() => reject(new Error(`${what} didn't answer in ${ms / 1000} s`)), ms))),
    ]);
  } finally {
    clearTimeout(deadline);
  }
}

const run = promisify(execFile);
/** The tab's whole memory as macOS counts it (`footprint`: compressed and
 *  swapped pages too), in MiB, the largest of Chromium's renderers; null in
 *  another browser or on another system. */
export function tabFootprint(browser: Browser): () => Promise<number | null> {
  if (browser.browserType().name() !== 'chromium' || process.platform !== 'darwin') return async () => null;
  const session = browser.newBrowserCDPSession();
  return async () => {
    const { processInfo } = await (await session).send('SystemInfo.getProcessInfo');
    const sizes = await Promise.all(
      processInfo
        .filter((process) => process.type === 'renderer')
        .map(async ({ id }) => {
          const { stdout } = await run('footprint', ['-p', String(id), '-f', 'bytes']).catch(() => ({ stdout: '' }));
          return Number(stdout.match(/Footprint: (\d+) B/)?.[1] ?? 0) / MIB;
        }),
    );
    return Math.max(0, ...sizes) || null;
  };
}
