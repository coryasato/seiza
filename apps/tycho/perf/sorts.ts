// Whether the Engine tab says what each view holds once sorts pile up
// (found on `asteroids-x3.parquet`: five views made by sorting and
// duplicating, the tab listed three). By hand, in Chromium,
// since it needs the ~100 MB file (`just tycho drop-files x3.parquet`).
//
// All rows sorted, then New view → Duplicate and the copy sorted by
// another column, again and again: with `--wait`, each sort's copy built
// before the next duplicate; without it (the default), the duplicate made
// while the sort before it is still building. Sorts go on until DuckDB's
// budget refuses one, or `--views n` views (12 by default) are made. Then,
// once nothing builds:
// 1. Every table in `tycho_view` is a view's, and every view the tab
//    lists with a sort's copy has its copy there.
// 2. Every view with a copy in `tycho_view` is in the tab.
// 3. Each view, shown in turn: one whose sort is still in its controller
//    has its copy (else its pages would fail), and one with no copy has
//    no sort, or says why.
// 4. The tab lists every view the list has, in its order, and its Close
//    all asks about every view but All rows.
// 5. No sort is refused by DuckDB's own memory limit ("Out of Memory
//    Error"): sorts take turns, each checking Tycho's budget as it starts.
// 6. A sort refused while its view is parked holds nothing, a duplicate
//    of its view starts with no sort, and its view, shown, has no sort
//    and says why. Only where memory filled: the
//    default, past ten copies of ×3.
// Every sort settles once the shown view is idle, parked ones too
// (`globalThis.__tychoBuilt`).
//
// Usage: node apps/tycho/perf/sorts.ts [url] [file.parquet] [--wait] [--views n]

import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const file = process.argv.slice(2).find((arg) => arg.endsWith('.parquet')) ?? join(import.meta.dirname, '../data/drop/asteroids-x3.parquet');
const wait = process.argv.includes('--wait');
const most = process.argv.includes('--views') ? Number(process.argv[process.argv.indexOf('--views') + 1]) : 12;
const TIMEOUT = 60_000;
const LONG = 300_000;
const MOD = 'ControlOrMeta';
const LIST = 'section[aria-label=Views]';

type CheckGlobal = {
  __tychoBridge?: { query(sql: string, id: number): Promise<Uint8Array> };
  __tychoView?: { source: { name: string }; columns: { name: string }[]; sort?: { column: string } | null } | null;
  __tychoViews?: { views: { id: number; name: string; current: boolean }[]; tasks: unknown[] };
  __tychoWorkbench?: { status?: string | null; notice?: { text?: string } | string | null };
  __tychoBuilt?: { views: Built[] };
};
interface Built {
  id: number;
  index: string | null;
  copy: string | null;
  groups: string | null;
  sorting: boolean;
  sort: string | null;
}

let nextId = 900_000;
async function read(page: Page, sql: string): Promise<string> {
  const message = await page.evaluate(
    ([sql, id]) =>
      (globalThis as CheckGlobal).__tychoBridge!.query(sql as string, id as number).then(
        () => null,
        (error: unknown) => (error instanceof Error ? error.message : String(error)),
      ),
    [`SELECT error('tycho-read:' || coalesce((${sql})::VARCHAR, '') || ':tycho-end')`, nextId++] as const,
  );
  const value = message?.match(/tycho-read:([\s\S]*?):tycho-end/)?.[1];
  if (value === undefined) throw new Error(`couldn't read "${sql}": ${message}`);
  return value;
}
async function command(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(200);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
}
async function idle(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      return g.__tychoViews!.tasks.length === 0 && !/Counting|Filtering/.test(count) && !/Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
    },
    null,
    { timeout: LONG },
  );
  await page.waitForTimeout(1500);
}
const notice = (page: Page) => page.evaluate(() => document.querySelector('[data-notice-text]')?.textContent ?? '');
const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const shownSort = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView?.sort?.column ?? null);

if (!existsSync(file)) {
  console.error(`${file} isn't built: run \`just tycho drop-files x3.parquet\`, or pass a Parquet file's path.`);
  process.exit(1);
}
const browser = await chromium.launch();
let failures = 0;
const check = (what: string, ok: boolean, detail: string) => {
  if (!ok) failures++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
};
try {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  const errors: string[] = [];
  const notices: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(url.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  await idle(page);
  const columns = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoView!.columns.map((column) => column.name))).slice(0, most);
  if (!(await page.$(LIST))) await page.click('header [data-action=columns]');
  await page.waitForSelector(LIST, { timeout: TIMEOUT });

  // The sorts, as the owner made them.
  console.log(`${wait ? 'each copy built before the next duplicate' : 'each duplicate made while the sort before it builds'}, up to ${most} views`);
  await command(page, `sort ${columns[0]}`);
  if (wait) await idle(page);
  for (let n = 1; n < columns.length; n++) {
    await page.click(`${LIST} [data-new-view]`);
    await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, n + 1, { timeout: TIMEOUT });
    await page.waitForTimeout(300);
    await command(page, `sort ${columns[n]}`);
    if (wait) await idle(page);
    const said = await notice(page);
    notices.push(said);
    console.log(`  view ${n + 1} sorted by ${columns[n]}${said ? ` · notice: ${said}` : ''}`);
    if (/memory|full|budget/i.test(said)) break;
  }
  await idle(page);
  // Every view's sort settled, parked ones too: how long it takes, or
  // that it never does.
  const settling = Date.now();
  const settled = await page
    .waitForFunction(() => (globalThis as CheckGlobal).__tychoBuilt!.views.every((view) => !view.sorting), null, { timeout: LONG, polling: 500 })
    .then(() => true, () => false);
  check('every parked view\'s sort settles', settled, `${((Date.now() - settling) / 1000).toFixed(1)} s after the shown view went idle`);

  // What DuckDB holds, against what the tab lists.
  await page.click(`${LIST} [data-memory]`);
  await page.waitForSelector('#engine', { timeout: TIMEOUT });
  await page.waitForTimeout(2000);
  const open = (await read(page, "SELECT string_agg(table_name, ',') FROM duckdb_tables() WHERE database_name = 'tycho_view'")).split(',').filter(Boolean);
  const byView = new Map<number, string[]>();
  for (const table of open) {
    const id = Number(table.match(/^f\d+_w(\d+)_/)?.[1] ?? 0);
    byView.set(id, [...(byView.get(id) ?? []), table]);
  }
  const listed = await page.evaluate(() =>
    [...document.querySelectorAll('#engine [data-engine-view]')].map((row) => ({
      id: Number(row.getAttribute('data-engine-view')),
      what: row.textContent ?? '',
    })),
  );
  const all = await views(page);
  const built = await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
  for (const view of built) console.log(`  view ${view.id}: sort ${view.sort ?? 'none'}${view.sorting ? ' (building)' : ''}, copy ${view.copy ?? 'none'}, index ${view.index ?? 'none'}`);
  check('no sort is still building once the page is idle', built.every((view) => !view.sorting), built.filter((view) => view.sorting).map((view) => view.id).join(', '));
  const unheld = built.filter((view) => view.copy && !open.includes(view.copy.replace(/^tycho_view\./, '')));
  check("every copy a view counts as built is in tycho_view", unheld.length === 0, unheld.map((view) => `${view.id} ${view.copy}`).join(', '));
  console.log(`\n${all.length} views; DuckDB's tycho_view: ${open.length} tables (${open.join(', ') || 'none'})`);
  console.log(`the tab lists: ${listed.map((row) => `${row.id} "${row.what}"`).join('; ') || 'none'}`);
  const known = new Set(all.map((view) => view.id));
  const strays = open.filter((table) => !known.has(Number(table.match(/^f\d+_w(\d+)_/)?.[1] ?? 0)));
  check('every table in tycho_view is an open view\'s', strays.length === 0, strays.join(', '));
  const ids = (list: { id: number }[]) => list.map((view) => view.id).join(', ');
  check('the tab lists every view, in the list\'s order', ids(listed) === ids(all), `${ids(listed)} of ${ids(all)}`);
  if (all.length > 1) {
    await page.click('#engine [data-close-all]');
    const ask = (await page.locator('#engine [data-close-all-ask]').getAttribute('aria-label', { timeout: TIMEOUT })) ?? '';
    check("Close all's count is every view but All rows", ask.startsWith(`Close all ${all.length - 1} views?`), ask);
    await page.locator('#engine [data-close-all-ask] button', { hasText: 'Keep' }).click();
  }
  const phantom = listed.filter((row) => /sort's copy(?!, building)/.test(row.what) && !(byView.get(row.id) ?? []).length);
  check('every view the tab lists with a copy has a table', phantom.length === 0, phantom.map((row) => row.id).join(', '));
  const missing = [...byView.keys()].filter((id) => !listed.some((row) => row.id === id));
  check('every view with a table is in the tab', missing.length === 0, missing.join(', '));

  // Each view shown: its sort and its copy agree.
  for (const view of all) {
    await page.click(`#views li[data-view="${view.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, view.id, { timeout: TIMEOUT });
    await page.waitForTimeout(1500);
    const sort = await shownSort(page);
    const tables = byView.get(view.id) ?? [];
    const said = await notice(page);
    notices.push(said);
    const ok = sort ? tables.length > 0 : true;
    check(`${view.name} (view ${view.id}) sorted${sort ? ` by ${sort}` : ' by nothing'} holds ${tables.length} table(s)`, ok, said ? `notice: ${said}` : '');
  }
  // 6. A sort refused while its view is parked: room for one more copy
  // made, a view sorted and duplicated at once (the copy's sort waits its
  // turn behind it), All rows shown; the first fits, the second is
  // refused parked, holds nothing, and says so when it's shown.
  if (all.length > 2) {
    const last = all[all.length - 1]!;
    await page.click(`#engine [aria-label="Close ${all[1]!.name}"]`);
    await idle(page);
    await page.click(`#views li[data-view="${last.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, last.id, { timeout: TIMEOUT });
    await command(page, `sort ${columns[1]}`);
    const before = (await views(page)).length;
    await page.click(`${LIST} [data-new-view]`);
    await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, before + 1, { timeout: TIMEOUT });
    const copy = (await views(page)).find((view) => view.current)!;
    await page.click('#views li[data-view="0"] button');
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === 0, null, { timeout: TIMEOUT });
    await idle(page);
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoBuilt!.views.every((view) => !view.sorting), null, { timeout: LONG, polling: 500 });
    await page.waitForTimeout(1500);
    const built = await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
    const first = built.find((view) => view.id === last.id);
    const second = built.find((view) => view.id === copy.id);
    const row = await page.locator(`#engine [data-engine-view="${copy.id}"]`).textContent({ timeout: TIMEOUT });
    check(`the first of two queued sorts builds (${last.name})`, !!first?.copy, `copy ${first?.copy ?? 'none'}`);
    check(`the second, refused while parked, holds nothing (${copy.name})`, !second?.copy && /Nothing built/.test(row ?? ''), `copy ${second?.copy ?? 'none'}; the tab: "${row}"`);
    // Duplicated before it's shown, the copy starts without that sort.
    const count = (await views(page)).length;
    await page.click(`#views li[data-view="${copy.id}"] [data-view-menu]`);
    await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Duplicate' }).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count + 1, { timeout: TIMEOUT });
    await page.waitForTimeout(1000);
    const twin = await shownSort(page);
    check('a duplicate of it starts with no sort', twin === null, `sort ${twin ?? 'none'}`);
    // An earlier refusal dismissed, so the one read is the show's.
    if (await page.$('[data-notice] [aria-label=Dismiss]')) await page.click('[data-notice] [aria-label=Dismiss]');
    await page.waitForSelector('[data-notice]', { state: 'detached', timeout: TIMEOUT });
    await page.click(`#views li[data-view="${copy.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, copy.id, { timeout: TIMEOUT });
    await page.waitForTimeout(1000);
    const sort = await shownSort(page);
    const said = await notice(page);
    notices.push(said);
    check('shown, it has no sort, and says why', sort === null && /^Couldn't sort: /.test(said), `sort ${sort ?? 'none'}; notice: ${said}`);
  }
  const raw = notices.filter((said) => /Out of Memory Error/.test(said));
  check("no sort is refused by DuckDB's own limit, past the budget", raw.length === 0, raw[0]?.slice(0, 120) ?? '');
  check('no page errors', errors.length === 0, errors.join(' | '));
} finally {
  await browser.close();
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
