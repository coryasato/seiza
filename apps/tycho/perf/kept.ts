// Views kept on the device and the link to a view, through the page, in
// Chromium, Firefox, and WebKit, judged (`.claude/rules/tycho/views.md`;
// what was decided, `docs/DECISIONS.md`, "Scope", 2026-12-19). Driven as a
// visitor drives the page (the keep row's switch, the views list, Share's
// Copy link, the first screen's rows and block, the Connections section),
// with the command bar's commands sent through `?bench`'s
// `__tychoCommand`, and read back from the probes (`__tychoView`,
// `__tychoViews`, `?cells`' drawn cells), the DOM, the log, and the
// browser's own storage, read from the page as `trust.ts` reads it.
//
// Every page runs an init script that keeps what the clipboard is given
// (or refuses it), counts `navigator.storage.persist` in Node (stubbed: it
// must never be called, from any document of the run), and can refuse `localStorage`'s writes or give the page
// none. Every request and download of every context is heard: none may
// leave the origin, no download may start, and, on a release build in
// Chromium, none may start before the first frame but the page's own (as
// `smoke` holds it). The persist count is read at the end of every
// scenario, and every console error fails its scenario.
//
// The files: the sample (GCAT), CSVs the script writes into a temp
// directory (listed at the end and left there), and the CSV fixture
// (`data/fixtures/asteroids.csv`, gitignored: `just tycho drop-files
// fixtures/asteroids.csv`; the steps that read it fail saying so without
// it).
//
// Scenarios (`--only`, all by default; each in its own browser context, so
// each starts as a first visit):
// - `kept`: nothing stored before the switch; the switch on, five views of
//   every kind made (All rows filtered and sorted, a grouping, a pivot,
//   `duplicates`, a duplicate renamed with a column hidden), the tab
//   reloaded: the first screen lists the file, its row's press brings each
//   view back as it was (its state, its first rows drawn, its name, its
//   place, its widths), the one in front in front, one log entry of the
//   device's origin, `undo` there saying "Nothing to undo."; a pivot
//   filtered and sorted by a value's column back over the same groups in
//   the same order, its opening asking them again by `undo`, and links of
//   pivots over ones brought back unread; the stored
//   bytes hold no value the views drew but the filters' own; a view changed
//   and the tab closed, the change there on return; the switch off, and the
//   row's Forget, each leaving nothing stored.
// - `unbuilt`: a kept view whose rows can't be had as it comes back, its
//   index failed by the script, then held and stopped: it closes, said still
//   kept, stays stored, and is back at the next open; closed by the visitor,
//   it's gone.
// - `lost`: rows lost to a failure stay kept: All rows and a filtered view,
//   both sorted, whose sorts' copies the script fails as they come back:
//   drawn unsorted, each sort still stored after another write, until the
//   view is changed, and back at the next open; All rows stopped as it
//   comes back, its filter still stored; and a view stopped as it
//   comes back with "Forget it" up about another, its line beside that one
//   and there after its press.
// - `retried`: a sort lost as All rows came back, asked again and refused
//   again after a write while its copy built: still stored; a sort lost
//   with the switch off, then on: kept as it's drawn; and a view stopped
//   after another tab closed it: gone, never said still kept.
// - `caps`: eleven files kept, the one opened longest ago forgotten and
//   said in the live region and the keep row's note; the switch off, then
//   on with the write refused, saying nothing forgotten; a write refused
//   (the latest changes), storage refused from the
//   start (a private window's quota of nothing), and `localStorage` `null`:
//   each said in the keep row, nothing stored.
// - `tabs`: two tabs of one context on the sample: the switch turned on in
//   one is on in the other; a view made, renamed, changed, and closed in
//   one arriving in the other, parked at the list's end; a change to the
//   view shown held there with its notice, taken at "Show that version" and
//   on leaving it; both tabs editing one view; the switch turned off in one;
//   each tab's log holding its own steps and the one line, `undo` stopping
//   at it; both tabs' views the stored set at the end.
// - `other`: a CSV's views kept, then another file of its name: this
//   month's export with a column added and an unrelated one gone (the views
//   open); one without a filter's column (All rows, the columns named, the
//   views kept, counted in the section as not open, forgotten by "Forget
//   it", and back over a file that fits); one with that column of another
//   type; one of other columns; the kept row's press choosing a file of
//   another name (it opens alone, the entry untouched); the switch off for
//   a new file; a file with a column twice, kept and back.
// - `link`: Copy link's text read from the clipboard and followed in a new
//   context: the first screen's block, the file opened from it, the view in
//   front beside All rows, its first rows against the first context's; each
//   kind of view; a renamed view's name; a CSV read with its corrections
//   from the first chunk; the density never in it; the fragment gone from
//   the address after, and a reload plain; "Dismiss the link"; a view past
//   the limit refused before the press; the clipboard refused.
// - `outside`: links written by the script: one cut short at several
//   lengths, one of a later version (its letter, and its `v`), one holding
//   `"export"`, one holding a URL in its source, one holding a field no
//   state has, a grouping over a column the file lacks, a pivot with counts
//   written by hand, a thousand filters, a name of control characters: each
//   refused in its line or cleaned, with nothing saved, fetched, or built
//   (the tables DuckDB holds, counted before and after).
// - `cases`: Close all with kept views (All rows kept, the switch on); a
//   kept list written by hand with one entry unreadable (dropped and said,
//   the others back); Copy link while a sort builds and while a CSV loads;
//   an address changed under an open file (offered, taken); a link's view
//   that an open view already shows (switched to), and one at the ceiling;
//   a link while DuckDB restarts; Forget while views are brought back; no
//   shift as the link's block arrives, nor at a phone as the engine's line
//   goes.
// - `remote`: a file from the script's own range host (`127.0.0.1`, another
//   site), the switch on: its link holds its address, then its view; its
//   kept entry no address. Followed onto the strict page, the built ask
//   names the view under the address, and Allow opens the file with the
//   view in front (read from the list: the switch's reload lands on the
//   page's own path, with no probes), the address alone after; the tab's
//   reload opens it at once, the view not applied again. An address alone
//   opens as before. The first screen lists the file by its name with no
//   address, and its views come back as the address opens again.
// - `rest`: a row dragged by a pointer, its order kept across a reload; by
//   a finger held still (Chromium's touch events; Playwright's Firefox and
//   WebKit send none a drag can read); a pointer's drag after it; the theme, the density, and the panels kept
//   across a reload, both panels open on a first visit, Comfortable and no
//   panel at a phone; the Connections section's kept rows against what the
//   browser holds, and "Forget everything" leaving nothing stored; a stop
//   of DuckDB with kept views (back, the stored entry unchanged); the live
//   region's text; no layout shift on the first screen as the kept list
//   arrives.
// - `phone` (390×760, touch): the keep row in the top bar's list, its
//   switch; the kept row inside the screen, its press bringing the view
//   back; a link's block, its press full width, opening the view.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build, where Chromium also holds every request to
// after the first frame.
// Usage: node apps/tycho/perf/kept.ts [url] [--only kept,unbuilt,lost,retried,caps,tabs,other,link,outside,cases,remote,rest,phone]
//        [--browsers chromium,firefox,webkit]

import { createReadStream, existsSync, mkdirSync, mkdtempSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync, inflateSync } from 'node:zlib';
import { chromium, firefox, webkit, type Browser, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { firstPaintRequest } from './first-paint.ts';
import { headingSeen, watchHeading } from './first-screen.ts';
import { panel } from './panels.ts';
import { turnSwitchOn } from './switch-on.ts';

const HERE = dirname(fileURLToPath(import.meta.url));
const FIXTURE = join(HERE, '../data/fixtures/asteroids.csv');

// ------------------------------------------------------------- arguments

const SCENARIOS = ['kept', 'unbuilt', 'lost', 'retried', 'caps', 'tabs', 'other', 'link', 'outside', 'cases', 'remote', 'rest', 'phone'] as const;
type Scenario = (typeof SCENARIOS)[number];
const flag = (name: string): string | undefined => {
  const at = process.argv.findIndex((arg) => arg === `--${name}` || arg.startsWith(`--${name}=`));
  if (at < 0) return undefined;
  const arg = process.argv[at]!;
  return arg.includes('=') ? arg.slice(arg.indexOf('=') + 1) : process.argv[at + 1];
};
const known = new Set(['--only', '--browsers']);
const stray = process.argv.slice(2).filter((arg) => arg.startsWith('-') && !known.has(arg.split('=')[0]!));
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only ${SCENARIOS.join(',')}] [--browsers chromium,firefox,webkit]`);
  process.exit(2);
}
const only = flag('only')?.split(',').filter(Boolean) ?? [...SCENARIOS];
const browsers = flag('browsers')?.split(',').filter(Boolean) ?? ['chromium', 'firefox', 'webkit'];
const badScenario = only.filter((name) => !(SCENARIOS as readonly string[]).includes(name));
const badBrowser = browsers.filter((name) => !['chromium', 'firefox', 'webkit'].includes(name));
if (badScenario.length || badBrowser.length) {
  console.error(`--only takes ${SCENARIOS.join(', ')}; --browsers takes chromium, firefox, webkit; got ${[...badScenario, ...badBrowser].join(', ')}`);
  process.exit(2);
}

const base = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
const ORIGIN = base.origin;
/** The page with the probes and each frame's drawn cells. */
const PAGE = (() => {
  const url = new URL(base.href);
  url.searchParams.set('bench', '');
  url.searchParams.set('cells', '');
  return url.href.replace(/=(&|$)/g, '$1');
})();
/** Against the dev server, Vite's own requests start whenever it likes. */
const RELEASE = base.port !== '5173';
const TIMEOUT = 60_000;
const STEP = 15_000;
const SAMPLE = 'gcat.parquet';
const SAMPLE_KEY = 'tycho:views:sample:gcat.parquet';
/** `crate/src/written/address.rs`' `LINK_MOST`. */
const LINK_MOST = 2_000;

// ------------------------------------------------------------- the files

const scratch = mkdtempSync(join(tmpdir(), 'tycho-kept-'));
let made = 0;
/** A CSV of `header` and `rows` written under `name` to a folder of its
 *  own in the scratch directory, so two files can share a name. */
function csv(name: string, header: string[], rows: (string | number | boolean)[][]): string {
  const dir = join(scratch, `f${String(++made).padStart(3, '0')}`);
  mkdirSync(dir, { recursive: true });
  const path = join(dir, name);
  writeFileSync(path, [header.join(','), ...rows.map((row) => row.join(','))].join('\n') + '\n');
  return path;
}
/** `count` orders: an id, a customer, an amount, a city, a flag, a code
 *  that starts with a zero (read as numbers unless corrected). */
const CITIES = ['Lisbon', 'Osaka', 'Quito', 'Tromso', 'Accra'];
const orderRows = (count: number) =>
  Array.from({ length: count }, (_, i) => [i + 1, `Customer ${String.fromCharCode(65 + (i % 26))}${i}`, ((i * 37) % 200) + 0.5, CITIES[i % CITIES.length]!, i % 3 === 0, `0${(i * 7) % 90 + 10}`]);
const ORDER_COLUMNS = ['id', 'customer', 'amount', 'city', 'flag', 'code'];

// ------------------------------------------------------------- the page's rig

/** How a context's storage is given to the page. */
type StoreRig = 'ok' | 'null' | 'private';

/** The init script every page runs: the clipboard's write kept or refused,
 *  `navigator.storage.persist` counted (never to be called), and
 *  `localStorage` given as the context's rig says (null, or refusing every
 *  write as a private window with no quota does), or refusing writes while
 *  `__xRefuseWrites` is set. */
function instrument(storage: StoreRig): void {
  const g = globalThis as unknown as Rigged;
  // `?bench`'s bridge, wrapped as it's set: `__xIndex` fails a filter's
  // index, or holds it until it's canceled; `__xCopy` fails a sort's copy,
  // at once or after longer than a change waits to be written.
  let bridge: Rigged['__tychoBridge'];
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: NonNullable<Rigged['__tychoBridge']>) {
      const { query, cancel } = given;
      const held = new Map<number, (why: Error) => void>();
      given.query = (sql, id, ...rest) => {
        if (g.__xIndex && /^CREATE TABLE \S+ AS SELECT __seiza_row FROM /.test(sql)) {
          if (g.__xIndex === 'fail') return Promise.reject(new Error('Out of Memory Error: failed by the check'));
          return new Promise((_, reject) => held.set(id, reject));
        }
        if (g.__xCopy && /^CREATE TABLE \S+ AS SELECT \* FROM [\s\S]* ORDER BY /.test(sql)) {
          const why = new Error('Out of Memory Error: failed by the check');
          if (g.__xCopy === 'fail') return Promise.reject(why);
          // wait: fixed, a copy that builds past the write's 400 ms, then fails
          return new Promise((_, reject) => setTimeout(() => reject(why), 1500));
        }
        return query.call(given, sql, id, ...rest);
      };
      given.cancel = (id) => {
        held.get(id)?.(new Error('INTERRUPT Error: Interrupted!'));
        held.delete(id);
        return cancel.call(given, id);
      };
      bridge = given;
    },
  });
  g.__xClip = [];
  g.__xClipRefuse = false;
  g.__xRefuseWrites = false;
  const write = (text: string) => {
    if (g.__xClipRefuse) return Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError'));
    g.__xClip!.push(text);
    return Promise.resolve();
  };
  if (navigator.clipboard) navigator.clipboard.writeText = write;
  else Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: write } });
  // Counted in Node (`Run.context`'s binding), so a call before a reload
  // or a close is never lost with its document.
  const persist = () => {
    void (globalThis as unknown as { __xPersisted?: () => Promise<void> }).__xPersisted?.();
    return Promise.resolve(false);
  };
  if (typeof StorageManager !== 'undefined') StorageManager.prototype.persist = persist;
  if (storage === 'null') {
    Object.defineProperty(globalThis, 'localStorage', { configurable: true, get: () => null });
    return;
  }
  const setItem = Storage.prototype.setItem;
  Storage.prototype.setItem = function (key: string, value: string) {
    if (storage === 'private' || g.__xRefuseWrites) throw new DOMException('The quota has been exceeded.', 'QuotaExceededError');
    return setItem.call(this, key, value);
  };
}

interface ViewProbe {
  id: number;
  name: string;
  current: boolean;
  reading: boolean;
}
interface DrawnCell {
  row: number;
  column: number;
  exact: string | null;
}
interface ViewState {
  source: { kind: string; name: string; rows?: number; read?: unknown };
  columns: { name: string; type: string; hidden?: boolean; width?: number }[];
  filters?: unknown[];
  sort?: unknown;
  of?: unknown;
}
type Rigged = {
  __xClip?: string[];
  __xClipRefuse?: boolean;
  __xRefuseWrites?: boolean;
  __tychoView?: ViewState | null;
  __tychoViews?: { views: ViewProbe[]; tasks: unknown[]; current: number };
  __tychoWorkbench?: { state?: string; status?: string | null; name?: string | null; engine?: string; recovery?: string };
  __tychoTable?: { rows: number; first: number; end: number; pending: number };
  __tychoTableLayout?: { columns: { name: string; width: number; hidden?: boolean }[] };
  __tychoCells?: DrawnCell[];
  __tychoCommand?: (text: string) => number;
  __tychoStopEngine?: () => void;
  __tychoBridge?: { query: (sql: string, id: number, ...rest: unknown[]) => Promise<unknown>; cancel: (id: number) => unknown };
  __xIndex?: 'fail' | 'hold' | null;
  __xCopy?: 'fail' | 'late' | null;
};

// ------------------------------------------------------------- outcomes

interface Outcome {
  browser: string;
  scenario: string;
  what: string;
  ok: boolean;
  detail: string;
}
const outcomes: Outcome[] = [];
type Check = (what: string, ok: boolean, detail?: unknown) => void;
const detail = (value: unknown) => (typeof value === 'string' ? value : JSON.stringify(value) ?? String(value)).replace(/\s+/g, ' ').slice(0, 400);

/** A scenario's run: its browser, its contexts (closed at its end), what
 *  every page of them heard, and its checks. */
class Run {
  readonly contexts: BrowserContext[] = [];
  readonly errors: string[] = [];
  readonly away: string[] = [];
  readonly downloads: string[] = [];
  readonly pages: Page[] = [];
  /** Requests outside the first-paint set that started before the first
   *  frame (Chromium, a release build). */
  readonly early: string[] = [];
  /** Calls of `navigator.storage.persist`, from every document. */
  persisted = 0;
  readonly browser: Browser;
  readonly name: string;
  readonly scenario: Scenario;
  constructor(browser: Browser, name: string, scenario: Scenario) {
    this.browser = browser;
    this.name = name;
    this.scenario = scenario;
  }
  check: Check = (what, ok, more = '') => {
    outcomes.push({ browser: this.name, scenario: this.scenario, what, ok, detail: detail(more) });
  };
  /** A context of the run: a first visit, wide unless `phone`. */
  async context(options: { phone?: boolean; storage?: StoreRig } = {}): Promise<BrowserContext> {
    const context = await this.browser.newContext(
      options.phone ? { viewport: { width: 390, height: 760 }, hasTouch: true, isMobile: this.name === 'chromium' } : { viewport: { width: 1440, height: 900 } },
    );
    await context.exposeBinding('__xPersisted', () => {
      this.persisted += 1;
    });
    await context.addInitScript(instrument, options.storage ?? 'ok');
    context.on('request', (request) => {
      const url = request.url();
      if (!url.startsWith(ORIGIN) && !url.startsWith(HOST) && !/^(data|blob):/.test(url)) this.away.push(url);
      if (url.startsWith(HOST) && this.scenario !== 'remote') this.away.push(url);
    });
    this.contexts.push(context);
    return context;
  }
  /** A page of `context` at `at` (the page itself by default), its errors
   *  and downloads heard, the engine locked. */
  async page(context: BrowserContext, at = PAGE): Promise<Page> {
    const page = await context.newPage();
    this.watch(page);
    await page.goto(at);
    await ready(page);
    if (RELEASE && this.name === 'chromium') await this.heardEarly(page);
    return page;
  }
  /** What the page asked before its first frame but its first-paint set
   *  (its resource timing, as `smoke.ts` reads it). */
  async heardEarly(page: Page): Promise<void> {
    const { frame, resources } = await page.evaluate(() => ({
      frame: performance.getEntriesByName('gpui:first-frame', 'mark')[0]?.startTime ?? 0,
      resources: performance.getEntriesByType('resource').map((entry) => ({ url: entry.name, at: entry.startTime })),
    }));
    for (const r of resources) if (!/^(data|blob):/.test(r.url) && !firstPaintRequest(r.url) && r.at < frame) this.early.push(`${new URL(r.url).pathname} at ${r.at.toFixed(0)} ms (first frame ${frame.toFixed(0)} ms)`);
  }
  watch(page: Page): void {
    this.pages.push(page);
    page.on('pageerror', (error) => this.errors.push(`${error.message} (uncaught at ${page.url().replace(ORIGIN, '').slice(0, 60)}: ${(error.stack ?? '').split('\n').slice(0, 3).join(' / ').replace(new RegExp(ORIGIN, 'g'), '').slice(0, 200)})`));
    page.on('console', (message) => {
      if (message.type() === 'error') this.errors.push(`${message.text()} (at ${page.url().replace(ORIGIN, '').slice(0, 60)}${message.location().url ? `, from ${message.location().url.replace(ORIGIN, '').slice(0, 60)}:${message.location().lineNumber}` : ''})`);
    });
    page.on('download', (download) => this.downloads.push(download.suggestedFilename()));
  }
  async close(): Promise<void> {
    this.check('navigator.storage.persist never called', this.persisted === 0, `${this.persisted} calls`);
    this.check('no request left the origin', this.away.length === 0, this.away.slice(0, 3).join(', '));
    if (RELEASE && this.name === 'chromium') this.check('no request before the first frame but the page\'s own', this.early.length === 0, this.early.slice(0, 3).join(', '));
    this.check('no download started', this.downloads.length === 0, this.downloads.join(', '));
    // WebKit, leaving a page while DuckDB reads a file (`trust.ts`' note).
    const errors = this.errors.filter((error) => !(this.name === 'webkit' && /due to access control checks|NotReadableError/.test(error)));
    for (const error of errors) this.check('no console error', false, error);
    for (const context of this.contexts) await context.close().catch(() => {});
  }
}

// ------------------------------------------------------------- waiting

/** `read` until `test` holds, or a failure naming `what` and the last read. */
async function until<T>(what: string, read: () => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  let value = await read();
  while (!test(value)) {
    if (Date.now() > end) throw new Error(`${what}: not by ${timeout / 1000} s (last: ${detail(value)})`);
    // wait: poll
    await new Promise((resolve) => setTimeout(resolve, 50));
    value = await read();
  }
  return value;
}

const ready = (page: Page) =>
  waitMark(page, 'tycho:engine-locked', 0, TIMEOUT).catch((error: Error) => {
    throw new Error(`the engine never locked at ${page.url().slice(0, 80)}: ${error.message.split('\n')[0]}`);
  });
const view = (page: Page) => page.evaluate(() => (globalThis as Rigged).__tychoView ?? null);
const views = (page: Page) => page.evaluate(() => (globalThis as Rigged).__tychoViews?.views ?? []);
const names = async (page: Page) => (await views(page)).map((v) => v.name);
const front = async (page: Page) => (await views(page)).find((v) => v.current)?.name ?? null;
const text = async (page: Page, selector: string) => ((await page.locator(selector).first().textContent({ timeout: 2000 }).catch(() => null)) ?? '').replace(/\s+/g, ' ').trim();

/** Nothing builds, counts, or reads: the table drawn at rest. */
async function idle(page: Page): Promise<void> {
  await until(
    'the page at rest',
    () =>
      page.evaluate(() => {
        const g = globalThis as Rigged;
        const count = document.querySelector('[data-count]')?.textContent ?? '';
        return {
          tasks: g.__tychoViews?.tasks.length ?? 0,
          reading: (g.__tychoViews?.views ?? []).some((v) => v.reading),
          busy: /Counting|Filtering|Sorting|Reading/.test(count + (g.__tychoWorkbench?.status ?? '')),
          pending: g.__tychoTable?.pending ?? 0,
          cells: (g.__tychoCells ?? []).length,
          rows: g.__tychoTable?.rows ?? -1,
          front: (g.__tychoViews?.views ?? []).find((v) => v.current)?.name ?? null,
        };
      }),
    (at) => at.tasks === 0 && !at.reading && !at.busy && at.pending === 0 && (at.cells > 0 || (at.rows === 0 && at.cells === 0 && at.front !== null)),
    TIMEOUT,
  );
}

/** A command sent as typed in the bar, then the page at rest. */
async function command(page: Page, line: string): Promise<void> {
  const since = await page.evaluate(() => performance.now());
  const before = await page.evaluate(() => [document.querySelectorAll('#log li[data-entry]').length, document.querySelector('[data-notice]')?.textContent ?? '', document.body.innerText.length] as const);
  await page.evaluate((line) => (globalThis as Rigged).__tychoCommand!(line), line);
  // Taken: an entry in the log, or a notice or an answer said (the page
  // can be at rest before the command starts).
  await until(
    `"${line}" taken`,
    () => page.evaluate(() => [document.querySelectorAll('#log li[data-entry]').length, document.querySelector('[data-notice]')?.textContent ?? '', document.body.innerText.length] as const),
    ([count, said, length]) => count > before[0] || said !== before[1] || (count === before[0] && length !== before[2]),
  );
  // A CSV read again is done once its entry says so (its end's mark is
  // set only where the published state changed between frames).
  if (/^read /.test(line)) await until(`"${line}" read again`, () => lastEntry(page), (e) => e.text.startsWith(line) && /Read again/.test(e.text), TIMEOUT);
  // A sort's rows are drawn once the table takes it (after its copy).
  if (/^sort \S/.test(line))
    await waitMark(page, 'tycho:sorted', since, STEP).catch(async () => {
      throw new Error(`"${line}" was never sorted: ${detail(await page.evaluate(() => [(globalThis as Rigged).__tychoView?.sort, (globalThis as Rigged).__tychoView?.filters, document.querySelector('[data-notice]')?.textContent]))} ${detail((await entries(page)).slice(-3))}`);
    });
  await idle(page);
}

async function openSample(page: Page): Promise<void> {
  await page.click('#first [data-action=sample]');
  await until('the sample open', () => view(page), (v) => v?.source.name === SAMPLE, TIMEOUT);
  await idle(page);
}

/** A file dropped on the page as a visitor drops one, open once its name
 *  is the view's source's and the page is at rest. */
async function drop(page: Page, path: string, settle = true): Promise<void> {
  const name = path.split('/').at(-1)!;
  const input = await page.evaluateHandle(() => {
    const input = document.createElement('input');
    input.type = 'file';
    input.hidden = true;
    document.body.append(input);
    return input;
  });
  await input.asElement()!.setInputFiles(path);
  await page.evaluate((input) => {
    const transfer = new DataTransfer();
    transfer.items.add((input as HTMLInputElement).files![0]!);
    const target = document.querySelector('#table-slot canvas') ?? document.body;
    for (const type of ['dragenter', 'dragover', 'drop']) target.dispatchEvent(new DragEvent(type, { dataTransfer: transfer, bubbles: true, cancelable: true, clientX: 720, clientY: 450 }));
    (input as HTMLInputElement).remove();
  }, input);
  if (!settle) return;
  await until(`${name} open`, () => view(page), (v) => v?.source.name === name, TIMEOUT);
  await idle(page);
}

/** What the page's `localStorage` holds under Tycho's prefix, read from
 *  the page ({} where it has none). */
const stored = (page: Page) =>
  page.evaluate(() => {
    const out: Record<string, string> = {};
    const storage = globalThis.localStorage;
    if (!storage) return out;
    for (let at = 0; at < storage.length; at++) {
      const key = storage.key(at)!;
      if (key.startsWith('tycho:')) out[key] = storage.getItem(key)!;
    }
    return out;
  });
const storedViews = async (page: Page) => Object.keys(await stored(page)).filter((key) => key.startsWith('tycho:views:'));
interface EntryView {
  name?: string;
  id: string;
  filters?: { column: string; value?: unknown }[];
  sort?: unknown;
}
interface Entry {
  name: string;
  front?: string;
  views: EntryView[];
  closed?: unknown[];
}
async function entry(page: Page, key = SAMPLE_KEY): Promise<Entry | null> {
  const text = (await stored(page))[key];
  return text ? (JSON.parse(text) as Entry) : null;
}

// ------------------------------------------------------------- the page's parts

const LIST = 'section[aria-label=Views]';

/** The keep row's switch (the panel's at a wide page). */
async function keepSwitch(page: Page): Promise<{ on: boolean; disabled: boolean; head: string; size: string }> {
  const row = page.locator('[data-keep]').first();
  await row.waitFor({ timeout: STEP });
  return {
    on: (await row.locator('[data-keep-switch]').getAttribute('aria-checked')) === 'true',
    disabled: (await row.locator('[data-keep-switch]').getAttribute('aria-disabled')) === 'true' || (await row.locator('[data-keep-switch]').isDisabled()),
    head: ((await row.locator(':scope > div > :first-child').textContent()) ?? '').trim(),
    size: ((await row.locator('[data-keep-size]').textContent()) ?? '').trim(),
  };
}
/** The switch pressed until it is `on`. */
async function keep(page: Page, on: boolean): Promise<void> {
  if ((await keepSwitch(page)).on === on) return;
  await page.locator('[data-keep] [data-keep-switch]').first().click();
  await until(`the switch ${on ? 'on' : 'off'}`, () => keepSwitch(page), (s) => s.on === on);
}
/** The note under the keep row, opened. */
async function keepNote(page: Page): Promise<string> {
  if (!(await page.locator('[data-keep-note]').first().isVisible().catch(() => false))) await page.locator('[data-keep] [data-keep-words]').first().click();
  const note = await until('the keep note', () => text(page, '[data-keep-note]'), (t) => t.length > 0);
  await page.keyboard.press('Escape');
  return note;
}
const news = (page: Page) => text(page, '[data-kept-news]');
/** The kept views' live region once it says something matching `test`. */
const heard = (page: Page, test: RegExp, what = 'the live region') => until(what, () => news(page), (t) => test.test(t)).catch((error: Error) => error.message);

/** The log's last entry: its text and origin. */
async function lastEntry(page: Page): Promise<{ text: string; origin: string }> {
  return page.evaluate(() => {
    const last = [...document.querySelectorAll<HTMLElement>('#log li[data-entry]')].at(-1);
    return { text: (last?.textContent ?? '').replace(/\s+/g, ' ').trim(), origin: last?.dataset.origin ?? '' };
  });
}
const entryWith = (page: Page, test: RegExp) => until('the log entry', () => lastEntry(page), (e) => test.test(e.text)).catch(async () => lastEntry(page));
const entries = (page: Page) => page.evaluate(() => [...document.querySelectorAll<HTMLElement>('#log li[data-entry]')].map((li) => ({ text: (li.textContent ?? '').replace(/\s+/g, ' ').trim(), origin: li.dataset.origin ?? '' })));

/** View `name` shown, by its row in the panel's list. */
async function show(page: Page, name: string): Promise<void> {
  const target = (await views(page)).find((v) => v.name === name);
  if (!target) throw new Error(`no view "${name}" in ${(await names(page)).join(', ')}`);
  if (!target.current) {
    await page.evaluate(() => delete (globalThis as Rigged).__tychoCells);
    await page.click(`${LIST} li[data-view="${target.id}"] [data-view-name]`);
    await until(`"${name}" shown`, () => front(page), (f) => f === name);
  }
  await idle(page);
}

/** A row's menu's `item` pressed, for view `name`. */
async function rowMenu(page: Page, name: string, item: string): Promise<void> {
  const target = (await views(page)).find((v) => v.name === name)!;
  await page.waitForSelector('[data-row-menu]', { state: 'detached', timeout: STEP });
  await page.hover(`#views li[data-view="${target.id}"]`);
  // WebKit can take a press before its hover lands: two frames first
  // (`.claude/rules/perf-harness.md`, "What every app's scripts meet").
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await page.click(`#views li[data-view="${target.id}"] [data-view-menu]`);
  await page.waitForSelector('[data-row-menu][data-open]', { timeout: STEP });
  await page.locator('[data-row-menu] [role=menuitem]', { hasText: item }).click();
}
async function rename(page: Page, from: string, to: string): Promise<void> {
  await rowMenu(page, from, 'Rename');
  const field = page.locator('#views input[aria-label^="Rename "]');
  await field.fill(to);
  await field.press('Enter');
  await until(`"${from}" renamed`, () => names(page), (n) => n.includes(to));
}
/** New view's menu's `item` (by its place: Group or pivot…, Find
 *  duplicates…, Duplicate, New view of all rows). */
async function newView(page: Page, item: number): Promise<void> {
  const count = (await views(page)).length;
  await page.click(`${LIST} [data-new-view]`);
  await page.locator('[data-plus-menu] [role=menuitem]').nth(item).click();
  await until('a new view', () => views(page), (v) => v.length === count + 1);
  await idle(page);
}

/** What a view is, as the check compares it across visits: its state
 *  (but its row count, which a grouping publishes once built), its first
 *  rows as drawn, and its columns' widths. */
interface Shot {
  state: string;
  cells: string;
  widths: string;
}
async function shot(page: Page): Promise<Shot> {
  await idle(page);
  // The drawn cells and the layout are the shown view's once both name its
  // columns (a frame of the last view's can land after the switch).
  await until(
    "the shown view's cells drawn",
    () =>
      page.evaluate(() => {
        const g = globalThis as Rigged;
        const want = (g.__tychoView?.columns ?? []).filter((c) => !c.hidden).map((c) => c.name);
        const laid = (g.__tychoTableLayout?.columns ?? []).filter((c) => !c.hidden).map((c) => c.name);
        const widest = Math.max(-1, ...(g.__tychoCells ?? []).map((c) => c.column));
        // A sorted view of the file's rows draws them sorted once the table
        // takes the sort (a view brought back builds its copy as shown).
        const sorted = !g.__tychoView?.sort || !!g.__tychoView?.of || !!(g.__tychoTable as { sort?: unknown } | undefined)?.sort;
        return { want: want.join(','), laid: laid.join(','), widest, count: want.length, rows: g.__tychoTable?.rows ?? 0, sorted };
      }),
    (at) => at.want === at.laid && at.widest < at.count && (at.widest >= 0 || at.rows === 0) && at.sorted,
  );
  await idle(page);
  return page.evaluate(() => {
    const g = globalThis as Rigged;
    const state = structuredClone(g.__tychoView!) as ViewState;
    delete state.source.rows;
    const top = g.__tychoTable?.first ?? 0;
    const cells = (g.__tychoCells ?? [])
      .filter((cell) => cell.row >= top && cell.row < top + 8)
      .map((cell) => `${cell.row}:${cell.column}:${cell.exact ?? '∅'}`)
      .sort()
      .join('|');
    const widths = (g.__tychoTableLayout?.columns ?? [])
      .filter((column) => !column.hidden)
      .map((column) => `${column.name}=${Math.round(column.width)}`)
      .join(',');
    return { state: JSON.stringify(state), cells, widths };
  });
}
/** Two shots' first rows alike: every cell both drew the same, and each
 *  drew its rows' first column (a narrower table draws fewer columns). */
function sameCells(a: Shot, b: Shot): boolean {
  const read = (cells: string) => new Map(cells.split('|').filter(Boolean).map((cell) => [cell.split(':', 2).join(':'), cell.split(':').slice(2).join(':')]));
  const x = read(a.cells);
  const y = read(b.cells);
  const firsts = (m: Map<string, string>) => [...m.keys()].filter((key) => key.endsWith(':0')).sort().join(',');
  if (firsts(x) !== firsts(y)) return false;
  return [...x].every(([key, value]) => !y.has(key) || y.get(key) === value);
}

/** Every value the shown view draws in its first rows. */
const drawn = (page: Page) => page.evaluate(() => [...new Set(((globalThis as Rigged).__tychoCells ?? []).map((cell) => cell.exact).filter((v): v is string => !!v))]);

/** Share's menu open, after any earlier one's close has ended. */
async function shareOpen(page: Page): Promise<void> {
  if (await page.locator('#share [data-share=link]').isVisible().catch(() => false)) return;
  await page.waitForSelector('#share [data-share=link]', { state: 'detached', timeout: STEP }).catch(() => {});
  await page.click('[data-share-open]');
  await page.waitForSelector('#share [data-share=link]', { state: 'visible', timeout: STEP });
}

/** Share's Copy link pressed: the text the clipboard took, and the line. */
async function copyLink(page: Page): Promise<{ link: string | null; line: string }> {
  const before = await page.evaluate(() => (globalThis as Rigged).__xClip!.length);
  await shareOpen(page);
  await page.click('#share [data-share=link]');
  const line = await until(
    "Copy link's line",
    () => text(page, '#share [data-share=link] [data-share-line]'),
    (t) => /^(Link copied|The browser refused|This view is too large)/.test(t),
  ).catch(() => text(page, '#share [data-share=link] [data-share-line]'));
  const clip = await page.evaluate(() => (globalThis as Rigged).__xClip!);
  await page.keyboard.press('Escape');
  return { link: clip.length > before ? clip.at(-1)! : null, line };
}

/** A link's view, read in Node as the crate reads it. */
function unpack(link: string): Record<string, unknown> | null {
  const at = link.indexOf('#view=');
  if (at < 0) return null;
  const body = link.slice(at + '#view='.length);
  if (body[0] !== 'a') return null;
  const bytes = Buffer.from(body.slice(1).replace(/-/g, '+').replace(/_/g, '/'), 'base64');
  return JSON.parse(inflateSync(bytes).toString('utf8')) as Record<string, unknown>;
}
/** A view's text packed as the crate packs a link (`#view=a` + base64url
 *  of zlib's stream), or with another letter. */
const pack = (text: string, letter = 'a') => `#view=${letter}${deflateSync(Buffer.from(text, 'utf8'), { level: 9 }).toString('base64url')}`;

/** The tables DuckDB holds, counted through the bridge (`builds.ts`'
 *  `read`: the value out of an `error()`'s message). */
async function tables(page: Page): Promise<number> {
  const message = await page.evaluate(
    (sql) =>
      (globalThis as Rigged).__tychoBridge!.query(sql, 990_001 + Math.floor(Math.random() * 1000)).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    "SELECT error('tycho-read:' || (SELECT count(*) FROM duckdb_tables())::VARCHAR || ':tycho-end')",
  );
  const value = message?.match(/tycho-read:(\d+):tycho-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't count the tables: ${message}`);
  return Number(value);
}

// ------------------------------------------------------------- kept

/** The pivot filtered and sorted by one of its values' columns. */
const SPREAD = 'Eccentric';
const SPREAD_FILTER = 'filter "Highly elliptical" > 100';
const SPREAD_SORT = 'sort "Highly elliptical" desc';
/** The groups `group country across orbit` makes of the sample. */
const ALL_COUNTRIES = 123;
/** The pivot's rows drawn in its sort's order: a sort is held half a second
 *  before its task is listed, so a page at rest may still draw the count's. */
const spreadSorted = (page: Page) =>
  until(
    `"${SPREAD}" drawn sorted`,
    () =>
      page.evaluate(() => {
        const g = globalThis as Rigged;
        const at = (g.__tychoView?.columns ?? []).findIndex((c) => c.name === 'Highly elliptical');
        const cells = (g.__tychoCells ?? []).filter((c) => c.column === at).sort((a, b) => a.row - b.row);
        return cells.map((c) => Number((c.exact ?? '').replace(/,/g, '')));
      }),
    (drawn) => drawn.length > 2 && drawn.every((value, at) => at === 0 || value <= drawn[at - 1]!),
  );
/** The rows the shown table draws from. */
const groups = (page: Page): Promise<number> => page.evaluate(() => (globalThis as Rigged).__tychoTable?.rows ?? 0);

async function kept(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context();
  let page = await run.page(context);
  await openSample(page);
  check('nothing in the browser before the switch', (await page.evaluate(() => localStorage.length)) === 0 && (await keepSwitch(page)).on === false, await stored(page));

  await keep(page, true);
  check('the switch on says the file is kept', /gcat\.parquet's view is kept on this device\./.test(await heard(page, /kept on this device/)), await news(page));

  // A view of every kind beside All rows.
  await command(page, 'group orbit count');
  await show(page, 'All rows');
  await command(page, 'group country across orbit');
  // A pivot filtered and sorted by a value's column, which are known only
  // once its values are read again.
  await show(page, 'All rows');
  await command(page, 'group country across orbit');
  await rename(page, (await front(page))!, SPREAD);
  await command(page, SPREAD_FILTER);
  await command(page, SPREAD_SORT);
  await show(page, 'All rows');
  await command(page, 'duplicates owner');
  await show(page, 'All rows');
  await newView(page, 2);
  const copy = (await front(page))!;
  await rename(page, copy, 'Payloads, kept');
  await command(page, 'filter object_type = Payload');
  await command(page, 'hide cospar, launch_tag');
  await show(page, 'All rows');
  await command(page, 'filter orbit = "Medium Earth"');
  await command(page, 'sort launch_date desc');
  await show(page, 'Payloads, kept');
  const order = await names(page);
  const first: Record<string, Shot> = {};
  const values = new Set<string>();
  for (const name of order) {
    await show(page, name);
    if (name === SPREAD) await spreadSorted(page);
    first[name] = await shot(page);
    for (const value of await drawn(page)) values.add(value);
  }
  await show(page, 'Payloads, kept');
  const written = await until('every view stored', () => entry(page).then((e) => ({ names: e?.views.map((v) => v.name), page: order, e })), (at) => at.e?.views.length === order.length).then((at) => at.e);
  check('every view stored, in its order', written!.views.map((v) => v.name ?? 'All rows').join(', ') === order.join(', '), written!.views.map((v) => v.name ?? 'All rows'));

  // No value drawn is stored but a filter's own, and the pivot's column its
  // filter and its sort name, which is a value of the file's.
  const storedText = (await stored(page))[SAMPLE_KEY]!;
  const filtered = new Set(written!.views.flatMap((v) => (v.filters ?? []).flatMap((f) => [String(f.value), f.column])));
  const columns = new Set(JSON.parse(first['All rows']!.state).columns.map((c: { name: string }) => c.name));
  const leaked = [...values].filter((value) => /[A-Za-z]/.test(value) && value.length >= 3 && !filtered.has(value) && !columns.has(value) && !order.includes(value) && storedText.includes(JSON.stringify(value)));
  check("the stored bytes hold no value of the file's but the filters' own", leaked.length === 0 && values.size > 50, `${values.size} values drawn; stored: ${leaked.slice(0, 5).join(', ')}`);

  // The tab reloaded: the first screen's row, its press, each view back.
  await page.reload();
  await ready(page);
  const row = await until('the kept row', () => text(page, `[data-kept-file="${SAMPLE_KEY}"]`), (t) => t.length > 0);
  check('the first screen lists the file', new RegExp(`^gcat\\.parquet ?${order.length} views · opened today`).test(row), row);
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await until('the views back', () => views(page), (v) => v.length === order.length, TIMEOUT);
  await idle(page);
  check('each view back in its place, the one in front in front', (await names(page)).join(', ') === order.join(', ') && (await front(page)) === 'Payloads, kept', { names: await names(page), front: await front(page) });
  check('the live region says they came back', new RegExp(`${order.length} views brought back from this device`).test(await heard(page, /brought back/)), await news(page));
  const back = await entryWith(page, /brought back from this device/);
  check("one log entry, the device's origin", back.origin === 'device' && new RegExp(`${order.length} views brought back from this device`).test(back.text), back);
  for (const name of order) {
    await show(page, name);
    if (name === SPREAD) await spreadSorted(page).catch(() => null);
    const again = await shot(page);
    const was = first[name]!;
    check(`"${name}" back as it was`, again.state === was.state && again.cells === was.cells && again.widths === was.widths, {
      state: again.state === was.state ? 'same' : `${was.state} → ${again.state}`,
      cells: again.cells === was.cells ? 'same' : `${was.cells.slice(0, 120)} → ${again.cells.slice(0, 120)}`,
      widths: again.widths === was.widths ? 'same' : `${was.widths} → ${again.widths}`,
    });
  }
  // The pivot's rows are its filter's, and its opening holds both: a filter
  // cleared, `undo` asks them again.
  await show(page, SPREAD);
  // Waited for: the probe is the last view's until this one's table is drawn.
  const kept = await until("the pivot's groups", () => groups(page), (n) => n > 0 && n < ALL_COUNTRIES).catch(() => groups(page));
  check("the pivot's filter on a value keeps its groups, fewer than all", kept > 0 && kept < ALL_COUNTRIES, kept);
  await command(page, 'clear filters');
  const cleared = await until('every group', () => groups(page), (n) => n === ALL_COUNTRIES).catch(() => groups(page));
  await page.evaluate(() => (globalThis as Rigged).__tychoCommand!('undo'));
  const again = await until("the opening's groups", () => groups(page), (n) => n === kept).catch(() => groups(page));
  await spreadSorted(page).catch(() => null);
  const opening = await shot(page);
  check('`undo` to its opening keeps its filter and its sort', cleared === ALL_COUNTRIES && again === kept && opening.state === first[SPREAD]!.state && opening.cells === first[SPREAD]!.cells, { cleared, again, kept, state: opening.state === first[SPREAD]!.state ? 'same' : opening.state });
  await show(page, 'Payloads, kept');
  await page.evaluate(() => (globalThis as Rigged).__tychoCommand!('undo'));
  const undone = await until('undo answered', () => page.evaluate(() => document.body.innerText), (t) => /Nothing to undo/.test(t)).then(
    () => 'Nothing to undo.',
    () => 'not said',
  );
  check('undo in a view brought back: nothing to undo', undone === 'Nothing to undo.' && (await view(page))!.filters?.length === 1, undone);
  await page.keyboard.press('Escape');

  // A view changed and the tab closed at once: the change is there on return.
  await command(page, 'sort name');
  await until('the sort by name', () => view(page), (v) => /"name"/.test(JSON.stringify(v?.sort ?? null)));
  const sorted = JSON.stringify((await view(page))!.sort ?? null);
  await page.close({ runBeforeUnload: true });
  page = await run.page(context);
  await until('the kept row', () => text(page, `[data-kept-file="${SAMPLE_KEY}"]`), (t) => t.length > 0);
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await until('the views back', () => views(page), (v) => v.length === order.length, TIMEOUT);
  await show(page, 'Payloads, kept');
  const returned = JSON.stringify((await view(page))!.sort ?? null);
  check('a change made as the tab closed is there on return', /"name"/.test(sorted) && returned === sorted, `${sorted} → ${returned}`);

  // Links of pivots over ones brought back and not shown yet, so their
  // values aren't read: one filtered by a value where the open one isn't
  // opens beside it with its own rows, and one written as an open one is
  // switches to it.
  const linked = (view: Record<string, unknown>, more: Record<string, unknown>) => {
    const { id: _id, at: _at, by: _by, renamed: _renamed, of_values: _values, ...rest } = view;
    return pack(JSON.stringify({ ...rest, ...more }));
  };
  const stands = (await entry(page))!.views as unknown as Record<string, unknown>[];
  const named = (name: string) => stands.find((v) => v.name === name)!;
  await paste(page, linked(named('by country across orbit'), { name: 'Linked', filters: named(SPREAD).filters }));
  await take(page, 'Linked');
  await until('"Linked" in front', () => front(page), (f) => f === 'Linked', TIMEOUT).catch(() => null);
  const own = await until("the link's groups", () => groups(page), (n) => n === kept).catch(() => groups(page));
  check("a link's pivot filtered by a value, over the same pivot unfiltered and unread: opened with its own rows", (await front(page)) === 'Linked' && own === kept, { front: await front(page), rows: own, of: kept });
  await show(page, 'Payloads, kept');
  // Its filters and sort the same, its layout not.
  await paste(page, linked(named(SPREAD), { shade: undefined, order: undefined, pinned: undefined, columns: [{ name: 'country', width: 260 }] }));
  await take(page, SPREAD);
  await until(`"${SPREAD}" in front`, () => front(page), (f) => f === SPREAD, TIMEOUT).catch(() => null);
  const count = order.length + 1;
  check('a link asking what an open pivot does, unread, in another layout: switched to, none made', (await front(page)) === SPREAD && (await views(page)).length === count, { front: await front(page), views: await names(page) });

  // The switch off forgets; on again, then the row's Forget forgets.
  await keep(page, false);
  check('the switch off leaves nothing stored', (await until('the entry gone', () => storedViews(page), (k) => k.length === 0).catch(() => storedViews(page))).length === 0, await stored(page));
  await keep(page, true);
  await until('the entry back', () => storedViews(page), (k) => k.length === 1);
  await page.reload();
  await ready(page);
  await page.locator(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-forget]`).click();
  const ask = await text(page, `[data-kept-file="${SAMPLE_KEY}"]`);
  await page.locator(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-yes]`).click();
  await until('the row gone', () => page.locator('[data-kept-file]').count(), (n) => n === 0);
  check("the row's Forget, asked in its row, leaves nothing stored", new RegExp(`Forget gcat\\.parquet's ${count} views\\?`).test(ask) && (await storedViews(page)).length === 0, { ask, stored: await stored(page) });
}

// ------------------------------------------------------------- unbuilt

async function unbuilt(run: Run): Promise<void> {
  const { check } = run;
  const page = await run.page(await run.context());
  await openSample(page);
  await keep(page, true);
  await newView(page, 2);
  await rename(page, (await front(page))!, 'Payloads');
  await command(page, 'filter object_type = Payload');
  await until('the view stored', () => entry(page), (e) => !!e?.views.some((v) => v.name === 'Payloads' && v.filters?.length === 1));
  const reopen = async (index: 'fail' | 'hold' | null) => {
    await page.reload();
    await ready(page);
    await page.evaluate((index) => ((globalThis as Rigged).__xIndex = index), index);
    await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  };
  const stored = async () => !!(await entry(page))?.views.some((v) => v.name === 'Payloads' && v.filters?.length === 1);
  const gone = async (what: string) => {
    const left = await until('the view closed', () => names(page), (n) => n.length === 1 && n[0] === 'All rows', TIMEOUT).catch(() => names(page));
    const line = await until('it said still kept', () => notice(page), (t) => /still kept/.test(t)).catch(() => notice(page));
    // A write after it, so what's stored is this tab's word.
    await command(page, 'sort name');
    await until('the sort stored', () => entry(page), (e) => /"name"/.test(JSON.stringify(e?.views[0]?.sort ?? null)));
    await command(page, 'clear sort');
    await until('the sort gone', () => entry(page), (e) => !e?.views[0]?.sort);
    check(`a kept view ${what}: closed, said still kept, and still stored`, left.length === 1 && /The view "Payloads" is still kept/.test(line) && (await stored()), { left, line, stored: await stored() });
    return line;
  };

  await reopen('fail');
  const failed = await gone('whose index fails');
  check('…the failure said before it', /^Couldn't filter: /.test(failed), failed);

  await reopen('hold');
  // All rows is in front since it closed: shown, its index is held.
  const back = await until('the view back', () => views(page).then((all) => all.find((v) => v.name === 'Payloads')), (v) => !!v, TIMEOUT);
  await page.click(`${LIST} li[data-view="${back!.id}"] [data-view-name]`);
  await page.locator('[data-task-stop]').first().click({ timeout: TIMEOUT });
  await gone('stopped as it comes back');

  await reopen(null);
  await until('the view back', () => names(page), (n) => n.includes('Payloads'), TIMEOUT);
  await show(page, 'Payloads');
  await idle(page);
  check('…back at the next open, its filter in its rows', (await view(page))?.filters?.length === 1 && (await groups(page)) > 0, { names: await names(page), rows: await groups(page) });

  await rowMenu(page, 'Payloads', 'Close');
  const closed = await until('the close stored', stored, (there) => !there).catch(stored);
  check('closed by the visitor: gone from what is kept', !closed, await names(page));
}

// ------------------------------------------------------------- lost

async function lost(run: Run): Promise<void> {
  const { check } = run;
  const page = await run.page(await run.context());
  await openSample(page);
  await keep(page, true);
  await command(page, 'sort name');
  await newView(page, 3);
  await rename(page, (await front(page))!, 'Payloads');
  await command(page, 'filter object_type = Payload');
  await command(page, 'sort name desc');
  await show(page, 'All rows');
  const sortOf = (e: Entry | null, name = 'All rows') => JSON.stringify(e?.views.find((v) => (v.name ?? 'All rows') === name)?.sort ?? null);
  await until('both sorts stored', () => entry(page), (e) => /name/.test(sortOf(e)) && /name/.test(sortOf(e, 'Payloads')) && e?.front !== e?.views.find((v) => v.name === 'Payloads')?.id);
  const was = await entry(page);

  await page.reload();
  await ready(page);
  await page.evaluate(() => ((globalThis as Rigged).__xCopy = 'fail'));
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  // Another view renamed is a write that changes neither.
  const written = async (name: string) => {
    await newView(page, 3);
    await rename(page, (await front(page))!, name);
    return until(`"${name}" stored`, () => entry(page), (e) => !!e?.views.some((v) => v.name === name));
  };
  const every = await until('the sort refused', () => notice(page), (t) => /^Couldn't sort: /.test(t), TIMEOUT).catch(() => notice(page));
  await idle(page);
  const unsorted = await view(page);
  let now = await written('One');
  check('All rows whose sort fails as it comes back: drawn unsorted, said, its sort still stored', /^Couldn't sort: /.test(every) && !unsorted?.sort && sortOf(now) === sortOf(was), { every, sort: unsorted?.sort, stored: sortOf(now), was: sortOf(was) });

  await show(page, 'Payloads');
  const payloads = await until('its sort refused', () => notice(page), (t) => /^Couldn't sort: /.test(t), TIMEOUT).catch(() => notice(page));
  await idle(page);
  const filtered = await view(page);
  now = await written('Two');
  const kept = now?.views.find((v) => v.name === 'Payloads');
  check('a filtered view whose sort fails: its rows unsorted, its filter and its sort still stored', /^Couldn't sort: /.test(payloads) && !filtered?.sort && filtered?.filters?.length === 1 && kept?.filters?.length === 1 && sortOf(now, 'Payloads') === sortOf(was, 'Payloads'), { payloads, sort: filtered?.sort, stored: kept });

  await show(page, 'Payloads');
  await command(page, 'hide object_type');
  now = await until('the change stored', () => entry(page), (e) => sortOf(e, 'Payloads') === 'null').catch(() => entry(page));
  check('changed by the visitor, it is kept as it is now, without the sort; All rows keeps its own', sortOf(now, 'Payloads') === 'null' && sortOf(now) === sortOf(was), { stored: now?.views.map((v) => [v.name ?? 'All rows', v.sort]) });

  await page.reload();
  await ready(page);
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await until('the views back', () => names(page), (n) => n.includes('Payloads'), TIMEOUT);
  await show(page, 'All rows');
  const sorted = await until('All rows sorted', () => view(page), (v) => !!v?.sort, TIMEOUT).catch(() => view(page));
  check('…back sorted at the next open, its copy built', !!sorted?.sort, sorted?.sort);

  // A Stop's line beside one about another view.
  const other = await run.page(await run.context());
  const rows = orderRows(40);
  const key = 'tycho:views:device:orders.csv';
  await drop(other, csv('orders.csv', ORDER_COLUMNS, rows));
  await keep(other, true);
  await newView(other, 3);
  await rename(other, (await front(other))!, 'Codes');
  await command(other, 'sort code');
  await newView(other, 3);
  await rename(other, (await front(other))!, 'Big');
  await command(other, 'filter amount > 150');
  await show(other, 'All rows');
  await command(other, 'filter amount > 10');
  await until('every view stored', () => entry(other, key), (e) => e?.views.length === 3 && e.views[0]?.filters?.length === 1 && e.views.some((v) => v.name === 'Big' && v.filters?.length === 1));
  await other.reload();
  await ready(other);
  await other.evaluate(() => ((globalThis as Rigged).__xIndex = 'hold'));
  await drop(other, csv('orders.csv', ORDER_COLUMNS.slice(0, 5), rows.map((row) => row.slice(0, 5))), false);
  await until('the notice', () => notice(other), (t) => /"Codes" isn't open/.test(t), TIMEOUT);
  // All rows is in front, its filter's index held: its Stop is the task
  // list's, the rows it has drawn as they are.
  await other.click('header [data-tasks]', { timeout: STEP });
  await other.click('#tasks [data-task-stop]', { timeout: STEP });
  const stopped = await until('All rows stopped', () => view(other), (v) => !!v && !v.filters?.length, STEP).catch(() => view(other));
  await other.keyboard.press('Escape');
  const big = await until('"Big" back', () => views(other).then((all) => all.find((v) => v.name === 'Big')), (v) => !!v, TIMEOUT);
  await other.click(`${LIST} li[data-view="${big!.id}"] [data-view-name]`);
  await other.locator('[data-task-stop]').first().click({ timeout: TIMEOUT });
  const both = await until('it said still kept', () => notice(other), (t) => /still kept/.test(t)).catch(() => notice(other));
  await other.locator('[data-notice] [data-notice-button]', { hasText: /^Forget it$/ }).click();
  const after = await until('"Codes" forgotten', () => notice(other), (t) => !/Codes/.test(t)).catch(() => notice(other));
  check(
    'a view stopped as it comes back is said still kept beside the line about another, and there after "Forget it"',
    /"Codes" isn't open/.test(both) && /The view "Big" is still kept/.test(both) && /^The view "Big" is still kept/.test(after),
    { both, after },
  );
  const left = await until('"Codes" gone from what is kept', () => entry(other, key), (e) => !e?.views.some((v) => v.name === 'Codes')).catch(() => entry(other, key));
  check('…"Big" still stored, "Codes" forgotten', !!left?.views.some((v) => v.name === 'Big' && v.filters?.length === 1) && !left.views.some((v) => v.name === 'Codes'), left?.views.map((v) => v.name ?? 'All rows'));
  check('All rows stopped as it comes back: every row drawn, its filter still stored', !!stopped && !stopped.filters?.length && left?.views[0]?.filters?.length === 1, { drawn: stopped?.filters ?? [], stored: left?.views[0]?.filters });
}

// ------------------------------------------------------------- retried

async function retried(run: Run): Promise<void> {
  const { check } = run;
  const rig = (page: Page, set: Pick<Rigged, '__xCopy' | '__xIndex'>) => page.evaluate((set) => void Object.assign(globalThis, set), set);
  const send = (page: Page, line: string) => page.evaluate((line) => (globalThis as Rigged).__tychoCommand!(line), line);
  const refused = (page: Page) => until('the sort refused', () => notice(page), (t) => /^Couldn't sort: /.test(t), TIMEOUT);
  const allSort = (e: Entry | null) => JSON.stringify(e?.views[0]?.sort ?? null);

  const page = await run.page(await run.context());
  await openSample(page);
  await keep(page, true);
  await command(page, 'sort name');
  await until('the sort stored', () => entry(page), (e) => /name/.test(allSort(e)));
  await page.reload();
  await ready(page);
  await rig(page, { __xCopy: 'fail' });
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await refused(page);
  await idle(page);
  const drawn = (await view(page))?.sort;
  await rig(page, { __xCopy: 'late' });
  // Asked again: its line goes, and comes back with the second refusal.
  await send(page, 'sort name');
  await until('the first line gone', () => notice(page), (t) => !/Couldn't sort/.test(t));
  await refused(page);
  await idle(page);
  await newView(page, 3);
  await rename(page, (await front(page))!, 'One');
  const again = await until('"One" stored', () => entry(page), (e) => !!e?.views.some((v) => v.name === 'One'));
  check('a sort lost, asked again and refused again: still stored', !drawn && /name/.test(allSort(again)), { drawn, stored: allSort(again) });
  // Cleared by the visitor's own hand: sorted by another, then not.
  await show(page, 'All rows');
  await rig(page, { __xCopy: null });
  await command(page, 'sort launch_date');
  await until('the other sort stored', () => entry(page), (e) => /launch_date/.test(allSort(e)));
  await command(page, 'clear sort');
  const cleared = await until('no sort stored', () => entry(page), (e) => allSort(e) === 'null').catch(() => entry(page));
  check('…and gone once the visitor sorts by another and clears it', allSort(cleared) === 'null', allSort(cleared));

  // The switch off as the sort is lost: turned on, what is drawn is kept.
  const off = await run.page(await run.context());
  await openSample(off);
  await command(off, 'sort name');
  await rig(off, { __xCopy: 'fail' });
  await send(off, 'filter object_type = Payload');
  await refused(off);
  await idle(off);
  await keep(off, true);
  const on = await until('the view stored', () => entry(off), (e) => e?.views[0]?.filters?.length === 1).catch(() => entry(off));
  check('a sort lost with the switch off, then on: kept as it is drawn, with no sort', on?.views[0]?.filters?.length === 1 && allSort(on) === 'null', on?.views[0]);

  // Closed in another tab while its first rows build, then stopped here.
  const context = await run.context();
  const [a, b] = [await run.page(context), await run.page(context)];
  const key = 'tycho:views:device:orders.csv';
  const file = csv('orders.csv', ORDER_COLUMNS, orderRows(40));
  await drop(a, file);
  await keep(a, true);
  await newView(a, 3);
  await rename(a, (await front(a))!, 'Big');
  await command(a, 'filter amount > 150');
  await show(a, 'All rows');
  await until('"Big" stored', () => entry(a, key), (e) => !!e?.views.some((v) => v.name === 'Big' && v.filters?.length === 1));
  await a.reload();
  await ready(a);
  await rig(a, { __xIndex: 'hold' });
  await drop(a, file);
  const big = await until('"Big" back', () => views(a).then((all) => all.find((v) => v.name === 'Big')), (v) => !!v, TIMEOUT);
  await a.click(`${LIST} li[data-view="${big!.id}"] [data-view-name]`);
  await a.waitForSelector('[data-task-stop]', { timeout: TIMEOUT });
  await drop(b, file);
  await until('"Big" in the other tab', () => names(b), (n) => n.includes('Big'), TIMEOUT);
  await rowMenu(b, 'Big', 'Close');
  const held = await until('the close held', () => notice(a), (t) => /closed in another tab/i.test(t)).catch(() => notice(a));
  await a.locator('[data-task-stop]').first().click({ timeout: STEP });
  const left = await until('"Big" closed', () => names(a), (n) => !n.includes('Big')).catch(() => names(a));
  await idle(a);
  const [line, said] = [await notice(a), await news(a)];
  check("a view another tab closed, stopped here: gone, and never said still kept", /another tab/.test(held) && !left.includes('Big') && !/still kept/.test(line + said) && !(await entry(a, key))?.views.some((v) => v.name === 'Big'), { held, line, said, left });
}

// ------------------------------------------------------------- caps

async function caps(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context();
  const page = await run.page(context);
  const files = Array.from({ length: 11 }, (_, i) => csv(`orders-${String(i + 1).padStart(2, '0')}.csv`, ORDER_COLUMNS, orderRows(12)));
  for (const [at, path] of files.entries()) {
    await drop(page, path);
    await keep(page, true);
    if (at < 10) await until(`file ${at + 1} stored`, () => storedViews(page), (keys) => keys.length === at + 1);
  }
  const keys = await until('ten files kept', () => storedViews(page), (k) => k.length === 10 && k.some((key) => key.endsWith('orders-11.csv')));
  const said = await heard(page, /forgotten to make room/);
  const roomNote = await keepNote(page);
  check(
    "the eleventh file forgets the one opened longest ago, said in the live region and the keep row's note",
    !keys.some((key) => key.endsWith('orders-01.csv')) && /orders-01\.csv's views were forgotten to make room\./.test(said) && /orders-01\.csv's views were forgotten to make room\./.test(roomNote),
    { said, note: roomNote, kept: keys.map((key) => key.split(':').at(-1)) },
  );

  // The switch off, then on again with the write refused: nothing is said
  // forgotten (none was), and the note no longer holds the old line.
  await keep(page, false);
  await page.evaluate(() => ((globalThis as Rigged).__xRefuseWrites = true));
  await page.locator('[data-keep] [data-keep-switch]').first().click();
  const refusedOn = await until('the press refused', () => keepSwitch(page), (s) => /Couldn't keep/.test(s.head)).catch(() => keepSwitch(page));
  const quiet = await news(page);
  const staleNote = await keepNote(page).catch(() => '');
  check("a press refused after the switch was off says nothing forgotten, and the old line is gone", !/forgotten to make room/.test(quiet) && !/forgotten to make room/.test(staleNote) && !refusedOn.on, { news: quiet, note: staleNote });
  await page.evaluate(() => ((globalThis as Rigged).__xRefuseWrites = false));
  await keep(page, true);
  await until('ten files kept again', () => storedViews(page), (k) => k.length === 10);

  // A later write refused: the last that landed stays, said, tried again.
  const key = 'tycho:views:device:orders-11.csv';
  const before = (await stored(page))[key];
  await page.evaluate(() => ((globalThis as Rigged).__xRefuseWrites = true));
  await command(page, 'filter amount > 10');
  const refused = await until('the keep row refused', () => keepSwitch(page), (s) => /Couldn't keep/.test(s.head));
  const note = await keepNote(page);
  check('a write refused: the row says so, the switch on, the last write kept', refused.on && /^Couldn't keep the latest changes/.test(refused.head) && /storage is full/.test(note) && (await stored(page))[key] === before, { head: refused.head, note });
  await page.evaluate(() => ((globalThis as Rigged).__xRefuseWrites = false));
  await command(page, 'sort amount desc');
  const healed = await until('the next change stored', () => entry(page, key), (e) => /amount/.test(JSON.stringify(e?.views[0]?.filters ?? null)) && /amount/.test(JSON.stringify(e?.views[0]?.sort ?? null)));
  const head = (await keepSwitch(page)).head;
  check('the next change is kept, the row as before', !!healed && head === 'Kept on this device', head);

  // Storage refused from the start, and none at all: said, nothing stored.
  for (const storage of ['private', 'null'] as const) {
    const other = await run.page(await run.context({ storage }));
    await openSample(other);
    await other.locator('[data-keep] [data-keep-switch]').first().click();
    const row = await until(`the row with ${storage} storage`, () => keepSwitch(other), (s) => /Couldn't keep/.test(s.head)).catch(() => keepSwitch(other));
    const line = await keepNote(other).catch(() => '');
    const what = storage === 'private' ? "a private window's storage, refusing every write" : 'no localStorage at all (null)';
    check(`${what}: said, the switch off, nothing stored`, !row.on && /^Couldn't keep these views/.test(row.head) && /storage is/.test(line) && (await storedViews(other)).length === 0, { head: row.head, line, on: row.on });
  }
}

// ------------------------------------------------------------- tabs

const notice = (page: Page) => text(page, '[data-notice] [data-notice-text]');
const storedNames = async (page: Page) => ((await entry(page))?.views ?? []).map((v) => v.name ?? 'All rows').sort();
const filtersOf = (state: ViewState | null) => JSON.stringify(state?.filters ?? []);

async function tabs(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context();
  const a = await run.page(context);
  const b = await run.page(context);
  await openSample(a);
  await openSample(b);
  await keep(a, true);
  check('the switch turned on in one tab is on in the other', (await until("the other tab's switch", () => keepSwitch(b), (s) => s.on).catch(() => keepSwitch(b))).on);

  // A view made, renamed, and changed in one arrives parked at the other's end.
  await newView(a, 2);
  await rename(a, (await front(a))!, 'Heavy');
  await command(a, 'filter mass_kg > 1000');
  const arrived = await until('"Heavy" in the other tab', () => views(b), (v) => v.at(-1)?.name === 'Heavy' && v.length === 2).catch(() => views(b));
  check('a view made and renamed in one tab arrives parked at the end of the other\'s list', arrived.at(-1)?.name === 'Heavy' && !arrived.at(-1)!.current, arrived.map((v) => `${v.name}${v.current ? '*' : ''}`));
  await until("Heavy's filter stored", () => entry(a), (e) => /mass_kg/.test(JSON.stringify(e?.views.find((v) => v.name === 'Heavy')?.filters ?? null)));
  await show(b, 'Heavy');
  check("and its change with it", /mass_kg/.test(filtersOf(await view(b))), filtersOf(await view(b)));
  await show(b, 'All rows');
  await rowMenu(a, 'Heavy', 'Close');
  const closed = await until('"Heavy" closed in the other tab', () => names(b), (n) => !n.includes('Heavy')).catch(() => names(b));
  check('a view closed in one tab closes in the other, parked', !closed.includes('Heavy'), closed);

  // A change to the view both show is held in the other, with its notice.
  await show(a, 'All rows');
  await command(a, 'filter orbit = "Medium Earth"');
  const held = await until('the notice', () => notice(b), (t) => /changed in another tab/.test(t)).catch(() => notice(b));
  const unchanged = filtersOf(await view(b));
  check('a change to the view shown is held, with its notice', /"All rows" was changed in another tab/.test(held) && !/Medium Earth/.test(unchanged), { held, filters: unchanged });
  await b.click('[data-notice] [data-notice-button]');
  await until('"Show that version" taken', () => view(b), (v) => /Medium Earth/.test(filtersOf(v)));
  check('"Show that version" takes it', /Medium Earth/.test(filtersOf(await view(b))));
  const there = await until("the other tab's line", () => lastEntry(b), (e) => /Changed in another tab: .*"All rows"/.test(e.text)).catch(() => lastEntry(b));
  check("the other tab's log says it in one line of the tab's origin", there.origin === 'tab' && /^Changed in another tab: .*"All rows"/.test(there.text) && (await entries(b)).filter((e) => e.origin === 'tab').length === 1, there);
  await b.evaluate(() => (globalThis as Rigged).__tychoCommand!('undo'));
  const undo = await until('undo answered', () => b.evaluate(() => document.body.innerText), (t) => /undo it there/.test(t)).then(
    () => 'said',
    () => 'not said',
  );
  check("undo stops at the other tab's change, and says where to undo it", undo === 'said' && /Medium Earth/.test(filtersOf(await view(b))), undo);
  await b.keyboard.press('Escape');
  const mine = (await entries(a)).filter((e) => /orbit = "Medium Earth"|mass_kg/.test(e.text)).length;
  const theirs = (await entries(b)).filter((e) => /orbit = "Medium Earth"|mass_kg/.test(e.text)).length;
  check("each tab's log holds its own steps, never the other's", mine === 2 && theirs === 0, { mine, theirs });

  // Taken on leaving it: a second view to leave to.
  await command(a, 'sort launch_date desc');
  await until('the notice again', () => notice(b), (t) => /changed in another tab/.test(t));
  await command(b, 'group orbit count');
  await show(b, 'All rows');
  check('the held change is taken as the view is left', /launch_date/.test(JSON.stringify((await view(b))?.sort ?? null)), (await view(b))?.sort);

  // Both editing one view: the later stored, the earlier told.
  await until('both tabs on All rows', () => Promise.all([front(a), front(b)]), ([x, y]) => x === 'All rows' && y === 'All rows').catch(async () => show(a, 'All rows'));
  await show(a, 'All rows');
  await command(a, 'filter country = "United States"');
  await command(b, 'filter owner = "SpaceX/Seattle"');
  const later = await until('the later edit stored', () => entry(a), (e) => /SpaceX/.test(JSON.stringify(e?.views.find((v) => v.id === 'all')?.filters ?? null)));
  const told = await until('the earlier tab told', () => notice(a), (t) => /changed in another tab/.test(t)).catch(() => notice(a));
  check('both tabs editing one view: the later is stored, the earlier told', /SpaceX/.test(JSON.stringify(later!.views.find((v) => v.id === 'all')?.filters)) && /changed in another tab/.test(told), told);
  await a.click('[data-notice] [data-notice-button]').catch(() => {});

  // Both tabs' views the stored set.
  const set = await until(
    'both tabs settled',
    async () => [(await names(a)).sort().join(', '), (await names(b)).sort().join(', '), (await storedNames(a)).join(', ')],
    ([x, y, z]) => x === y && y === z,
  ).catch(async () => [(await names(a)).sort().join(', '), (await names(b)).sort().join(', '), (await storedNames(a)).join(', ')]);
  check("both tabs' views are the stored set", set[0] === set[1] && set[1] === set[2], set);

  // The switch turned off in one.
  await keep(a, false);
  const off = await until("the other tab's switch off", () => keepSwitch(b), (s) => !s.on).catch(() => keepSwitch(b));
  check('the switch turned off in one tab is off in the other, said', !off.on && off.head === 'Turned off in another tab' && (await storedViews(a)).length === 0, off);
}

// ------------------------------------------------------------- other

/** The Connections section's kept rows, opened from the status bar's
 *  door (wide), as their text. */
async function keptRows(page: Page): Promise<string[]> {
  if (!(await page.locator('#connections').isVisible().catch(() => false))) await page.click('[data-action=connections]');
  await page.waitForSelector('#connections', { state: 'visible', timeout: STEP });
  return page.locator('#connections [data-trust-kept] li, #connections [data-trust-kept] > *').evaluateAll((rows) => rows.map((row) => (row.textContent ?? '').replace(/\s+/g, ' ').trim()).filter(Boolean));
}

async function other(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context();
  let page = await run.page(context);
  const rows = orderRows(40);
  const first = csv('orders.csv', ORDER_COLUMNS, rows);
  await drop(page, first);
  await keep(page, true);
  await command(page, 'read id as text');
  await command(page, 'filter amount > 50');
  await command(page, 'sort id desc');
  await command(page, 'group city sum(amount)');
  await show(page, 'All rows');
  await newView(page, 3);
  await rename(page, (await front(page))!, 'Big');
  await command(page, 'filter amount > 150');
  await newView(page, 3);
  await rename(page, (await front(page))!, 'Codes');
  await command(page, 'hide flag');
  await command(page, 'sort code');
  const order = await names(page);
  const key = 'tycho:views:device:orders.csv';
  await until('every view stored', () => entry(page, key), (e) => e?.views.length === order.length);
  const kept = (await stored(page))[key]!;
  check("a CSV's correction is kept in its source", /"id"/.test(JSON.stringify(JSON.parse(kept).views[0].source)), JSON.parse(kept).views[0].source);

  // This month's export: a column added, an unrelated one gone.
  const later = csv('orders.csv', ['id', 'amount', 'city', 'flag', 'code', 'note'], rows.map((row) => [row[0]!, row[2]!, row[3]!, row[4]!, row[5]!, 'ok']));
  await page.reload();
  await ready(page);
  await drop(page, later);
  const opened = await until('the views back', () => names(page), (n) => n.length === order.length, TIMEOUT).catch(() => names(page));
  check("this month's export, a column added and one unrelated gone: every view opens", opened.join(', ') === order.join(', ') && /brought back/.test(await heard(page, /brought back/)), { opened, news: await news(page) });
  await show(page, 'Codes');
  check('…its correction read from the first chunk', /"id"/.test(JSON.stringify((await view(page))?.source ?? null)) && (await view(page))!.columns.find((c) => c.name === 'id')?.type === 'VARCHAR', (await view(page))?.source);

  // Without a filter's column: All rows opened as it is, the others kept.
  const without = csv('orders.csv', ['id', 'customer', 'city', 'flag', 'code'], rows.map((row) => [row[0]!, row[1]!, row[3]!, row[4]!, row[5]!]));
  await page.reload();
  await ready(page);
  await drop(page, without);
  await idle(page);
  const said = await until('the notice', () => notice(page), (t) => t.length > 0).catch(() => notice(page));
  const open = await names(page);
  check(
    "without a filter's column: All rows opens, the column named, the views that need it kept unopened",
    /"amount"/.test(said) && open.includes('All rows') && !open.includes('Big') && JSON.stringify((await view(page))?.filters ?? []) === '[]',
    { said, open },
  );
  const section = await keptRows(page);
  const row = section.find((r) => /^orders\.csv/.test(r)) ?? '';
  check('the section counts the views not open', /\d+ views, [1-9]\d* not open/.test(row), section);
  const stays = await entry(page, key);
  check('the views that need it stay kept', stays?.views.length === order.length, stays?.views.map((v) => v.name ?? 'All rows'));

  // Back over a file that fits; then one view that doesn't, forgotten by
  // its notice's "Forget it".
  await page.reload();
  await ready(page);
  await drop(page, first);
  const again = await until('every view back', () => names(page), (n) => n.length === order.length, TIMEOUT).catch(() => names(page));
  check('the views not open come back over a file that fits, each in its place', again.join(', ') === order.join(', '), { again, stored: (await entry(page, key))?.views.map((v) => v.name ?? 'All rows') });
  const noCode = csv('orders.csv', ['id', 'customer', 'amount', 'city', 'flag'], rows.map((row) => row.slice(0, 5)));
  await page.reload();
  await ready(page);
  await drop(page, noCode);
  const one = await until('the notice', () => notice(page), (t) => /isn't open/.test(t)).catch(() => notice(page));
  const forgetIt = page.locator('[data-notice] [data-notice-button]', { hasText: /^Forget it$/ });
  const offered = await forgetIt.count();
  if (offered) await forgetIt.click();
  const left = await until('"Codes" forgotten', () => entry(page, key), (e) => (e?.views.length ?? 0) === order.length - 1).catch(() => entry(page, key));
  check('a kept view the file doesn\'t fit is said with "Forget it", which forgets it alone', /The kept view "Codes" isn't open/.test(one) && offered === 1 && left?.views.length === order.length - 1 && !left.views.some((v) => v.name === 'Codes'), { one, left: left?.views.map((v) => v.name ?? 'All rows') });

  // The column of another type, and a file of other columns.
  const typed = csv('orders.csv', ORDER_COLUMNS, rows.map((row) => [row[0]!, row[1]!, `n/a ${row[2]}`, row[3]!, row[4]!, row[5]!]));
  await page.reload();
  await ready(page);
  await drop(page, typed);
  const text = await until('the notice', () => notice(page), (t) => /text in this file/.test(t)).catch(() => notice(page));
  check('a column of another type is said', /"amount" is text in this file/.test(text), text);
  const unlike = csv('orders.csv', ['x', 'y'], [[1, 2], [3, 4]]);
  await page.reload();
  await ready(page);
  await drop(page, unlike);
  const misfit = await until('the notice', () => notice(page), (t) => t.length > 0).catch(() => notice(page));
  check('a file of its name with other columns opens alone, the views kept', (await names(page)).join(', ') === 'All rows' && (await entry(page, key))?.views.length === order.length - 1, { misfit, names: await names(page) });

  // The kept row's press choosing a file of another name.
  const invoices = csv('invoices.csv', ['n', 'total'], [[1, 9.5], [2, 3]]);
  await page.reload();
  await ready(page);
  const storedBefore = (await stored(page))[key];
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: STEP }), page.click(`[data-kept-file="${key}"] [data-kept-open]`)]);
  await chooser.setFiles(invoices);
  await until('invoices.csv open', () => view(page), (v) => v?.source.name === 'invoices.csv', TIMEOUT);
  await idle(page);
  check("the kept row's press choosing a file of another name: it opens alone, the entry untouched", (await names(page)).join(', ') === 'All rows' && (await stored(page))[key] === storedBefore, await names(page));
  check('the switch is off for a new file', !(await keepSwitch(page)).on);

  // A file with a column twice.
  const twice = csv('twice.csv', ['a', 'a', 'b'], [[1, 2, 'x'], [3, 1, 'y'], [2, 3, 'z']]);
  await drop(page, twice);
  await keep(page, true);
  const second = (await view(page))!.columns[1]!.name;
  await command(page, `sort ${second} desc`);
  const was = await shot(page);
  await until('twice.csv stored', () => entry(page, 'tycho:views:device:twice.csv'), (e) => !!e?.views[0]?.sort);
  page = await run.page(context);
  await drop(page, twice);
  await until('the sort back', () => view(page), (v) => !!v?.sort, TIMEOUT).catch(() => null);
  const now = await shot(page);
  check('a file with a column twice: its view kept and back', now.state === was.state && now.cells === was.cells, now.state === was.state ? { cells: [was.cells, now.cells] } : { was: was.state.slice(150), now: now.state.slice(150) });
}

// ------------------------------------------------------------- link

/** `link` with the probes' switches, the fragment kept. */
function withProbes(link: string): string {
  const url = new URL(link);
  url.search = new URL(PAGE).search;
  return url.href;
}
const block = (page: Page) => text(page, '[data-link-block]');
const hash = (page: Page) => page.evaluate(() => location.hash);

/** A link followed in a new page of `context`: its block, then its file
 *  opened from the block's press (the sample's, or a file chosen). */
async function follow(run: Run, context: BrowserContext, link: string, file?: string): Promise<{ page: Page; said: string }> {
  const page = await run.page(context, withProbes(link));
  const said = await until("the link's block", () => block(page), (t) => t.length > 0, TIMEOUT);
  if (file) {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: STEP }), page.click('[data-link-block] [data-action=pick]')]);
    await chooser.setFiles(file);
  } else {
    await page.click('[data-link-block] [data-action=sample]');
  }
  await until('the link\'s view in front', () => views(page), (v) => v.length === 2 && v[1]!.current, TIMEOUT);
  await idle(page);
  return { page, said };
}

async function link(run: Run): Promise<void> {
  const { check } = run;
  const first = await run.page(await run.context());
  const second = await run.context();
  await openSample(first);
  await first.click('[data-density]');
  await first.click('[data-density-item=compact]');
  await command(first, 'filter orbit = "Medium Earth"');
  await command(first, 'sort launch_date desc');

  // Each kind of view, its link followed in a new context.
  const kinds: [string, () => Promise<void>][] = [
    ['All rows, filtered and sorted', async () => {}],
    ['a grouping', () => command(first, 'group orbit count')],
    ['a pivot', async () => {
      await show(first, 'All rows');
      await command(first, 'group country across orbit');
    }],
    ["a pivot filtered and sorted by a value's column", async () => {
      // Its rows are Medium Earth's alone, so that's its one value.
      await command(first, 'filter "Medium Earth" > 10');
      await command(first, 'sort "Medium Earth" asc');
    }],
    ['duplicates', async () => {
      await show(first, 'All rows');
      await command(first, 'duplicates owner');
    }],
    ['a renamed view, a column hidden', async () => {
      await show(first, 'All rows');
      await newView(first, 2);
      await rename(first, (await front(first))!, 'Payloads');
      await command(first, 'filter object_type = Payload');
      await command(first, 'hide cospar');
    }],
  ];
  for (const [kind, make] of kinds) {
    await make();
    const was = await shot(first);
    const name = (await front(first))!;
    const copied = await copyLink(first);
    const packed = copied.link ? unpack(copied.link) : null;
    check(`${kind}: Copy link copies it, said`, !!copied.link && /^Link copied\./.test(copied.line) && copied.link.startsWith(`${ORIGIN}/#view=a`), copied);
    check(`${kind}: the link holds no density, and its name but All rows'`, !!packed && !/density|compact/i.test(JSON.stringify(packed)) && (name === 'All rows' ? packed.name === undefined : packed.name === name), packed);
    const { page, said } = await follow(run, second, copied.link!);
    check(`${kind}: the first screen's block says it before the file`, /A link brought you here with a view/.test(said) && /Open the sample/.test(said) && /Dismiss the link/.test(said), said);
    const now = await shot(page);
    const shown = await names(page);
    const expected = name === 'All rows' ? 'All rows 2' : name;
    check(`${kind}: opened in front beside All rows, its rows the first context's`, shown.join(', ') === `All rows, ${expected}` && now.state === was.state && sameCells(now, was), {
      shown,
      state: now.state === was.state ? 'same' : `${was.state.slice(0, 200)} → ${now.state.slice(0, 200)}`,
      cells: sameCells(now, was) ? 'same' : `${was.cells.slice(0, 150)} → ${now.cells.slice(0, 150)}`,
    });
    const opened = await entryWith(page, /link's view/);
    check(`${kind}: the log's entry is the link's, the address plain after`, opened.origin === 'link' && /Opened the link's view/.test(opened.text) && (await hash(page)) === '', { opened, hash: await hash(page) });
    if (kind === kinds[0]![0]) {
      await page.reload();
      await ready(page);
      // wait: fixed, a link read again would draw its block by now
      await page.waitForTimeout(1500);
      check('a reload is plain: no block, no file', (await block(page)) === '' && (await view(page)) === null && (await hash(page)) === '');
    }
    await page.close();
  }

  // Dismissed.
  const dismissing = await run.page(second, withProbes((await copyLink(first)).link!));
  await until("the link's block", () => block(dismissing), (t) => t.length > 0, TIMEOUT);
  await dismissing.click('[data-link-block] [data-link-dismiss]');
  await until('the block gone', () => block(dismissing), (t) => t === '');
  check('"Dismiss the link": the first screen as ever, the address plain', (await hash(dismissing)) === '' && (await dismissing.locator('#first [data-action=sample]').isVisible()), await hash(dismissing));

  // A CSV's link carries its corrections, read from the first chunk.
  const orders = csv('orders.csv', ORDER_COLUMNS, orderRows(30));
  await drop(first, orders);
  await command(first, 'read id as text');
  await command(first, 'filter city = Osaka');
  const csvWas = await shot(first);
  const csvLink = (await copyLink(first)).link!;
  const { page: csvPage } = await follow(run, second, csvLink, orders);
  const csvNow = await shot(csvPage);
  const reads = (await entries(csvPage)).filter((e) => /Read again/.test(e.text)).length;
  check("a CSV's link: read with its correction from the first chunk", csvNow.state === csvWas.state && sameCells(csvNow, csvWas) && reads === 0 && (await view(csvPage))!.columns[0]!.type === 'VARCHAR', {
    reads,
    state: csvNow.state === csvWas.state ? 'same' : `${csvWas.state} → ${csvNow.state}`,
    cells: sameCells(csvNow, csvWas) ? 'same' : `${csvWas.cells.slice(0, 150)} → ${csvNow.cells.slice(0, 150)}`,
  });

  // Past the limit: refused before the press.
  await first.reload();
  await ready(first);
  await openSample(first);
  const noise = () => Array.from({ length: 8 }, () => Math.random().toString(36).slice(2, 10)).join('');
  for (let at = 0; at < 40; at++) await command(first, `filter jcat != "${noise()}"`);
  await until('forty filters', () => view(first), (v) => v?.filters?.length === 40);
  await shareOpen(first);
  const item = first.locator('#share [data-share=link]');
  const line = await text(first, '#share [data-share=link] [data-share-line]');
  check('a view past the limit: refused before the press, the item disabled', (await item.getAttribute('aria-disabled')) === 'true' && new RegExp(`too large for a link: [\\d,]+ characters, and a link holds ${LINK_MOST.toLocaleString('en-US')}`).test(line), line);
  await first.keyboard.press('Escape');

  // The clipboard refused.
  await command(first, 'clear filters');
  await first.evaluate(() => ((globalThis as Rigged).__xClipRefuse = true));
  const refused = await copyLink(first);
  check('the clipboard refused: said, nothing copied', refused.link === null && /^The browser refused the clipboard/.test(refused.line), refused);
}

// ------------------------------------------------------------- outside

const UNREADABLE = "This link can't be read. It may have been cut short.";
const NEWER = 'This link was made by a newer Tycho.';
const view1 = (more: Record<string, unknown> = {}, source: Record<string, unknown> = { kind: 'sample', name: SAMPLE }) =>
  JSON.stringify({ v: 1, name: 'Crafted', source, filters: [{ column: 'orbit', op: '=', value: 'Medium Earth' }], ...more });

async function outside(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context();
  const plain = await run.page(context);
  const held = await tables(plain);
  await plain.close();
  const good = pack(view1());
  const cases: { what: string; fragment: string; expect: 'unreadable' | 'newer' | 'read' }[] = [
    ...[0.1, 0.5, 0.9].map((part) => ({ what: `cut short at ${Math.round(part * 100)}%`, fragment: good.slice(0, Math.max(8, Math.floor(good.length * part))), expect: 'unreadable' as const })),
    { what: 'cut short by one character', fragment: good.slice(0, -1), expect: 'unreadable' },
    { what: "a later version's letter", fragment: pack(view1(), 'b'), expect: 'newer' },
    { what: 'a later version', fragment: pack(JSON.stringify({ v: 2, source: { kind: 'sample', name: SAMPLE }, computed: [{ sql: '1' }] })), expect: 'newer' },
    { what: 'one holding "export"', fragment: pack(view1({ export: 'csv' })), expect: 'unreadable' },
    { what: 'one holding a URL in its source', fragment: pack(view1({}, { kind: 'url', name: 'x.parquet', url: 'https://example.com/x.parquet' })), expect: 'unreadable' },
    { what: 'one holding a field no state has', fragment: pack(view1({ computed: [{ name: 'x', sql: 'SELECT 1' }] })), expect: 'unreadable' },
    { what: 'a pivot with counts written by hand', fragment: pack(JSON.stringify({ v: 1, source: { kind: 'sample', name: SAMPLE }, of: { grouping: { keys: [{ column: 'country' }], across: { column: 'orbit', values: ['LEO'], of: 9, groups: 1 } } } })), expect: 'unreadable' },
    { what: 'a thousand filters', fragment: pack(JSON.stringify({ v: 1, name: 'Many', source: { kind: 'sample', name: SAMPLE }, filters: Array.from({ length: 1000 }, (_, n) => ({ column: 'satcat_no', op: '!=', value: n })) })), expect: 'read' },
    { what: 'a name of control characters', fragment: pack(view1({ name: '\u0007Bell\u001b[31mRed\u0000\u202eevil' })), expect: 'read' },
  ];
  for (const { what, fragment, expect } of cases) {
    const page = await run.page(context, `${PAGE}${fragment}`);
    const said = await until(`${what}: said`, () => Promise.all([text(page, '[data-link-refused]'), block(page)]), ([line, shown]) => line.length > 0 || shown.length > 0, TIMEOUT).catch(() => ['', '']);
    const [line, shown] = said;
    const built = await tables(page);
    const ok = expect === 'read' ? shown.length > 0 && line === '' : shown === '' && line === (expect === 'newer' ? NEWER : UNREADABLE);
    check(`a link from outside, ${what}: ${expect === 'read' ? 'read' : 'refused in its line'}, nothing built`, ok && built === held, { line, block: shown.slice(0, 160), tables: `${held} → ${built}` });
    if (what === 'a name of control characters') {
      const name = await page.locator('#link-name').textContent();
      check('…its name cleaned of every hidden character', !!name && !/[\u0000-\u001f\u007f\u202a-\u202e]/.test(name) && /Bell/.test(name), JSON.stringify(name));
    }
    await page.close();
  }

  // A grouping over a column the file lacks: read, then said over the file.
  const page = await run.page(context, `${PAGE}${pack(JSON.stringify({ v: 1, name: 'by nope', source: { kind: 'sample', name: SAMPLE }, of: { grouping: { keys: [{ column: 'nope' }] } } }))}`);
  await until("the link's block", () => block(page), (t) => t.length > 0, TIMEOUT);
  await page.click('[data-link-block] [data-action=sample]');
  await until('the sample open', () => view(page), (v) => v?.source.name === SAMPLE, TIMEOUT);
  await idle(page);
  const said = await until('the notice', () => notice(page), (t) => t.length > 0).catch(() => notice(page));
  check('a grouping over a column the file lacks: the column named, open as All rows, nothing built for it', /"nope"/.test(said) && /open as All rows/.test(said) && (await names(page)).join(', ') === 'All rows' && (await hash(page)) === '', { said, names: await names(page) });
}

// ------------------------------------------------------------- cases

/** The address's fragment set as a visitor pastes a link over the page. */
const paste = (page: Page, fragment: string) => page.evaluate((fragment) => (location.hash = fragment), fragment);
const take = async (page: Page, name?: string) => {
  const offer = await until('the offer', () => notice(page), (t) => (name ? t.includes(`"${name}"`) : t.length > 0)).catch(() => notice(page));
  const button = page.locator('[data-notice] [data-notice-button]', { hasText: 'Open the view' });
  const offered = (await button.count()) > 0;
  if (offered) await button.click();
  return { offer, offered };
};
const heading = (page: Page) => page.evaluate(() => document.querySelector('#first h1')?.getBoundingClientRect().top ?? null);

async function cases(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context();
  let page = await run.page(context);
  await openSample(page);
  await keep(page, true);
  await newView(page, 2);
  await newView(page, 3);
  await until('three views stored', () => entry(page), (e) => e?.views.length === 3);

  // Close all with kept views: All rows kept, the switch on.
  await page.waitForSelector('[data-plus-menu]', { state: 'detached', timeout: STEP });
  await page.click('[data-views-menu]');
  await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
  await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
  await until('one view', () => views(page), (v) => v.length === 1);
  const closed = await until('the entry of All rows alone', () => entry(page), (e) => e?.views.length === 1).catch(() => entry(page));
  check('Close all with kept views: All rows kept, the others closed, the switch on', closed?.views.length === 1 && (closed.closed?.length ?? 0) === 2 && (await keepSwitch(page)).on, { views: closed?.views.length, closed: closed?.closed?.length });

  // Copy link while a sort builds.
  const since = await page.evaluate(() => performance.now());
  await page.evaluate(() => (globalThis as Rigged).__tychoCommand!('sort name'));
  const building = await copyLink(page);
  const sorting = building.link ? unpack(building.link) : null;
  await waitMark(page, 'tycho:sorted', since, TIMEOUT);
  check("Copy link while a sort builds: the view's state, its sort in it", /"name"/.test(JSON.stringify(sorting?.sort ?? null)) && /^Link copied/.test(building.line), { line: building.line, sort: sorting?.sort });

  // An address changed under the open file: offered, taken.
  await paste(page, pack(view1({ name: 'Pasted' })));
  const pasted = await take(page, 'Pasted');
  await until('"Pasted" in front', () => front(page), (f) => f === 'Pasted').catch(() => null);
  await until('the address plain', () => hash(page), (h) => h === '').catch(() => null);
  check('a link pasted over the open file: offered, taken in front, the address plain', pasted.offered && (await front(page)) === 'Pasted' && (await hash(page)) === '', { ...pasted, front: await front(page), hash: await hash(page) });

  // A link's view that an open view already shows: switched to.
  await show(page, 'All rows');
  const same = (await copyLink(page)).link!;
  await show(page, 'Pasted');
  const count = (await views(page)).length;
  await paste(page, same.slice(same.indexOf('#')));
  const again = await take(page);
  await until('All rows in front', () => front(page), (f) => f === 'All rows').catch(() => null);
  check('a link of a view already open: switched to, none made', (await front(page)) === 'All rows' && (await views(page)).length === count, { ...again, front: await front(page), views: (await views(page)).length });

  // A link while DuckDB restarts.
  await page.evaluate(() => (globalThis as Rigged).__tychoStopEngine!());
  await paste(page, pack(view1({ name: 'While down' })));
  const down = await until('the notice', () => notice(page), (t) => t.length > 0).catch(() => notice(page));
  await until('DuckDB stopped', () => page.evaluate(() => (globalThis as Rigged).__tychoWorkbench?.engine ?? ''), (e) => e !== 'ready').catch(() => null);
  await until('DuckDB back', () => page.evaluate(() => (globalThis as Rigged).__tychoWorkbench ?? null), (w) => w?.engine === 'ready' && w.recovery === 'running', TIMEOUT);
  await idle(page);
  await paste(page, pack(view1({ name: 'After', filters: [{ column: 'object_type', op: '=', value: 'Payload' }] })));
  const after = await take(page, 'After');
  await until('"After" in front', () => front(page), (f) => f === 'After', TIMEOUT).catch(() => null);
  check('a link while DuckDB restarts: said, nothing broken, taken once it is back', down.length > 0 && (await front(page)) === 'After', { down, after, front: await front(page) });

  // At the ceiling.
  for (let made = (await views(page)).length; made < 100; made++) await newView(page, 3);
  await paste(page, pack(view1({ name: 'Past the ceiling', filters: [{ column: 'crewed', op: '=', value: true }] })));
  const ceiling = await take(page, 'Past the ceiling');
  const line = await until('the ceiling said', () => notice(page), (t) => /ceiling/.test(t)).catch(() => notice(page));
  check("a link's view at the ceiling: not made, the ceiling's line said", (await views(page)).length === 100 && /ceiling/.test(line), { offer: ceiling.offer, line });

  // A kept list written by hand, one entry unreadable.
  page = await run.page(context);
  await page.evaluate(() => localStorage.setItem('tycho:views:device:broken.csv', '{"v":1,"kind":"device","name":"broken.csv","views":[{'));
  await page.reload();
  await ready(page);
  const list = await until('the first screen\'s list', () => text(page, '[data-kept-files]'), (t) => /couldn't be read/.test(t)).catch(() => text(page, '[data-kept-files]'));
  check('a kept list with one entry unreadable: that one dropped and said, the others listed', /The views kept for "broken\.csv" couldn't be read, so they were forgotten\./.test(list) && /gcat\.parquet/.test(list) && !(await storedViews(page)).some((key) => key.includes('broken')), list);
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await until('the views back', () => views(page), (v) => v.length === 100, TIMEOUT);
  check('…and the others come back', (await views(page)).length === 100);

  // Forget, in another tab, while the views are brought back.
  const other = await run.page(context);
  await page.reload();
  await ready(page);
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await other.locator(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-forget]`).click();
  await other.locator(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-yes]`).click();
  await until('views open', () => views(page), (v) => v.length > 1, TIMEOUT).catch(() => null);
  await idle(page);
  const off = await until('the switch off here', () => keepSwitch(page), (s) => !s.on).catch(() => keepSwitch(page));
  check('Forget in another tab while the views come back: forgotten, the switch off here, nothing stored', !off.on && (await storedViews(page)).length === 0, { off, stored: await storedViews(page) });

  // A CSV loading: Copy link names it, and nothing breaks.
  if (!existsSync(FIXTURE)) {
    check('Copy link while a CSV loads', false, `no ${FIXTURE}: just tycho drop-files fixtures/asteroids.csv`);
  } else {
    await drop(other, FIXTURE, false);
    await until('the CSV loading', () => view(other), (v) => v?.source.name === 'asteroids.csv', TIMEOUT);
    const loading = await copyLink(other);
    const loaded = loading.link ? unpack(loading.link) : null;
    check('Copy link while a CSV loads: its view, its file named', (loaded?.source as { name?: string } | undefined)?.name === 'asteroids.csv' && /^Link copied/.test(loading.line), loading.line);
    await waitMark(other, 'tycho:csv-done', 0, TIMEOUT * 3);
  }

  // No shift as the link's block arrives.
  const shifting = await context.newPage();
  run.watch(shifting);
  await shifting.goto(`${PAGE}${pack(view1())}`);
  await waitMark(shifting, 'gpui:first-frame', 0, TIMEOUT);
  const before = await heading(shifting);
  await until("the link's block", () => block(shifting), (t) => t.length > 0, TIMEOUT);
  const later = await heading(shifting);
  check("no shift as the link's block arrives", before !== null && before === later, `${before} → ${later}`);

  // Nor at a phone as the engine's line goes (`frame.css`, `.phone-line`).
  const small = await (await run.context({ phone: true })).newPage();
  run.watch(small);
  await watchHeading(small);
  await small.goto(PAGE);
  await until("the phone's line drawn", () => headingSeen(small), (seen) => seen.line, TIMEOUT);
  await small.waitForSelector('.phone-line', { state: 'detached', timeout: TIMEOUT });
  const { tops } = await headingSeen(small);
  check("no shift at a phone as the engine's line goes", tops.length === 1, tops);
}

// ------------------------------------------------------------- rest

/** A row of the panel's list dragged by its name onto row `to`'s top half,
 *  by a pointer. */
async function dragRow(page: Page, from: string, to: string): Promise<void> {
  const list = await views(page);
  const source = page.locator(`${LIST} li[data-view="${list.find((v) => v.name === from)!.id}"] [data-view-name]`);
  const target = page.locator(`${LIST} li[data-view="${list.find((v) => v.name === to)!.id}"]`);
  const a = (await source.boundingBox())!;
  const b = (await target.boundingBox())!;
  await page.mouse.move(a.x + a.width / 2, a.y + a.height / 2);
  await page.mouse.down();
  await page.mouse.move(a.x + a.width / 2, a.y + a.height / 2 + 6, { steps: 3 });
  await page.mouse.move(b.x + b.width / 2, b.y + 4, { steps: 8 });
  await page.mouse.up();
}
/** The same by a finger, through Chromium's touch events: held still past
 *  the drag's 350 ms, then moved. */
async function touchRow(page: Page, from: string, to: string): Promise<void> {
  const list = await views(page);
  const a = (await page.locator(`${LIST} li[data-view="${list.find((v) => v.name === from)!.id}"] [data-view-name]`).boundingBox())!;
  const b = (await page.locator(`${LIST} li[data-view="${list.find((v) => v.name === to)!.id}"]`).boundingBox())!;
  const cdp = await page.context().newCDPSession(page);
  const at = (x: number, y: number) => [{ x, y, id: 1 }];
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: at(a.x + 10, a.y + a.height / 2) });
  // wait: fixed, a finger held still past the drag's 350 ms
  await page.waitForTimeout(450);
  for (let step = 1; step <= 8; step++) await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: at(a.x + 10, a.y + a.height / 2 + ((b.y + 4 - (a.y + a.height / 2)) * step) / 8) });
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await cdp.detach();
}
const panels = (page: Page) => page.evaluate(() => ({ log: document.documentElement.hasAttribute('data-log'), columns: document.documentElement.hasAttribute('data-columns'), theme: document.documentElement.dataset.theme ?? '', density: (document.querySelector('[data-density]')?.textContent ?? '').trim() }));

/** What differs between two view states, field by field. */
function stateDiff(a: string, b: string): string[] {
  const x = JSON.parse(a) as Record<string, unknown>;
  const y = JSON.parse(b) as Record<string, unknown>;
  return [...new Set([...Object.keys(x), ...Object.keys(y)])].filter((key) => JSON.stringify(x[key]) !== JSON.stringify(y[key])).map((key) => `${key}: ${JSON.stringify(x[key])?.slice(0, 160)} → ${JSON.stringify(y[key])?.slice(0, 160)}`);
}

/** What differs between two stored entries, field by field. */
function entryDiff(a: string, b: string): string[] {
  const x = JSON.parse(a) as Record<string, unknown> & { views: Record<string, unknown>[] };
  const y = JSON.parse(b) as Record<string, unknown> & { views: Record<string, unknown>[] };
  const out: string[] = [];
  for (const key of new Set([...Object.keys(x), ...Object.keys(y)])) if (key !== 'views' && JSON.stringify(x[key]) !== JSON.stringify(y[key])) out.push(`${key}: ${JSON.stringify(x[key])} → ${JSON.stringify(y[key])}`);
  x.views.forEach((v, at) => {
    const w = y.views[at] ?? {};
    for (const key of new Set([...Object.keys(v), ...Object.keys(w)])) if (JSON.stringify(v[key]) !== JSON.stringify(w[key])) out.push(`views[${at}].${key}: ${JSON.stringify(v[key])} → ${JSON.stringify(w[key])}`);
  });
  return out;
}

async function rest(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context();
  let page = await run.page(context);

  // The first screen's list arrives with no shift (a kept file put there first).
  await page.evaluate((key) => localStorage.setItem(key, JSON.stringify({ v: 1, kind: 'sample', name: 'gcat.parquet', opened: Date.now() - 86_400_000 * 2, views: [{ v: 1, name: 'All rows', id: 'all', at: Date.now() - 86_400_000 * 2, by: 't', source: { kind: 'sample', name: 'gcat.parquet' } }] })), SAMPLE_KEY);
  const shifting = await context.newPage();
  run.watch(shifting);
  await shifting.goto(PAGE);
  await waitMark(shifting, 'gpui:first-frame', 0, TIMEOUT);
  const before = await heading(shifting);
  const row = await until('the kept row', () => text(shifting, `[data-kept-file="${SAMPLE_KEY}"]`), (t) => t.length > 0, TIMEOUT);
  const after = await heading(shifting);
  check('the first screen\'s kept list arrives with no shift, its line in the visitor\'s clock', before !== null && before === after && /1 view · opened 2 days ago/.test(row), { heading: `${before} → ${after}`, row });
  await shifting.close();
  await page.evaluate(() => localStorage.clear());
  await page.reload();
  await ready(page);

  // Both panels open on a first visit; the settings kept across a reload.
  await openSample(page);
  const firstVisit = await panels(page);
  check('both panels open with a file on a first visit, Comfortable', firstVisit.log && firstVisit.columns && /Comfortable/.test(firstVisit.density), firstVisit);
  await page.click('[data-action=theme]');
  await page.click('[data-density]');
  await page.click('[data-density-item=compact]');
  await panel(page, 'columns', false);
  const set = await panels(page);
  await until('the settings stored', () => stored(page), (st) => /compact/.test(st['tycho:settings'] ?? '') && /"left":false/.test(st['tycho:settings'] ?? ''));
  await page.reload();
  await ready(page);
  await openSample(page);
  const back = await until('the settings applied', () => panels(page), (p) => p.theme === set.theme && !p.columns).catch(() => panels(page));
  check('the theme, the density, and the panels kept across a reload', back.theme === set.theme && back.theme !== firstVisit.theme && /Compact/.test(back.density) && back.log && !back.columns, { first: firstVisit, set, back });

  // A row dragged by a pointer; its order kept across a reload.
  await panel(page, 'columns', true);
  await keep(page, true);
  await newView(page, 3);
  await newView(page, 3);
  await dragRow(page, 'All rows 3', 'All rows 2');
  const dragged = await until('the drop', () => names(page), (n) => n.join(', ') === 'All rows, All rows 3, All rows 2').catch(() => names(page));
  const moved = await heard(page, /moved to/);
  check('a row dragged by a pointer moves its view, said', dragged.join(', ') === 'All rows, All rows 3, All rows 2' && /"All rows 3" moved to 2 of 3\./.test(moved), { dragged, moved });
  await until('the order stored', () => entry(page), (e) => (e?.views ?? []).map((v) => v.name ?? 'All rows').join(', ') === 'All rows, All rows 3, All rows 2');
  if (run.name === 'chromium') {
    await touchRow(page, 'All rows 2', 'All rows 3');
    const touched = await until('the touch drop', () => names(page), (n) => n.join(', ') === 'All rows, All rows 2, All rows 3').catch(() => names(page));
    check('a row dragged by a finger held still moves its view', touched.join(', ') === 'All rows, All rows 2, All rows 3', touched);
    await until('the touch order stored', () => entry(page), (e) => (e?.views ?? []).map((v) => v.name ?? 'All rows').join(', ') === 'All rows, All rows 2, All rows 3');
    await dragRow(page, 'All rows 3', 'All rows 2');
    const backAgain = await until('dragged back', () => names(page), (n) => n.join(', ') === 'All rows, All rows 3, All rows 2').catch(() => names(page));
    check('a pointer\'s drag after a finger\'s', backAgain.join(', ') === 'All rows, All rows 3, All rows 2', backAgain);
    await until('the order stored', () => entry(page), (e) => (e?.views ?? []).map((v) => v.name ?? 'All rows').join(', ') === 'All rows, All rows 3, All rows 2');
  }
  await page.reload();
  await ready(page);
  await page.click(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await until('the views back', () => views(page), (v) => v.length === 3, TIMEOUT);
  check("the dragged order kept across a reload", (await names(page)).join(', ') === 'All rows, All rows 3, All rows 2', await names(page));

  // A stop of DuckDB with kept views: back, the stored entry unchanged.
  await idle(page);
  const kept = (await stored(page))[SAMPLE_KEY];
  const stopAt = Date.now();
  await page.evaluate(() => (globalThis as Rigged).__tychoStopEngine!());
  await until('DuckDB stopped', () => page.evaluate(() => (globalThis as Rigged).__tychoWorkbench?.engine ?? ''), (e) => e !== 'ready').catch(() => null);
  await until('DuckDB back', () => page.evaluate(() => (globalThis as Rigged).__tychoWorkbench ?? null), (w) => w?.engine === 'ready' && w.recovery === 'running', TIMEOUT);
  await idle(page);
  const rewritten = (await stored(page))[SAMPLE_KEY];
  // The tab's own open (the kept row's press) is written at its next
  // write, which may be the recovery's: never a time of the recovery's.
  const changed = rewritten === kept ? [] : entryDiff(kept!, rewritten!);
  const opened = (JSON.parse(rewritten!) as { opened: number }).opened;
  check(
    "a stop of DuckDB with kept views: they come back as stored, the recovery's reopen no opening",
    (await names(page)).join(', ') === 'All rows, All rows 3, All rows 2' && changed.every((line) => line.startsWith('opened:')) && opened < stopAt,
    { changed, opened: opened - stopAt },
  );

  // The Connections section against what the browser holds; Forget everything.
  const section = await keptRows(page);
  const bytes = new TextEncoder().encode((await stored(page))[SAMPLE_KEY]!).length;
  const row2 = section.find((r) => /^gcat\.parquet/.test(r)) ?? '';
  const kb = Number(row2.match(/([\d.]+) KB/)?.[1] ?? NaN);
  check("the section's kept row against what the browser holds", /3 views/.test(row2) && Math.abs(kb - bytes / 1000) <= 0.06 && section.some((r) => /^The page's settings|^Settings|theme, the density/.test(r)), { section, bytes });
  await page.click('#connections [data-forget-all]');
  await page.click('#connections [data-forget-all-yes]');
  const all = await until('nothing stored', () => stored(page), (st) => Object.keys(st).length === 0).catch(() => stored(page));
  check('"Forget everything", asked once, leaves nothing stored, said', Object.keys(all).length === 0 && /Everything kept on this device was forgotten\./.test(await heard(page, /Everything kept/)), { all, news: await news(page) });

  // At a phone: Comfortable and no panel, whatever is stored; the theme kept.
  const phone = await run.context({ phone: true });
  page = await run.page(phone);
  await page.evaluate(() => localStorage.setItem('tycho:settings', JSON.stringify({ v: 1, theme: 'light', density: 'compact', left: true, right: true })));
  await page.reload();
  await ready(page);
  await openSample(page);
  const small = await panels(page);
  check('at a phone: Comfortable and no panel, the stored theme applied', small.theme === 'light' && !small.log && !small.columns, small);
}

// ------------------------------------------------------------- remote

/** A host of the script's own on another site (`127.0.0.1`, the page's
 *  `localhost`), serving the sample by range, as `remote.ts`' does. */
const SAMPLE_FILE = join(HERE, '../data/gcat.parquet');
const host = createServer((request, response) => {
  const cors = { 'Access-Control-Allow-Origin': '*', 'Access-Control-Expose-Headers': 'Content-Range, Content-Length, Accept-Ranges, Last-Modified', 'Access-Control-Allow-Headers': 'Range', 'Access-Control-Allow-Methods': 'GET, HEAD' };
  if (request.method === 'OPTIONS') return void response.writeHead(204, cors).end();
  if (new URL(request.url ?? '/', 'http://x').pathname !== '/gcat.parquet') return void response.writeHead(404, cors).end();
  const size = statSync(SAMPLE_FILE).size;
  const base = { ...cors, 'Content-Type': 'application/octet-stream', 'Accept-Ranges': 'bytes', 'Cache-Control': 'no-store', 'Last-Modified': 'Tue, 01 Dec 2026 00:00:00 GMT' };
  const wanted = /^bytes=(\d*)-(\d*)$/.exec(request.headers.range ?? '');
  if (!wanted) {
    response.writeHead(200, { ...base, 'Content-Length': size });
    return void (request.method === 'HEAD' ? response.end() : createReadStream(SAMPLE_FILE).pipe(response));
  }
  const start = wanted[1] === '' ? Math.max(0, size - Number(wanted[2])) : Number(wanted[1]);
  const stop = wanted[1] === '' || wanted[2] === '' ? size - 1 : Math.min(Number(wanted[2]), size - 1);
  response.writeHead(206, { ...base, 'Content-Range': `bytes ${start}-${stop}/${size}`, 'Content-Length': stop - start + 1 });
  if (request.method === 'HEAD') return void response.end();
  createReadStream(SAMPLE_FILE, { start, end: stop }).pipe(response);
});
await new Promise<void>((resolve) => host.listen(0, '127.0.0.1', resolve));
const HOST = `http://127.0.0.1:${(host.address() as { port: number }).port}`;
const ADDRESS = `${HOST}/gcat.parquet`;

/** The panel's views list as drawn, the shown one starred: where the page
 *  has no probes (the switch's reload lands on the page's own path). */
const listedViews = (page: Page) => page.evaluate(() => [...document.querySelectorAll('section[aria-label=Views] li[data-view]')].map((li) => `${li.querySelector('[data-view-name]')?.textContent?.trim() ?? ''}${li.querySelector('[aria-current=true]') ? '*' : ''}`));

const opened = (page: Page) => until('the remote file open', () => view(page), (v) => v?.source.kind === 'url' && v.source.name === 'gcat.parquet', TIMEOUT).then(() => idle(page));

async function remote(run: Run): Promise<void> {
  const { check } = run;
  // The switch on, the address typed: kept and linked.
  const first = await run.context();
  let page = await first.newPage();
  // The switch's own GET is refused (405) before its form posts: heard after.
  await turnSwitchOn(page, ORIGIN);
  // The switch's page boots before it's left (a boot left midway is
  // Firefox's uncaught AbortError, the harness's own).
  await ready(page);
  run.watch(page);
  await page.goto(PAGE);
  await ready(page);
  const box = page.locator('#first [role=combobox]');
  await box.click();
  await box.fill(ADDRESS);
  await box.press('Enter');
  await opened(page);
  await keep(page, true);
  await command(page, 'group orbit count');
  const copied = await copyLink(page);
  check("a remote file's link: its address, then its view", !!copied.link && copied.link.startsWith(`${ORIGIN}/#${ADDRESS}#view=a`), copied.link?.slice(0, 120));
  const key = 'tycho:views:url:gcat.parquet';
  await until('the remote entry stored', () => entry(page, key), (e) => e?.views.length === 2);
  check('its kept entry holds no address', !(await stored(page))[key]!.includes('127.0.0.1'));

  // Followed onto the strict page: the ask names the view; Allow opens both.
  const strict = await run.context();
  const follower = await run.page(strict, withProbes(copied.link!));
  const ask = await until('the ask', () => text(follower, '[data-ask]'), (t) => /With a view of it/.test(t), TIMEOUT).catch(() => text(follower, '[data-ask]'));
  check("on the strict page the built ask names the link's view under its address", /With a view of it:/.test(ask) && /by orbit/.test(ask), ask);
  await Promise.all([follower.waitForNavigation({ timeout: TIMEOUT }), follower.locator('[data-ask-allow]').click()]);
  // The switch's reload lands on the page's own path, with no probes: the
  // views are read from the list.
  await ready(follower);
  const listed = () => listedViews(follower);
  const shown = await until("the link's view in front", listed, (n) => n.join(', ') === 'All rows, by orbit*', TIMEOUT).catch(listed);
  const linkEntry = await entryWith(follower, /link's view/);
  check("Allow: the file opens with the link's view in front, the address alone after", shown.join(', ') === 'All rows, by orbit*' && linkEntry.origin === 'link' && (await hash(follower)) === `#${ADDRESS}`, { shown, entry: linkEntry, hash: await hash(follower) });
  await follower.reload();
  await ready(follower);
  const reopened = await until('the file open again', listed, (n) => n.length > 0, TIMEOUT).catch(listed);
  check("the tab's reload opens the file at once, the view not applied again", reopened.join(', ') === 'All rows*' && (await follower.locator('[data-ask]').count()) === 0, { reopened, ask: await text(follower, '[data-ask]') });
  await show(page, 'by orbit');

  // An address alone, as before: asked, then open, no view.
  const plain = await run.page(await run.context(), `${PAGE.replace(/#.*$/, '')}#${ADDRESS}`);
  await until('the ask', () => text(plain, '[data-ask]'), (t) => t.length > 0, TIMEOUT);
  await Promise.all([plain.waitForNavigation({ timeout: TIMEOUT }), plain.locator('[data-ask-allow]').click()]);
  await ready(plain);
  const alone = await until('the file open', () => listedViews(plain), (n) => n.length > 0, TIMEOUT).catch(() => listedViews(plain));
  check('an address alone still opens as before, no view', alone.join(', ') === 'All rows*' && (await hash(plain)) === `#${ADDRESS}`, { alone, hash: await hash(plain) });

  // The kept entry: listed by name with no address; its views back by that name.
  page = await run.page(first);
  const row = await until('the kept row', () => text(page, `[data-kept-file="${key}"]`), (t) => t.length > 0, TIMEOUT);
  check('the first screen lists the remote file by its name, no address', /^gcat\.parquet ?2 views · opened today/.test(row) && !row.includes('127.0.0.1'), row);
  const again = page.locator('#first [role=combobox]');
  await again.click();
  await again.fill(ADDRESS);
  await again.press('Enter');
  await opened(page);
  await until('the views back', () => views(page), (v) => v.length === 2, TIMEOUT).catch(() => null);
  check('its views come back as its address opens again', (await names(page)).join(', ') === 'All rows, by orbit' && /brought back/.test(await heard(page, /brought back/)), await names(page));
}

// ------------------------------------------------------------- phone

/** At a phone: the keep row in the top bar's list, the kept list, and a
 *  link's block, each pressed. */
async function phone(run: Run): Promise<void> {
  const { check } = run;
  const context = await run.context({ phone: true });
  let page = await run.page(context);
  await openSample(page);
  await page.click('[data-phone-views]');
  await page.waitForSelector('#views-dropdown [data-keep-switch]', { timeout: STEP });
  await page.locator('#views-dropdown [data-keep-switch]').click();
  await until('kept', () => storedViews(page), (k) => k.length === 1);
  const note = await until('the row kept', () => text(page, '#views-dropdown [data-keep]'), (t) => /Kept on this device/.test(t)).catch(() => text(page, '#views-dropdown [data-keep]'));
  check("at a phone the keep row is in the views' list, its switch kept", /Kept on this device/.test(note), note);
  await page.keyboard.press('Escape');
  await command(page, 'filter object_type = Payload');
  const was = await shot(page);
  await until('the filter stored', () => entry(page), (e) => !!e?.views[0]?.filters);
  page = await run.page(context);
  const row = page.locator(`[data-kept-file="${SAMPLE_KEY}"] [data-kept-open]`);
  await row.waitFor({ timeout: TIMEOUT });
  const box = await row.boundingBox();
  await row.click();
  await until('the view back', () => view(page), (v) => !!v?.filters?.length, TIMEOUT);
  const back = await shot(page);
  check('at a phone the kept row fits the screen, and its press brings the view back', !!box && box.x >= 0 && box.x + box.width <= 390 && back.state === was.state, { box, state: back.state === was.state ? 'same' : stateDiff(was.state, back.state) });
  const link = (await copyLink(page)).link!;
  const follower = await run.page(await run.context({ phone: true }), withProbes(link));
  await until("the link's block", () => block(follower), (t) => t.length > 0, TIMEOUT);
  const press = await follower.locator('[data-link-block] [data-action=sample]').boundingBox();
  await follower.locator('[data-link-block] [data-action=sample]').click();
  await until('the view in front', () => views(follower), (v) => v.length === 2 && v[1]!.current, TIMEOUT);
  check("at a phone the link's block takes its room, its press full width, and opens the view", !!press && press.width > 300, press);
}

// ------------------------------------------------------------- the run

const RUNS: Record<Scenario, ((run: Run) => Promise<void>) | null> = {
  kept,
  caps,
  tabs,
  other,
  link,
  outside,
  unbuilt,
  lost,
  retried,
  cases,
  remote,
  rest,
  phone,
};
const TYPES: Record<string, BrowserType> = { chromium, firefox, webkit };
for (const name of browsers) {
  const browser = await TYPES[name]!.launch();
  try {
    for (const scenario of only as Scenario[]) {
      const drive = RUNS[scenario];
      if (!drive) continue;
      const run = new Run(browser, name, scenario);
      const started = Date.now();
      try {
        await drive(run);
      } catch (error) {
        run.check('the scenario finished', false, error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error));
      }
      await run.close();
      console.log(`${name.padEnd(9)}${scenario.padEnd(8)} ${((Date.now() - started) / 1000).toFixed(0)} s`);
    }
  } finally {
    await browser.close();
  }
}
let failures = 0;
for (const outcome of outcomes) {
  if (!outcome.ok) failures += 1;
  console.log(`${outcome.browser.padEnd(9)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.scenario}: ${outcome.what}${outcome.detail ? `: ${outcome.detail}` : ''}`);
}
host.close();
console.log(`\nLeft for the Trash: ${scratch}`);
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
