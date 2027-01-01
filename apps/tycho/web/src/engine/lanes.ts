/**
 * Tycho's scheduler of the engine (`PluginLife.schedule`, in
 * `@seiza/duckdb`'s `engine.ts`): the order queries take DuckDB's worker
 * in, which may run its next slice. The `lanes` plugin (below, in
 * `plugins.ts`' list) gives each worker its own `Lanes`, so every query
 * Tycho sends runs through it. No DuckDB here, so it's tested natively
 * (`lanes.test.ts`, in `just tycho lint`).
 */

import type { EnginePlugin, ScheduledQuery } from '@seiza/duckdb/bridge';
import { streamed } from './stream.ts';

/** The first words of a query that writes. */
const WRITES = new Set(['CREATE', 'DROP', 'INSERT', 'UPDATE', 'DELETE', 'ALTER', 'CHECKPOINT', 'FORCE', 'COPY']);

/** A write's target, after its verb: `("tycho_view".)` and a name. */
const TARGET =
  /^(?:CREATE(?:\s+OR\s+REPLACE)?(?:\s+TEMP(?:ORARY)?)?\s+(?:TABLE|SCHEMA|VIEW)(?:\s+IF\s+NOT\s+EXISTS)?|DROP\s+(?:TABLE|SCHEMA|VIEW)(?:\s+IF\s+EXISTS)?|INSERT\s+(?:OR\s+\w+\s+)?INTO|DELETE\s+FROM|UPDATE|ALTER\s+TABLE|COPY)\s+("?)(\w+)\1\.["\w]/i;

/** A write inside a `WITH … ` statement: its verb and target. */
const WITH_WRITE = /\b(?:INSERT\s+INTO|DELETE\s+FROM|UPDATE)\s+("?)(\w+)\1\.["\w]/i;

/** `sql` past its leading space, comments, and parentheses. */
function lead(sql: string): string {
  let rest = sql;
  for (;;) {
    const next = rest.replace(/^(?:\s+|--[^\n]*(?:\n|$)|\/\*[\s\S]*?\*\/|\()/, '');
    if (next === rest) return rest;
    rest = next;
  }
}

/**
 * A write's database, which DuckDB checkpoints as it commits: the
 * `<database>.` its target is qualified with (`CREATE TABLE tycho_view.t …`,
 * `DROP SCHEMA IF EXISTS tycho_csv.f1 CASCADE`), a `CHECKPOINT`'s, or `''`
 * for one that names none (every database). `null` for a query that doesn't
 * write.
 */
export function writesTo(sql: string): string | null {
  const body = lead(sql);
  const head = /^(\w+)/.exec(body)?.[1]?.toUpperCase();
  if (head === 'WITH') {
    if (!/\b(?:INSERT|UPDATE|DELETE)\b/i.test(body)) return null;
    return WITH_WRITE.exec(body)?.[2]?.toLowerCase() ?? '';
  }
  if (!head || !WRITES.has(head)) return null;
  const checkpoint = /^(?:FORCE\s+)?CHECKPOINT\s+("?)(\w+)\1/i.exec(body);
  if (checkpoint) return checkpoint[2]!.toLowerCase();
  return TARGET.exec(body)?.[2]?.toLowerCase() ?? '';
}

const mentionsOf = new Map<string, RegExp>();

/** Whether `sql` mentions `database` (`''`: any): `<database>.`, quoted or
 *  not, never as the end of a longer name. */
export function mentions(sql: string, database: string): boolean {
  if (database === '') return true;
  let pattern = mentionsOf.get(database);
  if (!pattern) {
    pattern = new RegExp(`(?:^|[^\\w"])"?${database.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}"?\\.`, 'i');
    mentionsOf.set(database, pattern);
  }
  return pattern.test(sql);
}

/** One query in its lane: what it is, and whether it has reached DuckDB. */
interface Lane {
  background: boolean;
  sql: string;
  /** The database it writes (`''`: every one), or null. */
  writes: string | null;
  /** Past its first gate: in DuckDB, until it ends. */
  started: boolean;
  /** A write waiting at its gate for its database's readers, paused
   *  between their slices. */
  parked: boolean;
}

/** Why a lane can't run its next slice: `readers` for a write held by
 *  readers of its database, `writes` for one held by another write there
 *  (a build) or a streamed query, `lane` for any other wait. */
type Wait = 'readers' | 'writes' | 'lane';

/**
 * The queries in flight, and the rules their slices keep.
 *
 * **Background waits for foreground:** a background query runs its slices
 * only while no foreground query is in DuckDB (Tycho's
 * `docs/DECISIONS.md`, "The engine's plugins", 2026-11-27), a parked write aside.
 *
 * **A write waits for its database's readers:** DuckDB checkpoints a
 * database as a write to it commits, which takes each table's checkpoint
 * lock exclusively, and a query reading that table holds it shared until it
 * ends. Natively the checkpoint waits for the reader's thread; DuckDB-Wasm
 * has one thread, and a reader paused between its slices never gets it back,
 * so the checkpoint spins for good and the worker with it (Tycho's
 * `docs/DECISIONS.md`, "The engine's plugins", 2026-12-02). Found on
 * DuckDB 1.4; not seen on 2.0, 10 times of 10 beside a paused reader, and
 * the rule stays (the engine's `docs/DECISIONS.md`, "Engine and bridge",
 * 2026-12-27). So a write starts, and runs each next
 * slice, only while no other started query mentions its database (any query,
 * for a write that names none): another write there included, so writes to
 * one database don't overlap. Reads never wait for a write.
 *
 * **A parked write holds back new readers:** while a write waits for readers
 * of its database (not for another write), a query that mentions that
 * database and hasn't started waits, so a stream of reads can't hold it back
 * for good; and it steps aside for the background lane, whose paused readers
 * it may be waiting on. A write waiting for a build holds nothing back: reads
 * go on beside the build, as they did. **Nor does one waiting for a streamed
 * query alone** (`stream.ts`): it reads for as long as a workbook takes to
 * write, a minute for a wide one, and the table's pages would wait that long.
 *
 * One engine's: a replaced engine starts with none.
 */
export class Lanes {
  private lanes = new Set<Lane>();
  private waiting = new Set<() => void>();

  /** Runs the query by `run`, counted as foreground unless `background`;
   *  `run` calls `between` before it starts and between its slices, which
   *  waits there for its lane and rejects once `signal` aborts. */
  async run<T>({ background, sql, signal }: ScheduledQuery, run: (between: () => Promise<void>) => Promise<T>): Promise<T> {
    const lane: Lane = { background, sql, writes: writesTo(sql), started: false, parked: false };
    this.lanes.add(lane);
    try {
      return await run(async () => {
        await this.gate(lane, signal);
        lane.started = true;
      });
    } finally {
      this.lanes.delete(lane);
      this.wake();
    }
  }

  private wake(): void {
    const waiting = [...this.waiting];
    this.waiting.clear();
    for (const wake of waiting) wake();
  }

  /** Why `lane` can't run its next slice now, or null. */
  private blocked(lane: Lane): Wait | null {
    const others = [...this.lanes].filter((other) => other !== lane);
    if (lane.writes !== null) {
      const database = lane.writes;
      const holding = others.filter((other) => other.started && mentions(other.sql, database));
      if (holding.some((other) => other.writes === null && !streamed(other.sql))) return 'readers';
      if (holding.length) return 'writes';
    }
    // In DuckDB: a foreground query not yet started is either about to
    // (its gate passed in the same task) or held, and a held one waits on
    // the background lane's readers itself.
    if (lane.background && others.some((other) => !other.background && other.started && !other.parked)) return 'lane';
    if (!lane.started && others.some((other) => other.parked && mentions(lane.sql, other.writes!))) return 'lane';
    return null;
  }

  /** Resolves once `lane` may run its next slice, or rejects when `signal`
   *  aborts first. */
  private async gate(lane: Lane, signal: AbortSignal): Promise<void> {
    try {
      for (let why = this.blocked(lane); why; why = this.blocked(lane)) {
        signal.throwIfAborted();
        // Parked or not changes what others may do: they're woken to see it.
        const parked = why === 'readers';
        if (parked !== lane.parked) {
          lane.parked = parked;
          this.wake();
        }
        await new Promise<void>((resolve) => {
          const wake = () => {
            signal.removeEventListener('abort', wake);
            this.waiting.delete(wake);
            resolve();
          };
          this.waiting.add(wake);
          signal.addEventListener('abort', wake, { once: true });
        });
      }
      signal.throwIfAborted();
    } finally {
      if (lane.parked) {
        lane.parked = false;
        this.wake();
      }
    }
  }
}

/** The plugin that schedules each worker's queries: a `Lanes` of its own
 *  for each new worker, since a replaced engine starts with none in flight.
 *  No fragment: it runs on the page. */
export const lanes: EnginePlugin = {
  name: 'lanes',
  attach() {
    const ordered = new Lanes();
    return { schedule: (query, run) => ordered.run(query, run) };
  },
};
