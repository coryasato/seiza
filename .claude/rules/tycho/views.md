---
paths:
  - "apps/tycho/crate/src/views.rs"
  - "apps/tycho/crate/src/workbench/viewing.rs"
  - "apps/tycho/web/src/frame/views.tsx"
  - "apps/tycho/web/src/frame/notice.tsx"
  - "apps/tycho/perf/views.ts"
  - "apps/tycho/perf/parked.ts"
---

# Views (Tycho)

A file's views, the views list and the notice, and their checks. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/views.rs`** is a file's views as the list holds them (`Views<P>`, natively tested: All rows fixed and first, a ceiling of 100 that nothing shows until it's reached, names, close back to the view a view came from, a move by a place and to a place) and the list's words (`views::view_line`); `crate/src/workbench/viewing.rs` is the workbench's side (`docs/DECISIONS.md`, "Scope", 2026-11-28).
- **The shown view's table and controller are `Load::Open`'s `table` and `view`,** so everything that reads the shown table reads them there; every other view is parked in its `Slot`, its rows' machine with it. `switch_view` has the table shown publish its probes again (`republish_probes`): every table publishes to the same globals.
- **A parked view gives up its table's loaded pages but its viewport's** (`Workbench::unload_parked`, the table's `invalidate_rows`, which is why Tycho turns on `live`), once the shown table fills or 1.5 s on, so the shown view's reads go first. **Never `replace_rows`:** it tells the source its sort again and builds the copy again (`docs/DECISIONS.md`, "Scope", 2026-11-29). A call of the table's own for it is asked, not required: `PLAN.md`'s "Waiting on" says how it's swapped in if it's built.
- A view is made of the file's rows (whose condition, for a group's rows or every group's, `Workbench::rows_condition` adds wherever the rows in view are read) or of a grouping's table (`table::Source::Stored`, paged by `rowid`, dropped in DuckDB with the last view reading it); the view state says which (`view::Of`).
- The log is one list across views; `undo` of a view's first step closes it. The list's Close and Close all are each a log entry; a task's Stop and `undo` close through `close_view`. A view with nothing to show says so in its rows' place (`Slot::answer`). Each view's tables are named for it (`table::view_settings`).

## On the page (`web/src/frame/`)

- **The views list** (`views.tsx`), drawn from the frame's `views`, every word the app's, acting through `core.ts`'s `viewCalls`, a refusal said in the notice: the left panel's top at a wide page, and the top bar's dropdown while the panel is closed or at a phone. A view not rebuilt since DuckDB stopped, with nothing building it, draws a clock for its icon and "not rebuilt" in its size's place (`ViewFacts::clock`); the shown one on its way back carries the haze instead. **A row has one menu and one meaning for ×:** a view a task is reading has × alone, its task's Stop; All rows has neither, its place kept. The menu shows on the current and hovered row and as it takes focus, so every row's is in the tab order. Rename turns the name into a field in its row (Enter or leaving it renames, Escape leaves it, focus back on the row's menu). A closed row's focus goes to the shown view's row once the close is drawn (`focusAsk`). **A row of the panel's list is dragged by its name** (`useRowDrag`): a pointer's once it moves, a finger's once held still, so a finger still scrolls the list; All rows fixed, a line where the drop would move it, Escape putting it back, the drop `App.view_move_to`, the ending press no click, focus kept on the moved row; the top bar's list and a phone keep Move up and Move down alone. "New view"'s menu (`PlusMenu`) leaves focus to what its item opens, the table taking it after the others. Its controls run by `onClick`: drawn only with a file, after React.
- **The keep row** (`views.tsx`, `KeepRow`; the frame's `keep`, `crate/src/written/keep.rs`), above the list's foot in the panel, the top bar's dropdown, and at a phone: one line whatever its words (a refusal's short `head` in the words' place, the whole `line` in the note), its size, and the switch (`App.keep_views`, disabled while a newer Tycho holds the file). Its words open the note beside the panel, or under the row in the dropdown. The rest of kept views and the link: `.claude/rules/tycho/kept.md`. **What is kept, forgotten, brought back, changed in another tab, opened from a link or refused, and moved is said by one live region,** `KeptNews` (the frame's `keptNews`, set by the workbench's `kept_say`); a notice saying the same is `quiet`, drawn with no role, so nothing is heard twice.
- **The notice** (`notice.tsx`): the frame's `notice` over the table's last rows, only itself taking a press, its words wrapping to three lines at most at a wide page; at a phone to eight, its button on a row under them. A dismiss is the page's, by the notice's `id`, which the app makes new each time, so the same refusal said again shows again. Nothing moves to make room for it; a line of progress is the frame's `message`, never here. **One that joins several** (`Notice::beside`, natively tested) keeps each as a part with its own `About`: what a load's end says, a link's offer, a kept view's "Forget it", the recovery's words. A part is cleared by itself (`clear_notice_about`, `clear_notice_where`), so never drop the whole notice for one of those; its button is the link's, or else the first part's with one.

## Its checks

- **The views list, the notice, the Engine tab, and `duplicates`** (`just tycho views [url] [--only <browsers>]`, `perf/views.ts`; steps in its header): in three browsers, wide and at a phone. Run it on the release build after a change to the views list, the notice, the Engine tab, what the app holds of DuckDB's memory, or `duplicates`.
- **What a view that isn't shown holds, by hand** (`just tycho parked [url] [file.parquet] [--views n]`, `perf/parked.ts`): in Chromium, on `data/drop/asteroids-x27.parquet`, 20 scrolled views; every view but the shown one holds at most 6 pages, under 32 MiB in all, and a view shown again is at the same top row. Run it after a change to how a view is parked or shown, or to the table's paging.
