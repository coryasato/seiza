// DuckDB's Excel extension for the benches that try it (`xlsx-read.ts`,
// `xlsx-load.ts`), which no build of Tycho ships: a proxy of the bench's own
// answers its address under the build's `duckdb-ext/` from
// `perf/results/raw/duckdb-ext/` (fetched from the engine's source on the
// first run, held to the hash below), and an init script sends `LOAD excel`
// ahead of the lockdown's first statement, where a step of Tycho's own would
// run it. The app and its build are untouched.

import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer, request, type Server } from 'node:http';
import { join } from 'node:path';

const PINS = JSON.parse(readFileSync(join(import.meta.dirname, '../../../engines/duckdb/web/duckdb-extensions.json'), 'utf8')) as { source: string; duckdbVersion: string };
/** The extension at the engine's DuckDB version. */
const SHA256: Record<string, string> = { 'v2.0.1': '6a96bc7f47c4a622c7e9bc6aa8f5f17fe79611fde47be4bb30a583a2d38e958b' };
const PATH = `${PINS.duckdbVersion}/wasm_eh/excel.duckdb_extension.wasm`;
export const EXCEL_FILE = join(import.meta.dirname, 'results/raw/duckdb-ext', PATH);

export async function ensureExtension(): Promise<void> {
  const expected = SHA256[PINS.duckdbVersion];
  const sha = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');
  if (existsSync(EXCEL_FILE) && sha(readFileSync(EXCEL_FILE)) === expected) return;
  const response = await fetch(`${PINS.source}/${PATH}`);
  if (!response.ok) throw new Error(`${PINS.source}/${PATH}: ${response.status}`);
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (sha(bytes) !== expected) throw new Error(`${PATH}: SHA-256 ${sha(bytes)}, pinned ${expected || 'nowhere: read it, then add it'}`);
  mkdirSync(join(EXCEL_FILE, '..'), { recursive: true });
  writeFileSync(EXCEL_FILE, bytes);
}

export interface Proxy {
  url: URL;
  /** Every request under the build's extension directory, in order. */
  served: { path: string; status: number; at: number }[];
  /** Whether the extension's address answers the file, a 404, or nothing at all. */
  excel: 'served' | 'missing' | 'held';
  /** Milliseconds every extension's answer waits, for a network's distance. */
  delay: number;
  /** A Trusted Types policy's name added to the page's own policy text. */
  trusts: string | null;
  close(): void;
}
/** The page's origin for a bench: `upstream`, with the Excel extension in place. */
export async function startProxy(upstream: URL, port: number): Promise<Proxy> {
  const proxy: Proxy = { url: new URL(`http://localhost:${port}/`), served: [], excel: 'served', delay: 0, trusts: null, close: () => {} };
  const server: Server = createServer(async (req, res) => {
    const path = (req.url ?? '/').split('?')[0]!;
    const extension = /\/duckdb-ext\/(.+)$/.exec(path)?.[1];
    const note = (status: number) => void (extension && proxy.served.push({ path: extension, status, at: Date.now() }));
    if (extension && proxy.delay) await new Promise((done) => setTimeout(done, proxy.delay)); // wait: fixed, the network's distance, which is what is tried
    if (extension?.endsWith('/excel.duckdb_extension.wasm')) {
      if (proxy.excel === 'held') return note(0);
      if (proxy.excel === 'missing') {
        note(404);
        res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
        return;
      }
      const bytes = readFileSync(EXCEL_FILE);
      note(200);
      // Cached as the build's own extensions are, so a fetch ahead can answer the worker's.
      res.writeHead(200, { 'content-type': 'application/wasm', 'content-length': bytes.length, 'cross-origin-resource-policy': 'same-origin', 'cache-control': 'public, max-age=3600' });
      res.end(req.method === 'HEAD' ? undefined : bytes);
      return;
    }
    const forward = request({ host: upstream.hostname, port: upstream.port, path: req.url, method: req.method, headers: { ...req.headers, host: upstream.host } }, (answer) => {
      note(answer.statusCode ?? 0);
      const headers = { ...answer.headers };
      // Cached as production caches them; the preview server says nothing.
      if (extension) headers['cache-control'] = 'public, max-age=3600';
      const policy = headers['content-security-policy'];
      if (proxy.trusts && typeof policy === 'string') headers['content-security-policy'] = policy.replace('trusted-types ', `trusted-types ${proxy.trusts} `);
      res.writeHead(answer.statusCode ?? 502, headers);
      answer.pipe(res);
    });
    forward.on('error', (error) => res.writeHead(502).end(String(error)));
    req.pipe(forward);
  });
  await new Promise<void>((done, failed) => server.once('error', failed).listen(port, 'localhost', done));
  proxy.close = () => {
    server.close();
    server.closeAllConnections();
  };
  return proxy;
}

type Bridge = { query(sql: string, id: number, options?: unknown): Promise<Uint8Array> };
export interface ExcelLoad {
  sent: number;
  ms: number | null;
  error: string | null;
}
/** An init script: `LOAD excel` sent ahead of the lockdown's first `ATTACH`,
 *  each start's load logged on `__excelLoad`. One that fails is passed over,
 *  so the start goes on without it, which a step of the lockdown's can't. */
export function loadBeforeLock(): void {
  const g = globalThis as unknown as { __excelLoad: ExcelLoad[] };
  g.__excelLoad = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        if (!/^ATTACH IF NOT EXISTS ':memory:' AS tycho_csv/.test(args[0])) return query.apply(given, args);
        const entry: ExcelLoad = { sent: performance.now(), ms: null, error: null };
        g.__excelLoad.push(entry);
        return query
          .call(given, 'LOAD excel', 899_500 + g.__excelLoad.length)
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
