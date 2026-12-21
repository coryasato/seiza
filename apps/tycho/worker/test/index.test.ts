// The Worker against fakes of its bindings: the build's static assets and an
// R2 bucket that holds DuckDB's oversize wasm bundles and nothing else.
// Run: node --test apps/tycho/worker/test/index.test.ts (`just tycho worker-check` runs it too).

import assert from 'node:assert/strict';
import { test } from 'node:test';
import worker from '../src/index.ts';
import { BESIDE, pagePolicy, REST_POLICY } from '../src/policy.ts';

const ORIGIN = 'https://tycho.example';
const SIZE = 100;
const DATA = new Uint8Array(SIZE).map((_, index) => index);
/** What the fake bucket holds: one oversize asset. */
const KEYS = new Set(['assets/big-abc123.wasm']);

/** A bucket that counts its calls. */
function bucket() {
  const calls = { get: 0, head: 0 };
  const meta = (key: string) => ({ key, size: SIZE, httpEtag: '"x"', uploaded: new Date(0) });
  const r2 = {
    async head(key: string) {
      calls.head++;
      return KEYS.has(key) ? meta(key) : null;
    },
    async get(key: string) {
      calls.get++;
      return KEYS.has(key) ? { ...meta(key), body: new Blob([DATA]).stream() } : null;
    },
  };
  return { calls, env: { TYCHO_DATA: r2, ASSETS: assets } };
}

/** Static assets: a build file and its `.br`, and one with no `.br`. */
const STATIC: Record<string, string> = {
  '/assets/app-1.wasm': 'raw wasm',
  '/assets/app-1.wasm.br': 'brotli wasm',
  '/duckdb-ext/v1/wasm_eh/parquet.duckdb_extension.wasm': 'raw extension',
  '/index.html': 'raw page',
  '/index.html.br': 'brotli page',
  '/index.remote.html': 'raw remote page',
  '/index.remote.html.br': 'brotli remote page',
  '/assets/style-1.css': 'body{}',
};
const assets = {
  async fetch(request: Request) {
    const body = STATIC[new URL(request.url).pathname];
    if (body === undefined) return new Response('nope', { status: 404 });
    if (request.headers.get('If-None-Match') === '"e"') return new Response(null, { status: 304, headers: { ETag: '"e"' } });
    const type = request.url.endsWith('.css') ? 'text/css' : 'application/octet-stream';
    return new Response(body, { headers: { ETag: '"e"', 'Content-Length': String(body.length), 'Content-Type': type } });
  },
};

async function fetchPath(path: string, headers: Record<string, string> = {}, method = 'GET') {
  const { calls, env } = bucket();
  const request = new Request(`${ORIGIN}${path}`, { method, headers });
  const response = await (worker.fetch as unknown as (request: Request, env: unknown) => Promise<Response>)(request, env);
  const body = new Uint8Array(await response.arrayBuffer());
  return { response, body, calls };
}

test('a build file goes out as its quality-11 .br to a browser that takes br', async () => {
  for (const accept of ['gzip, deflate, br, zstd', 'br', 'BR;q=0.5']) {
    const { response, body } = await fetchPath('/assets/app-1.wasm', { 'Accept-Encoding': accept });
    assert.equal(response.status, 200, accept);
    assert.equal(response.headers.get('Content-Encoding'), 'br', accept);
    assert.equal(response.headers.get('Content-Type'), 'application/wasm', accept);
    assert.equal(response.headers.get('Cache-Control'), 'public, max-age=31536000, immutable', accept);
    assert.equal(response.headers.get('Vary'), 'Accept-Encoding', accept);
    assert.equal(response.headers.get('Cross-Origin-Embedder-Policy'), 'require-corp', accept);
    assert.equal(new TextDecoder().decode(body), 'brotli wasm', accept);
  }
});

test('the page goes out as its .br, and never transformed', async () => {
  const { response, body } = await fetchPath('/', { 'Accept-Encoding': 'gzip, br' });
  assert.equal(response.headers.get('Content-Encoding'), 'br');
  assert.equal(response.headers.get('Content-Type'), 'text/html; charset=utf-8');
  assert.equal(response.headers.get('Cache-Control'), 'private, no-cache, no-transform');
  assert.equal(response.headers.get('Cross-Origin-Opener-Policy'), 'same-origin');
  assert.equal(new TextDecoder().decode(body), 'brotli page');
  const plain = await fetchPath('/', { 'Accept-Encoding': 'gzip' });
  assert.equal(plain.response.headers.get('Cache-Control'), 'private, no-cache, no-transform');
  assert.equal(new TextDecoder().decode(plain.body), 'raw page');
});

test('a browser without br gets the file itself', async () => {
  for (const accept of ['gzip, zstd', 'br;q=0', '']) {
    const { response, body } = await fetchPath('/assets/app-1.wasm', accept ? { 'Accept-Encoding': accept } : {});
    assert.equal(response.headers.get('Content-Encoding'), null, accept);
    assert.equal(response.headers.get('Content-Type'), 'application/wasm', accept);
    assert.equal(new TextDecoder().decode(body), 'raw wasm', accept);
  }
});

test('a file with no .br goes out as itself; extensions revalidate', async () => {
  const { response, body } = await fetchPath('/duckdb-ext/v1/wasm_eh/parquet.duckdb_extension.wasm', { 'Accept-Encoding': 'br' });
  assert.equal(response.headers.get('Content-Encoding'), null);
  assert.equal(response.headers.get('Cache-Control'), 'no-cache');
  assert.equal(new TextDecoder().decode(body), 'raw extension');
});

test('a revalidation of the .br is a 304', async () => {
  const { response } = await fetchPath('/assets/app-1.wasm', { 'Accept-Encoding': 'br', 'If-None-Match': '"e"' });
  assert.equal(response.status, 304);
  assert.equal(response.headers.get('Content-Encoding'), 'br');
});

test('an oversize asset comes from R2 whole, as wasm, cached for good', async () => {
  const { response, body, calls } = await fetchPath('/assets/big-abc123.wasm', { 'Accept-Encoding': 'gzip' });
  assert.equal(response.status, 200);
  assert.equal(response.headers.get('Content-Type'), 'application/wasm');
  assert.equal(response.headers.get('Content-Length'), String(SIZE));
  assert.equal(response.headers.get('Cache-Control'), 'public, max-age=31536000, immutable');
  assert.equal(response.headers.get('Cross-Origin-Embedder-Policy'), 'require-corp');
  assert.deepEqual([...body], [...DATA]);
  assert.deepEqual(calls, { get: 1, head: 0 });
  const head = await fetchPath('/assets/big-abc123.wasm', { 'Accept-Encoding': 'gzip' }, 'HEAD');
  assert.equal(head.response.status, 200);
  assert.equal(head.response.headers.get('Content-Length'), String(SIZE));
  assert.equal(head.body.length, 0);
  assert.deepEqual(head.calls, { get: 0, head: 1 });
});

test('/data/* is a 404 that never reads the bucket', async () => {
  for (const path of ['/data/asteroids.parquet', '/data/assets/big-abc123.wasm', '/data/assets%2Fbig-abc123.wasm']) {
    const { response, calls } = await fetchPath(path);
    assert.equal(response.status, 404, path);
    assert.deepEqual(calls, { get: 0, head: 0 }, path);
  }
});

test('a write to the build is refused', async () => {
  const { response, calls } = await fetchPath('/assets/big-abc123.wasm', {}, 'POST');
  assert.equal(response.status, 405);
  assert.deepEqual(calls, { get: 0, head: 0 });
});

test('a path no asset matched is a 404, never index.html', async () => {
  for (const path of ['/duckdb-ext/v1.4.3/wasm_eh/excel.duckdb_extension.wasm', '/nope', '/assets/missing-1.wasm']) {
    const { response } = await fetchPath(path);
    assert.equal(response.status, 404, path);
    assert.equal(response.headers.get('Content-Type'), 'text/plain; charset=utf-8', path);
  }
});

test('a build file of a type the Worker does not know keeps its own type', async () => {
  const { response } = await fetchPath('/assets/style-1.css', { 'Accept-Encoding': 'br' });
  assert.equal(response.headers.get('Content-Type'), 'text/css');
  assert.equal(response.headers.get('Cross-Origin-Embedder-Policy'), 'require-corp');
});

// The switch (src/switch.ts): two endpoints, a cookie, and the page in its state.

/** What a browser sends with a form's POST from Tycho's own page. */
const FROM_PAGE = { 'Sec-Fetch-Site': 'same-origin', 'Sec-Fetch-Mode': 'navigate', 'Sec-Fetch-Dest': 'document', Origin: ORIGIN };
const ON_COOKIE = '__Host-tycho-remote=on';

test('each endpoint, posted from the page, sets or clears the cookie and sends the page', async () => {
  for (const [path, cookie] of [
    ['/remote/on', `__Host-tycho-remote=on; Path=/; Max-Age=${400 * 24 * 60 * 60}; HttpOnly; SameSite=Strict; Secure`],
    ['/remote/off', '__Host-tycho-remote=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict; Secure'],
  ] as const) {
    const { response, calls } = await fetchPath(path, FROM_PAGE, 'POST');
    assert.equal(response.status, 303, path);
    assert.equal(response.headers.get('Location'), '/', path);
    assert.equal(response.headers.get('Set-Cookie'), cookie, path);
    assert.equal(response.headers.get('Cache-Control'), 'no-store', path);
    assert.equal(response.headers.get('Cross-Origin-Opener-Policy'), 'same-origin', path);
    assert.deepEqual(calls, { get: 0, head: 0 }, path);
  }
  // A browser may leave Origin out; Sec-Fetch-Site still says where it came from.
  const { Origin: _, ...noOrigin } = FROM_PAGE;
  assert.equal((await fetchPath('/remote/on', noOrigin, 'POST')).response.status, 303);
});

test('a GET or another method on an endpoint is refused, nothing set', async () => {
  for (const path of ['/remote/on', '/remote/off']) {
    for (const method of ['GET', 'HEAD', 'PUT', 'DELETE']) {
      const { response } = await fetchPath(path, FROM_PAGE, method);
      assert.equal(response.status, 405, `${method} ${path}`);
      assert.equal(response.headers.get('Allow'), 'POST', `${method} ${path}`);
      assert.equal(response.headers.get('Set-Cookie'), null, `${method} ${path}`);
    }
  }
});

test("a request from another site, or that isn't a form's press, is refused, nothing set", async () => {
  const cases: [string, Record<string, string>][] = [
    ['another site', { ...FROM_PAGE, 'Sec-Fetch-Site': 'cross-site', Origin: 'https://evil.example' }],
    ['a sibling subdomain', { ...FROM_PAGE, 'Sec-Fetch-Site': 'same-site', Origin: 'https://kirkwood.example' }],
    ['typed or bookmarked', { ...FROM_PAGE, 'Sec-Fetch-Site': 'none' }],
    ['no Sec-Fetch-Site', { 'Sec-Fetch-Mode': 'navigate', 'Sec-Fetch-Dest': 'document', Origin: ORIGIN }],
    ['another Origin', { ...FROM_PAGE, Origin: 'https://evil.example' }],
    ['an opaque Origin', { ...FROM_PAGE, Origin: 'null' }],
    ["the page's fetch", { ...FROM_PAGE, 'Sec-Fetch-Mode': 'cors', 'Sec-Fetch-Dest': 'empty' }],
    ['a form in a frame', { ...FROM_PAGE, 'Sec-Fetch-Dest': 'iframe' }],
  ];
  for (const path of ['/remote/on', '/remote/off']) {
    for (const [name, headers] of cases) {
      const { response } = await fetchPath(path, headers, 'POST');
      assert.equal(response.status, 403, `${name}, ${path}`);
      assert.equal(response.headers.get('Set-Cookie'), null, `${name}, ${path}`);
      assert.equal(response.headers.get('Location'), null, `${name}, ${path}`);
    }
  }
});

test('the page is served marked remote with the cookie, strict without it', async () => {
  for (const path of ['/', '/index.html']) {
    const remote = await fetchPath(path, { 'Accept-Encoding': 'br', Cookie: `theme=dark; ${ON_COOKIE}` });
    assert.equal(new TextDecoder().decode(remote.body), 'brotli remote page', path);
    assert.equal(remote.response.headers.get('Content-Encoding'), 'br', path);
    assert.equal(remote.response.headers.get('Content-Type'), 'text/html; charset=utf-8', path);
    assert.equal(remote.response.headers.get('Cache-Control'), 'private, no-cache, no-transform', path);
    assert.equal(remote.response.headers.get('Vary'), 'Accept-Encoding, Cookie', path);
    const plain = await fetchPath(path, { 'Accept-Encoding': 'gzip', Cookie: ON_COOKIE });
    assert.equal(new TextDecoder().decode(plain.body), 'raw remote page', path);
    const strict = await fetchPath(path, { 'Accept-Encoding': 'br' });
    assert.equal(new TextDecoder().decode(strict.body), 'brotli page', path);
    assert.equal(strict.response.headers.get('Vary'), 'Accept-Encoding, Cookie', path);
    const strictPlain = await fetchPath(path, { 'Accept-Encoding': 'gzip' });
    assert.equal(new TextDecoder().decode(strictPlain.body), 'raw page', path);
  }
});

test('a cookie of any other name or value is read as strict', async () => {
  for (const cookie of [
    'tycho-remote=on',
    '__Host-tycho-remote=1',
    '__Host-tycho-remote=ON',
    '__Host-tycho-remote=',
    '__Host-tycho-remote',
    '__Host-tycho-remote-x=on',
    'x__Host-tycho-remote=on',
    '__Secure-tycho-remote=on',
    '__Host-tycho-remote=on2',
  ]) {
    const { body } = await fetchPath('/', { 'Accept-Encoding': 'br', Cookie: cookie });
    assert.equal(new TextDecoder().decode(body), 'brotli page', cookie);
  }
});

test("the page's copy marked remote is never served at its own path", async () => {
  for (const path of ['/index.remote.html', '/index.remote.html.br']) {
    for (const cookie of [{}, { Cookie: ON_COOKIE }] as Record<string, string>[]) {
      const { response } = await fetchPath(path, { 'Accept-Encoding': 'br', ...cookie });
      assert.equal(response.status, 404, path);
    }
  }
});

test('every other path is still a 404: nothing in the Worker fetches for a visitor', async () => {
  for (const path of ['/remote', '/remote/', '/remote/on/', '/remote/toggle', '/remote/ON', '/nope']) {
    for (const method of ['GET', 'POST']) {
      const { response, calls } = await fetchPath(path, FROM_PAGE, method);
      assert.equal(response.status, 404, `${method} ${path}`);
      assert.equal(response.headers.get('Set-Cookie'), null, `${method} ${path}`);
      assert.deepEqual(calls, { get: 0, head: 0 }, `${method} ${path}`);
    }
  }
});

// The connection policy and the headers beside it, on every answer
// (`src/policy.ts`; docs/hosting.md, "Headers on every answer").

test("every answer carries its policy and the headers beside it: the page its state's, everything else the rest's", async () => {
  const cases: [string, string, Record<string, string>, string, string][] = [
    ['the strict page', '/', { 'Accept-Encoding': 'br' }, 'GET', pagePolicy('strict')],
    ['the strict page as itself', '/index.html', { 'Accept-Encoding': 'gzip' }, 'GET', pagePolicy('strict')],
    ['the strict page revalidated', '/', { 'Accept-Encoding': 'br', 'If-None-Match': '"e"' }, 'GET', pagePolicy('strict')],
    ['the strict page, HEAD', '/', { 'Accept-Encoding': 'br' }, 'HEAD', pagePolicy('strict')],
    ['the remote page', '/', { 'Accept-Encoding': 'br', Cookie: ON_COOKIE }, 'GET', pagePolicy('remote')],
    ['the remote page as itself', '/', { 'Accept-Encoding': 'gzip', Cookie: ON_COOKIE }, 'GET', pagePolicy('remote')],
    ['a build file as .br', '/assets/app-1.wasm', { 'Accept-Encoding': 'br' }, 'GET', REST_POLICY],
    ['a build file as itself', '/assets/app-1.wasm', { 'Accept-Encoding': 'gzip' }, 'GET', REST_POLICY],
    ['a build file with the cookie', '/assets/app-1.wasm', { 'Accept-Encoding': 'br', Cookie: ON_COOKIE }, 'GET', REST_POLICY],
    ['a revalidation', '/assets/app-1.wasm', { 'Accept-Encoding': 'br', 'If-None-Match': '"e"' }, 'GET', REST_POLICY],
    ['a type the Worker does not know', '/assets/style-1.css', {}, 'GET', REST_POLICY],
    ['an extension', '/duckdb-ext/v1/wasm_eh/parquet.duckdb_extension.wasm', { 'Accept-Encoding': 'br' }, 'GET', REST_POLICY],
    ['an R2 bundle', '/assets/big-abc123.wasm', {}, 'GET', REST_POLICY],
    ['an R2 HEAD', '/assets/big-abc123.wasm', {}, 'HEAD', REST_POLICY],
    ['a 404', '/nope', {}, 'GET', REST_POLICY],
    ["the marked copy's 404", '/index.remote.html', { Cookie: ON_COOKIE }, 'GET', REST_POLICY],
    ['a 405', '/assets/app-1.wasm', {}, 'POST', REST_POLICY],
    ["the switch's 303", '/remote/on', FROM_PAGE, 'POST', REST_POLICY],
    ["the switch's 403", '/remote/on', { ...FROM_PAGE, 'Sec-Fetch-Site': 'cross-site' }, 'POST', REST_POLICY],
    ["the switch's 405", '/remote/off', FROM_PAGE, 'GET', REST_POLICY],
  ];
  for (const [name, path, headers, method, policy] of cases) {
    const { response } = await fetchPath(path, headers, method);
    assert.equal(response.headers.get('Content-Security-Policy'), policy, `${name}: the policy`);
    assert.equal(response.headers.get('Content-Security-Policy-Report-Only'), null, `${name}: nothing report-only`);
    for (const [header, value] of Object.entries(BESIDE)) assert.equal(response.headers.get(header), value, `${name}: ${header}`);
  }
});

test('the page is kept by the browser alone, never a shared cache', async () => {
  for (const cookie of [{}, { Cookie: ON_COOKIE }] as Record<string, string>[]) {
    for (const accept of ['br', 'gzip']) {
      const { response } = await fetchPath('/', { 'Accept-Encoding': accept, ...cookie });
      assert.match(response.headers.get('Cache-Control') ?? '', /^private,/, `${accept} ${JSON.stringify(cookie)}`);
    }
  }
  // Build files stay shared: their names are their bytes.
  const { response } = await fetchPath('/assets/app-1.wasm', { 'Accept-Encoding': 'br' });
  assert.equal(response.headers.get('Cache-Control'), 'public, max-age=31536000, immutable');
});
