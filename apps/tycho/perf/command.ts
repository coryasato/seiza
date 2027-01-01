// The command bar and the log in Chromium, Firefox, and WebKit, driven as a
// visitor drives them (keys, a paste, a drag, the log's buttons), each step
// read back from the view (`globalThis.__tychoView`, `?bench`), the table
// (`__tychoTable`), the bar's DOM, and the log's (`#log li[data-entry]`).
//
// 1. Cmd/Ctrl+K from the first screen (focus first given to the canvas's
//    input) puts focus in its box; the sample opens; the top bar's log
//    button opens the panel, its one entry the opening, current.
// 2. Cmd/Ctrl+K from the table opens the bar; `pin <column>` typed runs: the
//    view pins it first, the log's newest entry is the command, typed,
//    current, and focus is the table's.
// 3. A pasted JSON action of two steps, the second naming a column the file
//    doesn't have: neither runs, the bar names step 2 and the name in
//    double quotes, the log's entry is an error, pasted.
// 4. A sentence is answered "Tycho reads commands, not sentences"; the
//    answer is waited for, so it can't arrive in the next bar.
// 5. `jump 1204` marks row 1,204 (0-based 1203) and brings it into view.
// 6. A header dragged: the log's newest entry is the drag in words, from a
//    click, with no command.
// 7. `undo` gives back the state before the drag (the pin's), "current" on
//    the pin's entry; the way back on the opening gives back the file's
//    own view.
// 8. Escape in the log puts focus on the table and leaves it open; select-all
//    there takes its entries and none of its chrome.
// 8b. A pasted line past the bar's cap (20,000 characters) is refused at
//    once as too long, its log entry cut and the view unchanged; one under
//    the cap naming a 9,000-character column is refused with the name cut.
// 8c. A pasted action opening with `clear all` on a view with nothing to
//    clear runs its other step, its words saying "Nothing to clear"; a
//    column written as its number is refused while no context was copied.
// 8d. `group orbit`, then an action on the file's columns, typed and
//    pasted: the preview says it runs in All rows before Enter, its foot
//    names the view; Enter brings All rows to the front with the filtered
//    rows, the entry pasted and current there; `undo` takes the filter
//    back and leaves All rows in front.
// 8e. Copy context (the clipboard's `writeText` stubbed by an init script,
//    kept or refused): a sentence's answer draws Copy context and its line
//    before Enter and after it; its press copies the plain context (its
//    first line naming the instructions at the page's origin, a column by
//    its number and name), the line giving way to the confirmation, said
//    once in the bar's own region; the clipboard refused, the line says so
//    and nothing is noted (a column's number still refused), and the
//    example below pasted at once into the bar still open is taken.
//    Share's "Copy context with sample rows" copies the first rows too, its
//    line saying cell text is in it, and the live region says the same.
//    An example copied from the context's own text (a column as its
//    number) pasted: shown as a pasted action, run on Enter, logged
//    `pasted`; the same in a code fence refused, nothing run.
// 8f. What an agent reads back (the agent trial's sequence, a value set by
//    script with its input event and Enter by keys): two filters leave 0
//    rows, the second sent again is refused, the bar left on it with its
//    text not selected; `top launch_date` over the 0 rows answers "No row
//    is in view." in the bar, never in the log alone, its text selected;
//    the kept last answer (`[data-last-answer]`) holds the command, the
//    reply, and the view's count, with the bar open and once it's closed;
//    the reply is in one live region alone; the next answer replaces it.
// 9. Another file, chosen from the bar's list, starts the log again: one
//    entry, its opening, from a pick; the kept answer is cleared. Read each
//    frame meanwhile: the first screen never drawn, the table's place kept;
//    at a phone too.
// No console errors, in each browser. Once the sample is open, the first
// screen's box isn't in the page.
//
// Against the dev server by default (`just tycho dev`); pass the preview's
// URL for the release build.
// Usage: node apps/tycho/perf/command.ts [url]

import { mkdtempSync, rmdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { chromium, firefox, webkit, type BrowserType, type Page } from '@playwright/test';
import { waitMark } from '../../../shared-web/perf/harness.ts';
import { panel } from './panels.ts';

const url = new URL(process.argv.find((arg) => /^https?:/.test(arg)) ?? 'http://localhost:5173/');
url.searchParams.set('bench', '');
const TIMEOUT = 60_000;
const STEP = 10_000;
/** Pointer moves a drag is made of: a drag needs more than one to start. */
const DRAG_MOVES = 8;
/** The row `jump` goes to, as the visitor counts it. */
const JUMP = 1204;
const MOD = 'ControlOrMeta';

interface View {
  source: { kind: string; name: string };
  columns: { name: string }[];
  pinned?: number;
  filters?: { column: string }[];
}

interface Layout {
  left: number;
  top: number;
  rowHeight: number;
  columns: { name: string; x: number; width: number; icon?: { x: number; width: number } | null }[];
}

interface Entry {
  id: number;
  command: string | null;
  words: string | null;
  reply: string;
  replyKind: string;
  origin: string;
  current: boolean;
  back: boolean;
}

type CheckGlobal = {
  __tychoView?: View | null;
  __tychoTable?: { marked?: number | null; first: number; end: number };
  __tychoTableLayout?: Layout;
  __tychoViews?: { views: { id: number; name: string; current: boolean }[] };
  /** What the stubbed clipboard took, and whether it refuses (8e). */
  __xClip?: string[];
  __xClipRefuse?: boolean;
};

interface Outcome {
  what: string;
  ok: boolean;
  detail: string;
}

const view = (page: Page) => page.evaluate(() => (globalThis as CheckGlobal).__tychoView ?? null);
const names = (v: View | null) => v?.columns.map((column) => column.name) ?? [];
const same = (a: string[], b: string[]) => a.length === b.length && a.every((name, index) => name === b[index]);

/** The view once it satisfies `test` (a predicate over `v`, as text), or
 *  the view as it is after the timeout. */
async function viewWhere(page: Page, test: string, timeout = STEP): Promise<View | null> {
  try {
    await page.waitForFunction(
      // A predicate over the probe, as text (Playwright can't pass a
      // closure), made a function here and sent as its source: the page's
      // policy refuses a string the page would evaluate itself.
      new Function(`const v = globalThis.__tychoView; return v ? (${test}) : false;`) as () => boolean,
      undefined,
      { timeout },
    );
  } catch {
    // Reported by the caller, from the view as it stands.
  }
  return view(page);
}

/** The log as drawn, oldest first. */
const log = (page: Page): Promise<Entry[]> =>
  page.$$eval('#log li[data-entry]', (items) =>
    items.map((item) => {
      const el = item as HTMLElement;
      return {
        id: Number(el.dataset.entry),
        command: el.querySelector('[data-command]')?.textContent ?? null,
        words: el.querySelector('[data-words]')?.textContent ?? null,
        reply: el.children[1]?.textContent ?? '',
        replyKind: el.dataset.reply ?? '',
        origin: el.dataset.origin ?? '',
        current: el.hasAttribute('data-current'),
        back: el.querySelector('[data-back]') !== null,
      };
    }),
  );

/** The log once `test` holds of it, or as it is after the timeout. */
async function logWhere(page: Page, test: (entries: Entry[]) => boolean): Promise<Entry[]> {
  const until = Date.now() + STEP;
  let entries = await log(page);
  while (!test(entries) && Date.now() < until) {
    // wait: poll
    await page.waitForTimeout(100);
    entries = await log(page);
  }
  return entries;
}

const showEntry = (entry: Entry | undefined) =>
  entry ? `${JSON.stringify(entry.command ?? entry.words)} → ${JSON.stringify(entry.reply)} (${entry.replyKind}, ${entry.origin}${entry.current ? ', current' : ''})` : 'none';

/** What has focus: the canvas's input, the first screen's box, the bar's,
 *  or another element. */
const focus = (page: Page) =>
  page.evaluate(() => {
    const active = document.activeElement;
    if (!active || active === document.body) return 'nothing';
    if (active.matches('body > textarea')) return 'table';
    if (active.closest('#first') && active.getAttribute('role') === 'combobox') return 'first';
    if (active.closest('#command-bar') && active.getAttribute('role') === 'combobox') return 'bar';
    return active.outerHTML.slice(0, 80);
  });

async function focusWhere(page: Page, want: string): Promise<string> {
  try {
    await page.waitForFunction((want) => {
      const active = document.activeElement;
      if (want === 'table') return active?.matches('body > textarea') ?? false;
      if (want === 'bar') return !!active?.closest('#command-bar') && active.getAttribute('role') === 'combobox';
      return !!active?.closest('#first') && active.getAttribute('role') === 'combobox';
    }, want, { timeout: STEP });
  } catch {
    // Reported by the caller.
  }
  return focus(page);
}

/** The bar's text once it matches `pattern`, or as it is after the timeout. */
async function barSays(page: Page, pattern: RegExp): Promise<string> {
  try {
    await page.waitForFunction((source) => new RegExp(source).test(document.querySelector('#command-bar')?.textContent ?? ''), pattern.source, { timeout: STEP });
  } catch {
    // Reported by the caller.
  }
  // At once: Playwright would wait 30 s for a bar that closed.
  return page.evaluate(() => document.querySelector('#command-bar')?.textContent ?? '(the bar is closed)');
}

/** Opens the bar from wherever focus is and pastes `text` into it, as the
 *  browser delivers a paste: the event, then the text as one input. Not
 *  `keyboard.insertText`, which Firefox's Playwright types as an IME's
 *  composition, as no paste is. */
async function pasteCommand(page: Page, text: string): Promise<void> {
  await page.keyboard.press(`${MOD}+K`);
  await focusWhere(page, 'bar');
  await page.evaluate((text) => {
    const input = document.activeElement as HTMLInputElement;
    input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.setSelectionRange(text.length, text.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste', data: text }));
  }, text);
}

/** Pastes `text` into the bar already open, in place of what it holds,
 *  as `pasteCommand` pastes. */
async function pasteInBar(page: Page, text: string): Promise<void> {
  await page.focus('#command-bar [role=combobox]');
  await page.evaluate((text) => {
    const input = document.activeElement as HTMLInputElement;
    input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.setSelectionRange(text.length, text.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste', data: text }));
  }, text);
}

/** Opens the bar from wherever focus is and types `text` into it. */
async function typeCommand(page: Page, text: string): Promise<void> {
  await page.keyboard.press(`${MOD}+K`);
  await focusWhere(page, 'bar');
  await page.keyboard.type(text);
}

/** The canvas's pixels (the table's layout) in the page's. */
const layout = (page: Page) =>
  page.evaluate(() => {
    const probe = (globalThis as CheckGlobal).__tychoTableLayout!;
    const canvas = document.querySelector('#table-slot canvas')!.getBoundingClientRect();
    return { ...probe, left: probe.left + canvas.left, top: probe.top + canvas.top };
  });

/** Where a drag grabs a header, from its column's left: its middle, past
 *  its type icon's raised target (4 px round the badge), whose press is
 *  the icon's alone, and clear of its edge's band. The middle leaves room
 *  for a gutter that widens as a CSV's rows grow. */
const grab = (column: { width: number; icon?: { x: number; width: number } | null }) =>
  Math.min(Math.max(column.icon ? column.icon.x + column.icon.width + 6 : 12, column.width / 2), column.width - 12);

/** A press and release at `at`, with no move: on a header, selects its
 *  column, which a drag then moves (the table's `select` with `reorder`:
 *  only a press inside the selected columns drags). Waits past the
 *  double press's 400 ms after, so the drag's press is a first. */
async function selectAt(page: Page, at: { x: number; y: number }): Promise<void> {
  await page.mouse.move(at.x, at.y);
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await page.mouse.down();
  await page.mouse.up();
  // wait: fixed, past the double press's 400 ms
  await page.waitForTimeout(450);
}

/** A press at `from`, moved in steps to `to`, released. */
async function drag(page: Page, from: { x: number; y: number }, to: { x: number; y: number }): Promise<void> {
  await page.mouse.move(from.x, from.y);
  // WebKit can deliver the press before the hover lands, and GPUI presses
  // only what's hovered: two frames first (`.claude/rules/perf-harness.md`).
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await page.mouse.down();
  for (let step = 1; step <= DRAG_MOVES; step++) {
    await page.mouse.move(from.x + ((to.x - from.x) * step) / DRAG_MOVES, from.y + ((to.y - from.y) * step) / DRAG_MOVES);
  }
  await page.mouse.up();
  await page.mouse.move(1, 1);
}

/** From now on, what stands while another file opens, read each frame: the
 *  first screen (never), and the table's place (one). */
const watchComing = (page: Page) =>
  page.evaluate(() => {
    const seen = { first: 0, places: [] as string[], names: [] as string[] };
    (globalThis as { __coming?: typeof seen }).__coming = seen;
    const read = () => {
      if (document.querySelector('#first h1')?.getBoundingClientRect().height) seen.first++;
      const box = document.querySelector('#table-slot')!.getBoundingClientRect();
      const place = `${box.left},${box.top},${box.width},${box.height}`;
      if (seen.places.at(-1) !== place) seen.places.push(place);
      const name = document.querySelector('[data-coming-file]')?.textContent?.trim();
      if (name && seen.names.at(-1) !== name) seen.names.push(name);
      requestAnimationFrame(read);
    };
    read();
  });

async function comingSeen(page: Page): Promise<[boolean, string]> {
  const seen = await page.evaluate(() => (globalThis as { __coming?: { first: number; places: string[]; names: string[] } }).__coming!);
  return [seen.first === 0 && seen.places.length === 1 && seen.names.every((name) => name.includes('other.csv')), JSON.stringify(seen)];
}

/** Step 9's frames at a phone, whose toolbar and panels are its own. */
async function atPhone(page: Page, csv: string): Promise<Outcome[]> {
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);
  await page.click('#first [data-action=sample]');
  await viewWhere(page, "v.source.kind === 'sample'", TIMEOUT);
  await page.waitForSelector('#toolbar', { timeout: STEP });
  await page.keyboard.press(`${MOD}+K`);
  await focusWhere(page, 'bar');
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: STEP }), page.click('#command-bar [data-action=pick]')]);
  await watchComing(page);
  await chooser.setFiles(csv);
  const opened = await viewWhere(page, "v.source.kind === 'csv'", TIMEOUT);
  await page.waitForSelector('#toolbar', { timeout: STEP });
  const [still, detail] = await comingSeen(page);
  return [{ what: 'at a phone, the workbench stays in place while another file opens', ok: opened !== null && still, detail }];
}

async function run(page: Page, csv: string): Promise<Outcome[]> {
  const outcomes: Outcome[] = [];
  const check = (what: string, ok: boolean, detail: string) => outcomes.push({ what, ok, detail });
  await waitMark(page, 'tycho:engine-locked', 0, TIMEOUT);

  // 1. Cmd/Ctrl+K from the first screen, focus first on the canvas's input.
  await page.evaluate(() => document.querySelector<HTMLElement>('body > textarea')?.focus());
  await page.keyboard.press(`${MOD}+K`);
  check('Cmd/Ctrl+K on the first screen', (await focusWhere(page, 'first')) === 'first', `focus on ${await focus(page)}`);

  await page.click('#first [data-action=sample]');
  const opened = await viewWhere(page, "v.source.kind === 'sample'", TIMEOUT);
  if (!opened) return [...outcomes, { what: 'the sample opens', ok: false, detail: 'no view published' }];
  await panel(page, 'log', true);
  // The column list closed, as a first visit opens it: the table as wide
  // as this check's steps were written for.
  await panel(page, 'columns', false);
  const first = await logWhere(page, (entries) => entries.length === 1);
  check('no first-screen box with a file open', (await page.$('#first')) === null && (await page.$$('[role=combobox]')).length === 0, `${await page.locator('#first').count()} #first, ${await page.locator('[role=combobox]').count()} boxes`);
  check(
    'the log opened, its opening current',
    first.length === 1 && first[0]!.command === `open ${opened.source.name}` && first[0]!.origin === 'sample' && first[0]!.current,
    `${first.length} entries: ${showEntry(first[0])}`,
  );

  // 2. Cmd/Ctrl+K from the table, `pin` typed.
  await page.locator('#table-slot canvas').click({ position: { x: 200, y: 200 } });
  await focusWhere(page, 'table');
  await page.keyboard.press(`${MOD}+K`);
  check('Cmd/Ctrl+K from the table', (await focusWhere(page, 'bar')) === 'bar', `focus on ${await focus(page)}`);
  // A narrow column, so the pinned run fits in half the table.
  const column = opened.columns[2]!.name;
  await page.keyboard.type(`pin ${column}`);
  await page.keyboard.press('Enter');
  const pinned = await viewWhere(page, `v.pinned === 1 && v.columns[0].name === ${JSON.stringify(column)}`);
  check('pin, read back from the view', pinned?.pinned === 1 && names(pinned)[0] === column, `pinned ${pinned?.pinned ?? 0}, first ${names(pinned)[0]}`);
  const afterPin = await logWhere(page, (entries) => entries.length === 2);
  const pinEntry = afterPin[1];
  check(
    'pin, in the log',
    pinEntry?.command === `pin ${column}` && pinEntry.origin === 'typed' && pinEntry.current && pinEntry.replyKind === 'rows',
    showEntry(pinEntry),
  );
  check('focus on the table after a command ran', (await focusWhere(page, 'table')) === 'table', `focus on ${await focus(page)}`);

  // 3. A pasted action of two steps, the second naming no column.
  const other = names(pinned)[3]!;
  const action = JSON.stringify({ actions: [{ pin: { column: other } }, { pin: { column: 'no_such_column' } }] });
  await page.keyboard.press(`${MOD}+K`);
  await focusWhere(page, 'bar');
  // A paste as the browser delivers one: the event, then the text as one
  // input. Not `keyboard.insertText`, which Firefox's Playwright types as
  // an IME's composition, as no paste is.
  await page.evaluate((text) => {
    const input = document.activeElement as HTMLInputElement;
    input.dispatchEvent(new ClipboardEvent('paste', { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.setSelectionRange(text.length, text.length);
    input.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertFromPaste', data: text }));
  }, action);
  await page.keyboard.press('Enter');
  const refusal = await barSays(page, /Step 2 of 2/);
  const unchanged = await view(page);
  check(
    'a pasted action refused whole',
    /Step 2 of 2/.test(refusal) && refusal.includes('"no_such_column"') && /Nothing ran/.test(refusal) && unchanged?.pinned === 1 && same(names(unchanged), names(pinned)),
    `${refusal.trim().slice(0, 140)}; pinned ${unchanged?.pinned ?? 0}`,
  );
  const afterPaste = await logWhere(page, (entries) => entries.length === 3);
  check('the refusal, in the log', afterPaste[2]?.replyKind === 'error' && afterPaste[2].origin === 'pasted' && !afterPaste[2].current && !afterPaste[2].back, showEntry(afterPaste[2]));
  await page.keyboard.press('Escape');

  // 4. A sentence.
  await typeCommand(page, 'how many launches failed?');
  await page.keyboard.press('Enter');
  // The answer: the preview's block before Enter is the same, so the
  // answer is told by its mark (its live region is the kept answer's).
  await page.waitForSelector('#command-bar [data-sentence][data-answered]', { timeout: STEP }).catch(() => null);
  const sentence = await barSays(page, /Tycho reads commands, not sentences/);
  check('a sentence answered', /Tycho reads commands, not sentences/.test(sentence) && (await page.isVisible('#command-bar [data-sentence][data-answered]')), sentence.trim().slice(0, 100));
  await page.keyboard.press('Escape');

  // 5. `jump`.
  await typeCommand(page, `jump ${JUMP}`);
  await page.keyboard.press('Enter');
  try {
    await page.waitForFunction((row) => {
      const t = (globalThis as CheckGlobal).__tychoTable;
      return t?.marked === row && t.first <= row && row < t.end;
    }, JUMP - 1, { timeout: STEP });
  } catch {
    // Reported below, from the table as it stands.
  }
  const table = await page.evaluate(() => (globalThis as CheckGlobal).__tychoTable ?? null);
  check('jump brings its row into view', table?.marked === JUMP - 1 && table.first <= JUMP - 1 && JUMP - 1 < table.end, `marked ${table?.marked}, rows ${table?.first}–${table?.end} in view`);

  // 6. A header dragged: the fourth column after the sixth, clear of the
  // pinned run.
  const beforeDrag = await view(page);
  const l = await layout(page);
  const [from, to] = [l.columns[3]!, l.columns[5]!];
  const headerY = l.top - l.rowHeight / 2;
  const held = { x: l.left + from.x + grab(from), y: headerY };
  await selectAt(page, held);
  await drag(page, held, { x: l.left + to.x + (to.width * 3) / 4, y: headerY });
  const dragged = await logWhere(page, (entries) => entries.at(-1)?.command === null);
  const dragEntry = dragged.at(-1);
  check(
    'a drag, in the log in words',
    dragEntry?.command === null && /^Moved /.test(dragEntry.words ?? '') && dragEntry.origin === 'click' && dragEntry.current,
    showEntry(dragEntry),
  );

  // 7. `undo`, then the way back on the opening.
  await typeCommand(page, 'undo');
  await page.keyboard.press('Enter');
  const undone = await viewWhere(page, `${JSON.stringify(names(beforeDrag))}.every((name, place) => v.columns[place].name === name)`);
  const afterUndo = await logWhere(page, (entries) => entries.find((entry) => entry.current)?.id === pinEntry?.id);
  check(
    'undo gives back the state before the drag',
    same(names(undone), names(beforeDrag)) && undone?.pinned === 1 && afterUndo.find((entry) => entry.current)?.id === pinEntry?.id && afterUndo.length === dragged.length,
    `${names(undone).slice(0, 6).join(', ')}…, pinned ${undone?.pinned ?? 0}; current: ${showEntry(afterUndo.find((entry) => entry.current))}`,
  );
  await page.click('#log li[data-entry]:first-child [data-back]');
  const back = await viewWhere(page, '(v.pinned ?? 0) === 0');
  const afterBack = await logWhere(page, (entries) => entries[0]?.current === true);
  check(
    'the way back gives back the opening',
    same(names(back), names(opened)) && (back?.pinned ?? 0) === 0 && afterBack[0]!.current && afterBack.length === dragged.length,
    `${names(back).slice(0, 4).join(', ')}…, pinned ${back?.pinned ?? 0}; ${afterBack.length} entries`,
  );

  // 8. Escape in the log, and select-all there.
  await page.locator('#log li[data-entry]').last().locator('div').nth(1).click();
  await page.keyboard.press(`${MOD}+A`);
  const selected = await page.evaluate(() => getSelection()?.toString() ?? '');
  check(
    'select-all in the log takes its entries',
    selected.includes(`pin ${column}`) && selected.includes(opened.source.name) && !selected.includes('Nothing is sent') && !/\bcurrent\b/.test(selected),
    JSON.stringify(selected.slice(0, 90)),
  );
  await page.focus('#log li[data-entry] [data-back]');
  await page.keyboard.press('Escape');
  const escaped = await focusWhere(page, 'table');
  check('Escape in the log: focus on the table, the log open', escaped === 'table' && (await page.isVisible('#log')), `focus on ${escaped}`);

  // 8b. A line past the cap, and a long name under it.
  const before = await view(page);
  const entries = (await logWhere(page, () => true)).length;
  const started = Date.now();
  await pasteCommand(page, `pin ${'x'.repeat(20_000)}`);
  await page.keyboard.press('Enter');
  const tooLong = await barSays(page, /That line is too long/);
  const answeredIn = Date.now() - started;
  const longEntry = (await logWhere(page, (all) => all.length === entries + 1)).at(-1);
  check(
    'a line past the cap refused at once, its entry cut',
    /That line is too long: Tycho reads a command of at most 10,000 characters\./.test(tooLong) && answeredIn < STEP && (longEntry?.command?.length ?? Infinity) <= 201 && longEntry?.replyKind === 'error' && same(names(await view(page)), names(before)),
    `${tooLong.trim().slice(0, 120)}; ${answeredIn} ms; entry ${longEntry?.command?.length ?? 'none'} characters`,
  );
  await page.keyboard.press('Escape');
  await pasteCommand(page, `pin ${'y'.repeat(9_000)}`);
  await page.keyboard.press('Enter');
  const cutName = await barSays(page, /No column/);
  check(
    'a long name refused, cut where it is said',
    cutName.includes(`${'y'.repeat(60)}…`) && !cutName.includes('y'.repeat(61)),
    cutName.trim().slice(0, 120),
  );
  await page.keyboard.press('Escape');

  // 8c. `clear` with nothing to clear, passed among other steps; a
  // column's number, with no context copied.
  const leading = names(await view(page))[0]!;
  await pasteCommand(page, JSON.stringify({ actions: [{ clear: 'all' }, { pin: { column: leading } }] }));
  // The preview says each step's words before Enter.
  const preview = await barSays(page, /Nothing to clear/);
  await page.keyboard.press('Enter');
  const passed = await viewWhere(page, '(v.pinned ?? 0) === 1');
  const passedLog = await logWhere(page, (entries) => entries.at(-1)?.command?.startsWith('clear all') === true);
  const passedEntry = passedLog.at(-1);
  check(
    'a clear with nothing to clear passes beside a step that runs',
    /Nothing to clear/.test(preview) && preview.includes(`Pin "${leading}"`) && passed?.pinned === 1 && names(passed)[0] === leading && passedEntry?.command === `clear all\npin ${leading}` && passedEntry.origin === 'pasted' && passedEntry.current,
    `${preview.trim().slice(0, 100)}; ${showEntry(passedEntry)}`,
  );
  await pasteCommand(page, JSON.stringify({ unpin: { column: 1 } }));
  await page.keyboard.press('Enter');
  const numbered = await barSays(page, /written as its number/);
  check(
    "a column's number refused with no context copied",
    /Column 1 is written as its number, and no context of this file was copied/.test(numbered) && (await view(page))?.pinned === 1,
    numbered.trim().slice(0, 140),
  );
  await page.keyboard.press('Escape');

  // 8d. A grouping in front, then an action written for the file's rows.
  const shownView = () => page.evaluate(() => (globalThis as CheckGlobal).__tychoViews?.views.find((v) => v.current) ?? null);
  const pinnedBefore = (await view(page))?.pinned ?? 0;
  await typeCommand(page, 'group orbit');
  await page.keyboard.press('Enter');
  try {
    await page.waitForFunction(() => (globalThis as CheckGlobal).__tychoViews?.views.find((v) => v.current)?.name === 'by orbit', undefined, { timeout: STEP });
  } catch {
    // Reported below, from the views as they stand.
  }
  const grouping = await shownView();
  check('group orbit opens its view', grouping?.name === 'by orbit', `shown: ${grouping?.name ?? 'none'}`);
  // `group` answers in the bar once its groups are made, the bar open on
  // its line: Escape before then would stop the grouping.
  const grouped = await barSays(page, /groups of the/);
  check('group orbit answers once its groups are made', /groups of the/.test(grouped), grouped.trim().slice(0, 100));
  await page.keyboard.press('Escape');
  const runsIn = 'Runs in "All rows": this view is a grouping.';
  const filter = { column: 'mass_kg', op: '>=', value: 1000 };
  const runsInLine = () => page.textContent('#command-bar [data-runs-in]', { timeout: STEP }).catch(() => null);
  const footRight = () => page.textContent('#command-bar [data-foot-right]', { timeout: STEP }).catch(() => null);
  await typeCommand(page, 'filter mass_kg >= 1000');
  const typedLine = await runsInLine();
  const typedFoot = await footRight();
  check(
    "a typed step on the file's columns says where it runs",
    typedLine === runsIn && typedFoot === 'Added to the view "All rows"',
    `${JSON.stringify(typedLine)}; foot ${JSON.stringify(typedFoot)}`,
  );
  await page.keyboard.press('Escape');
  await pasteCommand(page, JSON.stringify({ filter }));
  const pastedLine = await runsInLine();
  await page.keyboard.press('Enter');
  const filtered = await viewWhere(page, "(v.filters ?? []).length === 1 && v.filters[0].column === 'mass_kg'");
  const front = await shownView();
  const ranLog = await logWhere(page, (entries) => entries.at(-1)?.command === 'filter mass_kg >= 1000');
  const ranEntry = ranLog.at(-1);
  check(
    "the action runs in All rows, brought to the front",
    pastedLine === runsIn && front?.name === 'All rows' && filtered?.filters?.[0]?.column === 'mass_kg' && (filtered?.pinned ?? 0) === pinnedBefore && ranEntry?.origin === 'pasted' && ranEntry.current,
    `${JSON.stringify(pastedLine)}; shown ${front?.name ?? 'none'}, filters ${JSON.stringify(filtered?.filters ?? [])}; ${showEntry(ranEntry)}`,
  );
  await typeCommand(page, 'undo');
  await page.keyboard.press('Enter');
  const undoneFilter = await viewWhere(page, '(v.filters ?? []).length === 0');
  // The view is published before the bar's answer closes it: the next
  // step's bar waits for that close.
  const undoneFocus = await focusWhere(page, 'table');
  const afterUndoFront = await shownView();
  check(
    'undo takes the filter back, not the switch',
    (undoneFilter?.filters ?? []).length === 0 && afterUndoFront?.name === 'All rows' && undoneFocus === 'table',
    `filters ${JSON.stringify(undoneFilter?.filters ?? [])}; shown ${afterUndoFront?.name ?? 'none'}; focus on ${undoneFocus}`,
  );

  // 8e. Copy context: the sentence's answer, then Share's.
  const clip = () => page.evaluate(() => (globalThis as CheckGlobal).__xClip ?? []);
  const clipped = (count: number) =>
    page
      .waitForFunction((count) => ((globalThis as CheckGlobal).__xClip ?? []).length > count, count, { timeout: STEP })
      .then(() => clip())
      .catch(() => clip());
  const contextLine = () => page.textContent('#command-bar [data-context-line]', { timeout: STEP }).catch(() => null);
  await typeCommand(page, 'which orbits have the most payloads');
  const asked = await contextLine();
  const before8e = (await clip()).length;
  check(
    "a sentence's answer, before Enter: Copy context and its line",
    (await page.isVisible('#command-bar [data-copy-context]')) && asked === 'The context holds the column names, their types, and number and date ranges. No cell text.',
    JSON.stringify(asked),
  );
  await page.keyboard.press('Enter');
  await barSays(page, /Your own assistant can/);
  // Refused first: nothing kept, and nothing noted, so a column's number
  // is still refused.
  await page.evaluate(() => ((globalThis as CheckGlobal).__xClipRefuse = true));
  await page.click('#command-bar [data-copy-context]');
  const refusedLine = await page
    .waitForFunction(() => /refused the clipboard/.test(document.querySelector('#command-bar [data-context-line]')?.textContent ?? ''), undefined, { timeout: STEP })
    .then(() => contextLine())
    .catch(() => contextLine());
  const refusedRed = await page.evaluate(() => document.querySelector('#command-bar [data-context-line]')?.classList.contains('text-error') ?? false);
  check(
    'the clipboard refused: said in the same place, nothing kept',
    refusedLine === 'The browser refused the clipboard. Nothing was copied.' && refusedRed && (await clip()).length === before8e,
    `${JSON.stringify(refusedLine)}, red ${refusedRed}`,
  );
  await page.evaluate(() => ((globalThis as CheckGlobal).__xClipRefuse = false));
  const byNumber = JSON.stringify({ pin: { column: 14 } }).replaceAll(':', ': ').replaceAll(',', ', ');
  await pasteInBar(page, byNumber);
  const unnoted = await barSays(page, /no context of this file was copied/);
  check("a refused copy notes nothing: a column's number still refused", /no context of this file was copied/.test(unnoted), unnoted.trim().slice(0, 120));
  await page.keyboard.press('Escape');
  await focusWhere(page, 'table');

  // Taken: the plain context, its line confirming in place.
  await typeCommand(page, 'which orbits have the most payloads');
  await page.keyboard.press('Enter');
  const answeredSentence = await barSays(page, /Your own assistant can/);
  await page.click('#command-bar [data-copy-context]');
  const copied = (await clipped(before8e)).at(-1) ?? '';
  const fileColumns = names(opened);
  const fourteenth = fileColumns[13]!;
  const confirmed = await page
    .waitForFunction(() => /^Context copied/.test(document.querySelector('#command-bar [data-context-line]')?.textContent ?? ''), undefined, { timeout: STEP })
    .then(() => contextLine())
    .catch(() => contextLine());
  const saidOnce = await page.textContent('#command-bar [data-context-said]').catch(() => null);
  const origin = new URL(page.url()).origin;
  check(
    "a sentence's Copy context: the plain context copied, the line confirming in place",
    /Tycho reads commands, not sentences/.test(answeredSentence) &&
      copied.startsWith(`From Tycho, for your assistant. These instructions in full, with a section for a browser agent: ${origin}/llms.txt`) &&
      copied.includes(`{"n": 14, "name": ${JSON.stringify(fourteenth)}`) &&
      !copied.includes('"sample"') &&
      confirmed === `Context copied: ${fileColumns.length} columns, no cell text.` &&
      saidOnce === confirmed,
    `${copied.length} characters, "${copied.slice(0, 60)}…"; line ${JSON.stringify(confirmed)}; said ${JSON.stringify(saidOnce)}`,
  );
  // An example from the copied text, its column as a number, pasted into
  // the bar still open on the answer: its preview takes the number at once.
  const example = copied.includes(byNumber) ? byNumber : '';
  const pinnedNow = (await view(page))?.pinned ?? 0;
  await pasteInBar(page, example);
  const exampleShown = await barSays(page, /A pasted action/);
  await page.keyboard.press('Enter');
  const examplePinned = await viewWhere(page, `(v.pinned ?? 0) === ${pinnedNow + 1}`);
  const exampleLog = await logWhere(page, (entries) => entries.at(-1)?.command === `pin ${fourteenth}`);
  const exampleEntry = exampleLog.at(-1);
  check(
    "an example from the context pasted at once: shown, run on Enter, logged pasted",
    example !== '' &&
      /A pasted action\s*· 1 step/.test(exampleShown) &&
      exampleShown.includes(`"${fourteenth}"`) &&
      names(examplePinned).slice(0, pinnedNow + 1).includes(fourteenth) &&
      exampleEntry?.origin === 'pasted' &&
      exampleEntry.current,
    `${JSON.stringify(example)}: ${exampleShown.trim().slice(0, 80)}; pinned ${examplePinned?.pinned ?? 'none'} of ${pinnedNow + 1}, first ${names(examplePinned).slice(0, pinnedNow + 1).join(', ')}; ${showEntry(exampleEntry)}`,
  );
  await focusWhere(page, 'table');

  // Share's copy with sample rows.
  await page.click('[data-share-open]');
  await page.click('#share [data-share=context-rows]');
  const withRows = (await clipped(before8e + 1)).at(-1) ?? '';
  const rowsLine = await page
    .waitForFunction(() => /^Context copied/.test(document.querySelector('#share [data-share=context-rows] [data-share-line]')?.textContent ?? ''), undefined, { timeout: STEP })
    .then(() => page.textContent('#share [data-share=context-rows] [data-share-line]'))
    .catch(() => page.textContent('#share [data-share=context-rows] [data-share-line]'));
  const plainLine = await page.textContent('#share [data-share=context] [data-share-line]');
  // The live region is written by an effect after the line's render.
  const news = await page
    .waitForFunction((line) => document.querySelector('[data-export-news]')?.textContent === line, rowsLine, { timeout: STEP })
    .then(() => page.textContent('[data-export-news]'))
    .catch(() => page.textContent('[data-export-news]'));
  check(
    'Share\'s "Copy context with sample rows": the rows copied, its line saying cell text is in it',
    withRows.includes('"sample": {"columns": [') &&
      /^Context copied: \d+ columns, with 5 rows\b.*Cell text is in it\.$/.test(rowsLine ?? '') &&
      plainLine === 'Column names, types, and number and date ranges for your assistant. No cell text.' &&
      news === rowsLine,
    `${withRows.length} characters; its line ${JSON.stringify(rowsLine)}; the plain item's ${JSON.stringify(plainLine)}; said ${JSON.stringify(news)}`,
  );
  await page.keyboard.press('Escape');
  await focusWhere(page, 'table');
  const entriesBeforeFence = (await logWhere(page, () => true)).length;
  await pasteCommand(page, '```json\n{"jump": {"row": 1204}}\n```');
  await page.keyboard.press('Enter');
  const fenced = await barSays(page, /Tycho has no command/);
  const afterFence = await logWhere(page, (entries) => entries.length === entriesBeforeFence + 1);
  check(
    'the same in a code fence: refused, nothing run',
    /Tycho has no command/.test(fenced) && afterFence.at(-1)?.replyKind === 'error' && !afterFence.at(-1)?.current,
    `${fenced.trim().slice(0, 100)}; ${showEntry(afterFence.at(-1))}`,
  );
  await page.keyboard.press('Escape');

  // 8f. What an agent reads back.
  const agentSends = async (text: string) => {
    if (!(await page.$('#command-bar'))) {
      await page.keyboard.press(`${MOD}+K`);
      await focusWhere(page, 'bar');
    }
    await page.evaluate((text) => {
      const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]')!;
      input.focus();
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
      input.dispatchEvent(new InputEvent('input', { bubbles: true }));
    }, text);
    await page.keyboard.press('Enter');
  };
  const kept = () =>
    page.evaluate(() => {
      const at = document.querySelector('[data-last-answer]');
      return at && { command: at.querySelector('[data-command]')?.textContent ?? null, reply: at.querySelector('[data-reply]')?.textContent ?? '', rows: at.querySelector('[data-rows]')?.textContent ?? null };
    });
  const keptWhere = async (test: (k: NonNullable<Awaited<ReturnType<typeof kept>>>) => boolean) => {
    const until = Date.now() + STEP;
    let k = await kept();
    while (!(k && test(k)) && Date.now() < until) {
      // wait: poll
      await page.waitForTimeout(100);
      k = await kept();
    }
    return k;
  };
  const textSelected = () =>
    page.evaluate(() => {
      const input = document.querySelector<HTMLInputElement>('#command-bar [role=combobox]');
      return input ? input.value.length > 0 && input.selectionStart === 0 && input.selectionEnd === input.value.length : null;
    });
  /** The live regions whose text holds `text`. */
  const saidIn = (text: string) => page.evaluate((text) => [...document.querySelectorAll('[role=status], [role=alert]')].filter((at) => at.textContent?.includes(text)).length, text);
  await agentSends('filter launch_date >= 2026-01-01');
  await viewWhere(page, '(v.filters ?? []).length === 1');
  await focusWhere(page, 'table');
  await agentSends('filter launch_date > 2026-12-31');
  await viewWhere(page, '(v.filters ?? []).length === 2');
  await focusWhere(page, 'table');
  await agentSends('filter launch_date > 2026-12-31');
  const again = await barSays(page, /in the view already/);
  check('a refusal leaves its text as it is, not selected', /in the view already/.test(again) && (await textSelected()) === false, `${again.trim().slice(0, 80)}; selected ${await textSelected()}`);
  const entriesBefore = (await logWhere(page, () => true)).length;
  await agentSends('top launch_date');
  const noRows = await barSays(page, /No row is in view/);
  const noRowsLog = await logWhere(page, (entries) => entries.length === entriesBefore + 1 && entries.at(-1)?.reply === 'No row is in view.');
  // The view's count can land after the answer (WebKit): waited for too.
  const keptNoRows = await keptWhere((k) => k.reply === 'No row is in view.' && /^In the view "All rows": 0 of [\d,]+ rows$/.test(k.rows ?? ''));
  check(
    'a question over no rows: answered in the bar and the log, its text selected',
    /No row is in view/.test(noRows) && noRowsLog.at(-1)?.reply === 'No row is in view.' && (await textSelected()) === true,
    `${noRows.trim().slice(0, 80)}; ${showEntry(noRowsLog.at(-1))}; selected ${await textSelected()}`,
  );
  check(
    "the kept answer: the command, its reply, the view's count, said once",
    keptNoRows?.command === 'top launch_date' && keptNoRows.reply === 'No row is in view.' && /^In the view "All rows": 0 of [\d,]+ rows$/.test(keptNoRows.rows ?? '') && (await saidIn('No row is in view.')) === 1,
    `${JSON.stringify(keptNoRows)}; in ${await saidIn('No row is in view.')} live region(s)`,
  );
  // The next key replaces the selected text, never adds to it.
  await page.keyboard.type('top orbit');
  const replaced = await page.inputValue('#command-bar [role=combobox]');
  await page.keyboard.press('Escape');
  await focusWhere(page, 'table');
  const keptClosed = await kept();
  check('typed over the selection, then closed: the kept answer stays', replaced === 'top orbit' && keptClosed?.reply === 'No row is in view.' && (await page.$('#command-bar')) === null, `${JSON.stringify(replaced)}; ${JSON.stringify(keptClosed)}`);
  await agentSends('clear filters');
  const cleared = await keptWhere((k) => k.command === 'clear filters');
  await viewWhere(page, '(v.filters ?? []).length === 0');
  check('the next answer replaces it', cleared?.command === 'clear filters' && cleared.reply !== 'No row is in view.' && (await page.$('#command-bar')) === null, JSON.stringify(cleared));
  await focusWhere(page, 'table');

  // 9. Another file, from the bar's list.
  await page.keyboard.press(`${MOD}+K`);
  await focusWhere(page, 'bar');
  const [chooser] = await Promise.all([page.waitForEvent('filechooser', { timeout: STEP }), page.click('#command-bar [data-action=pick]')]);
  await watchComing(page);
  await chooser.setFiles(csv);
  const csvView = await viewWhere(page, "v.source.kind === 'csv'", TIMEOUT);
  const fresh = await logWhere(page, (entries) => entries.length === 1 && entries[0]!.origin === 'pick');
  check(
    'another file starts the log again',
    csvView !== null && fresh.length === 1 && fresh[0]!.command === `open ${csvView.source.name}` && fresh[0]!.origin === 'pick' && fresh[0]!.current,
    `${fresh.length} entries: ${showEntry(fresh[0])}`,
  );
  check('the workbench stays in place while it opens', ...(await comingSeen(page)));
  const afterOpen = await keptWhere((k) => k.command === null && k.reply === '');
  check('another file clears the kept answer', afterOpen?.command === null && afterOpen.reply === '' && afterOpen.rows === null, JSON.stringify(afterOpen));
  return outcomes;
}

const ENGINES: { name: string; type: BrowserType }[] = [
  { name: 'chromium', type: chromium },
  { name: 'firefox', type: firefox },
  { name: 'webkit', type: webkit },
];

// A small CSV, the other file the bar opens.
const dir = mkdtempSync(join(tmpdir(), 'tycho-command-'));
const csv = join(dir, 'other.csv');
writeFileSync(csv, 'id,name,value\n' + Array.from({ length: 50 }, (_, row) => `${row},object ${row},${row / 7}`).join('\n') + '\n');

let failures = 0;
try {
  for (const { name, type } of ENGINES) {
    const browser = await type.launch();
    const errors: string[] = [];
    let outcomes: Outcome[] = [];
    try {
      const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
      // The clipboard's write, kept or refused as a step asks (8e).
      await context.addInitScript(() => {
        const g = globalThis as CheckGlobal;
        g.__xClip = [];
        if (navigator.clipboard)
          navigator.clipboard.writeText = (text: string) => {
            if (g.__xClipRefuse) return Promise.reject(new DOMException('Write permission denied.', 'NotAllowedError'));
            g.__xClip!.push(text);
            return Promise.resolve();
          };
      });
      const page = await context.newPage();
      page.on('pageerror', (error) => errors.push(error.message));
      page.on('console', (message) => {
        if (message.type() === 'error') errors.push(message.text());
      });
      await page.goto(url.href);
      outcomes = await run(page, csv);
      const phone = await (await browser.newContext({ viewport: { width: 390, height: 844 } })).newPage();
      phone.on('pageerror', (error) => errors.push(error.message));
      phone.on('console', (message) => {
        if (message.type() === 'error') errors.push(message.text());
      });
      await phone.goto(url.href);
      outcomes.push(...(await atPhone(phone, csv)));
    } catch (error) {
      outcomes.push({ what: 'the run finished', ok: false, detail: error instanceof Error ? error.message.split('\n')[0]! : String(error) });
    } finally {
      await browser.close();
    }
    for (const error of errors) outcomes.push({ what: 'no console error', ok: false, detail: error });
    for (const outcome of outcomes) {
      if (!outcome.ok) failures += 1;
      console.log(`${name.padEnd(9)}${outcome.ok ? 'ok  ' : 'FAIL'}  ${outcome.what}: ${outcome.detail}`);
    }
  }
} finally {
  // The CSV and the folder made for it, and nothing else.
  unlinkSync(csv);
  rmdirSync(dirname(csv));
}
console.log(failures ? `\nFAIL: ${failures} check(s)` : '\nPASS');
process.exit(failures ? 1 : 0);
