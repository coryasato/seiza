// What a remote Parquet file costs the app as it stands: bytes fetched,
// counted at the host, and time, for an open, a page read, a fling, each
// feature that reads past the page, and a Stop. The measurement "Open from
// a URL" decides what runs on a remote file as on a local one, what says
// its cost first, and what is refused (`docs/DECISIONS.md`, "Scope"). By
// hand, on the release build, in Chromium. It judges nothing: it prints
// each step's requests, bytes, and time, and the verdict is read from them.
//
// The app has no way to open an address yet, so the file is dropped, as a
// visitor drops one, and an init script gives the bridge's `registerFile`
// the same file's address on this script's own host in the `File`'s place
// (`?bench`'s `__tychoBridge`, wrapped as `main.ts` sets it). From there
// everything is the app's own: its summary's queries, its pages, its
// tasks, its SQL. What the page reads of the dropped `File` itself (the
// sniff of its two ends) asks the host nothing and isn't counted.
//
// The host is a second local server on another port (so another origin)
// that does everything a host must (`perf/remote-hosts.ts`); with `--net
// 4g`, the harness's throttling proxy in front of it, at the protocol's
// "Fast 4G" (its latency before each answer, one shared download), since
// Chromium's own emulation doesn't reach DuckDB's worker. The CPU isn't
// slowed. `--net file` is the control: the dropped file read as it is.
// Every request is counted at the server, and every query the app
// sends is logged in the page, so a step's time is from its press to its
// last query's answer.
//
// Its passes (`--only`, all by default), each file in a fresh page:
// - `open`: the drop to `tycho:first-rows` and to rest, each request listed,
//   beside the footer's own size.
// - `pages`: a jump to the file's middle, to its end, to its start, and to
//   the middle again.
// - `fling`: three seconds of wheel over the table, then how long the
//   table's reads trail; and the scrollbar's thumb dragged three seconds.
// - `features`: each in a page of its own, since what one fetched is held
//   for the next (`--step` picks by name: `profile-number`, `profile-text`,
//   `select` (a whole column), `filter`, `find`, `sort`, `group` (counts
//   alone), `median` (a grouping with one, whose totals are read from the
//   rows), `pivot`): first, then again; DuckDB's memory by tag after each.
// - `stop`: each in a page of its own (`--step`: `grouping`, `sort`, `find`,
//   `find-cleared`), `--stop-after` ms in: a grouping stopped under its
//   haze, a sort's copy stopped from the top bar's list, a jump while find
//   reads, and find cleared: how long until DuckDB answers, what was asked
//   of the host after the press, and a page read after.
// - `holds` (not in the default): what a remote read leaves in the worker
//   and what a drop gives back, through `?bench`'s bridge alone, no file
//   opened, once whatever `--files` says: `x3` registered by its address and
//   read whole, twice; dropped; registered again under the same name and
//   under a new one, each read whole; then `rg`'s (a second file) number
//   column, and `x3` once more. After each: the requests and bytes at the
//   host, DuckDB's memory by tag, and the worker's heap.
// - `filtered` (not in the default): a filtered view's page read from the
//   host, through the bridge alone, in one fresh page: each spread's index
//   (`SPREADS`; `--step` picks by name) built in `tycho_view` from the
//   dropped `File` (nothing asked of the host), then its first and middle
//   pages at each `--page-rows` (1024,256,64 by default), each written each
//   way `--variants` names (`range`, the page as the app reads it: one
//   `file_row_number` range from the slice's first row to its last;
//   `groups-or` and `groups-union`, the row groups holding its rows as
//   ranges in one scan or a scan each; `rows-in`, the rows as a list;
//   `shown-range`, `shown-in`, and `shown-union`, the same with the first
//   8 columns alone; the default `range,rows-in,shown-range,shown-in`),
//   each under a name of its own registered to the host, so nothing a read
//   before it fetched is held: its requests and bytes beside what the
//   footer says its row groups hold.
// - `screens` (not in the default): each spread typed through the page, in
//   a fresh page at each `--paging` (`default`, or `<page rows>/<prefetch>`,
//   the app's `page` and `prefetch` paging switches, `__tychoPaging`, set by
//   an init script: the app reads no paging from the address), and what follows it with nothing pressed: the bytes
//   until the filter's index answered and after. The file is registered by
//   its address in the dropped `File`'s place, so the app takes it for a
//   dropped file: no ask holds the filter.
//
// - `footers` (not in the default): what a footer costs the tab, through
//   the bridge alone, in a fresh page a file: the file registered by its
//   address, then the open's reads of its footer one at a time (its
//   columns, its rows, the layout's row a column chunk, the profile's
//   footer stage), each with its time, its bytes, DuckDB's memory, and the
//   worker's heap, for the ceiling behind the footer's ask
//   (`remote::FOOTER_CEILING`; `--files footer,footer4`).
//
// `--drag-settle ms` opens the page with the `drag_settle_ms` switch: the table's
// wait before a dragged thumb's rows load, for the `fling` pass's drag;
// `--drag-pause ms` rests the thumb that long at each third of the drag, as
// a hand does (a rest longer than the settle starts a read that can't be
// taken back).
//
// Each line is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// Usage: node apps/tycho/perf/remote-cost.ts [url] [--files gcat,x3,rg,x27,big,footer,footer4]
//        [--net file,local,4g] [--only open,pages,fling,features,stop,holds,filtered,screens,footers]
//        [--step <regex>] [--stop-after ms] [--wheel px] [--port n] [--out file]
//        [--page-rows 1024,256,64] [--variants …] [--paging default,64/0,256/0]

import { appendFileSync, closeSync, createReadStream, existsSync, mkdirSync, openSync, readSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { chromium, type Browser, type Page, type Worker } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { FAST_4G } from '../../../shared-web/perf/protocol.ts';
import { startThrottlingProxy } from '../../../shared-web/perf/serve.ts';
import { SPREADS } from './spreads.ts';
import { turnSwitchOn } from './switch-on.ts';
import { panel } from './panels.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
/** The table's paging switches every page opens with (`table::CHECK_PAGING`),
 *  set by an init script before the app starts: never the address. */
const PAGING: Record<string, number> = {};
if (process.argv.includes('--drag-settle')) PAGING.drag_settle_ms = Number(process.argv[process.argv.indexOf('--drag-settle') + 1]);
/** Sets the paging switches `paging` in `page` before the app starts. */
const setPaging = (page: Page, paging: Record<string, number>) =>
  page.addInitScript((set) => void ((globalThis as { __tychoPaging?: Record<string, number> }).__tychoPaging = set), paging);
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const list = (name: string) => flag(name)?.split(',');
const DATA = join(import.meta.dirname, '../data');
const MOD = 'ControlOrMeta';
const STEP = 15_000;
/** How long a step may run: a whole 1 GB file at "Fast 4G" is 17 minutes. */
const LONG = 30 * 60_000;
/** How long the app sends nothing before a step is called at rest: past a
 *  sort's hold (500 ms), the profile's pause after a scroll (500 ms), and
 *  the summary's settle (150 ms). */
const QUIET = 1500;
const passes = list('only') ?? ['open', 'pages', 'fling', 'features', 'stop'];
const nets = list('net') ?? ['local'];
const only = flag('step') ? new RegExp(flag('step')!) : null;
const stopAfter = Number(flag('stop-after') ?? 3000);
/** A wheel event's pixels, one every 16 ms or so. */
const wheel = Number(flag('wheel') ?? 4000);
const dragPause = Number(flag('drag-pause') ?? 0);
const port = Number(flag('port') ?? 4295);
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `remote-cost-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
mkdirSync(join(import.meta.dirname, 'results/raw'), { recursive: true });
const record = (line: Record<string, unknown>) => appendFileSync(out, `${JSON.stringify({ at: new Date().toISOString(), ...line })}\n`);

/** A file, and what each feature is asked of it. */
interface Target {
  path: string;
  rows: number;
  /** A number column, a text column, and a column of few values. */
  number: string;
  text: string;
  few: string;
  filter: string;
  find: string;
  pivot: string;
}
const ASTEROIDS = { number: 'H', text: 'full_name', few: 'class', filter: 'filter H > 15', find: 'find Ceres', pivot: 'group class across first_obs by year median(H)' };
const WIDE = { number: 'c1', text: 'c1', few: 'c1', filter: 'filter c1 > 0', find: 'find 1', pivot: 'group c1 across c2' };
const TARGETS: Record<string, Target> = {
  gcat: { path: join(DATA, 'gcat.parquet'), rows: 71_431, number: 'mass_kg', text: 'name', few: 'orbit', filter: 'filter object_type = Payload', find: 'find Starlink', pivot: 'group country across orbit' },
  x3: { path: join(DATA, 'drop/asteroids-x3.parquet'), rows: 4_702_569, ...ASTEROIDS },
  rg: { path: join(DATA, 'drop/asteroids-x27-rg122880.parquet'), rows: 42_323_121, ...ASTEROIDS },
  big: { path: join(DATA, 'drop/asteroids-x27-rg1048576.parquet'), rows: 42_323_121, ...ASTEROIDS },
  x27: { path: join(DATA, 'drop/asteroids-x27.parquet'), rows: 42_323_121, ...ASTEROIDS },
  // Footers past the 32 MB line, for `open` alone (`data/drop_files.ts`,
  // "Large footers"): what a footer costs the tab, for its ceiling.
  footer: { path: join(DATA, 'drop/footer-600x1000.parquet'), rows: 2_048_000, ...WIDE },
  footer4: { path: join(DATA, 'drop/footer-1000x2400.parquet'), rows: 4_915_200, ...WIDE },
};
const files = list('files') ?? ['gcat', 'x3', 'rg', 'x27'];

/** The footer's length, from the file's last eight bytes. */
function footerBytes(path: string): number {
  const fd = openSync(path, 'r');
  const tail = Buffer.alloc(8);
  readSync(fd, tail, 0, 8, statSync(path).size - 8);
  closeSync(fd);
  return tail.readUInt32LE(0);
}

interface Asked {
  at: number;
  method: string;
  range: string | null;
  status: number;
  bytes: number;
}
const asked: Asked[] = [];
const server = createServer((request, response) => {
  const name = new URL(request.url ?? '/', 'http://localhost').pathname.slice(1).replace(/\.parquet$/, '');
  const path = TARGETS[name]?.path;
  const method = request.method ?? 'GET';
  const range = request.headers.range ?? null;
  const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges, ETag' };
  const log = (status: number, bytes: number) => asked.push({ at: Date.now(), method, range, status, bytes: method === 'HEAD' ? 0 : bytes });
  if (!path || !existsSync(path)) {
    log(404, 0);
    return void response.writeHead(404, cors).end();
  }
  const { size, mtime } = statSync(path);
  const base = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', ETag: `"${size}-${mtime.getTime()}"`, 'Cache-Control': 'no-store' };
  const wanted = /^bytes=(\d*)-(\d*)$/.exec(range ?? '');
  if (!wanted) {
    log(200, size);
    response.writeHead(200, { ...base, 'Content-Length': size });
    return method === 'HEAD' ? void response.end() : void createReadStream(path).pipe(response);
  }
  const [, first, last] = wanted;
  const start = first === '' ? Math.max(0, size - Number(last)) : Number(first);
  const stop = first === '' || last === '' ? size - 1 : Math.min(Number(last), size - 1);
  if (start > stop || start >= size) {
    log(416, 0);
    return void response.writeHead(416, { ...cors, 'Content-Range': `bytes */${size}` }).end();
  }
  log(206, stop - start + 1);
  response.writeHead(206, { ...base, 'Content-Range': `bytes ${start}-${stop}/${size}`, 'Content-Length': stop - start + 1 });
  if (method === 'HEAD') return void response.end();
  createReadStream(path, { start, end: stop }).pipe(response);
});
await new Promise<void>((resolve) => server.listen(port, 'localhost', resolve));
const proxy = nets.includes('4g') ? await startThrottlingProxy(port + 1, port, FAST_4G) : null;
/** `file` is the control: the dropped `File` read as it is, nothing asked of a host. */
/** A page of the remote state: the hosts are this script's own, which the
 *  strict page's policy refuses (`worker/src/policy.ts`), so the switch is
 *  turned on first, in a page of its own closed after. */
async function remotePage(browser: Browser): Promise<Page> {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const switcher = await context.newPage();
  await turnSwitchOn(switcher, url.origin);
  await switcher.close();
  return context.newPage();
}
const ORIGINS: Record<string, string | null> = { file: null, local: `http://localhost:${port}/`, '4g': proxy?.url ?? '' };

interface Sent {
  id: number;
  sql: string;
  background: boolean;
  start: number;
  end: number | null;
  error: string | null;
}
interface Layout {
  left: number;
  top: number;
  rowHeight: number;
  cellsWidth: number;
  columns: { name: string; x: number; width: number; hidden?: boolean; icon?: unknown }[];
}
type CheckGlobal = {
  __remoteAddress?: string;
  __remoteSent?: Sent[];
  __remoteRegistered?: string[];
  __tychoBridge?: Bridge;
  __tychoView?: { source: { name: string }; columns: { name: string }[] } | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean; error?: unknown }[]; tasks: { kind: string }[] };
  __tychoTable?: { top: number; selection?: { kind: string } | null } | null;
  __tychoTableLayout?: Layout;
  __tychoWorkbench?: { status?: string | null };
  __tychoProfile?: { profiles: { column: string; profile: { stage: string } | null; reading: boolean; failed: boolean }[] } | null;
  __tychoProfileAsk?: (columns: string[]) => void;
};
interface Bridge {
  query(sql: string, id: number, options?: { background?: boolean }): Promise<Uint8Array>;
  registerFile(name: string, source: unknown): Promise<unknown>;
}

/** An init script: wraps the bridge as `main.ts` sets it. A dropped `File`
 *  is registered as `__remoteAddress` in its place, and every query is
 *  logged with its start and its answer. */
function wrapBridge(): void {
  const g = globalThis as CheckGlobal;
  g.__remoteSent = [];
  g.__remoteRegistered = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query, registerFile } = given;
      given.registerFile = (name, source) => {
        const remote = source instanceof File && g.__remoteAddress;
        g.__remoteRegistered!.push(`${name} ← ${remote || (typeof source === 'string' ? source : source instanceof File ? 'the File' : 'storage')}`);
        return registerFile.call(given, name, remote || source);
      };
      given.query = (...args) => {
        // The script's own asks aren't the app's.
        if (args[1] >= 900_000) return query.apply(given, args);
        const sent: Sent = { id: args[1], sql: args[0].slice(0, 600), background: !!args[2]?.background, start: Date.now(), end: null, error: null };
        g.__remoteSent!.push(sent);
        return query.apply(given, args).then(
          (bytes) => {
            sent.end = Date.now();
            return bytes;
          },
          (error: unknown) => {
            sent.end = Date.now();
            sent.error = error instanceof Error ? `${error.name}: ${error.message}`.slice(0, 400) : String(error);
            throw error;
          },
        );
      };
      bridge = given;
    },
  });
}

/** Waits until no query is out and no task is listed, for `QUIET`, counted
 *  from this call at the earliest: what was just pressed may not have sent
 *  its first query yet. */
async function rest(page: Page, timeout = LONG): Promise<void> {
  await page.waitForFunction(
    ([quiet, from]) => {
      const g = globalThis as CheckGlobal;
      const sent = g.__remoteSent!;
      if (sent.some((s) => s.end === null) || (g.__tychoViews?.tasks.length ?? 0) > 0) return false;
      const last = sent.reduce((at, s) => Math.max(at, s.end ?? 0, s.start), from!);
      return Date.now() - last > quiet!;
    },
    [QUIET, Date.now()],
    { timeout, polling: 100 },
  );
}

const MB = (bytes: number) => (bytes / 1e6).toFixed(bytes < 1e5 ? 3 : 2);
interface Cost {
  ms: number;
  requests: number;
  bytes: number;
  largest: number;
  queries: number;
  failed: number;
  longest: string[];
}
/** What was asked of the host and sent by the app since `since` (a time and
 *  the two logs' lengths then). */
async function cost(page: Page, since: { at: number; asked: number; sent: number }, size: number): Promise<Cost & { line: string; requestsList: Asked[]; sentList: Sent[] }> {
  const requestsList = asked.slice(since.asked);
  const sentList = await page.evaluate((from) => (globalThis as CheckGlobal).__remoteSent!.slice(from), since.sent);
  const end = sentList.reduce((at, s) => Math.max(at, s.end ?? 0), since.at);
  const bytes = requestsList.reduce((sum, a) => sum + a.bytes, 0);
  const result: Cost = {
    ms: end - (sentList[0]?.start ?? since.at),
    requests: requestsList.length,
    bytes,
    largest: requestsList.reduce((most, a) => Math.max(most, a.bytes), 0),
    queries: sentList.length,
    failed: sentList.filter((s) => s.error).length,
    longest: [...sentList]
      .sort((a, b) => (b.end ?? 0) - b.start - ((a.end ?? 0) - a.start))
      .slice(0, 3)
      .map((s) => `${(s.end ?? 0) - s.start} ms${s.background ? ' bg' : ''}${s.error ? ` (${s.error.slice(0, 40)})` : ''}: ${s.sql.replace(/\s+/g, ' ').slice(0, 110)}`),
  };
  const line = `${String(result.ms).padStart(8)} ms  ${String(result.requests).padStart(5)} requests  ${MB(bytes).padStart(9)} MB (${((100 * bytes) / size).toFixed(bytes / size < 0.001 ? 3 : 1)}% of the file; largest ${MB(result.largest)} MB)  ${result.queries} queries${result.failed ? `, ${result.failed} failed or canceled` : ''}`;
  return { ...result, line, requestsList, sentList };
}
const now = async (page: Page) => ({ at: Date.now(), asked: asked.length, sent: await page.evaluate(() => (globalThis as CheckGlobal).__remoteSent!.length) });

let nextId = 970_000;
/** DuckDB's memory by tag, in MB, and the worker's heap: where what was
 *  fetched is held, if it is. */
const held = (page: Page) =>
  page
    .evaluate(
      (id) =>
        (globalThis as CheckGlobal).__tychoBridge!.query(
          "SELECT '<<' || coalesce(string_agg(tag || ' ' || round(memory_usage_bytes / 1e6, 1), ', ' ORDER BY memory_usage_bytes DESC), 'nothing') || '>>' AS v FROM duckdb_memory() WHERE memory_usage_bytes >= 100000",
          id,
        ).then(
          (bytes) => /<<(.*?)>>/.exec(new TextDecoder().decode(bytes))?.[1] ?? 'no value',
          (error: unknown) => `not read: ${error instanceof Error ? error.message : String(error)}`.slice(0, 120),
        ),
      nextId++,
    )
    .catch(() => 'not read');

type WorkerGlobal = {
  DUCKDB_RUNTIME?: { openFile(mod: { HEAPU8: Uint8Array }, ...rest: unknown[]): unknown };
  __remoteModule?: { HEAPU8: Uint8Array };
};
/** DuckDB's worker, its module caught from the runtime's `openFile` (every
 *  file's open), so the wasm heap's size can be read. */
async function catchModule(page: Page): Promise<Worker | null> {
  for (const worker of page.workers()) {
    if (!(await worker.evaluate(() => typeof (globalThis as WorkerGlobal).DUCKDB_RUNTIME === 'object').catch(() => false))) continue;
    await worker.evaluate(() => {
      const g = globalThis as WorkerGlobal;
      const runtime = g.DUCKDB_RUNTIME!;
      const opened = runtime.openFile;
      runtime.openFile = function (mod, ...rest) {
        g.__remoteModule ??= mod;
        return opened.call(this, mod, ...rest);
      };
    });
    return worker;
  }
  return null;
}
let duckdb: Worker | null = null;
/** The worker's wasm heap, in MB: it never shrinks, so its most so far. */
const heap = () =>
  duckdb
    ?.evaluate(() => (globalThis as WorkerGlobal).__remoteModule?.HEAPU8.buffer.byteLength ?? null)
    .then((bytes) => (bytes === null ? 'not read' : (bytes / 1e6).toFixed(0)))
    .catch(() => 'not read') ?? Promise.resolve('not read');

let context = { net: '', file: '', size: 0 };
/** One step: `act`, then rest; its cost printed and recorded. */
async function step(page: Page, pass: string, what: string, act: () => Promise<unknown>, extra: (c: Awaited<ReturnType<typeof cost>>) => string = () => ''): Promise<Awaited<ReturnType<typeof cost>> | null> {
  const since = await now(page);
  let said = '';
  try {
    await act();
    await rest(page);
  } catch (error) {
    said = `  STOPPED: ${(error instanceof Error ? error.message : String(error)).split('\n')[0]!.slice(0, 200)}`;
  }
  const c = await cost(page, since, context.size);
  const note = extra(c);
  const memory = `${await held(page)}; the worker's heap ${await heap()} MB`;
  console.log(`${context.net.padEnd(6)}${context.file.padEnd(6)}${pass.padEnd(9)}${what.padEnd(34)}${c.line}${note ? `  ${note}` : ''}${said}`);
  console.log(`${''.padEnd(55)}DuckDB holds (MB): ${memory}`);
  for (const q of c.longest) console.log(`${''.padEnd(55)}${q}`);
  const { requestsList, sentList, line: _line, ...kept } = c;
  record({ ...context, pass, what, ...kept, note, said, memory, requests_list: requestsList.length <= 40 ? requestsList : undefined, sent: sentList.length <= 40 ? sentList : undefined });
  return c;
}

/** Opens the bar (Cmd/Ctrl+K), types `line`, runs it, and waits for the bar
 *  to close (an answer keeps it open: Escape closes it). */
async function command(page: Page, line: string): Promise<void> {
  await page.waitForSelector('#command-bar [role=combobox]', { state: 'detached', timeout: STEP }).catch(() => null);
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    if (await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null)) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  // wait: to convert (the command's reply)
  await page.waitForTimeout(250);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  await page.waitForSelector('#command-bar [role=combobox]', { state: 'detached', timeout: STEP }).catch(() => null);
}
/** The log's newest entry, as the Log tab draws it. */
const entry = async (page: Page) => ((await page.locator('#log li[data-entry]').last().textContent({ timeout: 2000 }).catch(() => null)) ?? '').replace(/\s+/g, ' ').trim().slice(0, 220);

/** The canvas's pixels (the table's layout) in the page's. */
const layout = (page: Page) =>
  page.evaluate(() => {
    const probe = (globalThis as CheckGlobal).__tychoTableLayout!;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    return { ...probe, left: probe.left + canvas.left, top: probe.top + canvas.top, right: canvas.right, bottom: canvas.bottom };
  });
const frames = (page: Page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
const top = (page: Page) => page.evaluate(() => Math.floor((globalThis as CheckGlobal).__tychoTable?.top ?? 0));
const tasks = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks.map((task) => task.kind).join(', '));
const viewNames = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views.map((view) => `${view.name}${view.error ? ' (error)' : ''}`).join(', '));
const toolbarCount = async (page: Page) => ((await page.locator('#toolbar [data-count]').first().textContent({ timeout: 2000 }).catch(() => null)) ?? '').replace(/\s+/g, ' ').trim();

/** A fresh page with `which` dropped and registered by its address. */
async function opened(net: string, which: string, run: (page: Page, target: Target) => Promise<void>, report = false, paging: Record<string, number> = {}): Promise<void> {
  const target = TARGETS[which]!;
  const size = statSync(target.path).size;
  context = { net, file: which, size };
  const browser = await chromium.launch();
  const page = await remotePage(browser);
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error' && !/gpui_|No available adapters|GL Driver Message/.test(message.text())) errors.push(message.text());
  });
  try {
    await page.addInitScript(wrapBridge);
    await setPaging(page, { ...PAGING, ...paging });
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, 60_000);
    duckdb = await catchModule(page);
    if (ORIGINS[net]) await page.evaluate((address) => void ((globalThis as CheckGlobal).__remoteAddress = address), `${ORIGINS[net]}${which}.parquet`);
    const input = await page.evaluateHandle(() => {
      const input = document.createElement('input');
      input.type = 'file';
      input.hidden = true;
      document.body.append(input);
      return input;
    });
    await input.asElement()!.setInputFiles(target.path);
    const since = await now(page);
    await page.evaluate((input) => {
      const transfer = new DataTransfer();
      transfer.items.add((input as HTMLInputElement).files![0]!);
      for (const type of ['dragenter', 'dragover', 'drop']) document.querySelector('canvas')!.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    }, input);
    const first = await waitMark(page, 'tycho:first-rows', 0, LONG);
    const firstAt = Math.round(await page.evaluate((at) => performance.timeOrigin + at, first));
    await rest(page);
    if (report) {
      const c = await cost(page, since, size);
      const before = c.requestsList.filter((a) => a.at <= firstAt);
      const footer = footerBytes(target.path);
      console.log(`${net.padEnd(6)}${which.padEnd(6)}${'open'.padEnd(9)}${'to first rows'.padEnd(34)}${String(firstAt - since.at).padStart(8)} ms  ${String(before.length).padStart(5)} requests  ${MB(before.reduce((sum, a) => sum + a.bytes, 0)).padStart(9)} MB`);
      console.log(`${net.padEnd(6)}${which.padEnd(6)}${'open'.padEnd(9)}${'to rest'.padEnd(34)}${c.line}`);
      console.log(`${''.padEnd(55)}DuckDB holds (MB): ${await held(page)}; the worker's heap ${await heap()} MB`);
      console.log(`${''.padEnd(55)}the file ${MB(size)} MB, its footer ${MB(footer)} MB; registered: ${(await page.evaluate(() => (globalThis as CheckGlobal).__remoteRegistered!)).join('; ')}`);
      for (const a of c.requestsList) console.log(`${''.padEnd(55)}${a.at <= firstAt ? ' ' : '+'} ${a.method.padEnd(5)}${(a.range ?? 'no range').padEnd(34)}${a.status}  ${a.bytes.toLocaleString('en-US')} B`);
      for (const s of c.sentList) console.log(`${''.padEnd(55)}${s.start <= firstAt ? ' ' : '+'} ${String((s.end ?? 0) - s.start).padStart(6)} ms  ${s.sql.replace(/\s+/g, ' ').slice(0, 120)}`);
      const { requestsList, sentList, line: _line, ...kept } = c;
      record({ ...context, pass: 'open', what: 'open', firstRowsMs: firstAt - since.at, firstRowsRequests: before.length, firstRowsBytes: before.reduce((sum, a) => sum + a.bytes, 0), footer, size, ...kept, requests_list: requestsList, sent: sentList });
    }
    // The log's panel, for each command's reply.
    await panel(page, 'log', true).catch(() => null);
    // wait: to convert (the log's panel open)
    await page.waitForTimeout(300);
    await run(page, target);
  } catch (error) {
    console.log(`${net} ${which}: the run stopped: ${(error instanceof Error ? error.message : String(error)).split('\n')[0]}`);
    record({ ...context, stopped: String(error) });
  } finally {
    for (const error of new Set(errors)) console.log(`${''.padEnd(55)}console: ${error.slice(0, 300)}`);
    if (errors.length) record({ ...context, console: [...new Set(errors)] });
    await browser.close();
  }
}

async function pages(page: Page, target: Target): Promise<void> {
  const middle = Math.floor(target.rows / 2);
  await step(page, 'pages', 'jump to the middle', () => command(page, `jump ${middle}`));
  await step(page, 'pages', 'jump to the end', () => command(page, `jump ${target.rows}`));
  await step(page, 'pages', 'jump to the start', () => command(page, 'jump 1'));
  await step(page, 'pages', 'the middle again', () => command(page, `jump ${middle}`));
  await step(page, 'pages', 'a row 100,000 on', () => command(page, `jump ${Math.min(target.rows, middle + 100_000)}`));
}

async function fling(page: Page, target: Target): Promise<void> {
  const l = await layout(page);
  const x = l.left + 300;
  const y = l.top + 300;
  await page.mouse.move(x, y);
  let last = 0;
  const from = await top(page);
  await step(
    page,
    'fling',
    'the wheel, 3 s',
    async () => {
      const end = Date.now() + 3000;
      while (Date.now() < end) {
        await page.mouse.wheel(0, wheel);
        // wait: fixed, the wheel's pace, a tick a frame
        await page.waitForTimeout(16);
      }
      last = Date.now();
    },
    (c) => `rows passed ${from}→; reads trail the last wheel by ${Math.max(0, c.sentList.reduce((at, s) => Math.max(at, s.end ?? 0), last) - last)} ms`,
  );
  console.log(`${''.padEnd(55)}the table's top row now ${await top(page)}`);
  // The scrollbar's thumb, from the top: pressed at the canvas's right edge.
  await command(page, 'jump 1');
  await rest(page);
  const grab = { x: l.right - 6, y: l.top + 8 };
  let released = 0;
  await step(
    page,
    'fling',
    "the scrollbar's thumb, 3 s",
    async () => {
      await page.mouse.move(grab.x, grab.y);
      await frames(page);
      await page.mouse.down();
      const reach = (l.bottom - l.top - 60) * 0.9;
      for (let at = 1; at <= 90; at++) {
        await page.mouse.move(grab.x, grab.y + (reach * at) / 90);
        // wait: fixed, the drag's pace, a step a frame
        await page.waitForTimeout(33);
        // wait: fixed, the drag's pause the run asks for
        if (dragPause && (at === 30 || at === 60)) await page.waitForTimeout(dragPause);
      }
      await page.mouse.up();
      released = Date.now();
    },
    (c) => `reads trail the release by ${Math.max(0, c.sentList.reduce((at, s) => Math.max(at, s.end ?? 0), released) - released)} ms`,
  );
  console.log(`${''.padEnd(55)}the table's top row now ${await top(page)} of ${target.rows}`);
}

/** Column `name`'s header pressed: the column selected whole. */
async function selectColumn(page: Page, name: string): Promise<void> {
  const l = await layout(page);
  const c = l.columns.find((c) => c.name === name && !c.hidden);
  if (!c) throw new Error(`no shown column ${name}`);
  const where = { x: l.left + c.x + c.width / 2 + (c.icon ? 10 : 0), y: l.top - l.rowHeight / 2 };
  for (let tries = 0; tries < 3; tries++) {
    await page.mouse.move(where.x, where.y);
    await frames(page);
    await page.mouse.click(where.x, where.y);
    // wait: fixed, past the double press's window before a retry
    await page.waitForTimeout(450);
    if ((await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable?.selection?.kind)) === 'columns') return;
  }
  throw new Error(`${name}'s header pressed three times, and no column is selected`);
}

/** What a step's command left: the toolbar's count, the views, the log's
 *  newest entry. */
const left = async (page: Page) => `→ ${await toolbarCount(page)}; views: ${await viewNames(page)}; the log: ${await entry(page)}`;
/** A command typed and run to rest; the step's note is what it left. */
const typed = (page: Page, pass: string, what: string, line: string) => {
  let note = '';
  return step(
    page,
    pass,
    what,
    async () => {
      await command(page, line);
      await rest(page);
      note = await left(page);
    },
    () => note,
  );
};

/** Each feature in a page of its own, so nothing an earlier one fetched is
 *  held: first, then again. */
const FEATURES: Record<string, (page: Page, target: Target) => Promise<void>> = {
  'profile-number': (page, target) => profiled(page, target.number),
  'profile-text': (page, target) => profiled(page, target.text),
  select: async (page, target) => {
    // Pinned, so its header is on screen to press.
    await command(page, `pin ${target.number}`);
    await rest(page);
    await step(page, 'features', 'select a whole column', () => selectColumn(page, target.number));
    await command(page, 'jump 1');
    await rest(page);
    await step(page, 'features', 'select a whole column, again', () => selectColumn(page, target.number));
  },
  filter: async (page, target) => {
    await typed(page, 'features', target.filter, target.filter);
    await step(page, 'features', "a page of the filter's middle", () => command(page, `jump ${Math.floor(target.rows / 4)}`));
    await typed(page, 'features', 'undo the filter', 'undo');
    await typed(page, 'features', `${target.filter}, again`, target.filter);
  },
  find: async (page, target) => {
    await typed(page, 'features', target.find, target.find);
    await typed(page, 'features', 'find another word', 'find Vesta');
  },
  sort: async (page, target) => {
    const sort = `sort ${target.number} desc`;
    await typed(page, 'features', sort, sort);
    await step(page, 'features', 'a page of the sorted rows', () => command(page, `jump ${Math.floor(target.rows / 2)}`));
    await typed(page, 'features', 'clear the sort', 'clear all');
    await typed(page, 'features', `${sort}, again`, sort);
  },
  group: async (page, target) => {
    const line = `group ${target.few} count`;
    await typed(page, 'features', 'group, counts alone', line);
    await typed(page, 'features', 'undo the grouping', 'undo');
    await typed(page, 'features', 'group, counts alone, again', line);
  },
  median: async (page, target) => {
    const line = `group ${target.few} count median(${target.number})`;
    await typed(page, 'features', 'group with a median (and totals)', line);
    await typed(page, 'features', 'undo the grouping', 'undo');
    await typed(page, 'features', 'group with a median, again', line);
  },
  pivot: async (page, target) => {
    await typed(page, 'features', `pivot: ${target.pivot}`.slice(0, 33), target.pivot);
  },
};
async function profiled(page: Page, column: string): Promise<void> {
  let note = '';
  const profile = async () => {
    await page.evaluate((column) => (globalThis as CheckGlobal).__tychoProfileAsk!([column]), column);
    await rest(page);
    note = `stage ${await page.evaluate((column) => {
      const p = (globalThis as CheckGlobal).__tychoProfile?.profiles.find((p) => p.column === column);
      return p ? `${p.profile?.stage ?? 'none'}${p.failed ? ', failed' : ''}${p.reading ? ', reading' : ''}` : 'not asked';
    }, column)}`;
  };
  await step(page, 'features', `profile ${column}`, profile, () => note);
  await page.evaluate(() => (globalThis as CheckGlobal).__tychoProfileAsk!([]));
  // wait: to convert (the profile cleared)
  await page.waitForTimeout(600);
  await step(page, 'features', `profile ${column}, again`, profile, () => note);
}

/** How long a query out at `pressed` took to answer, and what the host was
 *  asked after it. */
const afterPress = (pressed: () => number) => (c: Awaited<ReturnType<typeof cost>>) => {
  const at = pressed();
  const out = c.sentList.filter((s) => s.start <= at && (s.end ?? Infinity) >= at);
  const answered = out.reduce((last, s) => Math.max(last, s.end ?? 0), at);
  const late = c.requestsList.filter((a) => a.at > at);
  return `pressed ${at - (c.sentList[0]?.start ?? at)} ms in; ${out.length} queries out then, the last answered ${answered - at} ms after; ${late.length} requests started after the press (${MB(late.reduce((sum, a) => sum + a.bytes, 0))} MB)`;
};
/** Each in a page of its own. */
const STOPS: Record<string, (page: Page, target: Target) => Promise<void>> = {
  grouping: async (page, target) => {
    let pressed = 0;
    await step(
      page,
      'stop',
      'a grouping stopped',
      async () => {
        await command(page, `group ${target.few} count median(${target.number})`);
        await page.waitForSelector('[data-task-haze] [data-task-stop]', { timeout: STEP });
        // wait: fixed, the Stop pressed this far into the work
        await page.waitForTimeout(stopAfter);
        pressed = Date.now();
        await page.click('[data-task-haze] [data-task-stop]', { timeout: 2000 });
      },
      afterPress(() => pressed),
    );
    await step(page, 'stop', 'a page read after', () => command(page, `jump ${Math.floor(target.rows / 2)}`));
    console.log(`${''.padEnd(55)}tasks: ${(await tasks(page)) || 'none'}; views: ${await viewNames(page)}`);
  },
  sort: async (page, target) => {
    let pressed = 0;
    await step(
      page,
      'stop',
      "a sort's copy stopped",
      async () => {
        await command(page, `sort ${target.number} desc`);
        await page.waitForSelector('[data-tasks]', { timeout: STEP });
        // wait: fixed, the Stop pressed this far into the work
        await page.waitForTimeout(stopAfter);
        await page.click('[data-tasks]');
        pressed = Date.now();
        await page.click('#tasks [data-task-stop]', { timeout: 2000 });
        await page.keyboard.press('Escape');
      },
      afterPress(() => pressed),
    );
    await step(page, 'stop', 'a page read after', () => command(page, `jump ${Math.floor(target.rows / 2)}`));
    console.log(`${''.padEnd(55)}tasks: ${(await tasks(page)) || 'none'}; views: ${await viewNames(page)}; ${await left(page)}`);
  },
  // Find is no task and has no Stop: a jump while it reads, then the
  // filters and find cleared.
  find: async (page, target) => {
    let pressed = 0;
    await step(
      page,
      'stop',
      'find, a jump while it reads',
      async () => {
        await command(page, target.find);
        // wait: fixed, the jump pressed this far into the read
        await page.waitForTimeout(stopAfter);
        pressed = Date.now();
        await command(page, `jump ${Math.floor(target.rows / 2)}`);
      },
      (c) => {
        const read = c.sentList.find((s) => s.start >= pressed && /file_row_number >= /.test(s.sql));
        return `${afterPress(() => pressed)(c)}; the jump's page read answered ${read?.end ? `${read.end - pressed} ms after the jump` : 'never'}`;
      },
    );
  },
  'find-cleared': async (page, target) => {
    let pressed = 0;
    await step(
      page,
      'stop',
      'find, cleared while it reads',
      async () => {
        await command(page, target.find);
        // wait: fixed, the clear pressed this far into the read
        await page.waitForTimeout(stopAfter);
        pressed = Date.now();
        await command(page, 'clear all');
      },
      afterPress(() => pressed),
    );
  },
};

/** The filters of several spreads `filtered` and `screens` read, each as
 *  the app writes its condition (`filter.rs`) and as it's typed. */
const spreads = () => SPREADS.filter((s) => !only || only.test(s.name));
/** `parts` joined by UNION ALL, nested in runs of 16 as `sql::union_all` does. */
function unionAll(parts: string[]): string {
  if (parts.length <= 16) return parts.join(' UNION ALL ');
  const runs: string[] = [];
  for (let at = 0; at < parts.length; at += 16) runs.push(parts.slice(at, at + 16).join(' UNION ALL '));
  const tree = (runs: string[]): string => {
    if (runs.length === 1) return runs[0]!;
    const half = Math.ceil(runs.length / 2);
    const left = half === 1 ? runs[0]! : `SELECT * FROM (${tree(runs.slice(0, half))})`;
    return `${left} UNION ALL SELECT * FROM (${tree(runs.slice(half))})`;
  };
  return tree(runs);
}

/** A filtered view's page read on a remote file, through the bridge alone,
 *  in one fresh page: each spread's index built from the dropped `File`
 *  (nothing asked of the host), then each page of it read from the host
 *  under a name of its own (so nothing a read before it fetched is held),
 *  each way of writing its rows, beside what the footer says it costs. */
async function filtered(net: string, which: string): Promise<void> {
  const origin = ORIGINS[net];
  if (!origin) return void console.log('filtered: needs a host (--net local or 4g)');
  const target = TARGETS[which]!;
  context = { net, file: which, size: statSync(target.path).size };
  const browser = await chromium.launch();
  const page = await remotePage(browser);
  try {
    await page.addInitScript(wrapBridge);
    await setPaging(page, PAGING);
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, 60_000);
    duckdb = await catchModule(page);
    const input = await page.evaluateHandle(() => {
      const input = document.createElement('input');
      input.type = 'file';
      input.hidden = true;
      document.body.append(input);
      return input;
    });
    await input.asElement()!.setInputFiles(target.path);
    await page.evaluate((input) => void ((globalThis as unknown as { __heldFiles: Record<string, File> }).__heldFiles = { local: (input as HTMLInputElement).files![0]! }), input);
    const call = (what: 'register' | 'drop' | 'query', name: string, arg: string) =>
      page.evaluate(
        async ([what, name, arg, id]) => {
          const bridge = (globalThis as unknown as { __tychoBridge: { registerFile(name: string, source: string | File): Promise<unknown>; dropFile(name: string): Promise<void>; query(sql: string, id: number): Promise<Uint8Array> } }).__tychoBridge;
          try {
            if (what === 'register') await bridge.registerFile(name, (globalThis as unknown as { __heldFiles: Record<string, File | undefined> }).__heldFiles[arg] ?? arg);
            else if (what === 'drop') await bridge.dropFile(name);
            else return /<<([\s\S]*?)>>/.exec(new TextDecoder().decode(await bridge.query(arg, id)))?.[1] ?? 'no value';
            return 'ok';
          } catch (error) {
            return `FAILED: ${error instanceof Error ? error.message : String(error)}`.slice(0, 300);
          }
        },
        [what, name, arg, nextId++] as const,
      );
    const value = async (sql: string) => {
      const said = await call('query', '', `SELECT '<<' || coalesce((${sql})::VARCHAR, '') || '>>' AS v`);
      if (said.startsWith('FAILED')) throw new Error(`${said}\n  of ${sql.slice(0, 300)}`);
      return said;
    };
    const LOCAL = 'tycho/g1-local.parquet';
    if ((await call('register', LOCAL, 'local')) !== 'ok') throw new Error('the dropped File not registered');
    // The footer, by row group and column, from the dropped File.
    const columns = (await value(`SELECT string_agg(path_in_schema, '|' ORDER BY column_id) FROM parquet_metadata('${LOCAL}') WHERE row_group_id = 0`)).split('|');
    const groups = (await value(`SELECT string_agg(g, ';' ORDER BY row_group_id) FROM (SELECT row_group_id, any_value(row_group_num_rows) || ':' || string_agg(total_compressed_size::VARCHAR, ' ' ORDER BY column_id) AS g FROM parquet_metadata('${LOCAL}') GROUP BY row_group_id)`))
      .split(';')
      .map((g) => {
        const [rows, bytes] = g.split(':');
        return { rows: Number(rows), bytes: bytes!.split(' ').map(Number) };
      });
    const starts: number[] = [];
    groups.reduce((at, g) => (starts.push(at), at + g.rows), 0);
    const groupOf = (row: number) => {
      let lo = 0;
      let hi = groups.length - 1;
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        if (starts[mid]! <= row) lo = mid;
        else hi = mid - 1;
      }
      return lo;
    };
    const uniform = groups.slice(0, -1).every((g) => g.rows === groups[0]!.rows);
    const total = (g: number, cols = columns.length) => groups[g]!.bytes.slice(0, cols).reduce((sum, b) => sum + b, 0);
    const SHOWN = 8;
    console.log(`${net} ${which} filtered: ${groups.length} row groups of ${groups[0]!.rows.toLocaleString('en-US')} rows, ${columns.length} columns (${columns.join(', ')}); a row group ${MB(total(0))} MB, its first ${SHOWN} columns ${MB(total(0, SHOWN))} MB`);
    record({ net, file: which, pass: 'filtered', what: 'footer', groups: groups.length, groupRows: groups[0]!.rows, columns, groupBytes: total(0), shownBytes: total(0, SHOWN) });
    const sizes = (flag('page-rows') ?? '1024,256,64').split(',').map(Number);
    // How a page's rows are written: one range from the slice's first row
    // to its last (as the page reads now), the row groups that hold them
    // as ranges (one scan, or a union of a scan each), or the rows
    // themselves; every column, or the first `SHOWN` (`shown-`).
    const KINDS = ['range', 'groups-or', 'groups-union', 'rows-in', 'shown-range', 'shown-in', 'shown-union'];
    const variants = (list('variants') ?? ['range', 'rows-in', 'shown-range', 'shown-in']).filter((v) => KINDS.includes(v));
    let n = 0;
    for (const spread of spreads()) {
      const keep = `CASE WHEN ${spread.sql} THEN true ELSE false END`;
      const built = await call('query', '', `CREATE OR REPLACE TABLE tycho_view.g1_idx AS SELECT file_row_number AS __seiza_row FROM read_parquet('${LOCAL}', file_row_number = true) WHERE ${keep} ORDER BY 1`);
      if (built.startsWith('FAILED')) throw new Error(`${spread.name}'s index: ${built}`);
      const kept = Number(await value('SELECT count(*) FROM tycho_view.g1_idx'));
      const holding = uniform ? Number(await value(`SELECT count(DISTINCT __seiza_row // ${groups[0]!.rows}) FROM tycho_view.g1_idx`)) : NaN;
      console.log(`\n${spread.name}: ${kept.toLocaleString('en-US')} rows kept (${((100 * kept) / target.rows).toFixed(3)}%), in ${holding} of ${groups.length} row groups`);
      record({ net, file: which, pass: 'filtered', spread: spread.name, kept, holding });
      if (!kept) continue;
      for (const size of sizes) {
        for (const where of ['first', 'middle'] as const) {
          const from = where === 'first' ? 0 : Math.floor(kept / 2 / size) * size;
          if (where === 'middle' && from === 0) continue;
          const rows = (await value(`SELECT string_agg(__seiza_row::VARCHAR, ',' ORDER BY rowid) FROM tycho_view.g1_idx WHERE rowid >= ${from} AND rowid < ${from + size}`)).split(',').map(Number);
          const lo = rows[0]!;
          const hi = rows.at(-1)!;
          const holds = [...new Set(rows.map(groupOf))].sort((a, b) => a - b);
          // The row groups that hold the slice's rows, adjacent ones merged,
          // clipped to the slice's bounds.
          const ranges: [number, number][] = [];
          for (const g of holds) {
            const a = Math.max(starts[g]!, lo);
            const b = Math.min(starts[g]! + groups[g]!.rows, hi + 1);
            const last = ranges.at(-1);
            if (last && last[1] === a) last[1] = b;
            else ranges.push([a, b]);
          }
          const spanned = groupOf(hi) - groupOf(lo) + 1;
          const spannedBytes = Array.from({ length: spanned }, (_, k) => total(groupOf(lo) + k)).reduce((sum, b) => sum + b, 0);
          const holdsBytes = holds.reduce((sum, g) => sum + total(g), 0);
          const shownBytes = holds.reduce((sum, g) => sum + total(g, SHOWN), 0);
          console.log(`  ${where} page of ${size} (index ${from}–${from + rows.length - 1}): rows ${lo.toLocaleString('en-US')} to ${hi.toLocaleString('en-US')}, spanning ${spanned} row groups (${MB(spannedBytes)} MB), its rows in ${holds.length} (${MB(holdsBytes)} MB; their first ${SHOWN} columns ${MB(shownBytes)} MB)`);
          for (const variant of variants) {
            const name = `tycho/g1-r${n++}.parquet`;
            const file = `read_parquet('${name}', file_row_number = true)`;
            const all = `SELECT file_row_number AS __seiza_row, * EXCLUDE (file_row_number) FROM ${file}`;
            const shown = `SELECT file_row_number AS __seiza_row, ${columns.slice(0, SHOWN).map((c) => `"${c}"`).join(', ')} FROM ${file}`;
            const range = ([a, b]: [number, number]) => `file_row_number >= ${a} AND file_row_number < ${b}`;
            const of = variant.startsWith('shown-') ? shown : all;
            const how = variant.replace(/^(shown|groups|rows)-/, '');
            const numbered =
              how === 'range'
                ? `${of} WHERE ${range([lo, hi + 1])}`
                : how === 'or'
                  ? `${of} WHERE ${ranges.map((r) => `(${range(r)})`).join(' OR ')}`
                  : how === 'in'
                    ? `${of} WHERE file_row_number IN (${rows.join(',')})`
                    : unionAll(ranges.map((r) => `${of} WHERE ${range(r)}`));
            const slice = `SELECT i.__seiza_at, s.* FROM (SELECT __seiza_row, rowid AS __seiza_at FROM tycho_view.g1_idx WHERE rowid >= ${from} AND rowid < ${from + size}) i JOIN (${numbered}) s ON s.__seiza_row = i.__seiza_row`;
            const spannedShown = Array.from({ length: spanned }, (_, k) => total(groupOf(lo) + k, SHOWN)).reduce((sum, b) => sum + b, 0);
            const predicted = variant === 'range' ? spannedBytes : variant === 'shown-range' ? spannedShown : variant.startsWith('shown-') ? shownBytes : holdsBytes;
            if ((await call('register', name, `${origin}${which}.parquet`)) !== 'ok') throw new Error(`${name} not registered`);
            const footerFrom = asked.length;
            await value(`SELECT count(*) FROM read_parquet('${name}')`);
            const footer = asked.slice(footerFrom).reduce((sum, a) => sum + a.bytes, 0);
            const since = asked.length;
            const start = Date.now();
            const said = await call('query', '', `SELECT '<<' || count(*) || ' rows, ' || bit_xor(hash(t)) || '>>' AS v FROM (${slice}) t`);
            const ms = Date.now() - start;
            const seen = asked.slice(since);
            const bytes = seen.reduce((sum, a) => sum + a.bytes, 0);
            await call('drop', name, '');
            const okRows = said.startsWith(`${rows.length} rows`);
            console.log(
              `    ${variant.padEnd(13)}${String(ms).padStart(7)} ms ${String(seen.length).padStart(5)} requests ${MB(bytes).padStart(9)} MB  footer said ${MB(predicted).padStart(8)} MB  ×${(bytes / Math.max(1, predicted)).toFixed(2)}${okRows ? '' : `  WRONG: ${said.slice(0, 120)}`}`,
            );
            record({ net, file: which, pass: 'filtered', spread: spread.name, where, size, variant, ms, requests: seen.length, bytes, predicted, footer, spanned, holds: holds.length, ranges: ranges.length, said });
          }
        }
      }
    }
    await call('query', '', 'DROP TABLE IF EXISTS tycho_view.g1_idx');
  } catch (error) {
    console.log(`${net} filtered: the run stopped: ${(error instanceof Error ? error.message : String(error)).split('\n').slice(0, 2).join(' ')}`);
  } finally {
    await browser.close();
  }
}

/** A filter's first screen through the app, and what follows with nothing
 *  pressed, at the paging `--paging` names (`default`, or `<page rows>/<prefetch>`):
 *  what the host was sent until the filter's index answered, and after. */
async function screens(net: string, which: string): Promise<void> {
  const pagings = list('paging') ?? ['default', '64/0', '256/0'];
  for (const paging of pagings) {
    for (const spread of spreads()) {
      const [rows, prefetch] = paging === 'default' ? [] : paging.split('/');
      const switches: Record<string, number> = paging === 'default' ? {} : { page: Number(rows), prefetch: Number(prefetch) };
      await opened(
        net,
        which,
        async (page) => {
          let built = 0;
          await step(
            page,
            'screens',
            `${paging}: ${spread.typed.slice(7)}`,
            () => command(page, spread.typed),
            (c) => {
              const index = c.sentList.find((s) => /^CREATE TABLE \S+ AS SELECT __seiza_row FROM/.test(s.sql));
              built = index?.end ?? 0;
              const before = c.requestsList.filter((a) => a.at <= built).reduce((sum, a) => sum + a.bytes, 0);
              const after = c.requestsList.filter((a) => a.at > built).reduce((sum, a) => sum + a.bytes, 0);
              const pageReads = c.sentList.filter((s) => /^SELECT i\.__seiza_at/.test(s.sql) && s.start >= built).length;
              return `the index ${index ? `answered ${built - (c.sentList[0]?.start ?? built)} ms in` : 'not found'}: ${MB(before)} MB until then, ${MB(after)} MB after (${pageReads} page reads after it)`;
            },
          );
          console.log(`${''.padEnd(55)}${await left(page)}`);
        },
        false,
        switches,
      );
    }
  }
}

/** What a remote read leaves in the worker, and what a drop gives back:
 *  through the bridge alone, in one fresh page. */
async function holds(net: string): Promise<void> {
  // `file`, the control: the same files as `File`s, nothing asked of a host.
  const origin = ORIGINS[net] ?? '';
  if (!existsSync(TARGETS.x3!.path)) return void console.log('holds: skipped, no file (x3)');
  context = { net, file: 'x3', size: statSync(TARGETS.x3!.path).size };
  const browser = await chromium.launch();
  const page = await remotePage(browser);
  try {
    await page.addInitScript(wrapBridge);
    await setPaging(page, PAGING);
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, 60_000);
    duckdb = await catchModule(page);
    if (!origin) {
      const input = await page.evaluateHandle(() => {
        const input = document.createElement('input');
        input.type = 'file';
        input.multiple = true;
        input.hidden = true;
        document.body.append(input);
        return input;
      });
      await input.asElement()!.setInputFiles([TARGETS.x3!.path, ...(existsSync(TARGETS.rg!.path) ? [TARGETS.rg!.path] : [])]);
      await page.evaluate((input) => {
        const [x3, rg] = [...(input as HTMLInputElement).files!];
        (globalThis as unknown as { __heldFiles: Record<string, File | undefined> }).__heldFiles = { 'x3.parquet': x3, 'rg.parquet': rg };
      }, input);
    }
    const call = (what: 'register' | 'drop' | 'query', name: string, arg: string) =>
      page.evaluate(
        async ([what, name, arg, id]) => {
          const bridge = (globalThis as unknown as { __tychoBridge: { registerFile(name: string, source: string | File): Promise<unknown>; dropFile(name: string): Promise<void>; query(sql: string, id: number): Promise<Uint8Array> } }).__tychoBridge;
          try {
            if (what === 'register') await bridge.registerFile(name, (globalThis as unknown as { __heldFiles?: Record<string, File | undefined> }).__heldFiles?.[arg] ?? arg);
            else if (what === 'drop') await bridge.dropFile(name);
            else return /<<(.*?)>>/.exec(new TextDecoder().decode(await bridge.query(`SELECT '<<' || (${arg})::VARCHAR || '>>' AS v`, id)))?.[1] ?? 'no value';
            return 'ok';
          } catch (error) {
            return `FAILED: ${error instanceof Error ? error.message : String(error)}`.slice(0, 200);
          }
        },
        [what, name, arg, nextId++] as const,
      );
    const did = async (what: string, run: () => Promise<string>) => {
      const since = asked.length;
      const start = Date.now();
      const said = await run();
      const seen = asked.slice(since);
      const bytes = seen.reduce((sum, a) => sum + a.bytes, 0);
      const line = `${String(Date.now() - start).padStart(7)} ms ${String(seen.length).padStart(5)} requests ${MB(bytes).padStart(9)} MB  → ${said}`;
      const memory = `${await held(page)}; the worker's heap ${await heap()} MB`;
      console.log(`${net.padEnd(6)}${'holds'.padEnd(9)}${what.padEnd(44)}${line}\n${''.padEnd(59)}DuckDB holds (MB): ${memory}`);
      record({ net, pass: 'holds', what, ms: Date.now() - start, requests: seen.length, bytes, said, memory });
    };
    const whole = (name: string) => `SELECT bit_xor(hash(t)) FROM read_parquet('${name}') t`;
    const x3 = `${origin}x3.parquet`;
    const rg = `${origin}rg.parquet`;
    const A = 'tycho/held-a.parquet';
    await did('x3 registered', () => call('register', A, x3));
    await did('its count (the footer)', () => call('query', A, `SELECT count(*) FROM read_parquet('${A}')`));
    await did('read whole', () => call('query', A, whole(A)));
    await did('read whole again', () => call('query', A, whole(A)));
    await did('dropped', () => call('drop', A, ''));
    await did('registered again, the same name', () => call('register', A, x3));
    await did('read whole', () => call('query', A, whole(A)));
    await did('dropped', () => call('drop', A, ''));
    const B = 'tycho/held-b.parquet';
    await did('registered under a new name', () => call('register', B, x3));
    await did('read whole', () => call('query', B, whole(B)));
    if (existsSync(TARGETS.rg!.path)) {
      const C = 'tycho/held-c.parquet';
      await did('a second file (rg) registered, x3 held', () => call('register', C, rg));
      await did("rg's number column", () => call('query', C, `SELECT sum(H) FROM read_parquet('${C}')`));
      await did("rg's number column again", () => call('query', C, `SELECT sum(H) FROM read_parquet('${C}')`));
      await did('x3 read whole again, rg held', () => call('query', B, whole(B)));
      await did('rg dropped', () => call('drop', C, ''));
      await did('x3 dropped', () => call('drop', B, ''));
      await did('rg registered again', () => call('register', C, rg));
      await did("rg's text column", () => call('query', C, `SELECT bit_xor(hash(full_name)) FROM read_parquet('${C}')`));
      await did('rg dropped', () => call('drop', C, ''));
    }
    // Does the heap level off? Each replaced file dropped, then each left.
    for (let n = 1; n <= 6; n++) {
      const name = `tycho/held-d${n}.parquet`;
      await call('register', name, x3);
      await did(`cycle ${n}: x3 under a new name, read whole`, () => call('query', name, whole(name)));
      await call('drop', name, '');
    }
    for (let n = 1; n <= 6; n++) {
      const name = `tycho/held-e${n}.parquet`;
      await call('register', name, x3);
      await did(`kept ${n}: x3 under a new name, none dropped`, () => call('query', name, whole(name)));
    }
  } catch (error) {
    console.log(`${net} holds: the run stopped: ${(error instanceof Error ? error.message : String(error)).split('\n')[0]}`);
  } finally {
    await browser.close();
  }
}

/** What a footer costs the tab, through the bridge alone (`footers`): the
 *  file registered by its address in a fresh page, then the open's reads
 *  of its footer one at a time, each with its time, its bytes at the host,
 *  and the worker's heap after it. */
async function footers(net: string, which: string) {
  const origin = ORIGINS[net];
  if (!origin) return void console.log(`${net} footers: needs a host (--net local or 4g)`);
  context = { net, file: which, size: statSync(TARGETS[which]!.path).size };
  const browser = await chromium.launch();
  const page = await remotePage(browser);
  try {
    await page.addInitScript(wrapBridge);
    await page.goto(url.href);
    await waitMark(page, 'tycho:engine-locked', 0, 60_000);
    duckdb = await catchModule(page);
    const call = (what: 'register' | 'query', name: string, arg: string) =>
      page.evaluate(
        async ([what, name, arg, id]) => {
          const bridge = (globalThis as unknown as { __tychoBridge: { registerFile(name: string, source: string): Promise<unknown>; query(sql: string, id: number): Promise<Uint8Array> } }).__tychoBridge;
          try {
            if (what === 'register') await bridge.registerFile(name, arg);
            else return /<<(.*?)>>/.exec(new TextDecoder().decode(await bridge.query(`SELECT '<<' || (${arg})::VARCHAR || '>>' AS v`, id)))?.[1] ?? 'no value';
            return 'ok';
          } catch (error) {
            return `FAILED: ${error instanceof Error ? error.message : String(error)}`.slice(0, 200);
          }
        },
        [what, name, arg, nextId++] as const,
      );
    const did = async (what: string, run: () => Promise<string>) => {
      const since = asked.length;
      const start = Date.now();
      const said = await run().catch((error: unknown) => `STOPPED: ${(error instanceof Error ? error.message : String(error)).split('\n')[0]}`);
      const seen = asked.slice(since);
      const bytes = seen.reduce((sum, a) => sum + a.bytes, 0);
      const line = `${String(Date.now() - start).padStart(7)} ms ${String(seen.length).padStart(5)} requests ${MB(bytes).padStart(9)} MB  → ${said}`;
      const memory = `${await held(page)}; the worker's heap ${await heap()} MB`;
      console.log(`${net.padEnd(6)}${which.padEnd(9)}${what.padEnd(44)}${line}\n${''.padEnd(59)}DuckDB holds (MB): ${memory}`);
      record({ net, pass: 'footers', file: which, what, ms: Date.now() - start, requests: seen.length, bytes, said, memory });
      return !said.startsWith('FAILED') && !said.startsWith('STOPPED');
    };
    const name = 'tycho/footer.parquet';
    const from = (sql: string) => `(SELECT count(*) FROM (${sql}))`;
    console.log(`${''.padEnd(59)}the file ${MB(context.size)} MB, its footer ${MB(footerBytes(TARGETS[which]!.path))} MB`);
    const steps: [string, string][] = [
      ['its columns (DESCRIBE): the footer read', from(`DESCRIBE SELECT * FROM read_parquet('${name}')`)],
      ['its rows and row groups', `(SELECT num_rows FROM parquet_file_metadata('${name}'))`],
      ['the layout: a row a column chunk', from(`SELECT row_group_id, row_group_num_rows, path_in_schema, data_page_offset, total_compressed_size FROM parquet_metadata('${name}')`)],
      ["the profile's footer stage: every chunk's stats", from(`SELECT path_in_schema, min(stats_min), max(stats_max), sum(stats_null_count) FROM parquet_metadata('${name}') GROUP BY path_in_schema`)],
    ];
    if (await did('registered by its address', () => call('register', name, `${origin}${which}.parquet`))) {
      for (const [what, sql] of steps) if (!(await did(what, () => call('query', name, sql)))) break;
    }
  } catch (error) {
    console.log(`${net} footers: the run stopped: ${(error instanceof Error ? error.message : String(error)).split('\n')[0]}`);
  } finally {
    await browser.close();
  }
}

for (const net of nets) {
  if (passes.includes('holds')) await holds(net);
  for (const which of files) {
    if (!TARGETS[which] || !existsSync(TARGETS[which].path)) {
      console.log(`${which}: skipped, no file`);
      continue;
    }
    if (passes.includes('open')) await opened(net, which, async () => {}, true);
    if (passes.includes('pages')) await opened(net, which, pages);
    if (passes.includes('fling')) await opened(net, which, fling);
    if (passes.includes('features')) for (const [name, run] of Object.entries(FEATURES)) if (!only || only.test(name)) await opened(net, which, run);
    if (passes.includes('stop')) for (const [name, run] of Object.entries(STOPS)) if (!only || only.test(name)) await opened(net, which, run);
    if (passes.includes('filtered')) await filtered(net, which);
    if (passes.includes('screens')) await screens(net, which);
    if (passes.includes('footers')) await footers(net, which);
  }
}
proxy?.close();
server.closeAllConnections();
server.close();
console.log(`\nWritten to ${out}`);
process.exit(0);
