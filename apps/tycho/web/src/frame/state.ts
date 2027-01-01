import { exportMake, exportPick, exportPickable, exportRemove, exportRoom, exportSave, exportSaveAgain, exportSaveBytes, exportSize, exportWriting } from './export.ts';
import { keptRead, keptRemove, keptWrite } from './kept.ts';

/**
 * The frame's state, as the app publishes it (`crate/src/frame.rs`,
 * `FrameView`, spells the same fields), and the store React reads it from.
 * Plain TypeScript in the entry: the app publishes from its first render,
 * before React has loaded (`hydrate.tsx` loads after the first frame).
 */

export interface Line {
  text: string;
  error: boolean;
}

export interface FileState {
  name: string;
  /** The sample, not a file from this device. */
  sample: boolean;
  /** `Parquet · 71,431 rows · 46 columns · 1.8 MB`. */
  facts: string;
  /** Its rows: a CSV's so far while it reads. */
  rows: number;
  /** A CSV's load while it reads, or how it ended. */
  load: string | null;
  /** From the file's metadata: Tycho's sample's alone. */
  credit: string | null;
  /** A file from a URL (`crate/src/frame.rs`, `RemoteView`); null for any
   *  other. */
  remote: RemoteState | null;
  /** A column shown as text, a load stopped. */
  notes: Line[];
  /** How a CSV was read, the menu's "How it was read"
   *  (`crate/src/read.rs`, `Facts`); null for any other file. */
  read: ReadFacts | null;
  /** What "Read it differently…" draws (`crate/src/read.rs`, `Editor`);
   *  null for any other file. */
  editor: ReadEditor | null;
  /** A workbook's sheets, where it has several with cells: the control
   *  beside its name, and its list (`crate/src/frame.rs`, `SheetView`). */
  sheet: SheetView | null;
  /** What "Read it differently…" draws for a workbook's sheet
   *  (`crate/src/xlsx.rs`, `Editor`); null for any other file. */
  sheetEditor: SheetEditor | null;
}

/** The open workbook's sheets, in its order. */
export interface SheetView {
  name: string;
  /** "1 of 4". */
  place: string;
  sheets: { name: string; note: string; open: boolean; pressable: boolean; command: string }[];
  foot: string;
}

/** A sheet's editor's fields, sent back to `App.sheet_line`: the header's
 *  row (0: none) and the columns read as text, numbers, or dates. */
export interface SheetSettings {
  header: number;
  asText: string[];
  asNumbers: string[];
  asDates: string[];
}

/** What a sheet's "Read it differently…" draws: how it is read now, and
 *  every word. */
export interface SheetEditor extends SheetSettings {
  title: string;
  headerLabel: string;
  /** What each of the sheet's first rows holds, said whole. */
  heads: { row: number; text: string }[];
  /** The last row `heads` reaches: one before it with none holds nothing. */
  listed: number;
  /** The sheet's last row with a value, once it's read to its end. */
  last: number | null;
  headEmpty: string;
  headFar: string;
  noHeader: string;
  columns: { name: string; kind: ColumnType; numbersHint: string; datesHint: string }[];
  textHint: string;
  loadingHint: string;
  anewColumns: string;
  cost: string;
  anew: string;
}

/** A file from a URL: its host, its address without its query, what's
 *  been read of it, and the words for each. */
export interface RemoteState {
  host: string;
  shown: string;
  read: number;
  size: number;
  /** "Read from huggingface.co · 6.2 MB · the file is 412 MB", the status bar's. */
  status: string;
  /** The same with "so far", the file's menu's. */
  soFar: string;
  /** What the host learns, the file's menu's. */
  learns: string;
  /** The address as the page's own carries it, its `#` first: written
   *  there once the file is open (`core.ts`, `keepAddress`). */
  fragment: string;
  /** The footer's bytes this tab allowed for the address past the line
   *  (URL 20), kept beside it in the tab's note so its reload asks
   *  nothing again; null where nothing was asked. */
  footer: number | null;
}

/** An ask as its press names it (`crate/src/task.rs`, `AskRef`): the
 *  ledger's id and the bytes drawn. A press on one that's gone, or whose
 *  bytes changed, does nothing. */
export interface AskRef {
  ask: number;
  bytes: number;
}

/** The strict page's ask before it reads from another site
 *  (`crate/src/frame.rs`, `AskView`; URL 1, 4, 6, and 14), or a link's
 *  one press on the page in its remote state (`open`, no heading). */
export interface AskState {
  /** `replace`: an address typed over a file still shown on the page in
   *  its remote state (Context 7), "Open the file" or "Keep gcat.parquet",
   *  its address under its heading and its foot drawn in either place. */
  kind: 'typed' | 'over' | 'link' | 'open' | 'replace';
  lead: string | null;
  title: string;
  detail: string;
  foot: string;
  allow: string;
  notNow: string;
  name: string;
  host: string;
  shown: string;
  /** The address as the reload carries it after the page's `#`, the `#`
   *  first. */
  fragment: string;
}

/** A file's footer past the line, asked before the open reads it
 *  (`crate/src/frame.rs`, `FooterAskView`; URL 20): the ledger's ask by
 *  its id, and the bytes it shows. */
export interface FooterAskState {
  ask: number;
  bytes: number;
  title: string;
  detail: string;
  allow: string;
  notNow: string;
  foot: string;
}

/** A file from a URL refused, as the first screen's alert draws it (URL 12
 *  and 15). */
export interface RefusedState {
  title: string;
  detail: string;
  detailPhone: string;
  /** "Restart DuckDB" is its way on: a host stalled on the footer's read
   *  past the open's time holds DuckDB's worker. */
  restart: boolean;
}

/** How a CSV was read: a row a fact ("Dates", "Day first (03/10/2026) · by
 *  you"), and the foot under them. */
export interface ReadFacts {
  rows: { label: string; value: string }[];
  foot: string;
}

/** How a CSV is read now, as the editor holds it (`crate/src/read.rs`,
 *  `Settings`): sent back changed to `App.read_line`. */
export interface ReadSettings {
  /** null: one the editor can't name, the sniffer's. */
  delimiter: 'comma' | 'semicolon' | 'tab' | 'pipe' | null;
  firstRow: 'names' | 'data';
  /** null: no column reads as a date. */
  dates: 'day first' | 'month first' | 'year first' | null;
  /** null: as found. */
  numbers: 'decimal point' | 'decimal comma' | null;
  asText: string[];
  asNumbers: string[];
}

/** "Read it differently…" (Read 2): the reading now, the sniffer's
 *  columns (`text`: it kept the column as text, so "Read as numbers"
 *  takes it, else "Read as text"), and its words. */
export interface ReadEditor {
  title: string;
  settings: ReadSettings;
  /** `text`: the sniffer read it as text; `kind`, its badge, the file's column as it is now. */
  columns: { name: string; text: boolean; kind: ColumnType }[];
  datesHint: string;
  numbersHint: string;
  textHint: string;
  asNumbersHint: string;
  anewColumns: string;
  cost: string;
  anewDelimiter: string;
  anewFirstRow: string;
}

/** A line of a CSV's opening's log entry (`crate/src/read.rs`, `Said`): a
 *  column's name, what is said of how it was read, and its button. */
export interface ReadSaid {
  column: string;
  text: string;
  button: string;
  /** What the button opens the editor with: the column added to "Read as
   *  numbers", or the dates' field; a sheet's, the column added to "Read
   *  as dates" or its header's row. None for a line with no button. */
  action: 'numbers' | 'dates' | 'as-dates' | 'header' | '';
}

/** Where a log entry came from (`crate/src/log.rs`, `Origin`). */
export type Origin = 'drop' | 'pick' | 'sample' | 'typed' | 'pasted' | 'click' | 'tycho' | 'link' | 'device' | 'tab';

/** A log entry (`crate/src/log.rs`, `EntryView`). */
export interface LogEntry {
  /** Counts across files: the way back names it (`App.back_to`). */
  id: number;
  /** Its command lines, one a step; null for a drag. */
  command: string | null;
  /** Its plain words, a line a step. */
  words: string;
  reply: string;
  /** `asking`: a catalog entry's question still out. */
  replyKind: 'rows' | 'answer' | 'asking' | 'error';
  /** `top`'s values, most first; empty for any other reply. */
  values: TopValue[];
  origin: Origin;
  /** Wall-clock ms since the epoch. */
  at: number;
  /** It has a way back. */
  back: boolean;
  /** Its way back reads the file again (a CSV's, read otherwise then). */
  rereads: boolean;
  /** The view its step was taken in (`ViewFacts.id`). */
  view: number;
  /** A CSV's opening's lines, each with its button; empty for any other
   *  entry. */
  said: ReadSaid[];
  /** A read again's lines, beside its rows: the columns read as another
   *  type, what each view lost, where it stopped (`crate/src/read.rs`,
   *  `read_lines`); empty for any other entry. */
  read: string[];
  /** An export's lines under its reply, the values its file has written as
   *  text (`crate/src/export/texts.rs`); empty for any other entry. */
  wrote: string[];
  /** An export's entry whose stored copy is kept: its "Save again" saves
   *  it from there (`App.export_save_again`), and this note says for how
   *  long. */
  saveAgain: string | null;
}

/** One of the open file's views (`crate/src/views.rs`, `ViewFacts`). */
export interface ViewFacts {
  id: number;
  /** As the list draws it: cut at 40 characters, a number never cut. */
  name: string;
  /** The number `name` ends with (`by orbit 2`), kept whole where the
   *  list is narrow. */
  number: number | null;
  kind: 'rows' | 'group';
  /** A grouping with a spread: the pivot's icon, never the grouping's. */
  pivot: boolean;
  /** All rows: never renamed or closed. */
  fixed: boolean;
  renamed: boolean;
  current: boolean;
  /** The view it was made from, while that's open. */
  from: number | null;
  /** Why its rows couldn't be made. */
  error: string | null;
  /** A task is reading its rows. */
  reading: boolean;
  /** Under its name where the list has room: `10 groups · from
   *  object_type = Payload`, `29,118 of 71,431 rows · 1 filter`. */
  line: string;
  /** What a view made from it reads, the line's first part: "1,364 rows". */
  rows: string;
  /** What DuckDB built for it, where it holds something: "948 MiB". */
  size: string | null;
  /** A view that stays with nothing to show (`duplicates` with nothing
   *  repeating): its answer, in the task's place under the haze. */
  answer: { head: string; code: string; text: string } | null;
  /** DuckDB stopped and its rows aren't built again yet. */
  waiting: boolean;
  /** It waits and nothing builds it yet: a clock for its icon, and "not
   *  rebuilt" in `size`. */
  clock: boolean;
}

/** What DuckDB holds (`crate/src/holds.rs`, the Engine tab and the views
 *  list's foot), every word the app's. */
export interface Holds {
  /** The memory held against the peak's line: "1,204 of 2,918 MiB", its
   *  share of it (0 to 1), and what the line means. Null until it's
   *  first read. */
  memory: { used: string; of: string; text: string; share: number; full: boolean; note: string } | null;
  /** What was built for each view, the list's order; a view that built
   *  nothing isn't here. */
  built: { id: number; name: string; kind: 'rows' | 'group'; pivot: boolean; what: string; size: string | null; fixed: boolean }[];
  /** Their sizes together, where they're measured. */
  builtTotal: string | null;
  /** The rest, a row each: its label, its figure, and a note under it. */
  rows: { label: string; value: string; note: string | null }[];
  /** "Freeing memory"'s words, and with a file open, what starting
   *  DuckDB again does. */
  freeing: string;
  freeingRestart: string | null;
}

/** A slow task (`crate/src/task.rs`, `TaskFacts`). */
export interface TaskFacts {
  id: number;
  kind: 'group' | 'allRows' | 'duplicates' | 'sort' | 'filter' | 'totals' | 'export';
  view: number;
  label: string;
  /** The rows it reads, where they're known. */
  rows: number | null;
  /** Its estimated peak in DuckDB's memory, in bytes: it starts only if it
   *  fits beside what's held (`crate/src/peak.rs`). */
  estimate: number;
  running: boolean;
  /** ms from `timeOrigin` it started; null while it waits. */
  started: number | null;
  /** What a waiting task waits for. */
  waiting: string | null;
  /** What it reads, under its name: "Reads the 71,431 rows in view; the
   *  groups open here." */
  reads: string;
  /** It makes its view's rows: its view's haze is its. A sort's copy or a
   *  filter's index has none, its view not being new. */
  making: boolean;
  /** Its Stop does something (a filter's index has none). */
  stoppable: boolean;
  /** Stopped while DuckDB builds it: listed, running, until DuckDB answers
   *  its cancel, with no Stop and no view's ring (its view may be gone). */
  stopping: boolean;
  /** An export's bytes written of its bar's whole (the estimate): the bar
   *  in place of the ring. Null for every other task, and for an export
   *  built in DuckDB's memory. */
  progress: { done: number; whole: number } | null;
  /** The press that lets a task asking before it fetches go ("Read 318
   *  MB"); null for any other. */
  asks: string | null;
  /** What that press names (`App.task_allow`). */
  asked: AskRef | null;
}

/** One of `top`'s values, its count and its share of the rows in view
 *  written as the app writes them (`crate/src/catalog.rs`, `TopValue`). */
export interface TopValue {
  value: string;
  count: string;
  share: string;
}

/** The command bar's last answer (`crate/src/frame.rs`, `Answer`). */
export interface Answer {
  /** Counts answers: the same words twice are two. */
  seq: number;
  /** The command it answers (what `App.command` returned); 0 for an
   *  answer to no command. */
  ask: number;
  /** `asking`: a catalog entry's question out, answered by a later
   *  `answer` (or `refused`) with the same `ask`. */
  kind: 'done' | 'asking' | 'answer' | 'refused' | 'sentence' | 'later' | 'open' | 'undone' | 'nothing' | 'ask' | 'url' | 'switch';
  text: string;
  /** The steps that ran, in plain words. */
  steps: string[];
  /** A fault, in the error color. */
  error: boolean;
  /** `top`'s values, for its `answer`. */
  values: TopValue[];
  /** `sentence`: its words, as the preview's. */
  sentence: Sentence | null;
  /** Its reply is still out (a step's rows counting, a question or a
   *  grouping asking): the kept answer's region is busy until it lands. */
  out: boolean;
  /** The notice that says it too, by its `id`: kept unsaid while that
   *  notice shows. */
  notice: number | null;
}

/** The answer to a sentence, before Enter and after it (Command 5): its
 *  heading, its line, and the line under Copy context and See the
 *  commands, which a copy's outcome takes the place of. */
export interface Sentence {
  heading: string;
  body: string;
  context: string;
}

/** The table's active cell: its selection's anchor (`crate/src/frame.rs`,
 *  `ActiveCell`), which the Row tab shows the row of. */
export interface ActiveCell {
  /** 0-based. */
  row: number;
  /** The column's index in the file. */
  column: number;
}

/** A column's type, for its badge; `nested`, a list, an object, a map, or
 *  a JSON value, whose cells are its text. */
export type ColumnType = 'number' | 'text' | 'time' | 'boolean' | 'nested';

/** What a column's menu shows of it (`crate/src/frame.rs`, `ColumnFacts`). */
export interface ColumnFacts {
  /** Its index in the file. */
  index: number;
  name: string;
  /** Its name as the page draws it: a summary's with a space, "sum (mass_kg)";
   *  `name` is what's compared, typed, and exported. */
  drawn: string;
  /** Its name as a command writes it, quoted where the grammar needs. */
  typed: string;
  type: ColumnType;
  /** DuckDB's type name. */
  dataType: string;
  pinned: boolean;
  hidden: boolean;
  /** Why this column has no sort where the rest of the view may
   *  (`Tools.unsortable` is the whole view's): "tags holds lists: there's
   *  no order to sort them by."; null for one that sorts. */
  unsortable: string | null;
}

/** A press in the table the page answers (`crate/src/frame.rs`, `Press`):
 *  `icon` (a header's icon: its menu under `at`), `tap` (a press on a
 *  header: at a phone, a finger's opens its menu), `header` (a right-click or
 *  long press on a header), `cell` (one on a cell), `double` (a double press
 *  on a cell), `enter` (Enter on a cell with no popover), `open` (the
 *  popover's "Focus row in panel", pressed or by Enter). */
export interface TablePress {
  kind: 'icon' | 'tap' | 'header' | 'cell' | 'double' | 'enter' | 'open';
  /** The rows `row` counts, which a call naming the row carries back
   *  (`App.keep_value`, `open_row`, `group_rows`): refused once they
   *  changed (a sort landed under a menu). */
  rows: string;
  column: ColumnFacts;
  /** A cell's row, 0-based; null on a header. */
  row: number | null;
  /** A cell's exact text, cut at 200 characters; null for NULL, a header,
   *  or a row not loaded. */
  value: string | null;
  /** A nested value the app carries cut at 10,000 characters: its menu
   *  offers no keep or leave out. */
  cut: boolean;
  /** The icon's badge, or the pointer (no size), in CSS px from the
   *  canvas's top left; null for a key's. */
  at: { x: number; y: number; width: number; height: number } | null;
}

/** A row's values for the Row tab (`crate/src/row.rs`, `RowValues`), every
 *  column in the view's order, hidden ones included. */
export interface RowValues {
  /** The rows `row` counts, carried back by a call naming the row
   *  (`App.keep_value`, `row_text`). */
  rows: string;
  /** 0-based. */
  row: number;
  fields: {
    index: number;
    name: string;
    /** As the page draws it (`sum (mass_kg)`); a copy writes `name`. */
    drawn: string;
    type: ColumnType;
    dataType: string;
    hidden: boolean;
    /** Its exact text, cut at 10,000 characters; null for NULL. */
    value: string | null;
    /** The whole value's length in characters; for a value the app cut
     *  (`cut`), the characters it holds, the whole unknown. */
    length: number;
    /** A nested value the app carries cut: `value` is its first 10,000
     *  characters, its length unknown, and its copy holds those. */
    cut: boolean;
    /** A nested value read whole beside this one, for its tree: what its
     *  field draws comes from `App.row_nested`. Not NULL, nor a plain
     *  value in a `JSON` column. */
    whole: boolean;
    /** What its cell draws, where that isn't the value: a period key's
     *  period (`2025` for `2025-01-01`). */
    shown?: string;
  }[];
}

/** The Row tab's nested values, read whole (`crate/src/nested/whole.rs`,
 *  `NestedValues`): one for each field marked `whole`, in their order. */
export interface NestedValues {
  /** As `RowValues`'. */
  rows: string;
  row: number;
  fields: {
    /** The column's index in the file. */
    index: number;
    value: NestedValue;
  }[];
}

/** How a field draws its nested value. */
export type NestedValue =
  /** As its cell's text: it turned out to be a plain value. */
  | { kind: 'plain' }
  /** A tree, its own first level. */
  | { kind: 'tree'; level: NestedLevel }
  /** Its cell's text, with these lines under it (a failure's marked), and
   *  the row's one button under its first such value: "Read about 22 MB",
   *  its `bytes` given back with the press, or "Try again", with none
   *  (`App.row_nested_read`). */
  | { kind: 'text'; lines: { text: string; error: boolean }[]; press?: { label: string; bytes?: number } };

/** A step into a nested value: an entry by its place, or a key's nth entry
 *  of that name, which holds from one row to the next. */
export type NestedStep = number | [string, number];

/** Some lines of a level of a nested value (`crate/src/nested/tree.rs`). */
export interface NestedLevel {
  what: 'object' | 'list' | 'numbers';
  /** "3 fields", "768 numbers". */
  counted: string;
  /** Drawn open at first, where it is the value's own. */
  opens: boolean;
  /** The place of the first line here: the lines the page had. */
  from: number;
  lines: {
    /** Its place in the level: a list's index. */
    at: number;
    /** An object's key; null in a list. */
    key: string | null;
    /** The step to it, added to its level's path. */
    step: NestedStep;
    value: NestedShown;
  }[];
  /** The press for the lines after these: "Show all 768". */
  more: string | null;
  /** A list of numbers' least and greatest. */
  ends: [string, string] | null;
}

/** A line's value in a tree. */
export type NestedShown =
  | { kind: 'null' }
  /** Its first 300 characters, in quotes or not, and the press for the
   *  rest (`App.nested_text`). */
  | { kind: 'leaf'; text: string; quoted: boolean; more: string | null }
  /** "no items". */
  | { kind: 'empty'; counted: string }
  /** A level of its own, closed: "3 fields". */
  | { kind: 'closed'; counted: string };

/** A long text in a tree: its first 10,000 characters, with what is said
 *  where it goes on. */
export interface NestedText {
  text: string;
  line?: string;
}

/** One of the view's filters (`crate/src/frame.rs`, `FilterFacts`). */
export interface FilterFacts {
  /** Its column's index in the file. */
  column: number;
  /** As the grammar spells it: `>=`. */
  op: string;
  /** In words for its column's type (its period's, with one): `is at least`. */
  words: string;
  /** The period of the column it compares, if any: `year`. */
  period: string | null;
  /** Its values as a command writes them. */
  values: string[];
  /** The command that adds it. */
  line: string;
  /** The command that removes it alone. */
  remove: string;
  /** Asked, its rows not in yet: its chip carries the ring, and its ×
   *  stops it alone (`stopFilter(line)`), the others asked with it built
   *  again on their own. */
  waiting: boolean;
}

/** The toolbar's (`crate/src/frame.rs`, `Tools`). */
export interface Tools {
  filters: FilterFacts[];
  /** `waiting`: asked, its copy still building, the rows on screen in the
   *  order before it (its × is `stopChip('sort')`). */
  sort: { column: number; direction: 'asc' | 'desc'; words: string; waiting: boolean } | null;
  /** The rows in view under a filter; null without one. */
  shown: number | null;
  /** A filter's index is being built: `shown` still counts the rows
   *  before it. */
  counting: boolean;
  /** The rows on screen are of filters no longer asked (one removed, or
   *  all cleared) while the rows asked build: no filter's chip waits, so
   *  the Filter control carries the ring alone. */
  rebuilding: boolean;
  /** Why the file can't be sorted, if it can't. */
  unsortable: string | null;
  /** A grouped view's chips and words; null in a view of rows. */
  grouped: Grouped | null;
  /** The view's rows are the file's own: `group` and `duplicates` read
   *  it, so a column's menu offers them. */
  groupable: boolean;
  /** The view's own rows or groups couldn't be made (refused, or failed in
   *  DuckDB): nothing to count, its error said in the views list. */
  failed: boolean;
  /** DuckDB is down and the view's rows aren't back: it takes no step. */
  waiting: boolean;
  /** DuckDB is down and the rows on screen have no table: the count's
   *  place says "Not rebuilt", never a count or "Counting rows…". */
  unbuilt: boolean;
  /** The view opened with filters and has drawn no rows yet: placeholders
   *  in the table's place, with its task once that's drawn. */
  toCome: boolean;
  /** Its rows couldn't be built again: what it says, over "Try again". */
  rest: { label: string; note: string } | null;
  /** Shown for the first time since DuckDB stopped, its rows being built
   *  again: what the haze says, over its task's Stop. */
  rebuild: { label: string; note: string } | null;
}

/** A grouped view's part of the toolbar (`crate/src/frame.rs`,
 *  `Grouped`): every word the app's. */
export interface Grouped {
  /** `launch_date by year · country` */
  keys: string;
  /** How many keys. */
  keyCount: number;
  /** `count · sum(mass_kg)` */
  values: string;
  /** A pivot's spread: `orbit`, `vehicle · 24 of 402`, `launch_time by
   *  hour, UTC`; null for a grouping. */
  across: string | null;
  /** A pivot's cells are shaded by their size (the view's switch); null
   *  for a grouping, and for a pivot whose values aren't read yet. */
  shade: boolean | null;
  /** `from All rows, 1 filter`; null with neither. */
  from: string | null;
  /** Its groups, all of them; none counted while `reading`. */
  groups: number;
  /** Its table is still being made. */
  reading: boolean;
  /** "Show all rows" is there: the view has filters of its own. */
  showAll: boolean;
  /** The rows it opens, where they're known. */
  behind: number | null;
}

/** "Show rows" as a grouped view's cell's menu says and runs it
 *  (`crate/src/group.rs`, `CellRows`): every word the app's. */
export interface CellRows {
  /** The `rows` command a click runs; null where no rows are offered (a
   *  pivot's cell that is NULL, or a count's 0). */
  line: string | null;
  /** Its item's words: "Show 2,176 rows", "Show these 1,964 rows", "Show
   *  this cell's rows". */
  label: string | null;
  /** A pivot's spread cell's place, the menu's head: `country = China ·
   *  orbit = Low Earth`; null for any other cell. */
  head: string | null;
  /** A spread cell's value as its head says it (`1,964`); null for NULL,
   *  or any other cell. */
  value: string | null;
  /** What the click opens, or the open view it shows, said under the
   *  items; null for a group's. */
  foot: string | null;
}

/** Find's bar (`crate/src/find.rs`, `FindFacts`). */
export interface FindState {
  /** The term set; null with no find. */
  term: string | null;
  /** "3 of 18", "18 matches", "Counting…", "No matches"; null with no
   *  term. */
  text: string | null;
  /** `text` is a fault. */
  error: boolean;
  /** A step is out. */
  stepping: boolean;
  /** A step has landed on its cell since the term was set: Escape gives
   *  the table focus there. */
  landed: boolean;
  /** Counts the bar's `find` commands: each opens find's bar on its term. */
  opens: number;
}

/** One of a column's values, or of an object's keys, as the page lists it
 *  (`crate/src/panel.rs`, `TopShown`): the value itself, which a filter is
 *  written of, and what is drawn of it (`"NY "` in quotes). */
export interface Listed {
  value: string;
  shown: string;
  count: number;
  words: string;
}

/** A column's profile, as the left panel draws it (`crate/src/panel.rs`,
 *  `PanelProfile`): every word is the app's. */
export interface PanelProfile {
  column: string;
  /** What it has read: Panel 1 (`none`, `footer`), Panel 2 (`sample`),
   *  Panel 3 (`exact`), or `failed`. */
  stage: 'none' | 'footer' | 'sample' | 'exact' | 'failed';
  /** At the head's right: "from a 1% sample · reading every row…". */
  line: string;
  error: boolean;
  /** A later stage is still to come. */
  reading: boolean;
  /** A number's or a time's rows per bin, low to high, or a list's by its
   *  length where they differ; null for text, or before any are read (the
   *  placeholder bars). */
  bins: number[] | null;
  /** The bars or the values are a sample's: drawn muted. */
  sampled: boolean;
  /** Under the bars: low and high. */
  range: [string, string] | null;
  /** A text column's most common values, most first. */
  top: Listed[] | null;
  /** "the 6 most common of 1,985 values". */
  topLine: string | null;
  /** What a nested column's values hold, in the place of the most common
   *  ones (Nested 12 to 15): a list's lengths in a line, under `bins` and
   *  `range` where they differ; an object's first-level keys, most first,
   *  each with the rows that hold it (of `rows`) and its share in words,
   *  none where it looks keyed by an id, which the line then says. */
  held: { kind: 'lengths'; line: string } | { kind: 'keys'; keys: Listed[]; rows: number; line: string } | null;
  figures: { label: string; value: string }[];
  note: string | null;
  /** A text column's lead to duplicates once every row in view is read:
   *  "87 values repeat · find duplicates", a button running `duplicates`
   *  on the column (`repeats`), or "No value repeats in the 29,118 rows in
   *  view", a muted line. */
  lead: { text: string; repeats: boolean } | null;
  /** The filter editor's line under its bars or checklist: "from the
   *  profile of the 29,118 rows in view". */
  previewLine: string;
  /** The filter editor's range under its bars (a timestamp across years
   *  by its years). */
  previewRange: [string, string] | null;
  /** Every value of a text column with few, most first, once every row in
   *  view is read: the filter editor's checklist; null for the typed list. */
  values: Listed[] | null;
  /** Its next stage, on a remote file past the line, waits for the
   *  visitor's press (`App.profile_fetch`): the ask, its sentence, and
   *  its button. */
  ask: { ask: number; bytes: number; line: string; button: string } | null;
  /** A JSON Lines file's column that arrived late: the row it first
   *  appears in, under the head (JSONL 7). */
  first: string | null;
}

export interface FrameState {
  /** `retry`: Retry is offered: DuckDB is down and nothing starts it by
   *  itself, or its start has gone silent (`loading` still). */
  engine: { state: 'loading' | 'ready' | 'failed' | 'stopped'; text: string; retry: boolean };
  /** The file whose rows are shown; null on the first screen. */
  file: FileState | null;
  /** What's opening: a file from the device, the sample, or a file from a
   *  URL (`url`, which Cancel gives up: `App.cancel_open`). */
  busy: 'file' | 'sample' | 'url' | null;
  /** The name of a file opening in another's place, whose workbench stays
   *  around it (`tasks.tsx`, `ComingRows`); null for one opened from the
   *  first screen, and while the open waits on a press. */
  coming: string | null;
  /** The strict page's ask; null otherwise. */
  ask: AskState | null;
  /** The first screen's box while an open waits on its footer's ask (URL
   *  20); its presses go to `App.footer_answer` with `ask` and `bytes`. */
  footer: FooterAskState | null;
  /** What a screen reader hears of a file from a URL as it opens, and
   *  once it's open. */
  opening: string | null;
  /** A file from a URL refused; `message` says it in one line too. */
  refused: RefusedState | null;
  /** What's loading, a file refused, or why an open failed. */
  message: Line | null;
  /** What was refused, or said of a step, while a file is open: the notice
   *  over the table's foot. `id` is new each time one is said, so the same
   *  words said again show again after a dismiss; `button` its way out's
   *  words ("What it holds", which opens the Engine tab). */
  notice: {
    id: number;
    text: string;
    tone: 'error' | 'accent' | 'plain';
    button: string | null;
    /** Nothing a view builds can be kept until DuckDB is restarted: its
     *  button opens the Engine tab on "Restart DuckDB"'s ask. */
    restart: boolean;
    /** It asks before a remote file's step fetches past the line: its
     *  button is `App.fetch_answer(…, true)`, its × `fetch_answer(…,
     *  false)`, each naming `asked`. */
    fetch: boolean;
    asked: AskRef | null;
    /** A remote file's host stopped answering, tried again by itself: its
     *  button, "Try now", is `App.try_now()`. */
    tryNow: boolean;
    /** A try is out: "Try now" is disabled until it lands. */
    trying: boolean;
    /** An address opened over the file shown is asked of its host first:
     *  its × is `App.cancel_open()`, the file kept. */
    probe: boolean;
    /** Kept views this file doesn't fit: its button ("Forget it") is
     *  `App.kept_forget_unopened()`. */
    forget: boolean;
    /** The view shown was changed in another tab: its button ("Show that
     *  version") is `App.kept_show_held()`. */
    held: boolean;
    /** A view's link offered over the open file: its button ("Open the
     *  view") is `App.link_take()`, its × `App.link_dismiss()`. */
    link: boolean;
    /** The kept views' live region says it (`keptNews`): drawn with no
     *  role, so it isn't heard twice. */
    /** A sheet's rows above its header: its button opens the sheet's
     *  editor at the header's row. */
    read: boolean;
    quiet: boolean;
  } | null;
  /** The perf panel is open (on the canvas, under the first screen). */
  panel: boolean;
  /** The open file's log; empty with none open. `current` is the entry
   *  whose state is shown; `undo`, what its Undo takes back, in words. */
  /** `opening`: the entry that opened what is shown, the file's or a
   *  workbook's sheet's: a new one is another table, and what was open over
   *  the one before (find's bar, an editor, a menu) closes. */
  log: { entries: LogEntry[]; opening: number | null; current: number | null; undo: string | null };
  /** The command bar's last answer. */
  answer: Answer | null;
  /** The table's active cell; null with nothing selected, or a range of
   *  columns (it picks no row). */
  active: ActiveCell | null;
  /** The name of the rows the table shows (`RowValues.rows`): the Row tab
   *  reads its row again when it changes, another view shown or its rows
   *  replaced at the same row number. Null with no file open. */
  rows: string | null;
  /** How many rows the table shows, which `active` counts its row in: the
   *  view's own under a filter or in a grouping, never the file's. */
  rowCount: number;
  /** The open file's columns in the view's order, hidden ones included:
   *  the left panel's list. Empty with none open. */
  columns: ColumnFacts[];
  /** The view's filters and sort, and the rows in view. */
  tools: Tools;
  find: FindState;
  /** The asked columns' profiles (the panel's open column). */
  profiles: PanelProfile[];
  /** Each column's null share by name, where it has nulls and the share is
   *  known of every row in view: "0.3% null". */
  nullShares: Record<string, string>;
  /** The open file's views, in the list's order; empty with none open. */
  views: ViewFacts[];
  /** What DuckDB holds; nothing read with no file open. */
  holds: Holds;
  /** The slow tasks, the running one first. */
  tasks: TaskFacts[];
  /** The top bar's list's head: "1 running · 1 waiting, one at a time". */
  tasksHead: string;
  /** DuckDB stopped under the open file and isn't back: what the shown
   *  view's haze says (`crate/src/frame.rs`, `RecoveryView`). */
  recovery: Recovery | null;
  /** What a screen reader was last told of a read again, numbered: its
   *  start, then its end (`crate/src/frame.rs`, `ReadNews`). */
  readNews: { id: number; text: string } | null;
  /** The file closed as changed on disk, offered as it is now: `pick`
   *  opens the file dialog, `fetch` fetches a URL again (`App.open_now`). */
  reopen: 'pick' | 'fetch' | null;
  /** The Engine tab's "Restart DuckDB"; null with no file open. */
  restart: Restart | null;
  /** The shown grouped view's totals row, a cell a column of its table by
   *  index (`crate/src/totals.rs`, `Written`), which `totals.tsx` draws
   *  under the canvas; null for a view of rows or before its totals are in. */
  totals: TotalCell[] | null;
  /** A table row's height at the density in effect (`crate/src/table.rs`,
   *  `Density`): the totals row's, from the moment a grouped view is shown. */
  rowHeight: number;
  /** The shown view's selection readout, at the status bar's right end
   *  (`crate/src/summary/readout.rs`, `ReadoutView`); null with nothing
   *  selected. */
  readout: Readout | null;
  /** Share's export items and what an export's write asks and says
   *  (`crate/src/workbench/exporting.rs`, `ExportView`). */
  export: ExportView;
  /** A remote file's filtered page held for the press: the ask in the
   *  table's place (`crate/src/frame.rs`, `RowsAskView`); null while
   *  nothing is held. */
  rowsAsk: RowsAsk | null;
  /** The Engine tab's Connections section and the first screen's foot
   *  once a file from the device needs no network (`crate/src/trust.rs`,
   *  `TrustView`): every word the app's. */
  trust: TrustView;
  /** The keep row under the views list (Views 6; `crate/src/written/
   *  keep.rs`, `KeepView`); null with no file open. */
  keep: KeepView | null;
  /** The first screen's list of kept files (Start 5). */
  kept: KeptList;
  /** The page's settings as stored, once read after the first frame: the
   *  page applies them once. Null before. */
  settings: SettingsView | null;
  /** A view's link followed (`crate/src/written/link.rs`, `LinkView`):
   *  the first screen's block while it waits for its file, or the line of
   *  one that can't be read; null with none. The page takes the view out
   *  of its address once this is gone (`address.ts`, `linked`). */
  link: LinkView | null;
  /** Share's "Copy link": its line, or why the view in front has no link;
   *  null with no file open. */
  copyLink: CopyLink | null;
  /** What the kept views' live region was last told (`KeptNews`, in
   *  `connections.tsx`): kept, forgotten, brought back, changed in another
   *  tab, opened from a link or refused, moved. */
  keptNews: { id: number; text: string } | null;
}

/** A view's link followed (`crate/src/written/link.rs`, `LinkView`). */
export interface LinkView {
  /** The page's address after its `#` as the link brought it, whole. */
  fragment: string;
  /** The view, read; null for one that can't be. */
  block: LinkBlock | null;
  /** Why the view can't be read: one line under the first screen's group
   *  (Link 2), or in the notice over an open file. */
  refused: string | null;
}

/** The first screen's block (Link 1), or the view's line in a remote
 *  file's ask (Link 4). */
export interface LinkBlock {
  lead: string;
  /** The view's name, the link writer's text: drawn as data. */
  name: string;
  /** Its filters, grouping, and sort in words. */
  what: string;
  /** The file it was made over, the link writer's text: drawn as data
   *  (`<bdi>`), after `over` ("It was made over"); null for the sample's and
   *  a remote file's. */
  file: string | null;
  over: string | null;
  /** What to do, after the file's name where one is drawn; null for a
   *  remote file's. */
  hint: string | null;
  /** Where the file comes from: the file dialog, the sample's download, or
   *  the ask's (a remote file). */
  from: 'device' | 'sample' | 'url';
  /** The primary press, Enter's; null for a remote file's. */
  choose: string | null;
  /** "Dismiss the link", Escape's: `App.link_dismiss()`. */
  dismiss: string;
  foot: string;
}

/** Share's "Copy link" (`crate/src/written/link.rs`, `CopyLinkView`). */
export interface CopyLink {
  line: string;
  /** The view has no link: the line says why, and the item takes no
   *  press. */
  refused: boolean;
}

/** The keep row (`crate/src/written/keep.rs`, `KeepView`). */
export interface KeepView {
  /** The switch is on (`App.keep_views`). */
  on: boolean;
  /** "Keep on this device", or "Kept on this device". */
  label: string;
  /** Off, an estimate ("about 1.2 KB"); on, the size stored. */
  size: string;
  /** On: what it means, and that turning it off forgets them. */
  note: string | null;
  /** What every browser may do to it. */
  limit: string;
  /** A write that couldn't land, whole: in the note. */
  line: string | null;
  /** The row's own words while `line` stands, short, in the switch's
   *  words' place (Views 9). */
  head: string | null;
  /** `line` and `head` are a refusal's: the error's tone. */
  error: boolean;
  /** A newer Tycho kept this file's views: the switch takes no press. */
  held: boolean;
  /** The file forgotten to make room for this one, while kept: in the
   *  note (the live region said it as it happened). */
  room: string | null;
}

/** A kept file as the first screen lists it: its press by `from` (the
 *  sample's download, the file dialog, or the address asked again), its
 *  Forget `App.kept_forget(key)`. */
export interface KeptFile {
  key: string;
  name: string;
  from: 'sample' | 'device' | 'url';
  /** "5 views · opened 2 days ago". */
  line: string;
  /** Its Forget, asked in its row (Link 7). */
  ask: string;
}

/** The first screen's list (`crate/src/written/keep.rs`, `ListView`). */
export interface KeptList {
  /** Null with no file kept. */
  head: string | null;
  /** Under a row's Forget's ask ("They can't be brought back."), and its
   *  two presses. */
  note: string;
  forget: string;
  keep: string;
  files: KeptFile[];
  /** What was forgotten by itself since the page opened. */
  said: string | null;
}

/** The page's settings as stored (`crate/src/written/keep.rs`,
 *  `SettingsView`), each changed by `App.set_setting`. */
export interface SettingsView {
  /** Null follows the system. */
  theme: 'light' | 'dark' | null;
  density: 'comfortable' | 'compact';
  /** Each panel open, at a wide page. */
  left: boolean;
  right: boolean;
}

/** A line of the Connections section: its label, its figure, a note. */
export interface TrustRow {
  label: string;
  value: string;
  note: string | null;
}

/** The Connections section (`crate/src/trust.rs`, `TrustView`). */
export interface TrustView {
  title: string;
  /** "This site only", or "Any https site" on the page in its remote
   *  state. */
  scope: string;
  remote: boolean;
  /** The rule in one sentence. */
  lead: string;
  /** "Fetched from tycho.seiza.io · 14 files · 51 MiB", opening to the
   *  files by kind. */
  fetched: TrustRow;
  kinds: { label: string; files: string; size: string }[];
  /** What was read from the device, said apart. */
  device: TrustRow | null;
  /** A file from the web: its host's reads, as the ledger says them. */
  remoteRead: TrustRow | null;
  /** Refused connections: each host text from outside, drawn as text,
   *  never a link. */
  blocked: { value: string; rows: { host: string; kind: string; count: string }[]; more: string | null };
  sent: TrustRow;
  /** "Kept on this device": its head, then each thing kept; `file`, an
   *  export's copy's name in the storage, busy or not (its row's key);
   *  `remove`, the file a Remove removes; `forget`, a kept file's views'
   *  key (`App.kept_forget`); `forgetAll`, on the head, "Forget
   *  everything" (`App.kept_forget_all`). */
  kept: {
    label: string;
    value: string;
    note: string | null;
    file: string | null;
    remove: string | null;
    forget: string | null;
    forgetAll: boolean;
  }[];
  /** "Kept on this device"'s foot where its head has `forgetAll` (Trust
   *  11): "In all", the head's total, "Forget everything", and its ask. */
  keptAll: { label: string; button: string; ask: string; note: string; yes: string; no: string };
  /** "Files from your device no longer need the network.", from the
   *  moment it's true. */
  offline: string | null;
  /** Until XLSX support is in: that it isn't, and its press' words where
   *  it has one ("Load it (195 KiB)", "Try again"). */
  xlsx: { state: 'none' | 'loading' | 'failed'; text: string; button: string | null } | null;
  /** The first screen's foot from the same moment. */
  foot: string | null;
  remoteNote: string | null;
  /** Where the browser is WebKit: the refusals it doesn't report. */
  webkit: string | null;
  ruleTitle: string;
  /** The policy as Tycho's build writes it, a directive a line. */
  rule: string[];
  ruleWhere: string;
  limits: string;
  /** What the section's live region says once: a new number each time. */
  news: { id: number; text: string } | null;
}

/** The ask in the table's place (`rowsask.tsx`). */
export interface RowsAsk {
  /** The ledger's ask, which each press names with its button's bytes. */
  ask: number;
  line: string;
  /** "This screen (about 70 MB)"; null where a screen allows no less than
   *  the whole (URL 21): "Scroll freely" alone. */
  screen: string | null;
  screenBytes: number;
  /** "Scroll freely (up to about 980 MB)". */
  view: string;
  viewBytes: number;
  /** Where the rows not read start, in px from the canvas's top. */
  top: number;
  /** Where the ask sits, in px from the canvas's top. */
  at: number;
}

/** One of Share's export items (`crate/src/export.rs`, `Item`). */
export interface ExportItem {
  /** The file it saves. */
  name: string;
  /** "29,118 rows · about 8 MB · A spreadsheet opens it". */
  line: string;
  /** Why it can't be saved now: no room, over a private window's cap, or
   *  more than a sheet holds, as the bar refuses it. */
  refused: string | null;
  /** The panel's facts: the rows, the columns, the values, the size. */
  facts: string[];
  /** Where it's refused for its size: the menu's line in its line's
   *  place, and the panel it opens. */
  refusal: ExportRefusal | null;
}

/** A refused item's words (`crate/src/export.rs`, `Refusal`). */
export interface ExportRefusal {
  line: string;
  title: string;
  body: string;
}

/** What Share's export items say, and an export's question and news. */
export interface ExportView {
  /** Null with no file open. */
  csv: ExportItem | null;
  xlsx: ExportItem | null;
  parquet: ExportItem | null;
  jsonl: ExportItem | null;
  /** Why nothing can be saved now (DuckDB restarting). */
  refused: string | null;
  /** The views an export is being written of: closing one asks first. */
  writing: number[];
  /** "An export is being written. Stop it?", held for its answer
   *  (`App.export_stop_answer`): an `undo` of its view's opening, or a
   *  file dropped on the page. */
  asking: string | null;
  /** What the live region says once, a new number each time. */
  news: [number, string] | null;
}

/** The selection's readout: its count at once, its figures once read. */
export interface Readout {
  /** "Selected: row 6, name", "8 cells", "3 rows · 99 cells",
   *  "mass_kg · 29,118 cells", "3 columns · 87,354 cells", "Every cell
   *  · 960,894 cells". */
  head: string;
  /** The head as a screen reader is told it again: less its count where
   *  that grows with a CSV's chunks (a whole column's while it loads). */
  steady: string;
  /** One cell as a screen reader is told it: "Payload, object_type, row 6";
   *  null for a range, or while the table holds no page of it. */
  cell: string | null;
  /** "16 numbers", "1 null", "45 infinite or NaN"; empty until read. */
  counts: string[];
  /** Sum, Avg, Min, and Max, or Earliest and Latest; empty until read. */
  figures: Figure[];
  /** The figures are being read: the ring, after about 0.4 s. */
  reading: boolean;
  /** Why a range has no figures yet: a CSV loading, a read that failed. */
  wait: string | null;
  /** Its read of a remote file past the line waits for the press
   *  (`App.summary_fetch`): the ask, its sentence, and its button. */
  ask: { ask: number; bytes: number; line: string; button: string } | null;
}

/** One figure, written as its cells are; `exact` where `text` rounds. */
export interface Figure {
  name: string;
  text: string;
  exact?: string;
}

/** A cell of the totals row, written as the table writes its cells, a
 *  float fitted to its cell's width (`crate/src/totals.rs`, `written`). */
export interface TotalCell {
  text: string;
  /** A float's exact value: its tooltip where it's rounded or cut. */
  exact?: string;
  /** `text` rounds `exact`. */
  rounded: boolean;
  /** At its column's right: a number column's. */
  end: boolean;
  /** "Stopped", "Not read", and NULL, muted as a NULL is. */
  muted: boolean;
}

/** Where the shown table's columns are (`crate/src/frame.rs`, `Footing`),
 *  for the totals row: in CSS px from the canvas's left. */
export interface Footing {
  /** The cells' left edge, right of the row numbers. */
  left: number;
  /** The cells area's width, less the vertical scrollbar. */
  cellsWidth: number;
  /** A cell's padding each side and its text's size, at the density in
   *  effect (`crate/src/table.rs`, `Density`). */
  pad: number;
  textSize: number;
  /** The places that don't scroll. */
  pinned: number;
  /** Each shown column in drawn order: its index, its left edge in the
   *  scrolled content, and its width. */
  columns: { index: number; x: number; width: number }[];
}

/** "Restart DuckDB" (`crate/src/frame.rs`, `RestartView`): what it asks
 *  once in place, what it says while DuckDB starts again, and a running
 *  task's long silence over it. */
export interface Restart {
  asks: string;
  starting: string | null;
  unanswered: string | null;
}

/** `starting`: it starts again by itself. `asked`: "Read it again" or
 *  "Close the file". `reading`: a file slow to open is read again, with
 *  "Close the file", its bar where how far it is is known. */
export interface Recovery {
  state: 'starting' | 'asked' | 'reading' | 'correcting';
  label: string;
  note: string;
  progress: { share: number; read: string } | null;
}

/** A period in a group editor key's list (`crate/src/group_editor.rs`,
 *  `PeriodWords`). */
export interface PeriodWords {
  /** As the grammar spells it: `year`. */
  period: string;
  /** `by year`. */
  label: string;
  /** Beside it: why the suggested one is first, or a cycle's range; empty
   *  for none. */
  detail: string;
  /** A weekday or an hour, after a separator. */
  cyclic: boolean;
  /** The one the column's range suggests: a key starts on it. */
  suggested: boolean;
}

/** The group editor's words (`crate/src/group_editor.rs`, `EditorWords`). */
/** What an editor says it reads, the view's name apart so it's drawn as
 *  a name (`group_editor::Reads`). */
export interface Reads {
  before: string;
  view: string;
  after: string;
}

export interface GroupWords {
  /** The count's row: "count of rows". */
  count: string;
  /** The functions a value takes beside the count. */
  functions: { function: string; label: string; takes: ColumnType[] }[];
  /** "Reads the 1,364 rows of " · the shown view's name · ", and opens as
   *  a view of its own." */
  reads: Reads;
  /** The duplicates form's: … "; the values that repeat open as a view of
   *  their own." */
  repeats: Reads;
  /** What "Add a value" says past a pivot's one value. */
  oneValue: string;
}

/** The group editor's Pivot field's line (`crate/src/group_editor.rs`):
 *  `over` where not every value becomes a column, `reading` while the
 *  read that replaces it is out. */
export interface SpreadLine {
  text: string;
  over: boolean;
  reading: boolean;
  /** The read's own answer: not one held beside a build or failed, which
   *  the editor asks again. */
  read: boolean;
  /** Held beside a build: asked again once none runs. */
  held: boolean;
}

/** What `App.complete` returns (`crate/src/command/complete.rs`). */
export interface Completion {
  /** What the caret is in: a filter's `operator` and `value`, a sort's
   *  `direction`, what `clear` removes, find's `text`. */
  part: 'none' | 'verb' | 'column' | 'row' | 'operator' | 'value' | 'direction' | 'clear' | 'text' | 'count' | 'period' | 'summary';
  /** The text an item replaces, in UTF-16 offsets. */
  from: number;
  to: number;
  items: CompletionItem[];
  /** What Enter would do with the whole line. */
  preview: {
    kind: 'empty' | 'command' | 'action' | 'typing' | 'refused' | 'sentence' | 'later' | 'open' | 'ask' | 'url';
    /** Each step's plain words (`command`, `action`). */
    steps: string[];
    text: string | null;
    error: boolean;
    /** `command`, `action`: the action as an agent writes it. */
    json: string | null;
    /** `command`, `action`: its last step opens a view of its own, which
     *  reads the shown view. */
    opens: boolean;
    /** `command`, `action`: the view it runs in, where that isn't the one
     *  in front (a grouping's, for an action written for the file's rows),
     *  and the line that says so (Context 6). */
    runsIn: { view: number; line: string } | null;
    /** `command`, `action`: what the view it reads or is added to holds
     *  already (its filters by column, and its sort), in one line; none
     *  where it holds neither. */
    holds: string | null;
    /** `sentence`: its words. */
    sentence: Sentence | null;
  };
  /** The command's parts, once its verb is one the bar runs. */
  slots: { text: string; state: 'done' | 'now' | 'next' }[];
}

export interface CompletionItem {
  /** What replaces the part: a name quoted where it needs to be. */
  text: string;
  label: string;
  /** A verb's hint, a column's DuckDB type, an operator's or a
   *  direction's words, or a later verb's goal. */
  detail: string;
  /** A verb of the grammar not built yet. */
  later: boolean;
  /** A column's kind, for its badge; null for a verb. */
  kind: ColumnType | null;
  /** A part follows it: a space goes after it. */
  space: boolean;
}

/** What the page is before the app's first word: the prerendered page. */
export const INITIAL: FrameState = {
  engine: { state: 'loading', text: 'Loading DuckDB', retry: false },
  file: null,
  busy: null,
  coming: null,
  ask: null,
  footer: null,
  opening: null,
  refused: null,
  message: null,
  notice: null,
  panel: false,
  log: { entries: [], opening: null, current: null, undo: null },
  answer: null,
  active: null,
  rows: null,
  rowCount: 0,
  columns: [],
  tools: { filters: [], sort: null, shown: null, counting: false, rebuilding: false, unsortable: null, grouped: null, groupable: false, failed: false, waiting: false, unbuilt: false, toCome: false, rest: null, rebuild: null },
  find: { term: null, text: null, error: false, stepping: false, landed: false, opens: 0 },
  profiles: [],
  nullShares: {},
  views: [],
  holds: { memory: null, built: [], builtTotal: null, rows: [], freeing: '', freeingRestart: null },
  tasks: [],
  tasksHead: '',
  recovery: null,
  readNews: null,
  reopen: null,
  restart: null,
  totals: null,
  rowHeight: 30,
  readout: null,
  export: { csv: null, xlsx: null, parquet: null, jsonl: null, refused: null, writing: [], asking: null, news: null },
  rowsAsk: null,
  trust: {
    title: 'Connections',
    scope: 'This site only',
    remote: false,
    lead: '',
    fetched: { label: '', value: '', note: null },
    kinds: [],
    device: null,
    remoteRead: null,
    blocked: { value: 'None', rows: [], more: null },
    sent: { label: 'Sent', value: 'No figure', note: null },
    kept: [],
    keptAll: { label: '', button: '', ask: '', note: '', yes: '', no: '' },
    offline: null,
    xlsx: null,
    foot: null,
    remoteNote: null,
    webkit: null,
    ruleTitle: '',
    rule: [],
    ruleWhere: '',
    limits: '',
    news: null,
  },
  keep: null,
  kept: { head: null, note: '', forget: '', keep: '', files: [], said: null },
  settings: null,
  link: null,
  copyLink: null,
  keptNews: null,
};

let state = INITIAL;

/** Where the first screen's box was as a file opened: the top bar's bar
 *  moves from there (`bar.tsx`). Read before the first screen is hidden. */
let barFrom: DOMRect | null = null;
export function takeBarFrom(): DOMRect | null {
  const from = barFrom;
  barFrom = null;
  return from;
}
const listeners = new Set<() => void>();

export const getState = (): FrameState => state;

/** Whether the totals row's space is kept under the canvas: from the moment
 *  a grouped view is shown, not once its totals are in, so the table never
 *  shrinks under rows it has drawn; not for one whose rows failed, whose
 *  row would stay empty. */
export const totalsKept = (state: FrameState): boolean => state.file !== null && state.tools.grouped !== null && !state.tools.failed;

export function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** What the app calls (`crate/src/frame.rs`, `Frame`). An export's storage,
 *  locks, save, and download are the page's (`export.ts`). */
export const frameSink = {
  exportRoom,
  exportPickable,
  exportPick,
  exportMake,
  exportSize,
  exportSave,
  exportSaveBytes,
  exportSaveAgain,
  exportRemove,
  exportWriting,
  keptRead,
  keptWrite,
  keptRemove,
  update(next: FrameState): void {
    if (next.file && !state.file) barFrom = document.querySelector('#first [data-bar-box]')?.getBoundingClientRect() ?? null;
    state = next;
    // What CSS alone shows: the table in place of the first screen.
    document.documentElement.toggleAttribute('data-file', next.file !== null);
    // The panels keep their columns while the next file opens.
    document.documentElement.toggleAttribute('data-coming', next.coming !== null);
    // The first screen's ghost of a table steps aside for the panel.
    document.documentElement.toggleAttribute('data-panel', next.panel);
    // The canvas ends a row higher, over the totals row (`totals.tsx`),
    // a row of the density's height.
    document.documentElement.toggleAttribute('data-totals', totalsKept(next));
    document.documentElement.style.setProperty('--totals-height', `${next.rowHeight}px`);
    for (const listener of listeners) listener();
  },
  press(press: TablePress): void {
    for (const listener of pressListeners) listener(press);
  },
  footing(next: Footing | null): void {
    footing = next;
    for (const listener of footingListeners) listener();
  },
  scrolled(x: number): void {
    scrollX = x;
    for (const listener of scrollListeners) listener(x);
  },
};

let footing: Footing | null = null;
let scrollX = 0;
const footingListeners = new Set<() => void>();
const scrollListeners = new Set<(x: number) => void>();

export const getFooting = (): Footing | null => footing;
export const getScrollX = (): number => scrollX;

export function subscribeFooting(listener: () => void): () => void {
  footingListeners.add(listener);
  return () => footingListeners.delete(listener);
}

/** The shown table's sideways scroll, every frame it moves: heard apart
 *  from React, so the totals row follows it without a render. */
export function subscribeScroll(listener: (x: number) => void): () => void {
  scrollListeners.add(listener);
  return () => scrollListeners.delete(listener);
}

const pressListeners = new Set<(press: TablePress) => void>();

/** The table's presses the page answers, as they come: an event, not
 *  state, so a second press on the same cell is heard. */
export function subscribePress(listener: (press: TablePress) => void): () => void {
  pressListeners.add(listener);
  return () => pressListeners.delete(listener);
}
