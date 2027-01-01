import { Address, type GaveUp, isAddress } from './address.ts';
import { leavingPrompts } from './export.ts';
import { type AskRef, type CellRows, type Completion, getState, type GroupWords, type NestedLevel, type NestedStep, type NestedText, type NestedValues, type PeriodWords, type RowValues, type SettingsView, type SpreadLine, subscribe } from './state.ts';

/**
 * What the frame does before React and without it: plain TypeScript in the
 * entry, bound to the prerendered page at once, so a press, a key, or a
 * drop works from the first paint (React loads after the first frame,
 * `hydrate.tsx`, and only draws the state). Every control says what it does
 * with `data-action`, and one listener here runs it. The app's calls are
 * queued until the first frame ([`connectApp`]).
 */

/** The app's calls (`crate/src/frame.rs`, its `#[wasm_bindgen]` functions),
 *  held to wasm-bindgen's types (`pkg/tycho.d.ts`) where `main.ts` hands
 *  them to `connectApp`. Property signatures, not methods, so `tsc` checks
 *  each parameter strictly, never both ways; a call answering JSON
 *  (`any` there) is cast to a type the fixture holds (`fixture.ts`). */
export interface App {
  open_file: (file: File, at: number, more: number, from: 'drop' | 'pick') => void;
  open_sample: (at: number) => void;
  /** A file from a URL, its address as the page's own carries it after
   *  its `#`, once the visitor has pressed: asked about on the strict page,
   *  opened on the remote one (`crate/src/remote.rs`); `footer`, with
   *  `noted`, the footer's bytes this tab allowed it (URL 20). */
  open_url: (fragment: string, at: number, noted: boolean, footer?: number) => void;
  /** A link's "Open the file", on the page in its remote state. */
  ask_open: () => void;
  /** Cancel while a file from a URL opens. */
  cancel_open: () => void;
  /** The ask's "Not now" (or its Keep, or Escape), `turnedDown`; false
   *  where the first box's text was edited, which says nothing. */
  ask_dismiss: (turnedDown: boolean) => void;
  /** The footer's box (URL 20): its ask's id, the bytes it showed, and
   *  whether "Read about N MB" (or "Not now") was pressed. */
  footer_answer: (ask: number, shown: number, allow: boolean) => void;
  retry_engine: () => void;
  /** When DuckDB stops (`crate/src/recovery.rs`): the Engine tab's
   *  "Restart DuckDB", the offer's "Read it again" and "Close the file",
   *  and "Try again" on rows that couldn't be built again. */
  restart_engine: () => void;
  read_again: () => void;
  close_file: () => void;
  try_again: () => void;
  /** "Open it as it is now" for a file from a URL that changed. */
  open_now: () => void;
  /** "Try now", the notice's while a remote file's host isn't answering. */
  try_now: () => void;
  /** A CSV read again with a correction (`crate/src/read.rs`): Stop on
   *  its haze, which keeps the rows read so far, and the notice's "Read
   *  the whole file" after it. */
  stop_read: () => void;
  read_whole: () => void;
  set_theme: (dark: boolean) => void;
  /** The table's density for every view's table, until a reload
   *  (`crate/src/table.rs`, `Density`). */
  set_density: (name: Density) => void;
  toggle_perf: () => void;
  /** The command bar's Enter; its answer comes in the frame's state,
   *  carrying the number this returns (`Answer.ask`). */
  command: (text: string, source: 'typed' | 'pasted' | 'click') => number;
  /** At once: the bar's completion, the caret in UTF-16 units. */
  complete: (text: string, caret: number) => Completion;
  /** At once: the filter editor's command, column `column` (its index),
   *  `op` as the grammar spells it, `values` as typed, each quoted where
   *  the grammar needs; null with no file open. */
  filter_line: (column: number, op: string, values: string[]) => string | null;
  /** At once: for each of the profile's bins of column `column`, 1 where
   *  the filter `op` `values` (as typed) keeps some of it; null with no
   *  bins read of the rows in view, or nothing yet to mark. */
  filter_bins: (column: number, op: string, values: string[]) => Uint8Array | null;
  /** At once: the group editor's command, its keys each column `keys[i]`
   *  (its index) by `periods[i]` (empty for none), its values beside the
   *  count each `functions[i]` of column `of[i]`, and its Pivot field
   *  where one is set (`across`, a column's index, by `acrossPeriod`);
   *  null with no file open, no key, or what the grammar hasn't. */
  group_line: (keys: Uint32Array, periods: string[], functions: string[], of: Uint32Array, across?: number, acrossPeriod?: string) => string | null;
  /** At once: the Pivot field's line while its values are read, column
   *  `across` (its index) by `period`: "Reading orbit's values…", or what
   *  the profile already counts of it. Null with no file open. */
  spread_words: (across: number, period?: string) => SpreadLine | null;
  /** The group editor's read of its Pivot field's values, `line` its
   *  command: the field's line once they're read (the columns the pivot
   *  will make), or null for a line that makes no pivot, with DuckDB down,
   *  or once another is asked or `spread_cancel` is called. */
  spread_values: (line: string) => Promise<SpreadLine | null>;
  /** The editor's read of the values is no longer wanted. */
  spread_cancel: () => void;
  /** The group editor's Pivot: its command, as a click's, the pivot it
   *  opens shaded or not as its switch says. */
  pivot: (line: string, shade: boolean) => number;
  /** At once: the duplicates form's command, `duplicates` of the columns
   *  `keys` (their indices); null with no file open or no column. */
  duplicates_line: (keys: Uint32Array) => string | null;
  /** "Read it differently…"'s command: what changed from `from` to `to`,
   *  each `ReadSettings` as JSON; null where nothing did. */
  read_line: (from: string, to: string) => string | null;
  sheet_line: (from: string, to: string) => string | null;
  /** At once: what Enter would do with `text` read whole (an editor's
   *  line), its refusal said where the bar would hold it back. */
  line_preview: (text: string) => Completion['preview'];
  /** At once: the periods column `column` (its index) takes, as a key's
   *  list reads them, the suggested one first; null with no file open. */
  group_periods: (column: number) => PeriodWords[] | null;
  /** At once: the group editor's words, `rows` the rows in view where
   *  they're counted. */
  group_words: (rows: number | null | undefined, view: string) => GroupWords;
  /** The log's way back on an entry. */
  back_to: (entry: number) => void;
  /** Escape in the bar while a question is out: it's canceled. */
  cancel_question: () => void;
  /** The views list (`crate/src/views.rs`): show, rename, duplicate, a
   *  new view of all rows, close; and a task's Stop. */
  view_show: (id: number) => void;
  view_rename: (id: number, name: string) => void;
  view_duplicate: (id: number) => void;
  view_new: () => void;
  view_close: (id: number) => void;
  view_close_all: () => void;
  holds_read: () => void;
  /** What the page counted of its connections, as JSON (`web/src/trust.ts`,
   *  `PageCounts`), at most once a frame: the Connections section's. */
  page_counts: (json: string) => void;
  view_move: (id: number, up: boolean) => void;
  /** A row of the left panel's list dropped at place `to`. */
  view_move_to: (id: number, to: number) => void;
  task_stop: (id: number) => void;
  /** An export (`crate/src/workbench/exporting.rs`): the log's "Save
   *  again", run in the press's task; the answer to "An export is being
   *  written. Stop it?"; and the storage's room read again as Share's menu
   *  opens. */
  export_save_again: (entry: number) => void;
  export_stop_answer: (stop: boolean) => void;
  export_room: () => void;
  /** The Connections section's Remove of an export's copy, by its name in
   *  the storage (`crate/src/workbench/exporting.rs`, `remove_kept`). */
  remove_kept: (file: string) => void;
  /** Views kept on this device (`crate/src/workbench/keeping.rs`): the
   *  storage's `[key, text]` pairs under Tycho's prefix, as JSON, handed in
   *  after the first frame (`kept.ts`); the keep row's switch; a kept
   *  file's Forget, by its key; "Forget everything"; the notice's "Forget
   *  it"; and what's due written now, as the tab is hidden. Another tab's
   *  write, heard (`kept.ts`, `keptListen`): the key and its text, null
   *  where it was removed; and the notice's "Show that version". */
  kept_list: (json: string) => void;
  kept_heard: (key: string, text: string | null) => void;
  kept_show_held: () => void;
  keep_views: (on: boolean) => void;
  kept_forget: (key: string) => void;
  kept_forget_all: () => void;
  kept_forget_unopened: () => void;
  kept_flush: () => void;
  /** A setting the visitor changed, stored with no switch: the theme
   *  (`light`, `dark`, `system`), the density, or a panel (`left`,
   *  `right`: `open`, `closed`). */
  set_setting: (name: 'theme' | 'density' | 'left' | 'right', value: string) => void;
  /** Every press on an ask names it: the ledger's id (`ask`) and the
   *  bytes it showed (`shown`); a press on an ask that's gone, or whose
   *  bytes changed, does nothing.
   *
   *  The answer to a remote file's step asked before it fetches past the
   *  line (the notice's "Read 318 MB"): run, or stopped as its Stop does. */
  fetch_answer: (ask: number, shown: number, read: boolean) => void;
  /** A press in the ask in the table's place: "Scroll freely" (`view`) or
   *  "This screen". */
  allow_rows: (ask: number, shown: number, view: boolean) => void;
  /** The profile's press on a column's stage asked before it fetches of
   *  a remote file. */
  profile_fetch: (column: string, ask: number, shown: number) => void;
  /** The readout's press on a summary asked before it fetches of a
   *  remote file. */
  summary_fetch: (ask: number, shown: number) => void;
  /** A task's own press in the task list, asked before it fetches. */
  task_allow: (id: number, ask: number, shown: number) => void;
  /** At once, in the press's task: Share's "Copy as SQL", the shown view
   *  as SQL text, or why it can't be written so; null before the first
   *  frame. */
  view_sql: () => { sql: string } | { refused: string } | null;
  /** At once, in the press's task: "Copy context", the view in front's
   *  context for an assistant (with sample rows where `cells`) and the
   *  confirmation's words, said once the clipboard took it; or why not,
   *  with no file open. It sends no query. Null before the first frame. */
  context: (cells: boolean) => { context: { text: string; confirmation: string; unwritten: string } } | { refused: string } | null;
  /** At once, in the press's task: Share's "Copy link", the view in
   *  front's link and what to say once the clipboard takes it or refuses
   *  it; or why the view has none. It sends no query. Null before the
   *  first frame. */
  copy_link: () => { link: { text: string; confirmation: string; unwritten: string } } | { refused: string } | null;
  /** The notice's "Open the view": a view's link offered over the open
   *  file, opened. */
  link_take: () => void;
  /** "Dismiss the link" on the first screen's block, Escape there, or the
   *  offer's ×: the link let go. */
  link_dismiss: () => void;
  /** The clipboard took the context `context` last answered with: a
   *  column written as its number names the columns it listed from now.
   *  Never for a refused copy. */
  context_copied: () => void;
  /** A waiting chip's ×: `sort`, the one chip that waits (a filter's row
   *  has its own Stop, `stop_filter`). */
  stop_chip: (chip: 'sort') => void;
  stop_filter: (line: string) => void;
  /** Find's text as typed: the table's highlight and the count; empty
   *  (find closed) is no find. */
  find: (term: string) => void;
  /** Find's Enter and Next match (`backward`: Shift+Enter, Previous
   *  match). */
  find_step: (backward: boolean) => void;
  /** The columns whose profiles are read, by name: the panel's open
   *  column and the filter editor's; none closes them. */
  profile: (columns: string[]) => void;
  /** A row's values (0-based) for the Row tab; null with no file open, no
   *  such row, or a read that failed. Its nested values' read begins with
   *  it (`row_nested`), the row before's canceled. */
  row: (row: number) => Promise<RowValues | null>;
  /** The Row tab's row no longer wanted: its reads are canceled, one held
   *  for the press unread, and what was read of it let go. */
  row_let_go: () => void;
  /** The tab's row's nested values (the fields marked `whole`), once their
   *  one read is in; null where the tab's row is another by then. */
  row_nested: (rows: string, row: number) => Promise<NestedValues | null>;
  /** The press under a nested value with no tree: its `bytes` allowed and
   *  read, or with none tried again; the values then. */
  row_nested_read: (rows: string, row: number, bytes?: number) => Promise<NestedValues | null>;
  /** A level of column `column`'s tree at `path` (`NestedStep[]` as JSON):
   *  its first lines, or the next after the `have` the page has; null with
   *  no such level. */
  nested_level: (rows: string, row: number, column: number, path: string, have: number) => Promise<NestedLevel | null>;
  /** A long text in column `column`'s tree, at `path` as `nested_level`'s. */
  nested_text: (rows: string, row: number, column: number, path: string) => Promise<NestedText | null>;
  /** A column's menu's Fit: column `column` (its index) fitted to its
   *  values, as a double-click on its header's edge fits it. */
  fit: (column: number) => void;
  /** The shown pivot's shade: its cells filled by their size, or not.
   *  An entry in the log, which `undo` takes back; nothing in a view
   *  that isn't a pivot's. */
  set_shade: (on: boolean) => void;
  /** A cell's menu's Copy: the table's selection, as Cmd/Ctrl+C copies
   *  it. Run in the press's own task, so the clipboard still counts it as
   *  the press's gesture: never queue it. */
  copy: () => void;
  /** The Row tab's copies: column `column`'s whole value (its index), a
   *  nested one as JSON where it has a tree (waited for while it reads),
   *  else the text its field shows; or with none the whole row, a line of names and a line of values, of
   *  row `row` of the rows named `rows` (`RowValues.rows`); null with no
   *  such row or column, or rows changed since. */
  row_text: (rows: string, row: number, column?: number) => Promise<string | null>;
  /** A grouped view's row `row` (of the press's `rows`) as its cell
   *  menu's "Show rows", pressed on column `column` (its index): the
   *  `rows` command a click runs and its words, a pivot's spread cell its
   *  own; null in a view of rows, or rows changed since the press
   *  (`crate/src/group.rs`, `CellRows`). */
  group_rows: (rows: string, row: number, column: number) => Promise<CellRows | null>;
  /** The Row tab's Previous and Next row: the table's selection made cell
   *  `row` of column `column` (its index), scrolled into view. */
  select: (row: number, column: number) => void;
  /** Moves the one selected cell into view, if it's out of it. */
  show_active: () => void;
  /** A cell menu's "Focus row in panel": cell `row` of column `column` (its
   *  index) selected alone, then an `open` press for it, sent after the
   *  frame that carries the selection; refused in the notice where the
   *  press's `rows` changed since. */
  open_row: (rows: string, row: number, column: number) => void;
  /** "Keep rows with this value" (`keep`) or "Leave out rows with this
   *  value": row `row`'s whole value of column `column` (its index) read
   *  and filtered on, all in the crate, as a click's command; refused in
   *  the notice where `rows` (the press's, or `RowValues.rows`) changed
   *  since. */
  keep_value: (rows: string, row: number, column: number, keep: boolean) => void;
}

let app: App | null = null;
const queued: ((app: App) => void)[] = [];

function call(run: (app: App) => void): void {
  if (app) run(app);
  else queued.push(run);
}

/** The app's calls, or null before the first frame: `complete` answers at
 *  once, so it isn't queued. */
export const appNow = (): App | null => app;

/** What each command sent said, by the number its answer carries
 *  (`Answer.ask`): the kept last answer names its command
 *  (`bar.tsx`'s `LastAnswer`). The last few alone. */
const sent = new Map<number, { text: string; source: 'typed' | 'pasted' | 'click' }>();
const SENT_KEPT = 16;

/**
 * Every command the page sends goes through here, the one way an action
 * reaches the app: the bar's Enter, the first screen's before React, a
 * menu's click, the group editor's Pivot, and `?bench`'s probe. Each is
 * the app's `command` (or `pivot`, which is `command` with the editor's
 * switch), so the grammar reads every one (`.claude/rules/tycho/command.md`,
 * "One path"; `web/scripts/page-rules.ts` fails on a call elsewhere).
 */
export function sendCommand(app: App, text: string, source: 'typed' | 'pasted' | 'click', shade?: boolean): number {
  const ask = shade === undefined ? app.command(text, source) : app.pivot(text, shade);
  sent.set(ask, { text, source });
  for (const old of sent.keys()) if (sent.size > SENT_KEPT) sent.delete(old);
  return ask;
}

/** Command `ask`, its text as it was sent and where from; null for none
 *  (0) or one long gone. */
export const commandOf = (ask: number): { text: string; source: 'typed' | 'pasted' | 'click' } | null => sent.get(ask) ?? null;

/** The columns whose profiles are read (`App.profile`), queued until the
 *  first frame. */
export function askProfiles(columns: string[]): void {
  call((app) => app.profile(columns));
}

/** The column whose profile is open in the column list, by name, and the
 *  file it was opened in (its log's first entry): one at a time, kept
 *  while the list is closed, and closed by another file. `focus`: its row
 *  takes focus once drawn ("Show its profile", Escape in it). */
export interface OpenProfile {
  column: string;
  file: number;
  focus: boolean;
  /** Counts the asks, so a row already drawn hears one. */
  seq: number;
}
let openProfile: OpenProfile | null = null;
let profileAsks = 0;
const profileListeners = new Set<() => void>();
export const getOpenProfile = (): OpenProfile | null => openProfile;
export function subscribeOpenProfile(listener: () => void): () => void {
  profileListeners.add(listener);
  return () => profileListeners.delete(listener);
}
export function setOpenProfile(column: string | null, file: number, focus = false): void {
  openProfile = column === null ? null : { column, file, focus, seq: ++profileAsks };
  for (const listener of profileListeners) listener();
}
/** The focus ask taken by the row that drew it. */
export function takeProfileFocus(): void {
  if (openProfile) openProfile = { ...openProfile, focus: false };
}

/** Which asks for profiles are in, by who asks (each drawn column list's
 *  open profile; the filter editor's comes with its preview): their union is
 *  `App.profile`'s, sent only when it changes. */
const profileAskers = new Map<string, string>();
let profilesAsked = '';
export function askProfileFor(who: string, column: string | null): void {
  if (column === null) profileAskers.delete(who);
  else profileAskers.set(who, column);
  const columns = [...new Set(profileAskers.values())];
  const key = JSON.stringify(columns);
  if (key === profilesAsked) return;
  profilesAsked = key;
  askProfiles(columns);
}

/** "Show its profile", from a column's menu: the column list opened (at a
 *  phone, the panels' sheet on Columns) with its profile open and focus on
 *  its row. */
export function showProfile(column: string, file: number, phone: boolean): void {
  setOpenProfile(column, file, true);
  if (phone) {
    setSheetTab('columns');
    setLogOpen(true);
  } else setColumnsOpen(true);
}

/** The first frame is up: the calls made before it run now. Not sooner,
 *  though the wasm is in before it: a press on the sample's row would
 *  start its download before first paint (rule 2). */
export function connectApp(given: App): void {
  app = given;
  for (const run of queued.splice(0)) run(given);
}

/** The page's root: read when used, since the prerender imports this file
 *  (through `bar.tsx`) where there's no document. */
const root = (): HTMLElement => document.documentElement;
export const isDark = (): boolean => root().dataset.theme === 'dark';
/** The page was served in its remote state, where a file from a URL opens:
 *  the server marks the page (`data-remote` on the root), since the page
 *  can't read the switch's cookie. */
export const isRemote = (): boolean => root().hasAttribute('data-remote');

/** The file dialog's input. It stays in the page: Safari fires `change`
 *  only for inputs in the document. `accept` is a hint for the dialog's
 *  filter, not a check: the app's sniff decides. */
function fileInput(): HTMLInputElement {
  const input = document.createElement('input');
  input.type = 'file';
  input.accept = '.parquet,.parq,.pq,.xlsx,.xlsm,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,.csv,.tsv,.jsonl,.ndjson,.json,text/csv,text/tab-separated-values,application/x-ndjson,application/jsonl,application/x-jsonlines,application/json,.gz,application/gzip,application/x-gzip';
  input.hidden = true;
  input.addEventListener('change', () => {
    if (input.files) chosen(input.files, 'pick');
    // So picking the same file again still fires `change`.
    input.value = '';
  });
  document.body.append(input);
  return input;
}

/** A drop's or the dialog's files: the first opens, and the app says so if
 *  there were more. */
function chosen(files: FileList, from: 'drop' | 'pick'): void {
  // Read now: the dialog's list is emptied in place when its input is
  // cleared, before a queued call runs.
  const [file, at, more] = [files[0], performance.now(), files.length - 1];
  if (file) call((app) => app.open_file(file, at, more, from));
}

/** While an export is being written, the bar's "Choose a file" and the
 *  sample ask first, in their own row ("An export is being written. Stop
 *  it?", `bar.tsx`): the first press asks, a second opens, and the file
 *  that opens stops the export. A file dropped on the page is asked about
 *  in the crate. */
let openAsked: 'pick' | 'sample' | null = null;
const openAskListeners = new Set<() => void>();
export const getOpenAsked = (): 'pick' | 'sample' | null => openAsked;
export function subscribeOpenAsked(listener: () => void): () => void {
  openAskListeners.add(listener);
  return () => openAskListeners.delete(listener);
}
function setOpenAsked(action: 'pick' | 'sample' | null): void {
  if (openAsked === action) return;
  openAsked = action;
  for (const listener of openAskListeners) listener();
}
/** Whether `action`'s press only asks: an export is written, and this row
 *  hasn't asked yet. */
function asksFirst(action: 'pick' | 'sample'): boolean {
  const asks = getState().export.writing.length > 0 && openAsked !== action;
  setOpenAsked(asks ? action : null);
  return asks;
}

/** React's chunk asked for again (`main.ts`, `loadReact`). */
let retryLoad: (() => void) | null = null;
export function onRetryLoad(load: () => void): void {
  retryLoad = load;
}
/** Retry pressed while the engine still loaded: its failure can land after
 *  the press, since the network's cut fails each load in its own time. */
let retryWaits = false;
/** The engine started again where it failed, or once, if the load under
 *  way fails: the press asked for the page whole. */
function retryEngine(): void {
  if (getState().engine.retry) return call((app) => app.retry_engine());
  if (retryWaits || getState().engine.state !== 'loading') return;
  retryWaits = true;
  const stop = subscribe(() => {
    const { state, retry } = getState().engine;
    if (state === 'loading') return;
    stop();
    retryWaits = false;
    if (retry) call((app) => app.retry_engine());
  });
}

const ACTIONS: Record<string, () => void> = {
  // A row pressed in the bar closes it and gives the table the keys: the
  // table's input stays across files, so they're there when the next one
  // opens (or the dialog is canceled).
  pick: () => {
    if (asksFirst('pick')) return;
    closeBar('table');
    (input ??= fileInput()).click();
  },
  sample: () => {
    if (asksFirst('sample')) return;
    closeBar('table');
    const at = performance.now();
    call((app) => app.open_sample(at));
  },
  retry: () => call((app) => app.retry_engine()),
  // The page didn't finish loading (`data-unloaded`): React's chunk asked
  // for again, and the engine started again if it failed too, or fails yet.
  'retry-load': () => {
    retryLoad?.();
    retryEngine();
  },
  // When DuckDB stops (`crate/src/recovery.rs`): the offer's two presses,
  // the Engine tab's restart once confirmed, and rows that couldn't be
  // built again.
  'read-again': () => call((app) => app.read_again()),
  'close-file': () => call((app) => app.close_file()),
  'restart-engine': () => call((app) => app.restart_engine()),
  'try-again': () => call((app) => app.try_again()),
  'open-now': () => call((app) => app.open_now()),
  'cancel-open': () => call((app) => app.cancel_open()),
  'ask-dismiss': () => call((app) => app.ask_dismiss(true)),
  // A view's link on the first screen: "Dismiss the link" (Link 1).
  'link-dismiss': () => dismissLink(),
  // The URL row: the box's input is where an address goes; one there
  // already is what Enter sends, before React and after.
  url: () => {
    closeBar('none');
    const input = firstInput();
    input?.focus({ preventScroll: true });
    if (input && isAddress(input.value)) input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  },
  'stop-read': () => call((app) => app.stop_read()),
  'read-whole': () => call((app) => app.read_whole()),
  log: () => setLogOpen(!logOpen),
  connections: () => openConnections(),
  columns: () => setColumnsOpen(!columnsOpen),
  theme: () => {
    followSystem = false;
    setTheme(!isDark());
    call((app) => app.set_setting('theme', isDark() ? 'dark' : 'light'));
  },
};
let input: HTMLInputElement | null = null;

/** The theme follows the system until the visitor picks one, or until a
 *  stored one is read after the first frame (`applySettings`). */
let followSystem = true;
function setTheme(dark: boolean): void {
  root().dataset.theme = dark ? 'dark' : 'light';
  call((app) => app.set_theme(dark));
}

/** The first screen's box: the command bar with no file open
 *  (`bar.tsx`). Its input holds focus; its rows are its list's. */
const firstInput = (): HTMLInputElement | null => document.querySelector('#first [role=combobox]');
const firstRows = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('#first [role=option]')];

/** React owns the first screen's box once it hydrates (`hydrate.tsx`):
 *  Base UI moves its highlight and takes its arrows and Enter. */
let reactOwns = false;
export function handOver(): void {
  // Base UI draws its own highlight; the one set here would stay.
  for (const row of firstRows()) row.removeAttribute('data-highlighted');
}
/** The box is React's once it's drawn (`bar.tsx`), not as hydration
 *  starts: a key between the two has no handler but this file's. */
export function boxHydrated(): void {
  reactOwns = true;
  handOver();
}

/** The first box's last command: its answer is the one the first screen
 *  shows, in its line's place (Start 3), until the box's text changes.
 *  Sent before React by `firstKeys`, after it by the box (`bar.tsx`). */
let firstAsk: number | null = null;
const firstAskListeners = new Set<() => void>();
export const getFirstAsk = (): number | null => firstAsk;
export function subscribeFirstAsk(listener: () => void): () => void {
  firstAskListeners.add(listener);
  return () => firstAskListeners.delete(listener);
}
export function setFirstAsk(ask: number | null): void {
  if (ask === firstAsk) return;
  firstAsk = ask;
  for (const listener of firstAskListeners) listener();
}
/** The first box's text came from a paste, not keys (before React). */
let firstPasted = false;

/** "Open the file": a link's address on the page in its remote state, or
 *  an address typed over a file still shown. */
export const openLinked = (): void => call((app) => app.ask_open());
/** The notice's × while an address opened over the file shown is asked of
 *  its host: the address given up, the file kept. */
export const cancelOpen = (): void => call((app) => app.cancel_open());
/** The notice's "Forget it": the kept views this file doesn't fit,
 *  forgotten (`crate/src/workbench/keeping.rs`). */
export const forgetUnopened = (): void => call((app) => app.kept_forget_unopened());
/** The notice's "Show that version": the view shown takes another tab's
 *  change to it. */
export const showHeld = (): void => call((app) => app.kept_show_held());
/** The keep row's switch (Views 6): on keeps the open file's views, off
 *  forgets them, the views open for the session. */
export const keepViews = (on: boolean): void => call((app) => app.keep_views(on));
/** A kept file's Forget (the first screen's row, once asked; the
 *  Connections section's row): only a key the app listed. */
export const keptForget = (key: string): void => call((app) => app.kept_forget(key));
/** The Connections section's "Forget everything", once asked. */
export const keptForgetAll = (): void => call((app) => app.kept_forget_all());
/** The notice's "Open the view": a view's link offered over the open file
 *  (`crate/src/workbench/linking.rs`). */
export const takeLink = (): void => call((app) => app.link_take());
/** "Dismiss the link", Escape on its block, or the offer's ×: the link let
 *  go; the page takes the view out of its address once the frame holds
 *  no link (`address.ts`, `linked`). */
export const dismissLink = (): void => call((app) => app.link_dismiss());

/** The page's address after its `#` and the tab's note, and the one
 *  pending allow (`address.ts`), over the page's own `location`, `history`,
 *  and `sessionStorage`. Made at `bindFrame`: nothing touches the page as
 *  the module loads. */
let address: Address | null = null;
function makeAddress(): Address {
  const strip = () => `${location.pathname}${location.search}`;
  return new Address({
    place: {
      hash: () => location.hash,
      replace: (hash) => history.replaceState(history.state, '', `${strip()}${hash}`),
    },
    note: () => {
      try {
        return sessionStorage;
      } catch {
        return null;
      }
    },
    remote: isRemote,
    // The switch's form (`worker/src/switch.ts`), a `POST`, never a
    // `fetch`; the browser carries the `#` through the Worker's redirect,
    // and the Worker never sees it.
    post: (action) => {
      const form = document.createElement('form');
      form.method = 'post';
      form.action = action;
      form.hidden = true;
      document.body.append(form);
      form.submit();
    },
    clock: {
      every: (ms, run) => {
        const id = setInterval(run, ms);
        return () => clearInterval(id);
      },
      now: () => performance.now(),
    },
  });
}

/** The page's own address after its `#`, on load or as a link changes it:
 *  asked about, or opened on the page in its remote state when this tab
 *  opened it (its note). Nothing is asked of the file's host here. Sent
 *  with the first frame, as every call is. */
function openFromAddress(changed: boolean): void {
  const arrival = address?.arrived(changed);
  if (!arrival) return;
  const at = performance.now();
  call((app) => app.open_url(arrival.fragment, at, arrival.noted, arrival.footer));
}

/** The pending allow and why the last one ended unallowed, for the ask. */
export const getAllowing = (): string | null => address?.allowing() ?? null;
export const getAllowGivenUp = (): GaveUp | null => address?.givenUp() ?? null;
export const subscribeAddress = (listener: () => void): (() => void) => address?.subscribe(listener) ?? (() => {});

/** "Turn off" in the globe's menu: the switch's other form, the address
 *  off the page's own first, so the strict page doesn't open on an ask
 *  for it. */
export function turnOff(): void {
  address?.turnOff();
}

/** The ask's "Not now", or Escape in it: a pending allow taken back, and
 *  a link's address (`fragment`) let go, the page's own back to the open
 *  file's, so a reload asks nothing. `turnedDown` false: the ask let go
 *  as the first box's text is edited, nothing said of it. */
export function dismissAsk(fragment?: string, turnedDown = true): void {
  address?.dismiss(fragment);
  call((app) => app.ask_dismiss(turnedDown));
}

/** "Allow, and open the file": the tab's note says this tab asked for it,
 *  so the remote page opens it at once rather than asking again. */
export function allowRemote(fragment: string): void {
  address?.allow(fragment);
}

/** Allow, with an export being written, once its question is answered
 *  (`ask.tsx`): each export stopped, and the switch's form posted once
 *  none is left, so the page's prompt on leaving never meets the reload.
 *  One pending; taken back by "Not now", the ask leaving, DuckDB stopping
 *  meanwhile, or a wait (`address.ts`). */
/** Whether an export still holds the page, which Allow's reload would
 *  cut short: one being written, one stopping, or a save past DuckDB (the
 *  leaving prompt's flag). With none stoppable, Allow still waits for it
 *  (`stopExportsAndAllow`), asking nothing. */
export function exportHoldsThePage(): boolean {
  const state = getState();
  return state.export.writing.length > 0 || state.tasks.some((task) => task.kind === 'export' && task.stopping) || leavingPrompts();
}

export function stopExportsAndAllow(fragment: string): void {
  if (address?.allowing()) return;
  for (const task of getState().tasks) if (task.kind === 'export' && task.stoppable && !task.stopping) stopTask(task.id);
  // A stopped export leaves the frame's list at once, and the prompt only
  // once DuckDB answers its stop: the prompt's own flag is waited for. A
  // stop is waited on within a limit; a save past DuckDB, which holds the
  // prompt and no stop ends (`export.writing` and its task's `stoppable`
  // leave it out, and its row may be gone with its file), without one.
  address?.allowWhen(fragment, () => {
    const state = getState();
    if (state.engine.state === 'stopped' || state.engine.state === 'failed') return 'stopped';
    if (state.export.writing.length > 0 || state.tasks.some((task) => task.kind === 'export' && task.stopping)) return 'wait';
    return leavingPrompts() ? 'saving' : 'go';
  });
}

function highlight(rows: HTMLElement[], index: number): void {
  rows.forEach((row, i) => row.toggleAttribute('data-highlighted', i === index));
}

/** The first screen's box before React: its arrows, Enter (a line typed
 *  or pasted sent as the box sends it after React, `docs/DECISIONS.md`,
 *  "Scope", 2026-12-10, "What the first screen's input takes"; with none,
 *  the row highlighted), and always, while
 *  its input is empty, a row's letter (`docs/DECISIONS.md`, "Scope",
 *  2026-11-24: with no file there's nothing for a command to act on, so
 *  the letters cost nothing). */
function firstKeys(input: HTMLInputElement, event: KeyboardEvent): void {
  const rows = firstRows();
  // A key that starts an IME's composition is the IME's, never a row's.
  if (event.isComposing || event.keyCode === 229) return;
  if (input.value === '' && !event.metaKey && !event.ctrlKey && !event.altKey) {
    const row = rows.find((row) => row.dataset.key === event.key.toUpperCase());
    if (row) {
      event.preventDefault();
      row.click();
      return;
    }
  }
  if (reactOwns) return;
  const at = rows.findIndex((row) => row.hasAttribute('data-highlighted'));
  const text = input.value;
  if (event.key === 'ArrowDown') highlight(rows, (at + 1) % rows.length);
  else if (event.key === 'ArrowUp') highlight(rows, (at - 1 + rows.length) % rows.length);
  // A line typed or pasted is answered as after React (an address, or
  // the first box's line); with none, Enter runs the highlighted row.
  else if (event.key === 'Enter' && text.trim() !== '') {
    const source = firstPasted ? 'pasted' : 'typed';
    call((app) => setFirstAsk(sendCommand(app, text, source)));
  } else if (event.key === 'Enter') rows[Math.max(at, 0)]?.click();
  else return;
  event.preventDefault();
}

/** The command bar in the top bar, open or closed (`bar.tsx` draws it):
 *  Cmd/Ctrl+K opens it from anywhere; closing it puts focus back where it
 *  came from, and a command that ran puts it on the table. */
let barOpen = false;
let barReturn: HTMLElement | null = null;
const barListeners = new Set<() => void>();
export const isBarOpen = (): boolean => barOpen;
export function subscribeBar(listener: () => void): () => void {
  barListeners.add(listener);
  return () => barListeners.delete(listener);
}
/** The text the bar opens on, taken by its box as it's drawn, or at once
 *  by the box already open (`subscribeBarSeed`): a control that asks for
 *  the rest of a command (`group `) opens it with its verb. */
let barSeed = '';
const seedListeners = new Set<() => void>();
export function takeBarSeed(): string {
  const seed = barSeed;
  barSeed = '';
  return seed;
}
export function subscribeBarSeed(listener: () => void): () => void {
  seedListeners.add(listener);
  return () => seedListeners.delete(listener);
}
/** The bar opened on `text`, its caret at the end, in place of what it
 *  held if it's open. */
export function openBarWith(text: string): void {
  barSeed = text;
  if (barOpen) for (const listener of seedListeners) listener();
  openBar();
}
export function openBar(): void {
  if (barOpen) {
    document.querySelector<HTMLInputElement>('#command-bar [role=combobox]')?.focus();
    return;
  }
  const active = document.activeElement;
  barReturn = active instanceof HTMLElement && active !== document.body ? active : null;
  barOpen = true;
  for (const listener of barListeners) listener();
}
/** `back` where it was opened from (the table if that's gone), `table`
 *  after a command ran, `none` when focus has already gone elsewhere (a
 *  press outside, a Tab away). */
export function closeBar(to: 'back' | 'table' | 'none'): void {
  barSeed = '';
  setOpenAsked(null);
  if (!barOpen) return;
  barOpen = false;
  for (const listener of barListeners) listener();
  const back = to === 'back' && barReturn?.isConnected ? barReturn : canvasKeys();
  barReturn = null;
  if (to !== 'none') back?.focus({ preventScroll: true });
}

/** The right panel, its Log tab (`log.tsx` draws it): closed until the
 *  stored settings are read after the first frame (`applySettings`: open
 *  on a first visit, at a wide page), then as the top bar's button leaves
 *  it, across files. What CSS lays
 *  out rides on the root's `data-log` (the table's slot gives it a column). */
let logOpen = false;
const logListeners = new Set<() => void>();
export const isLogOpen = (): boolean => logOpen;
export function subscribeLog(listener: () => void): () => void {
  logListeners.add(listener);
  return () => logListeners.delete(listener);
}
export function setLogOpen(open: boolean, keep = true): void {
  if (open === logOpen) return;
  logOpen = open;
  root().toggleAttribute('data-log', open);
  if (keep) keepPanel('right', open);
  for (const listener of logListeners) listener();
}

/** The left panel, its column list (`columns.tsx` draws it): as the right
 *  panel, closed until the stored settings are read, open on a first
 *  visit at a wide page, then as its button leaves it, across files. A column
 *  of the page's grid beside the table, as the right panel is (the root's
 *  `data-columns`); at a phone the list is the panels' sheet's Columns tab. */
let columnsOpen = false;
const columnsListeners = new Set<() => void>();
export const isColumnsOpen = (): boolean => columnsOpen;
export function subscribeColumns(listener: () => void): () => void {
  columnsListeners.add(listener);
  return () => columnsListeners.delete(listener);
}
export function setColumnsOpen(open: boolean, keep = true): void {
  if (open === columnsOpen) return;
  columnsOpen = open;
  root().toggleAttribute('data-columns', open);
  if (keep) keepPanel('left', open);
  for (const listener of columnsListeners) listener();
}

/** A panel opened or closed, kept as the page's setting at a wide page; a
 *  phone ignores the panels (`docs/DECISIONS.md`, "Scope", 2026-12-19,
 *  "The page's settings are kept without the switch…"). */
function keepPanel(side: 'left' | 'right', open: boolean): void {
  if (matchMedia(PHONE).matches) return;
  call((app) => app.set_setting(side, open ? 'open' : 'closed'));
}

/** The phone's sheet's tab: Columns first, as Phone 2 draws it, then kept
 *  where it was left across openings. */
export type SheetTab = 'columns' | 'row' | 'log' | 'engine';
let sheetTab: SheetTab = 'columns';
const sheetListeners = new Set<() => void>();
export const getSheetTab = (): SheetTab => sheetTab;
export function subscribeSheetTab(listener: () => void): () => void {
  sheetListeners.add(listener);
  return () => sheetListeners.delete(listener);
}
export function setSheetTab(tab: SheetTab): void {
  if (tab === sheetTab) return;
  sheetTab = tab;
  for (const listener of sheetListeners) listener();
}

/** The table's density: one setting for the page, every view and file,
 *  kept as the page's setting (`docs/DECISIONS.md`, "Scope", 2026-12-08,
 *  and 2026-12-19, "The page's settings are kept without the switch…").
 *  The app is sent Comfortable while the page is a phone's width
 *  (`max-sm`, as the status bar's), and the setting again above it. */
export type Density = 'comfortable' | 'compact';
let density: Density = 'comfortable';
const densityListeners = new Set<() => void>();
const PHONE = '(width < 40rem)';
export const getDensity = (): Density => density;
export function subscribeDensity(listener: () => void): () => void {
  densityListeners.add(listener);
  return () => densityListeners.delete(listener);
}
export function setDensity(next: Density): void {
  if (next === density) return;
  density = next;
  sendDensity();
  call((app) => app.set_setting('density', next));
  for (const listener of densityListeners) listener();
}
/**
 * The page's settings as stored, applied once as the app hands them in,
 * right after the first frame and before any file can open, so no table
 * is drawn at the old density and no panel opens over a table already
 * shown; nothing is stored again. The theme only while it still follows
 * the system (a press before them wins); the density and the panels not at
 * a phone, which ignores them. The first screen has no panel, so opening
 * them there moves nothing.
 */
let settingsApplied = false;
function applySettings(settings: SettingsView): void {
  settingsApplied = true;
  if (settings.theme && followSystem) {
    followSystem = false;
    if ((settings.theme === 'dark') !== isDark()) setTheme(settings.theme === 'dark');
  }
  if (matchMedia(PHONE).matches) return;
  if (settings.density !== density) {
    density = settings.density;
    sendDensity();
    for (const listener of densityListeners) listener();
  }
  setColumnsOpen(settings.left, false);
  setLogOpen(settings.right, false);
}

function sendDensity(): void {
  const drawn = matchMedia(PHONE).matches ? 'comfortable' : density;
  call((app) => app.set_density(drawn));
}

/** The right panel's tab at a wide page: Log first, then kept where it
 *  was left. */
export type PanelTab = 'log' | 'row' | 'engine';
let panelTab: PanelTab = 'log';
const panelListeners = new Set<() => void>();
export const getPanelTab = (): PanelTab => panelTab;
export function subscribePanelTab(listener: () => void): () => void {
  panelListeners.add(listener);
  return () => panelListeners.delete(listener);
}
export function setPanelTab(tab: PanelTab): void {
  if (tab === panelTab) return;
  panelTab = tab;
  for (const listener of panelListeners) listener();
}

/** Where the Row tab puts focus once its row is drawn: the field of
 *  `column` (its index) in row `row`, asked by every way to the row but the
 *  double press, which leaves focus on the table (`docs/DECISIONS.md`,
 *  "Scope", 2026-11-25). Taken once. */
let rowFocus: { row: number; column: number } | null = null;
/** Counts the asks, so the Row tab hears one for a row it already shows. */
let rowFocusAsks = 0;
const rowFocusListeners = new Set<() => void>();
export const getRowFocusAsks = (): number => rowFocusAsks;
export function subscribeRowFocus(listener: () => void): () => void {
  rowFocusListeners.add(listener);
  return () => rowFocusListeners.delete(listener);
}
export function takeRowFocus(row: number): number | null {
  if (!rowFocus || rowFocus.row !== row) return null;
  const { column } = rowFocus;
  rowFocus = null;
  return column;
}

/** An ask for focus at another row than `row` is dropped: the selection
 *  moved on before its row was drawn. */
export function dropRowFocus(row: number): void {
  if (rowFocus && rowFocus.row !== row) rowFocus = null;
}

/** The Row tab opened, the right panel with it (at a phone, the sheet on
 *  its Row tab), showing the active cell's row; with `focus` (Enter), focus
 *  goes to that cell's field once it's drawn. Only the shown one turns: the
 *  other keeps the tab it was left on (the sheet's Columns first). */
export function openRow(focus: { row: number; column: number } | null, phone: boolean): void {
  if (!phone && !logOpen) showActiveAfterResize();
  rowFocus = focus;
  if (focus) {
    rowFocusAsks++;
    for (const listener of rowFocusListeners) listener();
  }
  if (phone) setSheetTab('row');
  else setPanelTab('row');
  setLogOpen(true);
}

/** The active cell brought back into view once the canvas is narrower: the
 *  panel about to open takes the table's right end. An observer hears its
 *  first size after GPUI's own, made before it, has drawn the table at that
 *  size. */
function showActiveAfterResize(): void {
  const canvas = document.querySelector('#table-slot > canvas');
  if (!canvas) return;
  const observer = new ResizeObserver(() => {
    observer.disconnect();
    call((app) => app.show_active());
  });
  observer.observe(canvas);
}

/** DuckDB's memory read again (`App.holds_read`): the Engine tab asks as
 *  it's shown, since nothing reads it on a timer. */
export function readHolds(): void {
  call((app) => app.holds_read());
}

/** The Engine tab opened, the right panel with it (at a phone, the sheet
 *  on it): the views list's memory total and the notice's "What it holds". */
export function openEngine(): void {
  readHolds();
  if (matchMedia('(width < 40rem)').matches) setSheetTab('engine');
  else setPanelTab('engine');
  setLogOpen(true);
}

/** The Engine tab opened on "Restart DuckDB"'s ask: the notice's press
 *  where nothing built can be kept until then. The ask says what a restart
 *  costs, which differs by the file, so the press never restarts by itself.
 *  It waits until the tab draws it (`engine.tsx`), which takes it once. */
let restartAsked = false;
let restartAsks = 0;
const restartListeners = new Set<() => void>();
export const getRestartAsks = (): number => restartAsks;
export function subscribeRestart(listener: () => void): () => void {
  restartListeners.add(listener);
  return () => restartListeners.delete(listener);
}
export function takeRestartAsk(): boolean {
  const asked = restartAsked;
  restartAsked = false;
  return asked;
}
export function openRestart(): void {
  restartAsked = true;
  restartAsks++;
  for (const listener of restartListeners) listener();
  openEngine();
}

/** The Engine tab opened at its Connections section: the status bar's
 *  "Local only" and the phone's file head (Trust 1, 8, and 9). The ask
 *  waits until the section is drawn in a shown tab, which takes it once
 *  (`takeConnectionsAsk`), scrolls to itself, and takes focus
 *  (`connections.tsx`); the tab may mount after the press. */
let connectionsAsked = false;
let connectionsAsks = 0;
const connectionsListeners = new Set<() => void>();
export const getConnectionsAsks = (): number => connectionsAsks;
export function subscribeConnections(listener: () => void): () => void {
  connectionsListeners.add(listener);
  return () => connectionsListeners.delete(listener);
}
export function takeConnectionsAsk(): boolean {
  const asked = connectionsAsked;
  connectionsAsked = false;
  return asked;
}
export function openConnections(): void {
  connectionsAsked = true;
  connectionsAsks++;
  for (const listener of connectionsListeners) listener();
  openEngine();
}

/** A row's values for the Row tab (`App.row`). */
export function rowValues(row: number): Promise<RowValues | null> {
  return new Promise((resolve) => call((app) => app.row(row).then(resolve, () => resolve(null))));
}

/** That row's nested values, once read whole (`App.row_nested`). */
export function rowNested(rows: string, row: number): Promise<NestedValues | null> {
  return new Promise((resolve) => call((app) => app.row_nested(rows, row).then(resolve, () => resolve(null))));
}

/** The press under a nested value with no tree (`App.row_nested_read`). */
export function readNested(rows: string, row: number, bytes: number | undefined): Promise<NestedValues | null> {
  return new Promise((resolve) => call((app) => app.row_nested_read(rows, row, bytes).then(resolve, () => resolve(null))));
}

/** A level of a nested value's tree, or its lines after `have`
 *  (`App.nested_level`). */
export function nestedLevel(rows: string, row: number, column: number, path: NestedStep[], have: number): Promise<NestedLevel | null> {
  return new Promise((resolve) => call((app) => app.nested_level(rows, row, column, JSON.stringify(path), have).then(resolve, () => resolve(null))));
}

/** A long text in a tree, past its line's start (`App.nested_text`). */
export function nestedText(rows: string, row: number, column: number, path: NestedStep[]): Promise<NestedText | null> {
  return new Promise((resolve) => call((app) => app.nested_text(rows, row, column, JSON.stringify(path)).then(resolve, () => resolve(null))));
}

/** The Row tab's read no longer wanted (`App.row_let_go`). */
export function letGoRow(): void {
  call((app) => app.row_let_go());
}

/** A grouped view's cell as its "Show rows" (`App.group_rows`). */
export function groupRows(rows: string, row: number, column: number): Promise<CellRows | null> {
  return new Promise((resolve) => call((app) => app.group_rows(rows, row, column).then(resolve, () => resolve(null))));
}

/** The shown pivot's shade, its toolbar's switch (`App.set_shade`). */
export function setShade(on: boolean): void {
  call((app) => app.set_shade(on));
}

/** The Row tab's Previous and Next row. */
export function selectCell(row: number, column: number): void {
  call((app) => app.select(row, column));
}

/** A cell menu's "Focus row in panel": the app selects the cell, then
 *  presses `open` for it, which opens its row (`menus.tsx`). */
export function focusRow(rows: string, row: number, column: number): void {
  call((app) => app.open_row(rows, row, column));
}

/** Keep the rows with row `row`'s value of `column`, or leave them out
 *  (`App.keep_value`): the value read whole and its filter written by the
 *  crate, `rows` naming what `row` counts. */
export function keepValue(rows: string, row: number, column: number, keep: boolean): void {
  call((app) => app.keep_value(rows, row, column, keep));
}

/** A Row tab's copy, column `column`'s value or the whole row (null):
 *  the clipboard's write opened at once, in the press's task, so it still
 *  counts as the press's gesture, and handed the text when the app has it
 *  (as the table's copies are, `tall_table_bridge::clipboard`); `known` is
 *  the text when the tab holds it whole, written at once where a browser
 *  has no ClipboardItem. Resolves true once the browser wrote it. */
export function copyRowText(rows: string, row: number, column: number | null, known: string | null = null): Promise<boolean> {
  const clipboard = typeof navigator !== 'undefined' ? navigator.clipboard : undefined;
  if (!clipboard) return Promise.resolve(false);
  // Without ClipboardItem a write must start in the press's task, so it
  // writes the text the tab already holds whole, if it does.
  if (typeof ClipboardItem === 'undefined' || !clipboard.write) {
    if (known !== null) return clipboard.writeText(known).then(() => true, () => false);
  }
  const text = app ? app.row_text(rows, row, column ?? undefined) : Promise.resolve(null);
  if (typeof ClipboardItem !== 'undefined' && clipboard.write) {
    const blob = text.then((text) => {
      if (text === null) throw new Error('No such value');
      return new Blob([text], { type: 'text/plain' });
    });
    return clipboard.write([new ClipboardItem({ 'text/plain': blob })]).then(
      () => true,
      () => false,
    );
  }
  // A browser may refuse a write this long after the press.
  return text.then((text) => (text === null ? false : clipboard.writeText(text).then(() => true, () => false)));
}

/** The last copy of a field's value made from its menu, said on the
 *  field's own Copy button (its check or its x), since the menu has
 *  closed by the time the browser answers. */
export interface FieldCopy {
  row: number;
  column: number;
  ok: boolean;
  /** Counts the copies, so the same field copied twice is said twice. */
  seq: number;
}
let fieldCopy: FieldCopy | null = null;
let fieldCopies = 0;
const fieldCopyListeners = new Set<() => void>();
export const getFieldCopy = (): FieldCopy | null => fieldCopy;
export function subscribeFieldCopy(listener: () => void): () => void {
  fieldCopyListeners.add(listener);
  return () => fieldCopyListeners.delete(listener);
}

/** A field's menu's Copy: `copyRowText` with the text the tab holds whole
 *  (`known`), its outcome said on the field's button. */
export function copyField(rows: string, row: number, column: number, known: string | null): void {
  void copyRowText(rows, row, column, known).then((ok) => {
    fieldCopy = { row, column, ok, seq: ++fieldCopies };
    for (const listener of fieldCopyListeners) listener();
  });
}

/** A menu's or the column list's command (`hide mag`, `pin "launch
 *  date"`): a click's, logged as one. A refusal is said in the frame's
 *  line, since no bar is open to answer it. */
export function act(line: string): void {
  call((app) => sendCommand(app, line, 'click'));
}

/** The views list's calls (`crate/src/views.rs`): a view shown, renamed,
 *  duplicated (and shown), moved a place or dropped at one, closed, every view closed, and
 *  a new view of all rows. A refusal (the ceiling of 100, a name with
 *  nothing in it) is said in the notice. */
export const viewCalls = {
  show: (id: number) => call((app) => app.view_show(id)),
  rename: (id: number, name: string) => call((app) => app.view_rename(id, name)),
  duplicate: (id: number) => call((app) => app.view_duplicate(id)),
  close: (id: number) => call((app) => app.view_close(id)),
  closeAll: () => call((app) => app.view_close_all()),
  move: (id: number, up: boolean) => call((app) => app.view_move(id, up)),
  moveTo: (id: number, to: number) => call((app) => app.view_move_to(id, to)),
  fresh: () => call((app) => app.view_new()),
};

/** A task's Stop (`crate/src/task.rs`): canceled waiting or running, a
 *  grouping's or "Show all rows"' view closed with it. */
export function stopTask(id: number): void {
  call((app) => app.task_stop(id));
}

/** An export's calls (`crate/src/frame.rs`): "Save again" on a log
 *  entry, the question's answer, and the room read again. */
export const exportCalls = {
  saveAgain: (entry: number) => call((app) => app.export_save_again(entry)),
  stopAnswer: (stop: boolean) => call((app) => app.export_stop_answer(stop)),
  room: () => call((app) => app.export_room()),
  removeKept: (file: string) => call((app) => app.remove_kept(file)),
};

/** The answer to a remote file's step asked before it fetches
 *  (`crate/src/workbench/remoting.rs`): its press reads, its × stops it. */
export function fetchAnswer(asked: AskRef, read: boolean): void {
  call((app) => app.fetch_answer(asked.ask, asked.bytes, read));
}

/** A press in the ask in the table's place (`rowsask.tsx`): ask `ask`,
 *  its button showing `shown` bytes. */
export function allowRows(ask: number, shown: number, view: boolean): void {
  call((app) => app.allow_rows(ask, shown, view));
}

/** The footer's box (URL 20): "Read about N MB" (`allow`) or "Not now". */
export function footerAnswer(asked: AskRef, allow: boolean): void {
  call((app) => app.footer_answer(asked.ask, asked.bytes, allow));
}

/** "Try now": a remote file's host that stopped answering, asked again
 *  at once (`crate/src/workbench.rs`, `register_again`). */
export function tryNow(): void {
  call((app) => app.try_now());
}

/** A task asking before it fetches of a remote file, allowed from its
 *  row in the task list. */
export function taskAllow(id: number, asked: AskRef): void {
  call((app) => app.task_allow(id, asked.ask, asked.bytes));
}

/** The readout's summary asked before it fetches, allowed. */
export function summaryFetch(asked: AskRef): void {
  call((app) => app.summary_fetch(asked.ask, asked.bytes));
}

/** A column's profile's stage asked before it fetches, allowed. */
export function profileFetch(column: string, asked: AskRef): void {
  call((app) => app.profile_fetch(column, asked.ask, asked.bytes));
}

/** The sort chip's × while it waits (`crate/src/frame.rs`, `stop_chip`):
 *  its build stopped, the view given back the order its rows show. At rest
 *  it sends its own command (`clear sort`). */
export function stopChip(chip: 'sort'): void {
  call((app) => app.stop_chip(chip));
}

/** A waiting filter's row's Stop in the filters' list (`crate/src/frame.rs`,
 *  `stop_filter`): that filter alone stopped, named by its `line`; the
 *  others asked with it are built again on their own. */
export function stopFilter(line: string): void {
  call((app) => app.stop_filter(line));
}

/** A column's menu's Fit, by the column's index. */
export function fitColumn(index: number): void {
  call((app) => app.fit(index));
}

/** A cell's menu's Copy: at once, in the press's task (`App.copy`). */
export function copySelection(): void {
  app?.copy();
}

/** The table takes the keys: after a menu's action, or Escape from a
 *  menu opened in the table. */
export function focusTable(): void {
  canvasKeys()?.focus({ preventScroll: true });
}

/** The log's way back on an entry: the view it names, given back. The
 *  app gives the table the keys once it is, and says why where it isn't
 *  (the frame's line), focus left on the button. */
export function backTo(entry: number): void {
  call((app) => app.back_to(entry));
}

/** Find's bar (`find.tsx` draws it, in the toolbar): opened by Cmd/Ctrl+F
 *  once a file's rows are shown, wherever focus is, or by the bar's
 *  `find`; closed by Escape or its Close, focus back where it was opened,
 *  or on the table at the found cell once a step has landed
 *  (`docs/DECISIONS.md`, "Scope", 2026-11-21, "Ctrl+F is Tycho's find on
 *  the first press"). */
let findOpen: { seq: number; term: string } | null = null;
let findOpens = 0;
let findReturn: HTMLElement | null = null;
const findListeners = new Set<() => void>();
export const getFind = (): { seq: number; term: string } | null => findOpen;
export function subscribeFind(listener: () => void): () => void {
  findListeners.add(listener);
  return () => findListeners.delete(listener);
}
/** Find's input, once drawn. */
export const findInput = (): HTMLInputElement | null => document.querySelector('#find input');
/** Opens find's bar on `term` (the bar's `find`), or empty; open already,
 *  its input takes focus, its text selected (and `term` put in it). */
export function openFind(term = ''): void {
  if (findOpen && term === '') {
    const input = findInput();
    input?.focus({ preventScroll: true });
    input?.select();
    // A menu or a popover opened over the bar closes as find takes focus.
    for (const listener of findListeners) listener();
    return;
  }
  if (!findOpen) {
    const active = document.activeElement;
    findReturn = active instanceof HTMLElement && active !== document.body ? active : null;
  }
  findOpen = { seq: ++findOpens, term };
  for (const listener of findListeners) listener();
}
/** Closes find's bar and its find: `back` (Escape, Close) puts focus where
 *  it was opened, or on the table once a step has landed; `none` leaves it
 *  (another file opened). */
export function closeFind(to: 'back' | 'none'): void {
  if (!findOpen) return;
  const text = findInput()?.value ?? '';
  findOpen = null;
  call((app) => app.find(''));
  for (const listener of findListeners) listener();
  const from = findReturn;
  findReturn = null;
  if (to === 'none') return;
  // A landing counts for the term it landed under: typed past since, the
  // frame that says so may not have come yet.
  const found = getState().find;
  if (found.landed && found.term === text) {
    canvasKeys()?.focus({ preventScroll: true });
  } else if (from?.matches('[data-tool=find]')) {
    // The toolbar's Find, which the bar stood in for: drawn again once
    // the bar's gone.
    requestAnimationFrame(() => (document.querySelector<HTMLElement>('#toolbar [data-tool=find]') ?? canvasKeys())?.focus({ preventScroll: true }));
  } else {
    const back = from?.isConnected && !from.closest('#find') ? from : canvasKeys();
    back?.focus({ preventScroll: true });
  }
}
export function findTerm(term: string): void {
  call((app) => app.find(term));
}
export function findStep(backward: boolean): void {
  call((app) => app.find_step(backward));
}

/** Cmd/Ctrl+F: Tycho's find on the first press once a file's rows are
 *  shown (its toolbar drawn), wherever focus is; the browser's in find's
 *  input, on the first screen, and while a file opens. Cmd on a Mac,
 *  where Ctrl+F is no find; Ctrl elsewhere. */
function findKey(event: KeyboardEvent): boolean {
  if (!(isMac() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey)) return false;
  if (event.target instanceof Element && event.target.closest('#find')) return false;
  const state = getState();
  if (state.file === null || state.busy !== null || !document.getElementById('toolbar')) return false;
  // Over the command bar: the bar closes, and find goes back where the
  // bar would have. A menu, a popover, or a sheet closes itself as find
  // opens (`menus.tsx`, `toolbar.tsx`).
  // Find open already keeps where it was opened from.
  const back = barOpen && !findOpen ? barReturn : undefined;
  closeBar('none');
  openFind();
  if (back !== undefined) findReturn = back;
  return true;
}

const isMac = (): boolean => typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);

/** Find's key as the platform writes it, for its tag. */
export const findKeyName = (): string => (isMac() ? '⌘F' : 'Ctrl+F');

/** Cmd/Ctrl+K: the bar, wherever focus is. With no file, the first
 *  screen's box is the bar. */
function commandKey(): void {
  if (getState().file === null) {
    const input = firstInput();
    input?.focus({ preventScroll: true });
    input?.select();
  } else openBar();
}

/** Binds the page's controls, keys, and drops: once, from the entry. */
export function bindFrame(): void {
  // A row's question goes once no export is left to stop.
  // A link pasted into this tab changes only the page's fragment: asked
  // or opened as on a load (an address the page wrote itself excepted).
  address = makeAddress();
  addEventListener('hashchange', () => openFromAddress(true));
  subscribe(() => {
    if (openAsked && getState().export.writing.length === 0) setOpenAsked(null);
    // Once a file from a URL is open its address is the page's; replaced,
    // it's taken off (a file still opening changes nothing).
    const state = getState();
    address?.watch(state.ask?.fragment ?? null);
    // A view's link applied or let go: its view comes out of the address.
    address?.linked(state.link?.fragment ?? null);
    if (state.busy === null) address?.keep(state.file?.remote?.fragment ?? null, state.file?.remote?.footer ?? null);
  });
  openFromAddress(false);
  subscribe(nameTable);
  subscribe(() => {
    const settings = getState().settings;
    if (settings && !settingsApplied) applySettings(settings);
  });
  document.addEventListener('click', (event) => {
    const control = (event.target as Element).closest<HTMLElement>('[data-action]');
    const run = control && !control.hasAttribute('aria-disabled') && ACTIONS[control.dataset.action!];
    if (run) run();
  });
  document.addEventListener('pointermove', (event) => {
    if (reactOwns) return;
    const row = (event.target as Element).closest<HTMLElement>('#first [role=option]');
    const rows = firstRows();
    if (row) highlight(rows, rows.indexOf(row));
  });
  document.addEventListener('keydown', (event) => {
    const input = firstInput();
    if (input && event.target === input && !event.defaultPrevented) firstKeys(input, event);
  });
  document.addEventListener('input', (event) => {
    if (!reactOwns && event.target === firstInput()) {
      firstPasted = (event as InputEvent).inputType === 'insertFromPaste';
      setFirstAsk(null);
      const rows = firstRows();
      const url = rows.findIndex((row) => row.dataset.action === 'url');
      highlight(rows, isAddress(firstInput()!.value) ? url : 0);
    }
  });
  // The page's own keys, wherever focus is: taken on the way down, before
  // the canvas sees them, since a key the canvas has focus for may never
  // bubble up unhandled (Firefox: GPUI marks Ctrl+Shift+L handled). The
  // panel's key too, so its binding on the canvas never runs as well.
  document.addEventListener(
    'keydown',
    (event) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === 'f' && !event.shiftKey) {
        if (!findKey(event)) return;
      } else if (key === 'k' && !event.shiftKey) commandKey();
      else if (!event.shiftKey) return;
      else if (key === 'l') ACTIONS.theme!();
      else if (key === 'p') call((app) => app.toggle_perf());
      else return;
      event.preventDefault();
      event.stopPropagation();
    },
    { capture: true },
  );

  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', (query) => {
    if (followSystem) setTheme(query.matches);
  });
  // A window crossing a phone's width: Comfortable under it, the setting
  // again above it.
  matchMedia(PHONE).addEventListener('change', sendDensity);

  // A dragged file hazes the page (CSS, on `data-dragging`). `dragenter`
  // and `dragleave` fire for every element the pointer crosses; only the
  // page's own enter and leave count. Text and links aren't file drops.
  let depth = 0;
  const carriesFiles = (event: DragEvent) => event.dataTransfer?.types.includes('Files') ?? false;
  addEventListener('dragenter', (event) => {
    if (!carriesFiles(event)) return;
    event.preventDefault();
    if (++depth === 1) root().toggleAttribute('data-dragging', true);
  });
  addEventListener('dragover', (event) => {
    if (!carriesFiles(event)) return;
    // Without this the browser opens the file in the tab. "Copy", not
    // "move": the file stays where it is.
    event.preventDefault();
    event.dataTransfer!.dropEffect = 'copy';
  });
  addEventListener('dragleave', () => {
    // No `carriesFiles` check: a browser may report other types on the way
    // out, which would leave the haze up.
    if (depth > 0 && --depth === 0) root().removeAttribute('data-dragging');
  });
  addEventListener('drop', (event) => {
    event.preventDefault();
    depth = 0;
    root().removeAttribute('data-dragging');
    if (event.dataTransfer?.files.length) chosen(event.dataTransfer.files, 'drop');
  });

  // The box's look before React: its first row highlighted, and the key
  // hint the platform's (prerendered as the Mac's).
  if (!reactOwns) highlight(firstRows(), 0);
  for (const hint of document.querySelectorAll('[data-mod-key]')) hint.textContent = modKey();

  focusFirstScreen();

  // A file opened from the first screen: its list is gone, and with it
  // focus. The table takes the keys, as a press on it would give them.
  let open = false;
  subscribe(() => {
    const now = getState().file !== null;
    // The list may still hold focus here: React takes the first screen
    // out at its next render (and before React, the prerendered one is
    // hidden by CSS, which drops focus only at the next style pass).
    const active = document.activeElement;
    const lost = !active || active === document.body || !!active.closest('#first');
    if (now && !open && lost) canvasKeys()?.focus({ preventScroll: true });
    // The file gone (another opening, the engine stopped): the bar went
    // with the top bar's box, and doesn't come back open over the next.
    if (!now) closeBar('none');
    open = now;
    // The bar's `find`: find's bar opens on its term.
    const asked = getState().find;
    if (asked.opens !== findAsked) {
      findAsked = asked.opens;
      if (now && asked.term !== null) openFind(asked.term);
    }
  });
}

/** The last of the bar's `find` commands find's bar has opened for. */
let findAsked = 0;

/** The first screen's input takes the keys: at once, and again after the
 *  first frame, since GPUI takes focus for its own input as its window
 *  opens. Not once a file is open, or when focus is elsewhere in the page. */
export function focusFirstScreen(): void {
  if (getState().file !== null) return;
  const active = document.activeElement;
  if (active && active !== document.body && active !== canvasKeys()) return;
  firstInput()?.focus({ preventScroll: true });
}

/** What receives the canvas's keys: the hidden text field gpui_platform_web adds
 *  to `<body>` and focuses on a press on the canvas (its `ImeMirror`). */
export const canvasKeys = (): HTMLElement | null => document.querySelector('body > textarea');

/** The table's name for a screen reader, on the field that takes its keys:
 *  the file, the view where there's more than one, and its rows. */
function nameTable(): void {
  const { file, coming, views, rowCount } = getState();
  const view = views.length > 1 ? views.find((view) => view.current)?.name : undefined;
  const label = file ? ['Table', file.name, ...(view ? [`view ${view}`] : []), `${rowCount.toLocaleString('en-US')} rows`].join(', ') : coming !== null ? `Table, ${coming}, opening` : 'Table, no file open';
  const keys = canvasKeys();
  if (keys && keys.getAttribute('aria-label') !== label) keys.setAttribute('aria-label', label);
}

/** The command bar's key as the platform writes it. The prerendered page
 *  says the Mac's; `bindFrame` sets it. */
export const modKey = (): string =>
  typeof navigator !== 'undefined' && !/Mac|iPhone|iPad/.test(navigator.platform) ? 'Ctrl K' : '⌘K';

/**
 * GPUI appends its canvas to `<body>`; the table's slot is where it goes.
 * Moved as it's added, before GPUI's first measure of it, so the first
 * frame is drawn at the slot's size. The canvas reads its pointer
 * positions and viewport relative to itself, so it works anywhere.
 */
export function slotCanvas(slot: HTMLElement): void {
  // Watched for the page's life: nothing else adds a canvas to `<body>`,
  // and the first one added needn't be the window's.
  new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (node instanceof HTMLCanvasElement) slot.append(node);
      }
    }
  }).observe(document.body, { childList: true });
}
