---
paths:
  - "apps/tycho/crate/src/command/**"
  - "apps/tycho/crate/src/log.rs"
  - "apps/tycho/crate/src/jump.rs"
  - "apps/tycho/web/src/frame/bar.tsx"
  - "apps/tycho/web/src/frame/log.tsx"
  - "apps/tycho/perf/command.ts"
---

# The command bar and the log (Tycho)

The grammar, the plan, completion, jump, and the log; the bar and the log on the page; their check. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/command/`** reads a typed line or an agent's JSON to the same steps (`parse`; a line past `LINE_MOST`, 10,000 characters, refused unread, and every refusal's long words cut, `cut_words`), checks them against a copy of the controller, all or none (`plan`), and completes the part being typed (`complete`, its offsets UTF-16, the page's). Its verbs are `filter`, `sort`, `find`, `pin`, `unpin`, `hide`, `show`, `jump`, `clear`, `group`, `rows`, `read`, `export`, `sql`, `undo`, and the catalog's; a verb of the grammar not built yet would be answered with its goal (`LATER`, empty now). **`export` and `sql` run on a line of their own:** the plan refuses either in an action of several, naming the step (`plan::EXPORT_ALONE`), and answers with `Plan::export`; what `export` says (the file's name, the rows, the estimate) is the catalog's `ExportFacts`, its SQL and sizes `crate/src/export.rs`'s. **A filter's value is read as its column's type in `plan` (`filter::typed_value`), never in `parse`;** `split_filter` looks for the operator in the column's words alone. `hide` and `show` take columns between commas (`command::groups`).
- **`read`** (how a CSV is read, `crate/src/read.rs`) takes its changes between commas (`ReadChange`): a column `as text`, `as numbers`, or `as found`, `dates day first`, `numbers decimal comma`, `delimiter semicolon`, `first row as data`, and `as found` alone. **Its words are read inside `read` alone and never join `WORDS`:** a column is the words before `as text`, `as numbers`, or `as found` (but `numbers as found`, the setting), and one named as a setting is written in quotes there (`read_name`). A line is a change to the reading, and the plan answers with the whole reading after it (`Plan::reads`, and the view's `source.read`), checked against the sniffer's columns the catalog gives (`Catalog::reading`, the open CSV's, with whether its last read stopped part way; under a read the catalog's view holds the corrections asked, so a second `read` changes those). It runs on its own, and a column isn't named beside a new delimiter or first row. `Workbench::run` hands it to the recovery (`read_file_again`, `.claude/rules/tycho/recovery.md`), which logs its step; `undo` on a read's step reads the file again with what it changed set back (`log::Undo::Read`, `Corrections::set_back`).
- **A new verb** goes in `VERBS`, `parse_line`, `json_step`, `plan`, and `complete`'s `part_at` and `slots`, with its words and tests, and leaves `LATER`. A completion item says whether a part follows it (`Item::space`), which is all the page reads to put a space after it.
- **A step that changes the view is logged, then its view's rows hear of it** (`rows::Event::Step`): its reply and the current entry falling back are the machine's to write, through `Log::carry` (`.claude/rules/tycho/rows.md`).
- **The log** (`crate/src/log.rs`) is the open file's history: each entry its lines, words, reply, origin, time, and the view after it (none for a refusal or an answer, which never become current). `undo` goes to the entry the current one was taken from, not the one before it in the list; it and the way back (`back_to`) restore through the controller, make the entry current only once that worked, and add no entry. A drag is an entry in words, a run of one column's resizes one entry, a table-made pin or hide `pin x` or `hide x`. A way back refused is said in the frame's notice, not the bar. A pivot's entries, written before its values were read, take its spread columns as they opened (`Log::spread`), or going back draws them at their kinds' widths. A filter's words show its time in the one form it's held in (`13:32:00` said `13:32`; `.claude/rules/tycho/controller.md`). A CSV's growth counts its rows in every entry's reply (`Log::set_rows`), and a refused action's lines are capped as a typed line's are (`shorten`). A file's opening starts the log again; `close_current` clears it.
- **Each answer carries its command's number** (`Answer::ask`; 0 for none), since one can arrive after the next command is sent (`docs/DECISIONS.md`, "Scope", 2026-11-24).
- `run` refuses a `pin` the table can't draw, giving the view back (`Plan::undrawn_pin`), but only once the table has been laid out (`Workbench::laid_out`): before it the run reads 0.
- **Jump:** `jump.rs` reads the row (full-width digits and thousands separators included), and the table's `jump_to` brings it into view and selects it.

## On the page (`web/src/frame/`)

- **The command bar** (`bar.tsx`) is one box on Base UI's Autocomplete in two places: the first screen's (O, S, and U choose its rows while the input is empty; U, the URL row, puts focus in it; its answer at Enter is the first screen's line, `setFirstAsk`), and with a file open, the bar over the page (`core.ts`'s `openBar`, `openBarWith` for a control that asks for the rest of a command). Its list, parts, and preview are the crate's (`App.complete`). **Its rows run by `data-action`:** Base UI presses an item with a DOM click. It shows and acts on only the answer carrying its own command's number (`Answer.ask`). A catalog question keeps it open on `asking` until its `answer`; Escape or close calls `App.cancel_question`.
- **The log** (`log.tsx`): the right panel (Log, Row, and Engine tabs, the tab kept) and its Log tab, drawn from the frame's `log`. Collapsed at first and kept across files (`core.ts`'s `setLogOpen`). At a wide page it's a column of the grid; at a phone, a non-modal Drawer with snap points (`docs/DECISIONS.md`, "Scope", 2026-11-24). Its chrome isn't selectable, and Cmd/Ctrl+A in a tab selects its `[data-select-all]` alone.

## Its check

- **The command bar and the log** (`just tycho command [url]`, `perf/command.ts`; steps in its header): keys, a paste, a drag, `undo` and the way back, another file, in three browsers. Run it on the release build after a change to the bar, the log, the grammar, or the controller.
