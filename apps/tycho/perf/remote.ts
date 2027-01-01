// A file from a URL through the page, in Chromium, Firefox, and WebKit,
// driven as a visitor drives it: the switch, the first screen's box and the
// bar, the ask, the globe, the notice's presses, the profile's, the
// readout's, and the task list's, read back from the DOM and the probes
// (`?bench`). Beside it, `remote-hosts.ts` tries what a host must answer
// below the app and `remote-cost.ts` what a remote read costs; this one
// checks what the app built on them.
//
// The host is this script's own: a server on `127.0.0.1` (another site
// than the page's `localhost`), serving `/<case>/<file>` by range, where
// the case names how it answers (`CASES`) and the file is `gcat.parquet`,
// `x3.parquet` (`data/drop/asteroids-x3.parquet`), `x27.parquet` (the
// 1 GB `asteroids-x27.parquet`), `rows.csv`, or `sealed.parquet` (an
// encrypted file's ends). The `ok` case answers as the script's `mode`
// says at that moment, so a host can stop, refuse, or change its file
// mid-session. Every request is counted at the server, since Playwright
// doesn't see every worker's. A scenario that needs a file not built fails
// saying so (`just tycho drop-files x3.parquet x27.parquet`).
//
// Throughout, every request each browser reports is heard: none may go to
// any origin but the page's and the host's, none to the host before the
// visitor's press, and on the strict page none past the page's own. In
// `small`, `big`, `sparse`, and `ask`, the host is held to what the page
// said (`Bound`): the session cut into stretches at each step and press,
// each ended at the host's quiet, whose bytes served stay within the figure
// the page showed for it (read from the page, never worked out here) plus
// 16 MiB, a read-ahead window, a query that names the file; a stretch with
// nothing said, within the 32 MB line and a window a query. In every
// scenario, no query that names the remote file is sent while the ledger
// has granted nothing (the probe of ungranted queries, `web/src/main.ts`'s
// `__tychoUngranted`, over `crate/src/consent.rs`'s `Read`). Each
// scenario runs in a fresh browser on a profile on disk (WebKit keeps no
// stored file in its private context, and an export needs one), listed
// at the end and left there.
//
// Scenarios (`--only`, all by default; `--phone` runs those marked so at
// 390×760 too):
// - `switch` (phone): the strict page: an address typed asks in the box,
//   nothing asked of its host, "Not now" lets it go; Allow reloads in the
//   remote state at `/` with the address after the `#` and opens it; the
//   globe, its tooltip, its menu naming the file; a new tab of the same
//   browser remote; "Turn off" with the file open, the strict page back on
//   its first screen with no ask and "Local only"; the ask over the sample
//   naming the file the reload closes, and Allow opening the address in
//   its place.
// - `paste`: an address pasted and Enter before React loads, and after;
//   the URL row's letter U.
// - `open` (phone): on the remote page, x3 opened from the box: the live
//   region's "Opening…" then its facts; its rows; the status bar's host
//   and bytes and the file's menu's "so far"; the first rows fetched
//   against the file's size; a scroll to the end; the address in the
//   page's own with no history entry; the log's `open` entry its name
//   alone; the tab's own reload opening at once; a second address from
//   the bar asking first (Context 7: its words, its yes primary and
//   focused, its foot's keys, nothing asked of the host), Escape keeping
//   x3, a 404 pressed refused in the notice with x3 kept, a host that
//   waits said in the notice and given up by its ×, the 404's refusal not
//   back in its place, then Enter replacing it, one remote file left
//   registered; a drop while such a host waits
//   opening and giving the address up; the sample
//   after it, none; a dropped file's words, and gcat's credit shown on
//   neither it nor the remote copy; the status bar's spot empty with no
//   file.
// - `links`: an address after the `#` followed onto the strict page (the
//   ask, nothing asked of the host; Enter and a click on Allow as it
//   draws answer nothing, focus on its group, its foot saying Tab first,
//   the heading still as it arrives, the foot inside a short window)
//   and onto the remote one (one press,
//   nothing asked before it, then open).
// - `notnow`: the strict page, x3 dropped and an export of it written (its
//   `COPY`'s answer held back): an address's Allow asks "Stop it?", a
//   second press waits on the stop with Allow off, "Not now" then, and the
//   stop answered: nothing allowed, the page still strict, the file open;
//   Allow pressed again while the stop is still out waits, asking nothing.
// - `refusals` (phone): text that isn't an address, an `http://` address
//   that isn't loopback, one with a password, each in its words with
//   nothing asked of any host; a CSV and an encrypted file each refused in
//   its words, nothing left registered.
// - `failures`: each of the host's answers that ends an open (no
//   cross-origin answer, the size given neither way, the range ignored, a
//   403, 404, or 416, a compressed body, a page in the file's place) said
//   on the first screen, nothing left registered; a `HEAD` answered 200 or
//   403, a redirect on the same host, a preflight refused (none is sent
//   for a simple range), and `Content-Range` not exposed each open.
// - `stall`: a host that never answers: "Waiting for <host>…" and Cancel;
//   its end at 20 s in its words; and one replaced by another address,
//   asked first since a file still opening is one it would replace.
// - `stalled`: a host that answers the probe and never answers the
//   footer's read (DuckDB's worker held in it): the open's end at its
//   deadline, in its words, with Restart DuckDB; another address typed
//   meanwhile refused at once in the same words; Restart's press, then
//   another address opening. And the deadline's clock stopped while the footer's
//   ask waits on the press (`footer.parquet`, pressed after 25 s): it
//   opens.
// - `later`: the host stopped mid-session and brought back ("Try now",
//   then cleared by itself); a 403 (an expired link) and a 404 said, never
//   tried again by itself; the file replaced on its host (a new date,
//   another size) closed in its words with "Open it as it is now"; a host
//   that gives no date read again and said.
// - `unanswered`: the host cut as a page is read, back with a new date,
//   "Try now", closed (`--rounds` times, 2 by default): now and then, on a busy
//   machine, WebKit never tells DuckDB's worker its request failed, and
//   the read ends at the worker's own limit (`web/src/engine/remote.ts`,
//   `SILENT_READ_MS`). A round that took that long is printed; one that
//   never closes presses "Restart DuckDB" and says whether that freed the
//   page. The notice while a try is out. To look for the hang:
//   `--browsers webkit --only unanswered --rounds 12` in three processes
//   (`--port`), beside `--browsers firefox --only big`.
// - `silent`, `slowstart`, `letgo`, `unsized`: in WebKit alone, the one browser with
//   the limit. A read the host never answers ends by itself and the file
//   closes as changed; one that comes a piece every 5 s is read whole; a
//   size never answered is given up on once, not twice; a host 40 s slow
//   to begin is read at the next try; and an open whose footer's read is
//   given up says the host stopped, never DuckDB's words or a Restart
//   that isn't needed (`footer.parquet`); and a file
//   registered again whose size is then never answered, a filter waiting on
//   it and no page having failed, is asked for once more.
// - `signed`: a link with a query. One that expires while its footer's
//   ask waits says what the host answered; a filter's read refused says
//   DuckDB's words without the query and has the file registered again; and
//   the filter asked again, the host back, is built.
// - `damaged`: gcat with its first page header overwritten, dropped and
//   from the host: the file opens, its rows fail in Thrift's words, and it
//   is registered again twice and no more; then, from the host, a filter's
//   build refused before the next page fails has it registered again; a
//   screenshot of each, listed, since the rows' words are the canvas's.
// - `stops`: DuckDB stopped under the file: unchanged (back, nothing
//   said), changed (closed in the stop's words, offered), no date (back,
//   said).
// - `small`: on gcat (under the 32 MB line), each step runs with nothing
//   asked: a filter, a sort, a grouping, a pivot and its totals, find, a
//   profile, a whole column's summary, and an export saved (a download).
// - `tiny`: a file of 376 bytes: the status bar and the file's menu say
//   what's read and its size in kB, and no more read than its size.
// - `big`: on x27 (past it): a filter on a small column asks (every
//   step does on its 1,378 row groups), one on a larger column asks in the
//   notice with nothing fetched until its press, its task's
//   line counting the bytes, and Stop mid-read ending the fetch; a
//   grouping, a pivot, and an export each asked, × dropping it; a grouping
//   with a median asked once, its totals asking nothing after; the sort
//   refused in its words in the bar; find refused in the bar's line and,
//   from the toolbar, in the notice; the profile's ask in
//   its panel, a small column's too; the readout's ask, its press
//   reading the column; and on x3 (past find's line, under the sort's),
//   find kept while the view's source changes: typed, refused; a sort
//   asked and not pressed, then building, still refused, nothing
//   searched; its copy in, searched; the sort cleared from the bar,
//   refused in the notice, the table's find cleared, nothing searched.
// - `sparse`: on x27, `e > 0.95` and then `full_name contains ceres`, each
//   filter's ask pressed, then its first screen and the 20 s after it with
//   nothing pressed, each held to the bound.
// - `ask` (phone): on x27 (a dragged thumb's settle raised to 1 s in the
//   URL, so a headless frame doesn't rest it mid-drag), `e > 0.95`'s first
//   screen asks in the table's place, its words said once; "This screen"
//   reads its figure, gives the keys back to the table, and the ask goes;
//   scrolled past it, asked again, the rows read kept; back over them,
//   nothing asked; "Scroll freely" then reads with nothing asked: a wheel
//   at rest reads no page ahead, a dragged thumb only the pages it rests
//   on, the view's end; the filter cleared, nothing asked; `undo` back to
//   it, asked again (at a phone, the presses stacked).
// - `presses`: on x27, a filter's notice replaced by another filter's and
//   pressed the moment it's drawn (held: nothing runs, its task still
//   asks); a double press on the filter's ask with a grouping asking
//   behind it (the filter reads, the grouping still asks).
// - `sorted`: on x3, an export queued behind a sort asked and not pressed,
//   the sort's ask closed: the export asks at its turn, nothing read, its
//   press held to its figure; an export once the sort's copy is in, nothing
//   asked or read, as JSONL too, its values counted from the copy; a
//   sorted, filtered view's profile and question asking by
//   what they read (the file, not the copy).
// - `held`: on x27, `e > 0.95`'s pages held for the ask in the table's
//   place: Share's Parquet item says its size from the footer, nothing
//   read; an export as CSV asks as its task is, and its press measures it
//   at its turn (its first rows read under the same ask), then saves it;
//   as JSONL alike, its values written as text said uncounted.
// - `pivot`: on x27, the group editor's Pivot field past the line: its
//   values unread, in its words; Pivot's task asks.
// - `queued`: on x27, a view's filter and a grouping each queued behind
//   its ask while the host stops and the file is registered again under a
//   new name; each ask then pressed: the filter's index and the grouping
//   built, no query naming the old name, and the grouping's line counting
//   the bytes fetched.
// - `question`: on x27, a question held, then the view switched and its
//   ask pressed in one task: nothing read, its ask gone; asked again of
//   its own view, read.
// - `groups`: on `asteroids-x27-rg1048576.parquet` (41 row groups of 23.3
//   MB), an unfiltered screen asks in the table's place, its row groups'
//   words; "This screen" reads it.
// - `uncounted`: on x27, a filter's count by row group failed twice (the
//   init script refuses its query): the view's whole figure asked with one
//   press, nothing read before it.
// - `footer`: `footer-600x1000.parquet` (a 44.9 MB footer): the open asks
//   in the first screen's box, nothing read of it, an Enter as it's drawn
//   held; its press opens the file; the tab's reload opens it again with
//   nothing asked, held to the footer's figure.
//
// Usage: node apps/tycho/perf/remote.ts [url] [--browsers chromium,firefox,webkit]
//        [--only switch,paste,…] [--phone] [--port n] [--rounds n]
// Against the release build (`just tycho preview`), whose server answers
// the switch as the Worker does (`worker/src/switch.ts`).

import { createReadStream, existsSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import { tmpdir } from 'node:os';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { headingSeen, watchHeading } from './first-screen.ts';
import { panel } from './panels.ts';

const page0 = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:4173/');
const ORIGIN = page0.origin;
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const browsers = (flag('browsers') ?? 'chromium,firefox,webkit').split(',');
const only = flag('only')?.split(',');
const phone = process.argv.includes('--phone');
const PORT = Number(flag('port') ?? 4296);
const ROUNDS = Number(flag('rounds') ?? 2);
const HOST = `127.0.0.1:${PORT}`;
const AT = `http://${HOST}`;
const TIMEOUT = 60_000;
/** ms after a link's ask is drawn in which its buttons must be held: inside
 *  the page's hold (`ask.tsx`, `LINK_HELD_FOR`, 500). */
const ASK_HELD = 400;
const MOD = process.platform === 'darwin' ? 'Meta' : 'Control';
const WIDE = { width: 1440, height: 900 };
const PHONE = { width: 390, height: 760 };

const DATA = join(import.meta.dirname, '../data');
const FILES: Record<string, string> = {
  'gcat.parquet': join(DATA, 'gcat.parquet'),
  'x3.parquet': join(DATA, 'drop/asteroids-x3.parquet'),
  'x27.parquet': join(DATA, 'drop/asteroids-x27.parquet'),
  /** x27 in 41 row groups of about a million rows, 23.3 MB each. */
  'rg.parquet': join(DATA, 'drop/asteroids-x27-rg1048576.parquet'),
  /** A 44.9 MB footer (600 columns, 1,000 row groups). */
  'footer.parquet': join(DATA, 'drop/footer-600x1000.parquet'),
};
const BUILD: Record<string, string> = {
  'x3.parquet': 'x3.parquet',
  'x27.parquet': 'x27.parquet',
  'rg.parquet': 'x27-rg1048576.parquet',
  'footer.parquet': 'footer',
};
/** A CSV, an encrypted Parquet file's ends, and a Parquet file of 8 rows
 *  (`id`, `answer`; native DuckDB's), written here. */
const BODIES: Record<string, Buffer> = {
  'tiny.parquet': Buffer.from('UEFSMRUAFUwVSiwVEBUAFQYVBgAAJiQCAAAAEAEAAAAAAQUBDkwDAAAABAAAAAUAAAAGAAAABwAAABUAFbwBFWwsFRAVABUGFQYAAF5AAgAAABABBwAAAHJlcGx5IDAZCwAxGQsAMhkLADMZCwA0GQsANRkLLDYHAAAAcmVwbHkgNxUCGTw1ABgNZHVja2RiX3NjaGVtYRUEABUCJQIYAmlkJSIAFQwlAhgGYW5zd2VyJQAAFhAZHBksJgAcFQIZFQAZGAJpZBUCFhAWbhZsJgg8GAQHAAAAGAQAAAAAFgAoBAcAAAAYBAAAAAAREQAAACYAHBUMGRUAGRgGYW5zd2VyFQIWEBbgARaQASZ0PBgHcmVwbHkgNxgHcmVwbHkgMBYAKAdyZXBseSA3GAdyZXBseSAwEREAAAAWzgIWECYIFvwBACgoRHVja0RCIHZlcnNpb24gdjEuNC41IChidWlsZCBmMzFiZTU3YzE4KQDuAAAAUEFSMQ==', 'base64'),
  'rows.csv': Buffer.from('a,b\n1,2\n3,4\n'),
  'sealed.parquet': Buffer.concat([Buffer.from('PARE'), Buffer.alloc(4088), Buffer.from('PARE')]),
};

// ---------------------------------------------------------------- the host

/** What `ok` answers now: up, gone (the connection cut), a status, or the
 *  file replaced (`newdate`: another date; `other`: another size), or
 *  served with no date; `silent` never answers a `GET` of more than 64
 *  bytes, `drip` sends one in 8 pieces, 5 s apart, `holding` answers
 *  nothing until the mode is another, `sizeless` answers one `HEAD` (the
 *  probe's), then no other and no `GET` of the first byte, and `late` sends
 *  the first two such `GET`s 40 s late. */
type Mode = 'up' | 'down' | 'silent' | 'drip' | 'holding' | 'sizeless' | 'late' | '403' | '404' | 'newdate' | 'nodate' | 'other';
let mode: Mode = 'up';
/** What `sizeless` and `late` have been asked, set to 0 with the mode. */
let turns = 0;
const DATE = 'Wed, 10 Dec 2026 08:00:00 GMT';
const LATER = 'Thu, 11 Dec 2026 09:00:00 GMT';

/** How each case answers; unnamed fields are a host that does everything. */
interface Host {
  noCors?: true;
  noExpose?: true;
  preflight?: 'refuses' | '405';
  whole?: true;
  status?: number;
  gzip?: true;
  html?: true;
  /** A 302 to the same file under `ok`, on this host. */
  redirect?: true;
  stall?: true;
  /** Answers the probe's reads and the worker's `HEAD`, and never a `GET`
   *  of more than 64 bytes: the footer's read. */
  stallPast?: number;
  head?: 403 | 200;
}
const CASES: Record<string, Host> = {
  ok: {},
  'no-cors': { noCors: true },
  'no-expose': { noExpose: true },
  'preflight-refuses-range': { preflight: 'refuses' },
  'preflight-405': { preflight: '405' },
  'ignores-range': { whole: true },
  '403': { status: 403 },
  '404': { status: 404 },
  '416': { status: 416 },
  gzip: { gzip: true },
  html: { html: true },
  redirect: { redirect: true },
  'head-403': { head: 403 },
  'head-200': { head: 200 },
  'head-403-no-expose': { head: 403, noExpose: true },
  'head-200-no-expose': { head: 200, noExpose: true },
  stall: { stall: true },
  'stall-footer': { stallPast: 64 },
};

interface Asked {
  at: number;
  path: string;
  method: string;
  range: string | null;
  bytes: number;
}
let asked: Asked[] = [];
const bytesAsked = () => asked.reduce((sum, a) => sum + a.bytes, 0);

function answer(request: IncomingMessage, response: ServerResponse): void {
  const path = new URL(request.url ?? '/', AT).pathname;
  const [, name = '', file = ''] = path.split('/');
  const host = CASES[name];
  const method = request.method ?? 'GET';
  const range = request.headers.range ?? null;
  if (name === 'ok' && mode === 'holding') return void setTimeout(() => answer(request, response), 100); // wait: poll
  const entry: Asked = { at: Date.now(), path, method, range, bytes: 0 };
  asked.push(entry);
  const cors: Record<string, string> = host?.noCors ? {} : { 'Access-Control-Allow-Origin': '*' };
  if (!host?.noCors && !host?.noExpose) cors['Access-Control-Expose-Headers'] = 'Content-Range, Content-Length, Accept-Ranges, Last-Modified';
  const end = (status: number, headers: Record<string, string | number>, body?: Buffer) => {
    if (method !== 'HEAD' && body) entry.bytes = body.byteLength;
    response.writeHead(status, headers);
    response.end(method === 'HEAD' ? undefined : body);
  };
  if (!host || !(file in FILES || file in BODIES)) return end(404, cors, Buffer.from('no such case or file'));
  if (method === 'OPTIONS') {
    if (host.preflight === '405') return end(405, {});
    return end(204, { ...cors, 'Access-Control-Allow-Methods': 'GET, HEAD', ...(host.preflight === 'refuses' ? {} : { 'Access-Control-Allow-Headers': 'Range' }) });
  }
  if (host.stall) return; // never answered
  if (name === 'ok' && mode === 'down') return void request.socket.destroy();
  if (name === 'ok' && (mode === '403' || mode === '404')) return end(Number(mode), { ...cors, 'Content-Type': 'text/plain' }, Buffer.from(mode));
  if (host.redirect) return end(302, { ...cors, Location: `/ok/${file}` });
  if (host.status) return end(host.status, { ...cors, 'Content-Type': 'text/plain' }, Buffer.from(`${host.status}`));
  if (host.html) return end(200, { ...cors, 'Content-Type': 'text/html; charset=utf-8' }, Buffer.from('<!doctype html><title>Sign in</title><p>A page, not a file.</p>'));
  const served = name === 'ok' && mode === 'other' ? FILES['gcat.parquet']! : FILES[file];
  const body = BODIES[file];
  if (served && !existsSync(served)) return end(404, cors, Buffer.from('not built'));
  const size = body ? body.byteLength : statSync(served!).size;
  const base: Record<string, string | number> = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Cache-Control': 'no-store' };
  if (!(name === 'ok' && mode === 'nodate')) base['Last-Modified'] = name === 'ok' && mode === 'newdate' ? LATER : DATE;
  if (method === 'HEAD' && host.head === 403) return end(403, cors);
  if (name === 'ok' && mode === 'sizeless' && ((method === 'HEAD' && turns++ > 0) || range === 'bytes=0-0')) return; // never answered
  const wanted = /^bytes=(\d*)-(\d*)$/.exec(range ?? '');
  const read = (start: number, stop: number) => (body ? body.subarray(start, stop + 1) : null);
  if (!wanted || host.whole || (method === 'HEAD' && host.head === 200)) {
    response.writeHead(200, { ...base, 'Content-Length': size });
    if (method === 'HEAD') return void response.end();
    entry.bytes = size;
    return body ? void response.end(body) : void createReadStream(served!).pipe(response);
  }
  const [, first, last] = wanted;
  const start = first === '' ? Math.max(0, size - Number(last)) : Number(first);
  const stop = first === '' || last === '' ? size - 1 : Math.min(Number(last), size - 1);
  if (start > stop || start >= size) return end(416, { ...cors, 'Content-Range': `bytes */${size}` });
  if (host.stallPast && method === 'GET' && stop - start + 1 > host.stallPast) return; // never answered
  const headers = { ...base, 'Content-Range': `bytes ${start}-${stop}/${size}` };
  if (host.gzip) {
    const part = read(start, stop) ?? readFileSync(served!).subarray(start, stop + 1);
    const zipped = gzipSync(part);
    return end(206, { ...headers, 'Content-Encoding': 'gzip', 'Content-Length': zipped.byteLength }, zipped);
  }
  const large = name === 'ok' && method === 'GET' && stop - start + 1 > 64;
  if (large && mode === 'silent') return; // never answered
  if (large && mode === 'late' && turns++ < 2) {
    const body = readFileSync(served!).subarray(start, stop + 1);
    // wait: fixed, the host's own pace
    return void setTimeout(() => {
      response.writeHead(206, { ...headers, 'Content-Length': body.byteLength });
      response.end(body);
    }, 40_000);
  }
  response.writeHead(206, { ...headers, 'Content-Length': stop - start + 1 });
  if (method === 'HEAD') return void response.end();
  entry.bytes = stop - start + 1;
  if (large && mode === 'drip') return drip(response, readFileSync(served!).subarray(start, stop + 1));
  const part = read(start, stop);
  if (part) return void response.end(part);
  createReadStream(served!, { start, end: stop }).pipe(response);
}
/** `body` in 8 pieces, 5 s apart, the first at once. */
function drip(response: ServerResponse, body: Buffer): void {
  const piece = Math.ceil(body.byteLength / 8);
  for (let n = 0; n < 8; n++)
    // wait: fixed, the host's own pace
    setTimeout(() => {
      const part = body.subarray(n * piece, (n + 1) * piece);
      if (n === 7) response.end(part);
      else response.write(part);
    }, n * 5000);
}
const server = createServer(answer);
await new Promise<void>((resolve) => server.listen(PORT, '127.0.0.1', resolve));

// ------------------------------------------------------------- the page

type W = { state: string; name: string | null; rows: number | null; message: string | null; notice: string | null; engine: string; status: string | null; recovery: string };
type CheckGlobal = {
  __tychoWorkbench?: W;
  __tychoTable?: { rows: number; first: number; end: number; pending: number; failed: number; selection: unknown };
  __tychoTableLayout?: { left: number; top: number; rowHeight: number; columns: { name: string; x: number; width: number; hidden?: boolean; icon?: unknown }[] };
  __tychoViews?: { views: unknown[]; tasks: unknown[] };
  __tychoBridge?: Record<string, (...args: unknown[]) => Promise<unknown>>;
  __checkHeld?: Map<string, string>;
  /** Every name registered, in order, held still or not, and the words of
   *  each query refused (`damaged`). */
  __checkRegistered?: string[];
  __checkRefusals?: string[];
  __checkWorkers?: Worker[];
  /** When a link's ask was drawn, and how long after it Allow's click
   *  landed (`links`). */
  __checkAskDrawn?: number;
  __checkAskClick?: number;
  /** The last remote name registered, and the head of each query sent
   *  since naming a remote name before it (`queued`). */
  __checkLastRemote?: string;
  __checkStale?: string[];
  __tychoBuilt?: { views: { id: number; index: unknown; groups: unknown }[] };
};

/** An init script: the bridge's registrations heard (each name held, and
 *  whether its source was an address), the engine's worker kept (so a
 *  check can stop it as it stops), and the save dialog absent (an export
 *  is downloaded). */
function instrument(): void {
  const g = globalThis as unknown as CheckGlobal;
  g.__checkHeld = new Map();
  g.__checkRegistered = [];
  g.__checkRefusals = [];
  let bridge: CheckGlobal['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(value) {
      const register = value.registerFile.bind(value);
      const drop = value.dropFile.bind(value);
      // A worker stopped by the bridge (Restart DuckDB) takes every name it
      // held with it; the next worker holds none.
      const stop = value.stop.bind(value);
      value.stop = (...args: unknown[]) => {
        g.__checkHeld!.clear();
        return stop(...args);
      };
      value.registerFile = async (name: unknown, source: unknown) => {
        const answer = (await register(name, source)) as { name?: string } | undefined;
        const remote = typeof source === 'string' || (typeof source === 'object' && source !== null && 'url' in source);
        g.__checkHeld!.set(String(answer?.name ?? name), remote ? 'remote' : 'local');
        g.__checkRegistered!.push(String(answer?.name ?? name));
        if (remote) g.__checkLastRemote = String(answer?.name ?? name);
        return answer;
      };
      const query = value.query.bind(value);
      value.query = (sql: unknown, ...rest: unknown[]) => {
        const sent = (g as unknown as { __checkSent?: (at: number, sql: string, reads: boolean, listed: boolean, footer: boolean) => Promise<number> }).__checkSent;
        const done = (g as unknown as { __checkDone?: (id: number) => void }).__checkDone;
        const text = String(sql);
        ((g as unknown as { __checkQueries: [number, string][] }).__checkQueries ??= []).push([Date.now(), text.slice(0, 240)]);
        // A count of a filter's kept rows by row group (`table::ask::kept_sql`)
        // failed while the check asks (`uncounted`), never sent.
        const failing = g as unknown as { __checkFailCounts?: number; __checkCountsFailed?: number };
        if ((failing.__checkFailCounts ?? 0) > 0 && /AS g, count\(\*\) AS n FROM/.test(text)) {
          failing.__checkFailCounts! -= 1;
          failing.__checkCountsFailed = (failing.__checkCountsFailed ?? 0) + 1;
          return Promise.reject(new Error('check: the count failed'));
        }
        // Told to the script, which keeps them across the page's loads:
        // whether it names a remote file, and whether it reads a page by
        // its rows' numbers.
        const reads = [...g.__checkHeld!.entries()].some(([name, kind]) => kind === 'remote' && text.includes(name));
        // A query naming a remote name an earlier registration gave, sent
        // after a later one (the file registered again): written before it.
        if ([...g.__checkHeld!.entries()].some(([name, kind]) => kind === 'remote' && name !== g.__checkLastRemote && text.includes(`'${name}'`)))
          (g.__checkStale ??= []).push(text.slice(0, 160));
        const id = sent?.(Date.now(), text.slice(0, 240), reads, text.includes('file_row_number IN ('), text.includes('parquet_metadata('));
        const answer = query(sql, ...rest);
        answer.catch((error: unknown) => g.__checkRefusals!.push(String(error)));
        void Promise.allSettled([answer, id]).then(([, id]) => id.status === 'fulfilled' && id.value !== undefined && done?.(id.value));
        // A `COPY`'s answer, or its failure at a stop, held back while the
        // check holds it (`notnow`), so an export's stop isn't answered.
        const holding = g as unknown as { __checkHoldCopy?: boolean };
        if (holding.__checkHoldCopy && /^COPY /.test(text)) {
          const wait = async () => {
            while (holding.__checkHoldCopy) await new Promise((resolve) => setTimeout(resolve, 50)); // wait: poll
          };
          return answer.then(
            async (value: unknown) => (await wait(), value),
            async (error: unknown) => {
              await wait();
              throw error;
            },
          );
        }
        return answer;
      };
      value.dropFile = async (name: unknown) => {
        await drop(name);
        g.__checkHeld!.delete(String(name));
      };
      bridge = value;
    },
  });
  g.__checkWorkers = [];
  const Base = globalThis.Worker;
  globalThis.Worker = class extends Base {
    constructor(...args: ConstructorParameters<typeof Worker>) {
      super(...args);
      g.__checkWorkers!.push(this);
    }
  };
  Object.defineProperty(globalThis, 'showSaveFilePicker', { configurable: true, get: () => undefined });
  // The probe of ungranted queries (`web/src/main.ts`): each told to the
  // script as the page pushes it, so a page left keeps none from it.
  const ungranted: string[] = [];
  const heard = (g as unknown as { __checkUngranted?: (sql: string) => void }).__checkUngranted;
  ungranted.push = (...sql: string[]) => {
    for (const one of sql) heard?.(one);
    return Array.prototype.push.apply(ungranted, sql);
  };
  (g as unknown as { __tychoUngranted: string[] }).__tychoUngranted = ungranted;
}

const workbench = (page: Page) => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoWorkbench ?? null);
const heldRemote = (page: Page) => page.evaluate(() => [...((globalThis as unknown as CheckGlobal).__checkHeld ?? new Map()).values()].filter((v) => v === 'remote').length);
const idle = (page: Page) => page.evaluate(() => ((globalThis as unknown as CheckGlobal).__tychoViews?.tasks.length ?? 0) === 0);

/** Fails in its own words where the wait ran out (`.claude/rules/perf-harness.md`). */
async function until<T>(what: string, get: () => Promise<T>, test: (value: T) => boolean, timeout = TIMEOUT): Promise<T> {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await get();
    if (test(value)) return value;
    if (Date.now() > end) throw new Error(`timed out: ${what}; at ${JSON.stringify(value)?.slice(0, 300)}`);
    await new Promise((r) => setTimeout(r, 150)); // wait: poll
  }
}
const wbUntil = (page: Page, what: string, test: (w: W) => boolean, timeout = TIMEOUT) => until(what, () => workbench(page), (w) => !!w && test(w), timeout) as Promise<W>;
const opened = (page: Page, name: string, timeout = TIMEOUT) => wbUntil(page, `${name} open`, (w) => w.state === 'open' && w.name === name && w.rows !== null, timeout);
const locked = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('tycho:engine-locked').length > 0, null, { timeout: TIMEOUT });
const firstFrame = (page: Page) => page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: TIMEOUT });
const hydrated = (page: Page) =>
  page.waitForFunction(() => Object.keys(document.querySelector('#first [role=combobox]') ?? {}).some((key) => key.startsWith('__react')) || document.documentElement.hasAttribute('data-file'), null, { timeout: TIMEOUT });
const text = (page: Page, selector: string) => page.locator(selector).first().textContent({ timeout: 1000 }).catch(() => null);
const notice = (page: Page) => text(page, '[data-notice-text]');
const firstScreen = async (page: Page) => (await page.locator('#first').innerText().catch(() => '')).replace(/\s+/g, ' ');
const whereFrom = (page: Page) => page.locator('footer [data-where-from]:visible').first().innerText({ timeout: 1000 }).catch(() => null);
const address = (file: string, kind = 'ok') => `${AT}/${kind}/${file}`;
const pageWith = (search: string) => {
  const u = new URL(page0);
  u.search = search;
  return u.href;
};
const BENCH = pageWith('?bench');

/** The switch turned on as a visitor turns it, by its form, from a page of
 *  the same origin (the endpoint's own refusal of a GET, so the app doesn't
 *  start and get cut off), then the page with `?bench`. */
async function turnOn(page: Page): Promise<void> {
  await page.goto(`${ORIGIN}/remote/on`);
  await Promise.all([
    page.waitForURL((u) => u.pathname === '/', { timeout: TIMEOUT }),
    page.evaluate(() => {
      const form = document.createElement('form');
      form.method = 'post';
      form.action = '/remote/on';
      document.body.append(form);
      form.submit();
    }),
  ]);
  await go(page, BENCH);
  if (!(await page.evaluate(() => document.documentElement.hasAttribute('data-remote')))) throw new Error('the switch turned on, and the page came back strict');
  // The page the redirect loaded was left as it started: a load it had out
  // fails there, which isn't the page's own error.
  await firstFrame(page);
  left.add(page);
}
/** Pages whose errors so far were the redirect's page's, cleared at a turn. */
const left = new Set<Page>();
/** Pages the check is navigating away from: a load the page had out fails
 *  as it's left (a dynamic import, a worker's request), not the page's own. */
const leaving = new Set<Page>();
async function go(page: Page, href: string): Promise<void> {
  leaving.add(page);
  try {
    await page.goto(href);
    await firstFrame(page);
  } finally {
    leaving.delete(page);
  }
}

async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    if (await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null)) break;
    if (tries === 4) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(300); // wait: to convert (the command bar closed)
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}

/** An address typed in the first screen's box and Enter. */
async function typeFirst(page: Page, line: string): Promise<void> {
  const input = page.locator('#first [role=combobox]');
  await input.click();
  await input.fill(line);
  await input.press('Enter');
}

async function openRemote(page: Page, file: string): Promise<W> {
  await locked(page);
  await hydrated(page);
  await typeFirst(page, address(file));
  const w = await opened(page, file);
  await page.waitForTimeout(800); // wait: to convert (the table's pending at 0, idle)
  return w;
}

async function dropFile(page: Page, file: string): Promise<void> {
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
      document.querySelector('canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (input as HTMLInputElement).remove();
  }, input);
}

/** The engine's worker stopped as it stops by itself (an `error` on it). */
const stopWorker = (page: Page) =>
  page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkWorkers!.at(-1)!.dispatchEvent(new ErrorEvent('error', { message: 'check: the worker stopped' })));

/** Column `name`'s header pressed, so the column is selected. */
async function selectColumn(page: Page, name: string): Promise<void> {
  for (let tries = 0; tries < 3; tries++) {
    const where = await page.evaluate((name) => {
      const g = globalThis as unknown as CheckGlobal;
      const l = g.__tychoTableLayout!;
      const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
      const c = l.columns.find((c) => c.name === name && !c.hidden);
      if (!c) return null;
      return { x: canvas.left + l.left + c.x + c.width / 2 + (c.icon ? 10 : 0), y: canvas.top + l.top - l.rowHeight / 2 };
    }, name);
    if (!where) throw new Error(`no shown column ${name}`);
    await page.waitForFunction(({ x, y }) => document.elementFromPoint(x, y)?.tagName === 'CANVAS', where, { timeout: 5000 });
    await page.mouse.move(where.x, where.y);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    await page.mouse.click(where.x, where.y);
    await page.waitForTimeout(450); // wait: to convert (the selection probe's kind)
    const selected = await page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable?.selection as { kind?: string } | null);
    if (selected?.kind === 'columns') return;
  }
  throw new Error(`${name}'s header pressed three times, and no column is selected`);
}

/** The column list open and `name`'s profile asked by its row's press. */
async function openProfile(page: Page, name: string): Promise<void> {
  if (!(await page.locator('#columns button[data-column]').first().isVisible().catch(() => false))) {
    await panel(page, 'columns', true);
    await page.waitForSelector('#columns button[data-column]', { timeout: 10_000 });
  }
  await page.locator(`#columns button[data-column]:is([aria-label="${name}"], [aria-label^="${name}, "])`).click();
  await page.waitForSelector(`#columns [data-profile="${name}"]`, { timeout: 10_000 });
}

/** Nothing fetched from the host for `ms`. */
async function quiet(ms: number): Promise<number> {
  const before = asked.length;
  await new Promise((r) => setTimeout(r, ms)); // wait: fixed, nothing may be fetched in this span
  return asked.length - before;
}

// ------------------------------------------------------------- the bound

/** Each query the bridge sent, told by the init script (`__checkSent`) and
 *  kept here across the page's loads: whether it names a remote file, and
 *  whether it reads a page by its rows' numbers. */
interface Sent {
  at: number;
  sql: string;
  reads: boolean;
  listed: boolean;
  /** Read off the whole query: `sql` is its first 240 characters. */
  footer: boolean;
  done?: number;
}
let sent: Sent[] = [];
const reading = () => sent.some((q) => q.reads && q.done === undefined);

/** The line past which a step or a page asks first (`crate/src/remote.rs`,
 *  `ASK_ABOVE`), and one window of DuckDB-Wasm's read-ahead
 *  (`crate/src/fetch.rs`, `WINDOW`). */
const LINE = 32_000_000;
const READ_AHEAD = 16 * 2 ** 20;
const mb = (bytes: number) => `${(bytes / 1e6).toFixed(1)} MB`;

/** A figure as the page shows it ("about 85 MB", "up to about 1.2 GB"):
 *  the most it stands for, half its last digit up. */
function figure(text: string | null): number {
  const found = /(\d[\d,]*(?:\.\d+)?) (MB|GB|TB)/.exec(text ?? '');
  if (!found) throw new Error(`no figure in ${JSON.stringify(text)}`);
  const digits = found[1]!.replace(/,/g, '');
  const last = digits.includes('.') ? 10 ** -digits.split('.')[1]!.length : 1;
  return (Number(digits) + last / 2) * { MB: 1e6, GB: 1e9, TB: 1e12 }[found[2] as 'MB']!;
}

/**
 * The bound the check holds the host to (`docs/DECISIONS.md`, "Scope",
 * 2026-12-11, "A figure Tycho says counts what DuckDB-Wasm's read-ahead
 * fetches…"): the session cut into stretches, each from a step, a press, or
 * the end of the last to the host's quiet, whose bytes served (counted at
 * the server) stay within the figure the page showed for it, read from the
 * page, plus one read-ahead window a query that names the file. A stretch
 * where nothing was said (a step or a page under the line, a view shown
 * with nothing pressed) is held to the line and a window a query (the
 * same file, 2026-12-12, "What the check holds a read to…"). No figure is
 * worked out here.
 */
class Bound {
  private from = Date.now();
  private what: string;
  private said: number | null = null;
  private say: Say;
  constructor(say: Say, what = 'the open') {
    this.say = say;
    this.what = what;
  }

  /** The stretch so far checked, and the next begun at `what`: under the
   *  figure `said`, or nothing said. */
  begin(what: string, said: number | null): void {
    this.check();
    this.from = Date.now();
    this.what = what;
    this.said = said;
  }

  /** Waits for the host's quiet (no query naming the file out, nothing
   *  served for 1.5 s, no task), then checks the stretch, and begins
   *  what follows it with nothing said. */
  async settled(page: Page, timeout = 5 * TIMEOUT): Promise<void> {
    await until(`the host quiet after ${this.what}`, async () => !reading() && (asked.at(-1)?.at ?? 0) < Date.now() - 1500 && (await idle(page)), (v) => v, timeout);
    this.begin(`what follows ${this.what.replace(/^what follows /, '')}`, null);
  }

  /** Waits for the host's quiet alone, whatever task still asks. */
  async quiet(what: string, timeout = 5 * TIMEOUT): Promise<void> {
    await until(`the host quiet after ${what}`, async () => !reading() && (asked.at(-1)?.at ?? 0) < Date.now() - 1500, (v) => v, timeout);
  }

  private check(): void {
    const to = Date.now();
    const served = asked.filter((a) => a.at >= this.from && a.at < to).reduce((sum, a) => sum + a.bytes, 0);
    const queries = sent.filter((q) => q.reads && q.at >= this.from && q.at < to).length;
    const allowed = this.said === null ? queries * (LINE + READ_AHEAD) : this.said + queries * READ_AHEAD;
    if (served === 0 && queries === 0) return;
    const of = this.said === null ? `nothing said, ${queries} ${queries === 1 ? 'query' : 'queries'} × the line and a window` : `${mb(this.said)} said + ${queries} × a window`;
    this.say(`the bound: ${this.what}: ${mb(served)} served, within ${mb(allowed)} (${of})`, served <= allowed, { served, allowed, queries, said: this.said });
  }
}

// ---------------------------------------------------------------- scenarios

type Say = (what: string, ok: boolean, detail?: unknown) => void;
interface Run {
  context: BrowserContext;
  page: Page;
  say: Say;
  size: { width: number; height: number };
  browser: string;
}
const fileOr = (file: string) => {
  if (!existsSync(FILES[file]!)) throw new Error(`${FILES[file]} isn't built: just tycho drop-files ${BUILD[file] ?? file}`);
};

/** The task list as the workbench publishes it (`task::TaskFacts`). */
type Task = { id: number; kind: string; view: number; running: boolean; asks: string | null; reads?: string };
const tasksOf = (page: Page) => page.evaluate(() => ((globalThis as unknown as CheckGlobal).__tychoViews?.tasks ?? []) as Task[]);
const currentView = (page: Page) => page.evaluate(() => ((globalThis as unknown as CheckGlobal).__tychoViews as unknown as { current?: number } | undefined)?.current ?? null);

/** A press once its ask takes one: an ask drawn in another's place is
 *  held `hold.ts`' 400 ms (`aria-disabled` meanwhile). */
async function pressWhenPressable(page: Page, selector: string): Promise<void> {
  await page.waitForSelector(`${selector}:not([aria-disabled])`, { timeout: 5000 });
  await page.locator(selector).first().click();
}

/** A query that reads the file's rows: not a page read by its rows'
 *  numbers, not the footer's (`parquet_metadata`, read at the open and
 *  kept by DuckDB's metadata cache). */
const readsRows = (q: Sent) => q.reads && !q.sql.includes('file_row_number') && !q.footer;

/** Bytes the host served for `ms`. */
async function servedIn(ms: number): Promise<number> {
  const from = bytesAsked();
  await new Promise((r) => setTimeout(r, ms)); // wait: fixed, bytes counted over this span
  return bytesAsked() - from;
}

/** The left panel open, for the views list and its New view. */
async function viewsPanel(page: Page): Promise<void> {
  if (await page.locator('section[aria-label=Views]').isVisible().catch(() => false)) return;
  await panel(page, 'columns', true);
  await page.waitForSelector('section[aria-label=Views] [data-new-view]', { timeout: 10_000 });
}

/** An option of the group editor's field `label` picked by its name. */
async function pick(page: Page, label: string, name: RegExp): Promise<void> {
  await page.locator(`[data-group-editor] [aria-label="${label}"]`).first().click();
  await page.getByRole('option', { name }).first().click();
  await page.waitForSelector('[role=listbox]', { state: 'detached', timeout: 5000 }).catch(() => null);
}

const SCENARIOS: Record<string, { phone?: true; strict?: true; run: (r: Run) => Promise<void> }> = {
  switch: {
    phone: true,
    strict: true,
    async run({ context, page, say }) {
      fileOr('x3.parquet');
      await page.goto(page0.href);
      await firstFrame(page);
      await hydrated(page);
      await page.waitForTimeout(500); // wait: to convert (the first screen ready)
      const before = asked.length;
      await typeFirst(page, address('x3.parquet'));
      await page.waitForSelector('[data-ask=typed]', { timeout: 10_000 });
      say('strict: an address asks in the box', (await text(page, '[data-ask=typed]'))?.includes(`Opening this file means reading from ${HOST}`) ?? false, await text(page, '[data-ask=typed]'));
      say('strict: focus on Allow', await page.evaluate(() => document.activeElement?.hasAttribute('data-ask-allow') ?? false));
      await page.locator('[data-ask-not-now]').click();
      await page.waitForSelector('[data-ask]', { state: 'detached', timeout: 5000 });
      say('"Not now" lets it go', true);
      await typeFirst(page, address('x3.parquet'));
      await page.waitForSelector('[data-ask=typed]', { timeout: 10_000 });
      say('strict: nothing asked of the host before Allow', asked.length === before, { asked: asked.length - before });
      await Promise.all([page.waitForURL((u) => u.hash.length > 1, { timeout: TIMEOUT }), page.locator('[data-ask-allow]').click()]);
      await firstFrame(page);
      const after = await page.evaluate(() => ({ remote: document.documentElement.hasAttribute('data-remote'), path: location.pathname, hash: location.hash }));
      say('Allow: reloaded remote at /, the address after the #', after.remote && after.path === '/' && after.hash === `#${address('x3.parquet')}`, after);
      await page.waitForFunction(() => document.documentElement.hasAttribute('data-file'), null, { timeout: TIMEOUT });
      say('Allow: the file opens', true);
      await page.waitForTimeout(800); // wait: to convert (the globe visible)
      say('the globe shown', await page.locator('[data-globe]').isVisible());
      await page.locator('[data-globe]').click();
      await page.waitForSelector('[data-globe-menu]', { timeout: 5000 });
      say("the globe's menu names the file it closes", (await page.locator('[data-globe-menu]').innerText()).includes('x3.parquet closes'), await page.locator('[data-globe-menu]').innerText());
      await page.keyboard.press('Escape');
      const other = await context.newPage();
      await other.goto(page0.href);
      await firstFrame(other);
      say('a new tab of the same browser: remote', await other.evaluate(() => document.documentElement.hasAttribute('data-remote')));
      await other.close();
      await page.locator('[data-globe]').click();
      await page.waitForSelector('[data-turn-off]', { timeout: 5000 });
      await Promise.all([page.waitForURL(() => true, { waitUntil: 'load', timeout: TIMEOUT }), page.locator('[data-turn-off]').click()]);
      await firstFrame(page);
      await hydrated(page);
      await page.waitForTimeout(1000); // wait: to convert (the strict page's state after the reload)
      const off = await page.evaluate(() => ({ remote: document.documentElement.hasAttribute('data-remote'), hash: location.hash, ask: !!document.querySelector('[data-ask]'), file: document.documentElement.hasAttribute('data-file') }));
      say('"Turn off" with a file open: strict, its first screen, no ask', !off.remote && off.hash === '' && !off.ask && !off.file, off);
      const words = await whereFrom(page);
      say('…"Local only"', words === null || words === 'Local only', words);
      // The ask over a file the visitor opened: the sample.
      await page.locator('#first [data-action=sample]').click();
      await page.waitForFunction(() => document.documentElement.hasAttribute('data-file'), null, { timeout: TIMEOUT });
      await page.waitForTimeout(800); // wait: to convert (the sample's first rows)
      const asking = asked.length;
      await command(page, address('x3.parquet'));
      await page.waitForSelector('#remote-ask [data-ask=over]', { timeout: 10_000 }).catch(() => null);
      const over = await text(page, '#remote-ask');
      say('the ask over a file names the file the reload closes', over?.includes('gcat.parquet and its views close with the reload') ?? false, over);
      say('…nothing asked of the host', asked.length === asking);
      await Promise.all([page.waitForURL((u) => u.hash.length > 1, { timeout: TIMEOUT }), page.locator('[data-ask-allow]').click()]);
      await firstFrame(page);
      await page.waitForFunction(() => document.documentElement.hasAttribute('data-file'), null, { timeout: TIMEOUT });
      await page.waitForTimeout(800); // wait: to convert (the open said in the live region)
      // The live region names the file shown (the header doesn't at a phone).
      const name = await until('the open said', () => text(page, '[data-opening]'), (t) => !!t?.startsWith('x3.parquet is open'), 15_000).catch(() => text(page, '[data-opening]'));
      say('Allow: the reload closed the sample, the address opened', !!name?.startsWith('x3.parquet is open'), name);
    },
  },

  paste: {
    strict: true,
    async run({ page, say }) {
      const line = address('x3.parquet');
      // React's chunk held until Enter is pressed, so the paste and Enter
      // land on the page before React, as on a slow network.
      let release = () => {};
      const held = new Promise<void>((resolve) => (release = resolve));
      await page.route(/\/assets\/hydrate-[\w-]+\.js$/, async (route) => {
        await held;
        await route.continue();
      });
      const wasm = page.waitForRequest(/\.wasm/);
      await page.goto(page0.href, { waitUntil: 'commit' });
      const input = page.locator('#first [role=combobox]');
      await input.waitFor();
      await wasm;
      await page.waitForSelector('#table-slot canvas', { state: 'attached', timeout: TIMEOUT });
      await input.focus();
      const before = await page.evaluate(() => !Object.keys(document.querySelector('#first [role=combobox]')!).some((key) => key.startsWith('__react')));
      if (before)
        await page.evaluate((text) => {
          const box = document.querySelector<HTMLInputElement>('#first [role=combobox]')!;
          box.value = text;
          box.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste' }));
        }, line);
      else await input.fill(line);
      await page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: TIMEOUT });
      await input.press('Enter');
      const owned = await page.evaluate(() => Object.keys(document.querySelector('#first [role=combobox]')!).some((key) => key.startsWith('__react')));
      release();
      await page.waitForSelector('[data-ask=typed]', { timeout: 15_000 });
      say('an address pasted and Enter before React: the ask once it loads', before && !owned, { before, owned });
      say('…the text kept at the hand-over', (await input.inputValue()) === line);
      await page.locator('[data-ask-not-now]').click();
      await hydrated(page);
      await input.fill('');
      await input.fill(line);
      await input.press('Enter');
      await page.waitForSelector('[data-ask=typed]', { timeout: 10_000 });
      say('an address pasted and Enter after React: the ask', true);
      await page.locator('[data-ask-not-now]').click();
      await input.fill('');
      await page.locator('body').click({ position: { x: 5, y: 500 } });
      await input.focus();
      await page.keyboard.press('u');
      say("the URL row's letter U: focus in the box, nothing typed", (await input.inputValue()) === '' && (await page.evaluate(() => document.activeElement?.getAttribute('role') === 'combobox')));
      say('nothing asked of the host', asked.length === 0, { asked: asked.length });
    },
  },

  open: {
    phone: true,
    async run({ page, say, size }) {
      fileOr('x3.parquet');
      await turnOn(page);
      await locked(page);
      await hydrated(page);
      await page.waitForTimeout(500); // wait: fixed, nothing may be said or asked in this span
      say('no file: the status bar says nothing', size.width < 640 || (await whereFrom(page)) === null, await whereFrom(page));
      say('nothing asked of the host before the press', asked.length === 0);
      const length = await page.evaluate(() => history.length);
      await typeFirst(page, address('x3.parquet'));
      const opening = await until('the live region opening', () => text(page, '[data-opening]'), (t) => !!t, 15_000).catch(() => null);
      say('the live region: "Opening x3.parquet from <host>"', opening === `Opening x3.parquet from ${HOST}` || !!opening?.startsWith('x3.parquet is open'), opening);
      const w = await opened(page, 'x3.parquet');
      await page.waitForFunction(() => (globalThis as unknown as CheckGlobal).__tychoTable?.pending === 0, null, { timeout: TIMEOUT });
      await page.waitForTimeout(1200); // wait: to convert (the live region's open words)
      const said = await text(page, '[data-opening]');
      say('the live region: open, its facts', !!said?.startsWith('x3.parquet is open. Parquet'), said);
      say('its rows', (w.rows ?? 0) > 1_000_000, w.rows);
      const size3 = statSync(FILES['x3.parquet']!).size;
      const first = bytesAsked();
      say('the first rows fetch a small share of the file', first > 0 && first < size3 * 0.1, { bytes: first, size: size3 });
      if (size.width >= 640) {
        const status = await whereFrom(page);
        say("the status bar: the host and what's read", !!status?.startsWith(`Read from ${HOST} ·`), status);
      }
      const where = await page.evaluate(() => ({ hash: location.hash, length: history.length }));
      say("the address in the page's own, no history entry", where.hash === `#${address('x3.parquet')}` && where.length === length, where);
      if (size.width >= 640) {
        await page.getByRole('button', { name: /x3\.parquet/ }).first().click();
        const soFar = await page.waitForSelector('[data-remote-read]', { timeout: 5000 }).then((e) => e.innerText()).catch(() => null);
        say('the file\'s menu: "so far"', / so far · the file is [\d.]+ [kMG]B$/.test(soFar ?? ''), soFar);
        await page.keyboard.press('Escape');
      }
      // A scroll to the end.
      await command(page, `jump ${w.rows}`);
      const end = await until('the last rows', () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable ?? null), (t) => !!t && t.end >= t.rows && t.pending === 0, TIMEOUT).catch(() => page.evaluate(() => ({ failed: (globalThis as unknown as CheckGlobal).__tychoTable })));
      say('a scroll to the end: the last rows read', !!end, end);
      say('…still a share of the file', bytesAsked() < size3 * 0.25, { bytes: bytesAsked() });
      // The log's open entry.
      if (size.width >= 640) {
        await panel(page, 'log', true);
        await page.waitForSelector('#log li[data-entry]', { timeout: 5000 });
        const entry = await page.locator('#log li[data-entry]').first().innerText();
        say("the log's open entry: its name alone", entry.includes('x3.parquet') && !entry.includes(HOST) && !entry.includes('http'), entry);
        await panel(page, 'log', false);
      }
      // The tab's own reload opens at once.
      const beforeReload = asked.length;
      await page.reload();
      await opened(page, 'x3.parquet');
      say("the tab's reload opens at once", asked.length > beforeReload);
      await page.waitForTimeout(800); // wait: to convert (the reopened file's first rows)
      // A second address from the bar asks first (Context 7): its words
      // name what closes, "Open the file" is the primary button and
      // Enter's, "Keep x3.parquet" Escape's, the foot's keys in that order;
      // nothing is asked of its host, and Escape keeps the file.
      const before = asked.length;
      const askOver = async (line: string) => {
        await command(page, line);
        await page.waitForSelector('#remote-ask [data-ask=replace]', { timeout: 10_000 });
        await until('the ask focused on its yes', () => page.evaluate(() => document.activeElement?.hasAttribute('data-ask-allow') ?? false), (focused) => focused, 5000);
      };
      await askOver(address('gcat.parquet'));
      const over = await page.evaluate(() => {
        const ask = document.querySelector<HTMLElement>('#remote-ask [data-ask=replace]')!;
        return {
          text: ask.innerText.replace(/\s+/g, ' '),
          allow: ask.querySelector<HTMLElement>('[data-ask-allow]')!.innerText,
          primary: ask.querySelector('[data-ask-allow]')!.className.includes('bg-accent-fill'),
          keep: ask.querySelector<HTMLElement>('[data-ask-not-now]')!.innerText,
          foot: (ask.querySelector<HTMLElement>('[data-ask-foot]')?.innerText ?? '').replace(/\s+/g, ' '),
        };
      });
      say('a second address over the file: the ask names what closes', over.text.includes('Open this file in place of x3.parquet?') && over.text.includes('x3.parquet, its view, and its log close when it opens.'), over.text);
      say('…"Open the file" primary and focused, "Keep x3.parquet" plain', over.allow === 'Open the file' && over.primary && over.keep === 'Keep x3.parquet', over);
      say("…the foot's keys: ↵ open, then esc keep x3.parquet", size.width < 640 || /↵ ?open.*esc ?keep x3\.parquet/.test(over.foot), over.foot);
      say('…nothing asked of its host', asked.length === before, { asked: asked.length - before });
      await page.keyboard.press('Escape');
      await until('the ask gone', () => page.$('[data-ask]'), (ask) => ask === null, 5000);
      const kept = await workbench(page);
      say('Escape keeps x3.parquet, nothing asked of the host', kept?.state === 'open' && kept.name === 'x3.parquet' && asked.length === before, { kept: kept?.name, asked: asked.length - before });
      // Pressed, an address that reads nothing leaves the file open: its
      // host is asked for the file's size and ends first, the refusal said
      // in the notice.
      await askOver(address('gcat.parquet', '404'));
      await page.keyboard.press('Enter');
      const refusal = await until('the refusal in the notice', () => text(page, '[data-notice] [data-notice-text]'), (t) => !!t?.includes('has no file at that address'), 15_000).catch(() => text(page, '[data-notice]'));
      say('Enter on an address that reads nothing: the refusal said, x3.parquet still open', !!refusal?.includes(`${HOST} has no file at that address. x3.parquet is still open.`) && (await workbench(page))?.name === 'x3.parquet', refusal);
      say('…one remote file held, the refused one dropped', (await heldRemote(page)) === 1, await heldRemote(page));
      // A host that doesn't answer: said in the notice while x3.parquet
      // stays, and its × gives it up.
      await askOver(address('gcat.parquet', 'stall'));
      await page.keyboard.press('Enter');
      const probing = await until('the probe said', () => text(page, '[data-notice=plain] [data-notice-text]'), (t) => !!t?.startsWith(`Asking ${HOST} for gcat.parquet`), 10_000).catch(() => text(page, '[data-notice]'));
      say('…a host that waits: said in the notice, x3.parquet stays open meanwhile', probing === `Asking ${HOST} for gcat.parquet: x3.parquet stays open until it answers.` && (await workbench(page))?.name === 'x3.parquet', probing);
      await page.getByRole('button', { name: 'Stop', exact: true }).click();
      // None comes back in its place, the last address's refusal least of
      // all: the read waits a second for a notice before it says none.
      const after = await until('the probe given up', () => text(page, '[data-notice]'), (notice) => !notice?.startsWith('Asking'), 5000);
      say('…given up, no notice for a second: the refusal of the address before it stays gone', after === null, after);
      await page.waitForTimeout(500); // wait: fixed, nothing may open in this span
      say('…its × gives it up: x3.parquet open, one remote file held', (await workbench(page))?.name === 'x3.parquet' && (await heldRemote(page)) === 1, { name: (await workbench(page))?.name, held: await heldRemote(page) });
      // Enter on the ask opens it in the file's place.
      await askOver(address('gcat.parquet'));
      await page.keyboard.press('Enter');
      await opened(page, 'gcat.parquet');
      await page.waitForTimeout(800); // wait: to convert (one remote file held)
      say('Enter opens a second address in place of the first, one remote file held', (await heldRemote(page)) === 1, await heldRemote(page));
      say('…still no history entry', (await page.evaluate(() => history.length)) === length);
      const credit = await page.evaluate(() => document.body.innerText.includes('planet4589'));
      say("gcat from a URL: no credit shown", !credit);
      // The sample after it: no remote file held.
      await command(page, 'open sample');
      await page.waitForTimeout(300); // wait: to convert (the sample open, or the workbench unchanged)
      if ((await workbench(page))?.name !== 'gcat.parquet' || (await heldRemote(page)) > 0) {
        await go(page, BENCH);
        await hydrated(page);
      }
      // A dropped file in the remote state, and its credit: dropped while
      // an address over the file is asked of a host that waits, the drop
      // is the newer choice and the address gives way.
      await locked(page);
      if ((await workbench(page))?.state === 'open') {
        await askOver(address('gcat.parquet', 'stall'));
        await page.keyboard.press('Enter');
        await until('the probe said', () => text(page, '[data-notice=plain] [data-notice-text]'), (t) => !!t?.startsWith(`Asking ${HOST}`), 10_000);
      }
      await dropFile(page, FILES['gcat.parquet']!);
      await wbUntil(page, 'the dropped file open', (w) => w.state === 'open' && (w.name === 'gcat.parquet') && w.rows !== null);
      await page.waitForTimeout(1200); // wait: to convert (no remote file held, the status bar's words)
      say('a dropped file: no remote file held, an address asked of its host given up', (await heldRemote(page)) === 0 && !(await text(page, '[data-notice]'))?.startsWith('Asking'), await heldRemote(page));
      if (size.width >= 640) say('a dropped file in the remote state: "Stays in this tab"', (await whereFrom(page)) === 'Stays in this tab', await whereFrom(page));
      say("a dropped file's metadata credit: shown none", !(await page.evaluate(() => document.body.innerText.includes('planet4589'))));
      say('the address off the page\'s own', await page.evaluate(() => location.hash === ''));
    },
  },

  links: {
    strict: true,
    async run({ context, page, say }) {
      fileOr('x3.parquet');
      await watchHeading(page);
      await page.addInitScript(() => {
        new MutationObserver((_, seen) => {
          if (!document.querySelector('[data-ask=link]')) return;
          (globalThis as unknown as CheckGlobal).__checkAskDrawn = performance.now();
          seen.disconnect();
        }).observe(document, { subtree: true, childList: true });
      });
      await page.goto(`${page0.href}#${address('x3.parquet')}`);
      // Keys held from the link's page: Enter as the ask draws, and a click
      // on Allow within its hold, answer nothing; focus is on the ask's
      // group, not its yes. The click goes by the mouse, since a locator's
      // waits for the hold to end (`aria-disabled`). One that lands past
      // the hold, the machine busy, is stopped before the page hears it,
      // and the page loaded again for another.
      let click: number | null = null;
      for (let tries = 0; tries < 5; tries++) {
        if (tries > 0) await page.reload();
        await firstFrame(page);
        await page.waitForSelector('[data-ask=link]', { timeout: TIMEOUT });
        await page.evaluate((within) => {
          const g = globalThis as unknown as CheckGlobal;
          addEventListener(
            'click',
            (event) => {
              if (!(event.target as Element).closest('[data-ask-allow]')) return;
              g.__checkAskClick = performance.now() - g.__checkAskDrawn!;
              if (g.__checkAskClick > within) event.stopImmediatePropagation();
            },
            { capture: true, once: true },
          );
        }, ASK_HELD);
        await page.keyboard.press('Enter');
        const allow = (await page.locator('[data-ask-allow]').boundingBox())!;
        await page.mouse.click(allow.x + allow.width / 2, allow.y + allow.height / 2);
        // Null where the click was answered: the page is on its way out.
        click = await page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkAskClick ?? null).catch(() => null);
        if (click === null || click <= ASK_HELD) break;
      }
      await page.keyboard.press('Enter');
      await page.waitForTimeout(1500); // wait: fixed, nothing may answer the ask in this span
      const held = await page.evaluate(() => ({ remote: document.documentElement.hasAttribute('data-remote'), ask: !!document.querySelector('[data-ask=link]'), group: document.activeElement?.matches('[data-ask=link]') ?? false }));
      say("a link's ask: Enter and a click as it draws answer nothing", click !== null && click <= ASK_HELD && !held.remote && held.ask, { ...held, click });
      say("…focus on its group, not on Allow", held.group, held);
      await page.keyboard.press('Enter');
      await page.waitForTimeout(500); // wait: fixed, nothing may answer the ask in this span
      say('…and Enter there answers nothing', !(await page.evaluate(() => document.documentElement.hasAttribute('data-remote'))) && !!(await page.$('[data-ask=link]')));
      say('a link onto the strict page: the ask', (await text(page, '[data-ask=link]'))?.includes('x3.parquet') ?? false, await text(page, '[data-ask=link]'));
      // Its keys start on its group, so its foot says Tab first.
      const foot = ((await text(page, '[data-ask=link] [data-ask-foot]')) ?? '').replace(/\s+/g, ' ');
      say("…its foot: tab, then ↵ allow, then esc not now", /tab ?then ?↵ ?allow.*esc ?not now/.test(foot), foot);
      say('…nothing asked of the host', asked.length === 0);
      // The ask is taller than the rows it takes the place of, and grows
      // downward; in a window too short for that, the group moves up to fit.
      const { tops } = await headingSeen(page);
      say('…the heading never moved as it arrived', tops.length === 1, tops);
      const wide = page.viewportSize()!;
      await page.setViewportSize({ width: 1280, height: 560 });
      const short = await page.evaluate(() => ({ foot: document.querySelector('[data-ask-foot]')!.getBoundingClientRect().bottom, room: document.querySelector('#first')!.getBoundingClientRect().bottom }));
      say('…its foot inside a short window', short.foot > 0 && short.foot <= short.room, short);
      await page.setViewportSize(wide);
      await turnOn(page);
      await locked(page);
      const tab = await context.newPage();
      await tab.goto(`${BENCH}#${address('x3.parquet')}`);
      await firstFrame(tab);
      await tab.waitForSelector('[data-ask=open]', { timeout: TIMEOUT });
      await tab.waitForTimeout(1000); // wait: fixed, nothing may be asked of the host in this span
      say('a link onto the remote page: one press', true);
      say('…nothing asked of the host before it', asked.length === 0, { asked: asked.length });
      await tab.locator('[data-ask-allow]').click();
      await opened(tab, 'x3.parquet');
      say('…then open', true);
      await tab.close();
    },
  },

  notnow: {
    strict: true,
    async run({ page, say }) {
      fileOr('x3.parquet');
      await go(page, BENCH);
      await locked(page);
      await hydrated(page);
      await dropFile(page, FILES['x3.parquet']!);
      await opened(page, 'asteroids-x3.parquet');
      await page.waitForTimeout(800); // wait: to convert (the file's first rows)
      // An export whose `COPY` isn't answered, its stop neither, while held.
      await page.evaluate(() => ((globalThis as unknown as { __checkHoldCopy: boolean }).__checkHoldCopy = true));
      await command(page, 'export csv');
      await until('the export writing', () => tasksOf(page), (t) => t.some((x) => x.kind === 'export' && x.running), 30_000);
      const before = asked.length;
      await command(page, address('x3.parquet'));
      await page.waitForSelector('#remote-ask [data-ask=over]', { timeout: 10_000 });
      await page.locator('#remote-ask [data-ask-allow]').click();
      await page.waitForSelector('#remote-ask [data-ask-export]', { timeout: 5000 });
      say('Allow with an export writing: "Stop it?" first', true);
      await page.locator('#remote-ask [data-ask-allow]').click();
      await page.waitForTimeout(300); // wait: to convert (Allow's aria-disabled)
      say('…its stop waiting: Allow off', (await page.getAttribute('#remote-ask [data-ask-allow]', 'aria-disabled').catch(() => null)) === 'true');
      await page.locator('#remote-ask [data-ask-not-now]').click();
      await page.waitForTimeout(300); // wait: to convert (the ask gone)
      // The stop still out: the export stopping, nothing left to stop. Allow
      // waits on it, asking nothing and posting nothing.
      await command(page, address('x3.parquet'));
      await page.waitForSelector('#remote-ask [data-ask=over]', { timeout: 10_000 });
      await page.locator('#remote-ask [data-ask-allow]').click();
      await page.waitForTimeout(500); // wait: fixed, nothing may be posted in this span
      const stopping = await page.evaluate(() => ({
        remote: document.documentElement.hasAttribute('data-remote'),
        off: document.querySelector('#remote-ask [data-ask-allow]')?.getAttribute('aria-disabled') ?? null,
        asked: !!document.querySelector('#remote-ask [data-ask-export]'),
      }));
      say('Allow with only a stop under way: it waits, asking nothing, posting nothing', !stopping.remote && stopping.off === 'true' && !stopping.asked, stopping);
      // Reloaded into the remote state: nothing after this is the ask's.
      if (stopping.remote) return;
      await page.locator('#remote-ask [data-ask-not-now]').click();
      await page.waitForTimeout(300); // wait: to convert (the ask gone)
      await page.evaluate(() => ((globalThis as unknown as { __checkHoldCopy: boolean }).__checkHoldCopy = false));
      await until('the export stopped', () => tasksOf(page), (t) => !t.some((x) => x.kind === 'export'), 30_000);
      await page.waitForTimeout(3000); // wait: fixed, nothing may be allowed after the stop ends
      const after = await page.evaluate(() => ({ remote: document.documentElement.hasAttribute('data-remote'), hash: location.hash, file: document.documentElement.hasAttribute('data-file') }));
      say('"Not now" during the stop: nothing allowed once it ends, the file still open', !after.remote && after.hash === '' && after.file, after);
      say('…nothing asked of the host', asked.length === before, { asked: asked.length - before });
    },
  },

  refusals: {
    phone: true,
    async run({ page, say }) {
      await turnOn(page);
      await locked(page);
      await hydrated(page);
      const cases: [string, RegExp][] = [
        ['pin mag', /Paste a Parquet file's address, starting https:\/\//],
        ['http://example.com/a.parquet', /Tycho opens https:\/\/ addresses: a browser blocks an http:\/\/ file/],
        ['https://someone:secret@example.com/a.parquet', /holds a user name or a password\. Tycho sends no sign-in/],
      ];
      for (const [line, words] of cases) {
        await typeFirst(page, line);
        const said = await until(`the line for ${line}`, () => text(page, '[data-first-line]'), (t) => !!t, 10_000).catch(() => null);
        say(`"${line}" said in its words`, !!said && words.test(said), said);
      }
      for (const [file, words] of [
        ['rows.csv', /rows\.csv is a CSV/],
        ['sealed.parquet', /sealed\.parquet is an encrypted Parquet file.*Tycho can't read those/],
      ] as const) {
        await typeFirst(page, address(file));
        const said = await until(`${file} refused`, () => firstScreen(page), (t) => words.test(t), 30_000).catch(() => firstScreen(page));
        say(`a remote ${file === 'rows.csv' ? 'CSV' : 'encrypted file'} refused in its words`, words.test(said), said.slice(0, 300));
        say('…nothing left registered', (await heldRemote(page)) === 0);
      }
      const others = asked.filter((a) => !a.path.startsWith('/ok/rows.csv') && !a.path.startsWith('/ok/sealed.parquet'));
      say('nothing asked of any host for the text, http://, or a password', others.length === 0, others);
    },
  },

  failures: {
    async run({ page, say }) {
      await turnOn(page);
      await locked(page);
      await hydrated(page);
      const ends: [string, RegExp][] = [
        // The host is this computer: what each browser does about one is said.
        // Any other host's words are the native test's (`remote/tests.rs`).
        ['no-cors', new RegExp(`Tycho couldn't read from ${HOST}[^]*Safari doesn't let this page read an http:// address on this computer`)],
        ['head-403-no-expose', new RegExp(`${HOST} doesn't say how large the file is`)],
        ['head-200-no-expose', new RegExp(`${HOST} doesn't say how large the file is`)],
        ['ignores-range', new RegExp(`${HOST} sends the file only whole`)],
        ['403', new RegExp(`${HOST} won't send that file`)],
        ['404', new RegExp(`${HOST} has no file at that address`)],
        ['416', new RegExp(`${HOST} answered 416`)],
        // Chromium fails the read; Firefox and WebKit hand on bytes that aren't Parquet's.
        ['gzip', new RegExp(`Tycho couldn't read from ${HOST}|gcat\\.parquet isn't a Parquet file`)],
        ['html', /That address is a web page, not a Parquet file/],
      ];
      for (const [kind, words] of ends) {
        await typeFirst(page, address('gcat.parquet', kind));
        await wbUntil(page, `${kind}: the open starts`, (w) => w.state === 'opening', 5_000).catch(() => null);
        await wbUntil(page, `${kind}: the open ends`, (w) => w.state !== 'opening', 30_000).catch(() => null);
        await page.waitForTimeout(600); // wait: to convert (the first screen's words)
        const w = await workbench(page);
        const said = await firstScreen(page);
        say(`${kind}: said on the first screen`, w?.state !== 'open' && words.test(said), said.slice(0, 300));
        say(`${kind}: nothing left registered`, (await heldRemote(page)) === 0, await heldRemote(page));
      }
      // No preflight is sent for a simple range, so a host that refuses one
      // reads; nor is `Content-Range` needed where the `HEAD` sizes the file.
      for (const kind of ['head-403', 'head-200', 'redirect', 'preflight-refuses-range', 'preflight-405', 'no-expose']) {
        await typeFirst(page, address('gcat.parquet', kind));
        const w = await opened(page, 'gcat.parquet', 30_000).catch(() => null);
        say(`${kind}: opens`, w?.rows === 71_431, w);
        await go(page, BENCH);
        await locked(page);
        await hydrated(page);
      }
    },
  },

  stall: {
    async run({ page, say }) {
      await turnOn(page);
      await locked(page);
      await hydrated(page);
      await typeFirst(page, address('gcat.parquet', 'stall'));
      const waiting = await until('the wait said', () => page.locator('body').innerText(), (t) => t.includes(`Waiting for ${HOST}…`), 10_000).then(() => true).catch(() => false);
      say(`"Waiting for ${HOST}…"`, waiting);
      await page.locator('[data-action=cancel-open]').first().click();
      await wbUntil(page, 'canceled', (w) => w.state !== 'opening', 10_000);
      say('Cancel gives it up, nothing registered', (await heldRemote(page)) === 0);
      const at = Date.now();
      await typeFirst(page, address('gcat.parquet', 'stall'));
      await wbUntil(page, 'its wait', (w) => w.state === 'opening', 10_000);
      await wbUntil(page, 'its end', (w) => w.state !== 'opening', 40_000);
      const took = (Date.now() - at) / 1000;
      const said = await firstScreen(page);
      say(`its end at 20 s (${took.toFixed(1)} s) in its words`, took > 19 && took < 24 && said.includes(`${HOST} didn't answer in 20 s`) && said.includes('Your browser may be asking whether this page can reach this computer'), said.slice(0, 300));
      say('…nothing registered', (await heldRemote(page)) === 0);
      await typeFirst(page, address('gcat.parquet', 'stall'));
      await page.waitForTimeout(1500); // wait: to convert (the stalled open under way)
      // A file still opening is one the open would replace: asked first.
      await typeFirst(page, address('gcat.parquet'));
      await page.waitForSelector('[data-ask=replace]', { timeout: 10_000 });
      const over = (await text(page, '[data-ask=replace]')) ?? '';
      say('another address over a file still opening: asked first', over.includes('Open this file in place of gcat.parquet?') && over.includes('gcat.parquet stops opening when this one opens.'), over);
      await until('the ask focused on its yes', () => page.evaluate(() => document.activeElement?.hasAttribute('data-ask-allow') ?? false), (focused) => focused, 5000);
      await page.keyboard.press('Enter');
      await opened(page, 'gcat.parquet', 30_000);
      say('…Enter: it replaces the stalled one, one remote file held', (await heldRemote(page)) === 1, await heldRemote(page));
    },
  },

  stalled: {
    async run({ page, say }) {
      fileOr('footer.parquet');
      await turnOn(page);
      await locked(page);
      await hydrated(page);
      const at = Date.now();
      await typeFirst(page, address('gcat.parquet', 'stall-footer'));
      await wbUntil(page, 'its wait', (w) => w.state === 'opening', 10_000);
      await wbUntil(page, 'its end', (w) => w.state !== 'opening', 60_000);
      const took = (Date.now() - at) / 1000;
      const said = await firstScreen(page);
      say(`a host that stalls on the footer's read: the open's end at its deadline (${took.toFixed(1)} s) in its words`, took > 19 && took < 30 && said.includes(`${HOST} stopped answering while Tycho read the file's footer`), said.slice(0, 240));
      const restart = page.locator('[data-refused] [data-action=restart-engine]');
      say('…with Restart DuckDB', (await restart.count()) === 1);
      // Another address typed instead: DuckDB's worker is still held, so
      // it's refused at once in the held read's words, never blamed on its
      // own host after a wait.
      const asking = Date.now();
      await typeFirst(page, address('gcat.parquet'));
      const held = await wbUntil(page, 'refused while held', (w) => w.state === 'failed' && w.name === 'gcat.parquet', 10_000).then(() => firstScreen(page));
      say(`…another address meanwhile is refused at once (${((Date.now() - asking) / 1000).toFixed(1)} s) in the held read's words, with Restart`, held.includes(`${HOST} stopped answering while Tycho read the file's footer`) && (await restart.count()) === 1 && Date.now() - asking < 10_000, held.slice(0, 240));
      await restart.click();
      await wbUntil(page, 'the refusal gone with the press', (w) => w.state === 'idle', 10_000);
      await wbUntil(page, 'DuckDB started again', (w) => w.engine === 'ready', 60_000);
      say('…its press starts DuckDB again, nothing of the file held', (await heldRemote(page)) === 0, await heldRemote(page));
      await typeFirst(page, address('gcat.parquet'));
      await opened(page, 'gcat.parquet', 30_000);
      say('…then another address opens', (await heldRemote(page)) === 1, await heldRemote(page));
      // The clock stops while the footer's ask waits on the visitor.
      await go(page, BENCH);
      await locked(page);
      await hydrated(page);
      await typeFirst(page, address('footer.parquet'));
      await page.waitForSelector('[data-footer-ask]', { timeout: 30_000 });
      await page.waitForTimeout(25_000); // wait: fixed, the ask held past the open's 20 s deadline
      await pressWhenPressable(page, '[data-footer-allow]');
      const w = await wbUntil(page, 'the footer read', (w) => w.state !== 'opening', 5 * TIMEOUT);
      say("a footer's ask answered after 25 s: the clock stopped meanwhile, the file opens", w.state === 'open' && w.name === 'footer.parquet', { state: w.state, said: (await firstScreen(page)).slice(0, 200) });
    },
  },

  later: {
    async run({ page, say }) {
      fileOr('x3.parquet');
      await turnOn(page);
      const goTo = async () => {
        mode = 'up';
        await go(page, BENCH);
        await openRemote(page, 'x3.parquet');
      };
      const toFailing = async (next: Mode) => {
        mode = next;
        await command(page, 'jump 900000');
      };
      // Down and back.
      await goTo();
      await toFailing('down');
      let w = await wbUntil(page, 'stopped answering', (w) => /stopped answering/.test(w.notice ?? ''));
      say('the host stopped: said, with "Try now"', new RegExp(`^${HOST.replace('.', '\\.')} stopped answering\\. The rows already read stay; Tycho tries again in \\d+ s\\.$`).test(w.notice!) && (await text(page, '[data-notice-button]')) === 'Try now', w.notice);
      const before = asked.length;
      await page.locator('[data-try-now]').click();
      await page.waitForTimeout(1500); // wait: to convert (a request heard at the host)
      say('"Try now" asks at once', asked.length > before);
      mode = 'up';
      w = await wbUntil(page, 'cleared by itself', (w) => w.notice === null, 90_000);
      await page.waitForFunction(() => (globalThis as unknown as CheckGlobal).__tychoTable?.pending === 0, null, { timeout: TIMEOUT });
      say('the host back: cleared by itself, the rows read', w.state === 'open');
      // An expired link and a gone file.
      for (const status of ['403', '404'] as const) {
        await goTo();
        await toFailing(status);
        w = await wbUntil(page, `${status} said`, (w) => new RegExp(`now answers ${status}`).test(w.notice ?? ''));
        say(`a ${status} said in its words, no "Try now"`, (await text(page, '[data-notice-button]')) === null, w.notice);
        say(`…never tried again by itself (12 s)`, (await quiet(12_000)) === 0);
      }
      // The file replaced on its host.
      for (const next of ['newdate', 'other'] as const) {
        await goTo();
        await toFailing('down');
        await wbUntil(page, 'stopped answering', (w) => /stopped answering/.test(w.notice ?? ''));
        mode = next;
        const before = asked.length;
        await page.locator('[data-try-now]').click();
        // Now and then in WebKit, under load, the worker is held by a read
        // whose cut WebKit never reported, for 30 s (`unanswered`): the
        // host then hears the probe's three requests and no more till then.
        await wbUntil(page, 'closed', (w) => w.recovery === 'closed').catch((error: Error) => {
          throw new Error(`${error.message}; the host heard since the press: ${JSON.stringify(asked.slice(before))}`);
        });
        const said = await firstScreen(page);
        say(`replaced (${next === 'newdate' ? 'a new date' : 'another size'}): closed in its words`, said.includes('x3.parquet has changed since it was opened, so Tycho closed it'), said.slice(0, 200));
        const offer = page.locator('[data-action=open-now]');
        say('…"Open it as it is now" offered', (await offer.count()) === 1);
        if (next === 'newdate') {
          await offer.click();
          await opened(page, 'x3.parquet');
          say('…which opens it again', true);
        }
      }
      // No date.
      mode = 'nodate';
      await go(page, BENCH);
      await openRemote(page, 'x3.parquet');
      await toFailing('down');
      await wbUntil(page, 'stopped answering', (w) => /stopped answering/.test(w.notice ?? ''));
      mode = 'nodate';
      await page.locator('[data-try-now]').click();
      w = await wbUntil(page, 'no date said', (w) => /gives no date/.test(w.notice ?? ''));
      say('no date: read again, and said', w.state === 'open' && w.notice === `${HOST} gives no date for x3.parquet, so Tycho couldn't check that it hasn't changed, and read it again as it is.`, w.notice);
    },
  },

  unanswered: {
    async run({ page, say }) {
      fileOr('x3.parquet');
      await turnOn(page);
      const start = async () => {
        mode = 'up';
        await go(page, BENCH);
        await openRemote(page, 'x3.parquet');
      };
      const closed = (what: string, timeout: number) => wbUntil(page, what, (w) => w.recovery === 'closed', timeout);
      for (let round = 1; round <= ROUNDS; round++) {
        await start();
        mode = 'down';
        await command(page, 'jump 900000');
        await wbUntil(page, 'stopped answering', (w) => /stopped answering/.test(w.notice ?? ''));
        mode = 'newdate';
        const pressed = Date.now();
        await page.locator('[data-try-now]').click();
        const took = await closed('closed', 90_000).then(() => Date.now() - pressed, () => null);
        if (took !== null && took > 15_000) console.log(`     round ${round}: held, let go ${(took / 1000).toFixed(1)} s after the press`);
        say(`round ${round} of ${ROUNDS}: cut, back, "Try now", closed`, took !== null, await notice(page));
        if (took !== null) continue;
        await page.getByRole('tab', { name: 'Engine' }).click();
        await page.click('[data-restart-button]');
        await page.click('[data-restart-ask] [data-action=restart-engine]');
        const freed = await wbUntil(page, 'back after Restart', (w) => w.recovery === 'closed' || (w.recovery === 'running' && w.engine === 'ready'), 60_000).then((w) => w.recovery, () => null);
        console.log(`     round ${round}: Restart DuckDB ${freed ? `freed the page (${freed})` : "didn't free the page"}`);
      }
      // The notice while a try is out names no wait.
      await start();
      mode = 'down';
      await command(page, 'jump 900000');
      await wbUntil(page, 'stopped answering', (w) => /stopped answering/.test(w.notice ?? ''));
      mode = 'holding';
      await page.locator('[data-try-now]').click();
      const trying = await until('the notice of a try out', () => notice(page), (said) => /is trying again now/.test(said ?? ''), 10_000).catch(() => notice(page));
      say('a try out: "is trying again now", "Try now" off', trying === `${HOST} stopped answering. The rows already read stay; Tycho is trying again now.` && (await page.locator('[data-try-now]').isDisabled()), trying);
      mode = 'up';
      const over = await until('the notice gone', () => notice(page), (said) => said === null, 30_000).then(() => true, () => false);
      say('…answered: the notice gone', over, await notice(page));
    },
  },

  silent: {
    async run({ page, say, browser }) {
      if (browser !== 'webkit') return;
      fileOr('x3.parquet');
      await turnOn(page);
      const start = async () => {
        mode = 'up';
        await go(page, BENCH);
        await openRemote(page, 'x3.parquet');
      };
      const closed = (what: string, timeout: number) => wbUntil(page, what, (w) => w.recovery === 'closed', timeout);
      const names = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkRegistered!.filter((name) => name.endsWith('.parquet')).length);
      const table = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable ?? null);
      await start();
      mode = 'silent';
      const from = asked.length;
      await command(page, 'jump 900000');
      await until('the read asked', async () => asked.slice(from), (all) => all.some((a) => a.method === 'GET'));
      const at = Date.now();
      mode = 'newdate';
      const ended = await closed('the silent read ended', 50_000).then(() => Date.now() - at, () => null);
      say('a read never answered: ends by itself after 30 s, the file asked for again', ended !== null && ended > 25_000, { ended, notice: await notice(page) });
      await start();
      mode = 'drip';
      const before = asked.length;
      await command(page, 'jump 900000');
      await until('the read asked', async () => asked.slice(before), (all) => all.some((a) => a.method === 'GET'));
      mode = 'up';
      await page.waitForTimeout(42_000); // wait: fixed, longer than the drip and the read's limit
      const slow = await until('the rows in', table, (t) => t?.pending === 0, 20_000).catch(() => null);
      say('a read that comes slowly, for 40 s: read whole, the file never asked for again', slow?.failed === 0 && (await names()) === 1, { slow, names: await names(), notice: await notice(page) });
    },
  },

  slowstart: {
    async run({ page, say, browser }) {
      if (browser !== 'webkit') return;
      fileOr('x3.parquet');
      await turnOn(page);
      const start = async () => {
        mode = 'up';
        await go(page, BENCH);
        await openRemote(page, 'x3.parquet');
      };
      // The size's HEAD, silent in the worker: no GET after it.
      await start();
      mode = 'down';
      await command(page, 'jump 900000');
      await wbUntil(page, 'stopped answering', (w) => /stopped answering/.test(w.notice ?? ''));
      turns = 0;
      mode = 'sizeless';
      await page.locator('[data-try-now]').click();
      await until("the worker's HEAD", async () => turns, (heads) => heads >= 2, 20_000);
      const at = Date.now();
      const from = asked.length;
      mode = 'newdate';
      const ended = await wbUntil(page, 'closed', (w) => w.recovery === 'closed', 50_000).then(() => Date.now() - at, () => null);
      const second = asked.slice(from).filter((a) => a.range === 'bytes=0-0').length;
      const refusals = await page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkRefusals!.slice(-2));
      say('a size never answered: given up after 30 s, no GET after it, the file asked for again', ended !== null && ended > 25_000 && second === 0, { ended, second, refusals, notice: await notice(page) });
      // A host slow to begin: given up on once, then waited for.
      await start();
      turns = 0;
      mode = 'late';
      await command(page, 'jump 900000');
      const read = await until(
        'the rows in',
        () => page.evaluate(() => ({ table: (globalThis as unknown as CheckGlobal).__tychoTable ?? null, names: (globalThis as unknown as CheckGlobal).__checkRegistered!.filter((name) => name.endsWith('.parquet')).length })),
        ({ table, names }) => names >= 2 && table?.pending === 0 && table.failed === 0,
        120_000,
      ).catch((error: Error) => error.message);
      say('a host that takes 40 s to begin: given up on once, then read', typeof read !== 'string' && read.names <= 3, read);
    },
  },

  unsized: {
    async run({ page, say, browser }) {
      if (browser !== 'webkit') return;
      await turnOn(page);
      await go(page, BENCH);
      await openRemote(page, 'gcat.parquet');
      const names = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkRegistered!.filter((name) => name.endsWith('.parquet')).length);
      const refusals = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkRefusals!);
      const table = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable ?? null);
      await until('the rows in', table, (t) => !!t && t.rows > 0 && t.pending === 0);
      await until('the page idle', () => idle(page), (v) => v);
      // A step's read cut, then "Try now": registered again, its pages held.
      mode = 'down';
      await command(page, 'filter inclination_deg > 90');
      await wbUntil(page, 'stopped answering', (w) => /stopped answering/.test(w.notice ?? ''));
      // The probe's HEAD answered, and no size from there on.
      turns = 0;
      mode = 'sizeless';
      await page.locator('[data-try-now]').click();
      const first = await until('registered again', names, (n) => n >= 2, 30_000);
      // DuckDB sizes the new name at once; the filter waits behind it.
      await until("the worker's HEAD", async () => turns, (heads) => heads >= 2, 20_000);
      const said = (await refusals()).length;
      await command(page, 'filter inclination_deg > 90');
      const at = Date.now();
      const words = await until('the step refused', refusals, (all) => all.length > said, 50_000).then((all) => all.slice(said), () => []);
      const ended = Date.now() - at;
      const shown = await table();
      const heard = await until('the host asked again', async () => asked.filter((a) => a.at > at), (all) => all.length > 0, 10_000).catch(() => []);
      say("a filter's size never answered, no page having failed: the host asked again by itself", words.length > 0 && ended > 25_000 && shown?.failed === 0 && heard.length > 0, { ended, words, failed: shown?.failed, heard, notice: await notice(page) });
      // That try's size goes unanswered too.
      const stopped = await until('the notice', () => notice(page), (words) => /stopped answering/.test(words ?? ''), 40_000).then(() => true, () => false);
      say('…and once that goes unanswered, the host said to have stopped, with "Try now"', stopped && (await page.locator('[data-try-now]').count()) === 1, await notice(page));
      mode = 'up';
      await page.locator('[data-try-now]').click();
      await until('registered once more', names, (n) => n > first, 20_000);
      await command(page, 'filter inclination_deg > 90');
      const built = await until('the filter built', table, (t) => !!t && t.rows > 0 && t.rows < 60_000 && t.pending === 0 && t.failed === 0, 30_000).then(() => true, () => false);
      say('…asked again with the host back: built', built, { table: await table(), notice: await notice(page) });
    },
  },

  signed: {
    async run({ page, say, browser }) {
      fileOr('footer.parquet');
      await turnOn(page);
      const refusals = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkRefusals!);
      // The link expires while the footer's ask waits on the visitor.
      await locked(page);
      await hydrated(page);
      await typeFirst(page, `${address('footer.parquet')}?token=secret`);
      await page.waitForSelector('[data-footer-ask]', { timeout: 30_000 });
      mode = '403';
      await pressWhenPressable(page, '[data-footer-allow]');
      await wbUntil(page, 'its end', (w) => w.state === 'failed', 60_000);
      const said = await firstScreen(page);
      say("a link that expires before its footer's read: what the host answered", said.includes(`${HOST} won't send that file`) && said.includes('It answered 403') && !said.includes('stopped answering'), said.slice(0, 260));
      // A step's read and a page's refused: DuckDB's words, no query.
      mode = 'up';
      await go(page, BENCH);
      await locked(page);
      await hydrated(page);
      await typeFirst(page, `${address('gcat.parquet')}?token=secret`);
      await opened(page, 'gcat.parquet');
      await page.waitForTimeout(800); // wait: to convert (the table's pending at 0, idle)
      mode = browser === 'webkit' ? 'silent' : 'down';
      await command(page, 'filter inclination_deg > 90');
      const cut = await until('the step refused', refusals, (all) => all.some((words) => /Range request/.test(words)), 60_000).catch(() => refusals());
      say("a step's refused read: DuckDB's words, the link's query not in them", cut.some((words) => words.includes(`Range request for ${address('gcat.parquet')} failed`)) && !cut.some((words) => words.includes('secret')), cut);
      // Nothing but the step was refused, and the file is asked for again:
      // under its old name DuckDB would read those bytes wrong for good.
      if (browser !== 'webkit') say('…the host said to have stopped, with "Try now"', await until('the notice', () => notice(page), (words) => /stopped answering/.test(words ?? ''), 10_000).then(() => true, () => false), await notice(page));
      mode = 'up';
      const names = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkRegistered!.filter((name) => name.endsWith('.parquet')));
      const again = await until('registered again', names, (all) => all.length >= 2, 20_000).then(() => true, () => false);
      say('…the file asked for again, no page having failed', again, await names());
      const before = { heard: asked.length, refused: cut.length };
      await command(page, 'filter inclination_deg > 90');
      const built = await until('the filter built', () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable ?? null), (t) => !!t && t.rows > 0 && t.rows < 60_000 && t.pending === 0 && t.failed === 0, 30_000).then(() => true, () => false);
      say('…asked again with the host back: it reads, and is built', built && asked.length > before.heard, { built, heard: asked.length - before.heard, refusals: (await refusals()).slice(before.refused), names: await names(), notice: await notice(page), table: await page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable ?? null) });
    },
  },

  letgo: {
    async run({ page, say, browser }) {
      if (browser !== 'webkit') return;
      fileOr('footer.parquet');
      await turnOn(page);
      await locked(page);
      await hydrated(page);
      const restart = page.locator('[data-refused] [data-action=restart-engine]');
      const SAID = `${HOST} stopped answering while Tycho read the file's footer`;
      const WAY = 'It may be slow or down. Try again, or download it, then drop it here.';
      // Past the open's deadline (20 s), then the read given up (30 s).
      await typeFirst(page, address('gcat.parquet', 'stall-footer'));
      await until('Restart offered', () => restart.count(), (n) => n === 1, 40_000);
      const freed = await until('Restart gone', () => restart.count(), (n) => n === 0, 25_000).then(() => true, () => false);
      const said = await firstScreen(page);
      say("a stalled footer's read given up: the alert offers no Restart after", freed && said.includes(SAID) && said.includes(WAY), { heard: asked.map((a) => `${((a.at - asked[0]!.at) / 1000).toFixed(1)} s ${a.method} ${a.range}`), said: said.slice(0, 160) });
      await typeFirst(page, address('gcat.parquet'));
      say('…and another address opens, DuckDB never restarted', (await opened(page, 'gcat.parquet', 30_000)).state === 'open');
      // A large footer, whose deadline is minutes: the read ends first.
      await go(page, BENCH);
      await locked(page);
      await hydrated(page);
      await typeFirst(page, address('footer.parquet', 'stall-footer'));
      await page.waitForSelector('[data-footer-ask]', { timeout: 30_000 });
      await pressWhenPressable(page, '[data-footer-allow]');
      const w = await wbUntil(page, 'its end', (w) => w.state === 'failed', 60_000);
      const large = await firstScreen(page);
      say("a large footer never answered: the host's words, not DuckDB's, and no Restart", large.includes(SAID) && large.includes(WAY) && !large.includes('Range request') && !(w.message ?? '').includes(HOST) && (await restart.count()) === 0, { large: large.slice(0, 260), message: w.message });
    },
  },

  damaged: {
    async run({ page, say, browser }) {
      fileOr('gcat.parquet');
      // The first column's first page header, past the file's own mark: its
      // footer reads, and no row of the first row group does.
      const bytes = readFileSync(FILES['gcat.parquet']!);
      bytes.fill(0xff, 4, 24);
      BODIES['damaged.parquet'] = bytes;
      const dir = mkdtempSync(join(tmpdir(), 'tycho-damaged-'));
      const file = join(dir, 'damaged.parquet');
      writeFileSync(file, bytes);
      await turnOn(page);
      for (const from of ['dropped', 'a URL'] as const) {
        mode = 'up';
        await go(page, BENCH);
        if (from === 'dropped') {
          await locked(page);
          await dropFile(page, file);
          await opened(page, 'damaged.parquet');
        } else await openRemote(page, 'damaged.parquet');
        const read = () =>
          page.evaluate(() => {
            const g = globalThis as unknown as CheckGlobal;
            return { names: g.__checkRegistered!.filter((name) => name.endsWith('.parquet')), refusals: g.__checkRefusals!, table: g.__tychoTable };
          });
        // The name it opened under, then one at once and one 5 s later.
        await page.waitForFunction(() => (globalThis as unknown as CheckGlobal).__checkRegistered!.filter((name) => name.endsWith('.parquet')).length >= 3, null, { timeout: 30_000 }).catch(() => {});
        const twice = (await read()).names;
        // wait: fixed, no third may come in this span: its window is 10 s
        await page.waitForTimeout(14_000);
        const { names, refusals, table } = await read();
        say(`${from}: registered again twice and no more`, twice.length === 3 && names.length === 3, names);
        // A read the table let go of (the file registered again under it)
        // isn't a refusal.
        const refused = refusals.filter((words) => !words.startsWith('AbortError: '));
        const said = refused.filter((words) => /don't know what type:|TProtocolException|invalid TType/.test(words));
        say('…each read refused in one of the three words the app reads', said.length >= 3 && said.length === refused.length, [...new Set(refused)]);
        const w = (await workbench(page))!;
        say('…the file open, its rows failed and none waiting', w.state === 'open' && w.engine === 'ready' && table!.failed > 0 && table!.pending === 0, { w, table });
        await page.screenshot({ path: join(dir, `${browser}-${from === 'dropped' ? 'dropped' : 'url'}.png`) });
        if (from === 'dropped') continue;
        // A read refused to a query no table of rows sent, a filter's build:
        // the next page's failure is then taken for the refusal's, and the
        // file is registered again.
        mode = 'down';
        await command(page, 'filter inclination_deg > 90');
        const built = await until('the build refused', async () => (await read()).refusals, (all) => all.some((words) => /Range request/.test(words)), 30_000).then(() => true, () => false);
        await idle(page);
        mode = 'up';
        await page.locator('#table-slot canvas').first().hover();
        await page.mouse.wheel(0, 60_000);
        const again = await until('registered again', async () => (await read()).names, (all) => all.length > names.length, 30_000).catch(() => names);
        say("a filter's build refused, then a page failed: registered again", built && again.length > names.length, { built, again, notice: await notice(page), refusals: (await read()).refusals.slice(refusals.length), status: (await workbench(page))?.status });
      }
      console.log(`           the rows' words are drawn on the canvas: ${dir}`);
    },
  },

  stops: {
    async run({ page, say }) {
      fileOr('x3.parquet');
      await turnOn(page);
      for (const next of ['up', 'newdate', 'nodate'] as const) {
        mode = next === 'nodate' ? 'nodate' : 'up';
        await go(page, BENCH);
        await openRemote(page, 'x3.parquet');
        mode = next;
        await stopWorker(page);
        await wbUntil(page, 'the stop heard', (w) => w.recovery !== 'running', 20_000);
        let w = await wbUntil(page, 'the recovery ends', (w) => ['running', 'closed', 'stopped'].includes(w.recovery), 60_000);
        if (w.recovery === 'stopped') await page.click('[data-action=read-again]');
        w = await wbUntil(page, 'settled', (w) => (w.recovery === 'running' && w.state === 'open' && w.engine === 'ready') || w.recovery === 'closed', 90_000);
        if (next === 'newdate') {
          const said = await firstScreen(page);
          say('stopped, changed: closed in its words, offered', w.recovery === 'closed' && said.includes('DuckDB stopped, and x3.parquet has changed since it was opened') && (await page.locator('[data-action=open-now]').count()) === 1, said.slice(0, 200));
        } else {
          await page.waitForTimeout(1000); // wait: to convert (the recovery's notice published)
          w = (await workbench(page))!;
          say(`stopped, ${next === 'up' ? 'unchanged' : 'no date'}: back`, w.state === 'open' && w.recovery === 'running', w);
          say(`…${next === 'nodate' ? 'no date said' : 'nothing said of a date'}`, /gives no date/.test(w.notice ?? '') === (next === 'nodate'), w.notice);
          // Reopened under a URL's name, which the probe of ungranted
          // queries knows (`web/src/main.ts`): a read after the recovery is
          // held to it too.
          const names = await page.evaluate(() => [...((globalThis as unknown as CheckGlobal).__checkHeld ?? new Map()).entries()].filter(([, kind]) => kind === 'remote').map(([name]) => name));
          say('…reopened under a URL\'s name', names.length > 0 && names.every((name) => /^tycho\/url-\d/.test(name)), names);
        }
      }
    },
  },

  small: {
    async run({ page, say }) {
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'gcat.parquet');
      const step = async (what: string, line: string, done: () => Promise<boolean> = () => idle(page)) => {
        await bound.settled(page);
        bound.begin(what, null);
        await command(page, line);
        await page.waitForTimeout(500); // wait: fixed, no ask may draw in this span
        const asking = await page.locator('[data-fetch]').count();
        const ran = await until(what, done, (v) => v, 30_000).then(() => true).catch(() => false);
        say(`${what}: runs with nothing asked`, asking === 0 && ran && !/reads|Find reads/.test((await notice(page)) ?? ''), { notice: await notice(page), shown: await page.evaluate(() => JSON.stringify({ t: (globalThis as unknown as CheckGlobal).__tychoTable, v: (globalThis as unknown as CheckGlobal).__tychoViews })).then((t) => t.slice(0, 600)) });
      };
      const shown = () => page.evaluate(() => {
        const g = globalThis as unknown as CheckGlobal;
        const views = (g.__tychoViews?.views ?? []) as { current: boolean; kind: string; pivot: boolean }[];
        return { table: g.__tychoTable, view: views.find((v) => v.current) ?? null, idle: (g.__tychoViews?.tasks.length ?? 0) === 0 };
      });
      await step('a filter', 'filter object_type = Payload', async () => {
        const s = await shown();
        return s.idle && !!s.table && s.table.rows > 0 && s.table.rows < 71_431;
      });
      await step('a sort', 'sort mass_kg desc', async () => {
        const s = await shown();
        return s.idle && !!(s.table as unknown as { sort: unknown })?.sort;
      });
      await command(page, 'clear all');
      await step('a grouping', 'group orbit_class count', async () => {
        const s = await shown();
        return s.idle && s.view?.kind !== 'rows' && !s.view?.pivot && (s.table?.rows ?? 0) > 0;
      });
      // A grouping reads a view of the file's own rows: the pivot from All rows.
      await bound.settled(page);
      await go(page, BENCH);
      bound.begin('the open', null);
      await openRemote(page, 'gcat.parquet');
      await step('a pivot, its totals', 'group orbit_class across crewed count', async () => {
        const s = await shown();
        return s.idle && !!s.view?.pivot && (s.table?.rows ?? 0) > 0;
      });
      await page.waitForTimeout(1500); // wait: fixed, no ask may draw in this span
      say('…its totals asking nothing', (await page.locator('[data-fetch]').count()) === 0);
      await command(page, 'clear all');
      await bound.settled(page);
      await go(page, BENCH);
      bound.begin('the open', null);
      await openRemote(page, 'gcat.parquet');
      await bound.settled(page);
      bound.begin('find, a profile, a summary, and an export', null);
      await command(page, 'find sputnik');
      await page.waitForTimeout(1500); // wait: to convert (find's bar and its count)
      say('find: runs', !/Find reads/.test((await notice(page)) ?? '') && (await page.locator('#find').count()) > 0, await notice(page));
      await page.keyboard.press('Escape');
      await openProfile(page, 'mass_kg');
      const fetchAsk = await page.locator('[data-profile-fetch]').count();
      await page.waitForSelector('#columns [data-profile="mass_kg"][data-stage=exact]', { timeout: 30_000 }).catch(() => null);
      say("a profile: to exact, nothing asked", fetchAsk === 0 && (await page.locator('#columns [data-profile="mass_kg"][data-stage=exact]').count()) === 1);
      await panel(page, 'columns', false);
      await selectColumn(page, 'satcat_no');
      await page.waitForTimeout(1500); // wait: to convert (the Sum figure, waited on next)
      const sum = await page.waitForSelector('[data-readout] [data-figure=Sum]', { timeout: 15_000 }).then((e) => e.innerText()).catch(() => null);
      say("a whole column's summary: nothing asked", (await page.locator('[data-readout-ask]').count()) === 0 && !!sum, sum);
      // An export, downloaded.
      const download = page.waitForEvent('download', { timeout: TIMEOUT });
      await command(page, 'export csv');
      const file = await download.catch(() => null);
      say('an export: saved, nothing asked', !!file && /\.csv$/.test(file.suggestedFilename()), file?.suggestedFilename());
      const saving = page.waitForEvent('download', { timeout: TIMEOUT });
      await command(page, 'export xlsx');
      const book = await saving.catch(() => null);
      say('…and as XLSX, what writes it fetched meanwhile', !!book && /\.xlsx$/.test(book.suggestedFilename()) && (await page.locator('[data-fetch]').count()) === 0, { file: book?.suggestedFilename(), notice: await notice(page) });
      await bound.settled(page);
    },
  },

  tiny: {
    async run({ page, say }) {
      await turnOn(page);
      const w = await openRemote(page, 'tiny.parquet');
      say('its rows', w.rows === 8, w.rows);
      const status = await whereFrom(page);
      const said = /^Read from (\S+) · (\d+) B · the file is (\d+) B$/.exec(status ?? '');
      say('the status bar: bytes, never "0 MB"', said?.[1] === HOST && Number(said[2]) > 0, status);
      say('…no more read than its size', !!said && Number(said[2]) <= Number(said[3]), { status, served: bytesAsked() });
      await page.getByRole('button', { name: /tiny\.parquet/ }).first().click();
      const soFar = await page.waitForSelector('[data-remote-read]', { timeout: 5000 }).then((e) => e.innerText()).catch(() => null);
      say("the file's menu: the same", /· \d+ B so far · the file is \d+ B$/.test(soFar ?? ''), soFar);
    },
  },

  big: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      await page.waitForFunction(() => (globalThis as unknown as CheckGlobal).__tychoTable?.pending === 0, null, { timeout: TIMEOUT });
      /** The page left for a fresh one, the stretch before it checked. */
      const reopen = async (file: string) => {
        await bound.settled(page);
        await go(page, BENCH);
        bound.begin('the open', null);
        await openRemote(page, file);
      };
      /** A press of the notice's ask: the stretch after it held to its figure. */
      const pressFetch = async (what: string) => {
        bound.begin(`${what}, pressed`, figure(await text(page, '[data-fetch]')));
        await page.locator('[data-fetch]').click();
      };
      const fetchAsk = async (what: string, line: string, words: RegExp) => {
        await page.waitForFunction(() => (globalThis as unknown as CheckGlobal).__tychoTable?.pending === 0, null, { timeout: TIMEOUT });
        // The host quiet first: a page read after the last step may still
        // be landing.
        await bound.settled(page);
        bound.begin(`${what}, asked`, null);
        await command(page, line);
        const said = await until(`${what}'s ask`, () => notice(page), (t) => !!t && words.test(t), 15_000).catch(() => notice(page));
        // A page read of the rows in view may still land; the step's own
        // read would be tens of megabytes.
        const from = bytesAsked();
        const firstAsked = asked.length;
        await page.waitForTimeout(1500); // wait: fixed, nothing may be fetched in this span
        const nothing = bytesAsked() - from < 1e6 ? 0 : bytesAsked() - from;
        if (nothing) {
          console.log(`     ${what}: asked meanwhile ${JSON.stringify(asked.slice(firstAsked).map((a) => [a.at - Date.now(), a.method, a.range, a.bytes]))}`);
          const sent = await page.evaluate(() => ((globalThis as unknown as { __checkQueries?: [number, string][] }).__checkQueries ?? []).slice(-12).map(([t, q]) => [t - Date.now(), q]));
          for (const q of sent) console.log(`       query ${JSON.stringify(q)}`);
        }
        const views = await page.evaluate(() => JSON.stringify((globalThis as unknown as CheckGlobal).__tychoViews));
        const haze = await page.locator('[data-task-haze]').allInnerTexts();
        say(`${what}: asks in the notice, nothing fetched`, !!said && words.test(said) && (await page.locator('[data-fetch]').count()) === 1 && nothing === 0, { said, nothing, views, haze });
      };
      const openTasks = async () => {
        await page.waitForSelector('header [data-tasks]', { timeout: 15_000 });
        await page.locator('header [data-tasks]').click();
        await page.waitForSelector('#tasks', { timeout: 5000 });
      };
      const dismiss = async () => {
        await page.locator('[data-notice] button[aria-label=Dismiss]').click();
        await page.waitForTimeout(500); // wait: to convert (the notice gone)
      };
      // A small column whole is past the line on x27's 1,378 row groups:
      // at least 32 KiB a chunk read alone (`crate/src/fetch.rs`), about
      // 49 MB, as measured. Under the line is `small`'s.
      await fetchAsk('a filter on a small column', 'filter class = MBA', /^This filter reads class whole: about 4\d MB/);
      await dismiss();
      await page.waitForTimeout(800); // wait: to convert (the host quiet, idle)
      // Past it: the ask, the press, the task's line, its end.
      await fetchAsk('a filter past the line', 'filter e > 0.5', new RegExp(`^This filter reads e whole: about \\d+ MB from ${HOST.replace('.', '\\.')}\\.$`));
      say('…its button', /^Read about \d+ MB$/.test((await text(page, '[data-fetch]')) ?? ''), await text(page, '[data-fetch]'));
      const bytes = bytesAsked();
      await pressFetch('a filter past the line');
      await openTasks();
      const line = await until("the task's line", () => text(page, '#tasks [data-task]'), (t) => !!t && new RegExp(`[\\d.]+ of about \\d+ MB from ${HOST.replace('.', '\\.')}`).test(t), 30_000).catch(() => text(page, '#tasks [data-task]'));
      say("…its task's line counts the bytes", !!line && /[\d.]+ of about \d+ MB from/.test(line), line);
      await page.keyboard.press('Escape');
      await until('the filter built', () => idle(page), (v) => v, 5 * TIMEOUT);
      say('…then built, the column fetched', bytesAsked() - bytes > 20e6, { fetched: bytesAsked() - bytes });
      bound.begin('a filter past the line: its first screen', null);
      await command(page, 'clear filters');
      await page.waitForTimeout(800); // wait: to convert (the filters cleared, idle)
      // Stop mid-read.
      await fetchAsk('a filter on full_name', 'filter full_name contains ceres', /^This filter reads full_name whole/);
      const base = bytesAsked();
      await pressFetch('a filter on full_name, stopped mid-read');
      await openTasks();
      await page.waitForSelector('#tasks [data-task-stop]', { timeout: 15_000 });
      await until('a fetch under way', async () => bytesAsked() - base, (n) => n > 2e6, 15_000).catch(() => null);
      await page.locator('#tasks [data-task-stop]').first().click();
      await until('stopped', () => idle(page), (v) => v, 30_000);
      await page.waitForTimeout(1500); // wait: to convert (no query reading)
      const after = bytesAsked();
      await page.waitForTimeout(3000); // wait: fixed, nothing may be fetched in this span
      say('Stop mid-read: nothing fetched after it', bytesAsked() - after < 1e6, { after: bytesAsked() - after });
      // A grouping, a pivot, and an export asked; × drops each.
      await fetchAsk('a grouping past the line', 'group class avg(e)', /^This grouping reads class and e whole: about \d+ MB/);
      await dismiss();
      await page.waitForTimeout(800); // wait: to convert (the host quiet, idle)
      await fetchAsk('a pivot past the line', 'group class across neo avg(e)', /^This pivot reads class, neo, and e whole: about \d+ MB/);
      await dismiss();
      await page.waitForTimeout(800); // wait: to convert (the host quiet, idle)
      // Its values read and its build each count: two small columns twice.
      await fetchAsk('a pivot of small columns', 'group class across neo count', /^This pivot reads class and neo whole: about \d+ MB/);
      await dismiss();
      await page.waitForTimeout(800); // wait: to convert (the host quiet, idle)
      await reopen('x27.parquet');
      await fetchAsk('an export', 'export parquet', /^This export reads 18 columns whole: about \d+ MB/);
      await dismiss();
      // A median's grouping asks once; its totals ask nothing after.
      await fetchAsk('a grouping with a median', 'group class median(e)', /^This grouping reads class and e whole: about \d+ MB/);
      await pressFetch('a grouping with a median');
      await until('the grouping built', () => idle(page), (v) => v, 5 * TIMEOUT);
      await page.waitForTimeout(2000); // wait: fixed, no ask may draw in this span
      say('…its totals ask nothing after the press', (await page.locator('[data-fetch]').count()) === 0, await notice(page));
      await reopen('x27.parquet');
      await page.keyboard.press(`${MOD}+K`);
      await page.waitForSelector('#command-bar [role=combobox]', { timeout: 5000 });
      await page.keyboard.type('sort e asc');
      await page.keyboard.press('Enter');
      const sortWords = /Sorting reads the whole file into memory, and Tycho sorts Parquet files up to 268 MB: this one is 1 GB\./;
      const sorted = await until('the sort refused', async () => `${await page.locator('#command-bar').innerText().catch(() => '')} ${(await notice(page)) ?? ''}`, (t) => sortWords.test(t), 10_000).then((t) => t, async () => null);
      const seen = sorted ?? `${await page.locator('#command-bar').innerText().catch(() => '(closed)')} | ${(await notice(page)) ?? ''}`;
      say('the sort refused in its words', !!sorted, seen.slice(0, 400));
      await page.keyboard.press('Escape');
      await page.waitForTimeout(400); // wait: to convert (the command bar closed)
      // Find from the bar is refused in the bar's own line, and from the
      // toolbar in the notice.
      await page.keyboard.press(`${MOD}+K`);
      await page.waitForSelector('#command-bar [role=combobox]', { timeout: 5000 });
      await page.keyboard.type('find ceres');
      await page.keyboard.press('Enter');
      const inBar = await until('find refused in the bar', () => page.locator('#command-bar').innerText(), (t) => t.includes('Find reads every column of every row'), 10_000).catch(() => page.locator('#command-bar').innerText());
      say("find from the bar: refused in its line", /Find reads every column of every row, (about )?[\d.]+ [MG]B from/.test(inBar) && inBar.includes(`from ${HOST}, and can't be stopped once it starts`), inBar.slice(0, 300));
      await page.keyboard.press('Escape');
      await page.waitForTimeout(400); // wait: to convert (the command bar closed)
      await page.locator('#toolbar [data-tool=find]').click();
      await page.locator('#find input').fill('ceres');
      await page.locator('#find input').press('Enter');
      const inNotice = await until('find refused in the notice', () => notice(page), (t) => !!t?.startsWith('Find reads every column of every row'), 10_000).catch(() => notice(page));
      say("find from the toolbar: refused in the notice", !!inNotice?.startsWith('Find reads every column of every row'), inNotice);
      await page.keyboard.press('Escape');
      // The profile: e asks in its panel, and so does class: a small
      // column whole is past the line on x27's 1,378 row groups.
      await openProfile(page, 'e');
      const profileAsk = await page.waitForSelector('[data-profile-fetch]', { timeout: 15_000 }).then((e) => e.innerText()).catch(() => null);
      say("the profile's ask in its panel", !!profileAsk && /reads|MB/.test(profileAsk), profileAsk);
      await openProfile(page, 'class');
      const smallAsk = await until("class's profile asked", () => page.locator('[data-profile-fetch]').allInnerTexts(), (t) => t.some((x) => /class/.test(x) && /MB/.test(x)), 15_000).catch(() => page.locator('[data-profile-fetch]').allInnerTexts());
      say("…a small column's profile asks too", smallAsk.some((x) => /class/.test(x) && /MB/.test(x)) && (await page.locator('#columns [data-profile="class"][data-stage=exact]').count()) === 0, smallAsk);
      await panel(page, 'columns', false);
      // The readout's ask, and its press: e brought into view first.
      await command(page, 'hide full_name, pdes, name, neo, pha, H, diameter, albedo');
      await page.waitForTimeout(800); // wait: to convert (the columns hidden in the layout)
      await selectColumn(page, 'e');
      const readout = await page.waitForSelector('[data-readout-ask]', { timeout: 15_000 }).then((e) => e.innerText()).catch(() => null);
      say("the readout's ask for a whole column", !!readout, readout);
      const was = bytesAsked();
      say('…nothing fetched before its press', (await quiet(1500)) === 0);
      bound.begin("the readout's ask, pressed", figure(readout));
      await page.locator('[data-readout-fetch]').click();
      const sum = await page.waitForSelector('[data-readout] [data-figure=Sum]', { timeout: 5 * TIMEOUT }).then((e) => e.innerText()).catch(() => null);
      say('…its press reads the column', !!sum && bytesAsked() - was > 20e6 && (await page.locator('[data-readout-ask]').count()) === 0, { sum, fetched: bytesAsked() - was });
      // Find kept while the view's source changes, on x3 (past find's
      // line, under the sort's): typed, refused; a sort asked and not yet
      // pressed, then pressed and building, still refused, nothing
      // searched; its copy in, searched; the sort cleared, refused again.
      await reopen('x3.parquet');
      const findSql = /contains\(lower\(CAST\(/;
      const sentSince = (from: number) => page.evaluate(
        ([from, pattern]) => ((globalThis as unknown as { __checkQueries?: [number, string][] }).__checkQueries ?? []).slice(from as number).map(([, q]) => q).filter((q) => new RegExp(pattern as string).test(q)),
        [from, findSql.source] as const,
      );
      const sentCount = () => page.evaluate(() => ((globalThis as unknown as { __checkQueries?: unknown[] }).__checkQueries ?? []).length);
      const tableTerm = () => page.evaluate(() => ((globalThis as unknown as CheckGlobal).__tychoTable as unknown as { find?: { term?: string | null } } | undefined)?.find?.term ?? null);
      const refusal = (t: string | null | undefined) => !!t?.startsWith('Find reads every column of every row');
      await page.locator('#toolbar [data-tool=find]').click();
      await page.locator('#find input').fill('ceres');
      const typed = await until('find refused as typed', () => notice(page), refusal, 15_000).catch(() => notice(page));
      say('find typed on x3: refused in the notice', refusal(typed), typed);
      const beforeSort = await sentCount();
      // From the bar: find's bar stays open.
      await command(page, 'sort e asc');
      // The sort reads the whole file, past the line: asked first.
      const sortAsk = await page.waitForSelector('[data-fetch]', { timeout: 15_000 }).then(() => true, () => false);
      await page.waitForTimeout(2000); // wait: fixed, nothing may be searched in this span
      const whileAsked = await sentSince(beforeSort);
      say('…a sort asked, not pressed: still refused, nothing searched', sortAsk && whileAsked.length === 0 && (await tableTerm()) === null, { sortAsk, searched: whileAsked.map((q) => q.slice(0, 120)), term: await tableTerm() });
      await pressFetch('a sort of x3');
      // While its copy builds the table reads the file: polled until it's in.
      const highlightedWhileBuilding: string[] = [];
      await until('the sort built', async () => {
        const s = await page.evaluate(() => {
          const g = globalThis as unknown as CheckGlobal;
          const table = g.__tychoTable as unknown as { sort?: unknown; find?: { term?: string | null } } | undefined;
          return { building: (g.__tychoViews?.tasks.length ?? 1) > 0, sorted: !!table?.sort, term: table?.find?.term ?? null };
        });
        if (s.building && !s.sorted && s.term) highlightedWhileBuilding.push(s.term);
        return !s.building && s.sorted;
      }, (v) => v, 5 * TIMEOUT);
      say('…its copy building: still refused', highlightedWhileBuilding.length === 0, { highlightedWhileBuilding: highlightedWhileBuilding.length });
      const counted = await until('find counted under the sort', () => page.locator('#find').innerText(), (t) => /\d+ match|No matches/.test(t), 30_000).catch(() => page.locator('#find').innerText());
      say('…its copy in: searched', /\d+ match|No matches/.test(counted) && !refusal(await notice(page)) && (await tableTerm()) === 'ceres', { counted, notice: await notice(page) });
      const sentFrom = await sentCount();
      // From the bar: while find is open the sort's chip has no ×.
      await command(page, 'clear sort');
      const kept = await page.locator('#find input').inputValue().catch(() => null);
      const refusedNow = await until('find refused at the sort cleared', () => notice(page), refusal, 15_000).catch(() => notice(page));
      await page.locator('#find input').press('Enter');
      await page.waitForTimeout(3000); // wait: fixed, nothing may be searched in this span
      const searched = await sentSince(sentFrom);
      const highlighted = await tableTerm();
      say('…the sort cleared: refused in the notice, nothing searched', refusal(refusedNow) && searched.length === 0 && highlighted === null && kept === 'ceres', { kept, notice: refusedNow, searched: searched.map((q) => q.slice(0, 120)), highlighted });
      await page.keyboard.press('Escape');
      await bound.settled(page);
    },
  },

  sparse: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      await bound.settled(page);
      for (const [line, column] of [
        ['filter e > 0.95', 'e'],
        ['filter full_name contains ceres', 'full_name'],
      ] as const) {
        const said = await allowFilter(page, bound, line, column);
        // Its first screen, and what follows with nothing pressed: before the
        // cancel and the ask, `e > 0.95` fetched 1.34 GB in 22 s after its build.
        await page.waitForTimeout(20_000); // wait: fixed, what follows with nothing pressed over 20 s
        const ask = await rowsAskText(page);
        const table = await page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable ?? null);
        console.log(`     ${line}: asked ${mb(said)}; its first screen ${ask ? `asks in the table: "${ask}"` : `read, ${table?.rows} rows`}`);
        await bound.settled(page);
        await command(page, 'clear filters');
        await bound.settled(page);
      }
    },
  },

  ask: {
    phone: true,
    async run({ page, say, size }) {
      fileOr('x27.parquet');
      await turnOn(page);
      // The table's settle as a check sets it (`table::CHECK_PAGING`),
      // never by the address.
      await page.addInitScript(() => void ((globalThis as { __tychoPaging?: Record<string, number> }).__tychoPaging = { drag_settle_ms: 1000 }));
      await go(page, BENCH);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      await bound.settled(page);
      const pending = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable?.pending ?? -1);
      const table = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable!);
      const allow = (which: 'screen' | 'view') => page.locator(`[data-rows-allow=${which}]`);
      const wheel = async (dy: number, times: number, gap = 150) => {
        const canvas = (await page.locator('#table-slot canvas').boundingBox())!;
        await page.mouse.move(canvas.x + canvas.width / 2, canvas.y + canvas.height / 2);
        for (let i = 0; i < times; i++) {
          await page.mouse.wheel(0, dy);
          await page.waitForTimeout(gap); // wait: fixed, the wheel's pace between steps
        }
      };
      await allowFilter(page, bound, 'filter e > 0.95', 'e');
      const first = await until('the ask in the table', () => rowsAskText(page), (t) => !!t, 60_000).catch(() => null);
      await page.waitForTimeout(3000); // wait: to convert (the live region's words)
      const said = await page.locator('[data-rows-ask-said]').innerText();
      say("the ask in the table's place, its words said once", !!first?.startsWith('These rows are far apart in the file') && said === first, { first, said });
      await bound.settled(page);
      // "This screen": its figure, until the held pages are in.
      bound.begin('"This screen", pressed', figure(await allow('screen').innerText()));
      await allow('screen').click();
      say('…the press gives the keys back to the table', await page.evaluate(() => document.activeElement?.matches('body > textarea') ?? false), await page.evaluate(() => document.activeElement?.tagName));
      await until('the screen read', pending, (n) => n === 0, 2 * TIMEOUT);
      say('"This screen": read, the ask gone', (await rowsAskText(page)) === null, await rowsAskText(page));
      await bound.settled(page);
      // Scrolled to the allowance's end: asked again past it.
      const down = async (what: string) => {
        for (let tries = 0; tries < 40 && !(await rowsAskText(page)); tries++) await wheel(400, 2);
        return until(what, () => rowsAskText(page), (t) => !!t, 30_000).catch(() => null);
      };
      const again = await down('asked again past "This screen"');
      await page.waitForTimeout(1500); // wait: to convert (the ask's rows count)
      const rest = Number(/the rest of the ([\d,]+) rows/.exec(again ?? '')?.[1]?.replace(/,/g, '') ?? 'NaN');
      say('past its end: asked again, the rows read kept', !!again?.startsWith('The rows below are past what you allowed') && rest < 3726, { again, rest });
      await bound.settled(page);
      // Back over the rows allowed: nothing asked.
      await wheel(-400, 2 * 22);
      await page.waitForTimeout(1500); // wait: fixed, no ask may draw in this span
      say('back over the rows allowed: nothing asked', (await rowsAskText(page)) === null, await rowsAskText(page));
      await bound.settled(page);
      await down('asked again');
      // "Scroll freely": the view's figure for the rest.
      bound.begin('"Scroll freely", pressed, and the view scrolled to its end', figure(await allow('view').innerText()));
      await allow('view').click();
      await until('its screen read', pending, (n) => n === 0, 2 * TIMEOUT);
      // A wheel reads each page it shows and none ahead: no prefetch under
      // a filter on a remote file (`table::paging_for`).
      const rows = 256;
      const pageOf = (row: number) => Math.floor(row / rows);
      const wheeled = Date.now();
      const from = (await table()).first;
      await wheel(400, 6);
      await until('the wheel landed', async () => (await pending()) === 0 && !reading(), (v) => v, 2 * TIMEOUT);
      await page.waitForTimeout(3000); // wait: fixed, no further page may be read in this span
      const rested = await table();
      const passed = pageOf(rested.end - 1) - pageOf(from) + 1;
      const wheelRead = sent.filter((q) => q.listed && q.at >= wheeled).length;
      say('a wheel: no page read past the ones it showed', rested.first > from && wheelRead <= passed, { from, rest: [rested.first, rested.end], pagesRead: wheelRead, pagesShown: passed });
      // A dragged thumb reads only where it rests (its settle raised in
      // the URL, so a headless frame's 200 ms doesn't rest it mid-drag).
      await command(page, 'jump 1');
      await until('back at the top', async () => (await table()).first === 0 && (await pending()) === 0 && !reading(), (v) => v, 2 * TIMEOUT);
      await page.waitForTimeout(1000); // wait: to convert (already at the top, idle)
      const grab = await page.evaluate(() => {
        const l = (globalThis as unknown as CheckGlobal).__tychoTableLayout!;
        const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
        return { x: canvas.right - 6, y: canvas.top + l.top + 8, reach: (canvas.bottom - canvas.top - l.top - 60) * 0.7 };
      });
      const dragged = Date.now();
      await page.mouse.move(grab.x, grab.y);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.mouse.down();
      for (let step = 1; step <= 20; step++) await page.mouse.move(grab.x, grab.y + (grab.reach * step) / 20);
      await page.mouse.up();
      const released = Date.now();
      await until('the drag landed', async () => (await pending()) === 0 && !reading(), (v) => v, 2 * TIMEOUT);
      await page.waitForTimeout(1500); // wait: fixed, no further page may be read in this span
      const landed = await table();
      const under = Math.floor((landed.end - 1) / rows) - Math.floor(landed.first / rows) + 1;
      const reads = sent.filter((q) => q.listed && q.at >= dragged);
      // Each read's time from the release, and the view's rows it reads.
      const when = reads.map((q) => `${q.at - released} ms: ${/rowid >= (\d+) AND rowid < (\d+)/.exec(q.sql)?.slice(1).join('..') ?? '?'}`);
      say("a dragged thumb: only the pages it rests on read", landed.first > 4 * rows && reads.length <= under, { landed: [landed.first, landed.end], pagesRead: reads.length, pagesUnder: under, when, drag: released - dragged });
      await command(page, `jump ${landed.rows}`);
      await until('the last rows', async () => {
        const t = await table();
        return t.end >= t.rows && t.pending === 0;
      }, (v) => v, 2 * TIMEOUT);
      await page.waitForTimeout(1500); // wait: fixed, no ask may draw in this span
      say('Scroll freely: the view to its end, nothing asked', (await rowsAskText(page)) === null, await rowsAskText(page));
      await bound.settled(page);
      // Ended by a filter's change: cleared, nothing asked; undone, asked
      // again, its own ask first.
      await command(page, 'clear filters');
      await page.waitForTimeout(3000); // wait: fixed, no ask may draw in this span
      say('the filter cleared: nothing asked', (await rowsAskText(page)) === null, await rowsAskText(page));
      await bound.settled(page);
      await command(page, 'undo');
      if (await page.waitForSelector('[data-fetch]', { timeout: 15_000 }).then(() => true, () => false)) {
        bound.begin('undo: the filter, pressed', figure(await text(page, '[data-fetch]')));
        await page.locator('[data-fetch]').click();
      }
      await until('the filter built', () => idle(page), (v) => v, 5 * TIMEOUT);
      bound.begin('undo: its first screen, nothing pressed', null);
      const undone = await until('asked again after undo', () => rowsAskText(page), (t) => !!t, 60_000).catch(() => null);
      say('undo back to the filter: asked again', !!undone?.startsWith('These rows are far apart'), undone);
      if (size.width < 640) {
        const presses = await page.locator('[data-rows-allow]').evaluateAll((all) => all.map((b) => b.getBoundingClientRect()).map((r) => [Math.round(r.left), Math.round(r.top), Math.round(r.width)]));
        say('at a phone: the presses stacked, full width', presses.length === 2 && presses[0]![0] === presses[1]![0] && presses[0]![1]! < presses[1]![1]! && presses[0]![2] === presses[1]![2], presses);
      }
      await bound.settled(page);
    },
  },

  presses: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      await bound.settled(page);
      const filterTask = async () => (await tasksOf(page)).find((t) => t.kind === 'filter') ?? null;
      // A notice drawn in another's place, pressed as it's drawn (a click
      // from the page the moment its button shows held): nothing runs.
      bound.begin('a filter asked, replaced, and the new notice pressed as it came', null);
      await command(page, 'filter e > 0.5');
      await page.waitForSelector('[data-fetch]:not([aria-disabled])', { timeout: 15_000 });
      await page.evaluate(() => {
        const g = globalThis as unknown as { __checkHeldPress?: number };
        g.__checkHeldPress = 0;
        const watch = new MutationObserver(() => {
          const button = document.querySelector<HTMLElement>('[data-fetch][aria-disabled]');
          if (!button || g.__checkHeldPress) return;
          g.__checkHeldPress = performance.now();
          button.click();
          watch.disconnect();
        });
        watch.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['aria-disabled'] });
        setTimeout(() => watch.disconnect(), 15_000); // wait: deadline
      });
      const from = bytesAsked();
      await command(page, 'filter e > 0.6');
      const pressed = await until('a press on the replaced notice', () => page.evaluate(() => (globalThis as unknown as { __checkHeldPress?: number }).__checkHeldPress ?? 0), (n) => n > 0, 15_000).catch(() => 0);
      await page.waitForTimeout(1500); // wait: fixed, nothing may run in this span
      const replaced = await filterTask();
      say('a press on a notice drawn in another\'s place: nothing runs, its task still asks', pressed > 0 && !!replaced?.asks && !replaced.running && bytesAsked() - from < 1e6, { pressed, replaced, fetched: bytesAsked() - from });
      // A double press: the first answers the filter's ask; the second
      // lands on the notice as it changes (the grouping's ask, held) or on
      // the filter's, gone: the grouping still asks.
      await command(page, 'group class avg(e)');
      await until('the grouping asks', () => tasksOf(page), (t) => t.some((x) => x.kind === 'group' && !!x.asks), 15_000);
      await page.waitForSelector('[data-fetch]:not([aria-disabled])', { timeout: 15_000 });
      const said = await notice(page);
      if (!said?.startsWith('This filter reads e whole')) throw new Error(`the notice isn't the filter's: ${JSON.stringify(said)}`);
      bound.begin('a double press on the filter\'s ask', figure(await text(page, '[data-fetch]')));
      await page.locator('[data-fetch]').dblclick();
      await page.waitForTimeout(1500); // wait: fixed, the second press may start nothing in this span
      const after = await tasksOf(page);
      const filter = after.find((t) => t.kind === 'filter');
      const grouping = after.find((t) => t.kind === 'group');
      say('a double press answers one ask: the filter reads, the grouping still asks', (!filter || filter.running) && !!grouping?.asks && !grouping.running, after);
      await until('the filter built', async () => !(await filterTask()), (v) => v, 5 * TIMEOUT);
      // The grouping's ask let go: × on its notice, or its row's Stop.
      const at = Date.now();
      const grouping_ = await until("the grouping's notice", () => notice(page), (t) => !!t?.startsWith('This grouping reads'), 10_000).catch(() => null);
      if (grouping_) await page.locator('[data-notice] button[aria-label=Dismiss]').click();
      else {
        await page.locator('header [data-tasks]').click();
        await page.locator('#tasks [data-task-stop]').first().click();
      }
      await until('the grouping let go', () => idle(page), (v) => v, 30_000);
      const read = sent.filter((q) => q.at >= at && readsRows(q));
      say('…the grouping let go, nothing read for it', read.length === 0, read.map((q) => q.sql.slice(0, 120)));
      await bound.settled(page);
    },
  },

  sorted: {
    async run({ page, say }) {
      fileOr('x3.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'x3.parquet');
      await bound.settled(page);
      const sorted = async () => (await idle(page)) && !!(await page.evaluate(() => ((globalThis as unknown as CheckGlobal).__tychoTable as unknown as { sort?: unknown } | undefined)?.sort));
      const sortPressed = async () => {
        await command(page, 'sort e asc');
        await page.waitForSelector('[data-fetch]', { timeout: 15_000 });
        bound.begin('a sort of x3, pressed', figure(await text(page, '[data-fetch]')));
        await pressWhenPressable(page, '[data-fetch]');
        await until('the sort built', sorted, (v) => v, 5 * TIMEOUT);
        await bound.settled(page);
      };
      // An export queued behind a sort asked and not pressed (its rows are
      // the file's: the copy isn't in), then the sort's ask closed: the
      // export asks in its place at its turn, nothing read, and its press
      // is held to its figure.
      bound.begin('a sort asked, an export behind it, the sort closed', null);
      let from = bytesAsked();
      await command(page, 'sort e asc');
      await page.waitForSelector('[data-fetch]', { timeout: 15_000 });
      await command(page, 'export parquet');
      const queued = await until('the export asks', () => tasksOf(page), (t) => t.some((x) => x.kind === 'export' && !!x.asks), 15_000).catch(() => tasksOf(page));
      say('an export of a view whose sort is asked: it asks too, its rows the file\'s', queued.some((x) => x.kind === 'export' && !!x.asks && !x.running), queued);
      await page.locator('[data-notice] button[aria-label=Dismiss]').click();
      const exportAsk = await until("the export's ask", () => notice(page), (t) => !!t?.startsWith('This export reads 18 columns whole'), 15_000).catch(() => notice(page));
      await page.waitForTimeout(1500); // wait: fixed, nothing may be read in this span
      const tasks = await tasksOf(page);
      say("the sort's ask closed: the export asks in the notice, nothing read", !!exportAsk?.startsWith('This export reads 18 columns whole') && !tasks.some((t) => t.kind === 'sort') && bytesAsked() - from < 1e6, { exportAsk, tasks, fetched: bytesAsked() - from });
      bound.begin('the export, pressed', figure(await text(page, '[data-fetch]')));
      let download = page.waitForEvent('download', { timeout: 5 * TIMEOUT });
      await pressWhenPressable(page, '[data-fetch]');
      let file = await download.catch(() => null);
      say('…its press saves it', !!file && /\.parquet$/.test(file.suggestedFilename()), file?.suggestedFilename());
      await bound.settled(page);
      // An export of a sorted view whose copy is in: its rows are the copy's.
      await sortPressed();
      bound.begin('an export of the sorted view, its copy in', null);
      from = bytesAsked();
      download = page.waitForEvent('download', { timeout: 5 * TIMEOUT });
      await command(page, 'export parquet');
      await page.waitForTimeout(1000); // wait: fixed, no ask may draw in this span
      const asking = await page.locator('[data-fetch]').count();
      file = await download.catch(() => null);
      say('an export of a sorted view whose copy is in: saved, nothing asked, nothing read', asking === 0 && !!file && bytesAsked() - from < 2e6, { asking, file: file?.suggestedFilename(), fetched: bytesAsked() - from });
      // As JSONL: its values written as text counted from the copy.
      const counted = sent.length;
      from = bytesAsked();
      download = page.waitForEvent('download', { timeout: 5 * TIMEOUT });
      await command(page, 'export jsonl');
      file = await download.catch(() => null);
      const counts = sent.slice(counted).filter((q) => / AS n0_0\b/.test(q.sql)).length;
      say('…as JSONL, counted from the copy, nothing read', !!file && /\.jsonl$/.test(file.suggestedFilename()) && counts === 1 && bytesAsked() - from < 2e6, { file: file?.suggestedFilename(), counts, fetched: bytesAsked() - from });
      await bound.settled(page);
      // A profile and a question of a sorted view (filtered, so the
      // condition's column counts too) ask by what they read: the file.
      await go(page, BENCH);
      bound.begin('the open', null);
      await openRemote(page, 'x3.parquet');
      await bound.settled(page);
      bound.begin('a filter on e', null);
      await command(page, 'filter e > 0.5');
      if (await page.waitForSelector('[data-fetch]', { timeout: 2000 }).then(() => true, () => false)) {
        bound.begin('a filter on e, pressed', figure(await text(page, '[data-fetch]')));
        await pressWhenPressable(page, '[data-fetch]');
      }
      await until('the filter built', () => idle(page), (v) => v, 5 * TIMEOUT);
      await bound.settled(page);
      await sortPressed();
      bound.begin("full_name's profile of the sorted view", null);
      from = bytesAsked();
      await openProfile(page, 'full_name');
      const profileAsk = await page.waitForSelector('[data-profile-fetch]', { timeout: 15_000 }).then((e) => e.innerText(), () => null);
      await page.waitForTimeout(1500); // wait: fixed, nothing may be fetched in this span
      say("a sorted view's profile asks by what it reads (full_name and the filter's e, from the file)", !!profileAsk && bytesAsked() - from < 1e6, { profileAsk, fetched: bytesAsked() - from });
      await panel(page, 'columns', false);
      await bound.settled(page);
      bound.begin('a question of the sorted view', null);
      from = bytesAsked();
      await command(page, 'distinct full_name');
      const question = await until("the question's ask", () => notice(page), (t) => !!t && /full_name/.test(t), 15_000).catch(() => notice(page));
      await page.waitForTimeout(1500); // wait: fixed, nothing may be read in this span
      say('…and a question of it asks in the notice, nothing read', (await page.locator('[data-fetch]').count()) === 1 && bytesAsked() - from < 1e6, { question, fetched: bytesAsked() - from });
      await page.locator('[data-notice] button[aria-label=Dismiss]').click();
      await bound.settled(page);
    },
  },

  held: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      await go(page, BENCH);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      await bound.settled(page);
      // A view whose pages are held for the ask in the table's place.
      await allowFilter(page, bound, 'filter e > 0.95', 'e');
      const held = await until('the ask in the table', () => rowsAskText(page), (t) => !!t, 60_000).catch(() => null);
      await bound.settled(page);
      bound.begin("Share's items, pages held", null);
      const from = bytesAsked();
      await page.click('[data-share-open]');
      await page.waitForSelector('#share [data-share=parquet]', { timeout: 15_000 });
      const parquet = await until("the Parquet item's size", () => text(page, '#share [data-share=parquet] [data-share-line]'), (t) => /about [\d.]+ (kB|MB|GB)/.test(t ?? ''), 30_000).catch(() => text(page, '#share [data-share=parquet] [data-share-line]'));
      const csv = await text(page, '#share [data-share=csv] [data-share-line]');
      await page.keyboard.press('Escape');
      // The focus its close gives the table may land after the bar below
      // opens, which keeps the keys (`bar.tsx`).
      await page.waitForSelector('#share', { state: 'hidden', timeout: 5000 });
      say("pages held: the Parquet item's size from the footer, nothing read", !!held && /about [\d.]+ (kB|MB|GB)/.test(parquet ?? '') && bytesAsked() - from < 1e6, { held, parquet, csv, fetched: bytesAsked() - from });
      await bound.settled(page);
      // Its CSV: asked as its task is, its first rows' read counted, then
      // measured at its turn and written.
      bound.begin('an export as CSV, asked', null);
      const before = bytesAsked();
      await command(page, 'export csv');
      const asked = await until("the export's ask", () => notice(page), (t) => !!t?.startsWith('This export reads'), 15_000).catch(() => notice(page));
      await page.waitForTimeout(1500); // wait: fixed, nothing may be read in this span
      say('its CSV export asks, nothing read', !!asked?.startsWith('This export reads') && bytesAsked() - before < 1e6, { asked, fetched: bytesAsked() - before });
      bound.begin('the export, pressed', figure(await text(page, '[data-fetch]')));
      const lines: string[] = [];
      const watching = setInterval(() => void tasksOf(page).then((t) => t.forEach((x) => x.kind === 'export' && x.reads && !lines.includes(x.reads) && lines.push(x.reads))).catch(() => {}), 50);
      const download = page.waitForEvent('download', { timeout: 5 * TIMEOUT });
      await pressWhenPressable(page, '[data-fetch]');
      // Its JSONL, asked while the CSV is written: behind an export of the
      // same open, its rows' read is said twice from the first.
      await until('the CSV export running', () => tasksOf(page), (t) => t.some((x) => x.kind === 'export' && x.running), 15_000);
      const counted = sent.length;
      await command(page, 'export jsonl');
      const behind = await until("the queued export's ask", () => tasksOf(page), (t) => t.some((x) => x.kind === 'export' && !!x.asks), 15_000).catch(() => tasksOf(page));
      const early = behind.find((x) => x.kind === 'export' && !!x.asks);
      const waited = behind.some((x) => x.kind === 'export' && x.running);
      const file = await download.catch(() => null);
      clearInterval(watching);
      say('…measured at its turn under its ask, then saved', !!file && /\.csv$/.test(file.suggestedFilename()) && lines.some((l) => /^Measuring its size first/.test(l)), { file: file?.suggestedFilename(), lines });
      // The host's quiet alone: the JSONL export waits on its ask.
      await bound.quiet('the CSV export');
      // As JSONL: asked alike, its values never counted, since the count
      // would read the file a second time.
      bound.begin('an export as JSONL, asked', null);
      const askedLines = await until("the export's ask", () => notice(page), (t) => !!t?.startsWith('This export reads'), 15_000).catch(() => notice(page));
      const pressed = figure(await text(page, '[data-fetch]'));
      say('…its figure, asked behind the CSV export, is the one it is pressed at', waited && !!early?.asks && figure(early.asks) === pressed && pressed > 2.5e9, { waited, early: early?.asks, pressed });
      bound.begin('the JSONL export, pressed', pressed);
      const saving = page.waitForEvent('download', { timeout: 5 * TIMEOUT });
      await pressWhenPressable(page, '[data-fetch]');
      const jsonl = await saving.catch(() => null);
      const saidLines = await until('its end in the notice', () => notice(page), (t) => !!t?.startsWith('Sent '), 15_000).catch(() => notice(page));
      const counts = sent.slice(counted).filter((q) => / AS n0_0\b/.test(q.sql)).length;
      say('its JSONL export asks, is saved, and says its values were not counted', !!askedLines?.startsWith('This export reads') && !!jsonl && counts === 0 && !!saidLines?.includes("Any NaN or infinity was written as text. They weren't counted."), { askedLines, file: jsonl?.suggestedFilename(), saidLines, counts });
      await bound.settled(page);
      // As XLSX: its first rows' read counted in its ask as a CSV's is, and
      // no size told before it.
      bound.begin('an export as XLSX, asked', null);
      await page.click('[data-share-open]');
      const book = await until("the XLSX item's line", () => text(page, '#share [data-share=xlsx] [data-share-line]'), (t) => !!t, 15_000).catch(() => null);
      await page.keyboard.press('Escape');
      await page.waitForSelector('#share', { state: 'hidden', timeout: 5000 });
      await command(page, 'export xlsx');
      const askedBook = await until("the export's ask", () => notice(page), (t) => !!t?.startsWith('This export reads'), 15_000).catch(() => notice(page));
      bound.begin('the XLSX export, pressed', figure(await text(page, '[data-fetch]')));
      const writing = page.waitForEvent('download', { timeout: 5 * TIMEOUT });
      await pressWhenPressable(page, '[data-fetch]');
      const saved = await writing.catch(() => null);
      say('its XLSX export asks, its size left to the export, and is saved', !!book?.includes('its size is measured when you export') && !!askedBook?.startsWith('This export reads') && /\.xlsx$/.test(saved?.suggestedFilename() ?? ''), { book, askedBook, file: saved?.suggestedFilename() });
      await bound.settled(page);
    },
  },

  pivot: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      await bound.settled(page);
      // The group editor's Pivot field past the line: nothing read for its
      // values; Pivot's task asks.
      bound.begin("the group editor's Pivot field", null);
      const since = sent.length;
      const from = bytesAsked();
      await viewsPanel(page);
      await page.click('section[aria-label=Views] [data-new-view]');
      await page.locator('[data-plus-menu] [role=menuitem]').nth(0).click();
      await page.waitForSelector('[data-group-editor]', { timeout: 10_000 });
      await pick(page, 'Key', /^class/);
      await pick(page, 'Pivot column', /^neo/);
      const line = await until("the Pivot field's line", () => text(page, '[data-group-editor] [data-spread]'), (t) => !!t?.includes('values are read when Pivot is pressed'), 10_000).catch(() => text(page, '[data-group-editor] [data-spread]'));
      await page.waitForTimeout(2000); // wait: fixed, nothing may be read in this span
      const read = sent.slice(since).filter((q) => readsRows(q));
      say("the Pivot field past the line: its values unread, in its words", line === "neo's values are read when Pivot is pressed, which asks first: they're far into this remote file." && read.length === 0 && bytesAsked() - from < 1e6, { line, read: read.map((q) => q.sql.slice(0, 120)), fetched: bytesAsked() - from });
      await page.locator('[data-group-editor] button', { hasText: /^Pivot$/ }).click();
      const asked = await until("the pivot's ask", () => notice(page), (t) => !!t?.startsWith('This pivot reads class and neo whole'), 15_000).catch(() => notice(page));
      await page.waitForTimeout(1500); // wait: fixed, nothing may be read in this span
      say('…Pivot pressed: its task asks, nothing read', !!asked?.startsWith('This pivot reads class and neo whole') && bytesAsked() - from < 1e6, { asked, fetched: bytesAsked() - from });
      await page.locator('[data-notice] button[aria-label=Dismiss]').click();
      await bound.settled(page);
    },
  },

  queued: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      await openRemote(page, 'x27.parquet');
      const named = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__checkLastRemote ?? '');
      const first = await named();
      // The view's filter asks and waits; the table's next read fails with
      // the host down, so the file is registered again; a grouping asks
      // and waits behind the filter meanwhile.
      await command(page, 'filter e > 0.5');
      await until("the filter's ask", () => tasksOf(page), (t) => t.some((x) => x.kind === 'filter' && !!x.asks), 15_000);
      mode = 'down';
      await command(page, 'jump 900000');
      await page.waitForTimeout(3000); // wait: to convert (the host's failure heard: the notice)
      await command(page, 'group class avg(e)');
      await until("the grouping's ask", () => tasksOf(page), (t) => t.some((x) => x.kind === 'group' && !!x.asks), 15_000);
      mode = 'up';
      const again = await until('the file registered again', named, (n) => n !== first && /-r\d+\.parquet$/.test(n), 90_000);
      const waiting = await tasksOf(page);
      say('a filter and a grouping queued behind their asks across a registration again', waiting.some((t) => t.kind === 'filter' && !!t.asks) && waiting.some((t) => t.kind === 'group' && !!t.asks), { first, again, waiting });
      // Each ask pressed as the notice draws it: the filter's, then the
      // grouping's.
      await until("the filter's notice", () => notice(page), (t) => !!t?.startsWith('This filter reads'), 15_000);
      await pressWhenPressable(page, '[data-fetch]');
      await until('the filter built', async () => !(await tasksOf(page)).some((t) => t.kind === 'filter'), (v) => v, 5 * TIMEOUT);
      await until("the grouping's notice", () => notice(page), (t) => !!t?.startsWith('This grouping reads'), 15_000);
      await pressWhenPressable(page, '[data-fetch]');
      // Its line counts the bytes fetched while it runs, from the
      // workbench's counter, the one registered again.
      const counted = await until("the grouping's bytes counted", () => tasksOf(page), (t) => t.some((x) => x.kind === 'group' && x.running && /(^|[^\d.])(0\.\d*[1-9]|[1-9][\d.]*) of (about )?[\d.]+ MB from/.test(x.reads ?? '')), 30_000).catch(async () => (await tasksOf(page)).filter((x) => x.kind === 'group').map((x) => x.reads ?? '').join(' | ') || null);
      await until('the grouping built', () => idle(page), (v) => v, 5 * TIMEOUT);
      const state = await page.evaluate(() => {
        const g = globalThis as unknown as CheckGlobal;
        return {
          views: ((g.__tychoViews?.views ?? []) as { id: number; kind: string; error: string | null }[]).map(({ id, kind, error }) => ({ id, kind, error })),
          built: g.__tychoBuilt?.views ?? [],
          stale: g.__checkStale ?? [],
        };
      });
      const grouping = state.views.find((v) => v.kind === 'group');
      say("…the filter's index built over the file registered again", !!state.built.find((v) => v.id === 0)?.index && state.views.every((v) => v.error === null), state);
      say('…the grouping built, its line counting the bytes fetched', !!grouping && grouping.error === null && state.built.some((v) => v.id === grouping.id && v.groups !== null && v.groups !== undefined) && Array.isArray(counted), { grouping, counted, built: state.built });
      say('…no query named the old name after it', state.stale.length === 0, state.stale);
    },
  },

  question: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      // A second view of all rows, then All rows shown again.
      await viewsPanel(page);
      await page.click('section[aria-label=Views] [data-new-view]');
      await page.locator('[data-plus-menu] [role=menuitem]').last().click();
      await until('a second view', () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoViews?.views.length ?? 0), (n) => n === 2, 15_000);
      await page.click('#views li[data-view="0"] button');
      await until('All rows shown', () => currentView(page), (v) => v === 0, 10_000);
      await bound.settled(page);
      // A question held, then the view switched and its ask pressed in one
      // task: the press reaches the app after the switch.
      bound.begin('a question held, the view switched and its ask pressed at once', null);
      await command(page, 'distinct full_name');
      await page.waitForSelector('[data-fetch]:not([aria-disabled])', { timeout: 15_000 });
      const asked = await notice(page);
      await page.waitForTimeout(600); // wait: to convert (the ask pressable, already waited on)
      const from = bytesAsked();
      const at = Date.now();
      await page.evaluate(() => {
        document.querySelector<HTMLElement>('#views li[data-view="1"] button')!.click();
        document.querySelector<HTMLElement>('[data-fetch]')!.click();
      });
      await until('the second view shown', () => currentView(page), (v) => v === 1, 10_000);
      await page.waitForTimeout(3000); // wait: fixed, nothing may be read in this span
      const after = await notice(page);
      const read = sent.filter((q) => q.at >= at && readsRows(q));
      say('a question pressed as the view switches: nothing read, its ask gone', read.length === 0 && bytesAsked() - from < 20e6 && (await page.locator('[data-fetch]').count()) === 0, { asked, after, read: read.map((q) => q.sql.slice(0, 120)), fetched: bytesAsked() - from });
      await bound.settled(page);
      // Asked again of its own view, its press reads it, held to its figure.
      await page.click('#views li[data-view="0"] button');
      await until('All rows shown', () => currentView(page), (v) => v === 0, 10_000);
      await bound.settled(page);
      await command(page, 'distinct full_name');
      const again = await page.waitForSelector('[data-fetch]', { timeout: 15_000 }).then(() => true, () => false);
      if (!again) {
        const state = await page.evaluate(() => ({ queries: ((globalThis as unknown as { __checkQueries?: [number, string][] }).__checkQueries ?? []).slice(-6).map(([, q]) => q.slice(0, 100)), views: JSON.stringify((globalThis as unknown as CheckGlobal).__tychoViews).slice(0, 400) }));
        throw new Error(`the question asked again of its own view: no ask; notice ${JSON.stringify(await notice(page))}, bar ${JSON.stringify(await page.locator('#command-bar').innerText().catch(() => null))}, log ${JSON.stringify(await page.locator('#log').innerText().catch(() => null))?.slice(-300)}, ${JSON.stringify(state)}`);
      }
      bound.begin('the question asked again of its view, pressed', figure(await text(page, '[data-fetch]')));
      await pressWhenPressable(page, '[data-fetch]');
      await page.waitForSelector('[data-fetch]', { state: 'detached', timeout: 10_000 });
      await bound.settled(page);
      say('…asked again of its own view, its press reads it', true);
    },
  },

  groups: {
    async run({ page, say }) {
      fileOr('rg.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'rg.parquet');
      const pending = () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable?.pending ?? -1);
      // An unfiltered page past the line asks in the table's place (URL
      // 22): at the open, or at a jump across two row groups.
      let ask = await until('the ask in the table', () => rowsAskText(page), (t) => !!t, 20_000).catch(() => null);
      let where = 'at the open';
      if (!ask) {
        await bound.settled(page);
        bound.begin('a jump across two row groups', null);
        await command(page, 'jump 1048570');
        ask = await until('the ask in the table', () => rowsAskText(page), (t) => !!t, 30_000).catch(() => null);
        where = 'at a jump across two row groups';
      }
      const fetched = await servedIn(1500);
      say(`an unfiltered screen of large row groups asks in the table's place (${where})`, !!ask?.startsWith("This file's row groups are large.") && fetched < 1e6, { ask, fetched });
      await bound.settled(page);
      bound.begin('"This screen", pressed', figure(await page.locator('[data-rows-allow=screen]').innerText()));
      await pressWhenPressable(page, '[data-rows-allow=screen]');
      await until('the screen read', pending, (n) => n === 0, 2 * TIMEOUT);
      await page.waitForTimeout(1000); // wait: to convert (the ask gone)
      say('"This screen": read, the ask gone', (await rowsAskText(page)) === null, await rowsAskText(page));
      await bound.settled(page);
    },
  },

  uncounted: {
    async run({ page, say }) {
      fileOr('x27.parquet');
      await turnOn(page);
      const bound = new Bound(say);
      await openRemote(page, 'x27.parquet');
      await bound.settled(page);
      // The filter's count by row group fails twice (an error, then once
      // more): its pages held with the view's whole figure and one press
      // (URL 21).
      await page.evaluate(() => void ((globalThis as unknown as { __checkFailCounts?: number }).__checkFailCounts = 2));
      await allowFilter(page, bound, 'filter e > 0.95', 'e');
      const ask = await until('the ask in the table', () => rowsAskText(page), (t) => !!t, 60_000).catch(() => null);
      const failed = await page.evaluate(() => (globalThis as unknown as { __checkCountsFailed?: number }).__checkCountsFailed ?? 0);
      const presses = await page.locator('[data-rows-allow]').evaluateAll((all) => all.map((b) => b.getAttribute('data-rows-allow')));
      const fetched = await servedIn(2000);
      say("a count failed twice: the view's whole figure asked, one press, nothing read", !!ask?.startsWith("Tycho couldn't work out where these") && failed === 2 && presses.join() === 'view' && fetched < 1e6, { ask, failed, presses, fetched });
      await bound.settled(page);
      bound.begin('"Scroll freely", pressed', figure(await page.locator('[data-rows-allow=view]').innerText()));
      await pressWhenPressable(page, '[data-rows-allow=view]');
      await until('its screen read', () => page.evaluate(() => (globalThis as unknown as CheckGlobal).__tychoTable?.pending ?? -1), (n) => n === 0, 2 * TIMEOUT);
      await page.waitForTimeout(1000); // wait: to convert (the ask gone)
      say('…its press reads the screen, the ask gone', (await rowsAskText(page)) === null, await rowsAskText(page));
      await bound.settled(page);
    },
  },

  footer: {
    async run({ context, page, say }) {
      fileOr('footer.parquet');
      await turnOn(page);
      await locked(page);
      await hydrated(page);
      await typeFirst(page, address('footer.parquet'));
      await page.waitForSelector('[data-footer-ask]', { timeout: 30_000 });
      // An Enter as the box takes the list's place lands on its Allow,
      // which is held as it's drawn.
      const held = (await page.locator('[data-footer-allow][aria-disabled]').count()) === 1;
      if (held) await page.keyboard.press('Enter');
      await page.waitForTimeout(1500); // wait: fixed, the Enter may answer nothing in this span
      const box = (await page.locator('[data-footer-ask]').innerText()).replace(/\s+/g, ' ');
      say("a footer past the line: the open asks in the first screen's box, nothing read of it", box.includes("This file's footer is large") && /Read about [\d.]+ MB/.test(box) && bytesAsked() < 1e6 && (await page.locator('[data-footer-ask]').count()) === 1, { box, served: bytesAsked() });
      say('…an Enter as it was drawn did nothing', held, { held });
      // The probe's ends are the open's, before any query: held above.
      const said = figure(await page.locator('[data-footer-allow]').innerText());
      const bound = new Bound(say, 'the footer, pressed');
      bound.begin('the footer, pressed', said);
      await pressWhenPressable(page, '[data-footer-allow]');
      await opened(page, 'footer.parquet', 5 * TIMEOUT);
      say('its press opens the file', true);
      await bound.settled(page, 10 * TIMEOUT);
      // The tab's reload opens it again under the footer's allowance, kept
      // in the tab's note: nothing asked, held to the figure said before.
      bound.begin("the tab's reload, under the footer's allowance", said);
      let asked = false;
      leaving.add(page);
      try {
        await page.reload();
        await firstFrame(page);
      } finally {
        leaving.delete(page);
      }
      await until('opened again', async () => {
        if (await page.locator('[data-footer-ask]').count()) asked = true;
        const w = await workbench(page);
        return !!w && w.state === 'open' && w.name === 'footer.parquet' && w.rows !== null;
      }, (v) => v, 5 * TIMEOUT);
      say("the tab's reload opens it with nothing asked", !asked);
      await bound.settled(page, 10 * TIMEOUT);
      // DuckDB stopped while the box asks, in a tab of its own (this one's
      // note would open the address unasked): the box goes and the open is
      // taken back, never left opening (the recovery closes a file being
      // read, which drops the open's wait for the press).
      const other = await context.newPage();
      await go(other, BENCH);
      await locked(other);
      await hydrated(other);
      await typeFirst(other, address('footer.parquet'));
      await other.waitForSelector('[data-footer-ask]', { timeout: 30_000 });
      await stopWorker(other);
      const back = await wbUntil(other, 'the open taken back', (w) => w.state !== 'opening', 20_000).catch(() => workbench(other));
      await other.waitForTimeout(1000); // wait: to convert (the footer's box detached)
      say("DuckDB stopped as the footer's box asks: the box gone, the open taken back", back?.state !== 'opening' && (await other.locator('[data-footer-ask]').count()) === 0, back);
      await other.close();
    },
  },
};

/** The ask in the table's place: its words, or null while nothing's held. */
const rowsAskText = (page: Page) => page.locator('[data-rows-ask-text]').innerText({ timeout: 1000 }).catch(() => null);

/** A filter on a column past the line, its ask pressed: the stretch from
 *  the press to its build held to the ask's figure, and the first screen
 *  begun, nothing said. Answers the figure. */
async function allowFilter(page: Page, bound: Bound, line: string, column: string): Promise<number> {
  await command(page, line);
  await page.waitForSelector('[data-fetch]', { timeout: 15_000 });
  const asked = await notice(page);
  if (!asked?.startsWith(`This filter reads ${column} whole`)) throw new Error(`${line}: asked ${JSON.stringify(asked)}`);
  const said = figure(await text(page, '[data-fetch]'));
  bound.begin(`${line}, pressed`, said);
  await page.locator('[data-fetch]').click();
  await until(`${line} built`, () => idle(page), (v) => v, 5 * TIMEOUT);
  bound.begin(`${line}: its first screen, nothing pressed`, null);
  return said;
}

// ------------------------------------------------------------- the runs

const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
const dirs: string[] = [];
let failures = 0;
for (const name of browsers) {
  for (const [scenario, { phone: atPhone, strict, run }] of Object.entries(SCENARIOS)) {
    if (only && !only.includes(scenario)) continue;
    for (const size of phone && atPhone ? [WIDE, PHONE] : [WIDE]) {
      const label = `${name} ${scenario}${size === PHONE ? ' (phone)' : ''}`;
      mode = 'up';
      asked = [];
      sent = [];
      const dir = mkdtempSync(join(tmpdir(), 'tycho-remote-'));
      dirs.push(dir);
      const context = await TYPES[name]!.launchPersistentContext(dir, { viewport: size, acceptDownloads: true });
      await context.exposeBinding('__checkSent', (_source, at: number, sql: string, reads: boolean, listed: boolean, footer: boolean) => sent.push({ at, sql, reads, listed, footer }) - 1);
      const ungranted: string[] = [];
      await context.exposeBinding('__checkUngranted', (_source, sql: string) => {
        ungranted.push(sql);
      });
      await context.exposeBinding('__checkDone', (_source, id: number) => {
        if (sent[id]) sent[id].done = Date.now();
      });
      await context.addInitScript(instrument);
      const page = context.pages()[0] ?? (await context.newPage());
      const errors: string[] = [];
      const elsewhere = new Set<string>();
      let strictNow = !!strict;
      context.on('page', (p) => p !== page && p.on('pageerror', (e) => errors.push(`${e.message} [${e.stack?.split('\n').slice(0, 4).join(' | ')}]`)));
      page.on('pageerror', (e) => !leaving.has(page) && errors.push(`${e.message} [${e.stack?.split('\n').slice(0, 4).join(' | ')}]`));
      // A path the crate holds not to happen (`targets::unexpected`).
      page.on('console', (m) => m.type() === 'error' && m.text().startsWith('tycho: not expected') && errors.push(m.text()));
      const sweep = setInterval(() => {
        if (left.delete(page)) errors.length = 0;
      }, 50);
      context.on('request', (request) => {
        const origin = new URL(request.url()).origin;
        if (origin === ORIGIN || request.url().startsWith('data:') || request.url().startsWith('blob:')) return;
        if (origin === AT && !strictNow) return;
        elsewhere.add(`${origin}${new URL(request.url()).pathname}`);
      });
      const say: Say = (what, ok, detail) => {
        if (!ok) failures += 1;
        console.log(`${ok ? 'ok  ' : 'FAIL'} ${label}: ${what}${ok ? '' : ` — ${JSON.stringify(detail)?.slice(0, 400)}`}`);
      };
      // A strict scenario turns remote where it presses Allow: from then on
      // the host may be asked.
      page.on('framenavigated', async (frame) => {
        if (frame !== page.mainFrame()) return;
        // A page left answers none of its queries out: they end with it.
        for (const q of sent) q.done ??= Date.now();
        if (!strictNow) return;
        const remote = await page.evaluate(() => document.documentElement.hasAttribute('data-remote')).catch(() => false);
        if (remote) strictNow = false;
      });
      const started = Date.now();
      try {
        await run({ context, page, say, size, browser: name });
      } catch (error) {
        say('ran to its end', false, (error as Error).message.split('\n')[0]);
        await page.screenshot({ path: join(dir, 'stopped.png') }).catch(() => {});
      }
      clearInterval(sweep);
      // WebKit reports a refused cross-origin request as a page error even
      // where the page catches its rejection (tried with a bare `fetch`), so
      // a host with no cross-origin answer raises it by design.
      for (const error of errors.filter((e) => !(name === 'webkit' && new RegExp(`^/${HOST.replace(/\./g, '\\.')}/\\S+ due to access control checks\\.`).test(e)))) say('no page error', false, error);
      say('no request to any other origin', elsewhere.size === 0, [...elsewhere]);
      // The probe of ungranted queries: none named the remote file while
      // the ledger had granted nothing (`crate/src/consent.rs`, `Read`).
      say('no query named the remote file with nothing granted', ungranted.length === 0, ungranted.slice(0, 4));
      console.log(`     ${label}: ${((Date.now() - started) / 1000).toFixed(0)} s, ${asked.length} requests to the host`);
      await context.close();
    }
  }
}
server.close();
console.log(`\nprofiles left on disk (move them to the Trash):\n${dirs.join('\n')}`);
console.log(failures ? `\n${failures} failed` : '\nall passed');
process.exit(failures ? 1 : 0);
