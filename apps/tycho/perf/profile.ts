// The column profile, the catalog's questions, and the filter editor's
// preview in Chromium, Firefox, and WebKit, driven as a visitor drives them
// (presses on the column list, keys, the bar, a paste, the editor's
// controls), each step read back from the profile's probe
// (`globalThis.__tychoProfile`, `?bench`), the view (`__tychoView`), the
// panel's DOM (`[data-profile]`'s `data-stage`, its bars, line, and
// figures), the log's entries, and the editor's preview.
//
// At 1440×900, in the sample (GCAT, 71,431 rows: small enough to be read
// whole, so its stages are the empty profile, the footer, every row's
// figures, and their shape):
// 1. A press on `inclination_deg`'s row opens its profile under it, every
//    stage the panel drew recorded as it changed (a MutationObserver on the
//    list, so a stage drawn for one frame counts): never back a stage, it
//    ends exact (its bars and figures), the probe agreeing, and the live
//    region says the line once per stage.
// 2. `orbit`, a text column: its six most common values and their line;
//    `apogee_km`: its 51 infinities counted.
// 3. `filter object_type = Payload` typed with `inclination_deg` open: its
//    profile read again (a stage short of exact drawn first), then exact
//    over the 29,118 rows, Panel 3's figures.
// 4. The keyboard: Escape closes the profile, focus on its row; Enter
//    opens it; Tab reaches Filter, Sort, Hide, and More (Option+Tab in
//    WebKit, where Tab skips buttons); Enter on More opens the column's
//    menu, Escape gives focus back to More, a second Escape closes the
//    profile; and an Escape sent as More's, Sort's, or Filter's menu is
//    drawn, before it takes focus, closes that menu alone.
// 5. `nulls apogee_km`, `distinct owner`, and `top orbit 3` typed, `top`
//    and `distinct` pasted as JSON: each answered in the log (top's values
//    a table under it), the view unchanged; then `undo` passes over them to
//    the last step that changed the view (the filter's `clear all`).
// 6. The filter editor: `inclination_deg >= 90`'s bars, those it keeps
//    marked (bins 11 to 19 that hold rows), the line "from the profile of the 71,431 rows
//    in view"; `orbit`'s `is any of` Filter 2's checklist (6 of 9 values),
//    two checked writing `in`'s list, Apply filtering the view by it.
// 7. "Show all rows" of `duplicates end_date` (NULL's rows among them):
//    `inclination_deg`'s profile, `distinct owner`, and find's count, each
//    native DuckDB's, and every query of theirs read by the view's index,
//    its condition in none; but a pasted `clear` and `distinct` under a filter,
//    asked before the rows it asks of have an index, by their condition.
// At 390×760 with touch: the panels' sheet's Columns tab opens
// `launch_date`'s profile, read to exact, its range and median; the early
// Escape again, over More's, Sort's, and Filter's sheets.
// In Chromium, if `data/drop/asteroids-x3.parquet` is built (`just tycho
// drop-files x3.parquet`; 4.7 M rows, sampled): `H`'s profile through the
// footer, a sample (muted bars, "from a …% sample"), and every row; then
// `filter class = MCA` taking it back to a sample and on to exact. Skipped,
// and said, without the file.
// No console errors, in each browser.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/profile.ts [url] [--only chromium,firefox,webkit]

import { existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit, type BrowserContext, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { panel } from './panels.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const TIMEOUT = 60_000;
const STEP = 10_000;
const MOD = 'ControlOrMeta';
const ALL = '71,431';
const LARGE = fileURLToPath(new URL('../data/drop/asteroids-x3.parquet', import.meta.url));

interface Filter {
  column: string;
  op: string;
  value?: unknown;
}

interface View {
  source: { kind: string; name: string; rows: number };
  filters?: Filter[];
}

type Stage = 'footer' | 'exact' | { sample: number };

interface ProbeProfile {
  column: string;
  profile: { stage: Stage; rows: number; nonfinite: number; shapeStage?: Stage | null } | null;
  reading: boolean;
  failed: boolean;
}

type CheckGlobal = {
  __tychoView?: View | null;
  __tychoProfile?: { profiles: ProbeProfile[] } | null;
  __stages?: string[];
  __said?: string[];
  __early?: string | null;
  __reads?: string[];
};

/** What the panel drew of the open profile: its stage, bars, line, and
 *  figures. */
interface Drawn {
  stage: string;
  bars: string;
  line: string;
  figures: Record<string, string>;
  range: string[];
  top: string[];
  topLine: string;
}

interface Entry {
  command: string | null;
  reply: string;
  replyKind: string;
  origin: string;
  values: string[];
}

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

type Check = (what: string, ok: boolean, detail: string) => void;

/** What the app sends DuckDB from now on that builds nothing, into
 *  `__reads` (an init script, in place before the app). */
function logReads(): void {
  type Bridge = { query(sql: string, id: number, options?: unknown): Promise<Uint8Array> };
  const g = globalThis as unknown as CheckGlobal;
  g.__reads = [];
  let bridge: Bridge | undefined;
  Object.defineProperty(globalThis, '__tychoBridge', {
    configurable: true,
    get: () => bridge,
    set(given: Bridge) {
      const { query } = given;
      given.query = (...args) => {
        if (!/^\s*CREATE/i.test(args[0])) g.__reads!.push(args[0]);
        return query.apply(given, args);
      };
      bridge = given;
    },
  });
}

const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
const filters = (v: View | null) => v?.filters ?? [];

/** `get(page)` once `test` holds of it, or as it is after the timeout. */
async function until<T>(page: Page, get: (page: Page) => Promise<T>, test: (value: T) => boolean, timeout = STEP): Promise<T> {
  const end = Date.now() + timeout;
  let value = await get(page);
  while (!test(value) && Date.now() < end) {
    // wait: poll
    await page.waitForTimeout(50);
    value = await get(page);
  }
  return value;
}

/** The profile `column`'s probe entry. */
const probe = (page: Page, column: string) =>
  page.evaluate((column) => (globalThis as CheckGlobal).__tychoProfile?.profiles.find((p) => p.column === column) ?? null, column);

/** The open profile as the panel draws it, in `scope` (`#columns` or
 *  `#log-sheet`), or null with none open. */
const drawn = (page: Page, scope = '#columns'): Promise<Drawn | null> =>
  page.evaluate((scope) => {
    const el = document.querySelector(`${scope} [data-profile]`);
    if (!el) return null;
    const figures: Record<string, string> = {};
    for (const row of el.querySelectorAll('dl > div')) figures[row.querySelector('dt')?.textContent ?? ''] = row.querySelector('dd')?.textContent ?? '';
    const bars = el.querySelector('[data-bars]');
    const range = el.querySelector('[data-range]');
    const values = [...el.querySelectorAll('[data-top]')].map((span) => span.textContent ?? '');
    return {
      stage: el.getAttribute('data-stage') ?? '',
      bars: bars?.getAttribute('data-bars') ?? '',
      line: el.querySelector('[data-line]')?.textContent ?? '',
      figures,
      range: range ? [...range.children].map((c) => c.textContent ?? '') : [],
      top: values,
      topLine: el.querySelector('[data-top-line]')?.textContent ?? '',
    };
  }, scope);
const showDrawn = (d: Drawn | null) => (d ? `${d.stage}/${d.bars} ${JSON.stringify(d.line)} ${JSON.stringify(d.figures)}` : 'none open');

/** Records each stage the panel draws from now on (`data-stage` with its
 *  bars' state, as `stage/bars`), and what the live region says, from a
 *  MutationObserver, so a stage drawn for a single frame is seen. */
const record = (page: Page) =>
  page.evaluate(() => {
    const g = globalThis as CheckGlobal & { __observer?: MutationObserver };
    g.__stages = [];
    g.__said = [];
    g.__observer?.disconnect();
    const note = () => {
      const el = document.querySelector('[data-profile]:not([hidden])');
      if (el) {
        const now = `${el.getAttribute('data-stage')}/${el.querySelector('[data-bars]')?.getAttribute('data-bars') ?? '-'}`;
        if (g.__stages!.at(-1) !== now) g.__stages!.push(now);
      }
      const said = document.querySelector('#columns [data-profile-said], #log-sheet [data-profile-said]')?.textContent ?? '';
      if (said && g.__said!.at(-1) !== said) g.__said!.push(said);
    };
    g.__observer = new MutationObserver(note);
    g.__observer.observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true, attributeFilter: ['data-stage', 'data-bars'] });
    note();
  });
const recorded = (page: Page) => page.evaluate(() => ({ stages: (globalThis as CheckGlobal).__stages ?? [], said: (globalThis as CheckGlobal).__said ?? [] }));

/** The stages' order: a stage drawn is never followed by an earlier one. */
const ORDER = ['none', 'footer', 'sample', 'exact'];
const inOrder = (stages: string[]) => stages.every((s, i) => i === 0 || ORDER.indexOf(s.split('/')[0]!) >= ORDER.indexOf(stages[i - 1]!.split('/')[0]!));

/** A row of the column list by its column's name. */
const row = (name: string, scope = '#columns') => `${scope} button[data-column]:is([aria-label="${name}"], [aria-label^="${name}, "])`;
/** Opens `name`'s profile by a press on its row, the observer recording. */
async function openProfile(page: Page, name: string, scope = '#columns'): Promise<void> {
  await record(page);
  await page.click(row(name, scope));
  await page.waitForSelector(`${scope} [data-profile="${name}"]`, { timeout: STEP });
}
/** The open profile once its figures and shape are every row's. */
const exact = (page: Page, scope = '#columns', test: (d: Drawn) => boolean = () => true, timeout = TIMEOUT) =>
  until(page, (p) => drawn(p, scope), (d) => d?.stage === 'exact' && d.bars !== 'waiting' && d.bars !== 'sampled' && !/reading/.test(d.line) && test(d), timeout);

/** What has focus, named for the checks: a row or a button of the profile,
 *  the table, or another element. */
const focus = (page: Page) =>
  page.evaluate(() => {
    const active = document.activeElement as HTMLElement | null;
    if (!active || active === document.body) return 'nothing';
    if (active.matches('body > textarea')) return 'table';
    if (active.matches('button[data-column]')) return `row ${active.getAttribute('aria-label')?.split(',')[0]}`;
    if (active.closest('[data-profile]')) return `foot ${active.getAttribute('aria-label') ?? active.textContent?.trim()}`;
    if (active.closest('[data-menu]')) return 'menu';
    return active.outerHTML.slice(0, 80);
  });
const focusIs = (page: Page, want: string) => until(page, focus, (now) => now === want);

/** The menu open now closed, or the step fails here, in its own words. */
const menuGone = (page: Page, what: string) =>
  page.waitForSelector('[data-menu]', { state: 'detached', timeout: STEP }).catch(() => {
    throw new Error(`${what} still open after Escape`);
  });

/** A paste as the browser delivers one: the event, then the text as one
 *  input (not `keyboard.insertText`, which Firefox's Playwright composes). */
const paste = (page: Page, text: string) =>
  page.evaluate((text) => {
    const input = document.activeElement as HTMLInputElement;
    input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.setSelectionRange(text.length, text.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste', data: text }));
  }, text);

/** Opens the bar (Cmd/Ctrl+K) and runs `text`, typed or pasted; then waits
 *  for the bar to close (a step closes it; a question's answer leaves it
 *  open on its words, so Escape closes it once the answer is in). */
async function command(page: Page, text: string, how: 'typed' | 'pasted' = 'typed'): Promise<void> {
  await page.keyboard.press(`${MOD}+K`);
  await page.waitForFunction(() => document.activeElement?.closest('#command-bar') && document.activeElement.getAttribute('role') === 'combobox', undefined, { timeout: STEP });
  if (how === 'typed') await page.keyboard.type(text);
  else await paste(page, text);
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => !document.activeElement?.closest('#command-bar'), undefined, { timeout: STEP }).catch(() => {});
}

/** Asks a catalog question; once its entry has its answer, closes the bar
 *  if it's still open on it. */
async function ask(page: Page, text: string, how: 'typed' | 'pasted', test: (entry: Entry | undefined) => boolean): Promise<Entry | undefined> {
  await page.keyboard.press(`${MOD}+K`);
  await page.waitForFunction(() => document.activeElement?.closest('#command-bar') && document.activeElement.getAttribute('role') === 'combobox', undefined, { timeout: STEP });
  if (how === 'typed') await page.keyboard.type(text);
  else await paste(page, text);
  await page.keyboard.press('Enter');
  const entry = await newest(page, (e) => !!e && !/^Reading|^Counting/.test(e.reply) && test(e), TIMEOUT);
  if (await page.evaluate(() => !!document.activeElement?.closest('#command-bar'))) await page.keyboard.press('Escape');
  await page.waitForFunction(() => !document.activeElement?.closest('#command-bar'), undefined, { timeout: STEP }).catch(() => {});
  return entry;
}

/** The log as drawn, oldest first. */
const log = (page: Page): Promise<Entry[]> =>
  page.$$eval('#log li[data-entry]', (items) =>
    items.map((item) => {
      const el = item as HTMLElement;
      return {
        command: el.querySelector('[data-command]')?.textContent ?? el.querySelector('[data-words]')?.textContent ?? null,
        reply: el.children[1]?.textContent ?? '',
        replyKind: el.dataset.reply ?? '',
        origin: el.dataset.origin ?? '',
        values: [...el.querySelectorAll('[data-values] tr td:first-child')].map((td) => td.textContent ?? ''),
      };
    }),
  );
const newest = (page: Page, test: (entry: Entry | undefined) => boolean, timeout = STEP) => until(page, async (p) => (await log(p)).at(-1), test, timeout);
const showEntry = (entry: Entry | undefined) => (entry ? `${JSON.stringify(entry.command)} → ${JSON.stringify(entry.reply.slice(0, 120))} (${entry.replyKind}, ${entry.origin}${entry.values.length ? `, values ${entry.values.join(' | ')}` : ''})` : 'none');

/** Picks `option` in the editor's select named `label` (Base UI's Select). */
async function choose(page: Page, label: string, option: string | RegExp): Promise<void> {
  await page.locator(`[data-menu] [aria-label="${label}"]`).click();
  await page.getByRole('option', { name: option }).click();
  await page.waitForSelector('[role=listbox]', { state: 'detached', timeout: STEP }).catch(() => {});
}

/** The editor's preview: its bars' state, which are kept, and its line; or
 *  its checklist's values and line. */
const preview = (page: Page) =>
  page.evaluate(() => {
    const menu = [...document.querySelectorAll('[data-menu]')].at(-1);
    const bars = menu?.querySelector('[data-preview=bars] [data-bars]');
    const list = menu?.querySelector('[data-preview=values]');
    return {
      bars: bars?.getAttribute('data-bars') ?? null,
      kept: bars ? [...bars.children].flatMap((bar, i) => (bar.getAttribute('data-kept') === 'true' ? [i] : [])) : [],
      line: menu?.querySelector('[data-preview-line]')?.textContent ?? '',
      values: list ? [...list.querySelectorAll('label span[title]')].map((s) => s.textContent ?? '') : [],
      foot: menu?.querySelector('[data-line]')?.textContent ?? '',
    };
  });

/** An Escape in the moment between a menu drawn and its taking focus, sent
 *  as it is drawn: the menu's own, `column`'s profile left open in `scope`
 *  and focus on the button that opened it (or `back`). */
async function earlyEscape(page: Page, check: Check, column: string, buttons: [button: string, back: string][], scope = '#columns'): Promise<void> {
  const profile = `${scope} [data-profile="${column}"]`;
  for (const [button, back] of buttons) {
    if (!(await page.$(profile))) {
      await page.focus(row(column, scope));
      await page.keyboard.press('Enter');
      await page.waitForSelector(profile, { timeout: STEP });
    }
    await page.locator(profile).getByRole('button', { name: button, exact: true }).focus();
    await page.evaluate(() => {
      const g = globalThis as CheckGlobal;
      g.__early = null;
      const drawn = new MutationObserver(() => {
        if (!document.querySelector('[data-menu]')) return;
        drawn.disconnect();
        const at = document.activeElement!;
        g.__early = at.closest('[data-menu]') ? 'in the menu' : 'before its focus';
        at.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true }));
      });
      drawn.observe(document.body, { subtree: true, childList: true });
    });
    await page.keyboard.press('Enter');
    const early = await until(page, (p) => p.evaluate(() => (globalThis as CheckGlobal).__early ?? null), (sent) => sent !== null);
    await menuGone(page, `${button}'s menu`);
    const at = await until(page, focus, (now) => now === back || now === `foot ${button}`);
    const still = (await page.$(profile)) !== null;
    check(`Escape as ${button}'s menu is drawn closes the menu alone`, early === 'before its focus' && still && (at === back || at === `foot ${button}`), `sent ${early}; profile open ${still}; focus on ${at}`);
  }
}

async function wide(page: Page, browser: string, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await page.click('#first [data-action=sample]');
  const opened = await until(page, view, (v) => v?.source.kind === 'sample', TIMEOUT);
  if (opened?.source.kind !== 'sample') return check('the sample opens', false, 'no view published');
  await panel(page, 'log', true);
  await page.waitForSelector('#log li[data-entry]', { timeout: STEP });
  await panel(page, 'columns', true);
  await page.waitForSelector('#columns button[data-column]', { timeout: STEP });

  // 1. A row's press, through the stages.
  await openProfile(page, 'inclination_deg');
  const incl = await exact(page);
  const inclProbe = await probe(page, 'inclination_deg');
  // The live region is set in an effect a render after the line: wait for
  // its last word before reading what it said.
  const finalSaid = `inclination_deg's profile: of the ${ALL} rows in view`;
  const inclSeen = await until(page, recorded, (r) => r.said.at(-1) === finalSaid);
  const expanded = await page.getAttribute(row('inclination_deg'), 'aria-expanded');
  check(
    "a row's press opens its profile, its stages in order, to exact",
    expanded === 'true' &&
      inclSeen.stages[0] === 'none/waiting' &&
      inOrder(inclSeen.stages) &&
      incl?.line === `of the ${ALL} rows in view` &&
      incl.figures.Distinct === '6,382' &&
      incl.figures.Median === '70' &&
      incl.figures.Mean === '68.59' &&
      inclProbe?.profile?.stage === 'exact' &&
      inclProbe.profile.shapeStage === 'exact' &&
      inclProbe.profile.rows === 71_431,
    `stages ${inclSeen.stages.join(' → ')}; ${showDrawn(incl)}; probe ${JSON.stringify(inclProbe?.profile ?? null)}`,
  );
  check(
    'the live region says each stage once',
    inclSeen.said.length >= 1 && new Set(inclSeen.said).size === inclSeen.said.length && inclSeen.said.at(-1) === finalSaid,
    JSON.stringify(inclSeen.said),
  );

  // 2. A text column's values; the infinities counted.
  await openProfile(page, 'orbit');
  const orbit = await exact(page, '#columns', (d) => d.top.length > 0);
  const oneOpen = await page.$$eval('#columns [data-profile]', (els) => els.length);
  check(
    "a text column's most common values, one profile open",
    oneOpen === 1 && orbit?.top.length === 6 && orbit.top[0] === 'Low Earth' && orbit.topLine === 'the 6 most common of 9 values' && orbit.figures.Nulls === '86',
    `${oneOpen} open; values ${JSON.stringify(orbit?.top)}; ${JSON.stringify(orbit?.topLine)}; ${showDrawn(orbit)}`,
  );
  await openProfile(page, 'apogee_km');
  const apogee = await exact(page);
  const apogeeProbe = await probe(page, 'apogee_km');
  check(
    "apogee_km's infinities counted",
    apogee?.figures['Infinite or NaN'] === '51' && apogeeProbe?.profile?.nonfinite === 51,
    `${showDrawn(apogee)}; probe nonfinite ${apogeeProbe?.profile?.nonfinite}`,
  );

  // 3. A filter reads it again.
  await openProfile(page, 'inclination_deg');
  await exact(page);
  await record(page);
  await command(page, 'filter object_type = Payload');
  const payload = await exact(page, '#columns', (d) => d.line === 'of the 29,118 rows in view');
  const again = await recorded(page);
  check(
    'a filter reads it again, a stage short of exact first, then exact over its rows',
    again.stages.some((s) => s !== 'exact/exact') &&
      payload?.figures.Distinct === '2,369' &&
      payload.figures.Median === '53.22' &&
      payload.figures.Mean === '62.87',
    `stages ${again.stages.join(' → ')}; ${showDrawn(payload)}`,
  );
  await command(page, 'clear all');
  await exact(page, '#columns', (d) => d.line === `of the ${ALL} rows in view`);

  // 4. The keyboard.
  await page.focus(row('inclination_deg'));
  await page.keyboard.press('Escape');
  const closed = await until(page, (p) => p.$('#columns [data-profile]').then((el) => el === null), (gone) => gone);
  const onRow = await focusIs(page, 'row inclination_deg');
  // Escape on the row with its profile closed is the panel's: back on the
  // row for Enter.
  check('Escape closes the profile, focus on its row', closed && onRow === 'row inclination_deg', `closed ${closed}; focus on ${onRow}`);
  await page.focus(row('inclination_deg'));
  await page.keyboard.press('Enter');
  const reopened = await page.waitForSelector('#columns [data-profile="inclination_deg"]', { timeout: STEP }).then(() => true, () => false);
  const tab = browser === 'webkit' ? 'Alt+Tab' : 'Tab';
  const stops: string[] = [];
  for (let i = 0; i < 4; i++) {
    await page.keyboard.press(tab);
    stops.push(await focus(page));
  }
  check(
    'Enter opens it; Tab reaches Filter, Sort, Hide, More',
    reopened && stops.join(',') === 'foot Filter,foot Sort,foot Hide,foot More',
    `opened ${reopened}; stops ${stops.join(', ')}`,
  );
  await page.keyboard.press('Enter');
  const menu = await page.waitForSelector('[data-menu]', { timeout: STEP }).then((el) => el.textContent(), () => null);
  await page.keyboard.press('Escape');
  await menuGone(page, "More's menu");
  const backOnMore = await focusIs(page, 'foot More');
  await page.keyboard.press('Escape');
  const closedAgain = await until(page, (p) => p.$('#columns [data-profile]').then((el) => el === null), (gone) => gone);
  const onRowAgain = await focusIs(page, 'row inclination_deg');
  check(
    "More's menu by Enter, Escape back on More, a second Escape closing the profile",
    !!menu && menu.includes('Hide') && menu.includes('Pin') && backOnMore === 'foot More' && closedAgain && onRowAgain === 'row inclination_deg',
    `menu ${JSON.stringify(menu?.slice(0, 60))}; focus ${backOnMore}, then ${onRowAgain}; closed ${closedAgain}`,
  );
  await earlyEscape(page, check, 'inclination_deg', [['More', 'foot More'], ['Sort', 'foot Sort'], ['Filter', 'row inclination_deg']]);
  await page.focus(row('inclination_deg'));
  await page.keyboard.press('Escape');
  await until(page, (p) => p.$('#columns [data-profile]').then((el) => el === null), (gone) => gone);

  // 5. The catalog's questions, typed and as JSON, and `undo` over them.
  await page.click('#table-slot canvas', { position: { x: 200, y: 200 } });
  await command(page, 'filter object_type = Payload');
  await until(page, view, (v) => filters(v).length === 1, TIMEOUT);
  await command(page, 'clear all');
  await until(page, view, (v) => filters(v).length === 0, TIMEOUT);
  const nulls = await ask(page, 'nulls apogee_km', 'typed', (e) => e?.command === 'nulls apogee_km');
  check(
    '`nulls apogee_km` typed, answered in the log',
    nulls?.reply.includes('1 null · <0.1% of the rows in view · 51 infinite or NaN') === true && nulls.origin === 'typed' && nulls.replyKind !== 'error',
    showEntry(nulls),
  );
  const distinct = await ask(page, 'distinct owner', 'typed', (e) => e?.command === 'distinct owner');
  check('`distinct owner` typed', distinct?.reply.includes('1,985 distinct values') === true, showEntry(distinct));
  const top = await ask(page, 'top orbit 3', 'typed', (e) => e?.command === 'top orbit 3');
  check(
    '`top orbit 3` typed, its values a table',
    top?.reply.includes(`The 3 most common of 9 values and 86 nulls · ${ALL} rows in view`) === true && top.values.join('|') === 'Low Earth|Highly elliptical|Medium Earth',
    showEntry(top),
  );
  const topJson = await ask(page, JSON.stringify({ top: { column: 'orbit' } }), 'pasted', (e) => e?.origin === 'pasted');
  check('`top` pasted as JSON, its five', topJson?.values.length === 5 && topJson.replyKind !== 'error', showEntry(topJson));
  const distinctJson = await ask(page, JSON.stringify({ distinct: { column: 'owner' } }), 'pasted', (e) => e?.origin === 'pasted' && e.reply.includes('distinct'));
  check('`distinct` pasted as JSON', distinctJson?.reply.includes('1,985 distinct values') === true, showEntry(distinctJson));
  const unchanged = await view(page);
  await command(page, 'undo');
  const undone = await until(page, view, (v) => filters(v).length === 1, TIMEOUT);
  check(
    "the answers change no view, and `undo` passes over them (the filter's `clear all` undone)",
    filters(unchanged).length === 0 && filters(undone)[0]?.column === 'object_type',
    `filters before ${JSON.stringify(filters(unchanged))}, after undo ${JSON.stringify(filters(undone))}`,
  );
  await command(page, 'clear all');
  await until(page, view, (v) => filters(v).length === 0, TIMEOUT);

  // 6. The filter editor's preview.
  await page.click('#toolbar [data-tool=filter]');
  await page.waitForSelector('[data-menu] [role=group][aria-label=Filter]', { timeout: STEP });
  await choose(page, 'Column', /^inclination_deg$/);
  await choose(page, 'Operator', 'is at least');
  await page.fill('[data-menu] [aria-label="The value"]', '90');
  const bars = await until(page, preview, (p) => p.bars === 'marked' && p.line === `from the profile of the ${ALL} rows in view`, TIMEOUT);
  // Bins 11 to 19, but 17, which holds no row and is drawn as a hairline.
  check(
    "the editor's bars, those `>= 90` keeps marked",
    bars.bars === 'marked' && bars.kept.join(',') === '11,12,13,14,15,16,18,19' && bars.line === `from the profile of the ${ALL} rows in view`,
    JSON.stringify(bars),
  );
  await choose(page, 'Column', /^orbit$/);
  await choose(page, 'Operator', 'is any of');
  const list = await until(page, preview, (p) => p.values.length === 6, TIMEOUT);
  check(
    "Filter 2's checklist, 6 of 9 values",
    list.values.length === 6 && list.values[0] === 'Low Earth' && list.line === '6 of 9 values shown · counts from the profile of the rows in view',
    JSON.stringify(list),
  );
  const menuEl = page.locator('[data-menu]').last();
  await menuEl.locator('label', { hasText: 'Medium Earth' }).locator('input[type=checkbox]').check();
  await menuEl.locator('label', { hasText: 'Geosynchronous' }).locator('input[type=checkbox]').check();
  const foot = await until(page, preview, (p) => p.foot === 'filter orbit in "Medium Earth", Geosynchronous');
  await menuEl.getByRole('button', { name: 'Apply' }).click();
  const applied = await until(page, view, (v) => filters(v).length === 1, TIMEOUT);
  const kept = filters(applied)[0];
  check(
    'two checked write `in`, and Apply filters by it',
    foot.foot === 'filter orbit in "Medium Earth", Geosynchronous' && kept?.column === 'orbit' && kept.op === 'in' && JSON.stringify(kept.value) === '["Medium Earth","Geosynchronous"]',
    `foot ${JSON.stringify(foot.foot)}; filters ${JSON.stringify(filters(applied))}`,
  );
  await command(page, 'clear all');
  await until(page, view, (v) => filters(v).length === 0, TIMEOUT);

  // 7. Every group's rows, by the view's index.
  const count = (p: Page) => p.evaluate(() => document.querySelector('[data-count]')?.textContent ?? '');
  await command(page, 'duplicates end_date');
  await until(page, count, (text) => /^[\d,]+ groups/.test(text), TIMEOUT);
  await command(page, 'rows all');
  const all = await until(page, count, (text) => text.startsWith('64,517 '), TIMEOUT);
  await page.evaluate(() => void ((globalThis as CheckGlobal).__reads = []));
  const line = 'of the 64,517 rows in view';
  if (!(await page.$('#columns [data-profile="inclination_deg"]'))) await openProfile(page, 'inclination_deg');
  const every = await exact(page, '#columns', (d) => d.line === line);
  check(
    '"Show all rows": a profile over its rows',
    every?.line === line && every.figures.Distinct === '6,061' && every.figures.Median === '70' && every.figures.Mean === '68.73',
    `${all}; ${showDrawn(every)}`,
  );
  const owners = await ask(page, 'distinct owner', 'typed', (e) => e?.command === 'distinct owner' && e.reply.includes('distinct'));
  check('"Show all rows": `distinct owner`', owners?.reply.includes('1,914 distinct values') === true, showEntry(owners));
  await command(page, 'find kosmos-25');
  const found = await until(page, (p) => p.evaluate(() => document.querySelector('#find [role=status]')?.textContent ?? ''), (text) => /249/.test(text), TIMEOUT);
  check('"Show all rows": find\'s count', /^(\d+ of )?249( matches)?$/.test(found), found);
  // The profile's stages and bins, the question, and find's count (its page
  // reads and steps name no condition).
  const reads = await page.evaluate(() => (globalThis as CheckGlobal).__reads ?? []);
  const byIndex = reads.filter((sql) => /(file_row_number|__seiza_row) IN \(SELECT __seiza_row FROM tycho_view\./.test(sql)).length;
  const byCondition = reads.filter((sql) => /\bEXISTS\b/.test(sql));
  check('"Show all rows": read by its index, never its condition', byIndex >= 4 && byCondition.length === 0, `${byIndex} of ${reads.length} reads by the index${byCondition.length ? `; by the condition: ${byCondition[0]!.slice(0, 300)}` : ''}`);
  // Asked in the same line as a change of the filters: of the rows to come,
  // whose index isn't built yet, never by the one still held.
  await command(page, 'filter object_type = Payload');
  await until(page, count, (text) => /^[\d,]+ of/.test(text) && !text.startsWith('64,517 '), TIMEOUT);
  const chained = await ask(page, JSON.stringify({ actions: [{ clear: 'all' }, { distinct: { column: 'owner' } }] }), 'pasted', (e) => /distinct values/.test(e?.reply ?? '') || e?.replyKind === 'error');
  check('"Show all rows": a question asked with a change of the filters, over the rows it makes', chained?.reply.includes('1,914 distinct values') === true, showEntry(chained));
  await until(page, count, (text) => text.startsWith('64,517 '), TIMEOUT);
}

async function phone(page: Page, browser: string, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  // WebKit sends no click after a scripted tap: DOM controls are clicked.
  await page.click('#first [data-action=sample]');
  await until(page, view, (v) => v?.source.kind === 'sample', TIMEOUT);
  await panel(page, 'log', true);
  await page.waitForSelector('#log-sheet', { timeout: STEP });
  await page.click('#log-sheet [role=tab]:has-text("Columns")');
  await page.waitForSelector(row('launch_date', '#log-sheet'), { timeout: STEP });
  await openProfile(page, 'launch_date', '#log-sheet');
  const launch = await exact(page, '#log-sheet');
  check(
    "the sheet's Columns tab opens launch_date's profile, read to exact",
    launch?.range.join(' … ') === '1957-10-04 … 2026-11-22' && launch.figures.Median === '1999-05-10',
    `range ${JSON.stringify(launch?.range)}; ${showDrawn(launch)}`,
  );
  // The menus are sheets here, deaf to a key until they take focus.
  await earlyEscape(page, check, 'launch_date', [['More', 'foot More'], ['Sort', 'foot Sort'], ['Filter', 'row launch_date']], '#log-sheet');
  void browser;
}

/** A large file's stages (Chromium): the footer, a sample, every row; and a
 *  filter back to a sample and on to exact. */
async function large(page: Page, browser: string, check: Check): Promise<void> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await page.click('#first [data-action=sample]');
  await until(page, view, (v) => v?.source.kind === 'sample', TIMEOUT);
  await page.keyboard.press(`${MOD}+K`);
  await page.waitForSelector('#command-bar [data-action=pick]', { timeout: STEP });
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: STEP }), page.click('#command-bar [data-action=pick]')]);
  await chooser.setFiles(LARGE);
  const opened = await until(page, view, (v) => v?.source.name === 'asteroids-x3.parquet', TIMEOUT);
  if (opened?.source.name !== 'asteroids-x3.parquet') return check('the large file opens', false, `the view is ${JSON.stringify(opened?.source.name ?? null)}`);
  await panel(page, 'columns', true);
  await page.waitForSelector(row('H'), { timeout: STEP });
  await openProfile(page, 'H');
  const h = await exact(page, '#columns', () => true, 2 * TIMEOUT);
  const seen = await recorded(page);
  const stages = seen.stages.map((s) => s.split('/')[0]);
  check(
    "a large file's profile: the footer, a sample, every row",
    stages.includes('footer') && seen.stages.includes('sample/sampled') && inOrder(seen.stages) && h?.stage === 'exact' && /^of the [\d,]+ rows in view$/.test(h.line),
    `stages ${seen.stages.join(' → ')}; ${showDrawn(h)}`,
  );
  await record(page);
  await command(page, 'filter class = MCA');
  const mca = await exact(page, '#columns', (d) => d.line !== h?.line, 2 * TIMEOUT);
  const back = await recorded(page);
  check(
    'a filter takes it back to a sample, then on to exact',
    back.stages.includes('sample/sampled') && mca?.stage === 'exact' && inOrder(back.stages.slice(back.stages.findIndex((s) => s.startsWith('sample')))),
    `stages ${back.stages.join(' → ')}; ${showDrawn(mca)}`,
  );
  void browser;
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
    outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n')[0]! : String(error) });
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
    await desk.addInitScript(logReads);
    outcomes = await runIn(desk, name, wide, '1440');
    await desk.close();
    const touch = await browser.newContext({ viewport: { width: 390, height: 760 }, hasTouch: true });
    outcomes.push(...(await runIn(touch, name, phone, '390')));
    await touch.close();
    if (name === 'chromium') {
      if (existsSync(LARGE)) {
        const big = await browser.newContext({ viewport: { width: 1440, height: 900 } });
        outcomes.push(...(await runIn(big, name, large, 'x3')));
        await big.close();
      } else {
        console.log(`${name.padEnd(9)}skip  x3: the large file's stages: no data/drop/asteroids-x3.parquet (just tycho drop-files x3.parquet)`);
      }
    }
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
