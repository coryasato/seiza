---
paths:
  - "apps/tycho/crate/src/summary.rs"
  - "apps/tycho/crate/src/summary/**"
  - "apps/tycho/crate/src/workbench/summing.rs"
  - "apps/tycho/web/src/frame/summary.tsx"
  - "apps/tycho/data/summary-check.ts"
  - "apps/tycho/perf/summary.ts"
  - "apps/tycho/perf/selection.ts"
---

# The selection's summary and density (Tycho)

The readout at the status bar's right end (the selected cells' count, sum, average, least, and greatest), the density menu beside it, and their checks. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/summary.rs` is the summary's SQL and its read** (natively tested; `docs/DECISIONS.md`, "Scope", 2026-12-08, "How the selection's summary is read, and when"): `Selected` (the range's rows and its shown columns, a hidden one skipped as a copy skips it), its query over the range's rows as the view addresses them (`crate/src/view_rows.rs`, `ViewRows::range_rows`), and `Summary`. **Under a filter the range is the index's slice bounds, then the filter's `CASE` again over the rows between them, never the page read's join,** whose hash is the range's size (1.5 GiB on the 1 GB file). **But over "Show all rows" a range of up to `view_rows::SLICE_MOST` rows (4 million) is kept by the slice's own row numbers,** its condition being the whole grouping again (`Filtered::rereads`, set by `filter_job_over`; `docs/DECISIONS.md`, "Scope", 2026-12-29); past that, and on a remote file, whose figure counts the condition's columns, by the condition. A sum of integers and decimals is exact, the columns' sums added at the widest scale; an exact sum past 38 digits fails DuckDB's query, so `overflowed` reads its words and `sql_in_doubles` is sent in its place.
- **What's read when is one pure type, `crate/src/summary/readout.rs`** (natively tested), held in the view's slot as a view's rows' and totals' machines are; `crate/src/workbench/summing.rs` sends it events and carries out its effects. **The query runs in the engine's background with no task and no admission,** one out at a time, 150 ms after the selection settles (`SETTLE`), the latest canceling the one before, canceled as it's dropped (a park, the view or file closed, a stop). A pivot's query names the stored table's columns (`Controller::sql_columns`), never their labels. **On a remote file a read past the line waits for the press, at any range** (the ledger's `Summary` ask, one read, spent by it: `Event::Asks`, then `Event::Allow` from `App.summary_fetch` by the ask's id and bytes, `Workbench::summary_allow`; the workbench's `summary_figure` and `summary_asks`), its ask the readout's `ask`: its figure is its columns, the filters', and "Show all rows"' condition's over the row groups its range's rows lie in (`Rows::range_groups`, `fetch::Layout::columns_in`). An exact sum's overflow past the line doesn't send its read in doubles: it asks again for it (`ask_in_doubles`). **A CSV's figures wait for `IngestState::Loading` alone,** never `busy()`, which a grouping's build also sets. Its words (`ReadoutView`: the head, `steady`, the counts, the figures, the wait) are the crate's; every figure is written as its column's cells are (`totals::written`), but for the sum, always grouped in thousands (`figures`), a float fitted to `FIGURE_CHARS` (10) by the table's rule, its exact text the tooltip.
- **Density is `table::Density`,** a GPUI global, one for the page until a reload: every table takes it as it's made (`table::new`), and `Workbench::set_density` sets it on every view's table, shown and parked. Compact is 22 px rows and 12 px text (`docs/DECISIONS.md`, "Scope", 2026-12-08). **The totals row follows its padding** (`Density::cell_padding`, the table's crate-private `Sizes::pad` ported: a change there is made here too).

## On the page (`web/src/frame/summary.tsx`)

- `Readout` draws the frame's `readout`, the ring and "reading…" once a read has taken 0.4 s; `view.tsx`'s `StatusBar` draws the workbench's line in its place while it's up. **`SpokenReadout` is the one live region,** set 150 ms after `steady` changes, never on a whole column's count growing with a CSV's chunks; it keeps the readout while the workbench's line is up. One cell selected is said with its value, column, and row (`ReadoutView::cell`, `Readout::one_cell`; `summary.tsx`' `said`). It sits beside `TaskNews`, outside the footer a phone hides. `DensityMenu` sets `core.ts`'s density, which sends Comfortable while the page is under 40rem (`max-sm`, where the status bar is hidden) and the setting again over it.

## Its checks

- **A change to the summary's SQL or read runs `just tycho summary-check`** (`data/summary-check.ts` with `crate/src/summary/check.rs`): each kind of range over each source, "Show all rows"' index among them, on native DuckDB, the crate's figures against figures by hand.
- **The readout and density through the page** (`just tycho selection [url] [--only <browsers>] [--csv <path>]`, `perf/selection.ts`; steps in its header): in three browsers, each readout against figures by hand through `?bench`'s bridge, "Show all rows"' over the sample and the CSV too, with which way each of its queries was read, and Compact across views, a phone's width, the next file, and a reload. It needs `data/drop/asteroids-x6.csv` (`just tycho drop-files x6.csv`): a smaller CSV is loaded before Firefox's presses. Its hand reads the CSV through the app's own union of the chunk tables, so it also checks that union holds in WebKit's stack (`sql::union_all`). Run it on the release build after a change to the readout, density, or what the workbench sends.
- **The summary's SQL, timed, by hand** (`just tycho summary`, `perf/summary.ts`; `perf/CLAUDE.md`): before changing how a range's rows are read.
