// Smoke check: the page paints in Chromium, Firefox, and WebKit with no
// console errors, the page is cross-origin isolated, and every resize ends
// with a canvas that followed the table's slot (CSS box and backing store)
// and is painted: the page opens with `?perf`, so the panel draws on the
// canvas, at its right. Each first frame's time is printed, stored nowhere,
// and judged against nothing.
//
// Rule 2 (root CLAUDE.md), in Chromium on a release build: no request
// outside the first-paint set (the document, the entry JS and CSS, the app
// wasm, the UI font) starts before `gpui:first-frame`: React, which loads
// after it, included. The page's own requests come
// from Resource Timing, on the marks' clock; its workers' (DuckDB's wasm)
// from Playwright's network events. On the dev server, whose module graph
// isn't the build's, this part is skipped and says so. --control starts a
// request as the page loads (an init script's fetch): Chromium must fail,
// and on that request alone (its 404's console error and every other check
// don't count), so the control shows the early-request check catching it.
//
// The page's two states (`worker/src/switch.ts`): strict by default;
// --remote turns the switch first as a visitor does, by a form's POST to
// its endpoint from a page of the same origin (the endpoint's own refusal
// of a GET, so the app doesn't start and get cut off), whichever server
// answers: the Worker or the dev and preview servers, each with its cookie.
// In either, the page must carry its state's mark (`data-remote` on the
// root, or none), and no request may leave the page's origin in the whole
// run: nothing is pressed, so nothing may reach another host.
//
// The instructions (`/llms.txt`, and the schema, `/llms-actions.json`):
// named in each state's document as served, before anything loads (the
// head's `<link rel="alternate">` and the link under the first screen's
// box), and requested by the page never, in the whole run, in every
// browser.
//
// The paging switches (`crate/src/table.rs`, `CHECK_PAGING`), in Chromium:
// the page opened with `?page=7&prefetch=0&budget_mib=1&drag_settle_ms=1`
// in its address and the sample opened, its first page is the table's
// default, never 7 rows: a link can't set the paging. Its control: the
// same `page` set by an init script, as `remote-cost.ts` and `remote.ts`
// set it, makes the first page 7 rows. Skipped with --control.
// Usage: node apps/tycho/perf/smoke.ts [url] [--out <dir>] [--control] [--remote]

import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, firefox, webkit, type BrowserType, type LaunchOptions, type Page, type Request } from '@playwright/test';

const FIRST_FRAME_MARK = 'gpui:first-frame';
/** What first paint may wait on in the release build, by path. */
const FIRST_PAINT_REQUESTS = [/^\/$/, /^\/index\.html$/, /^\/assets\/index-[\w-]+\.js$/, /^\/assets\/frame-[\w-]+\.css$/, /^\/assets\/tycho_bg-[\w-]+\.wasm$/, /^\/assets\/IBMPlexSans-Regular-[\w-]+\.ttf$/];
/** How long after the first frame to keep listening, so a request that
 *  started before it but was reported late is still seen. */
const SETTLE_MS = 1000;
const url = process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/';
const outIndex = process.argv.indexOf('--out');
const outDir = outIndex > 0 ? process.argv[outIndex + 1] : undefined;
if (outDir) mkdirSync(outDir, { recursive: true });
const control = process.argv.includes('--control');
/** The control's request: no such file, so its 404 logs a console error,
 *  which `--control` leaves out of the verdict. */
const CONTROL_PATH = '/assets/engine-control.js';
const remote = process.argv.includes('--remote');
/** The switch's endpoint (`worker/src/switch.ts`, `SWITCH_ON`). */
const SWITCH_ON = '/remote/on';

const RESIZES = [
  { width: 1440, height: 900 },
  { width: 1024, height: 700 },
  { width: 640, height: 480 },
  { width: 1600, height: 1000 },
  { width: 1440, height: 900 },
];

interface Result {
  browser: string;
  firstFrameMs: number | null;
  crossOriginIsolated: boolean;
  consoleErrors: string[];
  blankFrames: string[];
  sizeMismatches: string[];
  dpr: number | null;
  backingRatio: number | null;
  /** Chromium on a release build: requests outside the first-paint set that
   *  started before the first frame. Null where it wasn't checked. */
  earlyRequests: string[] | null;
  /** Whether the page carried the remote state's mark. */
  marked: boolean | null;
  /** Requests to any origin but the page's, in the whole run. */
  elsewhere: string[];
  /** The page's requests for the instructions or the schema, in the whole
   *  run: none, ever. */
  instructions: string[];
  /** The served document lacks the head's link or the first screen's. */
  unnamed: string[];
  error?: string;
}

interface CanvasSize {
  cssWidth: number;
  cssHeight: number;
  width: number;
  height: number;
  /** The table's slot, which the canvas fills, in CSS pixels. */
  slot: { x: number; y: number; width: number; height: number };
}

async function canvasSize(page: Page): Promise<CanvasSize | null> {
  return page.evaluate(() => {
    const slot = document.getElementById('table-slot');
    const element = slot?.querySelector('canvas');
    if (!slot || !element) return null;
    const rect = element.getBoundingClientRect();
    const box = slot.getBoundingClientRect();
    return { cssWidth: rect.width, cssHeight: rect.height, width: element.width, height: element.height, slot: { x: box.x, y: box.y, width: box.width, height: box.height } };
  });
}

/** Whether the canvas followed a resize: its CSS box fills the table's slot,
 *  and its backing store kept the same backing/CSS ratio it had at first
 *  paint. A canvas that failed to shrink or grow, or kept a stale backing
 *  image, fails here even when the screenshot looks painted. The ratio is
 *  compared to itself rather than to devicePixelRatio, because DPR emulation
 *  isn't consistent across engines (see ENGINES). */
function followsResize(canvas: CanvasSize | null, ratio: number): string | null {
  if (!canvas) return 'no canvas in the table\'s slot';
  const size = canvas.slot;
  const expected = { width: Math.round(size.width * ratio), height: Math.round(size.height * ratio) };
  const ok =
    Math.abs(canvas.cssWidth - size.width) <= 1 &&
    Math.abs(canvas.cssHeight - size.height) <= 1 &&
    Math.abs(canvas.width - expected.width) <= Math.ceil(ratio) &&
    Math.abs(canvas.height - expected.height) <= Math.ceil(ratio);
  return ok
    ? null
    : `css ${canvas.cssWidth}x${canvas.cssHeight}, backing ${canvas.width}x${canvas.height}, expected backing ${expected.width}x${expected.height}`;
}

/** Decodes a PNG in the page and reports whether the canvas drew at its
 *  right, where the perf panel is: a column 24 CSS px in from the slot's
 *  right edge, down the slot. A blank canvas leaves it bare page
 *  background, one color top to bottom. */
async function isPainted(page: Page, png: Buffer, slot: CanvasSize['slot']): Promise<boolean> {
  return page.evaluate(async ({ base64, slot }) => {
    const image = new Image();
    image.src = `data:image/png;base64,${base64}`;
    await image.decode();
    const canvas = new OffscreenCanvas(image.width, image.height);
    const context = canvas.getContext('2d')!;
    context.drawImage(image, 0, 0);
    const scale = image.width / innerWidth;
    const column = context.getImageData(Math.round((slot.x + slot.width - 24) * scale), Math.round(slot.y * scale), 1, Math.round(slot.height * scale)).data;
    const [r, g, b] = [column[0], column[1], column[2]];
    for (let i = 4; i < column.length; i += 4) {
      if (Math.abs(column[i]! - r!) + Math.abs(column[i + 1]! - g!) + Math.abs(column[i + 2]! - b!) > 6) {
        return true;
      }
    }
    return false;
  }, { base64: png.toString('base64'), slot });
}

/**
 * Each engine runs where its devicePixelRatio and the canvas's
 * device-pixel-content-box agree, since gpui_platform_web sizes the backing store
 * from the latter:
 * - Chromium at DPR 1. Under DPR-2 emulation (old and new headless), the
 *   device-pixel-content-box reports CSS pixels, so GPUI draws 2× layout into
 *   a 1× backing store. `--force-device-scale-factor=2` flips it the other way
 *   (DPR reads 1, the box reads 2×). Measurements get a real DPR 2 by hiding
 *   `devicePixelContentBoxSize` (`shared-web/perf/`); smoke keeps Chromium on
 *   the unshimmed path, so it checks the code path real Chrome uses.
 * - Firefox at DPR 2 through `layout.css.devPixelsPerPx`. Playwright's
 *   `deviceScaleFactor` isn't reliably honored there.
 * - WebKit at DPR 2 through `deviceScaleFactor`, which it honors.
 */
const firstPaintRequest = (url: string) => FIRST_PAINT_REQUESTS.some((pattern) => pattern.test(new URL(url).pathname));

/** Requests outside the first-paint set that started before the first frame,
 *  or null on a page that isn't a release build (no hashed entry script). */
async function earlyRequests(page: Page, network: Map<Request, { url: string; wallMs: number }>, firstFrameMs: number): Promise<string[] | null> {
  // wait: fixed, a span to hear late-reported requests
  await page.waitForTimeout(SETTLE_MS);
  const { timeOrigin, resources } = await page.evaluate(() => ({
    timeOrigin: performance.timeOrigin,
    resources: performance.getEntriesByType('resource').map((entry) => ({ url: entry.name, startMs: entry.startTime })),
  }));
  if (!resources.some((r) => /\/assets\/index-[\w-]+\.js$/.test(new URL(r.url).pathname))) return null;
  const requests = [
    ...resources,
    ...[...network.values()].filter((r) => !resources.some((resource) => resource.url === r.url)).map((r) => ({ url: r.url, startMs: r.wallMs - timeOrigin })),
  ];
  return requests
    .filter((r) => !/^(data|blob):/.test(r.url) && !firstPaintRequest(r.url) && r.startMs < firstFrameMs)
    .map((r) => `${new URL(r.url).pathname} at ${r.startMs.toFixed(1)} ms (first frame ${firstFrameMs.toFixed(1)} ms)`);
}

const ENGINES: { name: string; type: BrowserType; launch: LaunchOptions; deviceScaleFactor: number }[] = [
  { name: 'chromium', type: chromium, launch: {}, deviceScaleFactor: 1 },
  { name: 'firefox', type: firefox, launch: { firefoxUserPrefs: { 'layout.css.devPixelsPerPx': '2' } }, deviceScaleFactor: 1 },
  { name: 'webkit', type: webkit, launch: {}, deviceScaleFactor: 2 },
];

async function run({ name, type, launch, deviceScaleFactor }: (typeof ENGINES)[number]): Promise<Result> {
  // Screenshots taken in this browser: as many of WebKit's refusals of
  // Playwright's own `<style>` are dropped (`PLAYWRIGHTS_STYLE`).
  let screenshots = 0;
  const result: Result = {
    browser: name,
    firstFrameMs: null,
    crossOriginIsolated: false,
    consoleErrors: [],
    blankFrames: [],
    sizeMismatches: [],
    dpr: null,
    backingRatio: null,
    earlyRequests: null,
    marked: null,
    elsewhere: [],
    instructions: [],
    unnamed: [],
  };
  const browser = await type.launch(launch);
  try {
    const context = await browser.newContext({ viewport: RESIZES[0], deviceScaleFactor });
    if (control) await context.addInitScript((path) => void fetch(path).catch(() => {}), CONTROL_PATH);
    const target = new URL(url);
    if (remote) {
      // A page of its own, closed after: the redirect starts the app there,
      // which the checked page's listeners never hear.
      const page = await context.newPage();
      const refused = await page.goto(new URL(SWITCH_ON, target).href);
      if (refused?.status() !== 405) throw new Error(`a GET of ${SWITCH_ON} answered ${refused?.status()}, not the switch's 405`);
      const [turned] = await Promise.all([
        page.waitForNavigation(),
        page.evaluate((action) => {
          const form = document.createElement('form');
          form.method = 'post';
          form.action = action;
          document.body.append(form);
          form.submit();
        }, SWITCH_ON),
      ]);
      if (!turned?.ok()) throw new Error(`the switch's form answered ${turned?.status()}`);
      // The Worker's cookie is `Secure`: over http, WebKit keeps none
      // (`wrangler dev`), so run the remote state there in Chromium and
      // Firefox, or over https.
      if (!(await page.evaluate(() => document.documentElement.hasAttribute('data-remote')))) {
        throw new Error(`the switch's redirect came back strict: the browser kept no cookie from it${target.protocol === 'http:' ? ' (a Secure cookie over http?)' : ''}`);
      }
      await page.close();
    }
    const page = await context.newPage();
    // Playwright's WebKit adds a `<style>` to the page for each screenshot
    // (`body {}`, to keep animations in step), which the page's policy
    // refuses (`style-src 'self'`) with a console error: Playwright's, not
    // the page's. Its console event may land after the screenshot resolves,
    // so the refusals are counted, and at most one a screenshot is dropped
    // once the run ends (`screenshots`); any beyond that count stays.
    page.on('console', (message) => {
      if (message.type() === 'error') result.consoleErrors.push(message.text());
    });
    page.on('pageerror', (error) => result.consoleErrors.push(`pageerror: ${error.message}`));
    // Every request Playwright saw, workers' included, with a wall-clock start:
    // when Playwright reported it (a few ms late at most), then the browser's
    // own start once it finishes.
    const network = new Map<Request, { url: string; wallMs: number }>();
    page.on('request', (request) => {
      network.set(request, { url: request.url(), wallMs: Date.now() });
      if (!/^(data|blob):/.test(request.url()) && new URL(request.url()).origin !== target.origin) result.elsewhere.push(request.url());
      if (/^\/llms(-actions\.json|\.txt)$/.test(new URL(request.url()).pathname)) result.instructions.push(request.url());
    });
    page.on('requestfinished', (request) => {
      const entry = network.get(request);
      const start = request.timing().startTime;
      if (entry && start > 0) entry.wallMs = start;
    });

    // The panel draws on the canvas: what `isPainted` looks for.
    target.searchParams.set('perf', '');
    const served = await (await page.goto(target.href))?.text();
    if (!/<link rel="alternate" type="text\/plain" href="\/llms\.txt"/.test(served ?? '')) result.unnamed.push("the head's link");
    if (!/<a href="\/llms\.txt" target="_blank" rel="noreferrer" data-instructions=""/.test(served ?? '')) result.unnamed.push("the first screen's link");
    result.firstFrameMs = await page
      .waitForFunction(
        (mark) => performance.getEntriesByName(mark, 'mark')[0]?.startTime ?? false,
        FIRST_FRAME_MARK,
        { timeout: 120_000, polling: 50 },
      )
      .then((handle) => handle.jsonValue() as Promise<number>)
      .catch(() => null);
    if (name === 'chromium' && result.firstFrameMs !== null) result.earlyRequests = await earlyRequests(page, network, result.firstFrameMs);
    result.crossOriginIsolated = await page.evaluate(() => self.crossOriginIsolated);
    result.marked = await page.evaluate(() => document.documentElement.hasAttribute('data-remote'));
    result.dpr = await page.evaluate(() => devicePixelRatio);

    const initial = await canvasSize(page);
    const ratio = initial && initial.cssWidth > 0 ? initial.width / initial.cssWidth : 1;
    result.backingRatio = ratio;
    for (const size of RESIZES) {
      await page.setViewportSize(size);
      // GPUI redraws in its ResizeObserver's callback; until a frame has
      // passed, WebKit's screenshot can hold the last size's image,
      // stretched.
      await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      screenshots += 1;
      const png = await page.screenshot();
      const label = `${size.width}x${size.height}`;
      if (outDir) writeFileSync(join(outDir, `${name}-${label}.png`), png);
      const canvas = await canvasSize(page);
      if (!canvas || !(await isPainted(page, png, canvas.slot))) result.blankFrames.push(label);
      const mismatch = followsResize(canvas, ratio);
      if (mismatch) result.sizeMismatches.push(`${label}: ${mismatch}`);
    }
  } catch (error) {
    result.error = error instanceof Error ? error.message.split('\n')[0] : String(error);
  } finally {
    await browser.close();
  }
  if (name === 'webkit') {
    let dropped = 0;
    result.consoleErrors = result.consoleErrors.filter((error) => !(error.startsWith(PLAYWRIGHTS_STYLE) && dropped++ < screenshots));
  }
  return result;
}

/** WebKit's words for the `<style>` Playwright adds at each screenshot. */
const PLAYWRIGHTS_STYLE = 'Refused to apply a stylesheet because';

const results: Result[] = [];
for (const engine of ENGINES) {
  results.push(await run(engine));
}

/** The paging switches a link could carry, which the app must not read
 *  from its address (`crate/src/table.rs`, `CHECK_PAGING`). */
const LINK_PAGING = 'page=7&prefetch=0&budget_mib=1&drag_settle_ms=1';
/** The rows of the sample's first page read, in Chromium: the page opened
 *  with the paging switches in its address, and `init`'s paging set by an
 *  init script before the app starts (the control), its page SQL's
 *  `file_row_number` range read off the bridge (`?bench`). */
async function firstPageRows(init: Record<string, number> | null): Promise<number | string> {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ viewport: RESIZES[0] });
    await context.addInitScript((init) => {
      const g = globalThis as { __tychoPaging?: Record<string, number>; __checkPages?: string[] };
      if (init) g.__tychoPaging = init;
      g.__checkPages = [];
      let bridge: { query: (sql: string, ...rest: unknown[]) => unknown } | undefined;
      Object.defineProperty(globalThis, '__tychoBridge', {
        configurable: true,
        get: () => bridge,
        set(value) {
          const query = value.query.bind(value);
          value.query = (sql: string, ...rest: unknown[]) => {
            if (sql.includes('EXCLUDE (file_row_number)')) g.__checkPages!.push(sql);
            return query(sql, ...rest);
          };
          bridge = value;
        },
      });
    }, init);
    const page = await context.newPage();
    const target = new URL(url);
    target.search = `?bench&${LINK_PAGING}`;
    await page.goto(target.href);
    await page.waitForFunction((mark) => performance.getEntriesByName(mark, 'mark').length > 0, FIRST_FRAME_MARK, { timeout: 60_000 });
    await page.click('#first [data-action=sample]');
    const handle = await page.waitForFunction(
      () => (globalThis as { __checkPages?: string[] }).__checkPages!.find((sql) => /file_row_number >= 0 AND/.test(sql)),
      null,
      { timeout: 60_000 },
    );
    const sql = (await handle.jsonValue()) as string;
    const range = /file_row_number >= (\d+) AND file_row_number < (\d+)/.exec(sql);
    return range ? Number(range[2]) - Number(range[1]) : `no range in ${sql.slice(0, 160)}`;
  } catch (error) {
    return (error as Error).message.split('\n')[0]!;
  } finally {
    await browser.close();
  }
}

// The paging switches refused from an address alone: the sample's first
// page is the table's default whatever the link says, and its control, the
// same switch set by an init script as a check sets it, is taken.
let pagingFailed = false;
if (!control) {
  const linked = await firstPageRows(null);
  const set = await firstPageRows({ page: 7 });
  const refused = typeof linked === 'number' && linked !== 7;
  const taken = set === 7;
  pagingFailed = !refused || !taken;
  console.log(
    `${refused && taken ? 'PASS' : 'FAIL'} paging  the address's \`${LINK_PAGING}\` refused (first page ${linked} rows), ` +
      `the init script's \`page: 7\` taken (first page ${set} rows)`,
  );
}

let failed = false;
for (const r of results) {
  // --control: a run fails only where the early-request check caught the
  // control's request (Chromium); a browser that doesn't run it passes.
  const caught = (r.earlyRequests ?? []).some((request) => request.startsWith(`${CONTROL_PATH} `));
  const ok = control
    ? !caught
    : !r.error &&
      r.firstFrameMs !== null &&
      r.crossOriginIsolated &&
      r.consoleErrors.length === 0 &&
      r.blankFrames.length === 0 &&
      r.sizeMismatches.length === 0 &&
      (r.earlyRequests ?? []).length === 0 &&
      r.marked === remote &&
      r.elsewhere.length === 0 &&
      r.instructions.length === 0 &&
      r.unnamed.length === 0;
  failed ||= !ok;
  console.log(
    `${ok ? 'PASS' : 'FAIL'} ${r.browser.padEnd(8)} dpr=${r.dpr} backing=${r.backingRatio}x first-frame=${r.firstFrameMs?.toFixed(0) ?? '—'}ms ` +
      `crossOriginIsolated=${r.crossOriginIsolated} consoleErrors=${r.consoleErrors.length} ` +
      `blankFrames=${r.blankFrames.length} sizeMismatches=${r.sizeMismatches.length} ` +
      `state=${r.marked === null ? '—' : r.marked ? 'remote' : 'strict'}${r.marked !== null && r.marked !== remote ? ` (expected ${remote ? 'remote' : 'strict'})` : ''} elsewhere=${r.elsewhere.length} instructions=${r.instructions.length} named=${r.unnamed.length === 0}` +
      (r.browser === 'chromium' ? ` requestsBeforeFirstFrame=${r.earlyRequests === null ? 'skipped (not a release build)' : r.earlyRequests.length}` : '') +
      (control && r.browser === 'chromium' ? ` control=${caught ? 'caught' : 'missed'}` : ''),
  );
  if (r.error) console.log(`    error: ${r.error}`);
  for (const error of r.consoleErrors) console.log(`    console: ${error}`);
  for (const size of r.blankFrames) console.log(`    blank frame at ${size}`);
  for (const mismatch of r.sizeMismatches) console.log(`    canvas size mismatch at ${mismatch}`);
  for (const request of r.earlyRequests ?? []) console.log(`    request before the first frame: ${request}`);
  for (const request of r.elsewhere) console.log(`    request to another origin: ${request}`);
  for (const request of r.instructions) console.log(`    the page requested the instructions: ${request}`);
  for (const link of r.unnamed) console.log(`    the served document lacks ${link} to /llms.txt`);
}
process.exit(failed || pagingFailed ? 1 : 0);
