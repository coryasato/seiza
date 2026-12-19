// A view's state as it is written, in bytes: what `__tychoView` publishes
// today (every column named, with its type), a shorter form written here by
// hand (a column named only where the view says something of it), and each
// as the text an address would carry (base64url, plain and compressed). The
// measurement the written form of a link and a kept view is decided from
// (`docs/DECISIONS.md`, "Scope"; the notes, `docs/research/tycho-kept-views.md`
// at the repo root). By hand, in Chromium, on the release build. It judges
// nothing: it prints each view, and the verdict is read from them.
//
// The short form is this script's, written before the crate has one:
// - `v`: its version; `name`: the view's name in the list;
// - `source`: its kind and name, and a CSV's corrections (`read`); no rows;
// - `columns`: only the columns with a width, a format, or hidden, by name,
//   in no order; no types (the file's are taken over them);
// - `order`: the shortest run of the drawn order's first names after which
//   the rest are as the file has them, and never shorter than the pinned
//   run (a pin names the columns it pins); left out while nothing moved and
//   nothing is pinned. No case below moves a column, so the script takes
//   the view's order as the file's and the run is the pinned run alone;
// - `pinned`, `filters`, `sort`, `of`, `shade`: as today.
//
// The cases, each in a fresh page that opened the file as a visitor's:
// - `all`: All rows, nothing done;
// - `filtered`: three filters and a sort;
// - `rows`: a group's rows, written as its keys' filters (what "Show rows"
//   of a pivot's cell makes: two filters);
// - `grouped`, `pivot`, `duplicates`: each a view of its own;
// - `arranged`: `filtered` with the first column pinned and two hidden;
// - `widths` (written here from `filtered`, not driven): every column given
//   a width, as a drag of each would write it: the form's worst case.
// The files: GCAT (`data/gcat.parquet`), a CSV of 1,000 columns (written to
// a temp directory, listed at the end and left there), a CSV with
// corrections (`data/fixtures-src/read/zeros.csv`), and, with `--remote`,
// GCAT from the page's own origin by its address, on the page in its
// remote state.
//
// Compressed twice: by the page's `CompressionStream('deflate-raw')` (what a
// browser has, asynchronous) and by Node's brotli at quality 11 (a bound on
// what a compressor in the wasm could do). `--browsers` reads the page's
// compression in Firefox and WebKit too, on one view, against Chromium's.
//
// Each case is printed and appended to a JSON Lines file in the gitignored
// `perf/results/raw/` (`--out` names another).
//
// `--address`, in the three browsers: a fragment of 2,000 to 2,100,000
// characters given to the page and read back; the switch's form posted with
// a long fragment, read after its redirect; and a link to a remote file on
// the strict page (nothing is asked of its host): when its ask is drawn
// against the first paint, and what the first screen's box does meanwhile.
//
// Usage: node apps/tycho/perf/view-sizes.ts [url] [--only <regex of file/case>]
//        [--remote] [--browsers] [--address] [--out file]

import { appendFileSync, mkdirSync, mkdtempSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { createHash } from 'node:crypto';
import { basename, join } from 'node:path';
import { brotliCompressSync, constants, deflateRawSync } from 'node:zlib';
import { chromium, firefox, webkit, type BrowserContext, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { turnSwitchOn } from './switch-on.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const flag = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at < 0 ? undefined : process.argv[at + 1];
};
const has = (name: string) => process.argv.includes(`--${name}`);
const only = flag('only') ? new RegExp(flag('only')!) : null;
const DATA = join(import.meta.dirname, '../data');
const out = flag('out') ?? join(import.meta.dirname, 'results/raw', `view-sizes-${new Date().toISOString().replaceAll(':', '-').slice(0, 19)}.jsonl`);
const TIMEOUT = 60_000;

interface Column {
  name: string;
  type: string;
  width?: number;
  format?: unknown;
  hidden?: boolean;
}
interface View {
  source: { kind: string; name: string; rows: number; read?: unknown };
  columns: Column[];
  pinned?: number;
  filters?: unknown[];
  sort?: unknown;
  of?: unknown;
  shade?: unknown;
}
type CheckGlobal = {
  __tychoView?: View | null;
  __tychoViews?: { views: { id: number; name: string }[]; tasks: unknown[]; current: number };
  __tychoCommand?: (text: string) => number;
  __tychoPin?: (columns: number) => void;
};

/** The short form (the header): `fileOrder` is the file's own column
 *  order, the view's where nothing was moved. */
function short(view: View, name: string | null, fileOrder: string[]): Record<string, unknown> {
  const drawn = view.columns.map((column) => column.name);
  // The shortest run of first names after which the rest are the file's
  // order, and at least the pinned run.
  let run = drawn.length;
  for (let from = drawn.length; from >= 0; from--) {
    const rest = drawn.slice(from);
    const theirs = fileOrder.filter((name) => rest.includes(name));
    if (rest.length === theirs.length && rest.every((name, i) => name === theirs[i])) run = from;
    else break;
  }
  run = Math.max(run, view.pinned ?? 0);
  const said = view.columns.filter((column) => column.width !== undefined || column.format !== undefined || column.hidden);
  return {
    v: 1,
    ...(name ? { name } : {}),
    source: { kind: view.source.kind, name: view.source.name, ...(view.source.read ? { read: view.source.read } : {}) },
    ...(said.length ? { columns: said.map(({ type: _type, ...rest }) => rest) } : {}),
    ...(run ? { order: drawn.slice(0, run) } : {}),
    ...(view.pinned ? { pinned: view.pinned } : {}),
    ...(view.filters ? { filters: view.filters } : {}),
    ...(view.sort ? { sort: view.sort } : {}),
    ...(view.of ? { of: view.of } : {}),
    ...(view.shade ? { shade: view.shade } : {}),
  };
}

const utf8 = (text: string) => Buffer.byteLength(text, 'utf8');
const b64 = (bytes: number) => Math.ceil((bytes * 4) / 3);
const brotli = (text: string) => brotliCompressSync(Buffer.from(text), { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length;
const deflateNode = (text: string) => deflateRawSync(Buffer.from(text), { level: 9 }).length;
/** `text` through the page's own `CompressionStream`, its bytes and its ms. */
const deflatePage = (page: Page, text: string): Promise<{ bytes: number; ms: number } | { error: string }> =>
  page.evaluate(async (text) => {
    try {
      const started = performance.now();
      const stream = new Blob([text]).stream().pipeThrough(new CompressionStream('deflate-raw'));
      const bytes = (await new Response(stream).arrayBuffer()).byteLength;
      return { bytes, ms: performance.now() - started };
    } catch (error) {
      return { error: error instanceof Error ? `${error.name}: ${error.message}` : String(error) };
    }
  }, text);

async function until<T>(what: string, get: () => Promise<T>, test: (value: T) => boolean, timeout = TIMEOUT): Promise<T> {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await get();
    if (test(value)) return value;
    if (Date.now() > end) throw new Error(`timed out: ${what}; at ${JSON.stringify(value)?.slice(0, 300)}`);
    await new Promise((r) => setTimeout(r, 150)); // wait: poll
  }
}
const state = (page: Page) =>
  page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const views = g.__tychoViews;
    return {
      view: g.__tychoView ? JSON.stringify(g.__tychoView) : null,
      tasks: views?.tasks.length ?? 0,
      views: views?.views.length ?? 0,
      name: views?.views.find((view) => view.id === views.current)?.name ?? null,
      loading: /loading|Reading|Counting|Filtering|Sorting/i.test(document.querySelector('[data-count]')?.textContent ?? ''),
    };
  });
/** The view at rest: no task, nothing loading, and the same text twice. */
async function rest(page: Page, what: string): Promise<{ view: View; name: string | null }> {
  let last = '';
  const settled = await until(
    `${what} at rest`,
    () => state(page),
    (s) => {
      const same = s.view !== null && s.view === last && s.tasks === 0 && !s.loading;
      last = s.view ?? '';
      return same;
    },
  );
  return { view: JSON.parse(settled.view!) as View, name: settled.name };
}
async function command(page: Page, line: string): Promise<void> {
  const before = await state(page);
  const sent = await page.evaluate((line) => (globalThis as CheckGlobal).__tychoCommand!(line), line);
  if (!sent) throw new Error(`"${line}" wasn't sent: the app isn't there`);
  // What the line changed is published: the view's text, or a view more.
  await until(`"${line}" to change the view`, () => state(page), (s) => s.view !== before.view || s.views !== before.views, 20_000);
}

interface Dataset {
  file: string;
  remote?: boolean;
  /** Sent before any case's own lines (a CSV's corrections). */
  first?: string[];
  cases: Record<string, string[]>;
}
const wideDir = mkdtempSync(join(tmpdir(), 'tycho-view-sizes-'));
const WIDE = join(wideDir, 'wide-1000.csv');
{
  const names = Array.from({ length: 1000 }, (_, i) => `reading_${String(i + 1).padStart(4, '0')}_value`);
  const rows = Array.from({ length: 50 }, (_, r) => names.map((_, c) => (r * 7 + c) % 97).join(','));
  writeFileSync(WIDE, `${names.join(',')}\n${rows.join('\n')}\n`);
}
const GCAT: Record<string, string[]> = {
  all: [],
  filtered: ['filter object_type = Payload', 'filter inclination_deg >= 90', 'filter mass_kg > 1000', 'sort launch_date desc'],
  rows: ['filter object_type = Payload', 'filter orbit is null'],
  grouped: ['group end_date by year count max(launch_date)'],
  pivot: ['group launch_date by year across orbit'],
  duplicates: ['duplicates owner'],
  arranged: ['filter object_type = Payload', 'filter inclination_deg >= 90', 'filter mass_kg > 1000', 'sort launch_date desc', 'hide jcat, cospar', 'pin 1'],
};
const DATASETS: Record<string, Dataset> = {
  gcat: { file: join(DATA, 'gcat.parquet'), cases: GCAT },
  wide: {
    file: WIDE,
    cases: {
      all: [],
      filtered: ['filter reading_0001_value > 10', 'filter reading_0500_value < 90', 'filter reading_1000_value >= 3', 'sort reading_0002_value desc'],
      grouped: ['group reading_0003_value count max(reading_0004_value)'],
      pivot: ['group reading_0003_value across reading_0005_value'],
      duplicates: ['duplicates reading_0006_value'],
      arranged: ['filter reading_0001_value > 10', 'hide reading_0007_value, reading_0008_value', 'pin 1'],
    },
  },
  corrected: {
    file: join(DATA, 'fixtures-src/read/zeros.csv'),
    first: ['read order_id as text, numbers decimal point'],
    cases: { all: [], filtered: ['filter amount > 10', 'filter city = Boston', 'filter units >= 1', 'sort amount desc'], grouped: ['group city sum(amount)'] },
  },
  ...(has('remote') ? { remote: { file: '', remote: true, cases: { all: [], filtered: GCAT.filtered!, pivot: GCAT.pivot! } } } : {}),
};

interface Sizes {
  file: string;
  case: string;
  columns: number;
  name: string | null;
  full: number;
  short: number;
  named: number;
  address: Record<string, number>;
  pageMs?: number;
  view?: unknown;
  written?: unknown;
}
const results: Sizes[] = [];
const samples: Record<string, string> = {};

async function sizes(page: Page, file: string, name: string, view: View, viewName: string | null): Promise<Sizes> {
  const full = JSON.stringify(view);
  const written = short(view, viewName, view.columns.map((column) => column.name));
  const text = JSON.stringify(written);
  const paged = await deflatePage(page, text);
  const pagedFull = await deflatePage(page, full);
  samples[`${file}/${name}`] = text;
  return {
    file,
    case: name,
    columns: view.columns.length,
    name: viewName,
    full: utf8(full),
    short: utf8(text),
    named: ((written.columns as unknown[] | undefined)?.length ?? 0) + ((written.order as unknown[] | undefined)?.length ?? 0),
    address: {
      'full, base64url': b64(utf8(full)),
      'full, page deflate': 'bytes' in pagedFull ? b64(pagedFull.bytes) : -1,
      'short, percent-encoded': encodeURIComponent(text).length,
      'short, base64url': b64(utf8(text)),
      'short, page deflate': 'bytes' in paged ? b64(paged.bytes) : -1,
      'short, node deflate 9': b64(deflateNode(text)),
      'short, brotli 11': b64(brotli(text)),
    },
    ...('ms' in paged ? { pageMs: paged.ms } : {}),
    view,
    written,
  };
}

async function open(context: BrowserContext, dataset: Dataset): Promise<Page> {
  const page = await context.newPage();
  page.on('console', (message) => {
    if (message.type() === 'error') console.log(`    console error: ${message.text().slice(0, 200)}`);
  });
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  if (dataset.remote) {
    const sample = readdirSync(join(import.meta.dirname, '../web/dist/assets')).find((name) => /^gcat[\w-]*\.parquet$/.test(name));
    if (!sample) throw new Error('no built sample in web/dist/assets: `just tycho build` first');
    await page.waitForFunction(() => Object.keys(document.querySelector('#first [role=combobox]') ?? {}).some((key) => key.startsWith('__react')), null, { timeout: TIMEOUT });
    const input = page.locator('#first [role=combobox]');
    await input.click();
    await input.fill(new URL(`/assets/${sample}`, url).href);
    await input.press('Enter');
  } else {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
    await chooser.setFiles(dataset.file);
  }
  await page.waitForFunction(() => !!(globalThis as CheckGlobal).__tychoView, null, { timeout: TIMEOUT });
  await rest(page, 'the file open');
  for (const line of dataset.first ?? []) {
    await command(page, line);
    await rest(page, `"${line}"`);
  }
  return page;
}

const browser = await chromium.launch();
mkdirSync(join(out, '..'), { recursive: true });
try {
  for (const [file, dataset] of Object.entries(DATASETS)) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    if (dataset.remote) {
      const page = await context.newPage();
      await turnSwitchOn(page, url.origin);
      await page.close();
    }
    for (const [name, lines] of Object.entries(dataset.cases)) {
      if (only && !only.test(`${file}/${name}`)) continue;
      let page: Page | null = null;
      try {
        page = await open(context, dataset);
        for (const line of lines) {
          if (line.startsWith('pin ')) await page.evaluate((n) => (globalThis as CheckGlobal).__tychoPin!(n), Number(line.slice(4)));
          else await command(page, line);
          await rest(page, `"${line}"`);
        }
        const { view, name: viewName } = await rest(page, `${file}/${name}`);
        const row = await sizes(page, file, name, view, viewName);
        results.push(row);
        appendFileSync(out, `${JSON.stringify(row)}\n`);
        if (name === 'filtered') {
          // The worst case of the form: a width on every column.
          const widened: View = { ...view, columns: view.columns.map((column, i) => ({ ...column, width: 96.5 + (i % 40) })) };
          const worst = await sizes(page, file, 'widths', widened, viewName);
          results.push(worst);
          appendFileSync(out, `${JSON.stringify(worst)}\n`);
        }
      } catch (error) {
        console.log(`${file}/${name}: ${error instanceof Error ? error.message : String(error)}`);
      } finally {
        await page?.close();
      }
    }
    await context.close();
  }
} finally {
  await browser.close();
}

const pad = (text: string | number, width: number) => String(text).padStart(width);
if (results.length) console.log(`\n${'file/case'.padEnd(22)}${pad('cols', 6)}${pad('full', 8)}${pad('short', 7)}${pad('names', 6)}  as an address: ${Object.keys(results[0]?.address ?? {}).join(' | ')}`);
for (const row of results) {
  console.log(`${`${row.file}/${row.case}`.padEnd(22)}${pad(row.columns, 6)}${pad(row.full, 8)}${pad(row.short, 7)}${pad(row.named, 6)}  ${Object.values(row.address).map((n) => pad(n, 7)).join(' ')}${row.pageMs === undefined ? '' : `  (${row.pageMs.toFixed(1)} ms)`}`);
}
if (results.length) console.log('\nThe short form of each, as written:');
for (const [name, text] of Object.entries(samples)) console.log(`  ${name}: ${text.length > 900 ? `${text.slice(0, 900)}… (${text.length} characters)` : text}`);

// One filter more, in bytes of the address: the form's own measure of "too
// large for a link".
const filtered = results.find((row) => row.file === 'gcat' && row.case === 'filtered');
if (filtered?.view) {
  const view = filtered.view as View;
  // Filters as a visitor's would differ: each on another column, a text
  // value or a number in turn (a hash's digits, so nothing repeats).
  const names = view.columns.map((column) => column.name);
  const word = (i: number) => createHash('sha256').update(String(i)).digest('hex');
  const made = (i: number) =>
    i % 2
      ? { column: names[i % names.length], op: '>', value: Number.parseInt(word(i).slice(0, 7), 16) / 100 }
      : { column: names[i % names.length], op: '=', value: `${word(i).slice(0, 6)} ${word(i).slice(6, 11)}` };
  console.log('\nGCAT, filters added to `filtered` (each on another column, its value unlike the others), as an address:');
  for (const count of [3, 10, 30, 100, 240, 1000]) {
    const more: View = { ...view, filters: [...(view.filters ?? []), ...Array.from({ length: Math.max(0, count - 3) }, (_, i) => made(i))] };
    const text = JSON.stringify(short(more, filtered.name, names));
    console.log(`  ${pad(count, 5)} filters: ${pad(utf8(text), 7)} bytes, base64url ${pad(b64(utf8(text)), 7)}, deflate ${pad(b64(deflateNode(text)), 6)}, brotli ${pad(b64(brotli(text)), 6)}`);
  }
}

if (has('browsers') && samples['gcat/filtered']) {
  console.log("\nThe page's `CompressionStream('deflate-raw')` on gcat/filtered's short form, and read back:");
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox], ['webkit', webkit]] as const) {
    const other = await type.launch();
    try {
      const page = await (await other.newContext()).newPage();
      await page.goto(url.href);
      const result = await page.evaluate(async (text) => {
        try {
          const started = performance.now();
          const packed = new Uint8Array(await new Response(new Blob([text]).stream().pipeThrough(new CompressionStream('deflate-raw'))).arrayBuffer());
          const packedMs = performance.now() - started;
          const back = await new Response(new Blob([packed]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).text();
          return { bytes: packed.length, packedMs, backMs: performance.now() - started - packedMs, same: back === text };
        } catch (error) {
          return { error: error instanceof Error ? `${error.name}: ${error.message}` : String(error) };
        }
      }, samples['gcat/filtered']!);
      console.log(`  ${name.padEnd(9)} ${JSON.stringify(result)}`);
    } finally {
      await other.close();
    }
  }
}
if (has('address')) {
  // A view as an address, in each browser: how long a fragment the page is
  // given whole, whether one rides the switch's form through its redirect
  // (as a file's address does: `web/src/frame/address.ts`, `allow`), and,
  // for a link to a remote file today, when its ask is drawn after the
  // first paint and what moves as it is.
  const plain = new URL(url);
  plain.search = '';
  for (const [name, type] of [['chromium', chromium], ['firefox', firefox], ['webkit', webkit]] as const) {
    const other = await type.launch();
    console.log(`\n${name}: a view as an address`);
    try {
      const lengths: string[] = [];
      for (const length of [2_000, 8_000, 32_000, 100_000, 1_000_000, 2_100_000]) {
        const context = await other.newContext();
        const page = await context.newPage();
        try {
          await page.goto(`${plain.href}#${'v'.repeat(length)}`, { timeout: 30_000 });
          const got = await page.evaluate(() => location.hash.length - 1);
          const drawn = await page.waitForFunction(() => performance.getEntriesByName('gpui:first-frame').length > 0, null, { timeout: 30_000 }).then(() => true, () => false);
          lengths.push(`${length}: ${got === length ? 'whole' : `${got} of it`}${drawn ? '' : ', NO first frame'}`);
        } catch (error) {
          lengths.push(`${length}: ${error instanceof Error ? error.message.split('\n')[0]!.slice(0, 80) : String(error)}`);
        }
        await context.close();
      }
      console.log(`  a fragment of N characters, read back by the page: ${lengths.join('; ')}`);

      // The switch's form, posted from the strict page with a fragment.
      for (const length of [2_000, 8_000, 32_000]) {
        const context = await other.newContext();
        const page = await context.newPage();
        const refused = await page.goto(new URL('/remote/on', plain).href);
        if (refused?.status() !== 405) throw new Error(`a GET of the switch answered ${refused?.status()}`);
        const fragment = `#https://example.com/data/file.parquet${'v'.repeat(length)}`;
        await Promise.all([
          page.waitForNavigation(),
          page.evaluate((action) => {
            const form = document.createElement('form');
            form.method = 'post';
            form.action = action;
            document.body.append(form);
            form.submit();
          }, `/remote/on${fragment}`),
        ]);
        const after = await page.evaluate(() => ({ hash: location.hash.length, remote: document.documentElement.hasAttribute('data-remote') }));
        console.log(`  the switch's redirect with a fragment of ${fragment.length}: ${after.hash === fragment.length ? 'carried whole' : `${after.hash} of it`}, the page ${after.remote ? 'remote' : 'STRICT'}`);
        await context.close();
      }

      // A link to a remote file, on the strict page: nothing is asked of
      // the host; the ask is the frame's, drawn once React is in.
      const context = await other.newContext({ viewport: { width: 1440, height: 900 } });
      const page = await context.newPage();
      await page.addInitScript(() => {
        const seen = { shifts: [] as { at: number; value: number }[], line: null as number | null, ask: null as number | null, box: [] as { at: number; top: number; height: number }[] };
        (globalThis as { __seen?: typeof seen }).__seen = seen;
        try {
          new PerformanceObserver((list) => {
            for (const entry of list.getEntries()) seen.shifts.push({ at: entry.startTime, value: (entry as PerformanceEntry & { value: number }).value });
          }).observe({ type: 'layout-shift', buffered: true });
        } catch {}
        const look = () => {
          const now = performance.now();
          if (seen.ask === null && document.querySelector('[data-ask]')) seen.ask = now;
          const box = document.querySelector('#first [role=combobox]')?.getBoundingClientRect();
          const last = seen.box.at(-1);
          if (box && (!last || last.top !== box.top || last.height !== box.height)) seen.box.push({ at: now, top: box.top, height: box.height });
          requestAnimationFrame(look);
        };
        requestAnimationFrame(look);
      });
      await page.goto(`${plain.href}#https://example.com/data/launches-2026.parquet`);
      await page.waitForSelector('[data-ask]', { timeout: TIMEOUT });
      const seen = await page.evaluate(() => ({
        ...(globalThis as unknown as { __seen: { shifts: { at: number; value: number }[]; ask: number | null; box: { at: number; top: number; height: number }[] } }).__seen,
        paint: performance.getEntriesByType('paint').map((entry) => `${entry.name} ${entry.startTime.toFixed(0)}`),
        frame: performance.getEntriesByName('gpui:first-frame').at(-1)?.startTime ?? null,
      }));
      const ms = (n: number | null) => (n === null ? 'never' : `${n.toFixed(0)} ms`);
      console.log(`  a link to a remote file, strict page: ${seen.paint.join(', ') || 'no paint entry'}; GPUI's first frame ${ms(seen.frame)}; the ask drawn ${ms(seen.ask)}`);
      console.log(`    the first box's place, each change: ${seen.box.map((box) => `${box.at.toFixed(0)} ms top ${box.top.toFixed(0)} height ${box.height.toFixed(0)}`).join(' → ')}`);
      console.log(`    layout shifts: ${seen.shifts.length ? seen.shifts.map((shift) => `${shift.value.toFixed(4)} at ${shift.at.toFixed(0)} ms`).join(', ') : 'none reported (Chromium alone reports them)'}`);
      await context.close();
    } catch (error) {
      console.log(`  stopped: ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`);
    } finally {
      await other.close();
    }
  }
}
console.log(`\nLeft on disk: ${wideDir} (${basename(WIDE)})`);
console.log(`Written to ${out}`);
