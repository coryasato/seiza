// Views and grouping end to end, in Chromium, Firefox, and WebKit, in the
// sample (GCAT, 71,431 rows), driven as a visitor drives them (the views
// list's menus, the command bar typed and pasted, the group editor, a
// cell's menu on the canvas, the toolbar, the column list's lead) and read
// back from `globalThis.__tychoViews`, `__tychoView`, the toolbar's count,
// the log's entries, and the DOM.
//
// At 1440×900:
// 1. Views from their menus: New view's Duplicate and "New view of all
//    rows", a row's name pressed to switch, its menu's Rename, Duplicate,
//    Move up, and Close, then the list's Close all, leaving All rows.
// 2. `group` typed with one key and every summary (`count`, `sum`, `avg`,
//    `min`, `max`, `distinct(col)`, `median(col)`, `count(col)`): its view
//    "by orbit", its columns, and its groups.
//    The toolbar's count never cut off, both panels open (and again in 5).
// 3. "Show rows" from a cell's menu on the largest group: the view's rows
//    are its group's count. `undo` closes that view, back to "by orbit".
// 4. The NULL group (`filter orbit is null` in the grouped view), its
//    "Show rows" the same, its view's filter `is null`.
// 5. "Show all rows" from the toolbar of a grouped view with a filter of
//    its own: its rows the count the button says.
// 6. Two keys pasted as JSON, and a period from the group editor
//    ("by launch_date (year)"), each group's "Show rows" its count.
// 7. `duplicates` from a text column's profile's lead: its view, its log
//    answer, and "Show all rows" from it.
// 8. In Chromium, with `data/drop/asteroids-x27.parquet` built: a grouping
//    with a median shown under its haze, its Stop closing its view (no
//    file: `skip`); then a pivot (`group class across first_obs by year
//    median(H)`) stopped under its haze in each step of its task, its
//    values' read (the gate `values`, before any `build`) and its build,
//    each Stop closing its view.
// 9. A view refused at its admission, in a page with the peak's line
//    lowered (`?peak_line_mib=`, `crate/src/peak.rs`' `line`): at 2 MiB,
//    `group orbit` refused, its count "Groups couldn't be made", and
//    `group country across orbit` the same; at 96 MiB, the grouping built
//    and its "Show all rows" refused, its count "Rows couldn't be made";
//    each its error, in Tycho's words, on its row, and no header of it
//    drawing a sort arrow (the layout's `arrow`).
// The pivot, at 1440×900 in a page of its own with `?cells` (each drawn
// cell's text and fill), its numbers `just tycho group-check`'s for the
// same pivots:
// 10. `group launch_date by month`: its key drawn as its month (`1999-05`),
//     its value the month's start.
// 11. `group launch_date by year across end_date by quarter`: 70 groups,
//     24 columns labeled `2025 Q1` in time order, then NULL's and "Other";
//     its key drawn as its year.
// 12. `group country across vehicle`: 123 groups, the chip "Across:
//     vehicle · 24 of 404", "Other" last; a spread cell's and "Other"'s
//     "Show these n rows" from its menu, each the cell's drawn value and
//     the count of the view it opens ("Other"'s through `not in`, its line
//     "every vehicle but the 24 shown"), `undo` closing each.
// 13. The values chip reading "Cells: count", its name saying the shade
//     (a grouping's chip "# count", no "Cells", in 2.); the shade switched
//     off from its popover (no cell filled, `"shade": "none"`, an entry in
//     the log, the name "not shaded"), on again by `undo`.
// 14. The group editor over GCAT's payloads: country, then the Pivot
//     column orbit, its line before the press ("orbit has 9 values and
//     nulls in the rows in view: 10 columns, the largest first."), Pivot
//     opening "by country across orbit", 122 groups, 10 columns, the log's
//     words; its largest country's first column's and NULL's cells' rows
//     their counts (none offered on a 0).
// At 390×760 with touch: a grouping typed, and the views from the top
// bar's button, both listed; and in a page of its own, `group country
// across orbit`, its key pinned and in place while the spread scrolls
// sideways, and the spread's chip's sheet (Group, Across, Cells) turning
// the shade off.
// No console errors.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/group.ts [url] [--only chromium,firefox,webkit]

import { existsSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
const ALL = 71_431;
/** GCAT's rows in the orbits of over 1,000 objects. */
const OVER_1000 = 70_699;
const LARGE = resolve(dirname(fileURLToPath(import.meta.url)), '../data/drop/asteroids-x27.parquet');

interface ViewProbe {
  id: number;
  name: string;
  kind: string;
  current: boolean;
  reading: boolean;
  error: string | null;
}
interface TaskProbe {
  id: number;
  view: number;
  kind: string;
}
interface Layout {
  left: number;
  top: number;
  rowHeight: number;
  cellsWidth: number;
  pinned?: number;
  columns: { name: string; x: number; width: number; arrow?: unknown }[];
}
type CheckGlobal = {
  __tychoTable?: { scrollX: number };
  __tychoView?: { source: { name: string }; columns: { name: string }[]; filters?: { column: string; op: string }[] } | null;
  __tychoViews?: { views: ViewProbe[]; tasks: TaskProbe[]; current: number };
  __tychoTableLayout?: Layout;
  __tychoWorkbench?: { status?: string | null };
};

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}
type Check = (what: string, ok: boolean, detail: string) => void;

const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const names = async (page: Page) => (await views(page)).map((view) => view.name).join(', ');
const shown = async (page: Page) => (await views(page)).find((view) => view.current)!;
const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
const text = async (page: Page, selector: string) => ((await page.locator(selector).first().textContent({ timeout: STEP }).catch(() => null)) ?? '').replace(/\s+/g, ' ').trim();
const frames = (page: Page) => page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));

/** `get(page)` once `test` holds of it, or as it is after the timeout. */
async function until<T>(page: Page, get: (page: Page) => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  let value = await get(page);
  while (!test(value) && Date.now() < end) {
    await page.waitForTimeout(50);
    value = await get(page);
  }
  return value;
}

const viewCount = (page: Page, count: number) => page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count, { timeout: STEP });
/** Waits for the shown view to be one named `name`. */
const showing = (page: Page, name: string) => page.waitForFunction((name) => (globalThis as CheckGlobal).__tychoViews!.views.find((view) => view.current)?.name === name, name, { timeout: TIMEOUT });

/** The toolbar's count as a number once it's read: "1,364 of 71,431 rows"
 *  is 1,364, "10 groups" is 10; with `unit`, only a count of rows or of
 *  groups is read. */
async function counted(page: Page, test: (n: number) => boolean = () => true, unit?: 'rows' | 'groups'): Promise<{ text: string; n: number | null }> {
  const units = unit === 'rows' ? 'rows?' : unit === 'groups' ? 'groups?' : 'rows?|groups?';
  const read = (text: string) => {
    const match = new RegExp(`^([\\d,]+)(?: of [\\d,]+)? (?:${units})$`).exec(text);
    return match ? Number(match[1]!.replaceAll(',', '')) : null;
  };
  const got = await until(page, (page) => text(page, '#toolbar [data-count]'), (text) => read(text) !== null && test(read(text)!), TIMEOUT);
  return { text: got, n: read(got) };
}

const entryText = async (page: Page) => ((await page.locator('#log li[data-entry]').last().textContent({ timeout: STEP }).catch(() => null)) ?? '').replace(/\s+/g, ' ').trim();
const entryWith = (page: Page, test: RegExp) => until(page, entryText, (entry) => test.test(entry));

/** Opens the bar (Cmd/Ctrl+K), types or pastes `line`, runs it, and waits
 *  for the bar to close (an answer keeps it open: Escape closes it). */
async function command(page: Page, line: string, how: 'typed' | 'pasted' = 'typed'): Promise<void> {
  await page.waitForSelector('#command-bar [role=combobox]', { state: 'detached', timeout: STEP }).catch(() => null);
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    if (await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null)) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  if (how === 'typed') await page.keyboard.type(line);
  else
    await page.evaluate((text) => {
      const input = document.activeElement as HTMLInputElement;
      input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
      input.setSelectionRange(text.length, text.length);
      input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste', data: text }));
    }, line);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(250);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  await page.waitForSelector('#command-bar [role=combobox]', { state: 'detached', timeout: STEP }).catch(() => null);
}

/** Waits until no task runs and no count is being read. */
async function idle(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const count = document.querySelector('#toolbar [data-count]')?.textContent ?? '';
      return g.__tychoViews!.tasks.length === 0 && !/Counting|Reading|Filtering/.test(count) && !/Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
    },
    null,
    { timeout: TIMEOUT },
  );
  await page.waitForTimeout(300);
}

async function openSample(page: Page): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await page.click('#first [data-action=sample]');
  await page.waitForFunction(() => !!(globalThis as CheckGlobal).__tychoView?.source, null, { timeout: TIMEOUT });
  await waitMark(page, 'tycho:first-rows', 0, TIMEOUT);
}

const LIST = 'section[aria-label=Views]';

/** New view in the panel's foot, then its menu's item by its place. */
async function newView(page: Page, item: number): Promise<void> {
  await page.click(`${LIST} [data-new-view]`);
  await page.locator('[data-plus-menu] [role=menuitem]').nth(item).click();
}

/** Opens view `id`'s row's menu (after the last one's fade). */
async function rowMenu(page: Page, id: number): Promise<void> {
  await page.waitForSelector('[data-row-menu]', { state: 'detached', timeout: STEP });
  await page.hover(`#views li[data-view="${id}"]`);
  await page.click(`#views li[data-view="${id}"] [data-view-menu]`);
  await page.waitForSelector('[data-row-menu][data-open]', { timeout: STEP });
}
const rowItem = (page: Page, name: string) => page.locator('[data-row-menu] [role=menuitem]', { hasText: name });

/** Each column's left edge in the page as drawn now: a column at place
 *  `c` is at `left + x - scrollX`, less no scroll where it's pinned (the
 *  table's `TallTableLayout`). */
const placed = (page: Page) =>
  page.evaluate(() => {
    const g = globalThis as CheckGlobal;
    const probe = g.__tychoTableLayout!;
    const scrollX = g.__tychoTable?.scrollX ?? 0;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    return {
      top: probe.top + canvas.top,
      rowHeight: probe.rowHeight,
      right: canvas.left + probe.left + probe.cellsWidth,
      middle: { x: canvas.left + canvas.width / 2, y: canvas.top + canvas.height / 2 },
      scrollX,
      columns: probe.columns.map((c, at) => ({ name: c.name, width: c.width, left: canvas.left + probe.left + c.x - (at < (probe.pinned ?? 0) ? 0 : scrollX) })),
    };
  });

/** A cell's middle in the page, in drawn row `row` of `column`. */
async function cell(page: Page, column: string, row: number): Promise<{ x: number; y: number }> {
  const l = await placed(page);
  const c = l.columns.find((c) => c.name === column);
  if (!c) throw new Error(`no column ${column} in the layout: ${l.columns.map((c) => c.name).join(', ')}`);
  return { x: c.left + Math.min(30, c.width / 2), y: l.top + l.rowHeight * (row + 0.5) };
}

/** Right-clicks a grouped view's cell, reads its menu's "Show n rows", and
 *  runs it: the group's count and the rows view's count. */
async function showRows(page: Page, column: string, row: number): Promise<{ group: number | null; rows: number | null; label: string; count: string; name: string }> {
  const at = await cell(page, column, row);
  await page.mouse.move(at.x, at.y);
  await frames(page);
  await page.mouse.click(at.x, at.y, { button: 'right' });
  const item = page.locator('[data-menu] [role=menuitem]', { hasText: /^Show [\d,]+ rows?$/ }).first();
  const label = ((await item.textContent({ timeout: STEP }).catch(() => null)) ?? '').trim();
  const group = /^Show ([\d,]+) rows?$/.exec(label)?.[1];
  const before = new Set((await views(page)).map((view) => view.id));
  await item.click();
  await page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP }).catch(() => null);
  // The list publishes the new view before it's shown: wait for it shown,
  // or the toolbar still counts the grouped view's groups.
  await until(page, views, (list) => {
    const current = list.find((view) => view.current);
    return current?.kind === 'rows' && !before.has(current.id);
  });
  await idle(page);
  const count = await counted(page, (n) => n < ALL, 'rows');
  return { group: group ? Number(group.replaceAll(',', '')) : null, rows: count.n, label, count: count.text, name: (await shown(page)).name };
}

/** The toolbar's count never cut off (both panels open at 1440): the box
 *  that clips (`[data-clip]`) doesn't overflow, and the count sits whole
 *  inside the toolbar, its text unclipped. */
async function toolbarFits(page: Page, what: string, check: Check): Promise<void> {
  await frames(page);
  const fit = await page.evaluate(() => {
    const bar = document.querySelector('#toolbar')!.getBoundingClientRect();
    const clip = document.querySelector('#toolbar [data-clip]') as HTMLElement | null;
    const count = document.querySelector('#toolbar [data-count]') as HTMLElement | null;
    const box = count?.getBoundingClientRect();
    return {
      overflow: clip ? clip.scrollWidth - clip.clientWidth : null,
      inside: !!box && box.right <= bar.right + 0.5 && box.width > 0,
      whole: !!count && count.scrollWidth <= count.clientWidth,
      count: count?.textContent?.trim() ?? '',
    };
  });
  check(`the toolbar's count never cut off (${what})`, fit.overflow !== null && fit.overflow <= 0 && fit.inside && fit.whole, JSON.stringify(fit));
}

async function wide(page: Page, browser: string, check: Check): Promise<void> {
  await openSample(page);
  await page.click('header [data-action=log]');
  await page.click('header [data-action=columns]');
  await page.waitForSelector('#views', { state: 'visible', timeout: STEP });

  // 1. Views from their menus.
  await newView(page, 2);
  await viewCount(page, 2);
  await newView(page, 3);
  await viewCount(page, 3);
  let list = await views(page);
  const [dup, fresh] = [list[1]!, list[2]!];
  await page.click(`#views li[data-view="${dup.id}"] button`);
  await showing(page, dup.name);
  check('views made from New view, and one shown by its name', list.length === 3 && (await shown(page)).id === dup.id, await names(page));
  await rowMenu(page, dup.id);
  await rowItem(page, 'Rename').click();
  const field = page.locator('#views input[aria-label^="Rename "]');
  await field.fill('Mine');
  await field.press('Enter');
  await until(page, names, (now) => now.includes('Mine'));
  await rowMenu(page, dup.id);
  await rowItem(page, 'Duplicate').click();
  await viewCount(page, 4);
  await rowMenu(page, fresh.id);
  await rowItem(page, 'Move up').click();
  // Duplicate puts Mine 2 right after Mine, so the moved view lands at index 2.
  await until(page, async (page) => (await views(page))[2]?.id, (id) => id === fresh.id);
  const moved = await names(page);
  await rowMenu(page, fresh.id);
  await rowItem(page, 'Close').click();
  await viewCount(page, 3);
  const closed = await entryWith(page, /Closed the view/);
  check('renamed, duplicated, moved up, and closed from a row\'s menu', /^All rows, Mine, All rows 3, Mine 2$/.test(moved) && /Closed the view All rows 3/.test(closed) && (await names(page)) === 'All rows, Mine, Mine 2', `${moved}; then ${await names(page)}; ${closed}`);
  // A press during the row menu's fade is its outside press (WebKit).
  await page.waitForSelector('[data-row-menu]', { state: 'detached', timeout: STEP });
  await page.click('[data-views-menu]');
  await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
  await page.waitForSelector('[data-close-all-ask]', { timeout: STEP });
  await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
  await viewCount(page, 1);
  check('Close all leaves All rows', (await names(page)) === 'All rows' && (await shown(page)).id === 0, await names(page));

  // 2. One key, every summary, typed.
  const SUMMARIES = ['count', 'sum(mass_kg)', 'avg(mass_kg)', 'min(launch_date)', 'max(mass_kg)', 'distinct(owner)', 'median(mass_kg)', 'count(apogee_km)'];
  await command(page, `group orbit ${SUMMARIES.join(' ')}`);
  await showing(page, 'by orbit');
  await idle(page);
  const groups = await counted(page);
  const columns = ((await view(page))?.columns ?? []).map((column) => column.name);
  const chips = await text(page, '#toolbar [data-grouped]');
  const values = await text(page, '#toolbar [data-values]');
  check(
    'group typed: one key and every summary, the values chip a fact (no "Cells", no control)',
    (await shown(page)).kind === 'group' && SUMMARIES.every((summary) => columns.includes(summary)) && columns[0] === 'orbit' && groups.n !== null && groups.n > 1 && /^Group: orbit$/.test(chips) && values.startsWith('count · sum(mass_kg)') && (await page.locator('#toolbar button[data-values]').count()) === 0,
    `${groups.text}; ${chips}; "${values}"; columns ${columns.join(', ')}`,
  );

  await toolbarFits(page, 'by orbit, every summary', check);

  // 3. "Show rows" on the largest group, then `undo`.
  const largest = await showRows(page, 'count', 0);
  check("a group's rows are its count (one key)", largest.group !== null && largest.group === largest.rows && /^orbit = /.test(largest.name), `"${largest.label}" → "${largest.name}", ${largest.count}`);
  await command(page, 'undo');
  await showing(page, 'by orbit');
  const undone = await names(page);
  check('`undo` closes the view a step opened', undone === 'All rows, by orbit', undone);

  // 4. The NULL group.
  await command(page, 'filter orbit is null');
  await idle(page);
  const oneGroup = await counted(page, (n) => n === 1, 'groups');
  if (oneGroup.n !== 1) throw new Error(`\`filter orbit is null\` left "${oneGroup.text}", not one group`);
  const nulls = await showRows(page, 'count', 0);
  const nullFilter = ((await view(page))?.filters ?? []).map((f) => `${f.column} ${f.op}`).join('; ');
  check("the NULL group's rows are its count", nulls.group !== null && nulls.group === nulls.rows && /orbit is null/.test(nullFilter), `"${nulls.label}" → "${nulls.name}", ${nulls.count}; filters ${nullFilter}`);

  // 5. "Show all rows" from a grouped view with a filter of its own.
  const byOrbit = (await views(page)).find((view) => view.name === 'by orbit')!;
  await page.click(`#views li[data-view="${byOrbit.id}"] button`);
  await showing(page, 'by orbit');
  await command(page, 'clear all');
  await command(page, 'filter count > 1000');
  await idle(page);
  await toolbarFits(page, 'by orbit, a filter of its own', check);
  await idle(page);
  const button = await text(page, '#toolbar [data-action-show-all]');
  // The groups' rows aren't counted before they're asked for ("Show all
  // rows"), so their sum is GCAT's, as `just tycho group-check` reads it.
  // Any other text (a reworded or missing button) is NaN, never a pass.
  const behindText = /Show all ([\d,]+) rows/.exec(button)?.[1];
  const behind = behindText !== undefined ? Number(behindText.replaceAll(',', '')) : button === 'Show all rows' ? OVER_1000 : NaN;
  await page.click('#toolbar [data-action-show-all]');
  await until(page, async (page) => (await shown(page)).name, (name) => /^rows of /.test(name), TIMEOUT);
  await idle(page);
  const all = await counted(page, (n) => n < ALL);
  check('"Show all rows" holds its groups\' rows', all.n === behind, `"${button}" → "${(await shown(page)).name}", ${all.text}`);

  // 6. Two keys as JSON, and a period from the editor.
  await page.click('#views li[data-view="0"] button');
  await showing(page, 'All rows');
  await command(page, '{"group": {"keys": ["object_type", "orbit"], "summaries": ["count"]}}', 'pasted');
  await showing(page, 'by object_type, orbit');
  await idle(page);
  const two = await showRows(page, 'count', 0);
  check("two keys pasted as JSON, a group's rows its count", two.group !== null && two.group === two.rows, `"${two.label}" → "${two.name}", ${two.count}`);
  await page.click('#views li[data-view="0"] button');
  await showing(page, 'All rows');
  await newView(page, 0);
  await page.waitForSelector('[data-group-editor]', { timeout: STEP });
  await page.locator('[data-group-editor] [aria-label=Key]').first().click();
  await page.getByRole('option', { name: /^launch_date/ }).click();
  await page.waitForSelector('[role=listbox]', { state: 'detached', timeout: STEP }).catch(() => null);
  const line = await until(page, (page) => text(page, '[data-group-editor] [data-line]'), (line) => /launch_date by year/.test(line));
  await page.locator('[data-group-editor] button', { hasText: /^Group$/ }).click();
  await showing(page, 'by launch_date (year)');
  await idle(page);
  const period = await showRows(page, 'count', 0);
  const periodFilter = ((await view(page))?.filters ?? []).map((f) => `${f.column} ${f.op}`).join('; ');
  check("a period from the editor, its group's rows its count", /^group launch_date by year$/.test(line) && period.group !== null && period.group === period.rows && /launch_date/.test(periodFilter), `"${line}"; "${period.label}" → "${period.name}", ${period.count}`);

  // 7. `duplicates` from the profile's lead.
  await page.click('#views li[data-view="0"] button');
  await showing(page, 'All rows');
  await page.click('#columns button[data-column]:is([aria-label="name"], [aria-label^="name, "])');
  const lead = page.locator('#columns button[data-lead]');
  const leadText = ((await lead.textContent({ timeout: TIMEOUT }).catch(() => null)) ?? '').replace(/\s+/g, ' ').trim();
  await lead.click();
  await showing(page, 'duplicates of name');
  await idle(page);
  const answer = await entryWith(page, /values of name repeat/);
  const repeated = await counted(page);
  check('the lead runs `duplicates`, answered in the log and opened as a view', /values repeat/.test(leadText) && /values of name repeat, in [\d,]+ rows/.test(answer) && (repeated.n ?? 0) > 0, `"${leadText}"; ${answer}; ${repeated.text}`);
  const dupButton = await text(page, '#toolbar [data-action-show-all]');
  const dupBehind = Number(/Show all ([\d,]+) rows/.exec(dupButton)?.[1]?.replaceAll(',', '') ?? NaN);
  await page.click('#toolbar [data-action-show-all]');
  await until(page, async (page) => (await shown(page)).name, (name) => /^rows of /.test(name), TIMEOUT);
  await idle(page);
  const dupRows = await counted(page, (n) => n < ALL);
  check("duplicates' \"Show all rows\" holds every repeated row", dupRows.n === dupBehind && new RegExp(`in ${dupButton.replace(/^Show all /, '').replace(/ rows$/, '')} rows`).test(answer), `"${dupButton}" → ${dupRows.text}`);

  // 8. Stop under a haze, on a large file.
  if (browser !== 'chromium') return;
  if (!existsSync(LARGE)) {
    check('Stop under a haze (skip: no data/drop/asteroids-x27.parquet; `just tycho drop-files x27.parquet`)', true, 'skip');
    return;
  }
  await page.keyboard.press(`${MOD}+K`);
  await page.waitForSelector('#command-bar [role=combobox]', { timeout: STEP });
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.click('#command-bar [data-action=pick]')]);
  await chooser.setFiles(LARGE);
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoView?.source.name === 'asteroids-x27.parquet', null, { timeout: TIMEOUT });
  await idle(page);
  const opened = await names(page);
  const fileRows = (await counted(page, () => true, 'rows')).n;
  await command(page, 'group class count median(H)');
  await page.waitForSelector('[data-task-haze] [data-task-stop]', { timeout: STEP });
  const haze = await text(page, '[data-task-haze]');
  const made = await names(page);
  await page.click('[data-task-haze] [data-task-stop]');
  await viewCount(page, 1);
  await idle(page);
  const reads = fileRows === null ? null : `Reads the ${fileRows.toLocaleString('en-US')} rows`;
  check(
    'Stop under the haze closes the view it was making',
    opened === 'All rows' && reads !== null && haze.includes(reads) && made === 'All rows, by class' && (await names(page)) === 'All rows',
    `opened with ${opened}; "${haze}" (wanted "${reads}"); ${made} → ${await names(page)}`,
  );

  // 8b. A pivot stopped under its haze in each of its task's steps: while
  //     its values are read (the gate `values`), then while it builds
  //     (`build`), each Stop closing its view.
  await page.evaluate(() => {
    const g = globalThis as PivotGlobal;
    g.__checkSteps = [];
    g.__tychoGate = (step) => g.__checkSteps!.push(step);
  });
  for (const step of ['values', 'build']) {
    await page.evaluate(() => ((globalThis as PivotGlobal).__checkSteps = []));
    await command(page, 'group class across first_obs by year median(H)');
    await page.waitForFunction((step) => (globalThis as PivotGlobal).__checkSteps!.includes(step), step, { timeout: TIMEOUT });
    const made = await names(page);
    await page.click('[data-task-haze] [data-task-stop]');
    await viewCount(page, 1);
    await idle(page);
    const steps = await page.evaluate(() => (globalThis as PivotGlobal).__checkSteps!);
    check(
      `a pivot stopped under its haze in its ${step === 'values' ? "values' read" : 'build'} closes its view`,
      made === 'All rows, by class across first_obs (year)' && (await names(page)) === 'All rows' && (step === 'build' || !steps.includes('build')),
      `${made} → ${await names(page)}; steps ${steps.join(', ')}`,
    );
  }
}

async function phone(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  await command(page, 'group orbit');
  await showing(page, 'by orbit');
  await idle(page);
  await page.click('[data-phone-views]');
  await page.waitForSelector('#views-dropdown', { timeout: STEP });
  const rows = (await page.locator('#views-dropdown li[data-view]').allTextContents()).map((row) => row.replace(/\s+/g, ' ').trim());
  check('at a phone the top bar lists the views', rows.length === 2 && /^All rows/.test(rows[0]!) && /^by orbit/.test(rows[1]!) && /groups/.test(rows[1]!), rows.join(' | '));
  await page.locator('#views-dropdown li[data-view="0"] button').first().click();
  await showing(page, 'All rows');
  check('a view shown from it', (await shown(page)).id === 0, await names(page));
}

// ---------------------------------------------------------------- pivots

interface DrawnCell {
  row: number;
  column: number;
  exact: string | null;
  shown: string | null;
  fill: unknown;
}
type PivotGlobal = CheckGlobal & {
  __tychoCells?: DrawnCell[];
  __tychoView?: (NonNullable<CheckGlobal['__tychoView']> & { shade?: string; pinned?: number; of?: { grouping?: { across?: { of: number | null; groups: number | null; values: (string | null)[]; other: boolean } } } }) | null;
  __tychoGate?: (step: string) => void;
  __checkSteps?: string[];
};

/** The shown view's columns' names (a pivot's labels), in order. */
const columnNames = async (page: Page) => ((await view(page))?.columns ?? []).map((column) => column.name);
/** A pivot's spread columns: every column after its keys and its count. */
const spreadOf = (columns: string[]) => columns.slice(columns.indexOf('count') + 1);
const across = (page: Page) => page.evaluate(() => (globalThis as PivotGlobal).__tychoView?.of?.grouping?.across ?? null);
const drawnCells = (page: Page) => page.evaluate(() => (globalThis as PivotGlobal).__tychoCells ?? []);

/** Waits for a view that isn't one of `before` to be shown, and idle. */
async function opened(page: Page, before: Set<number>, timeout = TIMEOUT): Promise<ViewProbe> {
  const now = await until(page, shown, (view) => !before.has(view.id), timeout);
  if (before.has(now.id)) throw new Error(`no new view was shown: ${await names(page)}`);
  await idle(page);
  return shown(page);
}
const ids = async (page: Page) => new Set((await views(page)).map((view) => view.id));

/** The table scrolled sideways until `column` is wholly in the canvas. */
async function scrollTo(page: Page, column: string): Promise<void> {
  let l = await placed(page);
  for (let tries = 0; tries < 40; tries++) {
    const c = l.columns.find((c) => c.name === column);
    if (!c) throw new Error(`no column ${column} in the layout`);
    if (c.left + c.width <= l.right + 0.5) return;
    await page.mouse.move(l.middle.x, l.middle.y);
    await page.mouse.wheel(Math.min(400, c.left + c.width - l.right + 8), 0);
    // Pressed once the scroll has landed (`perf-harness.md`).
    const was = l.scrollX;
    await until(page, placed, (now) => now.scrollX !== was, 2000);
    await frames(page);
    l = await placed(page);
  }
  throw new Error(`the table never scrolled to ${column} (scrollX ${l.scrollX})`);
}

/** A pivot's cell, as a visitor reads it: its drawn text (`?cells`), its
 *  menu's head and first item, and, where the item is offered, the rows
 *  view it opens and that view's count. */
async function pivotCell(page: Page, column: string, row: number): Promise<{ exact: string | null; item: string | null; foot: string; opened: string | null; rows: number | null; ops: string[] }> {
  await scrollTo(page, column);
  const index = (await page.evaluate(() => (globalThis as CheckGlobal).__tychoTableLayout!.columns.map((c) => c.name))).indexOf(column);
  const drawn = await until(page, drawnCells, (cells) => cells.some((cell) => cell.row === row && cell.column === index));
  const exact = drawn.find((cell) => cell.row === row && cell.column === index)?.exact ?? null;
  const at = await cell(page, column, row);
  await page.mouse.move(at.x, at.y);
  await frames(page);
  await page.mouse.click(at.x, at.y, { button: 'right' });
  await page.waitForSelector('[data-menu]', { timeout: STEP });
  // The head is drawn at once; the item once the cell's rows are read.
  await page.waitForSelector('[data-menu] [data-place]', { timeout: STEP });
  await page.waitForTimeout(300);
  const item = page.locator('[data-menu] [role=menuitem]', { hasText: /^Show (these [\d,]+ rows?|this cell's rows|[\d,]+ rows?)$/ }).first();
  const label = (await item.count()) ? ((await item.textContent()) ?? '').trim() : null;
  const foot = await text(page, '[data-menu] [data-foot]');
  if (!label) {
    await page.keyboard.press('Escape');
    await page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP });
    return { exact, item: null, foot, opened: null, rows: null, ops: [] };
  }
  const before = await ids(page);
  await item.click();
  await page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP }).catch(() => null);
  const rowsView = await opened(page, before);
  const count = await counted(page, (n) => n < ALL, 'rows');
  const ops = ((await view(page))?.filters ?? []).map((f) => `${f.column} ${f.op}`);
  return { exact, item: label, foot, opened: rowsView.name, rows: count.n, ops };
}

const numberIn = (label: string | null) => (label ? Number(/([\d,]+)/.exec(label)?.[1]?.replaceAll(',', '') ?? NaN) : NaN);

/** Back to the view named `name`, by its row in the list. */
async function showByName(page: Page, name: string): Promise<void> {
  const target = (await views(page)).find((view) => view.name === name);
  if (!target) throw new Error(`no view ${name}: ${await names(page)}`);
  await page.click(`#views li[data-view="${target.id}"] button`);
  await showing(page, name);
  await idle(page);
}

/** The pivot end to end at 1440 (`?cells`), its numbers
 *  `just tycho group-check`'s for the same pivots over GCAT. */
async function pivotWide(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  await page.click('header [data-action=log]');
  await page.click('header [data-action=columns]');
  await page.waitForSelector('#views', { state: 'visible', timeout: STEP });

  // 10. A grouped view's period key drawn in its period's form.
  let before = await ids(page);
  await command(page, 'group launch_date by month');
  await opened(page, before);
  const months = (await until(page, drawnCells, (cells) => cells.some((cell) => cell.row === 0 && cell.column === 0))).find((cell) => cell.row === 0 && cell.column === 0);
  check("a grouped view's month drawn as its month, its value the month's start", /^\d{4}-\d{2}$/.test(months?.shown ?? '') && months?.exact === `${months?.shown}-01`, JSON.stringify(months));

  // 11. A period spread's labels, by a period's key (group-check: 70 rows
  //     by 26 columns, 24 quarters in time order, NULL's, and "Other").
  await showByName(page, 'All rows');
  before = await ids(page);
  await command(page, 'group launch_date by year across end_date by quarter');
  const quarters = await opened(page, before);
  const groups = await counted(page, () => true, 'groups');
  const spread = spreadOf(await columnNames(page));
  const labels = spread.slice(0, -2);
  const inTime = labels.every((label, at) => at === 0 || labels[at - 1]! < label);
  const years = await drawnCells(page);
  const key = years.find((cell) => cell.row === 0 && cell.column === 0);
  check(
    "a period spread's columns labeled in the period's form, in time order, by a key drawn as its year",
    groups.n === 70 && spread.length === 26 && labels.every((label) => /^\d{4} Q[1-4]$/.test(label)) && inTime && spread.at(-2) === 'NULL' && spread.at(-1) === 'Other' && /^\d{4}$/.test(key?.shown ?? '') && key?.exact === `${key?.shown}-01-01`,
    `"${quarters.name}", ${groups.text}, ${spread.length} columns: ${spread.join(', ')}; key ${JSON.stringify(key)}`,
  );

  // 12. A capped pivot (group-check: 123 rows by 25 columns): its chip,
  //     "Other" last, and its cells' rows, "Other"'s through `not in`.
  await showByName(page, 'All rows');
  before = await ids(page);
  await command(page, 'group country across vehicle');
  const capped = await opened(page, before);
  const cappedGroups = await counted(page, () => true, 'groups');
  const vehicles = spreadOf(await columnNames(page));
  const chips = [await text(page, '#toolbar [data-grouped]'), await text(page, '#toolbar [data-across]')];
  const read = await across(page);
  check(
    'a capped pivot: 24 columns and "Other", its chip saying how many of how many',
    capped.name === 'by country across vehicle' && cappedGroups.n === 123 && vehicles.length === 25 && vehicles.at(-1) === 'Other' && chips[0] === 'Group: country' && chips[1] === `Across: vehicle · 24 of ${read?.of?.toLocaleString('en-US')}` && read?.other === true,
    `"${capped.name}", ${cappedGroups.text}; ${chips.join(' | ')}; ${vehicles.length} columns, last ${vehicles.at(-1)}; of ${read?.of}`,
  );
  const first = await pivotCell(page, vehicles[0]!, 0);
  check("a spread cell's rows are its count", /^Show these [\d,]+ rows?$/.test(first.item ?? '') && numberIn(first.item) === Number(first.exact) && first.rows === Number(first.exact), JSON.stringify(first));
  await command(page, 'undo');
  await showing(page, capped.name);
  await idle(page);
  const other = await pivotCell(page, 'Other', 0);
  check(
    '"Other"\'s rows are its count, every vehicle but the 24 shown',
    numberIn(other.item) === Number(other.exact) && other.rows === Number(other.exact) && /every vehicle but the 24 shown/.test(other.foot) && other.ops.includes('vehicle not in'),
    JSON.stringify(other),
  );
  await command(page, 'undo');
  await showing(page, capped.name);
  await idle(page);

  // 13. The shade's switch, from the values chip's popover, and `undo`.
  const fills = async () => (await drawnCells(page)).filter((cell) => cell.column >= 2 && cell.fill !== null).length;
  const shaded = await until(page, fills, (n) => n > 0);
  const chip = page.locator('#toolbar button[data-values]');
  const named = async () => (await chip.getAttribute('aria-label', { timeout: STEP }).catch(() => null)) ?? '';
  const valuesChip = { text: await text(page, '#toolbar [data-values]'), name: await named() };
  check("a pivot's values chip reads \"Cells: count\", its name the shade", valuesChip.text === 'Cells: count' && valuesChip.name === 'Cells: count, shaded by value', JSON.stringify(valuesChip));
  await page.click('#toolbar [data-values]');
  await page.waitForSelector('[data-shade]', { timeout: STEP });
  await page.click('[data-shade]');
  const off = await until(page, (page) => page.evaluate(() => (globalThis as PivotGlobal).__tychoView?.shade ?? null), (shade) => shade === 'none');
  const plain = await until(page, fills, (n) => n === 0);
  const entry = await entryText(page);
  const offName = await named();
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-shade]', { state: 'detached', timeout: STEP }).catch(() => null);
  await command(page, 'undo');
  const on = await until(page, (page) => page.evaluate(() => (globalThis as PivotGlobal).__tychoView?.shade ?? null), (shade) => shade === null);
  const again = await until(page, fills, (n) => n > 0);
  check('the shade switched off from the values chip, in the log and its name, and on again by `undo`', shaded > 0 && off === 'none' && plain === 0 && offName === 'Cells: count, not shaded' && on === null && again > 0, `${shaded} shaded cells; off: "${off}", ${plain}, "${offName}"; "${entry}"; undone: ${on}, ${again}`);

  // 14. The group editor's line before the press (Pivot 2), then Pivot
  //     (group-check, payloads: 122 rows by 10 columns).
  await showByName(page, 'All rows');
  await command(page, 'filter object_type = Payload');
  await idle(page);
  await newView(page, 0);
  await page.waitForSelector('[data-group-editor]', { timeout: STEP });
  await page.locator('[data-group-editor] [aria-label=Key]').first().click();
  await page.getByRole('option', { name: /^country(?!_)/ }).click();
  await page.waitForSelector('[role=listbox]', { state: 'detached', timeout: STEP }).catch(() => null);
  await page.locator('[data-group-editor] [aria-label="Pivot column"]').click();
  await page.getByRole('option', { name: /^orbit(?!_)/ }).click();
  await page.waitForSelector('[role=listbox]', { state: 'detached', timeout: STEP }).catch(() => null);
  const said = await until(page, (page) => text(page, '[data-group-editor] [data-spread]:not([data-reading])'), (line) => line !== '', TIMEOUT);
  const line = await text(page, '[data-group-editor] [data-line]');
  before = await ids(page);
  await page.locator('[data-group-editor] button', { hasText: /^Pivot$/ }).click();
  const pivot = await opened(page, before);
  const pivotGroups = await counted(page, () => true, 'groups');
  const orbits = spreadOf(await columnNames(page));
  const answer = await entryText(page);
  check(
    "the editor says the pivot's columns before the press, and Pivot opens them",
    /^orbit has 9 values and nulls in the rows in view: 10 columns, the largest first\.$/.test(said) && line === 'group country across orbit' && pivot.name === 'by country across orbit' && pivotGroups.n === 122 && orbits.length === 10 && orbits.includes('NULL') && /122 groups · 10 columns of the 29,118 rows in view/.test(answer),
    `"${said}"; "${line}"; "${pivot.name}", ${pivotGroups.text}; ${orbits.join(', ')}; "${answer}"`,
  );
  // Its largest country's cells, each column's rows its count (group-check
  // reads every cell's).
  for (const column of [orbits[0]!, 'NULL']) {
    const got = await pivotCell(page, column, 0);
    const zero = got.exact === '0';
    check(
      `a cell's rows are its count (${column}${zero ? ', a 0: none offered' : ''})`,
      zero ? got.item === null : numberIn(got.item) === Number(got.exact) && got.rows === Number(got.exact) && got.ops.length === 3,
      JSON.stringify(got),
    );
    if (!zero) {
      await command(page, 'undo');
      await showing(page, pivot.name);
      await idle(page);
    }
  }
}

/** At 390 with touch: a pivot typed, its key pinned and on screen after a
 *  sideways scroll, and the shade switched from the spread's chip's sheet. */
async function pivotPhone(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  const before = await ids(page);
  await command(page, 'group country across orbit');
  await opened(page, before);
  const layout = async () => {
    const l = await placed(page);
    return { scrollX: l.scrollX, columns: l.columns.slice(0, 2).map((c) => ({ name: c.name, left: c.left })) };
  };
  const start = await layout();
  await scrollTo(page, 'NULL');
  const after = await layout();
  const pinned = await page.evaluate(() => (globalThis as PivotGlobal).__tychoView?.pinned ?? 0);
  check(
    'at a phone the key stays pinned while the spread columns scroll',
    pinned === 1 && after.scrollX > 0 && after.columns[0]?.name === 'country' && after.columns[0].left === start.columns[0]?.left && (after.columns[1]?.left ?? 0) < (start.columns[1]?.left ?? 0),
    `pinned ${pinned}; ${JSON.stringify(start)} → ${JSON.stringify(after)}`,
  );
  await page.click('#toolbar [data-across]');
  await page.waitForSelector('[data-shade]', { timeout: STEP });
  const sheet = await text(page, '[role=group][aria-label="The pivot"]');
  await page.click('[data-shade]');
  const off = await until(page, (page) => page.evaluate(() => (globalThis as PivotGlobal).__tychoView?.shade ?? null), (shade) => shade === 'none');
  check("the spread's chip opens the pivot's sheet, and its switch turns the shade off", /Group\s*country/.test(sheet) && /Across\s*orbit/.test(sheet) && /Cells\s*count/.test(sheet) && off === 'none', `"${sheet}"; ${off}`);
}

/** Under the peak's line lowered to 2 MiB: a pivot refused at its
 *  admission, its error on its row. */
async function refusedPivot(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  await page.click('header [data-action=columns]');
  await page.waitForSelector('#views', { state: 'visible', timeout: STEP });
  await command(page, 'group country across orbit');
  await showing(page, 'by country across orbit');
  await failedCount(page, check, 'a pivot', "Groups couldn't be made");
}

/** `--only firefox,webkit`: those browsers alone. Any other flag is refused. */
const onlyAt = process.argv.findIndex((arg) => arg === '--only' || arg.startsWith('--only='));
const onlyArg = onlyAt < 0 ? undefined : process.argv[onlyAt]!.startsWith('--only=') ? process.argv[onlyAt]!.slice('--only='.length) : process.argv[onlyAt + 1];
const only = onlyArg && !onlyArg.startsWith('-') ? onlyArg.split(',').filter(Boolean) : undefined;
const stray = process.argv.slice(2).filter((arg, at) => arg.startsWith('-') && at + 2 !== onlyAt);
if (stray.length) {
  console.error(`unknown flag ${stray.join(', ')}; takes [url] [--only chromium,firefox,webkit]`);
  process.exit(2);
}
const unknown = (only ?? []).filter((name) => !['chromium', 'firefox', 'webkit'].includes(name));
if (onlyAt >= 0 && (!only || unknown.length)) {
  console.error(`--only takes chromium, firefox, webkit; got ${onlyArg ?? 'nothing'}`);
  process.exit(2);
}
const ENGINES = [
  { name: 'chromium', type: chromium },
  { name: 'firefox', type: firefox },
  { name: 'webkit', type: webkit },
].filter((engine) => !only || only.includes(engine.name)) as { name: string; type: BrowserType }[];

/** A view refused at its admission (`crate/src/peak.rs`' words), its error
 *  on its row in the list, and its count saying it couldn't be made. */
async function failedCount(page: Page, check: Check, what: string, words: string): Promise<void> {
  const failed = await until(page, shown, (view) => view.error !== null).catch(() => null);
  const count = await until(page, (page) => text(page, '#toolbar [data-count]'), (text) => text === words).catch(() => null);
  check(
    `${what} refused at its admission says its count couldn't be made`,
    !!failed?.error && /needs about [\d,]+ MiB of DuckDB's memory while it builds/.test(failed.error) && count === words,
    `"${failed?.name}": ${failed?.error ?? 'no error'}; the count "${count ?? (await text(page, '#toolbar [data-count]'))}"`,
  );
  // No rows to sort: no header draws an arrow, so no press does nothing.
  const arrows = (page: Page) => page.evaluate(() => ((globalThis as CheckGlobal).__tychoTableLayout?.columns ?? []).filter((column) => column.arrow).map((column) => column.name));
  const left = await until(page, arrows, (names) => names.length === 0);
  check(`${what} refused at its admission draws no sort arrow`, left.length === 0, left.length ? `arrows on ${left.join(', ')}` : 'none');
}

/** Under the peak's line lowered to 2 MiB (`?peak_line_mib=`, `peak.rs`'
 *  `line`), under a grouping of the sample's estimate: `group orbit`
 *  refused. */
async function refusedGroup(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  await page.click('header [data-action=columns]');
  await page.waitForSelector('#views', { state: 'visible', timeout: STEP });
  await command(page, 'group orbit');
  await showing(page, 'by orbit');
  await failedCount(page, check, 'a grouping', "Groups couldn't be made");
}

/** Under the peak's line lowered to 96 MiB: a grouping fits, its "Show all
 *  rows" (an index, 128 MiB at least) doesn't. */
async function refusedRows(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  await page.click('header [data-action=columns]');
  await page.waitForSelector('#views', { state: 'visible', timeout: STEP });
  await command(page, 'group orbit');
  await showing(page, 'by orbit');
  await counted(page, (n) => n === 10, 'groups');
  await command(page, 'filter count > 1000');
  await idle(page);
  await page.click('#toolbar [data-action-show-all]');
  await showing(page, 'rows of by orbit');
  await failedCount(page, check, '"Show all rows"', "Rows couldn't be made");
}

/** A page with its errors collected, run through `drive`. */
async function runIn(context: BrowserContext, name: string, drive: (page: Page, browser: string, check: Check) => Promise<void>, at: string, params: Record<string, string> = {}): Promise<Outcome[]> {
  const errors: string[] = [];
  const outcomes: Outcome[] = [];
  try {
    const page = await context.newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(message.text());
    });
    const at = new URL(url.href);
    for (const [key, value] of Object.entries(params)) at.searchParams.set(key, value);
    await page.goto(at.href);
    await drive(page, name, (what, ok, detail) => outcomes.push({ what, ok, detail }));
  } catch (error) {
    outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n').slice(0, 3).join(' / ') : String(error) });
  }
  for (const error of errors) outcomes.push({ what: 'no console error', ok: false, detail: error });
  return outcomes.map((outcome) => ({ ...outcome, what: `${at}: ${outcome.what}` }));
}

let failures = 0;
for (const { name, type } of ENGINES) {
  const browser = await type.launch();
  let outcomes: Outcome[] = [];
  try {
    const desk = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    outcomes = await runIn(desk, name, wide, '1440');
    await desk.close();
    const pivotDesk = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    outcomes.push(...(await runIn(pivotDesk, name, pivotWide, '1440, pivots', { cells: '' })));
    await pivotDesk.close();
    for (const [drive, line] of [[refusedGroup, '2'], [refusedRows, '96'], [refusedPivot, '2']] as const) {
      const low = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      outcomes.push(...(await runIn(low, name, drive, `1440, line ${line} MiB`, { peak_line_mib: line })));
      await low.close();
    }
    const touch = await browser.newContext({ viewport: { width: 390, height: 760 }, hasTouch: true });
    outcomes.push(...(await runIn(touch, name, phone, '390')));
    await touch.close();
    const pivotTouch = await browser.newContext({ viewport: { width: 390, height: 760 }, hasTouch: true });
    outcomes.push(...(await runIn(pivotTouch, name, pivotPhone, '390, a pivot')));
  } finally {
    await browser.close();
  }
  for (const outcome of outcomes) {
    if (!outcome.ok) failures += 1;
    console.log(`${name.padEnd(9)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
  }
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
