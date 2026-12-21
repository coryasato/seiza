// The JSON extension for the benches written before Tycho shipped it
// (`jsonl-read.ts`, `nested-text.ts`, `jsonl-limits.ts`), kept so they read
// the same on a build from before it: a bench serves the page through a
// proxy of its own, which answers the extension's address under the build's
// `duckdb-ext/` from `perf/results/raw/duckdb-ext/` (fetched from
// extensions.duckdb.org on the first run, checked against Tycho's pin,
// `web/duckdb-extensions.json`), and an init script wraps `?bench`'s bridge
// to send `LOAD json` ahead of the lockdown's first statement, where Tycho's
// own lockdown step now runs it too (a second `LOAD` of a loaded extension
// answers at once). The app and its build are untouched.

import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer, request as httpRequest, type Server } from 'node:http';
import { join } from 'node:path';

const RAW = join(import.meta.dirname, 'results/raw');
/** The JSON extension at the engine's DuckDB version: the bench's own pin
 *  (the engine pins Parquet alone, `engines/duckdb/web/duckdb-extensions.json`). */
export const PINS = JSON.parse(readFileSync(join(import.meta.dirname, '../../../engines/duckdb/web/duckdb-extensions.json'), 'utf8')) as { source: string; duckdbVersion: string };
/** Tycho's own pin of it (`web/duckdb-extensions.json`), which the build
 *  now fetches and loads too: the benches keep their proxy so a page whose
 *  build predates it still gets the extension. */
const TYCHO_PINS = JSON.parse(readFileSync(join(import.meta.dirname, '../web/duckdb-extensions.json'), 'utf8')) as { duckdbVersion: string; extensions: { json: Record<string, string> } };
export const JSON_EXTENSION: Record<string, Record<string, string>> = { [TYCHO_PINS.duckdbVersion]: TYCHO_PINS.extensions.json };
export const EXT_DIR = join(RAW, 'duckdb-ext');
export async function ensureExtension(): Promise<void> {
  const pinned = JSON_EXTENSION[PINS.duckdbVersion];
  if (!pinned) throw new Error(`no SHA-256 here for the JSON extension at DuckDB ${PINS.duckdbVersion}: fetch it, read it, and add its pin`);
  for (const [platform, expected] of Object.entries(pinned)) {
    const path = `${PINS.duckdbVersion}/${platform}/json.duckdb_extension.wasm`;
    const file = join(EXT_DIR, path);
    const sha = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');
    if (existsSync(file) && sha(readFileSync(file)) === expected) continue;
    const response = await fetch(`${PINS.source}/${path}`);
    if (!response.ok) throw new Error(`${PINS.source}/${path}: ${response.status}`);
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (sha(bytes) !== expected) throw new Error(`${path}: SHA-256 ${sha(bytes)}, pinned ${expected}`);
    mkdirSync(join(file, '..'), { recursive: true });
    writeFileSync(file, bytes);
    console.log(`fetched ${path} (${(bytes.length / 1024).toFixed(0)} KiB)`);
  }
}

export interface Served {
  path: string;
  status: number;
  bytes: number;
  method: string;
  range: string | null;
}
export interface Proxy {
  url: URL;
  /** Every request under the build's extension directory, in order. */
  extensions: Served[];
  /** Whether the JSON extension's address answers the file or a 404. */
  json: 'served' | 'missing';
  close(): void;
}
/** The page's origin for this script: `upstream`, with the JSON extension
 *  answered from `EXT_DIR` at its address under the build's `duckdb-ext/`. */
export async function startProxy(upstream: URL, port: number): Promise<Proxy> {
  const proxy: Proxy = { url: new URL(`http://localhost:${port}/`), extensions: [], json: 'served', close: () => {} };
  const server: Server = createServer((req, res) => {
    const path = (req.url ?? '/').split('?')[0]!;
    const extension = path.match(/\/duckdb-ext\/(.+)$/)?.[1];
    const note = (status: number, bytes: number) => {
      if (extension) proxy.extensions.push({ path: extension, status, bytes, method: req.method ?? '', range: req.headers.range ?? null });
    };
    if (extension && /\/json\.duckdb_extension\.wasm$/.test(extension)) {
      const file = join(EXT_DIR, extension);
      if (proxy.json === 'missing' || !existsSync(file)) {
        note(404, 0);
        res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
        return;
      }
      const bytes = readFileSync(file);
      note(200, bytes.length);
      res.writeHead(200, { 'content-type': 'application/wasm', 'content-length': bytes.length, 'cross-origin-resource-policy': 'same-origin', 'cache-control': 'no-store' });
      res.end(req.method === 'HEAD' ? undefined : bytes);
      return;
    }
    const forward = httpRequest({ host: upstream.hostname, port: upstream.port, path: req.url, method: req.method, headers: { ...req.headers, host: upstream.host } }, (answer) => {
      note(answer.statusCode ?? 0, Number(answer.headers['content-length'] ?? 0));
      res.writeHead(answer.statusCode ?? 502, answer.headers);
      answer.pipe(res);
    });
    forward.on('error', (error) => res.writeHead(502).end(String(error)));
    req.pipe(forward);
  });
  await new Promise<void>((done, failed) => server.once('error', failed).listen(port, 'localhost', done));
  proxy.close = () => server.close();
  return proxy;
}

export type Bridge = {
  query(sql: string, id: number): Promise<Uint8Array>;
  registerFile(name: string, source: File): Promise<unknown>;
};
export type CheckGlobal = {
  __tychoBridge?: Bridge;
  __tychoStopEngine?: () => void;
  __jsonLoad?: { sent: number; ms: number | null; error: string | null }[];
  __loadJson?: boolean;
  __files?: Record<string, File>;
};
/** `LOAD json` sent ahead of the lockdown's first statement (the CSV
 *  tables' `ATTACH`), where a host's `Lockdown::before` step would run: an
 *  init script, in place before the app. Each start's load is logged. */
export function loadBeforeLock(): void {
  const g = globalThis as unknown as CheckGlobal & { __jsonLoad: NonNullable<CheckGlobal['__jsonLoad']> };
  g.__jsonLoad = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        if (g.__loadJson === false || !/^ATTACH IF NOT EXISTS ':memory:' AS tycho_csv/.test(args[0])) return query.apply(given, args);
        const entry: (typeof g.__jsonLoad)[number] = { sent: performance.now(), ms: null, error: null };
        g.__jsonLoad.push(entry);
        return query
          .call(given, 'LOAD json', 899_000 + g.__jsonLoad.length)
          .then(
            () => void (entry.ms = performance.now() - entry.sent),
            (error: unknown) => void (entry.error = error instanceof Error ? error.message : String(error)),
          )
          .then(() => query.apply(given, args));
      };
      bridge = given;
    },
  });
}

