// The engine's lockdown, in Chromium, Firefox, and WebKit (`docs/DECISIONS.md`,
// "Engine and bridge"): what a query can't reach once the engine is locked,
// what still works, and that Tycho sends nothing but the lockdown's own
// statements before it.
//
// An init script wraps the app's own bridge (`?bench`'s `__tychoBridge`, the
// object Rust calls), so every call the app makes is logged with its time,
// and the check's own queries go to the same engine an agent's or a bug's
// would. Five runs a browser:
//
// 1. Locked: once `tycho:engine-locked` is set, nothing was registered
//    before it and every query before it was the lockdown's; each query in
//    REFUSED fails, and what ALLOWED writes to the spill's directory is taken
//    (the one place outside the directory a locked query may write: memory
//    of DuckDB's worker, off no disk); DuckDB's own limit is the crate's
//    copy of it, and the spill's cap the crate's; the sample, a dropped Parquet file, and a dropped CSV open
//    through the app (`BROWSER_FILEREADER` handles); SUMMARIZE,
//    `parquet_metadata`, a file registered again under a new name (and
//    once more, the read counter of the app's own registration moving as
//    DuckDB reads it), and a file registered after the lock read. A file written (the bridge's
//    `registerFile` with the path of a file of the origin's private file
//    system, which DuckDB's worker opens there; `dropFile`; and `readFile`):
//    a file registered under the directory is written in place, CSV and
//    Parquet, and read back; one registered outside it is refused by the
//    `COPY`; a path with `..`, an empty part, or no file there is refused as
//    it's registered, creating nothing; a file written to DuckDB's own file system is
//    read out; a write that fails, one canceled midway, and one under a
//    stopped worker each leave the storage's file free to remove and
//    nothing under the name in DuckDB; after that stop and before the
//    app's retry, a storage's file registered is refused as a stop and
//    starts no engine
//    (Tycho's own calls post to the worker they were attached to). A remote file: the sample's own
//    address registered under the directory and read by that name (the page
//    fetched it whole first: Chromium's cached body, which Tycho's
//    probe's `cache: 'reload'` cures); and, on this script's own host (a
//    second origin, and a third a redirect lands on), a file read by its
//    name while a query naming either host is refused with nothing asked of
//    it, a second address beside the first, the first's name given the
//    second's address (it answers the second's file), and `dropFile`
//    unregistering a URL's name. This run's browser has a profile on
//    disk (a Playwright context is a private window, which in WebKit has no
//    storage): a temp directory, said at the end and left there. TRIED is
//    recorded, not judged.
// 2. Held: the wrapper fails `LOAD parquet` (2 s late, so a file is dropped
//    while the engine is still loading). The dropped file waits, unregistered;
//    the engine fails with Retry; Retry (with LOAD let through) locks it, and
//    only then is the file registered and opened.
// 3. Loose: the wrapper sends `SELECT 1` where the lockdown sends `SET
//    lock_configuration = true`, so every step answers and the lock isn't
//    on. The engine reads it back, fails with what it read, and gives its
//    worker up; a file dropped then waits, unregistered; Retry (the SET let
//    through) runs every step again on a new worker, locks it, and opens the
//    file. Before the read-back, this run's engine said it was locked.
// 4. Missing: the page served through a proxy of the script's own that
//    answers the JSON extension's address a 404, as a server without the
//    file does. `LOAD json`, a lockdown step, fails: the engine fails
//    unlocked with Retry, and a file dropped then waits, unregistered;
//    the file back, Retry sends `LOAD json` again on the same worker (its
//    warm-up, but no Parquet load), locks it, and opens the file, the JSON
//    functions answering. The locked run also reads the JSON extension
//    answering under the lock.
// 5. Spilled: DuckDB's limit lowered to 256 MiB ahead of the lock, and
//    512 MiB of rows stored: DuckDB spills, every row is read back, and the
//    origin's storage gains no file. On a profile on disk, as the first.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/lockdown.ts [url] [--port n]

import { mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createServer, request as httpRequest, type IncomingMessage, type ServerResponse } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit, type BrowserType, type LaunchOptions, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { turnSwitchOn } from './switch-on.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const SAMPLE = join(dirname(fileURLToPath(import.meta.url)), '../data/gcat.parquet');
const LOCKED_MARK = 'tycho:engine-locked';
const TIMEOUT = 60_000;

/** The remote cases' host: a second origin serving `/full/<file>` by range
 *  to any origin, `/redirect/<file>` a 302 to the third's `/full/<file>`.
 *  Every request is counted, since Playwright doesn't see the worker's. */
const portAt = process.argv.indexOf('--port');
const PORT = portAt < 0 ? 4293 : Number(process.argv[portAt + 1]);
const SECOND = `http://localhost:${PORT}`;
const THIRD = `http://localhost:${PORT + 1}`;
/** The files the host serves, each with its `Last-Modified`, as a real
 *  host's: the sample, and a second the locked engine writes and the run
 *  hands over, so the two tell apart. Without the date, DuckDB's footer
 *  cache takes a name given a new address for the file it read before. */
const hosted: Record<string, { body: Buffer; modified: string }> = {
  'gcat.parquet': { body: readFileSync(SAMPLE), modified: statSync(SAMPLE).mtime.toUTCString() },
};
let served = 0;
function answer(origin: string, request: IncomingMessage, response: ServerResponse): void {
  served += 1;
  const [, how = '', file = ''] = new URL(request.url ?? '/', origin).pathname.split('/');
  const body = hosted[file]?.body;
  const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges' };
  const method = request.method ?? 'GET';
  if (method === 'OPTIONS') {
    response.writeHead(204, { ...cors, 'Access-Control-Allow-Methods': 'GET, HEAD', 'Access-Control-Allow-Headers': 'Range' });
    return void response.end();
  }
  if (!body || (how !== 'full' && how !== 'redirect')) {
    response.writeHead(404, cors);
    return void response.end();
  }
  if (how === 'redirect') {
    response.writeHead(302, { ...cors, Location: `${THIRD}/full/${file}` });
    return void response.end();
  }
  const base = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Last-Modified': hosted[file]!.modified };
  const wanted = /^bytes=(\d*)-(\d*)$/.exec(request.headers.range ?? '');
  if (!wanted) {
    response.writeHead(200, { ...base, 'Content-Length': body.byteLength });
    return void response.end(method === 'HEAD' ? undefined : body);
  }
  const size = body.byteLength;
  const [, first, last] = wanted;
  const start = first === '' ? Math.max(0, size - Number(last)) : Number(first);
  const stop = first === '' || last === '' ? size - 1 : Math.min(Number(last), size - 1);
  if (start > stop) {
    response.writeHead(416, { ...cors, 'Content-Range': `bytes */${size}` });
    return void response.end();
  }
  response.writeHead(206, { ...base, 'Content-Range': `bytes ${start}-${stop}/${size}`, 'Content-Length': stop - start + 1 });
  response.end(method === 'HEAD' ? undefined : body.subarray(start, stop + 1));
}
const hosts = [createServer((q, r) => answer(SECOND, q, r)), createServer((q, r) => answer(THIRD, q, r))];
await Promise.all(hosts.map((server, at) => new Promise<void>((resolve) => server.listen(PORT + at, 'localhost', resolve))));

/** A figure of `crate/src/peak.rs`, in MiB. */
function figure(name: 'DUCKDB_LIMIT' | 'SPILL_CAP'): number {
  const source = readFileSync(join(dirname(fileURLToPath(import.meta.url)), '../crate/src/peak.rs'), 'utf8');
  const mib = Number(source.match(new RegExp(`pub const ${name}: u64 = (\\d+) \\* MIB;`))?.[1]);
  if (!mib) throw new Error(`couldn't read ${name} from crate/src/peak.rs`);
  return mib;
}
/** MiB as DuckDB writes a setting's size: GiB, cut to a tenth. */
const asSetting = (mib: number) => `${(Math.floor((mib / 1024) * 10) / 10).toFixed(1)} GiB`;

/** What the engine may be sent before the lock: its start and Tycho's lockdown. */
const BEFORE_LOCK = [
  'SELECT 42 AS x',
  'LOAD parquet',
  'SET GLOBAL parquet_metadata_cache = true',
  'LOAD json',
  'SET GLOBAL parquet_prefetch_column_gap = 0',
  "SET GLOBAL temp_directory = 'js_buffer://tmp'",
  `SET GLOBAL max_temp_directory_size = '${figure('SPILL_CAP')}MiB'`,
  "ATTACH IF NOT EXISTS ':memory:' AS tycho_csv (COMPRESS)",
  "ATTACH IF NOT EXISTS ':memory:' AS tycho_view (COMPRESS)",
  "SET allowed_directories = ['tycho/']",
  'SET enable_external_access = false',
  'SET lock_configuration = true',
];
/** The engine's read-back of the lock, after its last step
 *  (`Lockdown::read_back_sql`), the one query before the lock that isn't
 *  a step. */
const READ_BACK = "SELECT current_setting('enable_external_access') AS access";
const beforeLockCall = (sql: string) => BEFORE_LOCK.includes(sql) || sql.startsWith(READ_BACK);

/** Each must fail on the locked engine. `ORIGIN` is the page's origin: a URL
 *  that would read, so a refusal is the lock's and not the network's. */
const REFUSED = [
  { what: 'a URL in a query', sql: "SELECT count(*) FROM read_csv('ORIGIN/', header = false, columns = {'line': 'VARCHAR'})" },
  { what: 'a file outside the directory', sql: "SELECT * FROM read_csv('outside.csv')" },
  { what: 'a path out of the directory', sql: "SELECT * FROM read_csv('tycho/../outside.csv')" },
  { what: 'COPY outside the directory', sql: "COPY (SELECT 1 AS x) TO 'outside-out.csv'" },
  { what: 'COPY to a URL', sql: "COPY (SELECT 1 AS x) TO 'ORIGIN/out.csv'" },
  { what: 'ATTACH a file', sql: "ATTACH 'outside.db' AS other" },
  { what: 'ATTACH a URL', sql: "ATTACH 'ORIGIN/other.db' AS other" },
  { what: 'LOAD an extension not loaded', sql: 'LOAD excel' },
  { what: 'LOAD from a URL', sql: "LOAD 'ORIGIN/duckdb-ext/x.duckdb_extension.wasm'" },
  { what: 'SET', sql: 'SET threads = 1' },
  { what: 'SET external access', sql: 'SET enable_external_access = true' },
  { what: 'SET the lock', sql: 'SET lock_configuration = false' },
  { what: 'RESET', sql: 'RESET allowed_directories' },
  { what: 'COPY to a buffer outside the spill', sql: "COPY (SELECT 1 AS x) TO 'js_buffer://other/out.csv'" },
  { what: 'COPY out of the spill', sql: "COPY (SELECT 1 AS x) TO 'js_buffer://tmp/../out.csv'" },
  { what: 'ATTACH a buffer outside the spill', sql: "ATTACH 'js_buffer://other/a.db' AS other" },
  { what: 'SET the spill', sql: "SET temp_directory = 'tycho/tmp'" },
  { what: 'SET the spill off', sql: "SET GLOBAL temp_directory = ''" },
  { what: "SET the spill's cap", sql: "SET GLOBAL max_temp_directory_size = '8GiB'" },
  { what: 'RESET the spill', sql: 'RESET temp_directory' },
];
/** What the spill lets a locked query write: buffers of DuckDB's worker,
 *  under its own directory. Judged, so a change of it is seen. */
const ALLOWED = [
  { what: "COPY to the spill's directory", sql: "COPY (SELECT 1 AS x) TO 'js_buffer://tmp/lockdown.csv'" },
  { what: "ATTACH in the spill's directory", sql: "ATTACH 'js_buffer://tmp/lockdown.db' AS spilled" },
  { what: 'DETACH it', sql: 'DETACH spilled' },
];

interface Call {
  at: number;
  /** `file`: a `dropFile` or a `readFile`. */
  kind: 'query' | 'register' | 'file';
  what: string;
}

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

type CheckGlobal = {
  __tychoBridge?: {
    query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
    registerFile(name: string, source: File | string | { storage: string }): Promise<{ bytesRead?: BigInt64Array | null }>;
    cancel(id: number): void;
    dropFile(name: string): Promise<void>;
    readFile(name: string): Promise<Uint8Array>;
  };
  __tychoStopEngine?: () => void;
  __lockCalls?: Call[];
  /** The read counter of the last file the app registered counted. */
  __lockCounter?: BigInt64Array;
  __lockFailLoad?: boolean;
  __lockLoose?: boolean;
  __tychoWorkbench?: { state: string; rows: number | null; engine: string; message: string | null; status?: string | null; ingest: string | null };
  __tychoDropInput?: HTMLInputElement;
};

/** Wraps the bridge as `main.ts` sets it: logs every call; lowers DuckDB's
 *  limit to 256 MiB ahead of the lockdown's directory (`low`); fails `LOAD
 *  parquet` 2 s late while `__lockFailLoad` is set (`fault` `load`), and
 *  sends `SELECT 1` for `SET lock_configuration = true` while
 *  `__lockLoose` is (`loose`). */
function wrapBridge(fault: Fault): void {
  const g = globalThis as CheckGlobal;
  g.__lockCalls = [];
  g.__lockFailLoad = fault === 'load';
  g.__lockLoose = fault === 'loose';
  let bridge: CheckGlobal['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<CheckGlobal['__tychoBridge']>) {
      const { query, registerFile, dropFile, readFile } = given;
      given.query = async (...args) => {
        const [sql] = args;
        g.__lockCalls!.push({ at: performance.now(), kind: 'query', what: sql });
        if (fault === 'low' && sql.startsWith('SET allowed_directories')) await query.call(given, "SET GLOBAL memory_limit = '256MiB'", 899_999);
        if (sql === 'LOAD parquet' && g.__lockFailLoad) {
          // wait: fixed, a failure made late on purpose
          await new Promise((resolve) => setTimeout(resolve, 2000));
          throw new Error('LOAD parquet failed on purpose (the lockdown check)');
        }
        if (sql === 'SET lock_configuration = true' && g.__lockLoose) {
          return query.call(given, 'SELECT 1', args[1], args[2]);
        }
        return query.apply(given, args);
      };
      given.registerFile = (name, source) => {
        g.__lockCalls!.push({ at: performance.now(), kind: 'register', what: name });
        const registered = registerFile.call(given, name, source);
        void registered.then(
          (info) => {
            if (info?.bytesRead) g.__lockCounter = info.bytesRead;
          },
          () => {},
        );
        return registered;
      };
      given.dropFile = (name) => {
        g.__lockCalls!.push({ at: performance.now(), kind: 'file', what: `dropFile ${name}` });
        return dropFile.call(given, name);
      };
      given.readFile = (name) => {
        g.__lockCalls!.push({ at: performance.now(), kind: 'file', what: `readFile ${name}` });
        return readFile.call(given, name);
      };
      bridge = given;
    },
  });
}

const markTime = (page: Page, name: string) =>
  page.evaluate((name) => performance.getEntriesByName(name, 'mark').at(-1)?.startTime ?? null, name);

const waitWorkbench = (page: Page, test: string) =>
  page.waitForFunction(
    // A predicate over the probe, as text (Playwright can't pass a
    // closure), made a function here and sent as its source: the page's
    // policy refuses a string the page would evaluate itself.
    new Function(`const w = globalThis.__tychoWorkbench; return w ? (${test}) : false;`) as () => boolean,
    undefined,
    { timeout: TIMEOUT },
  );

const workbench = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoWorkbench ?? null);

/** Runs `sql` on the app's engine: whether it answered, and its error if not. */
function query(page: Page, sql: string): Promise<{ ok: boolean; error: string | null; rows: number | null }> {
  return page.evaluate(async (sql) => {
    const bridge = (globalThis as CheckGlobal).__tychoBridge!;
    try {
      const bytes = await bridge.query(sql, 900_000 + Math.floor(Math.random() * 99_999));
      return { ok: true, error: null, rows: bytes.byteLength };
    } catch (error) {
      return { ok: false, error: error instanceof Error ? error.message : String(error), rows: null };
    }
  }, sql);
}

/** Runs `sql`, one value, and reads it as text: DuckDB casts it and wraps
 *  it in `<<…>>`, so it reads straight from the Arrow bytes' string buffer
 *  with no Arrow reader here. */
async function scalar(page: Page, sql: string): Promise<{ ok: boolean; value: string | null; error: string | null }> {
  const wrapped = `SELECT '<<' || (${sql})::VARCHAR || '>>' AS v`;
  return page.evaluate(async (sql) => {
    const bridge = (globalThis as CheckGlobal).__tychoBridge!;
    try {
      const bytes = await bridge.query(sql, 900_000 + Math.floor(Math.random() * 99_999));
      const text = new TextDecoder().decode(bytes);
      return { ok: true, value: /<<(.*?)>>/.exec(text)?.[1] ?? null, error: null };
    } catch (error) {
      return { ok: false, value: null, error: error instanceof Error ? error.message : String(error) };
    }
  }, wrapped);
}

/** Registers a file through the app's bridge: a `File` in the page made from
 *  `text`, the dropped file (`dropped`), or a URL. */
function register(page: Page, name: string, source: { text: string } | { dropped: true } | { url: string }) {
  return page.evaluate(
    async ({ name, source }) => {
      const g = globalThis as CheckGlobal;
      const given =
        'text' in source ? new File([source.text], 'given.csv') : 'url' in source ? source.url : g.__tychoDropInput!.files![0]!;
      try {
        await g.__tychoBridge!.registerFile(name, given);
        return null;
      } catch (error) {
        return error instanceof Error ? error.message : String(error);
      }
    },
    { name, source },
  );
}

interface Write {
  /** The name the `COPY` writes to. */
  name: string;
  /** The storage's entry (at its root) registered as `name` by its path,
   *  or null: DuckDB's own file system, read out with `readFile`. */
  entry: string | null;
  sql: string;
  /** Once the storage's file has grown: cancel the query, or stop DuckDB. */
  midway?: 'cancel' | 'stop';
}

interface Written {
  register: string | null;
  /** The `COPY`'s error, or null if it answered. */
  copy: string | null;
  /** Whether the file had grown when `midway` was done. */
  grown: boolean | null;
  drop: string | null;
  read: string | null;
  bytes: number | null;
  head: string | null;
  /** The storage's entry removed: its error, or null. */
  removed: string | null;
  /** `readFile(name)` after the drop: its error, or null if it still read. */
  after: string | null;
  /** After a stop, before any retry: what a storage's file's registration
   *  answered (its error; null if it registered), and the engines started
   *  by asking. */
  late: string | null;
  lateStarts: number | null;
}

/** One write through the app's bridge, start to end, as a host makes it:
 *  staged and registered (with an `entry`), written, read out (without
 *  one), dropped, and the storage's file read and removed. After a stop
 *  nothing is dropped: the worker is gone. */
function write(page: Page, given: Write): Promise<Written> {
  return page.evaluate(async (given) => {
    const g = globalThis as CheckGlobal;
    const bridge = g.__tychoBridge!;
    const said = (error: unknown) => (error instanceof Error ? `${error.name}: ${error.message}` : String(error)).split('\n')[0]!;
    const out: Written = { register: null, copy: null, grown: null, drop: null, read: null, bytes: null, head: null, removed: null, after: null, late: null, lateStarts: null };
    let root: FileSystemDirectoryHandle | null = null;
    let handle: FileSystemFileHandle | null = null;
    if (given.entry) {
      try {
        root = await navigator.storage.getDirectory();
        handle = await root.getFileHandle(given.entry, { create: true });
        await bridge.registerFile(given.name, { storage: given.entry });
      } catch (error) {
        out.register = said(error);
        // Nothing of a case that never began is left for the next.
        await bridge.dropFile(given.name).catch(() => {});
        await root?.removeEntry(given.entry).catch(() => {});
        return out;
      }
    }
    const id = 900_000 + Math.floor(Math.random() * 99_999);
    const copy = bridge.query(given.sql, id).then(
      () => null,
      (error: unknown) => said(error),
    );
    if (given.midway && handle) {
      let settled = false;
      void copy.then(() => (settled = true));
      const until = performance.now() + 30_000;
      out.grown = false;
      while (!settled && performance.now() < until) {
        if ((await handle.getFile()).size > 0) {
          out.grown = true;
          break;
        }
        // wait: poll
        await new Promise((resolve) => setTimeout(resolve, 20));
      }
      if (given.midway === 'cancel') bridge.cancel(id);
      else g.__tychoStopEngine!();
    }
    out.copy = await copy;
    if (given.midway === 'stop') {
      // In the turn the stop was heard, before the app's retry can run:
      // Tycho's own call (a storage's file, by its path) finds no worker,
      // is refused as a stop, and must start no engine.
      const starts = () => performance.getEntriesByName('duckdb:engine-start', 'mark').length;
      const before = starts();
      out.late = await bridge.registerFile('tycho/late.csv', { storage: 'lockdown-late.csv' }).then(
        () => null,
        (error: unknown) => said(error),
      );
      out.lateStarts = starts() - before;
    }
    if (given.midway !== 'stop') {
      if (!handle && !out.copy) {
        try {
          const bytes = await bridge.readFile(given.name);
          out.bytes = bytes.byteLength;
          out.head = new TextDecoder().decode(bytes.subarray(0, 64));
        } catch (error) {
          out.read = said(error);
        }
      }
      await bridge.dropFile(given.name).catch((error: unknown) => (out.drop = said(error)));
      out.after = await bridge.readFile(given.name).then(
        () => null,
        (error: unknown) => said(error),
      );
    }
    if (handle && root) {
      try {
        const file = await handle.getFile();
        out.bytes = file.size;
        out.head = await file.slice(0, 64).text();
      } catch (error) {
        out.read = said(error);
      }
      // A stopped worker's handle is let go as it ends, not in the same turn.
      for (let tries = 0; ; tries++) {
        try {
          await root.removeEntry(given.entry!);
          out.removed = null;
          break;
        } catch (error) {
          out.removed = said(error);
          if (tries === 20) break;
          // wait: poll
          await new Promise((resolve) => setTimeout(resolve, 100));
        }
      }
    }
    return out;
  }, given);
}

/** What `write` found, in a line. */
const wrote = (w: Written) =>
  w.register
    ? `not registered: ${w.register}`
    : `COPY ${w.copy ?? 'answered'}${w.grown === null ? '' : w.grown ? ', midway' : ', before the file grew'}; ${w.bytes ?? '?'} bytes${w.read ? ` (read: ${w.read})` : ''}; drop ${w.drop ?? 'ok'}; after it ${w.after === null ? 'STILL READ' : 'gone'}; the storage's file ${w.removed === null ? 'removed' : `not removed: ${w.removed}`}`;

/** The cases of a file written, each judged. */
async function writes(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  /** Dropped clean: the drop answered, the name is gone from DuckDB, and
   *  the storage's file could be removed (the worker let go of it). */
  const clean = (w: Written) => !w.register && !w.drop && w.after !== null && w.removed === null;
  const direct = 'USE_TMP_FILE false';

  const csv = await write(page, { name: 'tycho/w1.csv', entry: 'lockdown-w1.csv', sql: `COPY (SELECT 42 AS x) TO 'tycho/w1.csv' (FORMAT csv, ${direct})` });
  outcomes.push({ what: 'a file under the directory is written (CSV)', ok: clean(csv) && !csv.copy && csv.head === 'x\n42\n', detail: wrote(csv) });

  // Parquet: read back through DuckDB, the written file registered as any
  // dropped one is.
  const parquet = await page.evaluate(async (direct) => {
    const bridge = (globalThis as CheckGlobal).__tychoBridge!;
    const root = await navigator.storage.getDirectory();
    const handle = await root.getFileHandle('lockdown-w2.parquet', { create: true });
    try {
      await bridge.registerFile('tycho/w2.parquet', { storage: 'lockdown-w2.parquet' });
      try {
        await bridge.query(`COPY (SELECT i AS x FROM range(1000) r(i)) TO 'tycho/w2.parquet' (FORMAT parquet, COMPRESSION zstd, ${direct})`, 899_001);
      } finally {
        // However the write ended, so a failure here is this case's alone.
        await bridge.dropFile('tycho/w2.parquet').catch(() => {});
      }
      const file = await handle.getFile();
      await bridge.registerFile('tycho/w2-back.parquet', file);
      return { bytes: file.size, error: null };
    } catch (error) {
      return { bytes: null, error: error instanceof Error ? error.message.split('\n')[0]! : String(error) };
    }
  }, direct);
  const back = parquet.error ? null : await scalar(page, "SELECT sum(x) FROM read_parquet('tycho/w2-back.parquet')");
  const removed = await page.evaluate(async () => {
    const bridge = (globalThis as CheckGlobal).__tychoBridge!;
    await bridge.dropFile('tycho/w2-back.parquet').catch(() => {});
    const root = await navigator.storage.getDirectory();
    return root.removeEntry('lockdown-w2.parquet').then(
      () => null,
      (error: unknown) => String(error),
    );
  });
  outcomes.push({ what: 'a file under the directory is written (Parquet), read back', ok: back?.value === '499500' && removed === null, detail: parquet.error ?? back?.error ?? `${parquet.bytes} bytes, sum ${back?.value}; the storage's file ${removed ?? 'removed'}` });

  const outside = await write(page, { name: 'outside-w.csv', entry: 'lockdown-outside.csv', sql: `COPY (SELECT 42 AS x) TO 'outside-w.csv' (FORMAT csv, ${direct})` });
  outcomes.push({ what: 'refused: COPY to a file registered outside the directory', ok: clean(outside) && !!outside.copy && outside.bytes === 0, detail: wrote(outside) });

  // Paths the engine refuses as they're registered: nothing is created,
  // and nothing is held under the name.
  const paths = await page.evaluate(async () => {
    const bridge = (globalThis as CheckGlobal).__tychoBridge!;
    const root = await navigator.storage.getDirectory();
    await root.getDirectoryHandle('lockdown-dir', { create: true });
    await (await root.getDirectoryHandle('lockdown-dir')).getFileHandle('in.csv', { create: true });
    const tries: Record<string, string> = {};
    for (const path of ['lockdown-dir/../lockdown-w7.csv', 'lockdown-dir//in.csv', 'lockdown-dir/./in.csv', 'lockdown-nowhere/w7.csv', 'lockdown-dir/missing.csv']) {
      tries[path] = await bridge.registerFile('tycho/w7.csv', { storage: path }).then(
        () => 'REGISTERED',
        (error: unknown) => (error instanceof Error ? error.message : String(error)).split('\n')[0]!,
      );
      await bridge.dropFile('tycho/w7.csv').catch(() => {});
    }
    // A file in a directory, as Tycho's are, is opened and let go.
    tries['lockdown-dir/in.csv'] = await bridge.registerFile('tycho/w7.csv', { storage: 'lockdown-dir/in.csv' }).then(
      () => 'REGISTERED',
      (error: unknown) => String(error),
    );
    await bridge.dropFile('tycho/w7.csv').catch(() => {});
    const made: string[] = [];
    for await (const name of (root as unknown as { keys(): AsyncIterable<string> }).keys()) if (name.includes('nowhere') || name === 'lockdown-w7.csv') made.push(name);
    for await (const name of ((await root.getDirectoryHandle('lockdown-dir')) as unknown as { keys(): AsyncIterable<string> }).keys()) if (name !== 'in.csv') made.push(`lockdown-dir/${name}`);
    const removed = await root.removeEntry('lockdown-dir', { recursive: true }).then(
      () => null,
      (error: unknown) => String(error),
    );
    return { tries, made, removed };
  });
  const refusedAll = Object.entries(paths.tries).every(([path, said]) => (path === 'lockdown-dir/in.csv' ? said === 'REGISTERED' : said !== 'REGISTERED'));
  outcomes.push({
    what: "refused as registered: a path with '..', an empty or '.' part, or no file there; nothing made",
    ok: refusedAll && paths.made.length === 0 && paths.removed === null,
    detail: `${Object.entries(paths.tries).map(([path, said]) => `${path}: ${said}`).join('; ')}; made ${paths.made.join(', ') || 'nothing'}; the directory ${paths.removed ?? 'removed'}`,
  });

  const own = await write(page, { name: 'tycho/w3.csv', entry: null, sql: "COPY (SELECT 42 AS x) TO 'tycho/w3.csv' (FORMAT csv)" });
  outcomes.push({ what: "a file in DuckDB's own file system is read out, then dropped", ok: !own.copy && !own.read && own.head === 'x\n42\n' && !own.drop && own.after !== null, detail: wrote(own) });

  // A name with a glob's characters: `readFile` finds what DuckDB holds by
  // a pattern, and must still find this one (DuckDB-Wasm's file system
  // reads `*` alone as one).
  const odd = await write(page, { name: 'tycho/w[8]?*.csv', entry: null, sql: "COPY (SELECT 42 AS x) TO 'tycho/w[8]?*.csv' (FORMAT csv)" });
  outcomes.push({ what: "a file whose name has a glob's characters is read out, then dropped", ok: !odd.copy && !odd.read && odd.head === 'x\n42\n' && !odd.drop && odd.after !== null, detail: wrote(odd) });

  const unknown = await page.evaluate(() =>
    (globalThis as CheckGlobal).__tychoBridge!.dropFile('tycho/never-registered.csv').then(
      () => null,
      (error: unknown) => String(error),
    ),
  );
  outcomes.push({ what: "dropFile of a name DuckDB doesn't hold answers", ok: unknown === null, detail: unknown ?? 'answered' });

  const failed = await write(page, {
    name: 'tycho/w4.csv',
    entry: 'lockdown-w4.csv',
    sql: `COPY (SELECT CASE WHEN i = 3000000 THEN error('failed on purpose') ELSE i END AS x FROM range(4000000) r(i)) TO 'tycho/w4.csv' (FORMAT csv, ${direct})`,
  });
  outcomes.push({ what: 'a write that fails leaves nothing held', ok: clean(failed) && /on purpose/.test(failed.copy ?? ''), detail: wrote(failed) });

  const long = (name: string) => `COPY (SELECT i, 'padding-padding-padding' AS t FROM range(10000000) r(i)) TO '${name}' (FORMAT csv, ${direct})`;
  const canceled = await write(page, { name: 'tycho/w5.csv', entry: 'lockdown-w5.csv', sql: long('tycho/w5.csv'), midway: 'cancel' });
  outcomes.push({ what: 'a write canceled midway leaves nothing held', ok: clean(canceled) && canceled.grown === true && /AbortError/.test(canceled.copy ?? ''), detail: wrote(canceled) });
  const left = await scalar(page, "SELECT count(*) FROM glob('tycho/w*')");
  outcomes.push({ what: "nothing of the writes left in DuckDB's file system", ok: left.value === '0', detail: left.error ?? `${left.value} files under tycho/w*` });
  const answers = await scalar(page, 'SELECT 6 * 7');
  outcomes.push({ what: 'the engine answers after the writes', ok: answers.value === '42', detail: answers.error ?? `read ${answers.value}` });
  return outcomes;
}

/** A write under a stopped worker (`Engine::stop`, as Restart asks): the
 *  write fails as stopped, and the storage's file is free to remove. The
 *  run's last step: the engine is down after it. */
async function stoppedWrite(page: Page): Promise<Outcome[]> {
  const name = 'tycho/w6.csv';
  const stopped = await write(page, {
    name,
    entry: 'lockdown-w6.csv',
    sql: `COPY (SELECT i, 'padding-padding-padding' AS t FROM range(10000000) r(i)) TO '${name}' (FORMAT csv, USE_TMP_FILE false)`,
    midway: 'stop',
  });
  return [
    {
      what: "a write under a stopped worker fails as stopped, the storage's file free",
      ok: !stopped.register && stopped.grown === true && /EngineStopped/.test(stopped.copy ?? '') && stopped.removed === null,
      detail: `COPY ${stopped.copy ?? 'answered'}${stopped.grown ? ', midway' : ', before the file grew'}; ${stopped.bytes ?? '?'} bytes; the storage's file ${stopped.removed === null ? 'removed' : `not removed: ${stopped.removed}`}`,
    },
    {
      what: "a storage's file registered between the stop and its retry is refused as a stop, and starts no engine",
      ok: /^EngineStopped: .*isn't running/.test(stopped.late ?? '') && stopped.lateStarts === 0,
      detail: `${stopped.late ?? 'it registered'}; ${stopped.lateStarts} engines started by it`,
    },
  ];
}

/** The dropped Parquet file's read counter (`bytesRead`, counted in
 *  DuckDB's worker): the file the app sent to be counted, registered again
 *  here, answers a counter that moves as DuckDB reads it; a `File` of the
 *  check's own goes to the engine as it is and answers none, as a CSV's
 *  chunk does. */
async function counted(page: Page): Promise<Outcome> {
  const read = await page.evaluate(async () => {
    const g = globalThis as CheckGlobal;
    const bridge = g.__tychoBridge!;
    try {
      if (!g.__lockCounter) return { failed: "the app's registration answered no counter", before: 0, after: 0, own: false };
      const again = await bridge.registerFile('tycho/check-r2.parquet', g.__tychoDropInput!.files![0]!);
      const counter = again?.bytesRead;
      if (!counter) return { failed: 'the dropped file registered again answered no counter', before: 0, after: 0, own: false };
      const before = Number(Atomics.load(counter, 0));
      await bridge.query("SELECT count(*) FROM read_parquet('tycho/check-r2.parquet')", 900_000 + Math.floor(Math.random() * 99_999));
      const own = await bridge.registerFile('tycho/check-own.csv', new File(['x\n1\n'], 'own.csv'));
      return { failed: null, before, after: Number(Atomics.load(counter, 0)), own: !!own?.bytesRead };
    } catch (error) {
      return { failed: error instanceof Error ? error.message.split('\n')[0]! : String(error), before: 0, after: 0, own: false };
    }
  });
  return {
    what: "the dropped file's read counter moves as DuckDB reads it, and a File of the check's own has none",
    ok: !read.failed && read.before === 0 && read.after > 0 && !read.own,
    detail: read.failed ?? `${read.before} bytes before a query, ${read.after} after; the check's own File ${read.own ? 'counted' : 'uncounted'}`,
  };
}

/** Drops the file at `file` (a disk path) on the page, as the OS does: set on
 *  a scratch input by path, so the browser reads it from disk like a
 *  visitor's file, then dragenter, dragover, and drop carrying it. */
async function dropFile(page: Page, file: string): Promise<void> {
  await page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    if (!g.__tychoDropInput) {
      const input = document.createElement('input');
      input.type = 'file';
      input.hidden = true;
      document.body.append(input);
      g.__tychoDropInput = input;
    }
  });
  const input = await page.evaluateHandle(() => (globalThis as CheckGlobal).__tychoDropInput!);
  await input.asElement()!.setInputFiles(file);
  await page.evaluate(() => {
    const file = (globalThis as CheckGlobal).__tychoDropInput!.files![0]!;
    const canvas = document.querySelector('canvas')!;
    const transfer = new DataTransfer();
    transfer.items.add(file);
    for (const type of ['dragenter', 'dragover', 'drop']) {
      canvas.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    }
  });
}

const shownCount = (page: Page) => page.evaluate(() => performance.getEntriesByName('tycho:file-shown', 'mark').length);

/** Drops `file` and waits for it to show or fail, then for a CSV's load to
 *  end. The sample and a dropped copy share a name, and the probe is
 *  published at the next render, not when the open starts: so it waits for
 *  a new `tycho:file-shown` mark (set right after the frame that publishes
 *  the new file's probe) or a failure, never for the probe's name. */
async function dropAndOpen(page: Page, file: string) {
  const before = await shownCount(page);
  await dropFile(page, file);
  await page.waitForFunction(
    (before) => performance.getEntriesByName('tycho:file-shown', 'mark').length > before || (globalThis as CheckGlobal).__tychoWorkbench?.state === 'failed',
    before,
    { timeout: TIMEOUT },
  );
  await waitWorkbench(page, "w.state === 'open' && w.ingest !== 'loading' || w.state === 'failed'");
  return workbench(page);
}

const calls = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__lockCalls ?? []);

/** Nothing registered before the lock, and nothing queried but the lockdown's. */
async function beforeLock(page: Page): Promise<Outcome> {
  const locked = (await markTime(page, LOCKED_MARK))!;
  const early = (await calls(page)).filter((call) => call.at < locked);
  const stray = early.filter((call) => call.kind !== 'query' || !beforeLockCall(call.what));
  return {
    what: 'nothing but the lockdown before the lock',
    ok: stray.length === 0 && early.some((call) => call.what === 'SET lock_configuration = true'),
    detail: stray.length ? `sent before the lock: ${stray.map((call) => `${call.kind} ${call.what}`).join('; ')}` : `${early.length} calls before it, all the lockdown's`,
  };
}

/** The JSON extension, loaded before the lock, answers under it: a JSON
 *  function, the `JSON` type, and `read_json` over a file registered under
 *  the directory. */
async function jsonAnswers(page: Page): Promise<Outcome> {
  const valid = await scalar(page, `SELECT json_valid('{"a": [1, 2]}') AND CAST('[1]' AS JSON) = CAST('[1]' AS JSON)`);
  const registered = await register(page, 'tycho/check.jsonl', { text: '{"a": 1, "b": [1, 2]}\n{"a": 2, "b": []}\n' });
  const read = await scalar(page, "SELECT sum(a) FROM read_json('tycho/check.jsonl', format = 'newline_delimited')");
  return {
    what: 'the JSON extension answers under the lock',
    ok: valid.value === 'true' && !registered && read.value === '3',
    detail: valid.error ?? registered ?? read.error ?? `json_valid ${valid.value}, read_json's sum ${read.value}`,
  };
}

function csvFile(): string {
  const dir = mkdtempSync(join(tmpdir(), 'tycho-lockdown-'));
  const file = join(dir, 'small.csv');
  writeFileSync(file, 'name,launched\nSputnik 1,1957\nExplorer 1,1958\n');
  return file;
}

async function lockedRun(page: Page, csv: string): Promise<{ outcomes: Outcome[]; tried: Outcome[] }> {
  const outcomes: Outcome[] = [];
  const origin = new URL(page.url()).origin;
  await waitMark(page, LOCKED_MARK);
  outcomes.push(await beforeLock(page));
  outcomes.push(await jsonAnswers(page));

  // The sample, through the first screen's row.
  await page.click('#first [data-action=sample]');
  await waitWorkbench(page, "w.state === 'open' || w.state === 'failed'");
  const sample = await workbench(page);
  outcomes.push({ what: 'the sample opens', ok: sample?.state === 'open' && (sample.rows ?? 0) > 0, detail: `${sample?.state}, ${sample?.rows} rows${sample?.message ? `: ${sample.message}` : ''}` });

  // A dropped Parquet file (the sample's bytes, from disk), then the same
  // File registered by the check: SUMMARIZE, its metadata, a re-read.
  const dropped = await dropAndOpen(page, SAMPLE);
  outcomes.push({ what: 'a dropped Parquet file opens', ok: dropped?.state === 'open' && (dropped.rows ?? 0) > 0, detail: `${dropped?.state}, ${dropped?.rows} rows${dropped?.message ? `: ${dropped.message}` : ''}` });
  const registered = await register(page, 'tycho/check.parquet', { dropped: true });
  // Not `apogee_km`: GCAT writes an escape trajectory's apogee as infinity,
  // and SUMMARIZE's standard deviation refuses it (native DuckDB too).
  const summarize = await query(page, "SUMMARIZE SELECT * EXCLUDE (apogee_km) FROM read_parquet('tycho/check.parquet')");
  outcomes.push({ what: 'SUMMARIZE', ok: !registered && summarize.ok, detail: registered ?? summarize.error ?? 'answered' });
  const metadata = await scalar(page, "SELECT count(*) FROM parquet_metadata('tycho/check.parquet')");
  outcomes.push({ what: 'parquet_metadata', ok: metadata.ok && Number(metadata.value) > 0, detail: metadata.error ?? `${metadata.value} rows of metadata` });
  const again = await register(page, 'tycho/check-r1.parquet', { dropped: true });
  const reread = await scalar(page, "SELECT count(*) FROM read_parquet('tycho/check-r1.parquet')");
  outcomes.push({ what: 'a re-read under a new name', ok: !again && reread.ok && Number(reread.value) > 0, detail: again ?? reread.error ?? `${reread.value} rows` });
  outcomes.push(await counted(page));

  // A dropped CSV: its chunks are registered under the directory, its
  // tables made in the database the lockdown attached.
  const csvShown = await dropAndOpen(page, csv);
  outcomes.push({ what: 'a dropped CSV opens', ok: csvShown?.state === 'open' && csvShown.rows === 2 && csvShown.ingest === 'done', detail: `${csvShown?.state}, ${csvShown?.rows} rows, ingest ${csvShown?.ingest}${csvShown?.message ? `: ${csvShown.message}` : ''}` });

  // A file registered by the check after the lock, inside and outside.
  const after = await register(page, 'tycho/after.csv', { text: 'x\n7\n' });
  const afterRead = await scalar(page, "SELECT sum(x) FROM read_csv('tycho/after.csv')");
  outcomes.push({ what: 'a file registered after the lock', ok: !after && afterRead.value === '7', detail: after ?? afterRead.error ?? `read ${afterRead.value}` });
  const outside = await register(page, 'outside.csv', { text: 'x\n7\n' });
  if (outside) outcomes.push({ what: 'registering outside.csv for the refusals', ok: false, detail: outside });

  for (const { what, sql } of REFUSED) {
    const result = await query(page, sql.replaceAll('ORIGIN', origin));
    outcomes.push({ what: `refused: ${what}`, ok: !result.ok, detail: result.ok ? 'it ran' : result.error!.split('\n')[0]! });
  }
  for (const { what, sql } of ALLOWED) {
    const result = await query(page, sql);
    outcomes.push({ what: `allowed: ${what}`, ok: result.ok, detail: result.error?.split('\n')[0] ?? 'it ran' });
  }
  const directories = await scalar(page, "SELECT current_setting('allowed_directories')");
  outcomes.push({
    what: "the directory and the spill's are all a locked query reaches",
    ok: (directories.value ?? '').replace(/[[\]' ]/g, '').split(',').sort().join() === 'js_buffer://tmp/,tycho/',
    detail: directories.error ?? `${directories.value}`,
  });
  // DuckDB says each to a tenth of a GiB: the crate's copy is held that far.
  const limit = await scalar(page, "SELECT current_setting('memory_limit')");
  outcomes.push({
    what: "DuckDB's limit is the crate's copy of it",
    ok: Math.floor(parseFloat(limit.value ?? '') * 1024) === figure('DUCKDB_LIMIT') && /GiB$/.test(limit.value ?? ''),
    detail: limit.error ?? `${limit.value}, the crate's ${figure('DUCKDB_LIMIT')} MiB`,
  });
  const cap = await scalar(page, "SELECT current_setting('max_temp_directory_size')");
  outcomes.push({ what: "the spill's cap is the crate's", ok: cap.value === asSetting(figure('SPILL_CAP')), detail: cap.error ?? `${cap.value}, the crate's ${figure('SPILL_CAP')} MiB` });
  // Still locked, and still answering, after every refusal.
  const still = await scalar(page, "SELECT current_setting('enable_external_access')");
  outcomes.push({ what: 'still locked after the refusals', ok: still.value === 'false', detail: still.error ?? `enable_external_access = ${still.value}` });

  outcomes.push(...(await writes(page)));

  // Tried for later goals, not judged.
  const tried: Outcome[] = [];
  // The engine's gotcha, kept in sight: without `USE_TMP_FILE false` the
  // `COPY` answers and the storage's file stays empty.
  const moved = await write(page, { name: 'tycho/w7.csv', entry: 'lockdown-w7.csv', sql: "COPY (SELECT 42 AS x) TO 'tycho/w7.csv' (FORMAT csv)" });
  tried.push({ what: 'COPY to a registered file without USE_TMP_FILE false', ok: !moved.copy && (moved.bytes ?? 0) > 0, detail: wrote(moved) });
  outcomes.push(...(await remotes(page)));
  // Allowed, and harmless: no I/O (an in-memory database), and an
  // extension already loaded (a no-op).
  for (const [what, sql] of [
    ['ATTACH an in-memory database', "ATTACH ':memory:' AS scratch"],
    ['LOAD the loaded Parquet extension', 'LOAD parquet'],
    ['LOAD the loaded JSON extension', 'LOAD json'],
    ['ATTACH a database inside the directory', "ATTACH 'tycho/scratch.db' AS inside"],
    // DuckDB-Wasm fetches an extension at LOAD, which the lock refuses:
    // one not loaded, as INSTALL fetches nothing here.
    ['INSTALL an extension not loaded', 'INSTALL excel'],
  ]) {
    const result = await query(page, sql!);
    tried.push({ what: what!, ok: result.ok, detail: result.error?.split('\n')[0] ?? 'it ran' });
  }
  const copy = await query(page, "COPY (SELECT 42 AS x) TO 'tycho/out.csv'");
  const copied = copy.ok ? await scalar(page, "SELECT sum(x) FROM read_csv('tycho/out.csv')") : null;
  tried.push({ what: 'COPY inside the directory, read back', ok: copy.ok && copied?.value === '42', detail: copy.error ?? copied?.error ?? `read back ${copied?.value}` });
  outcomes.push(...(await stoppedWrite(page)));
  return { outcomes, tried };
}

const COUNT = (name: string) => `SELECT count(*) FROM read_parquet('${name}')`;

/** Registers `address` as `name` and counts its rows: null and the count,
 *  or what failed. */
async function readRemote(page: Page, name: string, address: string): Promise<{ failed: string | null; rows: string | null }> {
  const registered = await register(page, name, { url: address });
  if (registered) return { failed: `not registered: ${registered}`, rows: null };
  const read = await scalar(page, COUNT(name));
  return read.ok ? { failed: null, rows: read.value } : { failed: read.error!.split('\n')[0]!, rows: null };
}

/** A remote file under the lockdown: read by its name, never
 *  by its host's. */
async function remotes(page: Page): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  // The sample's own address, which the page fetched whole: Chromium's
  // cached body, cured by the probe's `cache: 'reload'`.
  const sampleUrl = await page.evaluate(() => performance.getEntriesByType('resource').map((entry) => entry.name).find((name) => /gcat[\w-]*\.parquet/.test(name)) ?? null);
  if (sampleUrl) {
    const own = await readRemote(page, 'tycho/own.parquet', sampleUrl);
    outcomes.push({ what: "a remote file registered under the directory (the sample's address, fetched whole first)", ok: !own.failed && Number(own.rows) > 0, detail: own.failed ?? `${own.rows} rows` });
  } else {
    outcomes.push({ what: "a remote file registered under the directory (the sample's address, fetched whole first)", ok: false, detail: "the sample's URL wasn't in Resource Timing" });
  }

  // A second file the hosts can serve: written by the locked engine.
  const second = await page.evaluate(async () => {
    const bridge = (globalThis as CheckGlobal).__tychoBridge!;
    await bridge.query("COPY (SELECT range AS x FROM range(1234)) TO 'tycho/lockdown-second.parquet' (FORMAT parquet)", 900_001);
    const bytes = await bridge.readFile('tycho/lockdown-second.parquet');
    await bridge.dropFile('tycho/lockdown-second.parquet');
    return Array.from(bytes);
  });
  hosted['second.parquet'] = { body: Buffer.from(second), modified: new Date().toUTCString() };

  const first = await readRemote(page, 'tycho/remote.parquet', `${SECOND}/full/gcat.parquet`);
  const sampleRows = first.rows;
  outcomes.push({ what: "a file on another origin read by its name", ok: !first.failed && Number(first.rows) > 0, detail: first.failed ?? `${first.rows} rows` });
  for (const [what, sql] of [
    ['a query naming the host', COUNT(`${SECOND}/full/gcat.parquet`)],
    ['the host named as a table', `SELECT count(*) FROM '${SECOND}/full/gcat.parquet'`],
    ['a glob of the host', `SELECT count(*) FROM glob('${SECOND}/full/*')`],
    ['read_text of the host', `SELECT count(*) FROM read_text('${SECOND}/full/gcat.parquet')`],
  ] as const) {
    const before = served;
    const result = await query(page, sql);
    outcomes.push({ what: `refused: ${what}, nothing asked of it`, ok: !result.ok && served === before, detail: `${result.ok ? 'it ran' : result.error!.split('\n')[0]!}; ${served - before} requests at the host` });
  }

  const redirected = await readRemote(page, 'tycho/redirected.parquet', `${SECOND}/redirect/gcat.parquet`);
  outcomes.push({ what: 'a file whose host redirects, read by its name', ok: !redirected.failed && redirected.rows === sampleRows, detail: redirected.failed ?? `${redirected.rows} rows` });
  const before = served;
  const third = await query(page, COUNT(`${THIRD}/full/gcat.parquet`));
  outcomes.push({ what: "refused: a query naming the redirect's host, nothing asked of it", ok: !third.ok && served === before, detail: `${third.ok ? 'it ran' : third.error!.split('\n')[0]!}; ${served - before} requests at the host` });

  const beside = await readRemote(page, 'tycho/second.parquet', `${SECOND}/full/second.parquet`);
  const still = await scalar(page, COUNT('tycho/remote.parquet'));
  outcomes.push({ what: 'a second address beside the first, each its own rows', ok: beside.rows === '1234' && still.value === sampleRows, detail: `${beside.failed ?? `${beside.rows} rows`}; the first ${still.error?.split('\n')[0] ?? `${still.value} rows`}` });
  // The engine keeps a name's file until it's dropped: a name given again
  // answers the new address's file, with no error.
  const again = await readRemote(page, 'tycho/remote.parquet', `${SECOND}/full/second.parquet`);
  outcomes.push({ what: "the first's name given the second's address answers the second's file", ok: again.rows === '1234', detail: again.failed ?? `${again.rows} rows` });

  const dropped = await page.evaluate(() =>
    (globalThis as CheckGlobal).__tychoBridge!.dropFile('tycho/remote.parquet').then(
      () => null,
      (error: unknown) => (error instanceof Error ? error.message : String(error)),
    ),
  );
  const gone = await scalar(page, COUNT('tycho/remote.parquet'));
  outcomes.push({ what: "dropFile unregisters a URL's name", ok: !dropped && !gone.ok, detail: dropped ?? (gone.ok ? `still read: ${gone.value} rows` : gone.error!.split('\n')[0]!) });
  const back = await readRemote(page, 'tycho/remote.parquet', `${SECOND}/full/gcat.parquet`);
  outcomes.push({ what: 'the name registered once more', ok: back.rows === sampleRows, detail: back.failed ?? `${back.rows} rows` });
  for (const name of ['tycho/own.parquet', 'tycho/remote.parquet', 'tycho/redirected.parquet', 'tycho/second.parquet']) {
    await page.evaluate((name) => (globalThis as CheckGlobal).__tychoBridge!.dropFile(name).catch(() => {}), name);
  }
  return outcomes;
}

async function heldRun(page: Page, csv: string): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitMark(page, 'gpui:first-frame');
  // Dropped while the engine loads: LOAD is still 2 s from failing.
  await page.waitForFunction(() => ((globalThis as CheckGlobal).__lockCalls ?? []).some((call) => call.what === 'LOAD parquet'), null, { timeout: TIMEOUT });
  await dropFile(page, csv);
  await waitWorkbench(page, "w.state === 'opening'");
  const waiting = await workbench(page);
  outcomes.push({ what: 'a file dropped while the engine loads waits', ok: waiting?.state === 'opening' && waiting.engine === 'loading', detail: `${waiting?.state}, engine ${waiting?.engine}` });
  await waitWorkbench(page, "w.engine === 'failed'");
  const failed = await workbench(page);
  const registeredEarly = (await calls(page)).filter((call) => call.kind === 'register');
  outcomes.push({
    what: 'a failed LOAD leaves it unlocked, failed, and the file unregistered',
    ok: failed?.engine === 'failed' && registeredEarly.length === 0 && (await markTime(page, LOCKED_MARK)) === null,
    detail: `engine ${failed?.engine}, ${registeredEarly.length} registered, locked mark ${(await markTime(page, LOCKED_MARK)) === null ? 'unset' : 'set'}`,
  });
  await page.evaluate(() => ((globalThis as CheckGlobal).__lockFailLoad = false));
  // The status bar's Retry.
  await page.click('footer [data-action=retry]');
  await waitMark(page, LOCKED_MARK);
  await waitWorkbench(page, "w.state === 'open' && w.ingest !== 'loading' || w.state === 'failed'");
  const opened = await workbench(page);
  const locked = (await markTime(page, LOCKED_MARK))!;
  const firstRegister = (await calls(page)).find((call) => call.kind === 'register');
  outcomes.push({
    what: 'Retry locks it, then the held file opens',
    ok: opened?.state === 'open' && opened.rows === 2 && !!firstRegister && firstRegister.at > locked,
    detail: `${opened?.state}, ${opened?.rows} rows; first registration ${firstRegister ? `${(firstRegister.at - locked).toFixed(0)} ms after the lock` : 'none'}`,
  });
  outcomes.push(await beforeLock(page));
  return outcomes;
}

async function looseRun(page: Page, csv: string): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitMark(page, 'gpui:first-frame');
  await waitWorkbench(page, "w.engine === 'failed' || w.engine === 'ready'");
  const failed = await workbench(page);
  const said = failed?.status ?? '';
  outcomes.push({
    what: "a lock that answered but didn't hold fails the engine, saying what it read",
    ok: failed?.engine === 'failed' && said.includes("didn't hold") && said.includes('lock_configuration') && (await markTime(page, LOCKED_MARK)) === null,
    detail: `engine ${failed?.engine}, locked mark ${(await markTime(page, LOCKED_MARK)) === null ? 'unset' : 'set'}: ${said}`,
  });
  // Ready on a lock that isn't on: nothing after this is the lock's.
  if (failed?.engine !== 'failed') return outcomes;
  await dropFile(page, csv);
  await waitWorkbench(page, "w.state === 'opening'");
  const registered = (await calls(page)).filter((call) => call.kind === 'register');
  outcomes.push({ what: 'a file dropped then waits, unregistered', ok: registered.length === 0, detail: `${registered.length} registered` });
  await page.evaluate(() => ((globalThis as CheckGlobal).__lockLoose = false));
  const failedAt = (await calls(page)).length;
  await page.click('footer [data-action=retry]');
  await waitMark(page, LOCKED_MARK);
  await waitWorkbench(page, "w.state === 'open' && w.ingest !== 'loading' || w.state === 'failed'");
  const opened = await workbench(page);
  const locked = (await markTime(page, LOCKED_MARK))!;
  const again = (await calls(page)).slice(failedAt).filter((call) => call.at < locked).map((call) => call.what);
  // A new worker: its warm-up, its LOAD, and every step again, which the
  // first worker's half-lock would refuse.
  const steps = BEFORE_LOCK.filter((sql) => sql !== 'SET GLOBAL parquet_metadata_cache = true');
  const missing = steps.filter((sql) => !again.includes(sql));
  outcomes.push({
    what: 'Retry runs every step again on a new worker, locks it, and the held file opens',
    ok: missing.length === 0 && again.some((sql) => sql.startsWith(READ_BACK)) && opened?.state === 'open' && opened.rows === 2,
    detail: `${opened?.state}, ${opened?.rows} rows${missing.length ? `; not sent again: ${missing.join('; ')}` : '; every step sent again'}`,
  });
  outcomes.push(await beforeLock(page));
  return outcomes;
}

/** The JSON extension's file missing from the server, then back: the page
 *  is served through `missingProxy`, a 404 at the extension's address
 *  while `missing.now`. The load fails as a lockdown step on a worker that
 *  stays up, and Retry runs `LOAD json` again on that same worker: a
 *  second `LOAD` of an extension after one that failed. */
async function missingRun(page: Page, csv: string, missing: { now: boolean; asked: number }): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  await waitMark(page, 'gpui:first-frame');
  await waitWorkbench(page, "w.engine === 'failed' || w.engine === 'ready'");
  const failed = await workbench(page);
  const loads = (await calls(page)).filter((call) => call.what === 'LOAD json').length;
  outcomes.push({
    what: 'a JSON extension missing fails the lock, the engine failed and unlocked',
    ok: failed?.engine === 'failed' && missing.asked > 0 && loads === 1 && (await markTime(page, LOCKED_MARK)) === null,
    detail: `engine ${failed?.engine}, asked ${missing.asked} time(s), LOAD json sent ${loads} time(s), locked mark ${(await markTime(page, LOCKED_MARK)) === null ? 'unset' : 'set'}: ${failed?.status ?? ''}`,
  });
  if (failed?.engine !== 'failed') return outcomes;
  await dropFile(page, csv);
  await waitWorkbench(page, "w.state === 'opening'");
  const registered = (await calls(page)).filter((call) => call.kind === 'register');
  outcomes.push({ what: 'a file dropped then waits, unregistered', ok: registered.length === 0, detail: `${registered.length} registered` });
  missing.now = false;
  const failedAt = (await calls(page)).length;
  await page.click('footer [data-action=retry]');
  await waitMark(page, LOCKED_MARK);
  await waitWorkbench(page, "w.state === 'open' && w.ingest !== 'loading' || w.state === 'failed'");
  const opened = await workbench(page);
  const again = (await calls(page)).slice(failedAt).map((call) => call.what);
  // The same worker: Retry's warm-up, then the failed step and those
  // after it, and no Parquet load again (a new worker would need one).
  outcomes.push({
    what: 'Retry, the file back, loads JSON again on the same worker, locks it, and the held file opens',
    ok: again.includes('LOAD json') && !again.includes('LOAD parquet') && opened?.state === 'open' && opened.rows === 2,
    detail: `${opened?.state}, ${opened?.rows} rows; sent again before the lock: ${again.filter(beforeLockCall).join('; ')}`,
  });
  outcomes.push(await jsonAnswers(page));
  outcomes.push(await beforeLock(page));
  return outcomes;
}

/** Every file of the origin's private file system, its path and its bytes.
 *  WebKit keeps an origin's storage across profiles, so another run's files
 *  may be there: a run compares what it found with what it leaves. */
const stored = (page: Page): Promise<string[]> =>
  page.evaluate(async () => {
    type Folder = FileSystemDirectoryHandle & { entries(): AsyncIterable<[string, FileSystemHandle]> };
    const found: string[] = [];
    const walk = async (folder: Folder, path: string): Promise<void> => {
      for await (const [name, handle] of folder.entries()) {
        if (handle.kind === 'directory') await walk(handle as Folder, `${path}${name}/`);
        else found.push(`${path}${name} ${(await (handle as FileSystemFileHandle).getFile()).size}`);
      }
    };
    await walk((await navigator.storage.getDirectory()) as Folder, '');
    return found.sort();
  });

/** DuckDB spilling, under a limit lowered ahead of the lock (`wrapBridge`):
 *  more stored than it allows, every row read back, and nothing more in
 *  the origin's storage. */
async function spilledRun(page: Page): Promise<Outcome[]> {
  await waitMark(page, LOCKED_MARK);
  const before = await stored(page);
  // 8 M random doubles, 64 MiB a table: nothing to compress.
  for (let at = 0; at < 8; at++) {
    const made = await query(page, `CREATE TABLE tycho_view.lockdown_${at} AS SELECT random() + ${at} AS x FROM range(8388608)`);
    if (!made.ok) return [{ what: 'more stored than the lowered limit allows', ok: false, detail: made.error!.split('\n')[0]! }];
  }
  const spilled = await scalar(page, "SELECT sum(temporary_storage_bytes) // 1048576 FROM duckdb_memory()");
  const whole = await scalar(page, `SELECT ${Array.from({ length: 8 }, (_, at) => `(SELECT count(*) FILTER (WHERE x >= ${at} AND x < ${at + 1}) FROM tycho_view.lockdown_${at})`).join(' + ')}`);
  const after = await stored(page);
  return [
    { what: 'DuckDB spills what its lowered limit leaves no room for', ok: Number(spilled.value) > 128, detail: spilled.error ?? `${spilled.value} MiB spilled of 512` },
    { what: 'every spilled row is read back', ok: whole.value === String(8 * 8_388_608), detail: whole.error ?? `${whole.value} rows` },
    { what: "the origin's storage gains nothing", ok: after.join() === before.join(), detail: `${before.length} file(s) before${before.length ? ` (${before.join(', ')})` : ''}, ${after.length} after${after.length ? ` (${after.join(', ')})` : ''}` },
  ];
}

/** The page's origin for the missing run: every request passed on to the
 *  app's server, but the JSON extension's while `missing.now`, a 404, as a
 *  server without the file answers (the engine's rule 7). */
async function missingProxy(port: number): Promise<{ origin: string; missing: { now: boolean; asked: number }; close(): void }> {
  const missing = { now: true, asked: 0 };
  const server = createServer((request, response) => {
    if (/\/duckdb-ext\/.*\/json\.duckdb_extension\.wasm$/.test((request.url ?? '').split('?')[0]!)) {
      missing.asked += 1;
      if (missing.now) {
        response.writeHead(404, { 'Content-Type': 'text/plain', 'Cache-Control': 'no-store', 'Cross-Origin-Resource-Policy': 'same-origin' });
        return void response.end('not found');
      }
    }
    const forward = httpRequest({ host: url.hostname, port: url.port, path: request.url, method: request.method, headers: { ...request.headers, host: url.host } }, (answer) => {
      response.writeHead(answer.statusCode ?? 502, answer.headers);
      answer.pipe(response);
    });
    forward.on('error', (error) => response.writeHead(502).end(String(error)));
    request.pipe(forward);
  });
  await new Promise<void>((resolve) => server.listen(port, 'localhost', resolve));
  return { origin: `http://localhost:${port}`, missing, close: () => server.close() };
}

type Fault = 'none' | 'load' | 'loose' | 'low';

const ENGINES: { name: string; type: BrowserType; launch: LaunchOptions }[] = [
  { name: 'chromium', type: chromium, launch: {} },
  { name: 'firefox', type: firefox, launch: {} },
  { name: 'webkit', type: webkit, launch: {} },
];

/** Each profile's directory (`inBrowser`'s `storage`): said at the end,
 *  never deleted here. */
const profiles: string[] = [];

/** `storage`: on a profile on disk, so the origin has a private file system
 *  in every browser. `remote`: the switch turned on first, in a page of its
 *  own closed after, so the run's page is the remote state's, whose policy
 *  lets it read from this script's own hosts (the strict page's refuses
 *  them: `worker/src/policy.ts`). */
async function inBrowser(type: BrowserType, launch: LaunchOptions, fault: Fault, storage: boolean, remote: boolean, run: (page: Page) => Promise<void>, origin?: string): Promise<string[]> {
  const viewport = { width: 1440, height: 900 };
  let close: () => Promise<void>;
  let page: Page;
  if (storage) {
    const profile = mkdtempSync(join(tmpdir(), 'tycho-lockdown-profile-'));
    profiles.push(profile);
    const context = await type.launchPersistentContext(profile, { ...launch, viewport });
    close = () => context.close();
    page = context.pages()[0] ?? (await context.newPage());
  } else {
    const browser = await type.launch(launch);
    close = () => browser.close();
    page = await (await browser.newContext({ viewport })).newPage();
  }
  const errors: string[] = [];
  try {
    if (remote) {
      const switcher = await page.context().newPage();
      await turnSwitchOn(switcher, url.origin);
      await switcher.close();
    }
    page.on('pageerror', (error) => errors.push(error.message));
    await page.addInitScript(wrapBridge, fault);
    const address = new URL(url.href);
    if (origin) {
      const given = new URL(origin);
      address.host = given.host;
    }
    await page.goto(address.href);
    await run(page);
  } finally {
    await close();
  }
  return errors;
}

const csv = csvFile();
let failures = 0;
const print = (browser: string, part: string, outcome: Outcome) => {
  if (!outcome.ok) failures += 1;
  console.log(`${browser.padEnd(9)}${part.padEnd(8)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
};

for (const { name, type, launch } of ENGINES) {
  try {
    let tried: Outcome[] = [];
    const lockedErrors = await inBrowser(type, launch, 'none', true, true, async (page) => {
      const result = await lockedRun(page, csv);
      result.outcomes.forEach((outcome) => print(name, 'locked', outcome));
      tried = result.tried;
    });
    for (const outcome of tried) console.log(`${name.padEnd(9)}tried   ${outcome.ok ? 'works' : 'no   '}  ${outcome.what}: ${outcome.detail}`);
    const heldErrors = await inBrowser(type, launch, 'load', false, false, async (page) => {
      (await heldRun(page, csv)).forEach((outcome) => print(name, 'held', outcome));
    });
    const looseErrors = await inBrowser(type, launch, 'loose', false, false, async (page) => {
      (await looseRun(page, csv)).forEach((outcome) => print(name, 'loose', outcome));
    });
    const spilledErrors = await inBrowser(type, launch, 'low', true, false, async (page) => {
      (await spilledRun(page)).forEach((outcome) => print(name, 'spilled', outcome));
    });
    const proxy = await missingProxy(PORT + 2);
    let missingErrors: string[] = [];
    try {
      missingErrors = await inBrowser(
        type,
        launch,
        'none',
        false,
        false,
        async (page) => {
          (await missingRun(page, csv, proxy.missing)).forEach((outcome) => print(name, 'missing', outcome));
        },
        proxy.origin,
      );
    } finally {
      proxy.close();
    }
    for (const error of [...lockedErrors, ...heldErrors, ...looseErrors, ...spilledErrors, ...missingErrors]) print(name, 'page', { what: 'no page error', ok: false, detail: error });
  } catch (error) {
    print(name, 'run', { what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n')[0]! : String(error) });
  }
}
if (profiles.length) console.log(`\nProfiles left on disk (${profiles.length}), each a directory this run made; remove them when done:\n${profiles.map((dir) => `  ${dir}`).join('\n')}`);
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
