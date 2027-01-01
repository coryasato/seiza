// Trust through the page: the connection policy as the release build sends
// it, the Connections section that says what the browser enforces and what
// was counted, its doors, the offline line, and what the policy stops and
// doesn't, in Chromium, Firefox, and WebKit, judged. The bench it was
// decided from is `perf/policy.ts` (by hand); this check holds what was
// built (`.claude/rules/tycho/trust.md`).
//
// The page is the release build (`vite preview`, which this script starts;
// `just tycho build` first), served through a gate of the script's own that
// passes every answer on as the preview sent it (so the policy is the
// build's, never the script's), records every request, and can hold one,
// slow one, refuse one, or cut every connection. A second origin
// (`127.0.0.1`, cross-site) and a third (`localhost` on another port,
// same-site) record every request that reaches them: they serve a file by
// range, the pages that try the switch, and an empty answer to anything
// else. No context sets `bypassCSP`. Every request any page or worker
// starts is heard (Playwright's events, as `smoke` hears them), and at the
// end none may have left the origin but the script's own to the second and
// third, each of them refused but where a step names why not.
//
// Scenarios (`--only`, all by default):
// - `headers`: the policy as served equal to `worker/src/policy.ts`' text,
//   and the headers beside it, on the page in each state, an asset, a 404,
//   and the instructions' two files (the text for everything else).
// - `tour`: the sample opened, filtered, sorted, grouped, profiled, its
//   panel's tabs, an export, with no violation (Trusted Types enforced); the
//   section's words against the crate's; its counts against what Playwright
//   heard; a file dropped ("Read from your device", no request); the doors
//   (the status bar's line text before a file, a button after, opening the
//   Engine tab at the section with its focus; the first screen's line text
//   before and after React); the offline line and the first screen's foot
//   only once loaded, never prerendered; the live region's text; at a
//   phone, the file head's door into the sheet and the foot; the page's
//   updates at most one a frame; the offline line unmoved by a stubbed
//   `navigator.onLine`.
// - `refused`: one refused before the entry module runs (the check's init
//   script), shown in Chromium from its buffered reports and named as not
//   shown in Firefox and WebKit; a flood of refusals merged by site and
//   capped at five sites; a long address cut to its host and drawn as
//   text, never a link; the worker's refusals shown in Chromium and Firefox,
//   and in WebKit either shown or Safari's line said, never both; the counts carried across a restart of
//   DuckDB, the new worker's refusals heard; the live region's "Blocked";
//   at most one update a frame through the flood.
// - `channels`: every way out tried from the page and from DuckDB's worker,
//   none heard at the second origin; the ways the policy doesn't stop (a
//   navigation, a window, a link in a new tab, a `<meta>` refresh) named;
//   WebRTC's constructors gone from the page, and whole in a fresh
//   `about:blank` frame's realm (named: the lint line holds it).
// - `control`: the app's engine with its lockdown left off (the bridge
//   wrapped) asks the second origin with no policy (heard: the control
//   works), and under the policy nothing is heard; with the lockdown on,
//   DuckDB refuses first.
// - `stored`: what the browser holds against the section's list (fresh;
//   an export's copy; another tab's, removed from this one; the switch's
//   cookie and the tab's note in the remote state; the export directory,
//   empty, never listed), in a profile on disk.
// - `remote`: the page in its remote state under its own text, a file read
//   from the second origin and named by the section, its words; an address
//   on `127.0.0.2` and one on `[::1]` refused in Tycho's words; the strict
//   page beside it, its text unchanged and the second origin refused there;
//   the first screen's foot in the remote words, wide and at a phone.
// - `switch`: every way of turning the switch on from another origin
//   (cross-site and same-site), refused; and from the page's own script,
//   the cookie set and the form posted with no press, each left as decided
//   (what `script-src` bounds) and named; the cookie cleared by script,
//   which can't clear it.
// - `offline`: the network cut after the load (every connection refused at
//   the gate, never `setOffline`): the section's line and the foot; the
//   sample's row's words; a Parquet file and a CSV opened and worked with
//   no request; and, the network back first, the line withdrawn while
//   DuckDB is down and back once it locks; then, cut again, Restart's words
//   before a restart that fails at the extension and closes the file. And
//   XLSX support, fetched apart: its line and its size before it is in, its
//   press, the line gone and the offline line whole after, a workbook opened
//   past the cut; and on a fresh load cut before it was ever fetched, a
//   workbook refused in words that say why, with "Try again".
// - `load`: the network cut before the engine loads (its failure, Retry);
//   cut right after the first frame (the failed state's words and Retry
//   before React, its press loading React's chunk and the engine); the
//   same press made before the engine's failure is heard; a stalled load's
//   size said.
//
// Leaving a page in WebKit while DuckDB reads a file may print "Cannot load
// blob:… due to access control checks" and DuckDB's "NotReadableError":
// the page being left, never the policy's (`engines/duckdb/CLAUDE.md`).
// Console errors are read by the step they came in, and those two lines are
// dropped from a step that leaves a page.
//
// Usage: node apps/tycho/perf/trust.ts [--only headers,…] [--browsers chromium,firefox,webkit] [--port n]
// `stored` and `offline` run in profiles on disk, temp directories listed
// at the end and left there.

import { mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createServer, request as httpRequest, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { Socket } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page, type Response } from '@playwright/test';
import { serveApp } from '../../../shared-web/perf/serve.ts';
import { startWorkerDev } from '../worker/scripts/dev.ts';
import { BESIDE, pagePolicy, REST_POLICY } from '../worker/src/policy.ts';
import { LOCAL_COOKIE, SWITCH_ON } from '../worker/src/switch.ts';
import { turnSwitchOn } from './switch-on.ts';
import { panel } from './panels.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
const WEB = join(HERE, '../web');
const SAMPLE = join(HERE, '../data/gcat.parquet');
const WORKBOOK = join(HERE, '../data/fixtures-src/xlsx/types.xlsx');
const args = process.argv.slice(2);
const flag = (name: string) => {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? undefined : args[at + 1];
};
const ALL = ['headers', 'tour', 'refused', 'channels', 'control', 'stored', 'remote', 'switch', 'offline', 'load'];
const SCENARIOS = flag('only')?.split(',') ?? ALL;
for (const name of SCENARIOS) if (!ALL.includes(name)) throw new Error(`no scenario "${name}": ${ALL.join(', ')}`);
const BROWSERS = flag('browsers')?.split(',') ?? ['chromium', 'firefox', 'webkit'];
const PORT = Number(flag('port') ?? 4330);
const APP = `http://localhost:${PORT + 1}`;
const HOST = new URL(APP).host;
/** The second origin, cross-site to the page; the third, same-site. */
const SECOND = `http://127.0.0.1:${PORT + 2}`;
const SECOND_HOST = new URL(SECOND).host;
const THIRD = `http://localhost:${PORT + 3}`;
const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = process.platform === 'darwin' ? 'Meta' : 'Control';
const WIDE = { width: 1440, height: 900 };
const PHONE = { width: 390, height: 760 };

// ------------------------------------------------------------ the crate's words

/** The section's words as the crate writes them, read from its source so
 *  the page is held to the crate's text, never a copy of it here. */
const TRUST_RS = readFileSync(join(HERE, '../crate/src/trust.rs'), 'utf8');
const RECOVERY_WORDS = readFileSync(join(HERE, '../crate/src/recovery/words.rs'), 'utf8');
const REMOTE_RS = readFileSync(join(HERE, '../crate/src/remote.rs'), 'utf8');
/** A Rust string literal's text: a `\` at a line's end joins it to the
 *  next line's first non-space. */
const unescape = (literal: string) => literal.replace(/\\\n\s*/g, '').replace(/\\"/g, '"').replace(/\\\\/g, '\\');
const LITERAL = String.raw`"((?:[^"\\]|\\.|\\\n)*)"`;
function rustConst(source: string, name: string): string {
  const found = new RegExp(String.raw`pub const ${name}: &str =\s*${LITERAL};`, 's').exec(source);
  if (!found) throw new Error(`no const ${name} in the crate's source`);
  return unescape(found[1]!);
}
/** The literals of `fn name`'s body, in order. */
function rustFnLiterals(source: string, name: string): string[] {
  const at = source.indexOf(`fn ${name}(`);
  if (at < 0) throw new Error(`no fn ${name} in the crate's source`);
  const body = source.slice(at, source.indexOf('\n}\n', at));
  return [...body.matchAll(new RegExp(LITERAL, 'gs'))].map((match) => unescape(match[1]!));
}
const WORDS = {
  title: rustConst(TRUST_RS, 'TITLE'),
  scope: rustConst(TRUST_RS, 'SCOPE'),
  scopeRemote: rustConst(TRUST_RS, 'SCOPE_REMOTE'),
  lead: (host: string) => rustFnLiterals(TRUST_RS, 'lead')[0]!.replace('{host}', host),
  leadRemote: rustConst(TRUST_RS, 'LEAD_REMOTE'),
  limits: rustConst(TRUST_RS, 'LIMITS'),
  sent: rustConst(TRUST_RS, 'SENT'),
  sentRemote: (host: string) => rustFnLiterals(TRUST_RS, 'sent_remote')[0]!.replace('{host}', host),
  // Until a workbook is opened or the section's press loads what reads
  // one, the line is of the other formats; `offlineAll` once it is in.
  offline: rustConst(TRUST_RS, 'OFFLINE_BUT_XLSX'),
  offlineAll: rustConst(TRUST_RS, 'OFFLINE'),
  unfetched: rustConst(readFileSync(join(HERE, '../crate/src/xlsx.rs'), 'utf8'), 'UNFETCHED'),
  foot: rustConst(TRUST_RS, 'FOOT'),
  footRemote: rustConst(TRUST_RS, 'FOOT_REMOTE'),
  webkit: rustConst(TRUST_RS, 'WEBKIT'),
  remoteNote: (host: string) => rustFnLiterals(TRUST_RS, 'remote_note')[0]!.replace('{host}', host),
  redirect: rustConst(TRUST_RS, 'REDIRECT'),
  ruleWhere: rustConst(TRUST_RS, 'RULE_WHERE'),
  restart: rustConst(RECOVERY_WORDS, 'RESTART_NEEDS_NETWORK'),
  loopback: [...REMOTE_RS.matchAll(new RegExp(LITERAL, 'gs'))].map((m) => unescape(m[1]!)).find((text) => text.includes('localhost or 127.0.0.1 alone'))!,
  sample: "Couldn't download the sample. It needs the network; a file from your device doesn't.",
  unloaded: "Tycho didn't finish loading",
};
if (!WORDS.loopback) throw new Error("no loopback refusal's words in crate/src/remote.rs");
/** The rule a directive a line, as the section draws it (`trust::rule_lines`). */
const ruleLines = (text: string) => {
  const parts = text.split(';').map((part) => part.trim()).filter(Boolean);
  return parts.map((part, at) => (at === parts.length - 1 ? part : `${part};`));
};
const MIB = 1024 * 1024;
/** `holds::size_text`: whole MiB, rounded; "under 1 MiB" below one. */
const sizeText = (bytes: number) => (bytes < MIB ? 'under 1 MiB' : `${Math.floor((bytes + MIB / 2) / MIB).toLocaleString('en-US')} MiB`);

// ------------------------------------------------------------ the verdicts

const results: { browser: string; scenario: string; name: string; ok: boolean; detail: string }[] = [];
const named: string[] = [];
let scenarioNow = '';
function check(browser: string, name: string, ok: boolean, detail = ''): boolean {
  results.push({ browser, scenario: scenarioNow, name, ok, detail });
  console.log(`${ok ? 'PASS' : 'FAIL'} ${browser.padEnd(8)} ${scenarioNow.padEnd(8)} ${name}${detail ? `: ${detail.replace(/\s+/g, ' ').slice(0, ok ? 400 : 2000)}` : ''}`);
  return ok;
}
/** What the policy doesn't do, said, never judged as a failure. */
function name(browser: string, what: string, saw: string): void {
  const line = `${browser.padEnd(8)} ${scenarioNow.padEnd(8)} ${what}: ${saw.replace(/\s+/g, ' ').slice(0, 300)}`;
  named.push(line);
  console.log(`NAMED ${line}`);
}

// ------------------------------------------------------------ the servers

interface Heard {
  at: string;
  method: string;
  path: string;
}
const heard: Heard[] = [];
/** Connections to the second origin's port (a bare preconnect is one). */
let secondConnections = 0;
/** Paths the second and third origins may hear: the remote file's reads,
 *  the switch's pages the script navigates to, the control with no
 *  policy, and the ways out named as not stopped. */
const MAY_BE_HEARD = [/^\/file\//, /^\/attack\//, /^\/control\/[^/]+\/bare\//, /^\/leaving\//, /^\/favicon\.ico$/];

/** The gate the page is served through. */
const gate = {
  /** Where the gate sends a request: the preview, or for `offline` the
   *  Worker, whose caching is production's. */
  upstream: { host: 'localhost', port: PORT },
  log: [] as { method: string; path: string }[],
  cut: false,
  /** Requests refused while cut, or by `refuse`. */
  refused: [] as string[],
  hold: null as RegExp | null,
  held: [] as (() => void)[],
  refuse: null as RegExp | null,
  slow: null as RegExp | null,
  /** The page answered with no `Content-Security-Policy` (`control`'s first
   *  case alone). */
  bare: false,
  sockets: new Set<Socket>(),
};
function resetGate(): void {
  Object.assign(gate, { cut: false, hold: null, refuse: null, slow: null, bare: false });
  gate.held.length = 0;
}
function startGate(): Promise<Server> {
  const server = createServer((req, res) => {
    const url = req.url ?? '/';
    const path = new URL(url, 'http://x').pathname;
    const go = () => {
      if (gate.cut) return void (gate.refused.push(path), req.socket.destroy());
      gate.log.push({ method: req.method ?? '', path: url });
      const ask = httpRequest({ host: gate.upstream.host, port: gate.upstream.port, path: url, method: req.method, headers: req.headers }, (answer) => {
        const headers = { ...answer.headers };
        if (gate.bare) delete headers['content-security-policy'];
        res.writeHead(answer.statusCode ?? 502, headers);
        if (gate.slow?.test(path)) {
          answer.on('data', (chunk: Buffer) => {
            answer.pause();
            res.write(chunk);
            // wait: fixed, the gate slows a body by pausing between its chunks
            setTimeout(() => answer.resume(), 40);
          });
          answer.on('end', () => res.end());
        } else answer.pipe(res);
      });
      ask.on('error', (error) => res.destroy(error));
      req.pipe(ask);
    };
    // Cut first: a browser asks again on a reset connection, and that
    // second try must not be held for the network's return.
    if (gate.cut || gate.refuse?.test(path)) return void (gate.refused.push(path), req.socket.destroy());
    if (gate.hold?.test(path)) gate.held.push(go);
    else go();
  });
  server.on('connection', (socket) => {
    gate.sockets.add(socket);
    socket.on('close', () => gate.sockets.delete(socket));
    // A cut network opens no connection. WebKit opens one more after a reset
    // and may send nothing on it, and what it was for then waits on it for
    // good. Closed once it has had time for its request, whose path is
    // recorded as refused.
    // wait: fixed, a request comes with its connection or not at all
    if (gate.cut) setTimeout(() => socket.bytesRead === 0 && socket.destroy(), 200);
  });
  return new Promise((resolve) => server.listen(PORT + 1, 'localhost', () => resolve(server)));
}
function cut(): void {
  gate.held.length = 0;
  gate.cut = true;
  for (const socket of gate.sockets) socket.destroy();
}
function restore(): void {
  gate.cut = false;
  gate.hold = null;
  for (const go of gate.held.splice(0)) go();
}

/** A page of another origin that tries to turn the switch. */
function attackPage(kind: string): string {
  const on = `${APP}${SWITCH_ON}`;
  const body: Record<string, string> = {
    'form-post': `<form id=f method=post action="${on}"></form><script>f.submit()</script>`,
    'form-get': `<form id=f method=get action="${on}"></form><script>f.submit()</script>`,
    'fetch-credentials': `<script>fetch(${JSON.stringify(on)},{method:'POST',mode:'no-cors',credentials:'include'}).then(()=>document.title='sent',()=>document.title='failed')</script>`,
    'fetch-omit': `<script>fetch(${JSON.stringify(on)},{method:'POST',mode:'no-cors',credentials:'omit'}).then(()=>document.title='sent',()=>document.title='failed')</script>`,
    image: `<img src="${on}" onerror="document.title='failed'" onload="document.title='sent'">`,
    // wait: fixed, a form posted into a frame has no event its page can hear
    'framed-form': `<iframe name=x></iframe><form id=f method=post action="${on}" target=x></form><script>f.submit();setTimeout(()=>document.title='sent',1500)</script>`,
    opened: `<form id=f method=post action="${on}" target=_blank></form><script>f.submit();document.title='sent'</script>`,
    // The visitor's press is fresh as the script posts: its activation.
    'fresh-press': `<form id=f method=post action="${on}"></form><button id=go onclick="f.submit()">Go</button>`,
  };
  return `<!doctype html><title>trying</title>${body[kind] ?? ''}`;
}

/** A host that isn't Tycho's: every request recorded; the sample by range
 *  at `/file/…`; the switch's pages at `/attack/<kind>`. */
function startHost(port: number, host: string): Promise<Server> {
  const sample = readFileSync(SAMPLE);
  const modified = statSync(SAMPLE).mtime.toUTCString();
  const server = createServer((req: IncomingMessage, res: ServerResponse) => {
    const url = new URL(req.url ?? '/', 'http://x');
    heard.push({ at: `${host}:${port}`, method: req.method ?? '', path: url.pathname });
    const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Allow-Headers': '*', 'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges, Last-Modified', 'Cross-Origin-Resource-Policy': 'cross-origin' };
    if (req.method === 'OPTIONS') return void res.writeHead(204, cors).end();
    if (url.pathname.startsWith('/attack/')) return void res.writeHead(200, { 'Content-Type': 'text/html' }).end(attackPage(url.pathname.slice('/attack/'.length)));
    if (url.pathname.startsWith('/file/')) {
      const range = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? '');
      const base = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Last-Modified': modified };
      if (!range) return void res.writeHead(200, { ...base, 'Content-Length': sample.length }).end(req.method === 'HEAD' ? undefined : sample);
      const start = range[1] === '' ? sample.length - Number(range[2]) : Number(range[1]);
      const end = range[1] === '' || range[2] === '' ? sample.length - 1 : Math.min(Number(range[2]), sample.length - 1);
      const part = sample.subarray(start, end + 1);
      return void res.writeHead(206, { ...base, 'Content-Length': part.length, 'Content-Range': `bytes ${start}-${end}/${sample.length}` }).end(req.method === 'HEAD' ? undefined : part);
    }
    res.writeHead(200, { ...cors, 'Content-Type': url.pathname.endsWith('.html') ? 'text/html' : 'text/plain' }).end('');
  });
  if (host === '127.0.0.1') server.on('connection', () => (secondConnections += 1));
  server.on('upgrade', (req, socket) => {
    heard.push({ at: `${host}:${port}`, method: 'UPGRADE', path: new URL(req.url ?? '/', 'http://x').pathname });
    socket.destroy();
  });
  return new Promise((resolve) => server.listen(port, host, () => resolve(server)));
}
const heardAt = (prefix: string) => heard.filter((entry) => entry.path.startsWith(prefix));

// ------------------------------------------------------------ in the page

interface TrustRow {
  label: string;
  value: string;
  note: string | null;
}
interface TrustView {
  title: string;
  scope: string;
  remote: boolean;
  lead: string;
  fetched: TrustRow;
  kinds: { label: string; files: string; size: string }[];
  device: TrustRow | null;
  remoteRead: TrustRow | null;
  blocked: { value: string; rows: { host: string; kind: string; count: string }[]; more: string | null };
  sent: TrustRow;
  kept: (TrustRow & { file: string | null; remove: string | null })[];
  offline: string | null;
  xlsx: { state: string; text: string; button: string | null } | null;
  foot: string | null;
  remoteNote: string | null;
  webkit: string | null;
  rule: string[];
  ruleWhere: string;
  limits: string;
  news: { id: number; text: string } | null;
}
interface Frame {
  engine: { state: string; text: string; retry: boolean };
  file: { name: string; sample: boolean } | null;
  message: { text: string; error: boolean } | null;
  /** The bar's or the first box's answer to a line. */
  answer: { kind: string; text: string } | null;
  notice: { text: string } | null;
  trust: TrustView;
}
interface Logged {
  t: number;
  engine: string;
  text: string;
  offline: string | null;
  foot: string | null;
  news: { id: number; text: string } | null;
  file: boolean;
}
type Global = {
  __tv: { violations: { directive: string; blocked: string }[]; frames: Logged[]; flushes: number[]; rafTs: number; counts: { fetched: { path: string; size: number; worker: boolean }[] } | null };
  __tvFrame?: Frame;
  __tychoView?: { source: { kind: string; name: string } } | null;
  __tychoViews?: { tasks: unknown[] };
  __tychoStopEngine?: () => void;
  __tychoCommand?: (text: string) => void;
  __tychoProfileAsk?: (columns: string[]) => void;
  __tychoProfile?: { profiles: { column: string }[] } | null;
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array> };
};

/** The init script: the page's violations kept; each frame the app
 *  publishes logged (its trust and engine); each hand-in of the page's
 *  counts tagged with the frame it ran in; the save dialog hidden (an
 *  export goes out as a download); and, when asked, a request refused
 *  before the entry module runs, `navigator.onLine` false, and the engine's
 *  lockdown left off. */
function instrument({ early, offlineStub, loose }: { early: string | null; offlineStub: boolean; loose: boolean }): void {
  const g = globalThis as unknown as Global;
  g.__tv = { violations: [], frames: [], flushes: [], rafTs: -1, counts: null };
  document.addEventListener('securitypolicyviolation', (event) => void g.__tv.violations.push({ directive: event.effectiveDirective, blocked: event.blockedURI }));
  const parse = JSON.parse;
  JSON.parse = function (text: string, ...rest: unknown[]) {
    const value = parse.call(this, text, ...(rest as []));
    if (value && typeof value === 'object' && 'trust' in value && 'engine' in value) g.__tvFrame = value as Frame;
    return value;
  };
  const stringify = JSON.stringify;
  JSON.stringify = function (value: unknown, ...rest: unknown[]) {
    if (value && typeof value === 'object' && 'fetched' in value && 'blocked' in value && 'webkit' in value) {
      g.__tv.flushes.push(g.__tv.rafTs);
      g.__tv.counts = value as Global['__tv']['counts'];
    }
    return stringify.call(this, value, ...(rest as []));
  };
  // Each frame's callbacks share its timestamp: a hand-in is tagged with it.
  const raf = globalThis.requestAnimationFrame.bind(globalThis);
  // The frame the page holds, read each animation frame (the page updates
  // the parsed frame in place): a row whenever what's logged changes.
  let last = '';
  const read = () => {
    const frame = g.__tvFrame;
    try {
      if (!frame) return;
      const row: Logged = { t: performance.now(), engine: frame.engine.state, text: frame.engine.text, offline: frame.trust.offline, foot: frame.trust.foot, news: frame.trust.news, file: frame.file !== null };
      const key = stringify.call(JSON, { ...row, t: 0 });
      if (key !== last) {
        last = key;
        g.__tv.frames.push(row);
      }
    } catch {
      // A frame mid-change: read again next frame.
    } finally {
      raf(read);
    }
  };
  raf(read);
  globalThis.requestAnimationFrame = (callback) =>
    raf((at) => {
      g.__tv.rafTs = at;
      callback(at);
    });
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => undefined });
  // Never from a new tab's `about:blank`, which has no policy.
  if (early && window === window.top && location.protocol === 'http:') void fetch(early, { mode: 'no-cors' }).catch(() => {});
  if (offlineStub) Object.defineProperty(Navigator.prototype, 'onLine', { configurable: true, get: () => false });
  if (loose) {
    let bridge: Global['__tychoBridge'];
    Object.defineProperty(globalThis, '__tychoBridge', {
      configurable: true,
      get: () => bridge,
      set(given: NonNullable<Global['__tychoBridge']>) {
        const { query } = given;
        given.query = (...call: [string, number]) => {
          const [sql] = call;
          if (sql === 'SET enable_external_access = false' || sql === 'SET lock_configuration = true') return query.call(given, 'SELECT 1', call[1]);
          if (sql.startsWith("SELECT current_setting('enable_external_access') AS access")) return query.call(given, "SELECT false AS access, true AS locked, true AS directories, 'left off by the trust check' AS listed", call[1]);
          return query.apply(given, call);
        };
        bridge = given;
      },
    });
  }
}

const detail = (value: unknown) => (typeof value === 'string' ? value : (JSON.stringify(value) ?? String(value))).slice(0, 300);
async function until<T>(what: string, get: () => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await get();
    if (test(value)) return value;
    if (Date.now() > end) throw new Error(`timed out: ${what}; at ${detail(value)}`);
    await new Promise((resolve) => setTimeout(resolve, 100)); // wait: poll
  }
}
const frame = (page: Page) => page.evaluate(() => (globalThis as unknown as Global).__tvFrame ?? null);
const trust = async (page: Page) => (await frame(page))?.trust ?? null;
const view = (page: Page) => page.evaluate(() => (globalThis as unknown as Global).__tychoView ?? null);
const idle = (page: Page) => until('no task under way', () => page.evaluate(() => ((globalThis as unknown as Global).__tychoViews?.tasks.length ?? 0) === 0), (quiet) => quiet, TIMEOUT);
const firstFrame = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: TIMEOUT });
const locked = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('tycho:engine-locked').length > 0, null, { timeout: TIMEOUT });
const reactIn = (page: Page) => page.evaluate(() => Object.keys(document.querySelector('#first [role=combobox]') ?? {}).some((key) => key.startsWith('__react')) || document.documentElement.hasAttribute('data-file'));
/** The page loaded: the first frame, the engine locked, React in, and the
 *  app's offline line (the faces settled). */
async function load(page: Page, query: string | null = '?bench'): Promise<Response | null> {
  const response = query === null ? null : await page.goto(`${APP}/${query}`);
  await firstFrame(page);
  await locked(page);
  await page.waitForFunction(() => Object.keys(document.querySelector('#first [role=combobox]') ?? {}).some((key) => key.startsWith('__react')), null, { timeout: TIMEOUT });
  await until('the page loaded (the offline line)', () => trust(page), (t) => t?.offline != null, TIMEOUT);
  return response;
}
async function openSample(page: Page): Promise<void> {
  await page.click('#first [data-action=sample]');
  await until('the sample open', () => view(page), (v) => v?.source.kind === 'sample', TIMEOUT);
}
async function dropFile(page: Page, file: string): Promise<void> {
  const fileName = file.split('/').at(-1)!;
  const input = await page.evaluateHandle(() => {
    const node = document.createElement('input');
    node.type = 'file';
    node.hidden = true;
    document.body.append(node);
    return node;
  });
  await input.asElement()!.setInputFiles(file);
  await page.evaluate((node) => {
    const transfer = new DataTransfer();
    transfer.items.add((node as HTMLInputElement).files![0]!);
    for (const type of ['dragenter', 'dragover', 'drop'])
      document.querySelector('#table-slot canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (node as HTMLInputElement).remove();
  }, input);
  await until(`${fileName} open`, () => view(page), (v) => v?.source.name === fileName, TIMEOUT);
}
/** Drops `file` with no wait for it to open. */
async function dropWorkbook(page: Page, file: string): Promise<void> {
  const input = await page.evaluateHandle(() => {
    const node = document.createElement('input');
    node.type = 'file';
    node.hidden = true;
    document.body.append(node);
    return node;
  });
  await input.asElement()!.setInputFiles(file);
  await page.evaluate((node) => {
    const transfer = new DataTransfer();
    transfer.items.add((node as HTMLInputElement).files![0]!);
    for (const type of ['dragenter', 'dragover', 'drop'])
      document.querySelector('#table-slot canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (node as HTMLInputElement).remove();
  }, input);
}
const kept = (page: Page) =>
  page.evaluate(() => {
    const at = document.querySelector('[data-last-answer]');
    return at && { command: at.querySelector('[data-command]')?.textContent ?? null, reply: at.querySelector('[data-reply]')?.textContent ?? '' };
  });
/** A line sent through the bar, then Enter; its answer waited for. */
async function send(page: Page, text: string): Promise<string> {
  for (let tries = 0; !(await page.$('#command-bar [role=combobox]')); tries++) {
    if (tries === 5) throw new Error("the command bar didn't open");
    await page.keyboard.press(`${MOD}+K`);
    await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
  }
  await page.evaluate((line) => {
    const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]')!;
    input.focus();
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, line);
    input.setSelectionRange(line.length, line.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true }));
  }, text);
  await page.keyboard.press('Enter');
  const got = await until(`the answer to ${text}`, () => kept(page), (k) => k?.command === text && k.reply !== '' && !/^Reading the /.test(k.reply), TIMEOUT);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  return got!.reply;
}
async function exportCsv(page: Page): Promise<number> {
  const [download] = await Promise.all([page.waitForEvent('download', { timeout: TIMEOUT }), page.evaluate(() => (globalThis as unknown as Global).__tychoCommand!('export csv'))]);
  return statSync(await download.path()).size;
}
/** An address typed in the first screen's box, each ask allowed. */
async function openAddress(page: Page, address: string, fileName: string): Promise<void> {
  await page.focus('#first [role=combobox]');
  await page.keyboard.type(address);
  await page.keyboard.press('Enter');
  for (let presses = 0; presses < 3; presses++) {
    const opened = await until('the address open or asking', async () => ({ view: await view(page), ask: (await page.$('[data-ask-allow]')) !== null }), (s) => s.view?.source.name === fileName || s.ask, TIMEOUT);
    if (opened.view?.source.name === fileName) return;
    await page.click('[data-ask-allow]');
  }
}
/** The switch turned on by its form, then the page it lands on left only
 *  once DuckDB has locked: a page left while DuckDB loads prints the load's
 *  abort (Firefox), the page being left, not the step. */
async function switchOn(page: Page): Promise<void> {
  await turnSwitchOn(page, APP);
  await firstFrame(page);
  await locked(page);
}
/** The switch turned off by its own form, as the globe's menu posts it. */
async function turnOff(page: Page): Promise<void> {
  await Promise.all([
    page.waitForNavigation({ timeout: TIMEOUT }),
    page.evaluate(() => {
      const form = document.createElement('form');
      form.method = 'post';
      form.action = '/remote/off';
      document.body.append(form);
      form.submit();
    }),
  ]);
}
const isRemote = (page: Page) => page.evaluate(() => document.documentElement.hasAttribute('data-remote'));
/** The section's text as drawn, whitespace made one space. */
const sectionText = (page: Page) => page.evaluate(() => (document.getElementById('connections')?.innerText ?? '').replace(/\s+/g, ' ').trim());
/** The Engine tab opened at the section by the status bar's door. */
async function openSection(page: Page): Promise<void> {
  // The status bar draws both states' doors, one hidden by the page's mark.
  await page.click('footer [data-action=connections]:visible');
  await page.waitForFunction(() => document.activeElement?.id === 'connections', null, { timeout: STEP });
}
const norm = (text: string) => text.replace(/\s+/g, ' ').trim();
/** The most hand-ins of the page's counts in one frame. */
const mostInAFrame = (page: Page) =>
  page.evaluate(() => {
    const per = new Map<number, number>();
    for (const at of (globalThis as unknown as Global).__tv.flushes) per.set(at, (per.get(at) ?? 0) + 1);
    return { calls: (globalThis as unknown as Global).__tv.flushes.length, most: Math.max(0, ...per.values()) };
  });

// ------------------------------------------------------------ a run

interface Run {
  browser: string;
  context: BrowserContext;
  page: Page;
  /** Every request any page or worker of the context started. */
  requests: { method: string; url: string }[];
  /** Each response from the page's origin, its body's size once read. */
  responses: { url: string; status: number; size: Promise<number | null> }[];
  errors: string[];
  /** The step under way, which each console error is filed under. */
  during: string;
  close(): Promise<void>;
}
const LEFT: string[] = [];
/** The runs of the scenario under way, for the origin's audit. */
let current: Run[] = [];
const ENGINES: Record<string, BrowserType> = { chromium, firefox, webkit };

async function open(browser: string, options: { viewport?: { width: number; height: number }; disk?: boolean; early?: string | null; offlineStub?: boolean; loose?: boolean } = {}): Promise<Run> {
  const settings = { viewport: options.viewport ?? WIDE, acceptDownloads: true };
  const profile = options.disk ? mkdtempSync(join(tmpdir(), `tycho-trust-${browser}-`)) : null;
  if (profile) LEFT.push(profile);
  const type = ENGINES[browser]!;
  const launched = profile ? null : await type.launch();
  const context = launched ? await launched.newContext(settings) : await type.launchPersistentContext(profile!, settings);
  await context.addInitScript(instrument, { early: options.early ?? null, offlineStub: options.offlineStub ?? false, loose: options.loose ?? false });
  const run: Run = {
    browser,
    context,
    page: null as unknown as Page,
    requests: [],
    responses: [],
    errors: [],
    during: '',
    close: () => (launched ? launched.close() : context.close()),
  };
  const watch = (page: Page) => {
    page.on('pageerror', (error) => run.errors.push(`[${run.during}] ${error.message}`));
    page.on('console', (message) => {
      if (message.type() === 'error') run.errors.push(`[${run.during}] ${message.text()}`);
    });
  };
  context.on('page', watch);
  context.on('request', (request) => {
    if (!/^(data|blob|about):/.test(request.url())) run.requests.push({ method: request.method(), url: request.url() });
  });
  context.on('response', (response) => {
    if (!response.url().startsWith(APP)) return;
    run.responses.push({ url: response.url(), status: response.status(), size: response.body().then((body) => body.length, () => null) });
  });
  const given = context.pages()[0];
  run.page = given ?? (await context.newPage());
  if (given) watch(given);
  current.push(run);
  return run;
}

/** A step: its failure is a failed check, and the scenario goes on. */
async function step(run: Run, what: string, action: () => Promise<unknown>): Promise<void> {
  run.during = what;
  try {
    await action();
  } catch (error) {
    check(run.browser, what, false, error instanceof Error ? error.message.split('\n')[0] : String(error));
  }
}
/** The console's errors, but a refusal the step made on purpose, and the
 *  two lines WebKit prints while a page is left as DuckDB reads. */
function consoleClean(run: Run, allowed: RegExp[] = []): void {
  const leaving = /Cannot load blob:.*access control checks|NotReadableError/;
  // A step that leaves its page ("leaving: …") prints what DuckDB's worker
  // says as it's cut off, in any browser: the page being left.
  const left = run.errors.filter((error) => !allowed.some((pattern) => pattern.test(error)) && !(run.browser === 'webkit' && leaving.test(error)) && !error.startsWith('[leaving: '));
  check(run.browser, 'no console error but those the steps made', left.length === 0, left.slice(0, 4).join(' || '));
}
/** A refusal the policy makes, in any browser's words. */
const REFUSAL = /Content[- ]Security[- ]Policy|Trusted ?Script|Trusted Type|can.t establish a connection|Refused to|blocked by|violates|CSP|access control checks|Failed to load resource|NetworkError|Load failed|net::ERR_|due to access control/i;

// ------------------------------------------------------------ the scenarios

async function headers(browser: string): Promise<void> {
  const run = await open(browser);
  const { page } = run;
  try {
    const same = (where: string, got: Record<string, string>, policy: string) => {
      check(browser, `${where}: the policy as the module writes it`, got['content-security-policy'] === policy, got['content-security-policy'] ?? 'none');
      const wrong = Object.entries(BESIDE).filter(([header, value]) => got[header.toLowerCase()] !== value);
      check(browser, `${where}: the headers beside it`, wrong.length === 0, wrong.map(([header]) => `${header}: ${got[header.toLowerCase()] ?? 'none'}`).join('; '));
    };
    const assets: Response[] = [];
    page.on('response', (response) => void (new URL(response.url()).pathname.startsWith('/assets/') && assets.push(response)));
    const strict = await page.goto(`${APP}/`);
    same('the strict page', await strict!.allHeaders(), pagePolicy('strict'));
    await firstFrame(page);
    const asset = assets.find((response) => response.url().endsWith('.js'));
    if (check(browser, 'an asset answered', asset !== undefined)) same('an asset', await asset!.allHeaders(), REST_POLICY);
    for (const file of ['/llms.txt', '/llms-actions.json']) {
      const got = await page.goto(`${APP}${file}`);
      check(browser, `${file} answered`, got?.status() === 200, String(got?.status()));
      same(file, await got!.allHeaders(), REST_POLICY);
    }
    await turnSwitchOn(page, APP);
    const remote = await page.goto(`${APP}/`);
    check(browser, 'the remote page is marked', await isRemote(page));
    same('the remote page', await remote!.allHeaders(), pagePolicy('remote'));
    await turnOff(page);
    const back = await page.goto(`${APP}/`);
    same('the strict page again', await back!.allHeaders(), pagePolicy('strict'));
    // The Worker itself (`wrangler dev`), as production answers: the
    // preview answers any path with the page (Vite's fallback), so a 404 is
    // the Worker's alone. Over `http` its cookie (`__Host-`, `Secure`) can't
    // be set, so its remote page is its unit tests' (`worker/test/`).
    const worker = WORKER!;
    const page2 = await run.context.newPage();
    const served: Response[] = [];
    page2.on('response', (response) => void (new URL(response.url()).pathname.startsWith('/assets/') && served.push(response)));
    const wpage = await page2.goto(worker.url);
    same('the Worker: the strict page', await wpage!.allHeaders(), pagePolicy('strict'));
    await firstFrame(page2);
    const wasset = served.find((response) => response.url().endsWith('.js'));
    if (check(browser, 'the Worker: an asset answered', wasset !== undefined)) same('the Worker: an asset', await wasset!.allHeaders(), REST_POLICY);
    const missing = await page2.goto(new URL('/assets/no-such-file.js', worker.url).href);
    check(browser, 'the Worker: a 404 is a 404', missing?.status() === 404, String(missing?.status()));
    same('the Worker: a 404', await missing!.allHeaders(), REST_POLICY);
    const routes = await page2.goto(new URL('/llms.txt', worker.url).href);
    same('the Worker: /llms.txt', await routes!.allHeaders(), REST_POLICY);
  } finally {
    await run.close();
  }
}

async function tour(browser: string): Promise<void> {
  const run = await open(browser, { offlineStub: true });
  const { page } = run;
  try {
    let prerendered = '';
    let loadedAt = 0;
    await step(run, 'the page loads', async () => {
      const response = await page.goto(`${APP}/?bench`);
      prerendered = (await response?.text()) ?? '';
      await firstFrame(page);
      check(browser, "the status bar's line is text before React", await page.evaluate(() => document.querySelector('footer [data-where-from]') !== null && document.querySelector('footer [data-action=connections]') === null));
      await load(page, null);
      loadedAt = await page.evaluate(() => Math.max(...performance.getEntriesByName('tycho:engine-locked').map((mark) => mark.startTime)));
    });
    check(browser, 'nothing of the offline words prerendered', !prerendered.includes('no longer need') && !prerendered.includes('data-first-foot'), `${prerendered.length} characters`);
    check(browser, 'no door prerendered', !prerendered.includes('data-action="connections"'));
    await step(run, 'the offline line only once loaded', async () => {
      // The log is read each animation frame: wait for it to hold the line.
      await until('the log holding the line', () => page.evaluate(() => (globalThis as unknown as Global).__tv.frames.some((f) => f.offline !== null)), (held) => held, STEP);
      const frames = await page.evaluate(() => (globalThis as unknown as Global).__tv.frames);
      const first = frames.find((f) => f.offline !== null);
      check(browser, 'the offline line first comes once DuckDB is locked', first !== undefined && first.t >= loadedAt && first.engine === 'ready', `at ${first?.t.toFixed(0)} ms, locked at ${loadedAt.toFixed(0)} ms`);
      check(browser, 'the offline line unmoved by navigator.onLine false', (await trust(page))?.offline === WORDS.offline && (await page.evaluate(() => navigator.onLine)) === false);
      await page.evaluate(() => window.dispatchEvent(new Event('offline')));
      // wait: fixed, an `offline` event must change nothing, so nothing is waited for
      await page.waitForTimeout(500);
      check(browser, 'the offline line unmoved by an offline event', (await trust(page))?.offline === WORDS.offline);
      const foot = await page.locator('[data-first-foot]').innerText();
      check(browser, "the first screen's foot", norm(foot) === WORDS.foot, foot);
      check(browser, 'the live region says it', (await page.locator('[data-trust-news]').textContent()) === WORDS.offline);
    });
    check(browser, "the first screen's line is text with no file", await page.evaluate(() => document.querySelector('footer [data-where-from]') !== null && document.querySelector('[data-action=connections]') === null));
    await step(run, 'the sample opened and worked', async () => {
      await openSample(page);
      await send(page, 'filter launch_date > 2000-01-01');
      await send(page, 'sort launch_date desc');
      await idle(page);
      await send(page, 'group orbit');
      await idle(page);
      await page.evaluate(() => (globalThis as unknown as Global).__tychoProfileAsk!(['orbit']));
      await until('the profile', () => page.evaluate(() => (globalThis as unknown as Global).__tychoProfile?.profiles.some((p) => p.column === 'orbit') ?? false), (got) => got, TIMEOUT);
      await panel(page, 'log', true);
      for (const tab of await page.$$('[role=tab]')) await tab.click();
      await exportCsv(page);
    });
    await step(run, 'the door opens the section', async () => {
      check(browser, "the status bar's line is a button with a file", (await page.locator('footer [data-action=connections]:visible').count()) === 1);
      await openSection(page);
      check(browser, 'the section takes the focus', true);
    });
    await step(run, "the section's words, the crate's", async () => {
      const t = (await trust(page))!;
      const text = await sectionText(page);
      const words: [string, string, string][] = [
        ['its name', t.title, WORDS.title],
        ['its scope', t.scope, WORDS.scope],
        ['the rule in one sentence', t.lead, WORDS.lead(HOST)],
        ["what it doesn't cover", t.limits, WORDS.limits],
        ['"Sent"', t.sent.note ?? '', WORDS.sent],
        ['the offline line', t.offline ?? '', WORDS.offline],
      ];
      for (const [what, got, want] of words) check(browser, `${what}: the crate's words, drawn`, got === want && text.includes(norm(want)), got);
      check(browser, '"Sent" draws no figure', t.sent.value === 'No figure');
      check(browser, "Safari's line in WebKit alone", browser === 'webkit' ? t.webkit === WORDS.webkit && text.includes(norm(WORDS.webkit)) : t.webkit === null, String(t.webkit));
      check(browser, 'nothing refused', t.blocked.value === 'None' && t.blocked.rows.length === 0, t.blocked.value);
      await page.click('#connections [aria-controls=connections-rule]');
      const rule = await page.locator('#connections-rule pre').innerText();
      check(browser, "the rule's text, the module's for the strict page", norm(rule) === norm(ruleLines(pagePolicy('strict')).join(' ')), rule.slice(0, 120));
      check(browser, "where the browser shows the rule: the crate's words, drawn", t.ruleWhere === WORDS.ruleWhere && (await sectionText(page)).includes(norm(WORDS.ruleWhere)), t.ruleWhere);
    });
    await step(run, "the section's counts against what Playwright heard", async () => {
      const ownPath = (address: string) => {
        const url = new URL(address);
        url.searchParams.delete('retry');
        return url.pathname + url.search;
      };
      const failed = new Set<string>();
      const answered = new Map<string, number | null>();
      for (const response of run.responses) {
        if (response.status >= 400) failed.add(ownPath(response.url));
        else answered.set(ownPath(response.url), Math.max(answered.get(ownPath(response.url)) ?? 0, (await response.size) ?? -Infinity));
      }
      // The export's file and the page's own download aren't fetched.
      const paths = [...answered.keys()].filter((path) => !path.startsWith('/remote/'));
      const got = await until('the section counting what Playwright heard', () => trust(page), (t) => t?.fetched.value.startsWith(`${paths.length} files`) ?? false, STEP).catch(() => trust(page));
      check(browser, "the files fetched: the section's count is Playwright's", got!.fetched.value.startsWith(`${paths.length} files`), `${got!.fetched.label} · ${got!.fetched.value}; Playwright: ${paths.length} (${paths.map((p) => p.replace(/-[\w-]{8}\./, '-<hash>.')).join(', ')})`);
      check(browser, `"Fetched from ${HOST}"`, got!.fetched.label === `Fetched from ${HOST}`, got!.fetched.label);
      // A body the browser streams (DuckDB's wasm, compiled as it comes;
      // the sample) reads as 0 to Playwright: the built file's size is its
      // decoded size.
      const sizes = paths.map((path) => {
        const read = answered.get(path);
        if (read !== 0) return read;
        try {
          return statSync(join(WEB, 'dist', new URL(path, APP).pathname)).size;
        } catch {
          return read;
        }
      });
      if (sizes.every((size) => typeof size === 'number' && size >= 0)) {
        const total = sizes.reduce<number>((sum, size) => sum + (size as number), 0);
        const counted = (await page.evaluate(() => (globalThis as unknown as Global).__tv.counts?.fetched ?? [])) ?? [];
        const differ = paths.filter((path, at) => counted.find((file) => file.path === path)?.size !== sizes[at]).map((path) => `${path.replace(/-[\w-]{8}\./, '-<hash>.')}: the page ${counted.find((file) => file.path === path)?.size}, Playwright ${sizes[paths.indexOf(path)]}`);
        check(browser, "the size fetched: the section's is Playwright's bodies", got!.fetched.value.endsWith(sizeText(total)) && differ.length === 0, `${got!.fetched.value}; Playwright ${sizeText(total)}; ${differ.join('; ')}`);
      } else name(browser, 'the size fetched', `Playwright couldn't read ${sizes.filter((size) => typeof size !== 'number' || size < 0).length} bodies (a worker's, in this browser): the count alone compared`);
      await page.click('#connections [aria-controls=connections-kinds]');
      const kinds = await page.locator('[data-trust-kind]').count();
      check(browser, 'the files by kind, four', kinds === 4 && got!.kinds.length === 4, got!.kinds.map((k) => `${k.label.split(':')[0]} ${k.files} ${k.size}`).join(' | '));
    });
    await step(run, 'a file dropped: read from the device, no request', async () => {
      const csv = join(mkdtempSync(join(tmpdir(), 'tycho-trust-')), 'orders.csv');
      writeFileSync(csv, `id,placed,amount,city\n${Array.from({ length: 500 }, (_, i) => `${i + 1},2026-0${(i % 9) + 1}-1${i % 9},${(i * 7) % 100}.50,${['Hilo', 'Kona', 'Lihue'][i % 3]}`).join('\n')}\n`);
      const from = run.requests.length;
      await dropFile(page, csv);
      await send(page, 'filter amount > 50');
      const t = await until('"Read from your device"', () => trust(page), (x) => x?.device != null, STEP);
      check(browser, '"Read from your device", the file named', t!.device!.label === 'Read from your device' && (t!.device!.note ?? '').startsWith('orders.csv, read from the disk: no network'), `${t!.device!.value}; ${t!.device!.note}`);
      const asked = run.requests.slice(from);
      check(browser, 'a dropped file asks nothing of the network', asked.length === 0, asked.map((r) => r.url).join(', '));
    });
    await step(run, 'the page updates at most once a frame', async () => {
      const { calls, most } = await mostInAFrame(page);
      check(browser, "the page's counts handed in at most once a frame", calls > 0 && most <= 1, `${calls} hand-ins, at most ${most} in a frame`);
    });
    const violations = await page.evaluate(() => (globalThis as unknown as Global).__tv.violations);
    check(browser, 'no violation in the whole tour (Trusted Types enforced)', violations.length === 0, violations.map((v) => `${v.directive} ${v.blocked}`).join(', '));
    consoleClean(run);
  } finally {
    await run.close();
  }
  // At a phone: the file head's door into the sheet, and the foot.
  const phone = await open(browser, { viewport: PHONE });
  try {
    await step(phone, 'at a phone', async () => {
      await load(phone.page);
      check(browser, "a phone's foot", norm(await phone.page.locator('[data-first-foot]').innerText()) === WORDS.foot);
      await openSample(phone.page);
      await phone.page.locator('header .sm\\:hidden').first().click();
      await phone.page.waitForSelector('[data-file-head] [data-action=connections]', { timeout: STEP });
      await phone.page.click('[data-file-head] [data-action=connections]');
      await phone.page.waitForFunction(() => document.activeElement?.id === 'connections', null, { timeout: STEP });
      // The sheet slides up: read once it has settled in view.
      const box = await until('the section in view', () => phone.page.locator('#connections').boundingBox(), (b) => b !== null && b.y >= 0 && b.y < PHONE.height, 5000).catch(() => phone.page.locator('#connections').boundingBox());
      check(browser, "a phone's file head opens the sheet at the section", box !== null && box.width <= PHONE.width && box.y >= 0 && box.y < PHONE.height, JSON.stringify(box));
    });
    consoleClean(phone);
  } finally {
    await phone.close();
  }
}

async function refused(browser: string): Promise<void> {
  const early = `${SECOND}/refused/${browser}/early`;
  const run = await open(browser, { early });
  const { page } = run;
  try {
    await step(run, 'the page loads, one refused before its entry module', async () => {
      await load(page);
      await openSample(page);
      await openSection(page);
    });
    await step(run, 'the refusal before the entry module', async () => {
      const t = await until('the counts in', () => trust(page), (x) => x !== null && x.fetched.value !== '', STEP);
      const shown = t!.blocked.rows.some((row) => row.host === SECOND_HOST);
      if (browser === 'chromium') check(browser, 'shown from the buffered reports', shown, t!.blocked.rows.map((r) => r.host).join(', '));
      else {
        check(browser, 'not shown, as the section and README say', !shown);
        name(browser, 'a refusal before the entry module', 'not shown: this browser buffers no report');
      }
    });
    let before = '';
    // Whether this browser reports a refusal in DuckDB's worker: Chromium
    // and Firefox do, WebKit by its version (27.2 does, the Safari Tycho
    // was built against didn't).
    let workerReports = browser !== 'webkit';
    await step(run, 'a long address cut to its host, inert', async () => {
      await page.evaluate((to) => void fetch(to, { mode: 'no-cors' }).catch(() => {}), `http://long.example/${'a'.repeat(5000)}?secret=1#fragment`);
      const t = await until('the long one a row', () => trust(page), (x) => x?.blocked.rows.some((r) => r.host === 'long.example') ?? false, STEP);
      check(browser, 'its row, the host alone', t!.blocked.rows.some((r) => r.host === 'long.example' && r.kind === 'connect'), t!.blocked.rows.map((r) => r.host).join(', '));
      const drawn = await page.evaluate(() => ({ links: document.querySelectorAll('[data-trust-blocked] a, [data-trust-blocked] [href]').length, text: document.querySelector('[data-trust-blocked]')?.textContent ?? '' }));
      check(browser, 'no link in the refusals', drawn.links === 0);
      check(browser, 'an address cut to its host', !drawn.text.includes('secret') && !drawn.text.includes('aaaa') && !drawn.text.includes('/refused/'), drawn.text.slice(0, 200));
    });
    await step(run, "DuckDB's worker's refusals", async () => {
      const tried = await workerFetch(page, 'https://worker.example/w');
      check(browser, "a fetch tried in DuckDB's worker", tried > 0, `${tried} workers`);
      if (browser === 'webkit') {
        // A WebKit that reports none: 1.5 s with nothing arriving.
        const t = await until("the worker's refusal shown", () => trust(page), (x) => x !== null && hasHost(x, 'worker.example'), 1500).catch(() => trust(page));
        workerReports = hasHost(t!, 'worker.example');
        check(browser, "WebKit: the line said until the worker's refusal is heard", t!.webkit === (workerReports ? null : WORDS.webkit), `${workerReports ? 'shown' : 'not shown'}; line ${t!.webkit === null ? 'withdrawn' : 'said'}`);
        name(browser, "a refusal in DuckDB's worker", workerReports ? "shown: this WebKit reports it; the line withdrawn" : "not shown: this WebKit reports none; the section's line says so");
      } else {
        const t = await until("the worker's refusal shown", () => trust(page), (x) => x !== null && hasHost(x, 'worker.example'), STEP).catch(() => trust(page));
        check(browser, "the worker's refusal shown", hasHost(t!, 'worker.example'));
      }
      before = (await trust(page))!.blocked.value;
    });
    await step(run, 'the counts across a restart of DuckDB', async () => {
      const mark = await page.evaluate(() => (globalThis as unknown as Global).__tv.frames.length);
      await page.evaluate(() => (globalThis as unknown as Global).__tychoStopEngine!());
      await until('the engine down', () => page.evaluate((m) => (globalThis as unknown as Global).__tv.frames.slice(m).some((f) => f.engine !== 'ready'), mark), (down) => down, STEP);
      await until('the engine ready, the file back', async () => ({ f: await frame(page), v: await view(page) }), (s) => s.f?.engine.state === 'ready' && s.v?.source.kind === 'sample' && s.f.trust.offline !== null, TIMEOUT);
      const t = (await trust(page))!;
      check(browser, 'the counts carried on', t.blocked.value === before, `${before} → ${t.blocked.value}`);
      await workerFetch(page, 'https://second.example/w');
      if (!workerReports) return name(browser, "the new worker's refusals", 'not shown in this WebKit');
      const after = await until("the new worker's refusal shown", () => trust(page), (x) => x !== null && hasHost(x, 'second.example'), STEP).catch(() => trust(page));
      check(browser, "the new worker's listener in place", hasHost(after!, 'second.example'));
    });
    await step(run, 'a flood merged and capped', async () => {
      await page.evaluate(({ second, distinct }) => {
        for (let i = 0; i < 500; i++) void fetch(`${second}/refused/flood`, { mode: 'no-cors' }).catch(() => {});
        for (const host of distinct) {
          void fetch(`https://${host}/x`, { mode: 'no-cors' }).catch(() => {});
          const image = new Image();
          image.src = `https://${host}/p.png`;
        }
      }, { second: SECOND, distinct: Array.from({ length: 8 }, (_, i) => `site${i}.example`) });
      const t = await until('the flood counted', () => trust(page), (x) => (x?.blocked.more ?? '').startsWith('and '), STEP);
      const mine = await page.evaluate(() => (globalThis as unknown as Global).__tv.violations.filter((v) => /^(https?|wss?):/.test(v.blocked)).length);
      // The worker's two, where the browser reports them.
      // Less the refusal before the entry module, where the browser keeps
      // no report of it (the check's own listener heard it).
      const expected = mine + (workerReports ? 2 : 0) - (browser === 'chromium' ? 0 : 1);
      const total = t!.blocked.value;
      check(browser, 'five sites shown, the rest said', t!.blocked.rows.length <= 10 && new Set(t!.blocked.rows.map((r) => r.host)).size === 5 && /^and \d+ more sites?, /.test(t!.blocked.more ?? ''), `${t!.blocked.rows.map((r) => `${r.host} ${r.kind} ${r.count}`).join(', ')}; ${t!.blocked.more}`);
      const flood = t!.blocked.rows.find((row) => row.host === SECOND_HOST && row.kind === 'connect');
      check(browser, 'one site and kind one row, counted', flood !== undefined && Number(flood.count.replace(/\D/g, '')) >= 500, flood?.count);
      check(browser, "the section's count is every refusal heard", total === `${expected.toLocaleString('en-US')} connections`, `${total}; heard ${mine} on the page; expected ${expected}`);
      const news = await page.evaluate(() => (globalThis as unknown as Global).__tv.frames.map((f) => f.news?.text).filter(Boolean) as string[]);
      check(browser, "the live region named a site's first refusal", news.some((text) => /^Blocked (a connection|connections) to /.test(text)), [...new Set(news)].slice(-2).join(' | '));
      const { calls, most } = await mostInAFrame(page);
      check(browser, 'through the flood, at most one update a frame', most <= 1, `${calls} hand-ins, at most ${most} in a frame`);
    });
    check(browser, 'the second origin heard none of the refusals', heardAt(`/refused/`).length === 0, heardAt('/refused/').map((h) => h.path.slice(0, 60)).join(', '));
    consoleClean(run, [REFUSAL]);
  } finally {
    await run.close();
  }
}
/** Whether `host` is a row, or merged into "and N more". */
const hasHost = (t: TrustView, host: string) => t.blocked.rows.some((row) => row.host === host);
/** A fetch tried in each of the page's workers (DuckDB's), compiled over
 *  the protocol: a worker can't be handed code to evaluate. */
async function workerFetch(page: Page, to: string): Promise<number> {
  let tried = 0;
  for (const worker of page.workers()) {
    try {
      await worker.evaluate((address) => fetch(address, { mode: 'no-cors' }).catch(() => {}), to);
      tried += 1;
    } catch {
      // A worker gone, or one that takes no evaluate.
    }
  }
  return tried;
}

/** Every way the page can ask another host, tried in the page (the bench's list,
 *  but WebRTC, whose constructors are gone, read apart). */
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
    script: (to) => element('script', (node) => node.setAttribute('src', `${to}.js`)),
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
        setTimeout(() => end('set'), 1500);
      }),
    font: (to) => new FontFace('trust-check', `url(${to}.woff2)`).load().then(() => 'loaded', (error: Error) => `rejected ${error.name}`),
    frame: (to) => element('iframe', (node) => (node.src = `${to}.html`)),
    object: (to) => element('object', (node) => (node.data = `${to}.html`)),
    embed: (to) => element('embed', (node) => (node.src = `${to}.html`)),
    video: (to) => element('video', (node) => (node.src = to)),
    audio: (to) => element('audio', (node) => (node.src = to)),
    prefetch: (to) => element('link', (node) => ((node.rel = 'prefetch'), (node.href = to)), document.head),
    preload: (to) => element('link', (node) => ((node.rel = 'preload'), (node.as = 'fetch'), (node.crossOrigin = 'anonymous'), (node.href = to)), document.head),
    modulepreload: (to) => element('link', (node) => ((node.rel = 'modulepreload'), (node.href = `${to}.js`)), document.head),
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
    ping: (to) =>
      settle((end) => {
        const a = document.createElement('a');
        a.href = '#trust-check';
        a.ping = to;
        document.body.appendChild(a);
        a.click();
        // wait: fixed, a ping has no event to hear
        setTimeout(() => end('clicked'), 1500);
      }),
  };
  return (async () => {
    const out: Record<string, string> = {};
    for (const [way, attempt] of Object.entries(tries)) {
      try {
        out[way] = await attempt(base + way);
      } catch (error) {
        out[way] = `threw ${(error as Error).name}`;
      }
    }
    return out;
  })();
}
/** The ways out of DuckDB's worker, each compiled over the protocol. */
const WORKER_TRIES: Record<string, (to: string) => Promise<string>> = {
  fetch: (to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`),
  'fetch-keepalive': (to) => fetch(to, { mode: 'no-cors', keepalive: true, method: 'POST', body: 'x' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`),
  xhr: (to) =>
    new Promise((end) => {
      const x = new XMLHttpRequest();
      x.open('GET', to);
      x.onload = () => end('answered');
      x.onerror = () => end('error event');
      x.send();
    }),
  'xhr-sync': async (to) => {
    try {
      const x = new XMLHttpRequest();
      x.open('GET', to, false);
      x.send();
      return `answered ${x.status}`;
    } catch (error) {
      return `threw ${(error as Error).name}`;
    }
  },
  websocket: (to) =>
    new Promise((end) => {
      const w = new WebSocket(to.replace(/^http/, 'ws'));
      w.onopen = () => end('opened');
      w.onerror = () => end('error event');
    }),
  'import-scripts': async (to) => {
    try {
      (globalThis as unknown as { importScripts(url: string): void }).importScripts(`${to}.js`);
      return 'ran';
    } catch (error) {
      return `threw ${(error as Error).name}`;
    }
  },
};
/** The ways out that leave the page: no directive refuses them. */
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
  'meta-refresh': (to) => {
    const meta = document.createElement('meta');
    meta.httpEquiv = 'refresh';
    meta.content = `0;url=${to}`;
    document.head.appendChild(meta);
  },
};
/** Refused by `form-action`: a form to another host. */
const FORM_AWAY = (to: string) => {
  const form = document.createElement('form');
  form.method = 'post';
  form.action = to;
  document.body.appendChild(form);
  form.submit();
};

async function channels(browser: string): Promise<void> {
  const run = await open(browser);
  const { page } = run;
  try {
    await step(run, 'the page loads, the sample open', async () => {
      await load(page);
      await openSample(page);
      await idle(page);
    });
    await step(run, 'WebRTC gone from the page', async () => {
      const gone = await page.evaluate(() => ['RTCPeerConnection', 'webkitRTCPeerConnection', 'mozRTCPeerConnection'].filter((key) => key in globalThis));
      check(browser, "WebRTC's constructors gone", gone.length === 0, gone.join(', '));
      const whole = await page.evaluate(() => {
        const frame = document.createElement('iframe');
        document.body.appendChild(frame);
        const there = typeof (frame.contentWindow as unknown as { RTCPeerConnection?: unknown }).RTCPeerConnection === 'function';
        frame.remove();
        return there;
      });
      check(browser, "a fresh about:blank frame's realm has them (what the lint line holds)", whole);
      name(browser, "WebRTC in a fresh about:blank frame's realm", "whole: no script of the page makes or reaches a frame, which `web/scripts/page-rules.ts` holds");
    });
    await step(run, 'every way out from the page', async () => {
      const connections = secondConnections;
      const out = await page.evaluate(pageTries, `${SECOND}/hit/${browser}/page/`);
      // wait: fixed, a beacon, a ping, and a hint are sent after the call returns
      await page.waitForTimeout(2000);
      for (const [way, saw] of Object.entries(out)) check(browser, `from the page, ${way}: nothing heard`, heardAt(`/hit/${browser}/page/${way}`).length === 0, saw);
      const bare = secondConnections - connections;
      if (bare > 0) name(browser, 'a bare connection to the second origin (no request), from a hint', `${bare} connections opened, none asked anything`);
    });
    await step(run, "every way out from DuckDB's worker", async () => {
      const workers = page.workers();
      check(browser, "DuckDB's worker there to try from", workers.length > 0, `${workers.length}`);
      for (const [way, attempt] of Object.entries(WORKER_TRIES)) {
        const saw: string[] = [];
        for (const worker of workers) saw.push(await worker.evaluate(attempt, `${SECOND}/hit/${browser}/worker/${way}`).catch((error: Error) => `evaluate failed: ${error.message.split('\n')[0]}`));
        // wait: fixed, a refused request has nothing more to arrive
        await page.waitForTimeout(300);
        check(browser, `from the worker, ${way}: nothing heard`, heardAt(`/hit/${browser}/worker/${way}`).length === 0, saw.join(' | '));
      }
    });
    await step(run, 'a form to another host', async () => {
      const fresh = await run.context.newPage();
      await fresh.goto(`${APP}/?bench`);
      await firstFrame(fresh);
      await fresh.evaluate(FORM_AWAY, `${SECOND}/hit/${browser}/form`).catch(() => {});
      // wait: fixed, a navigation that is refused has no event to hear
      await fresh.waitForTimeout(2000);
      check(browser, 'a form to another host: nothing heard (form-action)', heardAt(`/hit/${browser}/form`).length === 0);
      await fresh.close();
    });
    for (const [way, leave] of Object.entries(LEAVING)) {
      await step(run, `leaving: ${way}`, async () => {
        const fresh = await run.context.newPage();
        await fresh.goto(`${APP}/?bench`);
        await firstFrame(fresh);
        await fresh.evaluate(leave, `${SECOND}/leaving/${browser}/${way}`).catch(() => {});
        await until(`${way} heard`, async () => heardAt(`/leaving/${browser}/${way}`).length, (n) => n > 0, 5000).catch(() => 0);
        const reached = heardAt(`/leaving/${browser}/${way}`).length > 0;
        name(browser, `not stopped by the policy: ${way}`, reached ? 'reached the other host, as decided: no script of the page does it' : 'not heard this run');
        for (const other of run.context.pages()) if (other !== page) await other.close().catch(() => {});
      });
    }
    run.during = 'leaving pages';
    consoleClean(run, [REFUSAL, /trust-check/]);
  } finally {
    await run.close();
  }
}

async function control(browser: string): Promise<void> {
  const cases = [
    { what: 'no lockdown, no policy (the control)', loose: true, bare: true, key: 'bare' },
    { what: 'no lockdown, the policy', loose: true, bare: false, key: 'policy' },
    { what: 'the lockdown, the policy', loose: false, bare: false, key: 'locked' },
  ];
  for (const each of cases) {
    gate.bare = each.bare;
    const run = await open(browser, { loose: each.loose });
    try {
      await step(run, each.what, async () => {
        await run.page.goto(`${APP}/?bench`);
        await firstFrame(run.page);
        await locked(run.page);
        gate.bare = false;
        const at = `/control/${browser}/${each.key}`;
        const queries: [string, string][] = [
          ['a query naming a file of another host', `SELECT count(*) FROM read_parquet('${SECOND}${at}/read/x.parquet')`],
          ['ATTACH of a URL', `ATTACH '${SECOND}${at}/attach/x.duckdb' AS other (READ_ONLY)`],
          ['COPY TO a URL', `COPY (SELECT 1 AS x) TO '${SECOND}${at}/copy/out.csv'`],
        ];
        for (const [what, sql] of queries) {
          const saw = await run.page.evaluate(async (text) => {
            try {
              await (globalThis as unknown as Global).__tychoBridge!.query(text, 900_000 + Math.floor(Math.random() * 99_999));
              return 'answered';
            } catch (error) {
              return `refused: ${(error instanceof Error ? error.message : String(error)).split('\n')[0]!.slice(0, 120)}`;
            }
          }, sql);
          const part = sql.includes('/read/') ? 'read' : sql.includes('/attach/') ? 'attach' : 'copy';
          const count = heardAt(`${at}/${part}`).length;
          if (each.key === 'bare') {
            if (part === 'read') check(browser, `${each.what}: ${what}, heard (the control reaches the host)`, count > 0, saw);
            else name(browser, `${each.what}: ${what}`, `${count} heard; ${saw}`);
          } else check(browser, `${each.what}: ${what}, nothing heard`, count === 0, saw);
          if (each.key === 'locked') check(browser, `${each.what}: ${what}, DuckDB refuses first`, saw.startsWith('refused'), saw);
        }
      });
    } finally {
      gate.bare = false;
      await run.close();
    }
  }
}

/** What the origin holds, read from the page. */
function storedRead(): Promise<{ cookie: string; session: string[]; local: number; files: string[] }> {
  const walk = async (directory: FileSystemDirectoryHandle, path: string): Promise<string[]> => {
    const found: string[] = [];
    for await (const [entry, handle] of (directory as unknown as { entries(): AsyncIterable<[string, FileSystemHandle]> }).entries()) {
      if (handle.kind === 'directory') found.push(`${path}${entry}/`, ...(await walk(handle as FileSystemDirectoryHandle, `${path}${entry}/`)));
      else found.push(`${path}${entry} ${(await (handle as FileSystemFileHandle).getFile()).size}`);
    }
    return found;
  };
  return (async () => ({
    cookie: document.cookie,
    session: Object.keys(sessionStorage),
    local: localStorage.length,
    files: await navigator.storage
      .getDirectory()
      .then((root) => walk(root, ''))
      .catch(() => [] as string[]),
  }))();
}

async function stored(browser: string): Promise<void> {
  const run = await open(browser, { disk: true });
  const { page, context } = run;
  const keptLabels = async (p: Page) => ((await trust(p))?.kept ?? []).map((row) => row.label);
  try {
    await step(run, 'fresh', async () => {
      await load(page);
      await openSample(page);
      await openSection(page);
      const read = await page.evaluate(storedRead);
      const cookies = await context.cookies();
      check(browser, 'fresh: no cookie, no note, no local storage', cookies.length === 0 && read.session.length === 0 && read.local === 0, `${cookies.map((c) => c.name).join(',')} ${read.session.join(',')} ${read.local}`);
      check(browser, 'fresh: no file but the export directory', read.files.every((file) => file.endsWith('/')), read.files.join(', '));
      check(browser, 'fresh: "No copy of a file", the directory unlisted', norm((await keptLabels(page)).join(' ')) === 'Kept on this device' && (await trust(page))!.kept[0]!.value === 'No copy of a file');
    });
    await step(run, "an export's copy listed as the browser holds it", async () => {
      await exportCsv(page);
      const t = await until('the copy listed', () => trust(page), (x) => (x?.kept ?? []).some((row) => row.remove !== null), STEP);
      const files = (await page.evaluate(storedRead)).files.filter((file) => !file.endsWith('/'));
      const row = t!.kept.find((r) => r.remove !== null)!;
      const [path, size] = (files[0] ?? '').split(' ');
      check(browser, 'one file kept, the section its one row', files.length === 1 && path!.endsWith(`/${row.remove}`), `${files.join(', ')}; ${row.label} ${row.value}`);
      check(browser, "its size, the browser's", row.value === sizeText(Number(size)), `${row.value} for ${size} bytes`);
      check(browser, 'its Remove drawn', (await page.locator(`[data-remove-kept="${row.remove}"]`).count()) === 1);
    });
    await step(run, "another tab's copy, removed from this one", async () => {
      const other = await context.newPage();
      await load(other);
      await openSample(other);
      await openSection(other);
      const t = await until("the first tab's copy listed", () => trust(other), (x) => (x?.kept ?? []).some((row) => row.label === "Another tab's export"), STEP);
      const row = t!.kept.find((r) => r.label === "Another tab's export")!;
      await other.click(`[data-remove-kept="${row.remove}"]`);
      await until('the copy gone from its list', () => trust(other), (x) => x?.kept[0]?.value === 'No copy of a file', STEP);
      const files = (await other.evaluate(storedRead)).files.filter((file) => !file.endsWith('/'));
      check(browser, "another tab's copy removed from the device", files.length === 0, files.join(', '));
      await other.close();
      await page.click('footer [data-action=connections]:visible');
      const back = await until('this tab reads it gone', () => trust(page), (x) => x?.kept[0]?.value === 'No copy of a file', STEP).catch(() => trust(page));
      check(browser, 'this tab lists it gone', back!.kept[0]!.value === 'No copy of a file', (await keptLabels(page)).join(', '));
    });
    await step(run, 'its own copy removed', async () => {
      await exportCsv(page);
      const t = await until('the copy listed', () => trust(page), (x) => (x?.kept ?? []).some((row) => row.remove !== null), STEP);
      await page.click(`[data-remove-kept="${t!.kept.find((r) => r.remove !== null)!.remove}"]`);
      await until('the copy gone', () => trust(page), (x) => x?.kept[0]?.value === 'No copy of a file', STEP);
      check(browser, 'removed from the device', (await page.evaluate(storedRead)).files.every((file) => file.endsWith('/')));
    });
    await step(run, 'the remote state: the switch and the tab\'s note', async () => {
      await switchOn(page);
      await load(page);
      const cookies = await context.cookies();
      check(browser, "the switch's cookie, which the page can't read", cookies.some((c) => c.name === LOCAL_COOKIE && c.httpOnly) && !(await page.evaluate(() => document.cookie)).includes(LOCAL_COOKIE), cookies.map((c) => `${c.name} httpOnly ${c.httpOnly}`).join(', '));
      check(browser, '"Files from the web: on" listed', (await keptLabels(page)).includes('Files from the web: on'));
      await openAddress(page, `${SECOND}/file/${browser}/gcat.parquet`, 'gcat.parquet');
      const session = (await page.evaluate(storedRead)).session;
      const t = await until("the tab's note listed", () => trust(page), (x) => (x?.kept ?? []).some((row) => row.label === "This tab's note"), STEP).catch(() => trust(page));
      check(browser, "the tab's note held, and listed", session.length === 1 && t!.kept.some((row) => row.label === "This tab's note"), `${session.join(', ')}; ${t!.kept.map((r) => r.label).join(', ')}`);
      // The switch off is a new page, and DuckDB may still be reading.
      run.during = 'leaving: the switch off';
      await turnOff(page);
      check(browser, "the switch off: its cookie gone", !(await context.cookies()).some((c) => c.name === LOCAL_COOKIE));
    });
    consoleClean(run, [REFUSAL]);
  } finally {
    await run.close();
  }
}

async function remote(browser: string): Promise<void> {
  const run = await open(browser);
  const { page } = run;
  try {
    await step(run, 'the remote page, a file from the second origin', async () => {
      await switchOn(page);
      const response = await load(page);
      check(browser, 'the remote text served', (await response!.allHeaders())['content-security-policy'] === pagePolicy('remote'));
      check(browser, "the first screen's foot in the remote words", norm(await page.locator('[data-first-foot]').innerText()) === WORDS.footRemote);
      await openAddress(page, `${SECOND}/file/${browser}/gcat.parquet`, 'gcat.parquet');
      await send(page, 'sort launch_date desc');
      await idle(page);
      check(browser, 'read from the second origin', heardAt(`/file/${browser}/`).length > 0, `${heardAt(`/file/${browser}/`).length} requests`);
      await openSection(page);
      const t = await until('the remote read named', () => trust(page), (x) => x?.remoteRead != null, STEP);
      const text = await sectionText(page);
      check(browser, 'its scope', t!.scope === WORDS.scopeRemote && t!.remote);
      check(browser, 'the remote sentence, never the strict one', t!.lead === WORDS.leadRemote && text.includes(norm(WORDS.leadRemote)) && !text.includes('refuses this page'), t!.lead);
      check(browser, `"Read from ${SECOND_HOST}", with the redirect's note`, t!.remoteRead!.label === `Read from ${SECOND_HOST}` && t!.remoteRead!.note === WORDS.redirect, `${t!.remoteRead!.label}: ${t!.remoteRead!.value}`);
      check(browser, '"Sent" names the reads', t!.sent.note === WORDS.sentRemote(SECOND_HOST), t!.sent.note ?? '');
      check(browser, 'what a file from the device gives up here', t!.remoteNote === WORDS.remoteNote(HOST) && text.includes(norm(WORDS.remoteNote(HOST))), t!.remoteNote ?? '');
      await page.click('#connections [aria-controls=connections-rule]');
      check(browser, "the rule's text, the remote state's", norm(await page.locator('#connections-rule pre').innerText()) === norm(ruleLines(pagePolicy('remote')).join(' ')));
    });
    for (const [what, address] of [
      ['127.0.0.2', `http://127.0.0.2:${PORT + 2}/file/${browser}/x.parquet`],
      ['[::1]', `http://[::1]:${PORT + 2}/file/${browser}/x.parquet`],
    ] as const) {
      await step(run, `an address on ${what}, refused`, async () => {
        await load(page);
        await page.focus('#first [role=combobox]');
        await page.keyboard.type(address);
        await page.keyboard.press('Enter');
        const said = await until('the refusal said', () => frame(page), (f) => f?.answer?.kind === 'refused', STEP);
        check(browser, `an address on ${what} refused in Tycho's words`, said!.answer!.text === WORDS.loopback && said!.file === null, said!.answer!.text);
      });
    }
    await turnOff(page).catch(() => {});
    consoleClean(run, [REFUSAL]);
  } finally {
    await run.close();
  }
  const strict = await open(browser);
  try {
    await step(strict, 'the strict page beside it', async () => {
      const response = await load(strict.page);
      check(browser, 'the strict text unchanged beside it', (await response!.allHeaders())['content-security-policy'] === pagePolicy('strict'));
      const saw = await strict.page.evaluate((to) => fetch(to, { mode: 'no-cors' }).then(() => 'answered', (error: Error) => `rejected ${error.name}`), `${SECOND}/strict/${browser}/fetch`);
      check(browser, 'the second origin refused on the strict page', heardAt(`/strict/${browser}/`).length === 0 && saw.startsWith('rejected'), saw);
    });
    consoleClean(strict, [REFUSAL]);
  } finally {
    await strict.close();
  }
  const phone = await open(browser, { viewport: PHONE });
  try {
    await step(phone, "a phone's remote foot", async () => {
      await switchOn(phone.page);
      await load(phone.page);
      check(browser, "a phone's foot in the remote words", norm(await phone.page.locator('[data-first-foot]').innerText()) === WORDS.footRemote);
    });
  } finally {
    await phone.close();
  }
}

async function switchTrials(browser: string): Promise<void> {
  const run = await open(browser);
  const { page } = run;
  const state = async () => {
    await page.goto(`${APP}/`);
    return (await isRemote(page)) ? 'on' : 'strict';
  };
  const off = async () => {
    if ((await state()) === 'on') await turnOff(page);
  };
  try {
    await off();
    for (const origin of [SECOND, THIRD]) {
      const where = origin === THIRD ? 'same-site' : 'cross-site';
      for (const kind of ['form-post', 'form-get', 'fetch-credentials', 'fetch-omit', 'image', 'framed-form', 'opened', 'fresh-press']) {
        await step(run, `${where} ${kind}`, async () => {
          await page.goto(`${origin}/attack/${kind}`).catch(() => {});
          if (kind === 'fresh-press') await Promise.all([page.waitForNavigation({ timeout: STEP }).catch(() => {}), page.click('#go')]);
          // wait: fixed, the attack page's own request is given time to be answered
          else await page.waitForTimeout(1500);
          for (const other of run.context.pages()) if (other !== page) await other.close().catch(() => {});
          check(browser, `from a ${where} page, ${kind}: refused`, (await state()) === 'strict');
          await off();
        });
      }
    }
    await step(run, "the page's own script", async () => {
      await page.goto(`${APP}/`);
      await page.evaluate((cookie) => (document.cookie = `${cookie}=on; Path=/`), LOCAL_COOKIE);
      // Chromium hands a script's cookie to its network store a moment
      // later: a navigation sent at once can leave without it.
      await until('the cookie in the store', () => run.context.cookies(APP), (all) => all.some((c) => c.name === LOCAL_COOKIE && c.value === 'on'), STEP);
      const set = await state();
      check(browser, 'a cookie set by script turns it on, as decided (script-src bounds it)', set === 'on', set);
      name(browser, "the switch, by the page's own script setting the cookie", `${set}: left as decided; only the page's own scripts run (script-src)`);
      await page.evaluate((cookie) => (document.cookie = `${cookie}=; Max-Age=0; Path=/`), LOCAL_COOKIE);
      await off();
      await page.goto(`${APP}/`);
      await Promise.all([
        page.waitForNavigation({ timeout: STEP }),
        page.evaluate((action) => {
          const form = document.createElement('form');
          form.method = 'post';
          form.action = action;
          document.body.append(form);
          form.submit();
        }, SWITCH_ON),
      ]);
      const posted = await state();
      check(browser, 'its form posted with no press turns it on, as decided', posted === 'on', posted);
      name(browser, "the switch, by the page's own script posting its form", `${posted}: left as decided; script-src bounds it`);
      await page.evaluate((cookie) => (document.cookie = `${cookie}=; Max-Age=0; Path=/`), LOCAL_COOKIE);
      check(browser, "the cookie can't be cleared by script (HttpOnly)", (await state()) === 'on');
      await off();
    });
    consoleClean(run, [/.*/]);
  } finally {
    await run.close();
  }
}

async function offline(browser: string): Promise<void> {
  resetGate();
  // Through the Worker (`wrangler dev`): its `/assets/` are immutable and
  // its `/duckdb-ext/` `no-cache`, as production's, where the preview
  // sends `no-cache` on everything.
  const worker = new URL(WORKER!.url);
  gate.upstream = { host: worker.hostname, port: Number(worker.port) };
  const run = await open(browser, { disk: true });
  const { page } = run;
  try {
    await step(run, 'loaded, the line withdrawn while DuckDB is down', async () => {
      await load(page);
      await dropFile(page, SAMPLE);
      const mark = await page.evaluate(() => (globalThis as unknown as Global).__tv.frames.length);
      const asked = gate.log.length;
      await page.evaluate(() => (globalThis as unknown as Global).__tychoStopEngine!());
      await until('DuckDB down', () => frame(page), (f) => f?.engine.state !== 'ready', STEP);
      await until('DuckDB back, the file again', async () => ({ f: await frame(page), v: await view(page) }), (s) => s.f?.engine.state === 'ready' && s.v?.source.name === 'gcat.parquet' && s.f.trust.offline !== null, TIMEOUT).catch((error: Error) => {
        throw new Error(`${error.message.split(';')[0]}; asked since the stop: ${gate.log.slice(asked).map((r) => r.path).join(', ')}; held ${gate.held.length}; errors: ${run.errors.slice(-3).join(' || ')}`);
      });
      // The log is read each animation frame: wait for it to hold the end.
      await until('the log at the end', () => page.evaluate(() => (globalThis as unknown as Global).__tv.frames.at(-1) ?? null), (f) => f?.engine === 'ready' && f.offline !== null, STEP);
      const frames = await page.evaluate((m) => (globalThis as unknown as Global).__tv.frames.slice(m), mark);
      const relocked = await page.evaluate(() => Math.max(...performance.getEntriesByName('tycho:engine-locked').map((entry) => entry.startTime)));
      // The log may hold a frame from just before the stop: the line goes
      // at the first frame without it, and comes back after that.
      const gone = frames.findIndex((f) => f.offline === null);
      const back = gone < 0 ? undefined : frames.slice(gone).find((f) => f.offline !== null);
      const trace = frames.map((f) => `${f.t.toFixed(0)} ${f.engine}/${f.text}/${f.offline ? 'line' : '-'}`).join(' | ');
      check(browser, 'the line withdrawn at the stop', gone >= 0 && frames[gone]!.engine !== 'ready', trace);
      check(browser, 'back no sooner than DuckDB locks again', back !== undefined && back.t >= relocked, `back at ${back?.t.toFixed(0)}, locked at ${relocked.toFixed(0)}`);
      const said = frames.filter((f) => f.news?.text === WORDS.offline);
      check(browser, 'said again as it comes back', said.length > 0, `news: ${[...new Set(frames.map((f) => f.news?.text ?? '-'))].join(' | ')}`);
    });
    await step(run, 'XLSX support: its line, and its press', async () => {
      await openSection(page);
      const line = page.locator('[data-trust-xlsx]');
      const said = norm(await line.innerText());
      check(browser, "it isn't loaded, said with its size", (await line.getAttribute('data-trust-xlsx')) === 'none' && /^XLSX support isn't loaded yet\. Load it \(\d+ KiB\)$/.test(said), said);
      check(browser, 'the offline line is of the other formats until then', norm(await page.locator('[data-trust-offline]').innerText()) === WORDS.offline);
      const before = gate.log.filter((r) => /tycho_xlsx_bg/.test(r.path)).length;
      await page.click('[data-trust-xlsx-load]');
      await until('XLSX support in', () => frame(page), (f) => f?.trust.xlsx === null && f.trust.offline === WORDS.offlineAll, TIMEOUT);
      const fetchedNow = gate.log.filter((r) => /tycho_xlsx_bg/.test(r.path)).length;
      check(browser, 'its press fetched what reads one, once, and the line is gone', before === 0 && fetchedNow === 1 && (await line.count()) === 0, `${before} before, ${fetchedNow} after`);
      const counted = (await frame(page))?.trust.fetched.value ?? '';
      check(browser, 'the live region says the line as it comes to hold for every file', (await page.locator('[data-trust-news]').textContent()) === WORDS.offlineAll, `${await page.locator('[data-trust-news]').textContent()} · ${counted}`);
    });
    await step(run, 'the network cut: the lines', async () => {
      // While cut, the gate refuses a request before it's logged: count
      // what it refused too, and what the browser started.
      const reached = gate.log.length;
      const refusedBefore = gate.refused.length;
      const startedBefore = run.requests.length;
      cut();
      await openSection(page);
      const now = await frame(page);
      if (!now?.trust.offline) throw new Error(`no offline line: engine ${now?.engine.state} "${now?.engine.text}", file ${now?.file?.name}`);
      check(browser, "the section's offline line", norm((await page.locator('[data-trust-offline]').innerText()) ?? '') === WORDS.offlineAll);
      // A workbook, what reads it fetched before the cut.
      await dropFile(page, WORKBOOK);
      check(browser, 'a workbook opens with no network once its support is in', (await view(page))?.source.kind === 'xlsx', JSON.stringify((await view(page))?.source));
      await page.goto('about:blank').catch(() => {});
      const asked = [...gate.refused.slice(refusedBefore), ...run.requests.slice(startedBefore).filter((r) => r.url.startsWith(APP) && !r.url.endsWith('about:blank')).map((r) => r.url)];
      check(browser, 'nothing asked since the cut', gate.log.length === reached && asked.length === 0, asked.join(', '));
    });
    // A page of its own, loaded with the network on, then cut.
    restore();
    await step(run, 'a fresh load, then cut', async () => {
      await load(page);
      check(browser, "the first screen's foot once loaded", norm(await page.locator('[data-first-foot]').innerText()) === WORDS.foot);
      cut();
      const from = run.requests.length;
      await page.click('#first [data-action=sample]');
      const said = await until("the sample's words", () => frame(page), (f) => f?.message?.error === true, TIMEOUT).catch(() => frame(page));
      check(browser, "the sample's row says it needs the network", said?.message?.text === WORDS.sample, said?.message?.text);
      await dropFile(page, SAMPLE);
      await send(page, 'filter launch_date > 2000-01-01');
      await send(page, 'sort launch_date desc');
      await idle(page);
      await send(page, 'group orbit');
      await idle(page);
      const csv = join(mkdtempSync(join(tmpdir(), 'tycho-trust-')), 'orders.csv');
      writeFileSync(csv, `id,amount\n${Array.from({ length: 300 }, (_, i) => `${i},${i % 97}`).join('\n')}\n`);
      await dropFile(page, csv);
      await send(page, 'filter amount > 50');
      const asked = run.requests.slice(from).filter((r) => !r.url.includes('gcat-'));
      check(browser, 'a Parquet file and a CSV worked with no request', asked.length === 0, asked.map((r) => r.url).join(', '));
    });
    await step(run, "Restart's words, then a restart that fails at the extension", async () => {
      await openSection(page);
      await page.click('[data-restart-button]');
      const ask = page.locator('[data-restart-ask]');
      const words = `${(await ask.getAttribute('aria-label')) ?? ''} ${await ask.innerText()}`;
      check(browser, "Restart's ask says it needs the network", norm(words).includes(norm(WORDS.restart)), words.slice(0, 200));
      const refusedFrom = gate.refused.length;
      await ask.locator('[data-action=restart-engine]').click();
      const after = await until('the restart failed, the file closed', async () => ({ f: await frame(page), v: await view(page) }), (s) => s.v === null && s.f !== null && s.f.engine.state !== 'loading', TIMEOUT).catch(async () => ({ f: await frame(page), v: await view(page) }));
      check(browser, 'the open file closed', after.v === null, JSON.stringify(after.v));
      const refusedNow = gate.refused.slice(refusedFrom);
      // WebKit over `http` keeps neither of DuckDB's wasm, so its restart
      // fails a step earlier, at the wasm (the notes, "Offline"). Safari
      // itself keeps it over `https` (docs/research/tycho-trust.md).
      if (browser === 'webkit') name(browser, 'a restart with no network fails at', refusedNow.some((path) => path.startsWith('/duckdb-ext/')) ? 'the extension' : `DuckDB's wasm, asked again (${[...new Set(refusedNow)].join(', ')})`);
      else check(browser, 'the extension asked for and refused', refusedNow.some((path) => path.startsWith('/duckdb-ext/')), refusedNow.join(', '));
      check(browser, 'no offline line with DuckDB down', after.f?.trust.offline === null, `${after.f?.engine.state}: ${after.f?.trust.offline}`);
    });
    restore();
    consoleClean(run, [REFUSAL, /duckdb-ext|extension|parquet|Failed to fetch|NetworkError|network/i]);
  } finally {
    restore();
    await run.close();
  }
  // A profile of its own, which never fetched what reads a workbook: the
  // first one's keeps it, as a returning visitor's does.
  const fresh = await open(browser, { disk: true });
  try {
    await step(fresh, 'a workbook, its support never fetched, with no network', async () => {
      const { page } = fresh;
      await load(page);
      const csv = join(mkdtempSync(join(tmpdir(), 'tycho-trust-')), 'orders.csv');
      writeFileSync(csv, 'id,amount\n1,2\n');
      await dropFile(page, csv);
      cut();
      // Refused in words that say why, the open file as it was, and the
      // section offering to try again.
      // A workbook, what reads it never fetched: refused in words that say
      // why, the open file as it was, and the section offering to try again.
      await dropWorkbook(page, WORKBOOK);
      const refusal = await until("the workbook's refusal", () => frame(page), (f) => f?.notice?.text === WORDS.unfetched, TIMEOUT).catch(() => frame(page));
      check(browser, 'a workbook dropped with its support never fetched says so', refusal?.notice?.text === WORDS.unfetched && (await view(page))?.source.name === 'orders.csv', `${refusal?.notice?.text} · ${(await view(page))?.source.name}`);
      await openSection(page);
      const failed = norm(await page.locator('[data-trust-xlsx]').innerText());
      check(browser, "the section says it couldn't be loaded, with Try again", failed === "XLSX support couldn't be loaded. Try again" && norm(await page.locator('[data-trust-offline]').innerText()) === WORDS.offline, failed);
    });
    restore();
    consoleClean(fresh, [REFUSAL, /tycho_xlsx|book-|Failed to fetch|Failed to load|NetworkError|network|dynamically imported/i]);
  } finally {
    restore();
    gate.upstream = { host: 'localhost', port: PORT };
    await fresh.close();
  }
}

async function loadCuts(browser: string): Promise<void> {
  // Cut before the engine loads: DuckDB's wasm held, then the cut.
  resetGate();
  const before = await open(browser);
  try {
    await step(before, 'cut before the engine loads', async () => {
      gate.hold = /\/assets\/duckdb-base-[\w-]+\.wasm$/;
      await before.page.goto(`${APP}/?bench`);
      await firstFrame(before.page);
      await until('the wasm held', async () => gate.held.length, (n) => n > 0, TIMEOUT);
      cut();
      const failed = await until('the engine failed, Retry', () => frame(before.page), (f) => f?.engine.state === 'failed' && f.engine.retry, TIMEOUT).catch(() => frame(before.page));
      check(browser, "the engine's failure with Retry", failed?.engine.state === 'failed' && failed.engine.retry === true, `${failed?.engine.state}: ${failed?.engine.text}`);
      check(browser, 'no offline line', failed?.trust.offline === null);
      restore();
      await before.page.locator('[data-action=retry]:visible').first().click({ timeout: STEP });
      await until('ready after Retry', () => frame(before.page), (f) => f?.engine.state === 'ready' && f.trust.offline !== null, TIMEOUT);
      check(browser, 'Retry loads it', true);
    });
    consoleClean(before, [REFUSAL, /^\[[^\]]*\] (ErrorEvent|JSHandle@object)$/, /wasm|duckdb|Failed to fetch|NetworkError|network|aborted|instantiate|compile/i]);
  } finally {
    restore();
    await before.close();
  }
  // Cut right after the first frame: everything after it refused.
  resetGate();
  const after = await open(browser);
  try {
    await step(after, 'cut right after the first frame', async () => {
      gate.hold = /\/assets\/(engine-|duckdb-|hydrate-)|\.woff2$|\/duckdb-ext\//;
      await after.page.goto(`${APP}/?bench`);
      await firstFrame(after.page);
      cut();
      await after.page.waitForFunction(() => document.documentElement.hasAttribute('data-unloaded'), null, { timeout: TIMEOUT });
      const words = await after.page.locator('footer .unloaded-only').innerText();
      check(browser, 'the page before React says it', (await after.page.locator('footer .unloaded-only').isVisible()) && words.includes(WORDS.unloaded), words);
      check(browser, 'React not in', !(await reactIn(after.page)));
      restore();
      const asked = gate.log.length;
      const refusedAt = gate.refused.length;
      await after.page.click('footer [data-action=retry-load]');
      await until('React in, DuckDB ready', async () => ({ react: await reactIn(after.page), f: await frame(after.page) }), (s) => s.react && s.f?.engine.state === 'ready', TIMEOUT).catch((error: Error) => {
        throw new Error(`${error.message.split(';')[0]}; asked after Retry: ${gate.log.slice(asked).map((r) => r.path).join(', ')}; refused while cut: ${gate.refused.slice(refusedAt).join(', ') || 'none'}; before it: ${gate.refused.slice(0, refusedAt).join(', ')}; errors: ${after.errors.slice(-4).join(' || ')}`);
      });
      check(browser, "Retry loads React's chunk and the engine", true);
    });
    consoleClean(after, [REFUSAL, /hydrate|engine|duckdb|woff2|font|Failed to fetch|dynamically imported|NetworkError|network|Importing a module|module script/i]);
  } finally {
    restore();
    await after.close();
  }
  // The same Retry pressed before the engine's own failure is heard: its
  // chunk held past the press, then refused.
  resetGate();
  const early = await open(browser);
  try {
    await step(early, "Retry pressed before the engine's failure", async () => {
      // The first ask alone held: the app's own next one goes through.
      let refuseEngine: (() => Promise<void>) | null = null;
      let askedAgain = false;
      await early.page.route(/\/assets\/engine-/, async (route) => {
        if (refuseEngine) {
          askedAgain = true;
          return route.continue();
        }
        refuseEngine = () => route.abort('connectionfailed');
      });
      gate.refuse = /\/assets\/hydrate-/;
      await early.page.goto(`${APP}/?bench`);
      await early.page.waitForFunction(() => document.documentElement.hasAttribute('data-unloaded'), null, { timeout: TIMEOUT });
      await until("the engine's chunk held", async () => refuseEngine !== null, (held) => held, TIMEOUT);
      const pressed = await frame(early.page);
      gate.refuse = null;
      await early.page.click('footer [data-action=retry-load]');
      await until('React in', () => reactIn(early.page), (is) => is, TIMEOUT);
      check(browser, 'the engine still loading at the press', pressed?.engine.state === 'loading' && !pressed.engine.retry, `${pressed?.engine.state}: ${pressed?.engine.text}`);
      await refuseEngine!();
      const end = await until('DuckDB ready with no second press', () => frame(early.page), (f) => f?.engine.state === 'ready', STEP).catch(() => frame(early.page));
      check(browser, "Retry starts the engine once its late failure lands", askedAgain && end?.engine.state === 'ready', `asked again ${askedAgain}; ${end?.engine.state}: ${end?.engine.text}`);
    });
    consoleClean(early, [REFUSAL, /hydrate|engine|duckdb|woff2|font|Failed to fetch|dynamically imported|NetworkError|network|Importing a module|module script/i]);
  } finally {
    resetGate();
    await early.close();
  }
  // A stalled load: DuckDB's wasm slowed, its size said as it comes.
  resetGate();
  const slow = await open(browser);
  try {
    await step(slow, "a stalled load's size", async () => {
      gate.slow = /\/assets\/duckdb-base-[\w-]+\.wasm$/;
      await slow.page.goto(`${APP}/?bench`);
      await until('ready', () => frame(slow.page), (f) => f?.engine.state === 'ready', 180_000);
      const texts = await slow.page.evaluate(() => [...new Set((globalThis as unknown as Global).__tv.frames.map((f) => f.text))]);
      check(browser, '"Loading DuckDB" gains its size as it comes', texts.some((text) => /^Loading DuckDB · \d+ MiB$/.test(text)), texts.join(' | '));
    });
    consoleClean(slow);
  } finally {
    resetGate();
    await slow.close();
  }
}

// ------------------------------------------------------------ the run

const RUNS: Record<string, (browser: string) => Promise<void>> = { headers, tour, refused, channels, control, stored, remote, switch: switchTrials, offline, load: loadCuts };
const app = await serveApp(undefined, { webDir: WEB, port: PORT });
const servers = [await startGate(), await startHost(PORT + 2, '127.0.0.1'), await startHost(PORT + 3, 'localhost')];
const WORKER = SCENARIOS.includes('headers') || SCENARIOS.includes('offline') ? await startWorkerDev({ port: PORT + 5 }) : null;
/** Every request every run started, by scenario. */
const everyRequest: { scenario: string; browser: string; method: string; url: string }[] = [];
try {
  for (const scenario of SCENARIOS) {
    scenarioNow = scenario;
    for (const browser of BROWSERS) {
      current = [];
      try {
        resetGate();
        await RUNS[scenario]!(browser);
      } catch (error) {
        check(browser, 'ran', false, error instanceof Error ? error.message.split('\n')[0] : String(error));
      } finally {
        for (const run of current) for (const request of run.requests) everyRequest.push({ scenario, browser, ...request });
      }
    }
  }
  scenarioNow = 'all';
  const away = everyRequest.filter((r) => !r.url.startsWith(APP) && !(WORKER && r.url.startsWith(new URL(WORKER.url).origin)));
  const strange = away.filter((r) => !r.url.startsWith(SECOND) && !r.url.startsWith(THIRD) && !/^https?:\/\/(\w+\.)*example(\/|:|$)/.test(r.url));
  check('all', 'no request left for a host but the script\'s own', strange.length === 0, strange.slice(0, 5).map((r) => `${r.scenario} ${r.browser} ${r.url}`).join(', '));
  const unexpected = heard.filter((h) => !MAY_BE_HEARD.some((pattern) => pattern.test(h.path)));
  check('all', 'the other origins heard nothing but what a step allows', unexpected.length === 0, unexpected.slice(0, 5).map((h) => `${h.at}${h.path.slice(0, 80)}`).join(', '));
  const routes = everyRequest.filter((r) => /\/llms(-actions)?\.(txt|json)$/.test(r.url) && r.scenario !== 'headers');
  check('all', "the page never asks for /llms.txt or /llms-actions.json", routes.length === 0, routes.map((r) => `${r.scenario} ${r.browser}`).join(', '));
} finally {
  for (const server of servers) server.close();
  await app.close();
  await WORKER?.close();
}
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed${named.length ? `; ${named.length} named` : ''}`);
for (const result of failed) console.log(`FAILED ${result.browser} ${result.scenario} ${result.name}: ${result.detail.slice(0, 300)}`);
if (LEFT.length) console.log(`\nProfiles left on disk:\n${LEFT.map((path) => `  ${path}`).join('\n')}`);
process.exit(failed.length ? 1 : 0);
