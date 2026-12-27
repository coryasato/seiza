// Checks the Worker's R2 half end to end: DuckDB's oversize wasm bundles
// come from the bucket whole (GET and HEAD), byte for byte web/dist's, with
// their type, the isolation headers and the connection policy with the
// headers beside it (`src/policy.ts`: the rest's text, in web/dist/_headers
// too; the page's in its state), and `immutable`; a missing asset and anything
// under /data/ are 404s. And the switch (`src/switch.ts`): the page
// byte for byte web/dist's in each state, by the cookie; its marked copy a
// 404 at its own path; each endpoint's answer to a form's POST from the
// page, and its refusal of another site's and of a GET. The instructions
// and the schema (`/llms.txt`, `/llms-actions.json`, `INSTRUCTIONS`), static
// assets served without the Worker: each answers web/dist's text with its
// type, the isolation headers, and the rest's policy (`_headers`), and a path no
// file matches beside them is still a 404. With --url, the deployed build instead
// (`checkAssets`): every web/dist file as a browser asks for it, the
// oversize ones again without brotli, which is R2's copy (`checkWhole`), the
// switch, the WAF's 403s, and http sent to https, with HSTS (`--no-waf` for an origin without the zone's rules).
//
// Usage: node apps/tycho/worker/scripts/check.ts [--url <origin> [--no-waf]]
// With no --url it starts `wrangler dev` on the release build in web/dist
// (`just tycho build` first), its local R2 filled from it; deploy.ts runs
// `checkAssets` on production.

import { createHash } from 'node:crypto';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { request as httpRequest, type IncomingHttpHeaders } from 'node:http';
import { get as httpsGet, request as httpsRequest } from 'node:https';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { oversizeAssets, walk } from './assets.ts';
import { startWorkerDev } from './dev.ts';
import { pageHeaders, REST_HEADERS } from '../src/policy.ts';
import { COOKIE, REMOTE_PAGE, SWITCH_OFF, SWITCH_ON } from '../src/switch.ts';

const workerDir = join(dirname(fileURLToPath(import.meta.url)), '..');

/** The policy and the headers beside it (`src/policy.ts`) an answer lacks
 *  or spells another way, as one detail; empty when it has them all. The
 *  rest's by default; the page's in its state where `expected` says. */
function framing(get: (name: string) => string | null | undefined, expected: Record<string, string> = REST_HEADERS): string {
  return Object.entries(expected)
    .filter(([name, value]) => get(name) !== value)
    .map(([name]) => `${name} ${get(name) ?? 'missing'}`)
    .join(', ');
}

/** The build's `_headers` (what static assets serve a file with when the
 *  Worker doesn't run): its every-path rule holds the rest's policy and the
 *  headers beside it. */
function headersFile(dist: string): string {
  const source = readFileSync(join(dist, '_headers'), 'utf8');
  const every = source.split(/\n(?=\S)/).find((rule) => rule.startsWith('/*\n')) ?? '';
  const lines = new Map(every.split('\n').slice(1).map((line) => /^\s*([^:]+):\s*(.*)$/.exec(line)!.slice(1, 3) as [string, string]));
  return framing((name) => lines.get(name));
}

/** The files an agent reads, served at their own paths with no Worker
 *  code (docs/DECISIONS.md, "Scope", 2026-12-15): each and its type. */
const INSTRUCTIONS: [string, string][] = [
  ['llms.txt', 'text/plain; charset=utf-8'],
  ['llms-actions.json', 'application/json'],
];

/** The instructions' files from `origin`, against `dist`'s copies; one line
 *  per failed check. */
async function checkInstructions(origin: string, dist: string): Promise<string[]> {
  const failures: string[] = [];
  const expect = (name: string, ok: boolean, detail: string) => {
    if (!ok) failures.push(`${name}: ${detail}`);
  };
  for (const [path, type] of INSTRUCTIONS) {
    const local = readFileSync(join(dist, path));
    const response = await fetch(`${origin}/${path}`, { headers: { 'Accept-Encoding': 'identity' } });
    const body = new Uint8Array(await response.arrayBuffer());
    const header = (name: string) => response.headers.get(name);
    expect(path, response.status === 200, `status ${response.status}`);
    expect(path, createHash('sha256').update(body).digest('hex') === createHash('sha256').update(local).digest('hex'), `${body.length} bytes differ from web/dist's ${local.length}`);
    expect(path, header('Content-Type')?.startsWith(type) ?? false, `Content-Type ${header('Content-Type')}, expected ${type}`);
    expect(path, header('Cross-Origin-Embedder-Policy') === 'require-corp', `COEP ${header('Cross-Origin-Embedder-Policy')}`);
    expect(path, header('Cross-Origin-Resource-Policy') === 'same-origin', `CORP ${header('Cross-Origin-Resource-Policy')}`);
    expect(path, framing(header) === '', framing(header));
  }
  // A path beside them no file matches: the Worker's 404, never a page.
  const missing = await fetch(`${origin}/llms-full.txt`);
  await missing.body?.cancel();
  expect('/llms-full.txt', missing.status === 404, `status ${missing.status}, expected 404`);
  return failures;
}

/** An oversize bundle (`path`) asked for without brotli, which the Worker
 *  answers from R2: byte for byte `dist`'s copy, with its type and headers.
 *  Asked with it, static assets answer with the `.br`, and R2 goes unread. */
async function checkWhole(origin: string, dist: string, path: string): Promise<string[]> {
  const failures: string[] = [];
  const expect = (ok: boolean, detail: string) => {
    if (!ok) failures.push(`${path} from R2: ${detail}`);
  };
  const local = readFileSync(join(dist, path));
  // identity: Node's fetch asks for br by default, which takes the `.br` path.
  const response = await fetch(`${origin}/${path}`, { headers: { 'Accept-Encoding': 'identity' } });
  const body = new Uint8Array(await response.arrayBuffer());
  const header = (name: string) => response.headers.get(name);
  expect(response.status === 200, `status ${response.status}`);
  expect(createHash('sha256').update(body).digest('hex') === createHash('sha256').update(local).digest('hex'), `${body.length} bytes differ from web/dist's ${local.length}`);
  expect(header('Content-Encoding') === null, `Content-Encoding ${header('Content-Encoding')}, asked for none`);
  expect(header('Content-Type') === 'application/wasm', `Content-Type ${header('Content-Type')}`);
  expect(header('Cache-Control')?.includes('immutable') ?? false, `Cache-Control ${header('Cache-Control')}`);
  expect(header('Cross-Origin-Embedder-Policy') === 'require-corp', `COEP ${header('Cross-Origin-Embedder-Policy')}`);
  expect(header('Cross-Origin-Resource-Policy') === 'same-origin', `CORP ${header('Cross-Origin-Resource-Policy')}`);
  expect(framing(header) === '', framing(header));
  return failures;
}

/** The oversize bundles from `origin`, against `dist`'s copies; one line per failed check. */
export async function checkBundles(origin: string, dist: string): Promise<string[]> {
  const failures: string[] = [];
  const expect = (name: string, ok: boolean, detail: string) => {
    if (!ok) failures.push(`${name}: ${detail}`);
  };
  const oversize = oversizeAssets(dist);
  expect('web/dist', oversize.length === 2, `${oversize.length} files over the asset limit (${oversize.join(', ')}), expected DuckDB's two wasm bundles: run \`just tycho build\``);
  for (const path of oversize) {
    const local = readFileSync(join(dist, path));
    // A `.br` beside a bundle (a deploy's, `--dry-run` included) would be
    // served from static assets ahead of R2, which then goes untested.
    expect(path, !existsSync(join(dist, `${path}.br`)), `web/dist holds ${path}.br, which the Worker would serve ahead of R2: run \`just tycho build\``);
    failures.push(...(await checkWhole(origin, dist, path)));
    const head = await fetch(`${origin}/${path}`, { method: 'HEAD', headers: { 'Accept-Encoding': 'identity' } });
    await head.body?.cancel();
    expect(`HEAD ${path}`, head.status === 200 && head.headers.get('Content-Length') === String(local.length), `status ${head.status}, Content-Length ${head.headers.get('Content-Length')}`);
  }
  expect('web/dist/_headers', headersFile(dist) === '', `its /* rule: ${headersFile(dist)}`);
  // `wrangler dev` adds the charset itself and production doesn't, so the rule is read.
  expect('web/dist/_headers', readFileSync(join(dist, '_headers'), 'utf8').includes('\n/llms.txt\n  Content-Type: text/plain; charset=utf-8\n'), "no rule naming /llms.txt's charset");
  failures.push(...(await checkSwitch(origin, dist)));
  failures.push(...(await checkInstructions(origin, dist)));
  for (const [name, target] of [
    ['missing asset', `${origin}/assets/missing-00000000.wasm`],
    ['a retired sample', `${origin}/data/asteroids.parquet`],
    ...oversize.map((path) => [`${path} under /data/`, `${origin}/data/${path}`]),
  ]) {
    const response = await fetch(target!);
    await response.body?.cancel();
    expect(name!, response.status === 404, `status ${response.status}, expected 404`);
    expect(name!, framing((header) => response.headers.get(header)) === '', framing((header) => response.headers.get(header)));
  }
  return failures;
}

/** The cookie that turns the switch on, as the browser sends it. */
const ON_COOKIE = `${COOKIE}=on`;

/** The switch under `wrangler dev`: the page in each state, byte for byte
 *  web/dist's (identity: `wrangler dev` re-encodes a precompressed body,
 *  `.claude/rules/cloudflare.md`), the marked copy refused at its own path,
 *  and each endpoint's answers; one line per failed check. */
export async function checkSwitch(origin: string, dist: string, options: { behindWaf?: boolean } = {}): Promise<string[]> {
  const failures: string[] = [];
  const expect = (name: string, ok: boolean, detail: string) => {
    if (!ok) failures.push(`${name}: ${detail}`);
  };
  const sum = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');
  for (const [name, cookie, file] of [
    ['the strict page', undefined, 'index.html'],
    ['the remote page', ON_COOKIE, REMOTE_PAGE],
    ['another cookie', `${COOKIE}=1`, 'index.html'],
  ] as const) {
    for (const path of ['/', '/index.html']) {
      const response = await fetch(`${origin}${path}`, { headers: { 'Accept-Encoding': 'identity', ...(cookie ? { Cookie: cookie } : {}) } });
      const body = new Uint8Array(await response.arrayBuffer());
      expect(`${name} at ${path}`, response.status === 200, `status ${response.status}`);
      expect(`${name} at ${path}`, sum(body) === sum(readFileSync(join(dist, file))), `bytes differ from web/dist/${file}`);
      expect(`${name} at ${path}`, response.headers.get('Vary')?.includes('Cookie') ?? false, `Vary ${response.headers.get('Vary')}`);
      // It differs by a cookie: no shared cache keeps it.
      expect(`${name} at ${path}`, response.headers.get('Cache-Control')?.startsWith('private,') ?? false, `Cache-Control ${response.headers.get('Cache-Control')}`);
      const page = pageHeaders(file === REMOTE_PAGE ? 'remote' : 'strict');
      expect(`${name} at ${path}`, framing((header) => response.headers.get(header), page) === '', framing((header) => response.headers.get(header), page));
    }
  }
  // The marked copy at its own path, spelled every way a server might
  // read as it: the Worker's 404, or behind the zone the WAF's 403 (the
  // path isn't in its allowlist, and stays out).
  const refused = options.behindWaf ? 403 : 404;
  for (const path of [`/${REMOTE_PAGE}`, `/${REMOTE_PAGE}.br`, '/%69ndex.remote.html', '/index.remote', '/index.remote/']) {
    for (const cookie of [undefined, ON_COOKIE]) {
      const response = await fetch(`${origin}${path}`, { headers: cookie ? { Cookie: cookie } : {} });
      await response.body?.cancel();
      expect(`${path}${cookie ? ' with the cookie' : ''}`, response.status === refused, `status ${response.status}, expected ${refused}`);
    }
  }
  const fromPage = { 'Sec-Fetch-Site': 'same-origin', 'Sec-Fetch-Mode': 'navigate', 'Sec-Fetch-Dest': 'document', Origin: origin };
  for (const [path, on] of [
    [SWITCH_ON, true],
    [SWITCH_OFF, false],
  ] as const) {
    const turned = await send(`${origin}${path}`, 'POST', fromPage);
    const set = String(turned.headers['set-cookie'] ?? '');
    expect(`POST ${path}`, turned.status === 303 && turned.headers.location === '/', `status ${turned.status}, Location ${turned.headers.location}`);
    const get = (name: string) => [turned.headers[name.toLowerCase()]].flat()[0];
    expect(`POST ${path}`, framing(get) === '', framing(get));
    expect(`POST ${path}`, set.startsWith(`${COOKIE}=${on ? 'on' : ''};`) && /HttpOnly/.test(set) && /SameSite=Strict/.test(set) && /Secure/.test(set), `Set-Cookie ${set}`);
    for (const [name, method, headers] of [
      ['from another site', 'POST', { ...fromPage, 'Sec-Fetch-Site': 'cross-site', Origin: 'https://evil.example' }],
      ["as the page's fetch", 'POST', { ...fromPage, 'Sec-Fetch-Mode': 'cors', 'Sec-Fetch-Dest': 'empty' }],
      ['as a GET', 'GET', fromPage],
    ] as const) {
      const refused = await send(`${origin}${path}`, method, headers);
      expect(`${path} ${name}`, (refused.status === 403 || refused.status === 405) && refused.headers['set-cookie'] === undefined, `status ${refused.status}, Set-Cookie ${refused.headers['set-cookie']}`);
      const get = (header: string) => [refused.headers[header.toLowerCase()]].flat()[0];
      if (refused.status !== 403 || !options.behindWaf) expect(`${path} ${name}`, framing(get) === '', framing(get));
    }
  }
  return failures;
}

/** A request with its headers as given: Node's `fetch` writes its own
 *  `Sec-Fetch-Mode` (`cors`), which the switch refuses, so it can't stand
 *  in for a form's press. */
function send(url: string, method: string, headers: Record<string, string>): Promise<{ status: number; headers: IncomingHttpHeaders }> {
  const request = url.startsWith('https:') ? httpsRequest : httpRequest;
  return new Promise((resolve, reject) => {
    request(url, { method, headers }, (response) => {
      response.resume();
      response.on('end', () => resolve({ status: response.statusCode ?? 0, headers: response.headers }));
      response.on('error', reject);
    })
      .on('error', reject)
      .end();
  });
}

/** The zone's HSTS: 6 months, as Cloudflare counts them. */
const HSTS_LEAST_S = 180 * 24 * 60 * 60;

/** What Chromium sends, so Cloudflare picks what a visitor gets. */
const BROWSER_ENCODINGS = 'gzip, deflate, br, zstd';
const assetTypes: Record<string, string> = {
  wasm: 'application/wasm',
  js: 'text/javascript',
  ttf: 'font/ttf',
  html: 'text/html',
  ...Object.fromEntries(INSTRUCTIONS.map(([path, type]) => [path.split('.').pop()!, type])),
};

/** The bytes a browser's GET of `url` puts on the wire (fetch would decode
 *  them; a HEAD's Content-Length is dropped by Cloudflare for encoded bodies). */
function wireBytes(url: string, headers: Record<string, string> = {}): Promise<number> {
  return new Promise((resolve, reject) => {
    httpsGet(url, { headers: { 'Accept-Encoding': BROWSER_ENCODINGS, ...headers } }, (response) => {
      let bytes = 0;
      response.on('data', (chunk: Buffer) => (bytes += chunk.length));
      response.on('end', () => resolve(bytes));
      response.on('error', reject);
    }).on('error', reject);
  });
}

/**
 * The deployed build against web/dist: each file is served with its bytes
 * (SHA-256), its type, the isolation headers, and `immutable` under assets/;
 * the page, wasm, JS, and font come as the deploy's quality-11 brotli (the size
 * matches the `.br` beside it); the oversize files (`oversize`) again without
 * brotli, from R2.
 * A missing DuckDB extension or asset is a 404; a probe outside the app's paths,
 * anything under /data/ among them, is the WAF's 403 (the Worker's 404 with no
 * WAF in front), and plain http is sent to https, with HSTS.
 * Logs each wasm's Content-Encoding and bytes on the wire, which the deploy results record.
 */
export async function checkAssets(origin: string, dist: string, oversize?: string[], options: { behindWaf?: boolean } = {}): Promise<string[]> {
  const failures: string[] = [];
  const expect = (name: string, ok: boolean, detail: string) => {
    if (!ok) failures.push(`${name}: ${detail}`);
  };
  const files = walk(dist)
    .map((file) => relative(dist, file))
    .filter((path) => path !== '_headers' && path !== '.assetsignore' && !path.endsWith('.br'));
  const big = oversize ?? oversizeAssets(dist);
  for (const path of files) {
    // The page's marked copy is the page served with the switch on.
    const target = path === 'index.html' || path === REMOTE_PAGE ? `${origin}/` : `${origin}/${path}`;
    const cookie: Record<string, string> = path === REMOTE_PAGE ? { Cookie: ON_COOKIE } : {};
    const response = await fetch(target, { headers: { 'Accept-Encoding': BROWSER_ENCODINGS, ...cookie } });
    // fetch decodes the body; Content-Encoding still says how it came.
    const body = new Uint8Array(await response.arrayBuffer());
    const header = (name: string) => response.headers.get(name);
    expect(path, response.status === 200, `status ${response.status}`);
    if (response.status !== 200) continue;
    const sum = createHash('sha256').update(body).digest('hex');
    const local = createHash('sha256').update(readFileSync(join(dist, path))).digest('hex');
    expect(path, sum === local, `bytes differ from web/dist (${body.length} bytes)`);
    const type = assetTypes[path.split('.').pop() ?? ''];
    if (type) expect(path, header('Content-Type')?.startsWith(type) ?? false, `Content-Type ${header('Content-Type')}, expected ${type}`);
    expect(path, header('Cross-Origin-Opener-Policy') === 'same-origin', `COOP ${header('Cross-Origin-Opener-Policy')}`);
    expect(path, header('Cross-Origin-Embedder-Policy') === 'require-corp', `COEP ${header('Cross-Origin-Embedder-Policy')}`);
    expect(path, header('Cross-Origin-Resource-Policy') === 'same-origin', `CORP ${header('Cross-Origin-Resource-Policy')}`);
    const expected = path === 'index.html' ? pageHeaders('strict') : path === REMOTE_PAGE ? pageHeaders('remote') : REST_HEADERS;
    expect(path, framing(header, expected) === '', framing(header, expected));
    if (path.startsWith('assets/')) expect(path, header('Cache-Control')?.includes('immutable') ?? false, `Cache-Control ${header('Cache-Control')}`);
    if (path === 'index.html' || path === REMOTE_PAGE) {
      // Nothing may load before first paint: no injected scripts (Cloudflare's
      // Web Analytics beacon) and no-transform so none get in.
      expect(path, header('Cache-Control')?.includes('no-transform') ?? false, `Cache-Control ${header('Cache-Control')}, expected no-transform`);
      expect(path, !/cloudflareinsights|cdn-cgi\//.test(new TextDecoder().decode(body)), 'the page has an injected Cloudflare script');
    }
    const encoding = header('Content-Encoding');
    if (/\.(wasm|js|ttf|html)$/.test(path)) {
      const wire = await wireBytes(target, cookie);
      const br = statSync(join(dist, `${path}.br`), { throwIfNoEntry: false })?.size;
      if (path.endsWith('.wasm')) console.log(`  ${path}: Content-Encoding ${encoding ?? 'none'}, ${wire} bytes on the wire (raw ${body.length})`);
      expect(path, encoding === 'br', `Content-Encoding ${encoding}, expected br (the deploy's quality 11)`);
      if (br !== undefined) expect(path, wire === br, `${wire} bytes on the wire, expected the .br's ${br}`);
    }
  }
  for (const path of big) failures.push(...(await checkWhole(origin, dist, path)));
  failures.push(...(await checkSwitch(origin, dist, options)));
  const missing: [string, string][] = [
    ['missing DuckDB extension', `${origin}/duckdb-ext/v0.0.0/wasm_eh/json.duckdb_extension.wasm`],
    ['missing asset', `${origin}/assets/missing-00000000.wasm`],
  ];
  for (const [name, target] of missing) {
    const response = await fetch(target);
    await response.body?.cancel();
    expect(name, response.status === 404, `status ${response.status}, expected 404`);
  }
  // The WAF's path allowlist (docs/hosting.md, "Abuse guards") blocks probes
  // at the edge, before the Worker runs; the Worker itself answers 404.
  // Every real path passed above, so a path the rule forgot fails there.
  const outside = options.behindWaf ? 403 : 404;
  for (const path of ['/.env', '/wp-login.php', '/data/asteroids.parquet', ...big.map((path) => `/data/${path}`)]) {
    const response = await fetch(`${origin}${path}`);
    await response.body?.cancel();
    expect(`probe ${path}`, response.status === outside, `status ${response.status}, expected ${outside}${options.behindWaf ? ' from the WAF allowlist' : ''}`);
  }
  // The zone sends plain http to https: over http the browser keeps no
  // `Secure` cookie, so the switch would never stay on. And its HSTS sends a
  // browser that has been here straight to https: the redirect alone can be
  // answered by someone on the way, in its place.
  if (options.behindWaf) {
    const response = await fetch(`${origin.replace(/^https:/, 'http:')}/`, { redirect: 'manual' });
    await response.body?.cancel();
    const location = response.headers.get('Location');
    expect('http://', (response.status === 301 || response.status === 308) && location === `${origin}/`, `status ${response.status}, Location ${location}, expected a redirect to ${origin}/`);
    const secure = await fetch(`${origin}/`, { method: 'HEAD' });
    await secure.body?.cancel();
    const hsts = secure.headers.get('Strict-Transport-Security');
    expect('HSTS', Number(/max-age=(\d+)/.exec(hsts ?? '')?.[1] ?? 0) >= HSTS_LEAST_S, `Strict-Transport-Security ${hsts}, expected a max-age of ${HSTS_LEAST_S} s or more (the zone's setting)`);
  }
  return failures;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const index = process.argv.indexOf('--url');
  const given = index > 0 ? process.argv[index + 1] : undefined;
  // Any --url is production, behind the WAF, unless --no-waf says otherwise.
  const behindWaf = Boolean(given) && !process.argv.includes('--no-waf');
  const dist = join(workerDir, '../web/dist');
  const worker = given ? null : await startWorkerDev({ port: 8788 });
  try {
    const failures = given ? await checkAssets(given, dist, undefined, { behindWaf }) : await checkBundles(worker!.url, dist);
    if (failures.length > 0) {
      console.error(`FAIL\n${failures.map((failure) => `  ${failure}`).join('\n')}`);
      process.exitCode = 1;
    } else {
      console.log(`PASS: ${given ? 'the deployed build' : 'the bundles from the local bucket, the switch, and the instructions'}`);
    }
  } finally {
    await worker?.close();
  }
}
