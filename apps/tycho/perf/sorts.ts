// Whether the Engine tab says what each view holds once sorts pile up
// (found on `asteroids-x3.parquet`: five views made by sorting and
// duplicating, the tab listed three). By hand, in Chromium,
// since it needs the ~100 MB file (`just tycho drop-files x3.parquet`).
//
// All rows sorted, then New view → Duplicate and the copy sorted by
// another column, again and again: with `--wait`, each sort's copy built
// before the next duplicate; without it (the default), the duplicate made
// while the sort before it is still building. Sorts go on until DuckDB's
// admission refuses one, or `--views n` views (12 by default) are made. Then,
// once nothing builds:
// 1. Every table in `tycho_view` is a view's, and every view the tab
//    lists with a sort's copy has its copy there.
// 2. Every view with a copy in `tycho_view` is in the tab.
// 3. Each view, shown in turn: one whose sort is still in its controller
//    reads a copy in `tycho_view` (its own, or one it shares, by
//    `__tychoBuilt`'s `copy`; else its pages would fail), and one with no
//    copy has no sort, or says why. A duplicate whose own sort was refused
//    goes back to its opening's (`docs/DECISIONS.md`, "Scope", 2026-12-04).
// 4. The tab lists every view the list has, in its order, and its Close
//    all asks about every view but All rows.
// 5. No sort is refused by DuckDB's own memory limit ("Out of Memory
//    Error"): sorts take turns, each admitted only if its estimated peak
//    fits beside what's held (`crate/src/peak.rs`), so about six copies
//    of ×3 are built where ten started, the rest refused in Tycho's words.
//    DuckDB's counted memory, polled every 250 ms throughout, never passes
//    the peak's line, and every view holding a copy has a size.
// 6. A sort refused while its view is parked holds nothing, a duplicate
//    of its view starts with the sort it went back to, and its view,
//    shown, keeps that sort and says why. Only where memory filled: the
//    default, past ten copies of ×3.
// 7. The sort a refused one goes back to, refused too: under the peak's
//    line lowered to one sort's peak alone (`?peak_line_mib=`), a
//    duplicate made while its view's sort builds, sorted by another
//    column and parked, is refused beside its view's copy; its view
//    closed and a third sorted (its copy held), the duplicate shown asks
//    its opening's sort again, refused beside that copy. It ends
//    unsorted, the log saying both ("Couldn't sort" on its step,
//    "Couldn't keep the sort by …", taken from nothing), the notice the
//    latest, and `undo` from it closes the view. ×3 only.
// A duplicate reads its view's copy (`--shared`), so each one here is
// sorted by another column, which builds its own.
// Every sort settles once the shown view is idle, parked ones too
// (`globalThis.__tychoBuilt`).
//
// `--shared`, the copies views share and the sort's hold: a view sorted
// and duplicated reads one copy (`__tychoBuilt` names the same table,
// `tycho_view` holds one, no `CREATE` sent for the duplicate), said once
// in the tab (on the first view, with the other that reads it) and the
// list (one size); closing either leaves it, closing both drops it; a
// duplicate made while the copy builds, its view closed then, builds it
// once, for the duplicate; a view earlier in the list sorted the same
// while it builds takes its task, where the tab says it; and a header's
// arrow pressed twice, or two sorts typed within the hold, send one `CREATE` (the build log).
//
// Usage: node apps/tycho/perf/sorts.ts [url] [file.parquet] [--wait] [--views n] [--shared]
// The owner's session at random, and every way a build starts and stops,
// are `interplay.ts`'.

import { existsSync } from 'node:fs';
import { basename, join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import {
  HOLD_MS,
  LIST,
  LONG,
  MOD,
  PEAK_LINE_MIB,
  TIMEOUT,
  type CheckGlobal,
  builtViews,
  checkSizes,
  closeView,
  command,
  createsSince,
  idle,
  logBuilds,
  makeCheck,
  newView,
  notice,
  openTables,
  pageNow,
  read,
  settle,
  show,
  shownSort,
  views,
  watchMemory,
} from './duckdb-side.ts';
import { panel } from './panels.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const file = process.argv.slice(2).find((arg) => arg.endsWith('.parquet')) ?? join(import.meta.dirname, '../data/drop/asteroids-x3.parquet');
const wait = process.argv.includes('--wait');
const most = process.argv.includes('--views') ? Number(process.argv[process.argv.indexOf('--views') + 1]) : 12;
const shared = process.argv.includes('--shared');
const X3 = basename(file) === 'asteroids-x3.parquet';

/** Two lines run one after the other, the bar opened again for the second
 *  as soon as the first has closed it: inside the app's hold. The ms
 *  between the two Enters. */
async function twoCommands(page: Page, first: string, second: string): Promise<number> {
  const bar = '#command-bar [role=combobox]';
  await page.keyboard.press(`${MOD}+K`);
  await page.waitForSelector(bar, { timeout: 2000 });
  await page.fill(bar, first);
  const at = Date.now();
  await page.keyboard.press('Enter');
  // The bar closes as the first runs: a line filled while it fades is lost.
  await page.waitForSelector(bar, { state: 'detached', timeout: 1000 }).catch(() => {});
  if (!(await page.$(bar))) await page.keyboard.press(`${MOD}+K`);
  await page.waitForSelector(bar, { timeout: 2000 });
  await page.fill(bar, second);
  await page.keyboard.press('Enter');
  const apart = Date.now() - at;
  // wait: to convert (the bar closed or its answer shown)
  await page.waitForTimeout(200);
  if (await page.$(bar)) await page.keyboard.press('Escape');
  return apart;
}

async function tabRow(page: Page, id: number): Promise<string> {
  if (!(await page.$('#engine'))) await page.click(`${LIST} [data-memory]`);
  await page.waitForSelector(`#engine [data-engine-view="${id}"]`, { timeout: TIMEOUT });
  return (await page.locator(`#engine [data-engine-view="${id}"]`).textContent()) ?? '';
}

async function sharedSession(page: Page, columns: string[], errors: string[]): Promise<void> {
  const by = columns.includes('H') ? 'H' : columns[1] ?? columns[0]!;
  console.log(`views sharing a copy, by ${by}, and the sort's hold (${HOLD_MS} ms)`);
  // A view sorted, then duplicated once its copy is built.
  const first = await newView(page, 'all rows');
  await command(page, `sort ${by}`);
  await settle(page);
  const start = await pageNow(page);
  const second = await newView(page, 'duplicate');
  await settle(page);
  let built = await builtViews(page);
  const copyOf = (id: number) => built.find((view) => view.id === id)?.copy ?? null;
  const copy = copyOf(first.id);
  check(`a sorted view duplicated reads its copy (${first.name}, ${second.name})`, !!copy && copyOf(second.id) === copy, `${copyOf(first.id) ?? 'none'} and ${copyOf(second.id) ?? 'none'}`);
  const sent = await createsSince(page, start);
  check('the duplicate built nothing', sent.length === 0, sent.join(', '));
  let tables = await openTables(page);
  check('tycho_view holds one table', tables.length === 1, tables.join(', ') || 'none');
  // Said once: the tab on the first, with the other; one size in the list.
  const [firstRow, secondRow] = [await tabRow(page, first.id), await tabRow(page, second.id)];
  check('the tab says the copy on the first view, with the other that reads it', firstRow.includes(`read by ${second.name} too`), firstRow);
  check('and on the other, whose copy it reads', secondRow.includes(`reads the sort's copy of ${first.name}`), secondRow);
  const listed = await views(page);
  const size = (id: number) => listed.find((view) => view.id === id)?.size ?? null;
  check('the list gives it one size', !!size(first.id) && !size(second.id), `${size(first.id) ?? 'none'} and ${size(second.id) ?? 'none'}`);
  // Closing one leaves it; closing both drops it.
  await closeView(page, first.id);
  await settle(page);
  built = await builtViews(page);
  tables = await openTables(page);
  check(`closing ${first.name} leaves the copy`, copyOf(second.id) === copy && tables.length === 1, `${copyOf(second.id) ?? 'none'}; tycho_view: ${tables.join(', ') || 'none'}`);
  await page.waitForFunction((id) => !!(globalThis as CheckGlobal).__tychoViews!.views.find((view) => view.id === id)?.size, second.id, { timeout: TIMEOUT }).catch(() => {});
  check(`${second.name} has its size now`, !!(await views(page)).find((view) => view.id === second.id)?.size, '');
  await closeView(page, second.id);
  await settle(page);
  tables = await openTables(page);
  check('closing both drops it', tables.length === 0, tables.join(', ') || 'no table');

  // Duplicated while its copy builds, the first closed then: built once,
  // for the duplicate, its task handed to it.
  const third = await newView(page, 'all rows');
  const building = await pageNow(page);
  await command(page, `sort ${by} desc`);
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.tasks.some((task) => task.kind === 'sort' && task.running), null, { timeout: TIMEOUT });
  const fourth = await newView(page, 'duplicate');
  await closeView(page, third.id);
  const handed = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks.filter((task) => task.kind === 'sort'));
  check(`its task goes to ${fourth.name}`, handed.length === 1 && handed[0]!.view === fourth.id && handed[0]!.running, handed.map((task) => `${task.label} in view ${task.view}${task.running ? ' (running)' : ''}`).join('; ') || 'none');
  await settle(page);
  built = await builtViews(page);
  const once = await createsSince(page, building);
  tables = await openTables(page);
  check('it builds once, for the duplicate', once.length === 1 && !!copyOf(fourth.id) && tables.length === 1, `${once.length} CREATE(s); ${fourth.name}'s copy ${copyOf(fourth.id) ?? 'none'}; tycho_view: ${tables.join(', ') || 'none'}`);
  await closeView(page, fourth.id);
  await settle(page);

  // A view earlier in the list sorted the same while the copy builds: the
  // copy is said on it, and its task (its ring, what it has taken so far)
  // moves there too.
  const fifth = await newView(page, 'all rows');
  await command(page, `sort ${by}`);
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.tasks.some((task) => task.kind === 'sort' && task.running), null, { timeout: TIMEOUT });
  await show(page, 0);
  await command(page, `sort ${by}`);
  const moved = await page
    .waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.tasks.some((task) => task.kind === 'sort' && task.view === 0), null, { timeout: 5000 })
    .then(() => true, () => false);
  const now = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.tasks.filter((task) => task.kind === 'sort'));
  const row = await tabRow(page, 0);
  check(`its task moves to All rows, where the tab says the copy`, moved && now.length === 1 && row.includes(`read by ${fifth.name} too`), `${now.map((task) => `${task.label} in view ${task.view}`).join('; ') || 'none'}; the tab: "${row}"`);
  await settle(page);
  await command(page, 'clear sort');
  await closeView(page, fifth.id);
  await settle(page);

  // A header's arrow pressed twice, in All rows: one copy.
  await show(page, 0);
  const arrow = await page.evaluate(() => {
    const probe = (globalThis as unknown as { __tychoTableLayout?: { left: number; top: number; rowHeight: number; columns: { name: string; x: number; width: number; arrow?: { x: number; width: number } | null }[] } }).__tychoTableLayout;
    const canvas = document.querySelector('#table-slot canvas')?.getBoundingClientRect();
    const column = probe?.columns.find((c) => c.arrow && canvas && c.x + c.arrow.x + c.arrow.width < canvas.width - 40);
    if (!probe || !canvas || !column) return null;
    return { name: column.name, x: canvas.left + probe.left + column.x + column.arrow!.x + column.arrow!.width / 2, y: canvas.top + probe.top - probe.rowHeight / 2 };
  });
  if (!arrow) {
    check('a header draws a sort arrow', false, 'none found');
  } else {
    const pressed = await pageNow(page);
    await page.mouse.move(arrow.x, arrow.y);
    // wait: to convert (the hover drawn: a frame)
    await page.waitForTimeout(50);
    await page.mouse.click(arrow.x, arrow.y);
    // wait: fixed, the second press inside the double press's window
    await page.waitForTimeout(150);
    await page.mouse.click(arrow.x, arrow.y);
    await settle(page);
    const twice = await createsSince(page, pressed);
    check(`${arrow.name}'s arrow pressed twice sends one CREATE`, twice.length === 1, twice.join(', ') || 'none');
  }
  await command(page, 'clear sort');
  await settle(page);
  // Two sorts typed within the hold: one copy.
  const typed = await pageNow(page);
  const apart = await twoCommands(page, `sort ${by}`, `sort ${columns[0]} desc`);
  await settle(page);
  const two = await createsSince(page, typed);
  if (apart >= HOLD_MS) console.log(`skip two sorts typed within the hold: they took ${apart} ms`);
  else check(`two sorts typed ${apart} ms apart send one CREATE`, two.length === 1, two.join(', ') || 'none');
  const shownNow = await shownSort(page);
  check('the second is the sort', shownNow === columns[0], `sort ${shownNow ?? 'none'}`);
  check('no page or console errors', errors.length === 0, errors.join(' | '));
}

if (!existsSync(file)) {
  console.error(`${file} isn't built: run \`just tycho drop-files x3.parquet\`, or pass a Parquet file's path.`);
  process.exit(1);
}
const browser = await chromium.launch();
const { check, failures: failed } = makeCheck();

/** The file opened in a page of its own, `params` in its URL. */
async function load(params: Record<string, string> = {}): Promise<{ page: Page; errors: string[]; columns: string[] }> {
  const at = new URL(url.href);
  for (const [key, value] of Object.entries(params)) at.searchParams.set(key, value);
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  // A path the app holds not to happen says so as a console error while
  // measuring (`targets::unexpected`): it fails the run.
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  if (shared) await page.addInitScript(logBuilds);
  await page.goto(at.href);
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#first [data-action=pick]')]);
  await chooser.setFiles(file);
  await page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoView?.source.name === name, basename(file), { timeout: TIMEOUT });
  await idle(page);
  const columns = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoView!.columns.map((column) => column.name))).slice(0, most);
  if (!(await page.$(LIST))) await page.click('header [data-action=columns]');
  await page.waitForSelector(LIST, { timeout: TIMEOUT });
  return { page, errors, columns };
}

/** 7. The sort a refused one goes back to, refused too, under the line
 *  lowered to `line` MiB: one sort's peak fits alone, not beside a copy. */
async function fallbackRefused(line: number): Promise<void> {
  const { page, errors, columns } = await load({ peak_line_mib: String(line) });
  const [a, b, c] = [columns[1]!, columns[2]!, columns[3]!];
  console.log(`\nthe sort a refused one goes back to, refused too: the peak's line at ${line} MiB`);
  try {
    await panel(page, 'log', true);
    await page.waitForSelector('#log li[data-entry]', { timeout: TIMEOUT });
    const entries = () => page.$$eval('#log li[data-entry]', (items) => items.map((item) => item.textContent ?? ''));
    const sorting = () => page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.tasks.some((task) => task.kind === 'sort' && task.running), null, { timeout: TIMEOUT });
    const first = await newView(page, 'all rows');
    await command(page, `sort ${a}`);
    await sorting();
    const twin = await newView(page, 'duplicate');
    await command(page, `sort ${b}`);
    await show(page, first.id);
    await settle(page);
    const parked = (await builtViews(page)).find((view) => view.id === twin.id);
    check(`${twin.name}'s sort by ${b}, parked, is refused beside ${first.name}'s copy`, !parked?.copy && (await entries()).some((entry) => entry.includes(`sort ${b}`) && /Couldn't sort/.test(entry)), `copy ${parked?.copy ?? 'none'}; the step: ${(await entries()).find((entry) => entry.includes(`sort ${b}`)) ?? 'none'}`);
    await closeView(page, first.id);
    await newView(page, 'all rows');
    await command(page, `sort ${c}`);
    await settle(page);
    await show(page, twin.id);
    await settle(page);
    const sort = await shownSort(page);
    const said = await notice(page);
    const log = await entries();
    const lost = log.find((entry) => entry.includes(`Couldn't keep the sort by "${a}"`));
    check(`shown, it asks ${a} again, refused too: unsorted`, sort === null, `sort ${sort ?? 'none'}`);
    check('…the log says both', !!lost && /The rows are unsorted/.test(lost) && log.some((entry) => entry.includes(`sort ${b}`) && /Couldn't sort/.test(entry)), lost ?? 'no step saying the sort couldn\'t be kept');
    // The latest is a's: its reason, said in its step (the free MiB tell
    // the two refusals apart).
    const why = said.match(/^Couldn't sort: (.*)\.$/)?.[1];
    check(`…the notice the latest refusal, ${a}'s`, !!why && !!lost?.includes(why), said || 'none');
    const before = (await views(page)).length;
    await command(page, 'undo');
    const closed = await page
      .waitForFunction((id) => !(globalThis as CheckGlobal).__tychoViews!.views.some((view) => view.id === id), twin.id, { timeout: TIMEOUT })
      .then(() => true, () => false);
    check('`undo` from that step closes the view', closed, `${(await views(page)).length} views, were ${before}`);
    check('no page or console errors under the lowered line', errors.length === 0, errors.slice(0, 3).join(' | '));
  } finally {
    await page.context().close().catch(() => {});
  }
}

try {
  const { page, errors, columns } = await load();
  const notices: string[] = [];

  if (shared) {
    await sharedSession(page, columns, errors);
    await browser.close();
    console.log(failed() ? `\nFAIL: ${failed()} check(s)` : '\nPASS');
    process.exit(failed() ? 1 : 0);
  }

  // The sorts, as the owner made them.
  console.log(`${wait ? 'each copy built before the next duplicate' : 'each duplicate made while the sort before it builds'}, up to ${most} views`);
  const watched = watchMemory(page);
  await command(page, `sort ${columns[0]}`);
  if (wait) await idle(page);
  for (let n = 1; n < columns.length; n++) {
    await page.click(`${LIST} [data-new-view]`);
    await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, n + 1, { timeout: TIMEOUT });
    // wait: to convert (the new view's table drawn)
    await page.waitForTimeout(300);
    await command(page, `sort ${columns[n]}`);
    if (wait) await idle(page);
    const said = await notice(page);
    notices.push(said);
    console.log(`  view ${n + 1} sorted by ${columns[n]}${said ? ` · notice: ${said}` : ''}`);
    if (/DuckDB's memory/.test(said)) break;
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
  // wait: to convert (the engine tab's rows listed)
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
  const peak = await watched();
  check(`DuckDB's counted memory never passed the peak's line (${PEAK_LINE_MIB} MiB)`, peak.readings > 0 && peak.most <= PEAK_LINE_MIB, `at most ${peak.most} MiB, at ${peak.at.toFixed(1)} s, over ${peak.readings} readings`);
  const copies = built.filter((view) => view.copy).length;
  // ×3: each copy ~151 MiB, each sort's estimated peak ~2,041.
  if (X3 && all.length >= 8) {
    check('about six copies of ×3 are built where ten started', copies >= 5 && copies <= 7, `${copies} copies in ${all.length} views`);
  }
  await checkSizes(page, check, 1);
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
  // One that reads another view's copy has no table of its own (a duplicate
  // whose sort was refused goes back to its opening's): the copy it's built
  // on is the one held to be there.
  const holds = (id: number) => (byView.get(id) ?? []).length > 0;
  const reads = (id: number) => {
    const copy = built.find((view) => view.id === id)?.copy?.replace(/^tycho_view\./, '');
    return !!copy && open.includes(copy);
  };
  const phantom = listed.filter((row) => /sort's copy(?!, building)/.test(row.what) && !(/reads the sort's copy of/.test(row.what) ? reads(row.id) : holds(row.id)));
  check('every view the tab lists with a copy has a table', phantom.length === 0, phantom.map((row) => row.id).join(', '));
  const missing = [...byView.keys()].filter((id) => !listed.some((row) => row.id === id));
  check('every view with a table is in the tab', missing.length === 0, missing.join(', '));

  // Each view shown: its sort and its copy agree.
  for (const view of all) {
    await page.click(`#views li[data-view="${view.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, view.id, { timeout: TIMEOUT });
    // wait: to convert (the shown view's sort in the layout)
    await page.waitForTimeout(1500);
    await idle(page);
    const sort = await shownSort(page);
    // Its own copy or one it shares: a parked view's fallback is asked
    // when it's shown.
    const copy = (await builtViews(page)).find((built) => built.id === view.id)?.copy ?? null;
    const now = await openTables(page);
    const reads = !!copy && now.includes(copy.replace(/^tycho_view\./, ''));
    const said = await notice(page);
    notices.push(said);
    const ok = sort ? reads : true;
    check(`${view.name} (view ${view.id}) sorted${sort ? ` by ${sort} reads ${copy ?? 'no copy'}` : ' by nothing'}`, ok, said ? `notice: ${said}` : '');
  }
  // 6. A sort refused while its view is parked: room for one more copy
  // made, a view sorted and duplicated at once, the duplicate (which reads
  // its view's copy) sorted by what no view is (its copy waits its turn
  // behind), All rows shown; the first fits, the second is refused parked,
  // holds nothing, and says so when it's shown.
  if (all.length > 2) {
    // The last view holding no copy, where one was refused: sorted again, a
    // view with a copy gives it up, room for a second. (The last of all is
    // the shown one as the sorts pile up, whose copy is built first.)
    const held = await builtViews(page);
    const last = all.filter((view) => view.id !== 0 && view.id !== all[1]!.id && !held.find((built) => built.id === view.id)?.copy).at(-1) ?? all[all.length - 1]!;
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
    await command(page, `sort ${columns[2] ?? columns[0]} desc`);
    await page.click('#views li[data-view="0"] button');
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === 0, null, { timeout: TIMEOUT });
    await idle(page);
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoBuilt!.views.every((view) => !view.sorting), null, { timeout: LONG, polling: 500 });
    // wait: to convert (the build log quiet)
    await page.waitForTimeout(1500);
    const built = await page.evaluate(() => (globalThis as CheckGlobal).__tychoBuilt!.views);
    const first = built.find((view) => view.id === last.id);
    const second = built.find((view) => view.id === copy.id);
    const row = await page.locator(`#engine [data-engine-view="${copy.id}"]`).textContent({ timeout: TIMEOUT });
    check(`the first of two queued sorts builds (${last.name})`, !!first?.copy, `copy ${first?.copy ?? 'none'}`);
    check(`the second, refused while parked, holds nothing (${copy.name})`, !second?.copy && /Nothing built/.test(row ?? ''), `copy ${second?.copy ?? 'none'}; the tab: "${row}"`);
    // Duplicated before it's shown, the copy starts with the sort its view
    // went back to.
    const count = (await views(page)).length;
    await page.click(`#views li[data-view="${copy.id}"] [data-view-menu]`);
    await page.locator('[data-row-menu] [role=menuitem]', { hasText: 'Duplicate' }).click();
    await page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count + 1, { timeout: TIMEOUT });
    // wait: to convert (the duplicate's sort in the layout)
    await page.waitForTimeout(1000);
    const twin = await shownSort(page);
    check(`a duplicate of it starts with the sort it went back to, ${columns[1]}`, twin === columns[1], `sort ${twin ?? 'none'}`);
    // An earlier refusal dismissed, so the one read is the show's.
    if (await page.$('[data-notice] [aria-label=Dismiss]')) await page.click('[data-notice] [aria-label=Dismiss]');
    await page.waitForSelector('[data-notice]', { state: 'detached', timeout: TIMEOUT });
    await page.click(`#views li[data-view="${copy.id}"] button`);
    await page.waitForFunction((id) => (globalThis as CheckGlobal).__tychoViews!.views.find((v) => v.current)?.id === id, copy.id, { timeout: TIMEOUT });
    // wait: to convert (the notice shown)
    await page.waitForTimeout(1000);
    const sort = await shownSort(page);
    const said = await notice(page);
    notices.push(said);
    check(`shown, it keeps ${columns[1]}, and says why`, sort === columns[1] && /^Couldn't sort: /.test(said), `sort ${sort ?? 'none'}; notice: ${said}`);
  }
  const raw = notices.filter((said) => /Out of Memory Error/.test(said));
  check("no sort is refused by DuckDB's own limit, past admission", raw.length === 0, raw[0]?.slice(0, 120) ?? '');
  // Only where the line is reached: ×3 with enough views sorted.
  if (X3 && all.length >= 8) {
    const admitted = notices.filter((said) => /while it builds/.test(said));
    check('a sort past the peak\'s line is refused in Tycho\'s words', admitted.length > 0, admitted[0]?.slice(0, 160) ?? notices.filter(Boolean)[0]?.slice(0, 160) ?? 'no refusal said');
  }
  check('no page or console errors', errors.length === 0, errors.join(' | '));
  await page.context().close();

  // 7., at one sort's peak alone, read from a sort's task.
  if (X3 && columns.length < 4) console.log(`skip 7: it sorts by three columns, and --views gives ${columns.length}`);
  if (X3 && columns.length >= 4) {
    const { page: probe } = await load();
    await command(probe, `sort ${columns[0]} desc`);
    await probe.waitForFunction(() => ((globalThis as CheckGlobal).__tychoViews!.tasks as unknown as { kind: string; estimate?: number }[]).some((task) => task.kind === 'sort' && !!task.estimate), null, { timeout: TIMEOUT });
    const estimate = await probe.evaluate(() => ((globalThis as CheckGlobal).__tychoViews!.tasks as unknown as { kind: string; estimate?: number }[]).find((task) => task.kind === 'sort')?.estimate ?? 0);
    await probe.context().close();
    await fallbackRefused(Math.ceil(estimate / 2 ** 20) + 75);
  }
} finally {
  await browser.close();
}
console.log(failed() ? `\nFAIL: ${failed()} check(s)` : '\nPASS');
process.exit(failed() ? 1 : 0);
