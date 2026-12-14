---
paths:
  - "apps/tycho/crate/src/table.rs"
  - "apps/tycho/crate/src/table/**"
  - "apps/tycho/web/src/frame/rowsask.tsx"
  - "apps/tycho/perf/sort-rows.ts"
---

# The table's source (Tycho)

`table.rs`, the rows Tycho hands the tall table, and the check of what a sort draws while its copy builds. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

- **The table** is `components/tall-table/` (its rules in its `CLAUDE.md`, its scroll model and page cache in `src/CLAUDE.md`); its DuckDB source is `seiza-duckdb`'s `tall-table` feature.
- **The source:** `Source::Parquet` or `Source::Csv`, read through the engine's view (`seiza_duckdb::view::ViewRows`: a filter as an index of row numbers, a sort as a sorted copy, both in `tycho_view`, which the lockdown attaches). A Parquet file over `table::SORT_LIMIT` draws no arrow; a CSV still loading is neither filtered nor sorted (`RowSource::busy`). A remote file's dragged thumb rests `REMOTE_DRAG_SETTLE` (250 ms) before its pages are read, unless a check's `drag_settle_ms` says otherwise (`Parquet::remote`, `paging_for`). A check's paging switches come from `globalThis.__tychoPaging`, which only its init script sets (`table::CHECK_PAGING`): never read them from the address. Pages are 1024 rows with prefetch, read with a `file_row_number` filter; a remote file's filtered view's are 256 rows with none, read by its rows' numbers (`Source::reads_by_rows`), the paging given at each land (`table::land`'s `replace_rows_with`, from `paging_for`; `docs/DECISIONS.md`, "Scope", 2026-12-12), so read a page's size from the table (`paging()`), never a constant. A row the table doesn't hold is read through the view too (`Rows::read`).
- **A remote file's page past 32 MB, filtered or not, is held in `Rows`** (`crate/src/table/ask.rs`; `docs/DECISIONS.md`, "Scope", 2026-12-12, "The ask in the table's place, as built" and "An unfiltered page past 32 MB asks…"): its read asks the ledger (`Consent::request_page`, `.claude/rules/tycho/remote.md`) and waits in `load_page`, unsent, until the ask's press (`Workbench::allow_rows`, by the ask's id, then `Rows::resync` lets go what it allowed) or the table's cancel, the view's kept rows counted by row group once an index lands. `ask.rs` keeps only the counting and the waiting; the ledger decides, keyed by the view and its filters' `WHERE` (`Asking::follow`). A count that fails is counted again after a cancel or DuckDB's stop, once more after an error, then the page held with the view's whole figure (`Counting::Again`, `Uncounted`), as is one over a footer that can't place rows, never counted; with no footer read, a page asks with the file's size. The row view's row asks too, one held at a time (`let_go_row`), and a copy's pages read DuckDB's memory and ask nothing. A granted page holds its `Read` until its read answers. The workbench draws the ask from `Rows::asked` (told through `on_asking`) and changes nothing of the rows' machine or the table's paging for it: keep it so.
- **Every replace of a table's rows outside `table::land` goes through `table::replace`** (`lose`, a task's stored table or index given to its view): `Rows::replaced` counts them, and a row's values read across one answer as their caller says (`Workbench::row_values`, `Moved`). Never call the table's `replace_rows` directly.
- **`Rows` keeps a weak reference to each page it hands the table,** so a row the table holds is read from its page (`Rows::loaded`): no copy, and nothing once the table drops it.
- **A sort keeps the rows on screen while its copy builds** (`docs/DECISIONS.md`, "Scope", 2026-12-01). `Rows` keeps only what's built for it, by `rows::JobId` (`forget` does nothing the second time), and gives it to the table in one update, rows and sort together (`table::land`). `Rows` is generic over the engine's runner, so its tests drive it with a fake.
- **The icons are embedded** (`icons`): the table loads a path at the call that sets it, so never a fetched asset. `type_name` is the one place a column's type is named for a badge. `settle` holds the table's settings for the menus and the popover; `publish` turns the table's events into marks and probes.

## Its check

- **What a sort draws while its copy builds, by hand** (`node apps/tycho/perf/sort-rows.ts [url] [--only x3,csv]`, from the repo root, on the release build's preview; steps in its header): a frame drawn short while the copy builds fails it, and so does a notice after the arrow. Run it after a change to how a sort's copy is built or applied.
