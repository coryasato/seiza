// What the measurements of DuckDB's memory share (`limits.ts`,
// `groupings.ts`, `row-ways.ts`): DuckDB's own limit and its spill set as a
// page starts, SQL sent through the app's bridge below the app, native
// DuckDB's answer to hold one to, and what a run takes of the tab, read from
// inside DuckDB's worker.
//
// Both settings go through `?bench`'s bridge, ahead of the lockdown's
// `SET allowed_directories` (after which the lock refuses a `SET`), so the
// release build is measured as it is. The app's own lockdown turns the spill
// on just before (`crate/src/engine.rs`), so a spill of 0 turns it off again,
// and any other sets its own cap over the app's.

import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { promisify } from 'node:util';
import type { Browser, Page, Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { MEMORY_SQL } from './duckdb-side.ts';

export const MIB = 1 << 20;
/** How long a build may take. */
export const LONG = 600_000;

/** `memory_limit` in MiB, and the spill's cap in MiB (0: no spill). */
export interface Settings {
  limit: number | null;
  spill: number;
}
/** The statements `settings` are, sent before the lock. */
export const statements = ({ limit, spill }: Settings): string[] => [
  ...(limit === null ? [] : [`SET GLOBAL memory_limit = '${limit}MiB'`]),
  ...(spill === 0 ? ["SET GLOBAL temp_directory = ''"] : ["SET GLOBAL temp_directory = 'js_buffer://tmp'", `SET GLOBAL max_temp_directory_size = '${spill}MiB'`]),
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

type Bridge = {
  registerFile(name: string, source: File): Promise<unknown>;
  query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
};
export type CheckGlobal = { __tychoBridge?: Bridge };

let nextId = 975_000;
/** `sql`'s rejection's message, or null when it answers; thrown where it
 *  does neither in `ms` (`LONG` for a build). */
export const send = (page: Page, sql: string, background = false, ms = ANSWER_MS): Promise<string | null> =>
  within(ms, 'DuckDB', page.evaluate(
    ([sql, id, background]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number, { background: background as boolean }).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++, background] as const,
  ));
/** The one value `sql` selects, as text, read out of an `error()` DuckDB
 *  raises with it (nothing here decodes Arrow). */
export async function read(page: Page, sql: string, background = false, ms = ANSWER_MS): Promise<string> {
  const message = await send(page, `SELECT error('limits-read:' || coalesce((${sql})::VARCHAR, '') || ':limits-end')`, background, ms);
  const value = message?.match(/limits-read:([\s\S]*?):limits-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read: ${message?.split('\n')[0] ?? 'it answered'}`);
  return value;
}
const COUNTED = `coalesce((${MEMORY_SQL}), 0)`;
/** What `sql::MEMORY_SQL` counts now, in MiB: nothing spilled, which
 *  [`heldIn`] reads. */
export const counted = async (page: Page) => Number(await read(page, COUNTED)) / MIB;
export const words = (message: string) => message.split('\n').filter(Boolean).slice(0, 2).join(' | ').slice(0, 260);
/** DuckDB's words once a failed checkpoint ended a database. */
export const ENDED = /has been invalidated/;

/** After a refusal: whether DuckDB reads, checkpoints, and writes again in
 *  `database`, `drop`'s statements sent first; not ok where the refusal ended
 *  the database, which the engine outlives. */
export async function answersAfter(page: Page, database: string, drop: string[] = []): Promise<{ ok: boolean; said: string }> {
  return asksAfter(page, database, drop).catch((error: Error) => ({ ok: false, said: `NO ANSWER (${words(error.message)})` }));
}
async function asksAfter(page: Page, database: string, drop: string[]): Promise<{ ok: boolean; said: string }> {
  const checkpointed = await send(page, `CHECKPOINT ${database}`);
  const reads = await read(page, '42').catch((error: Error) => error.message);
  for (const sql of drop) await send(page, sql);
  const writes = (await send(page, `CREATE OR REPLACE TABLE ${database}.after_refusal AS SELECT 1 AS x`)) ?? 'writes';
  const ok = reads === '42' && writes === 'writes';
  if (ENDED.test(checkpointed ?? '') || ENDED.test(writes)) return { ok: false, said: `DATABASE ENDED (${database}), ${reads === '42' ? 'the engine up' : `the engine doesn't read (${reads})`}` };
  return { ok, said: `${checkpointed ? `its checkpoint refused (${words(checkpointed)})` : 'checkpoints'}, ${reads === '42' ? 'reads' : `doesn't read (${reads})`}, ${writes === 'writes' ? 'writes' : `doesn't write (${words(writes)})`}` };
}

/** Native DuckDB, for what an answer must be. */
export async function native(sql: string): Promise<string> {
  const { DuckDBInstance } = createRequire(join(import.meta.dirname, '../data/package.json'))('@duckdb/node-api') as typeof import('../data/node_modules/@duckdb/node-api');
  const instance = await DuckDBInstance.create(':memory:', { memory_limit: '4GB', threads: '4', temp_directory: process.env.TMPDIR ?? '', max_temp_directory_size: '20GB' });
  const connection = await instance.connect();
  try {
    return String((await connection.runAndReadAll(sql)).getRows()[0]![0]);
  } finally {
    connection.closeSync();
    instance.closeSync();
  }
}
export const digest = (relation: string) => `(SELECT count(*) || ' ' || coalesce(sum(hash(t)), 0) FROM ${relation} t)`;

export interface Side {
  page: Page;
  worker: Worker;
  footprint: () => Promise<number | null>;
}
/** A page of `url` with the engine locked under `settings`, `path` handed
 *  over as `name` (registered whole) or left in the script's own input. */
export async function openPage(browser: Browser, url: URL, settings: Settings, path?: string, name?: string): Promise<Side> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(sendBeforeLock, statements(settings));
  const page = await context.newPage();
  page.setDefaultTimeout(0);
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, LONG);
  await settled(page);
  const worker = await watchWorker(page);
  // A call that reaches the runtime, so the worker's heap is known.
  await read(page, "(SELECT count(*) FROM glob('tycho/none'))");
  if (path) {
    if (!existsSync(path)) throw new Error(`${path} isn't there (the script's header says what builds it)`);
    await page.evaluate(() => {
      const input = document.createElement('input');
      input.type = 'file';
      input.id = 'limits-file';
      input.hidden = true;
      document.body.append(input);
    });
    await page.setInputFiles('#limits-file', path);
    if (name) {
      await page.evaluate((name) => {
        const input = document.getElementById('limits-file') as HTMLInputElement;
        return (globalThis as CheckGlobal).__tychoBridge!.registerFile(name, input.files![0]!).then(() => {});
      }, name);
    }
  }
  return { page, worker, footprint: tabFootprint(browser) };
}
