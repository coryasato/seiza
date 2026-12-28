// What the pinned DuckDB-Wasm needs of a host that isn't Tycho's, tried
// below the app: a Parquet file on another origin registered and read
// through `?bench`'s bridge, under the lockdown and cross-origin isolation,
// each way a host can answer a switch. The measurement "Open from a URL" is
// decided from (`docs/DECISIONS.md`, "Scope"). By hand, on the release
// build, in Chromium, Firefox, and WebKit. It judges nothing: it prints each
// answer and what the host was asked, and the verdict is read from them.
//
// The host is this script's own: a second local server on another port (so
// another origin) and a third (a redirect's target), serving
// `/<case>/<file>`, where the case names how it answers (`CASES`) and the
// file is `gcat.parquet` or `x3.parquet` (`data/drop/asteroids-x3.parquet`,
// many row groups; left out when it isn't built). Every request is counted
// at the server, since Playwright doesn't see the worker's.
//
// Its passes (`--only`, all but `real` by default):
// - `hosts`: each case in a fresh context: what `registerFile` answers and
//   in what words, then a count (the footer alone) and a page of rows from
//   the file's middle; where the page's probe refused, the same again with
//   the probe answered for the host (`fetch` stubbed for every ranged
//   request the page sends), which shows what DuckDB's own worker does with
//   such a host; and where the probe's `fetch` threw, a `no-cors` probe,
//   which shows whether the page can tell a host that refuses other sites
//   from one that isn't there. A host that never answers is asked twice
//   more: with a two-second wait, and given up half a second in.
// - `cached`: Chromium's 416 on "a URL the page had downloaded whole": the
//   file fetched whole by the page first, then registered and read, under
//   each way a host lets a browser cache it, a host that compresses the
//   whole file, and on the page's own origin (the sample's built address).
//   The engine's probe is sent with `cache: 'reload'`, the cure: each reads.
// - `lockdown`: after the lock, a remote file registered under `tycho/` and
//   read by that name; a query that names the host; a file whose host
//   redirects; a second address beside the first, and the first's name
//   given a second address.
// - `real`: `--real <url>,<url>…`, each a Parquet file on a host of someone
//   else's, registered and read the same way. Asks a third party: run by
//   hand, once, and record the date.
//
// Each line is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/remote-hosts.ts [url] [--only hosts,cached,lockdown,real]
//        [--browsers chromium,firefox,webkit] [--case <regex>] [--port n] [--real url,…] [--out file]

import { appendFileSync, createReadStream, existsSync, mkdirSync, readdirSync, statSync } from 'node:fs';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { readFileSync } from 'node:fs';
import { chromium, firefox, webkit, type Browser, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { turnSwitchOn } from './switch-on.ts';

const url = new URL(process.argv.find((arg, at) => /^https?:/.test(arg) && process.argv[at - 1] !== '--real') ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const TIMEOUT = 60_000;
/** How long a step may hold before it's called "no answer" (a host that
 *  never answers would hold it forever). */
const HOLD = 15_000;
const passes = list('only') ?? ['hosts', 'cached', 'lockdown'];
const only = flag('case') ? new RegExp(flag('case')!) : null;
const port = Number(flag('port') ?? 4291);
const SECOND = `http://localhost:${port}`;
const THIRD = `http://localhost:${port + 1}`;
/** Nothing listens here. */
const DEAD = `http://localhost:${port + 2}`;
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `remote-hosts-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(join(import.meta.dirname, 'results/raw'), { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);

const FILES: Record<string, string> = { 'gcat.parquet': join(DATA, 'gcat.parquet') };
if (existsSync(join(DATA, 'drop/asteroids-x3.parquet'))) FILES['x3.parquet'] = join(DATA, 'drop/asteroids-x3.parquet');

/** How each case's host answers. Unnamed fields are a host that does
 *  everything: `Access-Control-Allow-Origin: *`, `Content-Range` exposed, a
 *  preflight that allows `Range`, a 206 to a ranged GET and a ranged HEAD,
 *  an `ETag` and a `Last-Modified`, no `Cache-Control`. */
interface Host {
  /** No `Access-Control-Allow-Origin` on anything. */
  noCors?: true;
  /** `Content-Range` (and the rest) not exposed. */
  noExpose?: true;
  /** What a preflight answers: it allows `Range` (default), allows no
   *  header (`refuses`), or isn't answered at all (`405`). */
  preflight?: 'refuses' | '405';
  /** The range ignored: a 200 with the whole file. */
  whole?: true;
  /** Every GET and HEAD answers this status. */
  status?: number;
  /** The ranged body compressed, `Content-Encoding: gzip`. */
  gzip?: true;
  /** An HTML page in the file's place, a 200. */
  html?: true;
  /** A 302 to the third origin's `/full/<file>`, on every request. */
  redirect?: true;
  /** Never answers. */
  stall?: true;
  /** What a HEAD answers: a 206 as a GET's (default), a 403 (a link signed
   *  for GET alone), or a 200 with the whole file's length, its range ignored. */
  head?: 403 | 200;
  /** `Cache-Control`, where the case is about the browser's cache. */
  cache?: string;
  /** The whole file, asked with no range, compressed (`Content-Encoding:
   *  gzip`); a range answered as it lies. */
  wholeGzip?: true;
  /** `If-Match` allowed by the preflight and held to the file's `ETag`: a
   *  412 where it doesn't match, as one sent URI-encoded doesn't
   *  (duckdb-wasm #2306, the `httpfs` extension's). */
  ifMatch?: true;
}
const CASES: Record<string, Host> = {
  full: {},
  'no-expose': { noExpose: true },
  'no-cors': { noCors: true },
  'preflight-refuses-range': { preflight: 'refuses' },
  'preflight-405': { preflight: '405' },
  'ignores-range': { whole: true },
  '403': { status: 403 },
  '404': { status: 404 },
  '416': { status: 416 },
  gzip: { gzip: true },
  html: { html: true },
  redirect: { redirect: true },
  'checks-if-match': { ifMatch: true },
  'head-403': { head: 403 },
  'head-200': { head: 200 },
  // The size given neither way: refused as it's registered.
  'head-403-no-expose': { head: 403, noExpose: true },
  'head-200-no-expose': { head: 200, noExpose: true },
  stall: { stall: true },
  'cache-max-age': { cache: 'public, max-age=3600' },
  'cache-no-store': { cache: 'no-store' },
  'cache-whole-gzip': { wholeGzip: true },
};

interface Asked {
  origin: 'second' | 'third';
  case: string;
  method: string;
  range: string | null;
  ifMatch: string | null;
  from: string | null;
  status: number;
  bytes: number;
}
let asked: Asked[] = [];
/** What the servers were asked since the last call, as counts a line can hold. */
function takeAsked(): string {
  const taken = asked;
  asked = [];
  if (!taken.length) return 'nothing asked';
  const counts = new Map<string, { n: number; bytes: number }>();
  for (const a of taken) {
    const key = `${a.origin === 'third' ? 'third:' : ''}${a.method}${a.range ? '+Range' : ''}${a.ifMatch ? `+If-Match ${a.ifMatch}` : ''}→${a.status}`;
    const at = counts.get(key) ?? { n: 0, bytes: 0 };
    at.n += 1;
    at.bytes += a.bytes;
    counts.set(key, at);
  }
  return [...counts].map(([key, { n, bytes }]) => `${n}× ${key}${bytes ? ` (${bytes.toLocaleString('en-US')} B)` : ''}`).join(', ');
}

function answer(origin: 'second' | 'third', request: IncomingMessage, response: ServerResponse): void {
  const [, name = '', file = ''] = new URL(request.url ?? '/', SECOND).pathname.split('/');
  const host = CASES[name];
  const path = FILES[file];
  const method = request.method ?? 'GET';
  const range = request.headers.range ?? null;
  const ifMatch = request.headers['if-match'] ?? null;
  const log = (status: number, bytes: number) => asked.push({ origin, case: name, method, range, ifMatch, from: request.headers.origin ?? null, status, bytes });
  const end = (status: number, headers: Record<string, string | number>, body?: Buffer) => {
    log(status, method === 'HEAD' ? 0 : (body?.byteLength ?? 0));
    response.writeHead(status, headers);
    response.end(method === 'HEAD' ? undefined : body);
  };
  if (!host || !path) return end(404, {}, Buffer.from('no such case or file'));
  const cors: Record<string, string> = host.noCors ? {} : { 'Access-Control-Allow-Origin': '*' };
  if (!host.noCors && !host.noExpose) cors['Access-Control-Expose-Headers'] = 'Content-Range, Content-Length, Accept-Ranges, ETag';
  if (method === 'OPTIONS') {
    if (host.preflight === '405') return end(405, {});
    return end(204, { ...cors, 'Access-Control-Allow-Methods': 'GET, HEAD', ...(host.preflight === 'refuses' ? {} : { 'Access-Control-Allow-Headers': host.ifMatch ? 'Range, If-Match' : 'Range' }) });
  }
  if (host.stall) {
    log(0, 0);
    return;
  }
  if (host.redirect) return end(302, { ...cors, Location: `${THIRD}/full/${file}` });
  if (host.status) return end(host.status, { ...cors, 'Content-Type': 'text/plain' }, Buffer.from(`${host.status}`));
  if (host.html) return end(200, { ...cors, 'Content-Type': 'text/html; charset=utf-8' }, Buffer.from('<!doctype html><title>Sign in</title><p>A page, not a file.</p>'));
  const { size, mtime } = statSync(path);
  const base: Record<string, string | number> = {
    ...cors,
    'Content-Type': 'application/octet-stream',
    'Accept-Ranges': 'bytes',
    ETag: `"${size}-${mtime.getTime()}"`,
    'Last-Modified': mtime.toUTCString(),
    ...(host.cache ? { 'Cache-Control': host.cache } : {}),
  };
  if (host.ifMatch && ifMatch && ifMatch !== '*' && ifMatch !== base.ETag) return end(412, cors);
  if (method === 'HEAD' && host.head === 403) return end(403, cors);
  const wanted = /^bytes=(\d*)-(\d*)$/.exec(range ?? '');
  if (!wanted && host.wholeGzip && method === 'GET') {
    const body = gzipSync(readFileSync(path));
    return end(200, { ...base, 'Content-Encoding': 'gzip', 'Content-Length': body.byteLength }, body);
  }
  if (!wanted || host.whole || (method === 'HEAD' && host.head === 200)) {
    log(200, method === 'HEAD' ? 0 : size);
    response.writeHead(200, { ...base, 'Content-Length': size });
    if (method === 'HEAD') return void response.end();
    return void createReadStream(path).pipe(response);
  }
  const [, first, last] = wanted;
  const start = first === '' ? Math.max(0, size - Number(last)) : Number(first);
  const stop = first === '' || last === '' ? size - 1 : Math.min(Number(last), size - 1);
  if (start > stop || start >= size) return end(416, { ...cors, 'Content-Range': `bytes */${size}` });
  const headers = { ...base, 'Content-Range': `bytes ${start}-${stop}/${size}` };
  if (host.gzip) {
    const whole = readFileSync(path).subarray(start, stop + 1);
    const body = gzipSync(whole);
    return end(206, { ...headers, 'Content-Encoding': 'gzip', 'Content-Length': body.byteLength }, body);
  }
  log(206, method === 'HEAD' ? 0 : stop - start + 1);
  response.writeHead(206, { ...headers, 'Content-Length': stop - start + 1 });
  if (method === 'HEAD') return void response.end();
  createReadStream(path, { start, end: stop }).pipe(response);
}
const servers = [createServer((q, r) => answer('second', q, r)), createServer((q, r) => answer('third', q, r))];
await Promise.all(servers.map((server, at) => new Promise<void>((resolve) => server.listen(port + at, 'localhost', resolve))));

type CheckGlobal = {
  __tychoBridge?: {
    query(sql: string, id: number): Promise<Uint8Array>;
    registerFile(
      name: string,
      source: string | { url: string; waitMs?: number; signal?: AbortSignal },
    ): Promise<{ name: string; size: number; remote: { lastModified: string | null; head: Uint8Array; tail: Uint8Array } | null }>;
    dropFile(name: string): Promise<void>;
  };
  __stubProbe?: number | null;
};
/** An init script: while `__stubProbe` holds a size, the page's probe (its
 *  ranged `HEAD` and its two ranged `GET`s) is answered here as a host that
 *  does everything would, and never sent. */
function stubProbe(): void {
  const g = globalThis as CheckGlobal;
  const real = globalThis.fetch;
  globalThis.fetch = (input, init) => {
    const range = /^bytes=(\d+)-(\d*)$/.exec(new Headers(init?.headers).get('Range') ?? '');
    if (g.__stubProbe != null && range) {
      const size = g.__stubProbe;
      const first = Number(range[1]);
      const last = range[2] === '' ? size - 1 : Number(range[2]);
      const headers = { 'Content-Range': `bytes ${first}-${last}/${size}`, 'Content-Length': String(last - first + 1) };
      return Promise.resolve(new Response(init?.method === 'HEAD' ? null : new Uint8Array(last - first + 1), { status: 206, headers }));
    }
    return real(input, init);
  };
}

interface Step {
  ok: boolean;
  /** The size registered, the value read, or the error's words. */
  said: string;
  ms: number;
}
/** `run` in the page, or "no answer" after `HOLD`. */
async function held(run: () => Promise<Omit<Step, 'ms'>>): Promise<Step> {
  const start = performance.now();
  const answer = await Promise.race([
    run(),
    // wait: deadline
    new Promise<Omit<Step, 'ms'>>((resolve) => setTimeout(() => resolve({ ok: false, said: `no answer in ${HOLD / 1000} s` }), HOLD)),
  ]);
  return { ...answer, ms: Math.round(performance.now() - start) };
}
const words = (error: unknown) => (error instanceof Error ? error.message : String(error)).split('\n').slice(0, 2).join(' / ').slice(0, 400);
let nextId = 970_000;
/** `wait`: the host's wait, in ms; `giveUp`: the open given up that many ms in. */
const register = (page: Page, name: string, source: string, wait?: number, giveUp?: number) =>
  held(() =>
    page.evaluate(
      ([name, source, wait, giveUp]) => {
        const controller = new AbortController();
        // wait: fixed, the open given up at a set time
        if (giveUp !== undefined) setTimeout(() => controller.abort(), giveUp);
        const text = (bytes: Uint8Array) => JSON.stringify(String.fromCharCode(...bytes));
        return (globalThis as CheckGlobal).__tychoBridge!.registerFile(name, wait === undefined && giveUp === undefined ? source : { url: source, waitMs: wait, signal: controller.signal }).then(
          (info) => ({
            ok: true,
            said: `registered, ${info.size} B${info.remote ? `, modified ${info.remote.lastModified}, ends ${text(info.remote.head.subarray(0, 4))} ${text(info.remote.tail.subarray(-4))}` : ''}`,
          }),
          // A refusal's kind and status are what the engine's host words.
          (error: unknown) => {
            const refused = error as { name?: string; kind?: string; status?: number | null; message?: string };
            return { ok: false, said: `${refused.name}${refused.kind ? ` (${refused.kind}${refused.status == null ? '' : ` ${refused.status}`})` : ''}: ${refused.message ?? String(error)}` };
          },
        );
      },
      [name, source, wait, giveUp] as const,
    ),
  );
/** One value, as text, read from the Arrow bytes between `<<` and `>>`. */
const scalar = (page: Page, sql: string) =>
  held(() =>
    page.evaluate(
      ([sql, id]) =>
        (globalThis as CheckGlobal).__tychoBridge!.query(`SELECT '<<' || (${sql})::VARCHAR || '>>' AS v`, id as number).then(
          (bytes) => ({ ok: true, said: /<<(.*?)>>/.exec(new TextDecoder().decode(bytes))?.[1] ?? 'no value' }),
          (error: unknown) => ({ ok: false, said: error instanceof Error ? error.message : String(error) }),
        ),
      [sql, nextId++] as const,
    ),
  );
const COUNT = (name: string) => `SELECT count(*) FROM read_parquet('${name}')`;
/** A page of rows from the file's middle, every column: 100 rows hashed. */
const MIDDLE = (name: string) =>
  `SELECT count(*) || ' rows, hash ' || bit_xor(hash(t)) FROM (SELECT t FROM read_parquet('${name}') t OFFSET (SELECT count(*) // 2 FROM read_parquet('${name}')) LIMIT 100)`;

const print = (browser: string, pass: string, what: string, step: string, result: Step | null, extra: Record<string, unknown> = {}) => {
  const seen = takeAsked();
  const said = result ? `${result.ok ? 'ok ' : 'no '} ${words(result.said)} (${result.ms} ms)` : '';
  console.log(`${browser.padEnd(9)}${pass.padEnd(9)}${what.padEnd(26)}${step.padEnd(16)}${said}\n${''.padEnd(44)}asked: ${seen}`);
  record({ browser, pass, what, step, ...(result ?? {}), asked: seen, ...extra });
};

async function fresh(browser: Browser, run: (page: Page) => Promise<void>): Promise<void> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  // The hosts are this script's own: the strict page's policy refuses
  // them, so the page is the remote state's (`worker/src/policy.ts`).
  const switcher = await context.newPage();
  await turnSwitchOn(switcher, url.origin);
  await switcher.close();
  const page = await context.newPage();
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    // GPUI's own lines about the headless GPU aren't the host's.
    if ((message.type() === 'error' || message.type() === 'warning') && !/gpui_|No available adapters|GL Driver Message/.test(message.text())) errors.push(`${message.type()}: ${message.text()}`);
  });
  try {
    await page.addInitScript(stubProbe);
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
    asked = [];
    await run(page);
  } finally {
    // What the browser said of a blocked request is the tell a page can't read.
    for (const error of new Set(errors)) console.log(`${''.padEnd(44)}console: ${error.slice(0, 300)}`);
    record({ console: [...new Set(errors)] });
    await context.close();
  }
}

/** A file registered as `name` and read: the count, then the middle. */
async function readThrough(page: Page, browser: string, pass: string, what: string, name: string, address: string, label = ''): Promise<boolean> {
  const registered = await register(page, name, address);
  print(browser, pass, what, `${label}register`, registered);
  if (!registered.ok) return false;
  print(browser, pass, what, `${label}count`, await scalar(page, COUNT(name)));
  print(browser, pass, what, `${label}middle rows`, await scalar(page, MIDDLE(name)));
  return true;
}

async function hosts(browser: Browser, name: string): Promise<void> {
  const cases = [...Object.keys(CASES).filter((c) => !c.startsWith('cache-')), 'dead'];
  for (const what of cases) {
    if (only && !only.test(what)) continue;
    const address = what === 'dead' ? `${DEAD}/full/gcat.parquet` : `${SECOND}/${what}/gcat.parquet`;
    await fresh(browser, async (page) => {
      if (await readThrough(page, name, 'hosts', what, 'tycho/remote.parquet', address)) return;
      // The page can't read why a cross-origin `fetch` threw: can a
      // `no-cors` one at least say the host is there?
      const opaque = await held(() =>
        page.evaluate(
          (address) =>
            fetch(address, { mode: 'no-cors', headers: { Range: 'bytes=0-0' } }).then(
              (response) => ({ ok: true, said: `answered: type ${response.type}, status ${response.status}` }),
              (error: unknown) => ({ ok: false, said: error instanceof Error ? error.message : String(error) }),
            ),
          address,
        ),
      );
      print(name, 'hosts', what, 'no-cors probe', opaque);
      if (what !== 'stall') return;
      print(name, 'hosts', what, 'a 2 s wait', await register(page, 'tycho/remote.parquet', address, 2000));
      print(name, 'hosts', what, 'given up at 0.5 s', await register(page, 'tycho/remote.parquet', address, undefined, 500));
      print(name, 'hosts', what, 'the name, after', await scalar(page, COUNT('tycho/remote.parquet')));
    });
    if (what === 'dead' || what === 'stall') continue;
    // Past the probe: what DuckDB's own worker does with such a host.
    await fresh(browser, async (page) => {
      const size = statSync(FILES['gcat.parquet']!).size;
      await page.evaluate((size) => void ((globalThis as CheckGlobal).__stubProbe = size), size);
      const registered = await register(page, 'tycho/remote.parquet', address);
      if (!registered.ok || what === 'full') return void takeAsked();
      await page.evaluate(() => void ((globalThis as CheckGlobal).__stubProbe = null));
      await takeAsked();
      print(name, 'hosts', what, 'past: count', await scalar(page, COUNT('tycho/remote.parquet')));
      print(name, 'hosts', what, 'past: middle', await scalar(page, MIDDLE('tycho/remote.parquet')));
    });
  }
}

/** The sample's address in the build, on the page's own origin. */
function sampleAddress(): string | null {
  const assets = join(import.meta.dirname, '../web/dist/assets');
  const file = existsSync(assets) ? readdirSync(assets).find((name) => /^gcat[\w-]*\.parquet$/.test(name)) : undefined;
  return file ? new URL(`assets/${file}`, url).href : null;
}

async function cached(browser: Browser, name: string): Promise<void> {
  const sample = sampleAddress();
  const addresses: [string, string][] = [
    ['etag, no cache-control', `${SECOND}/full/gcat.parquet`],
    ['max-age', `${SECOND}/cache-max-age/gcat.parquet`],
    ['no-store', `${SECOND}/cache-no-store/gcat.parquet`],
    ['whole compressed', `${SECOND}/cache-whole-gzip/gcat.parquet`],
    ...(sample ? ([["the page's own origin", sample]] as [string, string][]) : []),
  ];
  for (const [what, address] of addresses) {
    if (only && !only.test(what)) continue;
    for (const whole of [false, true]) {
      await fresh(browser, async (page) => {
        if (whole) {
          const fetched = await held(() =>
            page.evaluate(
              (address) =>
                fetch(address).then(
                  async (response) => ({ ok: response.ok, said: `fetched whole: ${response.status}, ${(await response.arrayBuffer()).byteLength} B` }),
                  (error: unknown) => ({ ok: false, said: error instanceof Error ? error.message : String(error) }),
                ),
              address,
            ),
          );
          print(name, 'cached', what, 'fetch whole', fetched);
        }
        await readThrough(page, name, 'cached', what, 'tycho/remote.parquet', address, whole ? 'after: ' : 'never: ');
      });
    }
  }
}

async function lockdown(browser: Browser, name: string): Promise<void> {
  await fresh(browser, async (page) => {
    const pass = 'lockdown';
    await readThrough(page, name, pass, 'under tycho/', 'tycho/remote.parquet', `${SECOND}/full/gcat.parquet`);
    for (const [what, sql] of [
      ['the host named in a query', `SELECT count(*) FROM read_parquet('${SECOND}/full/gcat.parquet')`],
      ['the host named as a table', `SELECT count(*) FROM '${SECOND}/full/gcat.parquet'`],
      ['the third host named', `SELECT count(*) FROM read_parquet('${THIRD}/full/gcat.parquet')`],
      ['a glob of the host', `SELECT count(*) FROM glob('${SECOND}/full/*')`],
      ['read_text of the host', `SELECT count(*) FROM read_text('${SECOND}/full/gcat.parquet')`],
    ] as const) {
      print(name, pass, what, 'query', await scalar(page, sql));
    }
    await readThrough(page, name, pass, 'a host that redirects', 'tycho/redirected.parquet', `${SECOND}/redirect/gcat.parquet`);
    print(name, pass, "the redirect's host named", 'query', await scalar(page, `SELECT count(*) FROM read_parquet('${THIRD}/full/gcat.parquet')`));
    if (FILES['x3.parquet']) {
      await readThrough(page, name, pass, 'a second address', 'tycho/second.parquet', `${SECOND}/full/x3.parquet`);
      print(name, pass, 'the first, still', 'count', await scalar(page, COUNT('tycho/remote.parquet')));
      // The first's name given the second's address: which file answers?
      await readThrough(page, name, pass, "the first's name, again", 'tycho/remote.parquet', `${SECOND}/full/x3.parquet`);
    }
    const dropped = await held(() =>
      page.evaluate(() =>
        (globalThis as CheckGlobal).__tychoBridge!.dropFile('tycho/remote.parquet').then(
          () => ({ ok: true, said: 'dropped' }),
          (error: unknown) => ({ ok: false, said: error instanceof Error ? error.message : String(error) }),
        ),
      ),
    );
    print(name, pass, 'dropFile of the first', 'drop', dropped);
    print(name, pass, 'the first, dropped', 'count', await scalar(page, COUNT('tycho/remote.parquet')));
    await readThrough(page, name, pass, 'registered once more', 'tycho/remote.parquet', `${SECOND}/full/gcat.parquet`);
  });
}

async function real(browser: Browser, name: string): Promise<void> {
  for (const address of list('real') ?? []) {
    await fresh(browser, async (page) => {
      const what = new URL(address).host.slice(0, 25);
      const probe = await held(() =>
        page.evaluate(
          (address) =>
            fetch(address, { headers: { Range: 'bytes=0-0' } }).then(
              (response) => ({
                ok: response.status === 206,
                said: `${response.status}, redirected ${response.redirected}${response.redirected ? ` to ${new URL(response.url).host}` : ''}, Content-Range ${response.headers.get('Content-Range')}, Cache-Control ${response.headers.get('Cache-Control')}, type ${response.headers.get('Content-Type')}`,
              }),
              (error: unknown) => ({ ok: false, said: error instanceof Error ? error.message : String(error) }),
            ),
          address,
        ),
      );
      print(name, 'real', what, 'probe', probe, { address });
      await readThrough(page, name, 'real', what, 'tycho/remote.parquet', address);
    });
  }
}

const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };
for (const name of list('browsers') ?? Object.keys(ENGINES)) {
  const browser = await ENGINES[name]!.launch();
  try {
    if (passes.includes('hosts')) await hosts(browser, name);
    if (passes.includes('cached')) await cached(browser, name);
    if (passes.includes('lockdown')) await lockdown(browser, name);
    if (passes.includes('real')) await real(browser, name);
  } catch (error) {
    console.log(`${name}: the run stopped: ${words(error)}`);
    record({ browser: name, stopped: words(error) });
  } finally {
    await browser.close();
  }
}
servers.forEach((server) => server.closeAllConnections());
servers.forEach((server) => server.close());
console.log(`\nWritten to ${out}`);
process.exit(0);
