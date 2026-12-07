---
paths:
  - "apps/tycho/crate/src/group.rs"
  - "apps/tycho/crate/src/group_editor.rs"
  - "apps/tycho/web/src/frame/group.tsx"
  - "apps/tycho/perf/group.ts"
  - "apps/tycho/data/group-check.ts"
---

# Grouping (Tycho)

A grouping as state and its SQL, the group editor, and the check of views and grouping end to end. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/group.rs` is the one place a grouping is written** (`docs/DECISIONS.md`, "Scope", 2026-11-28): `Grouping` (its keys, each a column and a `Period`, its `Summary`s, the filters it was made with), read through the profile's `CASE` (`Scan::kept_columns`), one row a group, the count most first.
- **A period is written behind a NULL `CASE`** (`Period::sql`; the engine's gotcha), and a zoned timestamp is cast to its UTC time first. A filter with a period (`Filter::period`) compares the same expression, so a group's "Show rows" (`group_rows`) always numbers its count.
- "Show all rows" is a condition for the engine's filter index (`all_rows_sql`: the grouping again in an `EXISTS`, keys matched `IS NOT DISTINCT FROM`); `duplicates` is a grouping with a filter on its count (`duplicates_sql`). A stored grouping is checked against the rows in view (`stored_rows_sql`, which reads its largest count too, `most`).
- `Grouping::shown` says what each of its table's columns is (a key, the count, `share`, a summary; a pivot's cell: a value's, NULL's, or "Other"'s), which the controller reads for each column's look (`view::Look`) and the pages for their paint (`table::Paint`, the table's `custom-cells`).
- **A pivot is a grouping with an `Across`** (`docs/DECISIONS.md`, "Scope", 2026-12-06): its values are read first (`across_values_sql`, `ValuesRead`; the row keys counted exactly in the same read), `Across::take` chooses at most `ACROSS_CAP` of them, and its SQL is "group, then spread". **A value reaches the SQL only as `filter::literal`'s literal:** the columns are `c0`, `c1`, …, their headers data (`Grouping::labels`), and a value no literal equals is "Other"'s. A command's values go through `Across::carried`, never a deserialized `Across`, whose counts are the app's own. A cell's rows are `cell_rows`; what its menu says and runs is `CellRows` (the `rows` line, the item's words, the head, and what opens, named by the plan through `command::rows_opened`, or the open view the click shows, `Workbench::say_opens`), and a new kind of cell or value is a case in `a_cells_menu_says_and_runs_its_rows`, which reads every spread cell's line back against `cell_rows`.
- **A grouped view opens sorted by its count, the order it's stored in,** read as the stored table's own order with no copy (`Rows::sort`, by `table::Stored::count`); any other sort is refused until it's in.
- The group editor's words are `crate/src/group_editor.rs` (natively tested): a key's periods, the one its range suggests first and why; the values' functions; what it reads. Its Pivot field's line too: `spread_reading` while the values are read (the profile's count where it has one, `Profiling::distincts`, never for a period), then `spread_read`, which runs `Across::take` on the read so it says the columns the build makes.
- **The editor's read of the values is the press's own** (`Workbench::spread_values`; `docs/DECISIONS.md`, "Scope", 2026-12-07): the plan's grouping of the editor's line, in the engine's background, one at a time, canceled when dropped, nothing kept. **Never beside a build** (no admission counts it): held while a task runs or waits (`spread_held`), canceled as one starts, which answers the held line (`SpreadAsk` keeps the editor's answer); a stop's failure answers nothing. A pivot opened with the editor's switch off (`frame::pivot`, `Workbench::unshaded`) has its shade off from its first entry, which is in words.
- **A change to a grouping's SQL runs `just tycho group-check`** (`data/group-check.ts`: its counts on native DuckDB, over the SQL `print_group_checks` prints; a pivot's cells in two passes, each against its rows and a `GROUP BY` written by hand, so a new case is written in both `pivot_cases` and `BY_HAND`).

## On the page (`web/src/frame/group.tsx`)

- **The group editor:** its own open store (`openGroupEditor`, with where Escape gives focus). At a wide page a Base UI Popover with no trigger, anchored under the toolbar's start (`#toolbar`) whatever opened it; at a phone a Drawer sheet. A time key's period follows the suggested one until one is chosen; the count of rows is a fixed row (`docs/DECISIONS.md`, "Scope", 2026-11-29).
- **Group runs only on the plan's verdict on the line read whole** (`App.line_preview`), never the bar's `Completion.preview`, which holds a refusal back while a name could still be typed. Group gives the table focus; Escape, Cancel, or a press outside gives it back where it was opened from. "Add a value" adds a function and column pair not shown yet, or nothing; `App.group_line` writes the count only beside other values. **The Pivot field** (`PivotRow`) offers the columns no key reads; its line is `App.spread_words` until `App.spread_values` answers for the same column and period, asked only while the line would run and canceled as the spread changes or the editor ends, and asked again (as DuckDB comes back, as the builds end, half a second after a held line with no build drawn, `SpreadLine.held`) until an answer is the read's own (`SpreadLine.read`); a second value beside a spread is refused at "Add a value" in the plan's words; with a spread set the button is Pivot and runs `App.pivot` with the switch. Its duplicates form (`form`) is the keys alone, its line `App.duplicates_line`. Another file, or find opening, closes it.

## Its check

- **Views and grouping end to end** (`just tycho group [url] [--only <browsers>]`, `perf/group.ts`; steps in its header): in three browsers, wide and at a phone, its counts `group-check`'s read through the page, and in Chromium a grouping stopped under its haze on `data/drop/asteroids-x27.parquet` (`skip` without it) and builds refused under a lowered peak's line. Run it on the release build after a change to the views list, the grammar's `group`, `rows`, or `duplicates`, the group editor, the cell menu, or the task component.
