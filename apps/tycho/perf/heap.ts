// A file opened past 2 GiB of DuckDB's heap, through the page: the wrapper
// around DuckDB-Wasm's `openFile` that Tycho's plugin of the engine runs in
// DuckDB's worker (`web/src/engine/open-file.ts`, `OPEN_FILE_SOURCE`), which keeps the open whole where DuckDB-Wasm 1.32.0
// reads its size as 0 (`engines/duckdb/CLAUDE.md`, the gotchas). Below the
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
// Each read's opens are logged from inside the worker (`openFile` wrapped
// once more by the check, through Playwright's handle on the worker: no
// bytes in the app), with where DuckDB put each open's 24 bytes. Held needs
// an open of each file past 2^31, or the run shows nothing and fails; so
// does dropped in Chromium. Firefox's and WebKit's allocators can give
// the dropped table's memory to the next opens (1.69 GiB, 2026-12-04), so
// there it's said, not required. **Passes** when every read counts what
// step 1 did.
//
// `--without wrapper` names DuckDB's worker so the wrapper stays out (the
// engine as DuckDB-Wasm ships it): it passes when a read past 2 GiB counts
// short or fails as an empty file would, the fault shown. `--without patch`
// keeps the guard alone: it passes when every read past 2 GiB is a failed
// open in the guard's words and none counts short. There the dropped phase
// is said, not required, in Chromium too: an open the guard fails frees its
// 24 bytes and the next takes them again, so its ten opens land at one
// address, past 2 GiB or not (2.89 GiB in four runs, 1.50 in a fifth,
// 2026-12-22), and the held phase is what shows the guard. Each run first reads the
// mark the wrapper sets on the runtime (`OPEN_FILE_MARK`), so a control
// that didn't take fails as such, not as the fault. Run after a DuckDB-Wasm bump
// (`.claude/rules/toolchain.md`); WebKit or Firefox may not hold the table,
// which the run says.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/heap.ts [url] [--only chromium,firefox,webkit] [--without wrapper|patch]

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
const without = flag('without');
if (without !== undefined && without !== 'wrapper' && without !== 'patch') {
  console.error(`--without takes wrapper or patch; got ${without}`);
  process.exit(2);
}
const BROWSERS: Record<string, BrowserType> = { chromium, firefox, webkit };
if (only.some((name) => !(name in BROWSERS))) {
  console.error(`--only takes chromium, firefox, webkit; got ${only.join(',')}`);
  process.exit(2);
}
const TIMEOUT = 60_000;
/** The plugin's `WITHOUT_PREFIX` (`web/src/engine/open-file.ts`), which
 *  names DuckDB's worker, and its `OPEN_FILE_MARK` with what it holds for
 *  each run: the mark is read first, so a renamed prefix fails the run. */
const WITHOUT_PREFIX = 'seiza-duckdb:';
const OPEN_FILE_MARK = '__seizaOpenFile';
const EXPECTED_MARK = without === 'wrapper' ? null : without === 'patch' ? 'guard' : 'patch';
/** 2.3 GiB of doubles (DuckDB counts ~3.1 GiB with it, at its limit). */
const BIG_ROWS = 308_700_000;
const READS = 5;
const CSV_ROWS = 10_000;
/** The guard's words (`OPEN_FILE_SOURCE`). */
const GUARD = /its size was lost opening it past 2 GiB/;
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

/** Names DuckDB's worker (the blob one the engine starts) for `--without`. */
function nameWorker(name: string) {
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(script: string | URL, options?: WorkerOptions) {
      super(script, String(script).startsWith('blob:') ? { ...options, name } : options);
    }
  };
}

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

/** Wraps the runtime's `openFile` (the engine's wrapper, if it's in, sits
 *  inside) to log where each open's 24 bytes land: the first 24-byte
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

if (without === 'wrapper') console.log("Control: DuckDB-Wasm's openFile as it ships. A read past 2 GiB must come back short.\n");
if (without === 'patch') console.log('Control: the guard alone. Every read past 2 GiB must be a failed open.\n');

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
    if (without) await context.addInitScript(nameWorker, `${WITHOUT_PREFIX}without-${without}`);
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
    const mark = await worker.evaluate((key) => ((globalThis as WorkerGlobal).DUCKDB_RUNTIME?.[key] as string | undefined) ?? null, OPEN_FILE_MARK);
    const needs = EXPECTED_MARK ?? 'not installed';
    report(name, mark === EXPECTED_MARK, "the engine's wrapper", mark === EXPECTED_MARK ? needs : `${mark ?? 'not installed'}, where this run needs ${needs}`);
    await logOpens(worker);

    const reads: Read[] = [];
    const readAll = async (phase: string) => {
      for (let i = 0; i < READS; i++) for (const kind of ['csv', 'parquet'] as const) reads.push(await readOnce(page, worker, phase, kind));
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
      await readAll('held');
      const dropped = await send(page, 'DROP TABLE heap_big');
      if (dropped !== null) report(name, false, 'the table dropped', dropped.split('\n')[0]!);
      await readAll('dropped');

      let shortPast = 0;
      for (const r of reads) {
        const right = r.rows === whole[r.kind];
        const guarded = r.error !== null && GUARD.test(r.error);
        const high = r.high !== null && r.high >= HIGH;
        if (high && !right && !guarded) shortPast += 1;
        const what = `${r.phase.padEnd(8)}${r.kind.padEnd(8)}opened at ${gib(r.high)}`;
        // Without the wrapper, each read is what the fault does: said, and
        // judged together below.
        if (without === 'wrapper') {
          console.log(`${name.padEnd(9)}${right ? 'whole' : 'short'} ${what}: ${r.error ?? `${r.rows} rows`}`);
          continue;
        }
        // With the guard alone, a read past 2 GiB fails in its words; below, and
        // with the patch, every read is whole.
        report(name, without === 'patch' && high ? guarded : right, what, r.error ?? `${r.rows} rows`);
      }
      if (without === 'wrapper') report(name, shortPast > 0, 'the shipped runtime reads short past 2 GiB', `${shortPast} read(s)`);
      for (const phase of ['held', 'dropped']) {
        for (const kind of ['csv', 'parquet'] as const) {
          const past = reads.filter((r) => r.phase === phase && r.kind === kind && r.high !== null && r.high >= HIGH).length;
          // Firefox's and WebKit's allocators can hand the dropped table's
          // memory back to the next opens, low: there the dropped phase is
          // said, not required.
          // With the guard alone every open lands where the last one failed,
          // one place for the ten, so the phase is a coin toss in any browser.
          if (past === 0 && phase === 'dropped' && (name !== 'chromium' || without === 'patch')) {
            console.log(
              `${name.padEnd(9)}note  ${phase}: ${kind} opened past 2 GiB: none (the freed table's memory reused); these reads show nothing of the ${without === 'patch' ? 'guard' : 'patch'}`,
            );
            continue;
          }
          report(name, past > 0, `${phase}: ${kind} opened past 2 GiB`, `${past} of ${READS} reads`);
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
