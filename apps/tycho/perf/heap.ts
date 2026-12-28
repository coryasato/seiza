// A file opened past 2 GiB of DuckDB's heap, through the page, read whole.
// Before DuckDB 2.0, DuckDB-Wasm's runtime wrote the opened file's size
// through a signed shift, so past 2 GiB DuckDB read it as 0: a Parquet read
// failed and a CSV read stored nothing and said nothing. Its `openFile` now
// shifts unsigned, and nothing of Tycho's stands between; this holds it to
// that at each bump (`engines/duckdb/CLAUDE.md`, the gotchas). Below the
// UI, through `?bench`'s `__tychoBridge`, in a fresh page a browser:
//
// 1. Before: a CSV file (10,000 rows, made in the page) and a Parquet file
//    (`data/gcat.parquet`) each registered under a new name and read five
//    times, low in the heap: what a whole read counts.
// 2. Held: a table of 2.3 GiB built (`range(308700000)` doubles), then the
//    same ten reads. A CSV read is a `CREATE TABLE … AS` over it, counted
//    after (a lost size stores no rows and says nothing); a Parquet read
//    counts its rows (a lost size fails, "file size: 0").
// 3. Dropped: the table dropped (the heap stays), the ten reads again.
//
// Where the ten put no open of a file past 2^31, that file is read on until
// one is, 40 reads at most: the allocator picks the place, and five may all
// land in a gap below it.
//
// Each read's opens are logged from inside the worker (`openFile` wrapped
// by the check, through Playwright's handle on the worker: no
// bytes in the app), with where DuckDB put each open's 24 bytes. Held needs
// an open of each file past 2^31, or the run shows nothing and fails; so
// does dropped in Chromium. Firefox's and WebKit's allocators can give
// the dropped table's memory to the next opens (1.69 GiB, 2026-12-04), so
// there it's said, not required. **Passes** when every read counts what
// step 1 did. Run after a DuckDB-Wasm bump
// (`.claude/rules/toolchain.md`); WebKit or Firefox may not hold the table,
// which the run says.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/heap.ts [url] [--only chromium,firefox,webkit]

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, firefox, webkit, type BrowserType, type Page, type Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const only = flag('only')?.split(',') ?? ['chromium'];
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
if (only.some((name) => !(name in BROWSERS))) {
  console.error(`--only takes chromium, firefox, webkit; got ${only.join(',')}`);
  process.exit(2);
}
const TIMEOUT = 60_000;
/** 2.3 GiB of doubles (DuckDB counts ~3.1 GiB with it, at its limit). */
const BIG_ROWS = 308_700_000;
const READS = 5;
/** The most reads of a file in a phase, looking for an open past 2 GiB. */
const MOST_READS = 40;
const CSV_ROWS = 10_000;
const PARQUET = readFileSync(join(import.meta.dirname, '../data/gcat.parquet'));
const HIGH = 2 ** 31;

type Bridge = {
  registerFile(name: string, source: File | string): Promise<unknown>;
  query(sql: string, id: number): Promise<Uint8Array>;
};
type CheckGlobal = {
  __tychoBridge?: Bridge;
  __checkFiles?: Record<string, File>;
};
type WorkerGlobal = {
  DUCKDB_RUNTIME?: Record<string, unknown>;
  __checkOpens?: number[];
};

let nextId = 970_000;
const send = (page: Page, sql: string): Promise<string | null> =>
  page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [sql, nextId++] as const,
  );

/** The one value `sql` selects, as text, or the error that stopped it
 *  (read out of an `error()` DuckDB raises with it: nothing here decodes
 *  Arrow). */
async function read(page: Page, sql: string): Promise<{ value: string } | { error: string }> {
  const message = await send(page, `SELECT error('heap-read:' || coalesce((${sql})::VARCHAR, '') || ':heap-end')`);
  const value = message?.match(/heap-read:([\s\S]*?):heap-end/)?.[1];
  return value === undefined ? { error: message ?? 'no answer' } : { value };
}

/** DuckDB's worker: the one with DuckDB-Wasm's runtime. */
async function duckdbWorker(page: Page): Promise<Worker> {
  for (const worker of page.workers()) {
    if (await worker.evaluate(() => typeof (globalThis as WorkerGlobal).DUCKDB_RUNTIME === 'object').catch(() => false)) return worker;
  }
  throw new Error("DuckDB's worker wasn't found");
}

/** Wraps the runtime's `openFile` to log where each open's 24 bytes land: the first 24-byte
 *  `_malloc` of the call. */
const logOpens = (worker: Worker) =>
  worker.evaluate(() => {
    const g = globalThis as unknown as WorkerGlobal;
    const runtime = g.DUCKDB_RUNTIME as {
      openFile: (mod: { _malloc: (n: number) => number }, ...rest: unknown[]) => number;
    };
    const open = runtime.openFile;
    g.__checkOpens = [];
    runtime.openFile = function (mod, ...rest) {
      const malloc = mod._malloc;
      let at: number | null = null;
      mod._malloc = (bytes) => {
        const pointer = malloc(bytes);
        if (bytes === 24 && at === null) at = pointer >>> 0;
        return pointer;
      };
      try {
        return open.call(this, mod, ...rest);
      } finally {
        mod._malloc = malloc;
        if (at !== null) g.__checkOpens!.push(at);
      }
    };
  });

const takeOpens = (worker: Worker) =>
  worker.evaluate(() => {
    const g = globalThis as unknown as WorkerGlobal;
    const opens = g.__checkOpens!;
    g.__checkOpens = [];
    return opens;
  });

interface Read {
  phase: string;
  kind: 'csv' | 'parquet';
  rows: number | null;
  error: string | null;
  /** Where its opens put their 24 bytes, the highest. */
  high: number | null;
}

let fileNumber = 0;
/** Registers a new name for `kind`'s file and reads it once. */
async function readOnce(page: Page, worker: Worker, phase: string, kind: Read['kind']): Promise<Read> {
  const name = `tycho/heap-${++fileNumber}.${kind}`;
  await takeOpens(worker);
  await page.evaluate(
    ([name, kind]) => {
      const g = globalThis as CheckGlobal;
      return g.__tychoBridge!.registerFile(name!, g.__checkFiles![kind!]!);
    },
    [name, kind] as const,
  );
  let answer: { value: string } | { error: string };
  if (kind === 'csv') {
    const table = `heap_csv_${fileNumber}`;
    const made = await send(page, `CREATE TABLE ${table} AS SELECT * FROM read_csv('${name}')`);
    answer = made !== null ? { error: made } : await read(page, `SELECT count(*) FROM ${table}`);
    await send(page, `DROP TABLE IF EXISTS ${table}`);
  } else {
    answer = await read(page, `SELECT count(*) FROM read_parquet('${name}')`);
  }
  const opens = await takeOpens(worker);
  return {
    phase,
    kind,
    rows: 'value' in answer ? Number(answer.value) : null,
    error: 'error' in answer ? answer.error.split('\n')[0]! : null,
    high: opens.length ? Math.max(...opens) : null,
  };
}

const gib = (bytes: number | null) => (bytes === null ? 'no open seen' : `${(bytes / 2 ** 30).toFixed(2)} GiB`);

let failures = 0;
const report = (browser: string, ok: boolean, what: string, detail: string) => {
  if (!ok) failures += 1;
  console.log(`${browser.padEnd(9)}${ok ? 'ok  ' : 'FAIL'}  ${what}: ${detail}`);
};

for (const name of only) {
  const browser = await BROWSERS[name]!.launch();
  try {
    const context = await browser.newContext({
      viewport: { width: 1440, height: 900 },
    });
    const page = await context.newPage();
    const errors: string[] = [];
    page.on('pageerror', (error) => errors.push(error.message));
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
    await page.evaluate(
      ([rows, parquet]) => {
        const lines = ['id,name,value'];
        for (let i = 0; i < (rows as number); i++) lines.push(`${i},row ${i},${i * 0.5}`);
        (globalThis as CheckGlobal).__checkFiles = {
          csv: new File([lines.join('\n')], 'heap.csv'),
          parquet: new File([new Uint8Array(parquet as number[])], 'heap.parquet'),
        };
      },
      [CSV_ROWS, [...PARQUET]] as const,
    );
    const worker = await duckdbWorker(page);
    await logOpens(worker);

    const reads: Read[] = [];
    const pastHigh = (phase: string, kind: Read['kind']) => reads.filter((r) => r.phase === phase && r.kind === kind && r.high !== null && r.high >= HIGH).length;
    const readAll = async (phase: string, high = false) => {
      for (let i = 0; i < READS; i++) for (const kind of ['csv', 'parquet'] as const) reads.push(await readOnce(page, worker, phase, kind));
      if (!high) return;
      for (const kind of ['csv', 'parquet'] as const) {
        for (let i = READS; i < MOST_READS && pastHigh(phase, kind) === 0; i++) reads.push(await readOnce(page, worker, phase, kind));
      }
    };
    await readAll('before');
    const whole = {
      csv: reads.find((r) => r.kind === 'csv' && r.rows !== null)?.rows ?? null,
      parquet: reads.find((r) => r.kind === 'parquet' && r.rows !== null)?.rows ?? null,
    };
    report(name, whole.csv === CSV_ROWS && whole.parquet !== null, 'reads low in the heap', `CSV ${whole.csv} rows, Parquet ${whole.parquet} rows`);

    const held = await send(page, `CREATE TABLE heap_big AS SELECT random() AS r FROM range(${BIG_ROWS})`);
    if (held !== null) report(name, false, 'a 2.3 GiB table held', `the browser couldn't hold it: ${held.split('\n')[0]}`);
    else await readHeld();
    for (const error of errors) report(name, false, 'no page error', error.split('\n')[0]!);
    await context.close();

    async function readHeld() {
      await readAll('held', true);
      const dropped = await send(page, 'DROP TABLE heap_big');
      if (dropped !== null) report(name, false, 'the table dropped', dropped.split('\n')[0]!);
      await readAll('dropped', true);

      for (const r of reads) {
        report(name, r.rows === whole[r.kind], `${r.phase.padEnd(8)}${r.kind.padEnd(8)}opened at ${gib(r.high)}`, r.error ?? `${r.rows} rows`);
      }
      for (const phase of ['held', 'dropped']) {
        for (const kind of ['csv', 'parquet'] as const) {
          const past = pastHigh(phase, kind);
          const tried = reads.filter((r) => r.phase === phase && r.kind === kind).length;
          // Firefox's and WebKit's allocators can hand the dropped table's
          // memory back to the next opens, low: there the dropped phase is
          // said, not required.
          if (past === 0 && phase === 'dropped' && name !== 'chromium') {
            console.log(
              `${name.padEnd(9)}note  ${phase}: ${kind} opened past 2 GiB: none (the freed table's memory reused); these reads show nothing past it`,
            );
            continue;
          }
          report(name, past > 0, `${phase}: ${kind} opened past 2 GiB`, `${past} of ${tried} reads`);
        }
      }
    }
  } catch (error) {
    report(name, false, 'the run finished', error instanceof Error ? error.message.split('\n')[0]! : String(error));
  } finally {
    await browser.close();
  }
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
