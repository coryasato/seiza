---
paths:
  - "apps/tycho/crate/src/catalog.rs"
  - "apps/tycho/crate/src/profile.rs"
  - "apps/tycho/crate/src/panel.rs"
  - "apps/tycho/crate/src/preview.rs"
  - "apps/tycho/web/src/frame/columns.tsx"
  - "apps/tycho/perf/profile.ts"
---

# The profile and the catalog (Tycho)

A column's profile, the catalog's questions, the panel's words and the filter editor's preview, the column list, and their check. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **The catalog** (`crate/src/catalog.rs`) is the one table of named questions (`ENTRIES`), which the grammar, completion, and the refusals read, and the capability schema and an agent's instructions will: **add a question there, never as a verb of its own.** Its entries (`top`, `nulls`, `distinct`) are exact over every row in view, through the profile's `CASE`.
- **A question runs alone** (`Workbench::ask`): logged as asked, sent in the engine's background, its answer settled into its entry and said in the bar under its command's number. Escape in the bar, the bar's next command (a click's only through the rows it changes, `Origin::from_the_bar`), another question, the view's filters changed without one (`Workbench::question_outlived`), or the file closed cancels it in DuckDB. It changes no view, so `undo` and the way back pass over it.
- **The bar's column lines** are the profile's facts where it has read the rows in view (never a sample's range), else the column's type, rewritten only when `Profiling::revision` moves, so `publish_catalog` runs after `sync_profile` in the render.
- **The profile** (`crate/src/profile.rs`) comes in stages, each replacing the last (`docs/DECISIONS.md`, "Scope", 2026-11-27): an unfiltered Parquet view's footer, a sample of about 200,000 rows for a source over `SMALL_ROWS` (its share set from the rows: DuckDB samples whole vectors), then every row in view and a number's or a time's bins. **Every query is written here and only here:** the filters reach it as a `CASE` the query keeps the rows of (`Scan::keep`, through the engine's `sql::keep_case`), never a `WHERE` (the engine's `docs/DECISIONS.md`, "Table source", 2026-11-27); the source is sampled where it's named, so DuckDB skips what it doesn't read; infinities and NaN are left out of a number's figures and counted; a sample's distinct count is a floor; and the values that repeat are every row's only, never a sample's.
- **`Profiling`** (natively tested) decides what's due and what an answer means. `Workbench::sync_profile` runs it only when what it reads changes (`ProfileSeen`) or the profiles did (`take_changed`): the table renders the workbench every frame of a scroll. It sends each query in the engine's background, so page reads go first, and drops (so cancels) any no longer wanted. A query waits on a CSV still loading, the workbench's own long foreground query (`set_foreground`), or a scroll within `SCROLL_MS` (`Profiling::scrollbar`: the thumb moved on the same table with the same rows, never a new row count, a resize, or another table); only a scroll that starts a wait marks the profiles changed, so a scroll's frames sync nothing. A change to the rows waits `PAUSE_MS`. A failed query is read again only when its column is asked again after it was closed, or its rows change. A file closed forgets the columns asked (`Profiling::forget`); an ask made while the next file opens is kept for it. Filters that can't be written as SQL read nothing and say why (`Profiling::key_of`). An asked column the file doesn't have says so and is never read; nothing read of another table speaks for the one shown.
- **On a remote file a stage past the line waits for the press** (`Profiling::set_fetch`, set by the workbench while the view in front reads the file: by what its scan reads, so a sorted view's too; the ledger's ask under `Profile`, keyed by the profile's rows, `.claude/rules/tycho/remote.md`; `Workbench::profile_allow` from `App.profile_fetch`, by the ask's id and bytes): its ask is the column's facts' `asks` and the panel's `ask`; every row's figures allowed cover their bins, a number's or a time's exact stage counted as its two queries (`profile::reads_bins`). A catalog question past the line is held in the notice (`Workbench::hold_question`, the ledger's `Question` ask), asked again only of its own view under its filters (`question_stands`), and run from its grant's `Read`.
- **Every word the panel shows of a profile is written in `crate/src/panel.rs`** (natively tested), rewritten only when `Profiling::panel_key` changes; the filter editor's preview too (`preview_line`, `preview_range`, `values`), and a text column's lead to duplicates (`panel::Lead`; `docs/DECISIONS.md`, "Scope", 2026-11-29). The range under the bars is the bins' own (`Profile::span`, which travels with the shape). A row's null share is the footer's while the view is unfiltered, else an exact profile's, never a sample's.

## On the page (`web/src/frame/columns.tsx`)

- **The column list:** the left panel at a wide page (closed at first, kept across files), the panels' sheet's Columns tab at a phone. A row's press, Enter, or Space opens its column's profile in place, one at a time; the open column is kept while the list is closed and closed by another file, and asked of the app through `askProfileFor` (the union of who asks) only while the list is drawn. Every word is the app's. Escape in a profile closes it, focus on its row. A live region says the line once as the stage changes, and again when its last stage ends.

## Its check

- **The profile, the catalog's questions, and the filter editor's preview** (`just tycho profile [url] [--only <browsers>]`, `perf/profile.ts`; steps in its header): in three browsers, wide and at a phone, and in Chromium a large file's sample on `data/drop/asteroids-x3.parquet` (`skip` without it). Run it on the release build after a change to the profile, the catalog, the panel, or the editor's preview.
