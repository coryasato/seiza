/**
 * What the page counts of its connections, for the Engine tab's
 * Connections section: collected here, since each source is the
 * browser's, and handed to the app in one call at most once a frame
 * (`App.page_counts`), which writes every word (`crate/src/trust.rs`;
 * `docs/DECISIONS.md`, "Scope", 2026-12-16, "The section's words and
 * figures…"):
 *
 * - **What came in:** the page's own requests, from a buffered Resource
 *   Timing observer registered after the first frame, and the document's
 *   own entry; DuckDB's worker's, from its own timeline through the
 *   watch (`engine/watch.ts`, `reportWorker`). Each of Tycho's origin's alone, by
 *   its address, its decoded size (the one size every browser gives
 *   alike). Another host's reads are the ledger's, never counted here.
 * - **What was refused:** each `securitypolicyviolation` on the page, its
 *   listener added as the entry module starts (this module is its second
 *   import), and the reports Chromium buffered before it, read once;
 *   DuckDB's worker's through the watch. Merged by host and directive, the
 *   address cut to its host here: text from outside, never more.
 * - **What is kept on the device:** the export directory's files, each with
 *   its size from its own file (`export.ts`, `exportKept`), read as the
 *   exports change them; and whether this tab's note holds an address.
 * - **Whether the page has loaded:** React in and the faces settled (one
 *   that failed counts); the app adds the engine locked.
 * - **DuckDB's wasm as it arrives,** through the engine's `loading`, and
 *   that it is all in, from the watch (its request listed, or DuckDB asked
 *   to open, whichever is heard): what the start does after it is
 *   timed for silence (`Workbench::start_spoke`).
 *
 * Nothing here reads the network or sends anything: a listener and an
 * observer are no request.
 */

import type { WorkerReport } from './engine/watch.ts';
import { OPENS_NOTE } from './frame/address.ts';
import xlsxFacts from 'virtual:tycho-xlsx';
import { exportKept, type Kept, onExportsChanged } from './frame/export.ts';
import { subscribe } from './frame/state.ts';

/** What the page hands the app, as JSON (`App.page_counts`): the crate
 *  reads it by these keys (`trust::Counts`), held to it by the frame's
 *  fixture. */
export interface PageCounts {
  /** The page's own host, as the section names it. */
  host: string;
  /** Each address of the page's own origin fetched this visit, once,
   *  with its decoded size; `worker`, DuckDB's worker fetched it. */
  fetched: { path: string; size: number; worker: boolean }[];
  /** Refused connections, merged by host and directive, in the order
   *  each was first heard. */
  blocked: { host: string; directive: string; count: number }[];
  /** The export directory's files; null where the browser gives no
   *  storage (a private window of Firefox or Safari). */
  kept: Kept[] | null;
  /** This tab's note holds the address it opened. */
  note: boolean;
  /** React is in and the faces have settled. */
  loaded: boolean;
  /** DuckDB's wasm, its bytes so far in the load under way. */
  duckdb: number;
  /** It is all in, in the load under way. */
  duckdbIn: boolean;
  /** The browser is WebKit (Safari, and every browser on iOS), some of
   *  whose versions report no connection refused in a worker. */
  webkit: boolean;
  /** DuckDB's worker has reported a refusal this visit, a worker started
   *  again's too. */
  workerRefused: boolean;
  /** The page's connection policy as Tycho's build writes it, for its
   *  state; null until React's chunk hands it in. */
  rule: string | null;
  /** What reads XLSX files, fetched apart at the first workbook or at the
   *  section's press: whether it is in. */
  xlsx: 'none' | 'loading' | 'failed' | 'in';
  /** Its size as it is served, the build's own figure; 0 where the build
   *  didn't say. */
  xlsxBytes: number;
}

const fetched = new Map<string, { size: number; worker: boolean }>();
const blocked = new Map<string, { host: string; directive: string; count: number }>();
let kept: Kept[] | null = null;
let reactIn = false;
let facesSettled = false;
let duckdb = 0;
let duckdbIn = false;
let workerRefused = false;
let rule: string | null = null;
let send: ((json: string) => void) | null = null;
let scheduled = false;

/** The schemes of a connection: a refusal of any other address (`data:`,
 *  `blob:`) or of none (the browser's `inline` or `eval`, an extension's
 *  injected script) is no connection, and the Connections section counts
 *  connections alone. */
const CONNECTIONS = new Set(['http:', 'https:', 'ws:', 'wss:']);

/** A refused address cut to what the section shows of it, its host (and
 *  port); null where the refusal was no connection. */
export function hostOf(address: string): string | null {
  try {
    const url = new URL(address);
    return CONNECTIONS.has(url.protocol) && url.host ? url.host.slice(0, 253) : null;
  } catch {
    return null;
  }
}

/** XLSX support, as the section says it (`crate/src/trust.rs`,
 *  `Support`). */
let xlsx: PageCounts['xlsx'] = 'none';
let loadXlsx: (() => Promise<unknown>) | null = null;

/** What reads XLSX files is being fetched, is in, or couldn't be: told by
 *  whoever fetches it (`xlsx/book.ts`, and `main.ts` for its chunk). Once
 *  in, it stays in. */
export function reportXlsx(state: PageCounts['xlsx']): void {
  if (xlsx === state || xlsx === 'in') return;
  xlsx = state;
  changed();
}

/** How the section's press fetches it (`main.ts`). */
export function setXlsxLoader(load: () => Promise<unknown>): void {
  loadXlsx = load;
}

/** The section's press: "Load it", or "Try again". */
export function loadXlsxSupport(): void {
  loadXlsx?.().catch(() => undefined);
}

function refused(address: string, directive: string): void {
  const host = hostOf(address);
  if (host === null) return;
  const kind = directive.slice(0, 64);
  const key = `${host}\0${kind}`;
  const known = blocked.get(key);
  if (known) known.count += 1;
  else blocked.set(key, { host, directive: kind, count: 1 });
  changed();
}

/** This origin's address of `name`, or null for another's (or a `blob:`
 *  or `data:` one). A chunk asked for again after a failed import
 *  (`?retry=N`: React's, `main.ts`; the engine's, its bridge) is the same
 *  file: the query is dropped. */
function ownPath(name: string): string | null {
  try {
    const url = new URL(name, location.href);
    if ((url.protocol !== 'https:' && url.protocol !== 'http:') || url.origin !== location.origin) return null;
    url.searchParams.delete('retry');
    return url.pathname + url.search;
  } catch {
    return null;
  }
}

/** Whether a timeline entry fetched anything: its status where the
 *  browser gives one (2xx or 3xx), else a body or bytes over the wire. A
 *  request that failed (the network cut) leaves an entry with neither. */
function arrived(entry: PerformanceResourceTiming): boolean {
  const status = (entry as { responseStatus?: number }).responseStatus;
  if (typeof status === 'number' && status > 0) return status < 400;
  return (entry.decodedBodySize || 0) > 0 || (entry.transferSize || 0) > 0;
}

function fetchedOne(name: string, given: number, worker: boolean): void {
  const path = ownPath(name);
  if (path === null) return;
  // A browser without the field gives undefined: 0, never a missing key.
  const size = Number.isFinite(given) && given > 0 ? given : 0;
  const known = fetched.get(path);
  // One address once: WebKit may list it twice, a revalidation with no body.
  if (known && known.size >= size) return;
  fetched.set(path, { size, worker: worker || (known?.worker ?? false) });
  changed();
}

function changed(): void {
  if (!send || scheduled) return;
  scheduled = true;
  requestAnimationFrame(flush);
}

function noted(): boolean {
  try {
    return sessionStorage.getItem(OPENS_NOTE) !== null;
  } catch {
    return false;
  }
}

/** WebKit, by its user agent: Safari's, and every browser's on iOS
 *  (`CriOS`, `FxiOS`), none of which says `Chrome/` or `Firefox/`. */
const isWebKit = (): boolean => /AppleWebKit\//.test(navigator.userAgent) && !/(Chrome|Chromium|Firefox|Edg)\//.test(navigator.userAgent);

function flush(): void {
  scheduled = false;
  const counts: PageCounts = {
    host: location.host,
    fetched: [...fetched].map(([path, { size, worker }]) => ({ path, size, worker })),
    blocked: [...blocked.values()].map((row) => ({ ...row })),
    kept,
    note: noted(),
    loaded: reactIn && facesSettled,
    duckdb,
    duckdbIn,
    webkit: isWebKit(),
    workerRefused,
    rule,
    xlsx,
    xlsxBytes: xlsxFacts.bytes,
  };
  send?.(JSON.stringify(counts));
}

/** As the entry module starts (`main.ts` imports this second, after
 *  `first.ts`): the page's refusals heard from here on, and those
 *  Chromium buffered before, read once. Firefox and WebKit buffer none, so
 *  a refusal before this module runs isn't shown there. */
function listen(): void {
  document.addEventListener('securitypolicyviolation', (event) => refused(event.blockedURI, event.effectiveDirective || event.violatedDirective));
  const Observer = (globalThis as { ReportingObserver?: typeof ReportingObserver }).ReportingObserver;
  if (!Observer) return;
  try {
    const observer = new Observer(() => {}, { types: ['csp-violation'], buffered: true });
    observer.observe();
    // The buffered reports are queued as it observes: taken at once, they
    // are those before the listener, never one it hears too.
    for (const report of observer.takeRecords()) {
      const body = report.body as { blockedURL?: string; effectiveDirective?: string } | null;
      if (body) refused(body.blockedURL ?? '', body.effectiveDirective ?? '');
    }
    observer.disconnect();
  } catch {
    // No buffered reports here.
  }
}
if (typeof document !== 'undefined') listen();

/** What DuckDB's worker reported (the watch, `engine/watch.ts`), its own
 *  requests and refusals, a worker started again's too. */
export function reportWorker(report: WorkerReport): void {
  if (report.kind === 'opening') {
    duckdbIn = true;
    changed();
  } else if (report.kind === 'fetched') {
    // Its one wasm but the extensions, which it asks for once it's open.
    const path = ownPath(report.url) ?? '';
    if (path.endsWith('.wasm') && !path.endsWith('.duckdb_extension.wasm')) {
      duckdbIn = true;
      changed();
    }
    fetchedOne(report.url, report.size, true);
  } else {
    // A refused connection alone proves the line wrong: a browser may
    // report the worker's other refusals (`blob:`, `eval`) and not those.
    // `refused` then hands the flag in with the count it changes.
    if (hostOf(report.url) !== null) workerRefused = true;
    refused(report.url, report.directive);
  }
}

/** DuckDB's wasm, its bytes so far (the engine's `loading`): 0 as a load
 *  starts. */
export function reportLoading(bytes: number): void {
  duckdb = bytes;
  if (bytes === 0) duckdbIn = false;
  changed();
}

/** React's chunk is in, and hands in the page's rule as the build writes
 *  it. */
export function reactLoaded(text: string): void {
  reactIn = true;
  rule = text;
  changed();
}

/** The faces loaded after the first frame have each loaded or failed. */
export function facesLoaded(): void {
  facesSettled = true;
  changed();
}

/** Each read of the storage numbered: one started earlier and ending
 *  later never overwrites a newer reading. */
let keptReads = 0;
async function readKept(): Promise<void> {
  const read = ++keptReads;
  const reading = await exportKept();
  if (read !== keptReads) return;
  kept = reading;
  changed();
}

/**
 * After the first frame, once the app takes calls: the page's timeline
 * observed (buffered, so nothing before is lost), the document's own
 * entry, the storage read now and as exports change it, and the counts
 * sent from now on, at most once a frame.
 */
export function startCounting(to: (json: string) => void): void {
  send = to;
  const navigation = performance.getEntriesByType('navigation')[0] as PerformanceNavigationTiming | undefined;
  if (navigation) fetchedOne(navigation.name, navigation.decodedBodySize, false);
  try {
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries() as PerformanceResourceTiming[]) if (arrived(entry)) fetchedOne(entry.name, entry.decodedBodySize, false);
    }).observe({ type: 'resource', buffered: true });
  } catch {
    // No timeline: nothing fetched is counted.
  }
  onExportsChanged(() => void readKept());
  void readKept();
  // Back to this tab: another may have changed the storage meanwhile.
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') void readKept();
  });
  // The tab's note follows the file from a URL, which the frame says.
  let note = noted();
  subscribe(() => {
    if (noted() === note) return;
    note = !note;
    changed();
  });
  changed();
}

/** The section shown or its door pressed (`connections.tsx`): read again,
 *  since another tab may have changed the storage. */
export const readStoredAgain = (): void => void readKept();
