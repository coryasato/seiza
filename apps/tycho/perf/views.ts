// The views list as the owner's review left it, the notice, the Engine tab,
// and `duplicates` opening its view at once, in Chromium, Firefox, and
// WebKit, in the sample, driven as a visitor drives them and read back from
// `globalThis.__tychoViews` (`?bench`), the log's entries, and the DOM.
//
// At 1440×900:
// 1. All rows alone: the head counts 1 and says no cap, the list ends in
//    its foot ("New view", DuckDB's memory "n of 2,918 MiB"), All rows has
//    no menu, and the list none of its own.
// 2. New view's menu is headed "From All rows · 71,431 rows", its items
//    without "this view"; Duplicate makes "All rows 2", a click's entry.
// 3. A row's menu: Rename (a field in its row), Move up and Move down
//    (each disabled at its end, saying why), and Close, a log entry saying
//    which view is shown.
//    A new view, and the bar opened before its table is given the focus:
//    the bar keeps the keys, and its line; a press on the table still
//    closes it.
// 4. `group orbit count` typed: the bar's foot names the view it reads
//    before Enter; the group editor's line names it too.
// 5. `duplicates jcat`: its view is in the list at once; nothing repeats,
//    so it stays, "No duplicates" under the haze with the log's line;
//    the bar, open on its answer, keeps the focus (the haze takes none
//    from a field typed in), and Escape gives it back to New view; Enter
//    on "Close this view" closes it back to All rows.
//    `duplicates owner` opens the values that repeat.
// 6. The ceiling: views made up to 100, the next refused in a notice in
//    the accent's tone, dismissed by its ×, and shown again when it's
//    refused again. Close all asks once in the list's menu, and its
//    answer closes every view but All rows, one log entry.
// 7. The Engine tab, opened from the foot's memory: DuckDB's memory
//    against the peak's line, with what the line means; a filter and a sort on All rows listed as its
//    index and its copy with no Close; a grouping's view with Close, which
//    closes it; no collapse button in the panel. The haze's token `--veil`
//    is set in both themes, and differs.
// 8. Tab from the bar to the table's field, a tab stop: the bar closes and
//    the table has the keys.
// At 390×760 with touch: the top bar's views button opens the list with
// the same foot, and the panels' sheet has an Engine tab.
// No console errors.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/views.ts [url] [--only chromium,firefox,webkit]

import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { panel } from './panels.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const TIMEOUT = 60_000;
const STEP = 15_000;
const MOD = 'ControlOrMeta';
/** The ceiling (`views::MOST`). */
const MOST = 100;

interface ViewProbe {
  id: number;
  name: string;
  current: boolean;
  reading: boolean;
  answer: { head: string; code: string; text: string } | null;
}

type CheckGlobal = {
  __tychoView?: { source: { name: string }; filters?: unknown[]; sort?: unknown } | null;
  __tychoViews?: { views: ViewProbe[]; tasks: unknown[]; current: number };
  __tychoWorkbench?: { status?: string | null };
};

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}
type Check = (what: string, ok: boolean, detail: string) => void;

const views = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.views);
const names = async (page: Page) => (await views(page)).map((view) => view.name);
const text = async (page: Page, selector: string) => ((await page.locator(selector).first().textContent({ timeout: STEP }).catch(() => null)) ?? '').replace(/\s+/g, ' ').trim();

/** Waits for `count` views. */
const viewCount = (page: Page, count: number) => page.waitForFunction((count) => (globalThis as CheckGlobal).__tychoViews!.views.length === count, count, { timeout: STEP });

const entryText = async (page: Page) => ((await page.locator('#log li[data-entry]').last().textContent({ timeout: STEP }).catch(() => null)) ?? '').replace(/\s+/g, ' ');
/** The log's last entry once it reads as `test` (the list publishes a
 *  change before the frame that draws its entry), or as it is by then. */
async function entryWith(page: Page, test: RegExp): Promise<string> {
  const end = Date.now() + STEP;
  let entry = await entryText(page);
  while (!test.test(entry) && Date.now() < end) {
    // wait: poll
    await page.waitForTimeout(50);
    entry = await entryText(page);
  }
  return entry;
}

/** Opens the bar, types `line`, and returns before Enter. */
async function type(page: Page, line: string): Promise<void> {
  for (let tries = 0; ; tries++) {
    await page.keyboard.press(`${MOD}+K`);
    const bar = await page.waitForSelector('#command-bar [role=combobox]', { timeout: 2000 }).catch(() => null);
    if (bar) break;
    if (tries === 5) throw new Error(`the command bar didn't open for "${line}"`);
  }
  await page.keyboard.type(line);
}

/** Types `line` into the command bar and runs it. */
async function command(page: Page, line: string): Promise<void> {
  await type(page, line);
  await page.keyboard.press('Enter');
  // wait: to convert (the bar detached, or the command's answer shown)
  await page.waitForTimeout(250);
  // An answer keeps the bar open.
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  await page.waitForSelector('#command-bar [role=combobox]', { state: 'detached', timeout: STEP }).catch(() => null);
}

/** Waits until no task runs and no index or copy is being built. */
async function idle(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const g = globalThis as CheckGlobal;
      const count = document.querySelector('[data-count]')?.textContent ?? '';
      return g.__tychoViews!.tasks.length === 0 && !/Counting|Filtering/.test(count) && !/Filtering|Sorting/.test(g.__tychoWorkbench?.status ?? '');
    },
    null,
    { timeout: TIMEOUT },
  );
  // wait: to convert (what is read next: the table drawn at rest)
  await page.waitForTimeout(300);
}

async function openSample(page: Page): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await page.click('#first [data-action=sample]');
  await page.waitForFunction(() => !!(globalThis as CheckGlobal).__tychoView?.source, null, { timeout: TIMEOUT });
  await waitMark(page, 'tycho:first-rows', 0, TIMEOUT);
}

const LIST = 'section[aria-label=Views]';

/** Presses New view in the panel's foot, then its menu's `item` (by its
 *  place: the names share words). */
async function newView(page: Page, item: number): Promise<void> {
  await page.click(`${LIST} [data-new-view]`);
  await page.locator('[data-plus-menu] [role=menuitem]').nth(item).click();
}

/** Opens view `id`'s row's menu. */
async function rowMenu(page: Page, id: number): Promise<void> {
  // The last menu's fade (100 ms) ends first: a press while it's still
  // closing found the closing menu, and in WebKit the new one never opened.
  await page.waitForSelector('[data-row-menu]', { state: 'detached', timeout: STEP });
  await page.hover(`#views li[data-view="${id}"]`);
  await page.click(`#views li[data-view="${id}"] [data-view-menu]`);
  await page.waitForSelector('[data-row-menu][data-open]', { timeout: STEP });
}
const menuItem = (page: Page, name: string) => page.locator('[data-row-menu] [role=menuitem]', { hasText: name });

async function wide(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  await panel(page, 'log', true);
  await panel(page, 'columns', true);
  await page.waitForSelector('#views', { state: 'visible', timeout: STEP });

  // 1. All rows alone.
  await page.waitForSelector(`${LIST} [data-memory]`, { timeout: STEP });
  const foot = await text(page, `${LIST} [data-views-foot]`);
  const head = await text(page, `${LIST} > div`);
  check(
    'All rows alone ends in its foot, and no cap is said',
    /^Views ?1$/.test(head) && /New view/.test(foot) && /\d of 2,918 MiB/.test(foot) && (await page.locator('#views [data-view-menu]').count()) === 0 && (await page.locator('[data-views-menu]').count()) === 0,
    `head "${head}", foot "${foot}"`,
  );

  // 2. New view's menu, and Duplicate.
  await page.click(`${LIST} [data-new-view]`);
  const from = await text(page, '[data-plus-from]');
  const items = (await page.locator('[data-plus-menu] [role=menuitem] > span > span:first-child').allTextContents()).join(' | ');
  check('New view is headed by the view it reads', /^From ?All rows ?· 71,431 rows$/.test(from) && items === 'Group or pivot… | Find duplicates… | Duplicate | New view of all rows', `"${from}"; ${items}`);
  await page.locator('[data-plus-menu] [role=menuitem]').nth(2).click();
  await viewCount(page, 2);
  const duplicated = await entryWith(page, /Duplicated the view as All rows 2/);
  check('Duplicate makes a view of the shown one', (await names(page)).join(', ') === 'All rows, All rows 2' && /Duplicated the view as All rows 2/.test(duplicated), `${(await names(page)).join(', ')}; ${duplicated.trim()}`);

  // 3. A row's menu.
  await newView(page, 3);
  await viewCount(page, 3);
  let list = await views(page);
  const [second, third] = [list[1]!.id, list[2]!.id];
  await rowMenu(page, third);
  const menu = (await page.locator('[data-row-menu] [role=menuitem]').allTextContents()).map((item) => item.trim()).join(' | ');
  const downOff = await menuItem(page, 'Move down').getAttribute('aria-disabled');
  await menuItem(page, 'Move up').click();
  await page.waitForFunction((third) => (globalThis as CheckGlobal).__tychoViews!.views[1]!.id === third, third, { timeout: STEP });
  await rowMenu(page, third);
  const upOff = await menuItem(page, 'Move up').getAttribute('aria-disabled');
  await menuItem(page, 'Move down').click();
  await page.waitForFunction((second) => (globalThis as CheckGlobal).__tychoViews!.views[1]!.id === second, second, { timeout: STEP });
  check(
    "a row's menu moves its view, each end held",
    menu === 'Rename | Duplicate | Move up | Move downthe last view | Close' && downOff === 'true' && upOff === 'true',
    `${menu}; Move down ${downOff === 'true' ? 'off' : 'on'} at the end, Move up ${upOff === 'true' ? 'off' : 'on'} under All rows`,
  );
  await rowMenu(page, second);
  await menuItem(page, 'Rename').click();
  const field = page.locator('#views input[aria-label^="Rename "]');
  await field.fill('Payloads');
  await field.press('Enter');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.views[1]!.name === 'Payloads', null, { timeout: STEP });
  await rowMenu(page, second);
  await menuItem(page, 'Close').click();
  await viewCount(page, 2);
  const closed = await entryWith(page, /Closed the view "Payloads"/);
  list = await views(page);
  check('Close is in the menu, and a log entry', /Closed the view "Payloads"/.test(closed) && /Showing "/.test(closed) && (await page.locator('#views [aria-label^="Close "]').count()) === 0, closed.trim());
  // A new view, and the bar opened in the task its item is pressed in: the
  // table's focus lands a frame or more later, on a bar already open. (A
  // switch to a view already drawn moves no focus on the page.)
  await page.click(`${LIST} [data-new-view]`);
  await page.waitForFunction(() => !!document.activeElement?.closest('[data-plus-menu]'), null, { timeout: STEP });
  const took = await page.evaluate(
    () =>
      new Promise<boolean>((resolve) => {
        document.querySelector('body > textarea')!.addEventListener('focus', () => setTimeout(() => resolve(true)), { once: true }); // wait: fixed, the task that moved the focus over
        setTimeout(() => resolve(false), 5000); // wait: deadline
        document.querySelectorAll<HTMLElement>('[data-plus-menu] [role=menuitem]')[3]!.click();
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true, cancelable: true }));
      }),
  );
  await page.keyboard.type('jump 5');
  const kept = await page.evaluate(() => {
    const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]');
    return { line: input?.value ?? null, focused: !!input && document.activeElement === input };
  });
  check("the bar opened as a new view's focus lands keeps the keys and its line", took && kept.focused && kept.line === 'jump 5', `focus given to the table meanwhile: ${took}; ${JSON.stringify(kept)}`);
  await page.locator('#table-slot canvas').click({ position: { x: 300, y: 600 } });
  const left = await page.waitForSelector('#command-bar', { state: 'detached', timeout: STEP }).then(() => page.waitForFunction(() => document.activeElement?.matches('body > textarea'), null, { timeout: STEP })).then(() => true, () => false);
  check("…and a press on the table closes it, the keys the table's", kept.focused && left, `closed, the table focused: ${left}`);
  for (const { id } of (await views(page)).slice(1)) {
    const left = (await views(page)).length - 1;
    await rowMenu(page, id);
    await menuItem(page, 'Close').click();
    await viewCount(page, left);
    // The shown view's row takes the focus once the close is drawn, a frame
    // or more after the count (`views.tsx`, `focusAsk`): a bar opened before
    // it, sooner than a hand can (within about 60 ms), closes under its line.
    await page.waitForFunction(() => document.activeElement?.matches('#views li[data-view] [data-view-name][aria-current]'), null, { timeout: STEP });
  }

  // 4. The view a new one reads, in the bar's foot and the editor's line.
  await type(page, 'group orbit count');
  const reads = await text(page, '#command-bar [data-foot-right]');
  await page.keyboard.press('Enter');
  await viewCount(page, 2);
  await idle(page);
  if (await page.$('#command-bar [role=combobox]')) await page.keyboard.press('Escape');
  check("the bar's foot names the view a command reads", reads === 'Reads the view "All rows" · 71,431 rows', `"${reads}"`);
  await page.click('#views li[data-view="0"] button');
  await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews!.current === 0, null, { timeout: STEP });
  await newView(page, 0);
  const line = await text(page, '[data-group-editor] [data-reads]');
  await page.keyboard.press('Escape');
  await page.waitForSelector('[data-group-editor]', { state: 'detached', timeout: STEP });
  check("the group editor's line names it", line === 'Reads the 71,431 rows of All rows, and opens as a view of its own.', `"${line}"`);

  // 5. `duplicates` opens its view at once; nothing repeating stays.
  await type(page, 'duplicates jcat');
  await page.keyboard.press('Enter');
  await viewCount(page, 3);
  const atOnce = (await views(page)).find((view) => view.name === 'duplicates of jcat');
  await idle(page);
  await page.waitForSelector('[data-view-answer]', { timeout: STEP });
  const answer = await text(page, '[data-view-answer]');
  // The answer lands while the bar, open on it, holds the focus: the haze
  // takes none from a field typed in (`docs/DECISIONS.md`, "Jump to row
  // and focus", 2026-12-07), and Escape gives it back where the bar was
  // opened from, New view.
  const inBar = await page.evaluate(() => !!document.activeElement?.closest('#command-bar'));
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => document.activeElement?.textContent === 'New view', null, { timeout: STEP }).catch(() => null);
  const focused = await page.evaluate(() => document.activeElement?.textContent ?? '');
  const logged = await entryText(page);
  check(
    'duplicates opens its view at once, and nothing repeating stays and says so',
    !!atOnce && (atOnce.reading || atOnce.answer !== null) && atOnce.current && /^No duplicates ?Close this view ?"jcat" is unique in the 71,431 rows in view\.$/.test(answer) && /"jcat" is unique in the 71,431 rows in view/.test(logged),
    `in the list at once: ${!!atOnce}; "${answer}"`,
  );
  check("the haze's answer leaves the focus in the bar, and Escape gives it back to New view", inBar && focused === 'New view', `in the bar: ${inBar}; then on "${focused}"`);
  await page.locator('[data-view-answer] button', { hasText: 'Close this view' }).focus();
  await page.keyboard.press('Enter');
  await viewCount(page, 2);
  const back = await page.evaluate(() => (globalThis as CheckGlobal).__tychoViews!.current);
  const said = await entryWith(page, /Closed the view "duplicates of jcat"/);
  check('Enter closes it, back to the view it was asked in', back === 0 && /Closed the view "duplicates of jcat"/.test(said) && /Showing "All rows"/.test(said), `shown: view ${back}; ${said.trim()}`);
  await command(page, 'duplicates owner');
  await idle(page);
  const repeats = await text(page, '#toolbar');
  const owner = (await views(page)).find((view) => view.name === 'duplicates of owner');
  check('duplicates with values that repeat opens them', !!owner && owner.current && owner.answer === null && /Filters · 1/.test(repeats) && /[1-9][\d,]* groups/.test(repeats) && (await page.locator('[data-view-answer]').count()) === 0, repeats);

  // 6. The ceiling, its notice, and Close all.
  let made = (await views(page)).length;
  while (made < MOST) {
    await newView(page, 3);
    made += 1;
    await viewCount(page, made);
  }
  const before = await page.locator('[data-notice]').count();
  await newView(page, 3);
  await page.waitForSelector('[data-notice]', { timeout: STEP });
  const ceiling = await text(page, '[data-notice-text]');
  const tone = await page.getAttribute('[data-notice]', 'data-notice');
  await page.click('[data-notice] [aria-label=Dismiss]');
  await page.waitForSelector('[data-notice]', { state: 'detached', timeout: STEP });
  await newView(page, 3);
  const again = await page.waitForSelector('[data-notice]', { timeout: STEP }).then(
    () => true,
    () => false,
  );
  check(
    'the hundredth view is the ceiling, said in a notice, and said again after a dismiss',
    before === 0 && (await views(page)).length === MOST && ceiling === "100 views. You found the ceiling: it's there for your browser's memory. Close one to make another." && tone === 'accent' && again,
    `${(await views(page)).length} views; "${ceiling}" (${tone}); shown again: ${again}`,
  );
  // New view's menu fades after its refused item: a press while it's still
  // closing was its outside press, and in WebKit the list's menu never opened.
  await page.waitForSelector('[data-plus-menu]', { state: 'detached', timeout: STEP });
  await page.click('[data-views-menu]');
  const item = await text(page, '[data-views-list-menu] [role=menuitem]');
  await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
  const ask = await text(page, '[data-close-all-ask]');
  const still = (await views(page)).length;
  await page.locator('[data-views-list-menu] [role=menuitem]').first().click();
  await viewCount(page, 1);
  const all = await entryWith(page, /Closed all 99 other views/);
  check(
    'Close all asks once, then closes every view but All rows',
    /^Close all 99 views ?All rows stays$/.test(item) && ask === 'Close all 99 views? A closed view has no undo.' && still === MOST && /Closed all 99 other views/.test(all) && (await page.locator('[data-notice]').count()) === 0,
    `"${item}"; "${ask}"; ${still} views until it's answered; ${all.trim()}`,
  );

  // 7. The Engine tab.
  await command(page, 'filter object_type = Payload');
  await idle(page);
  await command(page, 'sort launch_date');
  await idle(page);
  await command(page, 'group orbit count');
  await idle(page);
  await page.click(`${LIST} [data-memory]`);
  await page.waitForSelector('#engine', { state: 'visible', timeout: STEP });
  await page.waitForFunction(() => /a filter's index, a sort's copy/.test(document.querySelector('#engine [data-engine-view="0"]')?.textContent ?? ''), null, { timeout: STEP }).catch(() => null);
  const memory = await text(page, '#engine [data-engine-memory]');
  const own = await text(page, '#engine [data-engine-view="0"]');
  const grouped = (await views(page)).find((view) => view.name === 'by orbit')!;
  const groups = await text(page, `#engine [data-engine-view="${grouped.id}"]`);
  const tabs = (await page.locator('#log [role=tab]').allTextContents()).join(', ');
  check(
    'the Engine tab lists what each view built',
    /^\d[\d,]* of 2,918 MiB$/.test(memory) && /a filter's index, a sort's copy · 29,118 rows · clear its sort and filters to free them/.test(own) && !/Close/.test(own) && /its groups · 10 rows/.test(groups) && /Close$/.test(groups),
    `${memory}; ${own}; ${groups}`,
  );
  const note = await text(page, '#engine');
  check("the Engine tab's meter says what its line means", note.includes("A filter, sort, or grouping starts only if it fits in what's left while it builds. Closing a view frees what it holds."), note.slice(0, 300));
  check("the panel's tabs are Log, Row, and Engine, with no collapse button of its own", tabs === 'Log, Row, Engine' && (await page.locator('#log [aria-label="Collapse the panel"]').count()) === 0, tabs);
  await page.click(`#engine [data-engine-view="${grouped.id}"] button`);
  await viewCount(page, 1);
  await page.waitForSelector(`#engine [data-engine-view="${grouped.id}"]`, { state: 'detached', timeout: STEP }).catch(() => null);
  const listed = await page.locator(`#engine [data-engine-view="${grouped.id}"]`).count();
  // The log is drawn only on its own tab.
  await page.locator('#log [role=tab]', { hasText: 'Log' }).click();
  const freed = await entryWith(page, /Closed the view "by orbit"/);
  check('a view closes from the Engine tab', listed === 0 && /Closed the view "by orbit"/.test(freed), `${(await names(page)).join(', ')}; ${freed.trim()}`);

  // The haze's own token, in both themes.
  const veil = () => page.evaluate(() => [document.documentElement.dataset.theme ?? '', getComputedStyle(document.documentElement).getPropertyValue('--veil').trim()]);
  const one = await veil();
  await page.click('[data-action=theme]');
  await page.waitForFunction((theme) => document.documentElement.dataset.theme !== theme, one[0], { timeout: STEP });
  const other = await veil();
  check("the haze's token is set in both themes", one[1] !== '' && other[1] !== '' && one[1] !== other[1], `${one[0]}: ${one[1]}; ${other[0]}: ${other[1]}`);

  // 8. Tab from the bar to the table's field, a tab stop of its own: the
  // stops between them are taken out, since each browser has its own (Safari
  // skips buttons, the others stop at a list that scrolls). Last, as the page is left so.
  await page.keyboard.press(`${MOD}+K`);
  await page.waitForFunction(() => !!document.activeElement?.closest('#command-bar'), null, { timeout: STEP });
  await page.evaluate(() => {
    for (const stop of document.querySelectorAll<HTMLElement>('body *')) if (stop !== document.activeElement && !stop.matches('body > textarea')) stop.tabIndex = -1;
  });
  await page.keyboard.press('Tab');
  const tabbed = await page
    .waitForFunction(() => !document.querySelector('#command-bar') && document.activeElement?.matches('body > textarea'), null, { timeout: 3000 })
    .then(() => true, () => false);
  const on = await page.evaluate(() => `${document.querySelector('#command-bar') ? 'the bar open' : 'the bar closed'}, focus on ${document.activeElement?.tagName}`);
  check('Tab from the bar to the table closes the bar and gives the table the keys', tabbed, on);
}

async function phone(page: Page, _browser: string, check: Check): Promise<void> {
  await openSample(page);
  await page.click('[data-phone-views]');
  await page.waitForSelector('#views-dropdown', { timeout: STEP });
  const foot = await text(page, '#views-dropdown [data-views-foot]');
  check('at a phone the list has the same foot', /New view/.test(foot) && /\d of 2,918 MiB/.test(foot), `"${foot}"`);
  await page.click('#views-dropdown [data-memory]');
  await page.waitForSelector('#log-sheet #engine', { state: 'visible', timeout: STEP });
  const tabs = (await page.locator('#log-sheet [role=tab]').allTextContents()).join(', ');
  const memory = await text(page, '#log-sheet [data-engine-memory]');
  check("the panels' sheet has the Engine tab, opened from the foot's memory", tabs === 'Columns, Row, Log, Engine' && /of 2,918 MiB$/.test(memory), `${tabs}; ${memory}`);
}

/** `--only firefox,webkit` or `--only=firefox,webkit`: those browsers alone.
 *  Any other flag is refused, so a misspelled one never runs all three. */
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

/** A page with its errors collected, run through `drive`. */
async function runIn(context: BrowserContext, name: string, drive: (page: Page, browser: string, check: Check) => Promise<void>, at: string): Promise<Outcome[]> {
  const errors: string[] = [];
  const outcomes: Outcome[] = [];
  try {
    const page = await context.newPage();
    page.on('pageerror', (error) => errors.push(error.message));
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(message.text());
    });
    await page.goto(url.href);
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
    const touch = await browser.newContext({ viewport: { width: 390, height: 760 }, hasTouch: true });
    outcomes.push(...(await runIn(touch, name, phone, '390')));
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
