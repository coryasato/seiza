// A large workbook read and written, two ways, tried below the app on the
// release build (the notes, `docs/research/tycho-excel.md` at the repo
// root). By hand; judges only that the rows are the ones they should be.
//
// - `read`: a workbook of `data/drop/` (`just tycho xlsx-full-files`) into
//   DuckDB's tables. By the Rust reader in a worker of its own, each piece
//   of CSV a table as it lands (`--piece` MiB): to its first rows, to its
//   last, and with `--second` the pass that finds formulas with no saved
//   result, made after the rows and only where a cell came out empty. By
//   the extension, one `CREATE TABLE … FROM read_xlsx`. The tables' digest
//   is held to native DuckDB's over the CSV the workbook was made from (the
//   extension's, by its count of rows alone).
// - `write`: `--rows` of a Parquet file as a workbook in the browser's
//   storage (or, `--routes memory`, out of DuckDB's own files). By the
//   extension's `COPY`; by the Rust writer, a `COPY` to a CSV and that read
//   in pieces by a worker, the workbook's bytes written as they are made.
//   The sheet's XML is held to native's by its checksum in the zip.
// - `stop`: the Rust reader's worker ended partway, and the rows kept.
//
// Each with the tab's whole memory at its most (`footprint`, macOS, the
// browser's largest page process, in all three), DuckDB's heap, the
// module's, and the page's longest pause.
//
// The page's policy has one name added to `trusted-types` by the script's
// proxy, for the worker. Every browser is on a profile on disk (WebKit's
// storage needs one), listed at the end. Run one at a time: another beside
// it moves the times.
//
// Usage: node apps/tycho/perf/xlsx-full.ts [url] [--only read,write,stop]
//   [--browsers chromium,firefox,webkit] [--ways rust,extension]
//   [--files 10,50,strings] [--rows gcat,x3-10,x3-50] [--routes storage,memory]
//   [--second] [--piece MiB] [--pkg <folder of the no-modules build>] [--port n] [--out file]

import { execFile, execFileSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { chromium, firefox, webkit, type BrowserType, type Page, type Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { heldIn, watchWorker } from './limits-side.ts';
import { ensureExtension, loadBeforeLock, startProxy } from './xlsx-extension.ts';
import { csvSql, extensionSql, kinds, type Column } from './xlsx-ways.ts';
import { DuckDBInstance } from '../data/node_modules/@duckdb/node-api/lib/index.js';

const upstream = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string, all: string) => (flag(name) ?? all).split(',');
const DATA = join(import.meta.dirname, '../data');
const RAW = join(import.meta.dirname, 'results/raw');
const PKG = flag('pkg') ?? join(import.meta.dirname, 'xlsx-rust/pkg-plain');
const BIN = join(import.meta.dirname, 'xlsx-rust/target/release/xlsx');
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
const passes = list('only', 'read,write');
const ways = list('ways', 'rust,extension');
const piece = Number(flag('piece') ?? 8);
const LONG = 600_000;
/** A full sheet's rows under its header (`data/xlsx_full.ts`). */
const ROWS = '1048575';
const out = flag('out') ?? join(RAW, `xlsx-full-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(RAW, { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);
const profiles: string[] = [];

// ───────────────────────── what a run takes ─────────────────────────

const run = promisify(execFile);
/** The largest of `browser`'s processes now, in MiB, by its folder in Playwright's. */
async function largest(browser: string): Promise<number> {
  const { stdout } = await run('ps', ['-axo', 'pid=,command=']);
  const folder = new RegExp(`ms-playwright/${browser}`);
  const pids = stdout.split('\n').filter((line) => folder.test(line)).map((line) => line.trim().split(/\s+/)[0]!);
  const sizes = await Promise.all(pids.map((pid) => run('footprint', ['-p', pid, '-f', 'bytes']).then(({ stdout }) => Number(/Footprint: (\d+) B/.exec(stdout)?.[1] ?? 0) / 2 ** 20, () => 0)));
  return Math.max(0, ...sizes);
}
/** `largest` asked until `stop`, which gives its most. */
function watch(browser: string): () => Promise<number> {
  let [on, most] = [true, 0];
  const loop = (async () => {
    while (on) {
      most = Math.max(most, await largest(browser));
      await new Promise((done) => setTimeout(done, 200)); // wait: poll
    }
  })();
  return async () => {
    on = false;
    await loop;
    return Math.max(most, await largest(browser));
  };
}

// ───────────────────────── the page ─────────────────────────

type Bridge = {
  query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
  registerFile(name: string, source: File | { storage: string }): Promise<unknown>;
  dropFile(name: string): Promise<unknown>;
  readFile(name: string): Promise<Uint8Array>;
};
type G = { __tychoBridge: Bridge; __gap: { most: number; timer: number }; __module: (message: unknown, heard?: (data: never) => void) => Promise<never>; __moduleWorker?: globalThis.Worker };

/** The module's side: one message, one job, its answer last. */
const JOBS = `
let wasm;
onmessage = async ({ data }) => {
  try {
    wasm ??= await wasm_bindgen({ module_or_path: data.wasm });
    const held = () => wasm.memory.buffer.byteLength;
    if (data.read) {
      const from = performance.now();
      const reader = new wasm_bindgen.SheetReader(new Uint8Array(await data.read.arrayBuffer()));
      const open = performance.now() - from;
      const bare = reader.csv(0, 0, data.width, data.piece, (piece, kinds) => postMessage({ piece, kinds }, [piece.buffer]));
      const read = performance.now() - from;
      const missing = data.second ? reader.missing(0) : null;
      postMessage({ done: { open, read, bare, missing, second: performance.now() - from - read, held: held() } });
    } else {
      const from = performance.now();
      const writer = new wasm_bindgen.SheetWriter('Sheet1', data.names, data.kinds, false);
      let rows = data.csv, to, at = 0;
      const pieces = [];
      if (data.path) {
        const root = await navigator.storage.getDirectory();
        rows = await (await root.getFileHandle(data.path)).getFile();
        to = await (await root.getFileHandle(data.to)).createSyncAccessHandle();
      }
      const take = (bytes) => { if (!bytes.length) return; if (to) to.write(bytes, { at }); else pieces.push(bytes); at += bytes.length; };
      for (let from = 0; from < rows.size; from += 4 << 20) take(writer.push(new Uint8Array(await rows.slice(from, from + (4 << 20)).arrayBuffer())));
      take(writer.finish());
      if (to) { to.flush(); to.close(); }
      postMessage({ done: { ms: performance.now() - from, rows: writer.rows(), size: at, held: held(), tail: pieces.length ? await new Blob(pieces).slice(-65536).arrayBuffer() : null } });
    }
  } catch (error) { postMessage({ failed: String(error && error.message || error) }); }
};`;

/** In place once the engine is locked: the module's worker, and a watch of the page's pauses. */
async function prepare(page: Page): Promise<void> {
  await page.evaluate((source) => {
    const g = globalThis as unknown as G;
    const types = (globalThis as unknown as { trustedTypes?: { createPolicy(name: string, rules: object): { createScriptURL(url: string): string } } }).trustedTypes;
    const url = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
    const trusted = types ? types.createPolicy('tycho-xlsx', { createScriptURL: (url: string) => url }).createScriptURL(url) : url;
    const worker = (g.__moduleWorker = new globalThis.Worker(trusted));
    g.__module = (message, heard) =>
      new Promise((done, failed) => {
        worker.onerror = (event) => failed(new Error(event.message || 'the worker did not start'));
        worker.onmessage = ({ data }) => {
          const said = data as { done?: never; failed?: string };
          if (said.failed) failed(new Error(said.failed));
          else if (said.done) done(said.done);
          else heard?.(data as never);
        };
        worker.postMessage({ wasm: new URL('/xlsx.wasm', location.href).href, ...(message as object) });
      });
    let last = performance.now();
    g.__gap = { most: 0, timer: 0 };
    g.__gap.timer = setInterval(() => {
      const now = performance.now();
      g.__gap.most = Math.max(g.__gap.most, now - last);
      last = now;
    }, 4) as unknown as number;
    const input = Object.assign(document.createElement('input'), { type: 'file', id: 'xlsx-file', hidden: true });
    document.body.append(input);
  }, `${readFileSync(join(PKG, 'xlsx_rust.js'), 'utf8')}\n${JOBS}`);
}
const gap = (page: Page) => page.evaluate(() => {
  const { __gap: at } = globalThis as unknown as G;
  const most = at.most;
  at.most = 0;
  return most;
});
/** The one value `sql` selects, read out of an error raised with it. */
const read = async (page: Page, sql: string): Promise<string> => {
  const said = await page.evaluate((sql) => (globalThis as unknown as G).__tychoBridge.query(sql, 983_000).then(() => 'it answered', String), `SELECT error('full-read:' || (${sql})::VARCHAR || ':full-end')`);
  const value = /full-read:([\s\S]*?):full-end/.exec(said)?.[1];
  if (value === undefined) throw new Error(said.slice(0, 300));
  return value;
};

const s = (ms: number) => `${(ms / 1000).toFixed(1)} s`;
const native = await (await DuckDBInstance.create(':memory:')).connect();
const one = async (sql: string) => String((await native.runAndReadAll(sql)).getRows()[0]![0]);

/** A piece's column by the kinds it held. */
const typeOf = (kind: string) => (({ n: 'DOUBLE', d: 'DATE', s: 'TIMESTAMP', ds: 'TIMESTAMP', sd: 'TIMESTAMP', h: 'TIME', b: 'BOOLEAN' }) as Record<string, string>)[kind] ?? 'VARCHAR';
const digest = (from: string) => `SELECT count(*) || ' ' || coalesce(sum(hash(t)), 0) FROM ${from} t`;

async function readFull(page: Page, duckdb: Worker, browser: string, way: string, name: string, stopAt: number | null): Promise<void> {
  const file = join(DATA, `drop/full-${name}.xlsx`);
  const [kindLetters, ...names] = readFileSync(file.replace('.xlsx', '.columns'), 'utf8').split('\n');
  await page.setInputFiles('#xlsx-file', file);
  await gap(page);
  const before = await largest(browser);
  const most = watch(browser);
  const from = Date.now();
  let line: Record<string, unknown>;
  if (way === 'rust') {
    line = await page.evaluate(
      async ({ width, piece, stopAt, second }) => {
        const g = globalThis as unknown as G;
        const file = (document.getElementById('xlsx-file') as HTMLInputElement).files![0]!;
        const typeOf = (kind: string) => (({ n: 'DOUBLE', d: 'DATE', s: 'TIMESTAMP', ds: 'TIMESTAMP', sd: 'TIMESTAMP', h: 'TIME', b: 'BOOLEAN' }) as Record<string, string>)[kind] ?? 'VARCHAR';
        const from = performance.now();
        let [tables, first, last, waiting, queued, bytes] = [0, 0, 0, 0, 0, 0];
        let chain: Promise<unknown> = Promise.resolve();
        const stopped = new Promise<null>((done) => {
          (g as unknown as { __stopped: () => void }).__stopped = () => done(null);
        });
        const job = g.__module({ read: file, width, piece, second }, ({ piece, kinds }: { piece: Uint8Array; kinds: string }) => {
          const at = tables++;
          waiting += piece.length;
          bytes += piece.length;
          queued = Math.max(queued, waiting);
          chain = chain.then(async () => {
            const columns = kinds.split(',').map((kind, x) => `'c${x}': '${typeOf(kind)}'`).join(', ');
            await g.__tychoBridge.registerFile(`tycho/full-${at}.csv`, new File([piece as BlobPart], 'piece.csv'));
            await g.__tychoBridge.query(`CREATE TABLE tycho_csv.full_${at} AS FROM read_csv('tycho/full-${at}.csv', header = ${at === 0}, auto_detect = false, delim = ',', quote = '"', escape = '"', new_line = '\\n', max_line_size = 33554432, columns = {${columns}})`, 984_000 + at, { background: true });
            await g.__tychoBridge.dropFile(`tycho/full-${at}.csv`);
            waiting -= piece.length;
            last = performance.now() - from;
            first ||= last;
          });
          if (stopAt !== null && tables === stopAt) {
            g.__moduleWorker!.terminate();
            (g as unknown as { __stopped: () => void }).__stopped();
          }
        });
        const answer = (await Promise.race([job, stopped])) as Record<string, number> | null;
        await chain;
        return { ...answer, tables, first, last, queued, bytes };
      },
      { width: names.length, piece: piece << 20, stopAt, second: process.argv.includes('--second') },
    );
  } else {
    await page.evaluate(() => (globalThis as unknown as G).__tychoBridge.registerFile('tycho/full.xlsx', (document.getElementById('xlsx-file') as HTMLInputElement).files![0]!).then(() => {}));
    const error = await page.evaluate(() => (globalThis as unknown as G).__tychoBridge.query("CREATE TABLE tycho_csv.full_0 AS FROM read_xlsx('tycho/full.xlsx', stop_at_empty = false)", 984_000, { background: true }).then(() => null, String));
    line = { last: Date.now() - from, tables: 1, error: error?.split('\n')[0]?.slice(0, 200) };
  }
  const memory = await most();
  const longest = await gap(page);
  const worker = await heldIn(duckdb).catch(() => null);
  let rows = '';
  if (line.error) process.exitCode = 1;
  else {
    const tables = Array.from({ length: line.tables as number }, (_, at) => `SELECT * FROM tycho_csv.full_${at}`).join(' UNION ALL ');
    const got = await read(page, way === 'rust' && stopAt === null ? digest(`(${tables})`) : `SELECT count(*) FROM (${tables})`);
    if (way === 'rust' && stopAt === null) {
      const columns = [...kindLetters!].map((letter, x) => `'c${x}': '${typeOf(letter === 'f' ? 'n' : letter)}'`).join(', ');
      const want = await one(digest(`(FROM read_csv('${file.replace('.xlsx', '.csv')}', header = false, auto_detect = false, delim = ',', quote = '"', escape = '"', new_line = '\\n', columns = {${columns}}))`));
      rows = got === want ? `${got.split(' ')[0]} rows, every one the source's` : `ROWS DIFFER: ${got} for ${want}`;
      if (got !== want) process.exitCode = 1;
    } else if (stopAt !== null) rows = `${got} rows kept`;
    else {
      rows = got === ROWS ? `${got} rows, by their count alone` : `ROWS MISSING: ${got} of ${ROWS}`;
      if (got !== ROWS) process.exitCode = 1;
    }
  }
  const ms = (key: string) => s(line[key] as number);
  const mib = (value: unknown) => `${((value as number) / 2 ** 20).toFixed(0)} MiB`;
  console.log(
    `${browser}, full-${name}, ${way}${stopAt === null ? '' : `, stopped at piece ${stopAt}`}: ${line.error ? `ERROR ${String(line.error)} after ${ms('last')}` : `${line.first ? `first rows ${ms('first')}, ` : ''}last ${ms('last')}`}${line.read ? `, the sheet read by ${ms('read')} (opened ${ms('open')})${process.argv.includes('--second') ? `, its second pass ${ms('second')} more` : ''}` : ''}; ${rows}; the tab ${before.toFixed(0)} MiB before, ${memory.toFixed(0)} at most, DuckDB's heap ${worker ? mib(worker.heap) : '?'}${line.held ? `, the module ${mib(line.held)}, waiting ${mib(line.queued)}` : ''}; longest pause ${longest.toFixed(0)} ms`,
  );
  record({ pass: 'read', browser, way, file: name, piece, stopAt, ...line, before, memory, longest, heap: worker?.heap, rows });
}

const TEN = ['spkid', 'full_name', 'class', 'neo', 'H', 'diameter', 'a', 'first_obs', 'last_obs', 'n_obs_used'];
const SOURCES: Record<string, { file: string; select: string }> = {
  gcat: { file: join(DATA, 'gcat.parquet'), select: '*' },
  'x3-10': { file: join(DATA, 'drop/asteroids-x3.parquet'), select: TEN.join(', ') },
  'x3-50': { file: join(DATA, 'drop/asteroids-x3.parquet'), select: Array.from({ length: 5 }, (_, n) => TEN.map((name) => `${name} AS ${name}_${n}`)).flat().join(', ') },
};
/** The sheet's checksum and size, from the zip's directory in its last bytes. */
function sheetOf(tail: Buffer): string {
  for (let at = tail.length - 46; at >= 0; at--) {
    if (tail.readUInt32LE(at) === 0x02014b50 && tail.toString('utf8', at + 46, at + 46 + tail.readUInt16LE(at + 28)) === 'xl/worksheets/sheet1.xml') return tail.readUInt32LE(at + 16).toString(16);
  }
  return 'no sheet';
}
/** What native makes of the same rows by the same way: the sheet's checksum. */
const wanted = new Map<string, Promise<{ sheet: string; columns: Column[] }>>();
function want(name: string, way: string): Promise<{ sheet: string; columns: Column[] }> {
  const key = `${name} ${way}`;
  const known = wanted.get(key);
  if (known) return known;
  const made = (async () => {
    const dir = mkdtempSync(join(tmpdir(), 'xlsx-full-'));
    const { file, select } = SOURCES[name]!;
    const rows = `(SELECT ${select} FROM read_parquet('${file}'))`;
    const columns = (await native.runAndReadAll(`DESCRIBE SELECT * FROM ${rows}`)).getRows().map((row) => [String(row[0]), String(row[1])] as Column);
    const to = join(dir, 'want.xlsx');
    if (way === 'rust') {
      await native.run(csvSql(rows, columns, join(dir, 'want.csv')));
      writeFileSync(join(dir, 'want.columns'), [kinds(columns), ...columns.map(([column]) => column)].join('\n'));
      const said = execFileSync(BIN, ['write', join(dir, 'want.csv'), join(dir, 'want.columns'), to], { encoding: 'utf8' });
      if (said.includes('"error"')) throw new Error(said);
    } else {
      await native.run('INSTALL excel; LOAD excel');
      await native.run(extensionSql(rows, to));
    }
    return { sheet: sheetOf(readFileSync(to).subarray(-65536)), columns };
  })();
  wanted.set(key, made);
  return made;
}

async function writeFull(page: Page, duckdb: Worker, browser: string, way: string, name: string, route: string): Promise<void> {
  const { file, select } = SOURCES[name]!;
  const { sheet, columns } = await want(name, way);
  await page.setInputFiles('#xlsx-file', file);
  await page.evaluate(() => (globalThis as unknown as G).__tychoBridge.registerFile('tycho/rows.parquet', (document.getElementById('xlsx-file') as HTMLInputElement).files![0]!).then(() => {}));
  const rows = `(SELECT ${select} FROM read_parquet('tycho/rows.parquet'))`;
  const sql = way === 'rust' ? csvSql(rows, columns, 'tycho/full.csv') : extensionSql(rows, 'tycho/full.xlsx');
  await gap(page);
  const before = await largest(browser);
  const most = watch(browser);
  const line = await page.evaluate(
    async ({ way, sql, route, names, kinds }) => {
      const g = globalThis as unknown as G;
      const bridge = g.__tychoBridge;
      const stored = route === 'storage';
      const from = performance.now();
      const first = way === 'rust' ? 'full.csv' : 'full.xlsx';
      const root = stored ? await navigator.storage.getDirectory() : null;
      try {
        if (root) {
          for (const name of ['full.csv', 'full.xlsx']) await root.getFileHandle(name, { create: true });
          await bridge.registerFile(`tycho/${first}`, { storage: first });
        }
        await bridge.query(sql, 985_000, { background: true });
        const held = stored ? null : new File([(await bridge.readFile(`tycho/${first}`)) as BlobPart], first);
        await bridge.dropFile(`tycho/${first}`);
        const copied = performance.now() - from;
        const between = stored ? (await (await root!.getFileHandle(first)).getFile()).size : held!.size;
        const job = way === 'rust' ? ((await g.__module(stored ? { path: 'full.csv', to: 'full.xlsx', names, kinds } : { csv: held, names, kinds })) as { ms: number; rows: number; size: number; held: number; tail: ArrayBuffer | null }) : null;
        const ms = performance.now() - from;
        const made = stored ? await (await root!.getFileHandle('full.xlsx')).getFile() : way === 'rust' ? new Blob([job!.tail!]) : held!;
        const bytes = async (blob: Blob) => btoa(Array.from(new Uint8Array(await blob.arrayBuffer()), (c) => String.fromCharCode(c)).join(''));
        // The Rust writer's bytes in memory are kept for their tail alone.
        const [head, tail] = [!stored && way === 'rust' ? btoa('PK') : await bytes(made.slice(0, 4)), await bytes(made.slice(-65536))];
        return { ms, copied, between, size: job?.size ?? made.size, module: job?.ms, held: job?.held, head, tail };
      } catch (error) {
        return { ms: performance.now() - from, error: String(error).split('\n')[0]!.slice(0, 200) };
      } finally {
        for (const name of ['full.csv', 'full.xlsx']) await root?.removeEntry(name).catch(() => {});
      }
    },
    { way, sql, route, names: columns.map(([column]) => column), kinds: kinds(columns) },
  );
  const memory = await most();
  const longest = await gap(page);
  const heap = await heldIn(duckdb).then(({ heap }) => heap, () => null);
  const mib = (value: number | null | undefined) => (value ? `${(value / 2 ** 20).toFixed(value < 10 << 20 ? 1 : 0)} MiB` : '?');
  let said: string;
  if ('error' in line && line.error) {
    said = `ERROR ${line.error} after ${s(line.ms)}`;
    process.exitCode = 1;
  } else {
    const made = line as Required<Exclude<typeof line, { error: string }>>;
    const got = sheetOf(Buffer.from(made.tail, 'base64'));
    const head = Buffer.from(made.head, 'base64').toString('latin1');
    said = `${s(made.ms)}${way === 'rust' ? ` (the CSV ${s(made.copied)}, ${mib(made.between)}; the workbook ${s(made.module ?? 0)})` : ''}, ${mib(made.size)}; its sheet ${got === sheet ? "native's" : `DIFFERS: ${got} for ${sheet}`}${head.startsWith('PK') ? '' : `; ITS FIRST BYTES ${JSON.stringify(head)}`}`;
    if (got !== sheet) process.exitCode = 1;
  }
  console.log(`${browser}, ${name} written by ${way}, ${route}: ${said}; the tab ${before.toFixed(0)} MiB before, ${memory.toFixed(0)} at most, DuckDB's heap ${mib(heap)}${'held' in line && line.held ? `, the module ${mib(line.held)}` : ''}; longest pause ${longest.toFixed(0)} ms`);
  record({ pass: 'write', browser, way, source: name, route, ...line, head: undefined, tail: undefined, before, memory, longest, heap });
}

// ───────────────────────── the runs ─────────────────────────

await ensureExtension();
const proxy = await startProxy(upstream, Number(flag('port') ?? 4397));
proxy.trusts = 'tycho-xlsx';
/** A fresh page on a fresh profile, for one case. */
async function each(browser: string, job: (page: Page, duckdb: Worker) => Promise<void>): Promise<void> {
  const profile = mkdtempSync(join(tmpdir(), 'xlsx-full-profile-'));
  profiles.push(profile);
  const context = await TYPES[browser]!.launchPersistentContext(profile, { viewport: { width: 1440, height: 900 } });
  try {
    const page = context.pages()[0] ?? (await context.newPage());
    page.setDefaultTimeout(LONG);
    await page.addInitScript(loadBeforeLock);
    await page.route('**/xlsx.wasm', (route) => route.fulfill({ body: readFileSync(join(PKG, 'xlsx_rust_bg.wasm')), contentType: 'application/wasm', headers: { 'cross-origin-resource-policy': 'same-origin' } }));
    await page.goto(new URL('?bench', proxy.url).href);
    await waitMark(page, 'tycho:engine-locked', 0, 90_000);
    await prepare(page);
    const duckdb = await watchWorker(page);
    await read(page, "(SELECT count(*) FROM glob('tycho/none'))");
    await job(page, duckdb);
  } finally {
    await context.close();
  }
}
try {
  for (const browser of list('browsers', 'chromium,firefox,webkit')) {
    if (passes.includes('read') || passes.includes('stop')) for (const name of list('files', '10')) {
      if (!existsSync(join(DATA, `drop/full-${name}.xlsx`))) throw new Error(`data/drop/full-${name}.xlsx isn't there: just tycho xlsx-full-files`);
      if (passes.includes('read')) for (const way of ways) await each(browser, (page, duckdb) => readFull(page, duckdb, browser, way, name, null));
      if (passes.includes('stop')) await each(browser, (page, duckdb) => readFull(page, duckdb, browser, 'rust', name, 3));
    }
    if (passes.includes('write')) for (const name of list('rows', 'gcat')) for (const way of ways) for (const route of list('routes', 'storage')) await each(browser, (page, duckdb) => writeFull(page, duckdb, browser, way, name, route));
  }
} finally {
  proxy.close();
}
console.log(`profiles left in ${tmpdir()}: ${profiles.length}`);
