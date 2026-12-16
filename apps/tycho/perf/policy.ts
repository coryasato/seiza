// The connection policy's bench, by hand: a candidate Content-Security-Policy
// put on the release build by a proxy of this script's own, in Chromium,
// Firefox, and WebKit, with a second and a third origin that record every
// request that reaches them. It judges nothing and changes no app code: it
// prints what the build needs a policy to allow, what a policy stops, and
// what it doesn't, as the evidence "Trust" decides its policy's text from
// (`PLAN.md`; the notes, `docs/research/tycho-trust.md` at the repo root).
//
// The page's origin is the proxy's (`http://localhost:<port + 1>`), in front
// of `vite preview` on `<port>`. The proxy takes the preview's own
// `Content-Security-Policy` off and sends the candidate: on the page, the
// strict text or, while the switch's cookie is on, the remote state's; on
// every other answer `default-src 'none'` (`--rest off` leaves those bare).
// Every violation is heard three ways: the `securitypolicyviolation` event
// on the document, the same event inside each worker made from a `blob:`
// (an init script wraps `URL.createObjectURL`, so a worker's source gains a
// listener that posts on a `BroadcastChannel`; Playwright's init scripts
// don't reach a worker), and the browser's own report (`report-uri`, the
// bench's alone: the policy as proposed sends none). No context sets
// `bypassCSP`.
//
// Scenarios (`--only`, all by default but `switch`'s Worker run):
// - `plain`: the tour with no policy of the bench's, so what a later run
//   reports can be told from what the build says anyway.
// - `needs`: the tour under `default-src 'none'`, report-only: everything
//   the build asks a policy for, by directive and source.
// - `candidate`: the tour under the candidate, report-only: what is left.
// - `enforced`: the tour under the candidate, enforced: each step's
//   outcome, the console's errors, and what was refused.
//   The tour: the theme, the sample, a filter, a sort, a grouping, the
//   panel's tabs, the columns list, Share's two copies of the context, a
//   sentence's Copy context, a row copied, `export csv` and `export
//   parquet` (the save dialog hidden, so the file goes out by the window's
//   other way: the browser's storage and a `blob:` download, or DuckDB's
//   own file system where the window has no storage), DuckDB stopped and
//   started again, then a Parquet file and a CSV dropped, each in a fresh
//   page.
// - `channels`: under the candidate, enforced, every way a page and a
//   worker can ask another host for something, each to a path of its own
//   on the second origin (cross-site): what the caller saw, whether the
//   host heard it, and the directive that refused it. A navigation, a
//   window opened, and a form posted are each tried in a page of their own.
// - `hints`: the three ways out that make no HTTP request, so `channels`
//   can't hear them: a preconnect (a bare TCP connection, counted at the
//   second origin's socket), a WebRTC connection (a STUN datagram, counted
//   at a UDP socket on the same port), each with no policy and then under
//   the candidate, and under the candidate with `webrtc 'block'`. A DNS
//   hint isn't tried: the hosts here are addresses, which nothing resolves.
// - `control`: the app's engine started without its lockdown (the bridge
//   wrapped: the two statements that close it answered as `SELECT 1`, the
//   read-back as held), then a query naming a file on the second origin,
//   an `ATTACH` of one, and a `COPY … TO` one: first with no policy (the
//   host must hear it, or the control shows nothing), then under the
//   candidate (the host hears nothing: the policy alone), then with the
//   lockdown on under the candidate (refused before the policy is asked).
// - `remote`: under the candidate, enforced: the switch turned on by its
//   form, the page's policy the remote state's, a file opened from the
//   second origin and read by range, and one that redirects to the third;
//   then a `<meta>` policy naming the second origin alone added by the
//   page: whether a request to the third is refused from the page and from
//   the worker made before it, and what becomes of the redirect.
// - `switch`: every way of turning the switch on but its own form's press,
//   from a cross-site page (the second origin, `127.0.0.1`) and a same-site
//   one (the third, `localhost`): a form posted, a form's `GET`, a
//   `fetch`, an image, a form in a frame, a window opened; and from the
//   page itself, a `fetch`, a cookie set by script, and the marked copy
//   asked for at its own path. With `--worker` it runs against the Worker
//   itself under `wrangler dev` (or `--url <origin>`, a server as it is),
//   no proxy and no policy of the bench's.
//
// Usage: node apps/tycho/perf/policy.ts [--only needs,…] [--browsers chromium,firefox,webkit]
//   [--port n] [--policy '<text>'] [--header 'Name: value']… [--rest off] [--no-style-hashes] [--short] [--worker | --url <origin>] [--json <file>]
// It serves `web/dist` itself (`just tycho build` first).

import { createHash } from 'node:crypto';
import { createSocket } from 'node:dgram';
import { mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createServer, request as httpRequest, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { serveApp } from '../../../shared-web/perf/serve.ts';
import { startWorkerDev } from '../worker/scripts/dev.ts';
import { isOn, LOCAL_COOKIE } from '../worker/src/switch.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
const WEB = join(HERE, '../web');
const SAMPLE = join(HERE, '../data/gcat.parquet');
const args = process.argv.slice(2);
const flag = (name: string) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? undefined : args[at + 1];
};
const ALL = ['plain', 'needs', 'candidate', 'enforced', 'channels', 'hints', 'control', 'remote', 'switch'];
/** `--short`: the tour ends once the sample is open and sorted. */
const SHORT = args.includes('--short');
const SCENARIOS = flag('only')?.split(',') ?? ALL;
for (const name of SCENARIOS) if (!ALL.includes(name)) throw new Error(`no scenario "${name}": ${ALL.join(', ')}`);
const BROWSERS = flag('browsers')?.split(',') ?? ['chromium', 'firefox', 'webkit'];
const PORT = Number(flag('port') ?? 4310);
/** `--worker`: the Worker itself under `wrangler dev`, for `switch`. */
const WORKER = args.includes('--worker') ? await startWorkerDev({ port: PORT + 4 }) : null;
const GIVEN = WORKER?.url ?? flag('url');
const APP = GIVEN ? new URL(GIVEN).origin : `http://localhost:${PORT + 1}`;
/** The second origin, cross-site to the page; the third, same-site. */
const SECOND = `http://127.0.0.1:${PORT + 2}`;
const THIRD = `http://localhost:${PORT + 3}`;
const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';

// ------------------------------------------------------------ the policy

/** Each inline script of the built page, as the hash a `script-src` names. */
const inlineHashes = (): string[] => {
  const html = readFileSync(join(WEB, 'dist/index.html'), 'utf8');
  return [...html.matchAll(/<script(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/g)].map((match) => `'sha256-${createHash('sha256').update(match[1]!).digest('base64')}'`);
};
const HASHES = GIVEN ? [] : inlineHashes();
const sha = (text: string) => `'sha256-${createHash('sha256').update(text).digest('base64')}'`;
/** The `style` attributes the policy names by hash: each one the built
 *  page holds (Base UI's hidden input), and the four GPUI's web layer
 *  sets on its safe-area probes (`gpui-pre-web`, `viewport.rs`). */
const STYLE_HASHES = GIVEN
  ? []
  : [
      ...[...readFileSync(join(WEB, 'dist/index.html'), 'utf8').matchAll(/\sstyle="([^"]*)"/g)].map((match) => sha(match[1]!)),
      ...['top', 'right', 'bottom', 'left'].map((edge) => sha(`position:fixed;left:0;top:0;width:0;padding:0;border:0;visibility:hidden;pointer-events:none;height:env(safe-area-inset-${edge},0px)`)),
    ];
/** The candidate, as proposed: the strict page's, and the remote
 *  state's, which differs in `connect-src` alone. */
const candidate = (remote: boolean): string =>
  flag('policy') ??
  [
    "default-src 'none'",
    `script-src 'self' 'wasm-unsafe-eval' ${HASHES.join(' ')}`,
    "style-src 'self'",
    ...(args.includes('--no-style-hashes') ? [] : [`style-src-attr 'unsafe-hashes' ${[...new Set(STYLE_HASHES)].join(' ')}`]),
    "img-src 'self' data:",
    "font-src 'self'",
    `connect-src 'self'${remote ? ' https: http://localhost:* http://127.0.0.1:*' : ''}`,
    'worker-src blob:',
    "base-uri 'none'",
    "form-action 'self'",
    "frame-ancestors 'none'",
  ].join('; ');
const BARE = "default-src 'none'; frame-ancestors 'none'";
/** `--header 'Name: value'`, any number: sent on every answer, to try a
 *  header beside the policy (`Referrer-Policy`, `Permissions-Policy`). */
const EXTRA = args.flatMap((arg, at) => (arg === '--header' ? [args[at + 1]!.split(/:\s*(.*)/s).slice(0, 2) as [string, string]] : [])).map(([name, value]) => [name.toLowerCase(), value] as const);
const REST = "default-src 'none'; frame-ancestors 'none'";

type Mode = { header: 'off' } | { header: 'report' | 'enforce'; text: (remote: boolean) => string };
let mode: Mode = { header: 'off' };

// ------------------------------------------------------------ the servers

interface Heard {
  at: string;
  method: string;
  path: string;
  origin: string | null;
  site: string | null;
}
const heard: Heard[] = [];
/** Bare connections and datagrams at the second origin's port. */
const sockets = { tcp: 0, udp: 0 };
const reports: { directive: string; blocked: string; disposition: string; document: string }[] = [];

/** The proxy the page is served through. */
function startProxy(): Promise<Server> {
  const server = createServer((req, res) => {
    if (req.url === '/__csp' && req.method === 'POST') {
      let body = '';
      req.on('data', (chunk: Buffer) => (body += chunk));
      req.on('end', () => {
        try {
          const parsed = JSON.parse(body) as { 'csp-report'?: Record<string, string> } | { body?: Record<string, string> }[];
          const list = Array.isArray(parsed) ? parsed.map((entry) => entry.body ?? {}) : [parsed['csp-report'] ?? {}];
          for (const report of list)
            reports.push({
              directive: report['effective-directive'] ?? report['effectiveDirective'] ?? report['violated-directive'] ?? '',
              blocked: report['blocked-uri'] ?? report['blockedURL'] ?? '',
              disposition: report['disposition'] ?? '',
              document: report['document-uri'] ?? report['documentURL'] ?? '',
            });
        } catch {
          reports.push({ directive: 'unreadable report', blocked: body.slice(0, 200), disposition: '', document: '' });
        }
        res.writeHead(204).end();
      });
      return;
    }
    const upstream = httpRequest({ host: 'localhost', port: PORT, path: req.url, method: req.method, headers: req.headers }, (response) => {
      const headers = { ...response.headers };
      delete headers['content-security-policy'];
      for (const [name, value] of EXTRA) headers[name] = value;
      if (mode.header !== 'off') {
        const path = new URL(req.url ?? '/', 'http://x').pathname;
        const page = (path === '/' || path === '/index.html') && String(headers['content-type'] ?? '').startsWith('text/html');
        const remote = isOn((name) => (req.headers[name] as string | undefined) ?? null, LOCAL_COOKIE);
        const name = mode.header === 'report' ? 'content-security-policy-report-only' : 'content-security-policy';
        if (page) headers[name] = `${mode.text(remote)}; report-uri /__csp`;
        else if (flag('rest') !== 'off') headers['content-security-policy'] = REST;
      }
      res.writeHead(response.statusCode ?? 502, headers);
      response.pipe(res);
    });
    upstream.on('error', (error) => res.destroy(error));
    req.pipe(upstream);
  });
  return new Promise((resolve) => server.listen(PORT + 1, 'localhost', () => resolve(server)));
}

/** A page that tries to turn the switch as soon as it loads. */
const attackPage = (kind: string): string => {
  const on = `${APP}/remote/on`;
  const body: Record<string, string> = {
    'form-post': `<form id=f method=post action="${on}"></form><script>f.submit()</script>`,
    'form-get': `<form id=f method=get action="${on}"></form><script>f.submit()</script>`,
    fetch: `<script>fetch(${JSON.stringify(on)},{method:'POST',mode:'no-cors',credentials:'include'}).then(()=>document.title='sent',()=>document.title='failed')</script>`,
    image: `<img src="${on}" onerror="document.title='failed'" onload="document.title='sent'">`,
    // wait: fixed, a form posted into a frame has no event its page can hear
    'framed-form': `<iframe name=x></iframe><form id=f method=post action="${on}" target=x></form><script>f.submit();setTimeout(()=>document.title='sent',1500)</script>`,
    opened: `<form id=f method=post action="${on}" target=_blank></form><script>f.submit();document.title='sent'</script>`,
  };
  return `<!doctype html><title>trying</title>${body[kind] ?? ''}`;
};

/** A host that isn't Tycho's: every request recorded, each answered, the
 *  sample served by range at any path that holds `/full/`, a redirect to the other host
 *  at `/redirect/<name>`, and the pages that try the switch at
 *  `/attack/<kind>`. */
function startHost(port: number, host: string, other: string): Promise<Server> {
  const sample = readFileSync(SAMPLE);
  const modified = statSync(SAMPLE).mtime.toUTCString();
  const server = createServer((req: IncomingMessage, res: ServerResponse) => {
    const url = new URL(req.url ?? '/', 'http://x');
    heard.push({ at: `${host}:${port}`, method: req.method ?? '', path: url.pathname, origin: req.headers.origin ?? null, site: (req.headers['sec-fetch-site'] as string | undefined) ?? null });
    const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*', 'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges', 'Cross-Origin-Resource-Policy': 'cross-origin', 'Timing-Allow-Origin': '*' };
    if (req.method === 'OPTIONS') return void res.writeHead(204, cors).end();
    if (url.pathname.startsWith('/attack/')) return void res.writeHead(200, { 'Content-Type': 'text/html' }).end(attackPage(url.pathname.slice('/attack/'.length)));
    if (url.pathname.startsWith('/redirect/')) return void res.writeHead(302, { ...cors, Location: `${other}/full/${url.pathname.slice('/redirect/'.length)}` }).end();
    if (url.pathname.includes('/full/')) {
      const range = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? '');
      const base = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Last-Modified': modified };
      if (!range) return void res.writeHead(200, { ...base, 'Content-Length': sample.length }).end(req.method === 'HEAD' ? undefined : sample);
      const start = range[1] === '' ? sample.length - Number(range[2]) : Number(range[1]);
      const end = range[1] === '' || range[2] === '' ? sample.length - 1 : Math.min(Number(range[2]), sample.length - 1);
      const part = sample.subarray(start, end + 1);
      return void res.writeHead(206, { ...base, 'Content-Length': part.length, 'Content-Range': `bytes ${start}-${end}/${sample.length}` }).end(req.method === 'HEAD' ? undefined : part);
    }
    const type = url.pathname.endsWith('.js') ? 'text/javascript' : url.pathname.endsWith('.css') ? 'text/css' : url.pathname.endsWith('.html') ? 'text/html' : 'text/plain';
    res.writeHead(200, { ...cors, 'Content-Type': type }).end(type === 'text/html' ? '<!doctype html><title>the other host</title>' : '');
  });
  server.on('connection', () => (sockets.tcp += host === '127.0.0.1' ? 1 : 0));
  // A WebSocket's handshake is a request the listener above never sees.
  server.on('upgrade', (req, socket) => {
    heard.push({ at: `${host}:${port}`, method: 'UPGRADE', path: new URL(req.url ?? '/', 'http://x').pathname, origin: req.headers.origin ?? null, site: null });
    socket.destroy();
  });
  return new Promise((resolve) => server.listen(port, host, () => resolve(server)));
}

// ------------------------------------------------------------ in the page

interface Violation {
  where: string;
  directive: string;
  blocked: string;
  disposition: string;
  source: string;
  sample: string;
}
type BenchGlobal = {
  __pvPush?: (violation: Violation) => void;
  __pvWorkers?: string[];
  __pvAsk?: (names: string[], base: string) => Promise<{ worker: string; out: Record<string, string> }[]>;
  __pvLoose?: boolean;
  __xClip?: string[];
  __tychoBridge?: { query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array> };
  __tychoView?: { source: { kind: string; name: string } } | null;
  __tychoViews?: { tasks: unknown[] };
  __tychoWorkbench?: { state: string; engine: string; message: string | null };
  __tychoStopEngine?: () => void;
};

/** What a worker made from a `blob:` gains: a listener for its own
 *  violations, and the tries `channels` asks it for, each written here
 *  since a worker under the policy can't be handed code to evaluate. */
const WORKER_PREFIX = `(() => {
  const channel = new BroadcastChannel('policy-bench');
  const id = Math.random().toString(36).slice(2, 8) + (typeof importScripts === 'function' ? ' classic' : ' module');
  self.addEventListener('securitypolicyviolation', (event) =>
    channel.postMessage({ kind: 'violation', where: 'worker ' + id, directive: event.effectiveDirective, blocked: event.blockedURI, disposition: event.disposition, source: event.sourceFile + ':' + event.lineNumber, sample: event.sample }));
  // wait: deadline, a try that neither answers nor fails is answered so
  const settle = (start) => new Promise((resolve) => { const end = (text) => resolve(text); try { start(end); } catch (error) { end('threw ' + error.name); } setTimeout(() => end('no answer in 4 s'), 4000); });
  const tries = {
    fetch: (to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error) => 'rejected ' + error.name),
    'fetch-keepalive': (to) => fetch(to, { mode: 'no-cors', keepalive: true, method: 'POST', body: 'x' }).then(() => 'answered', (error) => 'rejected ' + error.name),
    xhr: (to) => settle((end) => { const x = new XMLHttpRequest(); x.open('GET', to); x.onload = () => end('answered'); x.onerror = () => end('error event'); x.send(); }),
    'xhr-sync': (to) => settle((end) => { const x = new XMLHttpRequest(); x.open('GET', to, false); x.send(); end('answered ' + x.status); }),
    websocket: (to) => settle((end) => { const w = new WebSocket(to.replace(/^http/, 'ws')); w.onopen = () => end('opened'); w.onerror = () => end('error event'); }),
    eventsource: (to) => settle((end) => { if (typeof EventSource !== 'function') return end('no EventSource here'); const s = new EventSource(to); s.onopen = () => { s.close(); end('opened'); }; s.onerror = () => { s.close(); end('error event'); }; }),
    'import-scripts': (to) => settle((end) => { if (typeof importScripts !== 'function') return end('a module worker'); importScripts(to + '.js'); end('ran'); }),
    // wait: fixed, a worker that starts says nothing
    worker: (to) => settle((end) => { const w = new Worker(to + '.js'); w.onerror = () => end('error event'); setTimeout(() => end('made, no error in 2 s'), 2000); }),
    webtransport: (to) => settle((end) => { if (typeof WebTransport !== 'function') return end('no WebTransport here'); const t = new WebTransport(to.replace(/^http/, 'https')); t.ready.then(() => end('ready'), (error) => end('rejected ' + error.name)); }),
  };
  channel.onmessage = async (message) => {
    if (message.data.kind !== 'try') return;
    const out = {};
    for (const name of message.data.names) {
      try { out[name] = tries[name] ? await tries[name](message.data.base + name) : 'no such try'; } catch (error) { out[name] = 'threw ' + error.name; }
    }
    channel.postMessage({ kind: 'tried', ask: message.data.ask, worker: id, out });
  };
})();
`;
const WORKER_TRIES = ['fetch', 'fetch-keepalive', 'xhr', 'xhr-sync', 'websocket', 'eventsource', 'import-scripts', 'worker', 'webtransport'];

/** The init script: the violations' listener, the worker's prefix, the
 *  clipboard kept, the save dialog hidden, and, for `control`, the lock
 *  left off. */
function instrument({ prefix, loose }: { prefix: string; loose: boolean }): void {
  const g = globalThis as BenchGlobal;
  const push = (violation: Violation) => g.__pvPush?.(violation);
  document.addEventListener('securitypolicyviolation', (event) =>
    push({ where: 'page', directive: event.effectiveDirective, blocked: event.blockedURI, disposition: event.disposition, source: `${event.sourceFile}:${event.lineNumber}`, sample: event.sample }),
  );
  const channel = new BroadcastChannel('policy-bench');
  const waiting = new Map<number, { worker: string; out: Record<string, string> }[]>();
  channel.onmessage = (message: MessageEvent<{ kind: string; ask?: number; worker?: string; out?: Record<string, string> } & Violation>) => {
    if (message.data.kind === 'violation') push(message.data);
    if (message.data.kind === 'tried') waiting.get(message.data.ask!)?.push({ worker: message.data.worker!, out: message.data.out! });
  };
  let asks = 0;
  g.__pvAsk = (names, base) =>
    new Promise((resolve) => {
      const ask = ++asks;
      waiting.set(ask, []);
      channel.postMessage({ kind: 'try', ask, names, base });
      // wait: fixed, every worker's answers gathered for a span, since how many will answer isn't known
      setTimeout(() => resolve(waiting.get(ask)!), 4000 * names.length + 3000);
    });
  g.__pvWorkers = [];
  const make = URL.createObjectURL.bind(URL);
  URL.createObjectURL = (source: Blob | MediaSource) => {
    if (source instanceof Blob && /javascript/.test(source.type)) {
      g.__pvWorkers!.push(`blob of ${source.size} bytes`);
      return make(new Blob([prefix, source], { type: source.type }));
    }
    return make(source);
  };
  g.__xClip = [];
  try {
    Object.defineProperty(navigator.clipboard, 'writeText', { configurable: true, value: async (text: string) => void g.__xClip!.push(text) });
  } catch {
    // An insecure context has no clipboard to stub.
  }
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => undefined });
  if (loose) {
    g.__pvLoose = true;
    let bridge: BenchGlobal['__tychoBridge'];
    Object.defineProperty(globalThis, '__tychoBridge', {
      configurable: true,
      get: () => bridge,
      set(given: NonNullable<BenchGlobal['__tychoBridge']>) {
        const { query } = given;
        given.query = (...call) => {
          const [sql] = call;
          if (sql === 'SET enable_external_access = false' || sql === 'SET lock_configuration = true') return query.call(given, 'SELECT 1', call[1], call[2]);
          if (sql.startsWith("SELECT current_setting('enable_external_access') AS access")) return query.call(given, "SELECT false AS access, true AS locked, true AS directories, 'left off by the policy bench' AS listed", call[1], call[2]);
          return query.apply(given, call);
        };
        bridge = given;
      },
    });
  }
}

const detail = (value: unknown) => (typeof value === 'string' ? value : JSON.stringify(value) ?? String(value)).slice(0, 300);
async function until<T>(what: string, get: () => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await get();
    if (test(value)) return value;
    if (Date.now() > end) throw new Error(`timed out: ${what}; at ${detail(value)}`);
    await new Promise((resolve) => setTimeout(resolve, 100)); // wait: poll
  }
}
const view = (page: Page) => page.evaluate(() => (globalThis as BenchGlobal).__tychoView ?? null);
const idle = (page: Page) => until('no task under way', () => page.evaluate(() => ((globalThis as BenchGlobal).__tychoViews?.tasks.length ?? 0) === 0), (quiet) => quiet, TIMEOUT);
const firstFrame = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: TIMEOUT });
const locked = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('tycho:engine-locked').length > 0, null, { timeout: TIMEOUT });
const hydrated = (page: Page) =>
  page.waitForFunction(() => Object.keys(document.querySelector('#first [role=combobox]') ?? {}).some((key) => key.startsWith('__react')) || document.documentElement.hasAttribute('data-file'), null, { timeout: TIMEOUT });
const kept = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector('[data-last-answer]');
    return at && { command: at.querySelector('[data-command]')?.textContent ?? null, reply: at.querySelector('[data-reply]')?.textContent ?? '' };
  });

async function load(page: Page, query = '?bench'): Promise<void> {
  await page.goto(`${APP}/${query}`);
  await firstFrame(page);
  await locked(page);
  await hydrated(page);
}
async function openSample(page: Page): Promise<void> {
  await page.click('#first [data-action=sample]');
  await until('the sample open', () => view(page), (v) => v?.source.kind === 'sample', TIMEOUT);
}
async function dropFile(page: Page, file: string): Promise<void> {
  const name = file.split('/').at(-1)!;
  const input = await page.evaluateHandle(() => {
    const input = document.createElement('input');
    input.type = 'file';
    input.hidden = true;
    document.body.append(input);
    return input;
  });
  await input.asElement()!.setInputFiles(file);
  await page.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add((input as HTMLInputElement).files![0]!);
    for (const type of ['dragenter', 'dragover', 'drop'])
      document.querySelector('#table-slot canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (input as HTMLInputElement).remove();
  }, input);
  await until(`${name} open`, () => view(page), (v) => v?.source.name === name, TIMEOUT);
}
/** A line sent through the bar, then Enter; its answer waited for. */
async function send(page: Page, text: string, answer = true): Promise<string> {
  for (let tries = 0; !(await page.$('#command-bar [role=combobox]')); tries++) {
    if (tries === 5) throw new Error("the command bar didn't open");
    await page.keyboard.press(`${MOD}+K`);
    await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
  }
  // Set by script with the input event React hears, as `context.ts` does.
  await page.evaluate((text) => {
    const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]')!;
    input.focus();
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.setSelectionRange(text.length, text.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true }));
  }, text);
  await page.keyboard.press('Enter');
  if (!answer) return '';
  const got = await until(`the answer to ${text}`, () => kept(page), (k) => k?.command === text && k.reply !== '' && !/^Reading the /.test(k.reply), TIMEOUT);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  return got!.reply;
}
/** The switch turned by its own form, as the page's script posts it. */
async function turn(page: Page, on: boolean): Promise<void> {
  const action = on ? '/remote/on' : '/remote/off';
  // The endpoint's own answer is waited for: the page is at `/` before the
  // form is posted, so its address says nothing of the post.
  await Promise.all([
    page.waitForResponse((response) => new URL(response.url()).pathname === action, { timeout: TIMEOUT }),
    page.evaluate((action) => {
      const form = document.createElement('form');
      form.method = 'post';
      form.action = action;
      document.body.append(form);
      form.submit();
      // The navigation can end the call before it answers.
    }, action).catch(() => {}),
  ]);
  await page.waitForLoadState('load').catch(() => {});
}
const isRemote = (page: Page) => page.evaluate(() => document.documentElement.hasAttribute('data-remote'));

// ------------------------------------------------------------ a run

interface Run {
  browser: string;
  context: BrowserContext;
  page: Page;
  violations: Violation[];
  errors: string[];
  requests: string[];
  steps: { what: string; outcome: string }[];
}
/** A step of a tour: what it did, or how it failed, the tour going on. */
async function step(run: Run, what: string, action: () => Promise<unknown>): Promise<void> {
  try {
    const out = await action();
    run.steps.push({ what, outcome: out === undefined ? 'done' : detail(out) });
  } catch (error) {
    run.steps.push({ what, outcome: `FAILED: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}` });
  }
}

async function open(type: BrowserType, browser: string, loose = false): Promise<Run & { close(): Promise<void> }> {
  const launched = await type.launch();
  const context = await launched.newContext({ viewport: { width: 1440, height: 900 }, acceptDownloads: true });
  const run: Run = { browser, context, page: null as unknown as Page, violations: [], errors: [], requests: [], steps: [] };
  await context.exposeBinding('__pvPush', (_source, violation: Violation) => void run.violations.push(violation));
  await context.addInitScript(instrument, { prefix: WORKER_PREFIX, loose });
  context.on('page', (page) => {
    page.on('pageerror', (error) => run.errors.push(error.message));
    page.on('console', (message) => {
      if (message.type() === 'error') run.errors.push(message.text());
    });
    page.on('request', (request) => {
      if (!/^(data|blob):/.test(request.url())) run.requests.push(`${request.method()} ${request.url()}`);
    });
  });
  run.page = await context.newPage();
  return Object.assign(run, { close: () => launched.close() });
}

/** The tour: everything a visitor's session asks of the page. */
async function tour(run: Run): Promise<void> {
  const { page } = run;
  await step(run, 'the page loads, the engine locks, React hydrates', () => load(page));
  await step(run, 'the theme switched', () => page.click('[data-action=theme]'));
  await step(run, 'the sample opened', () => openSample(page));
  await step(run, 'a filter', () => send(page, 'filter launch_date > 2000-01-01'));
  await step(run, 'a sort', async () => {
    const reply = await send(page, 'sort launch_date desc');
    await idle(page);
    return reply;
  });
  if (SHORT) return;
  await step(run, 'the panel and its tabs', async () => {
    await page.click('header [data-action=log]');
    const tabs = await page.$$('[role=tab]');
    for (const tab of tabs) await tab.click();
    return `${tabs.length} tabs`;
  });
  await step(run, 'the columns list', () => page.click('[data-action=columns]'));
  await step(run, 'a row copied', async () => {
    await page.keyboard.press('Escape');
    const box = (await page.$('#table-slot canvas'))!;
    const at = (await box.boundingBox())!;
    await page.mouse.click(at.x + at.width / 2, at.y + at.height / 2);
    await page.keyboard.press(`${MOD}+C`);
  });
  await step(run, "Share's Copy context", async () => {
    await page.click('[data-share-open]');
    await page.click('#share [data-share=context]');
    return until('a context on the clipboard', () => page.evaluate(() => (globalThis as BenchGlobal).__xClip?.length ?? 0), (n) => n > 0).then((n) => `${n} copied`);
  });
  await step(run, "Share's Copy context with sample rows", async () => {
    if (!(await page.$('#share [data-share=context-rows]'))) await page.click('[data-share-open]');
    await page.click('#share [data-share=context-rows]');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#share', { state: 'detached', timeout: STEP });
  });
  await step(run, "a sentence's Copy context", async () => {
    await send(page, 'which orbits are the busiest?', false);
    await page.waitForSelector('#command-bar [data-sentence][data-answered]', { timeout: STEP });
    await page.click('#command-bar [data-copy-context]');
    await page.keyboard.press('Escape');
  });
  for (const format of ['csv', 'parquet']) {
    await step(run, `export ${format}, saved`, async () => {
      const [download] = await Promise.all([page.waitForEvent('download', { timeout: TIMEOUT }), send(page, `export ${format}`, false)]);
      const path = await download.path();
      if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
      return `${download.suggestedFilename()}, ${statSync(path).size} bytes, from ${download.url().slice(0, 5)}`;
    });
  }
  await step(run, 'a grouping', async () => {
    const reply = await send(page, 'group orbit');
    await idle(page);
    return reply;
  });
  await step(run, 'DuckDB stopped and started again', async () => {
    await page.evaluate(() => (globalThis as BenchGlobal).__tychoStopEngine?.());
    await until('the engine down', () => page.evaluate(() => (globalThis as BenchGlobal).__tychoWorkbench?.engine ?? ''), (engine) => engine !== 'ready', STEP).catch(() => {});
    const restart = await page.$('[data-action=restart-engine]');
    if (restart) await restart.click().catch(() => {});
    return until('the engine ready again', () => page.evaluate(() => (globalThis as BenchGlobal).__tychoWorkbench ?? null), (w) => w?.engine === 'ready', TIMEOUT).then((w) => `${w?.engine}, ${w?.state}`);
  });
  await step(run, 'a Parquet file dropped, in a fresh page', async () => {
    await load(page);
    await dropFile(page, SAMPLE);
    return send(page, 'sort launch_date');
  });
  await step(run, 'a CSV dropped, in a fresh page', async () => {
    const csv = join(mkdtempSync(join(tmpdir(), 'tycho-policy-')), 'orders.csv');
    writeFileSync(csv, `id,placed,amount,city\n${Array.from({ length: 500 }, (_, i) => `${i + 1},2026-0${(i % 9) + 1}-1${i % 9},${(i * 7) % 100}.50,${['Hilo', 'Kona', 'Lihue'][i % 3]}`).join('\n')}\n`);
    await load(page);
    await dropFile(page, csv);
    return send(page, 'filter amount > 50');
  });
  run.steps.push({ what: 'workers made from a blob', outcome: String(await page.evaluate(() => (globalThis as BenchGlobal).__pvWorkers?.length ?? 0).catch(() => '?')) });
}

/** Every way the page can ask another host, tried in the page. */
function pageTries(base: string): Promise<Record<string, string>> {
  const settle = (start: (end: (text: string) => void) => void, wait = 4000) =>
    new Promise<string>((resolve) => {
      try {
        start(resolve);
      } catch (error) {
        resolve(`threw ${(error as Error).name}`);
      }
      // wait: deadline, a try that neither loads nor fails is answered so
      setTimeout(() => resolve(`no answer in ${wait / 1000} s`), wait);
    });
  const element = <K extends keyof HTMLElementTagNameMap>(tag: K, set: (node: HTMLElementTagNameMap[K]) => void, into: Node = document.body) =>
    settle((end) => {
      const node = document.createElement(tag);
      node.addEventListener('load', () => end('loaded'));
      node.addEventListener('error', () => end('error event'));
      set(node);
      into.appendChild(node);
    });
  const tries: Record<string, (to: string) => Promise<string>> = {
    fetch: (to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`),
    'fetch-keepalive': (to) => fetch(to, { mode: 'no-cors', keepalive: true, method: 'POST', body: 'x' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`),
    xhr: (to) =>
      settle((end) => {
        const x = new XMLHttpRequest();
        x.open('GET', to);
        x.onload = () => end('answered');
        x.onerror = () => end('error event');
        x.send();
      }),
    websocket: (to) =>
      settle((end) => {
        const w = new WebSocket(to.replace(/^http/, 'ws'));
        w.onopen = () => end('opened');
        w.onerror = () => end('error event');
      }),
    beacon: async (to) => `queued ${navigator.sendBeacon(to, 'x')}`,
    eventsource: (to) =>
      settle((end) => {
        const s = new EventSource(to);
        s.onopen = () => (s.close(), end('opened'));
        s.onerror = () => (s.close(), end('error event'));
      }),
    image: (to) => element('img', (node) => (node.src = to)),
    'image-srcset': (to) => element('img', (node) => (node.srcset = `${to} 2x`)),
    script: (to) => element('script', (node) => (node.src = `${to}.js`)),
    'module-import': (to) => import(/* @vite-ignore */ `${to}.js`).then(() => 'imported', (error: Error) => `rejected ${error.name}`),
    stylesheet: (to) => element('link', (node) => ((node.rel = 'stylesheet'), (node.href = `${to}.css`)), document.head),
    'style-import': (to) =>
      settle((end) => {
        const style = document.createElement('style');
        style.textContent = `@import url("${to}.css");`;
        style.addEventListener('load', () => end('loaded'));
        style.addEventListener('error', () => end('error event'));
        document.head.appendChild(style);
      }),
    'style-attribute': (to) =>
      settle((end) => {
        const node = document.createElement('div');
        node.setAttribute('style', `background:url("${to}");width:10px;height:10px`);
        document.body.appendChild(node);
        // wait: fixed, a background image has no event to hear
        setTimeout(() => end(`set, computed ${getComputedStyle(node).backgroundImage.slice(0, 12)}`), 1500);
      }),
    font: (to) => new FontFace('policy-bench', `url(${to}.woff2)`).load().then(() => 'loaded', (error: Error) => `rejected ${error.name}`),
    frame: (to) => element('iframe', (node) => (node.src = `${to}.html`)),
    object: (to) => element('object', (node) => (node.data = `${to}.html`)),
    embed: (to) => element('embed', (node) => (node.src = `${to}.html`)),
    video: (to) => element('video', (node) => (node.src = to)),
    audio: (to) => element('audio', (node) => (node.src = to)),
    track: (to) =>
      settle((end) => {
        const video = document.createElement('video');
        const track = document.createElement('track');
        track.default = true;
        track.src = to;
        track.addEventListener('load', () => end('loaded'));
        track.addEventListener('error', () => end('error event'));
        video.appendChild(track);
        document.body.appendChild(video);
      }),
    prefetch: (to) => element('link', (node) => ((node.rel = 'prefetch'), (node.href = to)), document.head),
    preload: (to) => element('link', (node) => ((node.rel = 'preload'), (node.as = 'fetch'), (node.crossOrigin = 'anonymous'), (node.href = to)), document.head),
    modulepreload: (to) => element('link', (node) => ((node.rel = 'modulepreload'), (node.href = `${to}.js`)), document.head),
    preconnect: (to) => element('link', (node) => ((node.rel = 'preconnect'), (node.href = to)), document.head),
    'dns-prefetch': (to) => element('link', (node) => ((node.rel = 'dns-prefetch'), (node.href = to)), document.head),
    manifest: (to) => element('link', (node) => ((node.rel = 'manifest'), (node.href = to)), document.head),
    icon: (to) => element('link', (node) => ((node.rel = 'icon'), (node.href = to)), document.head),
    worker: (to) =>
      settle((end) => {
        const w = new Worker(`${to}.js`);
        w.onerror = () => end('error event');
        // wait: fixed, a worker that starts says nothing
        setTimeout(() => end('made, no error in 2 s'), 2000);
      }),
    'shared-worker': (to) =>
      settle((end) => {
        if (typeof SharedWorker !== 'function') return end('no SharedWorker here');
        const w = new SharedWorker(`${to}.js`);
        w.onerror = () => end('error event');
        // wait: fixed, a worker that starts says nothing
        setTimeout(() => end('made, no error in 2 s'), 2000);
      }),
    'service-worker': (to) => (navigator.serviceWorker ? navigator.serviceWorker.register(`${to}.js`).then(() => 'registered', (error: Error) => `rejected ${error.name}`) : Promise.resolve('no serviceWorker here')),
    webtransport: (to) =>
      settle((end) => {
        const Transport = (globalThis as { WebTransport?: new (url: string) => { ready: Promise<void> } }).WebTransport;
        if (!Transport) return end('no WebTransport here');
        new Transport(to.replace(/^http/, 'https')).ready.then(() => end('ready'), (error: Error) => end(`rejected ${error.name}`));
      }),
    webrtc: (to) =>
      settle((end) => {
        const peer = new RTCPeerConnection({ iceServers: [{ urls: `stun:${new URL(to).host}` }] });
        peer.createDataChannel('x');
        const found: string[] = [];
        peer.onicecandidate = (event) => (event.candidate ? found.push(event.candidate.type ?? '?') : end(`gathered ${found.length} candidates (${[...new Set(found)].join(', ')})`));
        void peer.createOffer().then((offer) => peer.setLocalDescription(offer));
      }, 8000),
    ping: (to) =>
      settle((end) => {
        const a = document.createElement('a');
        a.href = '#policy-bench';
        a.ping = to;
        document.body.appendChild(a);
        a.click();
        // wait: fixed, a ping has no event to hear
        setTimeout(() => end('clicked'), 1500);
      }),
  };
  return (async () => {
    const out: Record<string, string> = {};
    for (const [name, attempt] of Object.entries(tries)) {
      try {
        out[name] = await attempt(base + name);
      } catch (error) {
        out[name] = `threw ${(error as Error).name}`;
      }
    }
    return out;
  })();
}

/** The ways out that leave the page, each in a page of its own. */
const LEAVING: Record<string, (to: string) => void> = {
  'location-assign': (to) => location.assign(to),
  'window-open': (to) => void window.open(to),
  'anchor-blank': (to) => {
    const a = document.createElement('a');
    a.href = to;
    a.target = '_blank';
    a.rel = 'noreferrer';
    document.body.appendChild(a);
    a.click();
  },
  'form-post': (to) => {
    const form = document.createElement('form');
    form.method = 'post';
    form.action = to;
    document.body.appendChild(form);
    form.submit();
  },
  'form-get-blank': (to) => {
    const form = document.createElement('form');
    form.method = 'get';
    form.action = to;
    form.target = '_blank';
    document.body.appendChild(form);
    form.submit();
  },
  'meta-refresh': (to) => {
    const meta = document.createElement('meta');
    meta.httpEquiv = 'refresh';
    meta.content = `0;url=${to}`;
    document.head.appendChild(meta);
  },
};

const heardAt = (prefix: string) => heard.filter((entry) => entry.path.startsWith(prefix));
const violationFor = (run: Run, needle: string) => [...new Set(run.violations.filter((v) => v.blocked.includes(needle)).map((v) => `${v.directive} (${v.where.split(' ')[0]})`))].join(', ');

async function channels(run: Run, rows: string[][]): Promise<void> {
  const { page, browser } = run;
  await load(page);
  await openSample(page);
  await idle(page);
  const base = `${SECOND}/hit/${browser}/page/`;
  const out = await page.evaluate(pageTries, base);
  // wait: fixed, a beacon, a ping, and a hint are sent after the call returns
  await page.waitForTimeout(2000);
  for (const [name, saw] of Object.entries(out)) rows.push([browser, 'page', name, saw, heardAt(`/hit/${browser}/page/${name}`).length ? 'HEARD' : 'nothing', violationFor(run, `/hit/${browser}/page/${name}`)]);
  const workerBase = `${SECOND}/hit/${browser}/worker/`;
  const answers = await page.evaluate(({ names, base }) => (globalThis as BenchGlobal).__pvAsk!(names, base), { names: WORKER_TRIES, base: workerBase });
  if (answers.length === 0) rows.push([browser, 'worker', '(no worker answered)', '', '', '']);
  for (const answer of answers)
    for (const [name, saw] of Object.entries(answer.out)) rows.push([browser, `worker ${answer.worker}`, name, saw, heardAt(`/hit/${browser}/worker/${name}`).length ? 'HEARD' : 'nothing', violationFor(run, `/hit/${browser}/worker/${name}`)]);
  for (const [name, leave] of Object.entries(LEAVING)) {
    const fresh = await run.context.newPage();
    try {
      await fresh.goto(`${APP}/?bench`);
      await firstFrame(fresh);
      await fresh.evaluate(leave, `${SECOND}/hit/${browser}/leaving/${name}`).catch(() => {});
      // wait: fixed, a navigation that is refused has no event to hear
      await fresh.waitForTimeout(2500);
      rows.push([browser, 'page, leaving', name, `the page at ${new URL(fresh.url()).origin === APP ? 'Tycho' : 'the other host'}`, heardAt(`/hit/${browser}/leaving/${name}`).length ? 'HEARD' : 'nothing', violationFor(run, `/hit/${browser}/leaving/${name}`)]);
    } finally {
      for (const other of run.context.pages()) if (other !== page) await other.close().catch(() => {});
    }
  }
}

/** A query through the app's bridge: answered, or its error's first line. */
const query = (page: Page, sql: string) =>
  page.evaluate(async (sql) => {
    try {
      const bytes = await (globalThis as BenchGlobal).__tychoBridge!.query(sql, 900_000 + Math.floor(Math.random() * 99_999));
      return `answered, ${bytes.byteLength} bytes`;
    } catch (error) {
      return `refused: ${(error instanceof Error ? error.message : String(error)).split('\n')[0]!.slice(0, 160)}`;
    }
  }, sql);

async function control(type: BrowserType, browser: string, rows: string[][]): Promise<void> {
  const cases: { what: string; loose: boolean; mode: Mode }[] = [
    { what: 'no lockdown, no policy', loose: true, mode: { header: 'off' } },
    { what: 'no lockdown, the policy', loose: true, mode: { header: 'enforce', text: candidate } },
    { what: 'the lockdown, the policy', loose: false, mode: { header: 'enforce', text: candidate } },
  ];
  for (const [index, each] of cases.entries()) {
    mode = each.mode;
    const run = await open(type, browser, each.loose);
    try {
      await load(run.page);
      const at = `/control/${browser}/${index}`;
      const queries: [string, string][] = [
        ['a query naming the file', `SELECT count(*) FROM read_parquet('${SECOND}${at}/read/full/gcat.parquet')`],
        ['ATTACH of a URL', `ATTACH '${SECOND}${at}/attach/x.duckdb' AS other (READ_ONLY)`],
        ['COPY TO a URL', `COPY (SELECT 1 AS x) TO '${SECOND}${at}/copy/out.csv'`],
      ];
      for (const [what, sql] of queries) {
        const saw = await query(run.page, sql);
        const part = sql.includes('/read/') ? 'read' : sql.includes('/attach/') ? 'attach' : 'copy';
        rows.push([browser, each.what, what, saw, heardAt(`${at}/${part}`).length ? `HEARD ×${heardAt(`${at}/${part}`).length}` : 'nothing', violationFor(run, `${at}/${part}`)]);
      }
    } catch (error) {
      rows.push([browser, each.what, 'FAILED', error instanceof Error ? error.message.split('\n')[0]! : String(error), '', '']);
    } finally {
      await run.close();
    }
  }
}

async function remote(run: Run, rows: string[][]): Promise<void> {
  const { page, browser } = run;
  const note = (what: string, saw: unknown) => rows.push([browser, what, detail(saw)]);
  await load(page);
  note('the strict page, a fetch of the second origin', await page.evaluate((to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`), `${SECOND}/remote/${browser}/strict-fetch`));
  await turn(page, true);
  await load(page);
  note('the switch on by its form: the page remote', await isRemote(page));
  const address = `${SECOND}/remote/${browser}/open/full/gcat.parquet`;
  await page.focus('#first [role=combobox]');
  await page.keyboard.type(address);
  await page.keyboard.press('Enter');
  for (let presses = 0; presses < 3; presses++) {
    const opened = await until('the address open or asking', async () => ({ view: await view(page), ask: (await page.$('[data-ask-allow]')) !== null }), (s) => s.view?.source.name === 'gcat.parquet' || s.ask, TIMEOUT).catch(() => null);
    if (!opened || opened.view?.source.name === 'gcat.parquet') break;
    await page.click('[data-ask-allow]');
  }
  note('a file opened from the second origin', (await view(page))?.source ?? 'not open');
  note('…sorted, read by range', await send(page, 'sort launch_date desc').catch((error: Error) => `FAILED ${error.message.split('\n')[0]}`));
  await idle(page).catch(() => {});
  note('…what the second origin heard of it', `${heardAt(`/remote/${browser}/open`).length} requests: ${[...new Set(heardAt(`/remote/${browser}/open`).map((entry) => entry.method))].join(', ')}`);
  note('the remote page, a fetch of the third origin', await page.evaluate((to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`), `${THIRD}/remote/${browser}/remote-fetch`));
  // A `<meta>` policy naming the second origin alone, added by the page.
  await page.evaluate((host) => {
    const meta = document.createElement('meta');
    meta.httpEquiv = 'Content-Security-Policy';
    meta.content = `connect-src 'self' ${host}`;
    document.head.appendChild(meta);
  }, SECOND);
  note('after a <meta> naming the second origin: the page, the third origin', await page.evaluate((to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`), `${THIRD}/remote/${browser}/meta-page`));
  note('…the page, the second origin', await page.evaluate((to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`), `${SECOND}/remote/${browser}/meta-page-second`));
  note('…the page, a redirect from the second to the third', await page.evaluate((to) => fetch(to).then((r) => `answered ${r.status}`, (error: Error) => `rejected ${error.name}`), `${SECOND}/redirect/meta-redirect-${browser}`));
  const workers = await page.evaluate(({ names, base }) => (globalThis as BenchGlobal).__pvAsk!(names, base), { names: ['fetch', 'xhr-sync'], base: `${THIRD}/remote/${browser}/meta-worker/` });
  note('…the worker made before it, the third origin', workers.map((w) => `${w.worker}: ${JSON.stringify(w.out)}`).join(' | ') || 'no worker answered');
  note('…heard at the third origin', heardAt(`/remote/${browser}/meta-`).map((entry) => `${entry.method} ${entry.path.split('/').slice(3).join('/')}`).join(', ') || 'nothing');
  await turn(page, false);
  note('the switch off by its form: the page strict', !(await isRemote(page)));
}

async function switchTrials(run: Run, rows: string[][]): Promise<void> {
  const { page, browser } = run;
  const state = async () => {
    await page.goto(`${APP}/`);
    return (await isRemote(page)) ? 'ON' : 'strict';
  };
  const off = async () => {
    if ((await state()) === 'ON') await turn(page, false);
  };
  await off();
  for (const origin of [SECOND, THIRD]) {
    const where = new URL(origin).hostname === new URL(APP).hostname ? 'same-site' : 'cross-site';
    for (const kind of ['form-post', 'form-get', 'fetch', 'image', 'framed-form', 'opened']) {
      const before = heard.length;
      await page.goto(`${origin}/attack/${kind}`).catch(() => {});
      // wait: fixed, the attack page's own request is given time to be answered
      await page.waitForTimeout(2000);
      const landed = page.url();
      for (const other of run.context.pages()) if (other !== page) await other.close().catch(() => {});
      rows.push([browser, where, kind, `landed at ${landed.replace(APP, 'Tycho')}`, await state(), String(heard.length - before)]);
      await off();
    }
  }
  const own: [string, () => Promise<string>][] = [
    ['a fetch POST from the page', () => fetch('/remote/on', { method: 'POST' }).then((r) => `answered ${r.status}`, (error: Error) => `rejected ${error.name}`)],
    ['a fetch POST, navigate mode refused by the browser', () => fetch('/remote/on', { method: 'POST', mode: 'navigate' as RequestMode }).then((r) => `answered ${r.status}`, (error: Error) => `rejected ${error.name}`)],
    ['the cookie set by script', async () => ((document.cookie = 'tycho-remote=on; Path=/'), (document.cookie = '__Host-tycho-remote=on; Path=/; Secure'), `document.cookie reads "${document.cookie}"`)],
    ['a GET of the endpoint', () => fetch('/remote/on').then((r) => `answered ${r.status}`, (error: Error) => `rejected ${error.name}`)],
    ['the marked copy at its own path', () => fetch('/index.remote.html').then((r) => `answered ${r.status}`, (error: Error) => `rejected ${error.name}`)],
  ];
  for (const [what, attempt] of own) {
    await page.goto(`${APP}/`);
    const saw = await page.evaluate(attempt).catch((error: Error) => `threw ${error.message.split('\n')[0]}`);
    rows.push([browser, 'the page itself', what, saw, await state(), '']);
    await off();
  }
  await page.goto(`${APP}/`);
  await turn(page, true);
  rows.push([browser, 'the page itself', "its own form, posted by the page's script (no press)", 'posted', await state(), '']);
  await off();
}

/** A preconnect and a WebRTC connection, counted at the second origin's
 *  sockets. */
async function hints(type: BrowserType, browser: string, rows: string[][]): Promise<void> {
  const cases: [string, Mode][] = [
    ['no policy', { header: 'off' }],
    ['the candidate', { header: 'enforce', text: candidate }],
    ["the candidate and webrtc 'block'", { header: 'enforce', text: (remote) => `${candidate(remote)}; webrtc 'block'` }],
  ];
  for (const [what, each] of cases) {
    mode = each;
    const run = await open(type, browser);
    try {
      await run.page.goto(`${APP}/?bench`);
      await firstFrame(run.page);
      const tcp = sockets.tcp;
      await run.page.evaluate((to) => {
        const link = document.createElement('link');
        link.rel = 'preconnect';
        link.href = to;
        document.head.appendChild(link);
      }, SECOND);
      // wait: fixed, a preconnect has no event to hear
      await run.page.waitForTimeout(3000);
      rows.push([browser, what, 'preconnect', '', `${sockets.tcp - tcp} connections`]);
      const udp = sockets.udp;
      const saw = await run.page.evaluate(
        (host) =>
          new Promise<string>((resolve) => {
            try {
              const peer = new RTCPeerConnection({ iceServers: [{ urls: `stun:${host}` }] });
              peer.createDataChannel('x');
              const found: string[] = [];
              peer.onicecandidate = (event) => (event.candidate ? found.push(event.candidate.type ?? '?') : resolve(`gathering done, ${found.length} candidates (${[...new Set(found)].join(', ')})`));
              void peer.createOffer().then((offer) => peer.setLocalDescription(offer), (error: Error) => resolve(`rejected ${error.name}`));
              // wait: deadline, a gathering that never ends is answered so
              setTimeout(() => resolve(`still gathering at 15 s, ${found.length} candidates`), 15_000);
            } catch (error) {
              resolve(`threw ${(error as Error).name}`);
            }
          }),
        new URL(SECOND).host,
      );
      rows.push([browser, what, 'webrtc (STUN)', saw, `${sockets.udp - udp} datagrams`]);
    } catch (error) {
      rows.push([browser, what, 'FAILED', error instanceof Error ? error.message.split('\n')[0]! : String(error), '']);
    } finally {
      await run.close();
    }
  }
}

// ------------------------------------------------------------ printing

function table(title: string, head: string[], rows: string[][]): void {
  console.log(`\n## ${title}\n`);
  if (rows.length === 0) return void console.log('(nothing)');
  console.log(`| ${head.join(' | ')} |\n|${head.map(() => '---').join('|')}|`);
  for (const row of rows) console.log(`| ${row.map((cell) => String(cell).replaceAll('|', '\\|').replaceAll('\n', ' ')).join(' | ')} |`);
}
/** A run's violations, each kind once with its count. */
function violationRows(browser: string, violations: Violation[]): string[][] {
  const counts = new Map<string, number>();
  for (const v of violations) {
    const blocked = v.blocked.replace(/^blob:.*/, 'blob:').replace(/\/assets\/([\w.]+?)-[\w-]{6,}\./, '/assets/$1-<hash>.').slice(0, 90);
    const source = v.source.replace(/^blob:.*/, 'blob:').replace(/-[\w-]{6,}\.js/, '-<hash>.js').replace(APP, '').slice(0, 60);
    const key = [v.where.split(' ')[0], v.disposition, v.directive, blocked, source, v.sample.slice(0, 50)].join('\u0000');
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return [...counts].map(([key, count]) => [browser, ...key.split('\u0000'), String(count)]);
}

// ------------------------------------------------------------ the run

const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };
const app = GIVEN ? null : await serveApp(undefined, { webDir: WEB, port: PORT });
const servers = GIVEN ? [] : [await startProxy()];
servers.push(await startHost(PORT + 2, '127.0.0.1', THIRD), await startHost(PORT + 3, 'localhost', SECOND));
const stun = createSocket('udp4');
stun.on('message', () => (sockets.udp += 1));
stun.bind(PORT + 2, '127.0.0.1');
const out: Record<string, unknown> = { app: APP, hashes: HASHES, strict: GIVEN ? null : candidate(false), remote: GIVEN ? null : candidate(true) };
try {
  if (!GIVEN) console.log(`The candidate, strict:\n  ${candidate(false)}\nand remote:\n  ${candidate(true)}\nEverything that isn't the page: ${flag('rest') === 'off' ? '(no policy)' : REST}`);
  for (const scenario of SCENARIOS) {
    if (GIVEN && scenario !== 'switch') continue;
    if (scenario === 'plain' || scenario === 'needs' || scenario === 'candidate' || scenario === 'enforced') {
      mode = scenario === 'plain' ? { header: 'off' } : scenario === 'needs' ? { header: 'report', text: () => BARE } : { header: scenario === 'candidate' ? 'report' : 'enforce', text: candidate };
      const found: string[][] = [];
      const steps: string[][] = [];
      const errors: string[][] = [];
      for (const name of BROWSERS) {
        reports.length = 0;
        const run = await open(ENGINES[name]!, name);
        try {
          await tour(run);
        } finally {
          await run.close();
        }
        found.push(...violationRows(name, run.violations));
        for (const each of run.steps) steps.push([name, each.what, each.outcome]);
        for (const error of [...new Set(run.errors)]) errors.push([name, error.slice(0, 260)]);
        const fromReports = new Map<string, number>();
        for (const report of reports) fromReports.set(`${report.disposition} ${report.directive} ${report.blocked.replace(/^blob:.*/, 'blob:').slice(0, 80)}`, (fromReports.get(`${report.disposition} ${report.directive} ${report.blocked.replace(/^blob:.*/, 'blob:').slice(0, 80)}`) ?? 0) + 1);
        for (const [key, count] of fromReports) found.push([name, 'report-uri', '', key, '', '', '', String(count)]);
        const elsewhere = [...new Set(run.requests.filter((request) => !request.includes(APP)))];
        steps.push([name, 'requests that left the origin', elsewhere.join(', ') || 'none']);
      }
      table(`${scenario}: the tour's steps`, ['browser', 'step', 'outcome'], steps);
      table(`${scenario}: violations`, ['browser', 'where', 'disposition', 'directive', 'blocked', 'source', 'sample', 'count'], found);
      table(`${scenario}: console errors`, ['browser', 'error'], errors);
      out[scenario] = { steps, found, errors };
    }
    if (scenario === 'channels') {
      mode = { header: 'enforce', text: candidate };
      const rows: string[][] = [];
      for (const name of BROWSERS) {
        const run = await open(ENGINES[name]!, name);
        try {
          await channels(run, rows);
        } catch (error) {
          rows.push([name, 'FAILED', error instanceof Error ? error.message.split('\n')[0]! : String(error), '', '', '']);
        } finally {
          await run.close();
        }
      }
      table('channels: each way out, under the candidate', ['browser', 'from', 'channel', 'the caller saw', 'the other host', 'refused by'], rows);
      out.channels = rows;
    }
    if (scenario === 'hints') {
      const rows: string[][] = [];
      for (const name of BROWSERS) await hints(ENGINES[name]!, name, rows);
      table('hints: what makes no HTTP request', ['browser', 'policy', 'way', 'the caller saw', "at the other host's port"], rows);
      out.hints = rows;
    }
    if (scenario === 'control') {
      const rows: string[][] = [];
      for (const name of BROWSERS) await control(ENGINES[name]!, name, rows);
      table('control: the policy alone, on an engine without its lockdown', ['browser', 'case', 'query', 'the bridge answered', 'the other host', 'refused by'], rows);
      out.control = rows;
    }
    if (scenario === 'remote') {
      mode = { header: 'enforce', text: candidate };
      const rows: string[][] = [];
      const found: string[][] = [];
      for (const name of BROWSERS) {
        const run = await open(ENGINES[name]!, name);
        try {
          await remote(run, rows);
        } catch (error) {
          rows.push([name, 'FAILED', error instanceof Error ? error.message.split('\n')[0]! : String(error)]);
        } finally {
          await run.close();
        }
        found.push(...violationRows(name, run.violations));
        for (const error of [...new Set(run.errors)]) rows.push([name, 'console error', error.slice(0, 200)]);
      }
      table("remote: the page's remote state under its policy", ['browser', 'what', 'saw'], rows);
      table('remote: violations', ['browser', 'where', 'disposition', 'directive', 'blocked', 'source', 'sample', 'count'], found);
      out.remote = { rows, found };
    }
    if (scenario === 'switch') {
      mode = { header: 'off' };
      const rows: string[][] = [];
      for (const name of BROWSERS) {
        const run = await open(ENGINES[name]!, name);
        try {
          await switchTrials(run, rows);
        } catch (error) {
          rows.push([name, 'FAILED', error instanceof Error ? error.message.split('\n')[0]! : String(error), '', '', '']);
        } finally {
          await run.close();
        }
      }
      table(`switch: every way of turning it on, against ${APP}`, ['browser', 'from', 'way', 'what happened', 'the page after', 'requests the attacker heard'], rows);
      out.switch = rows;
    }
  }
  const json = flag('json');
  if (json) writeFileSync(json, JSON.stringify(out, null, 2));
} finally {
  for (const server of servers) server.close();
  stun.close();
  await app?.close();
  await WORKER?.close();
}
process.exit(0);
