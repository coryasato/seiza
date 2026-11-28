# PLAN.md — tall-table

What's next for the tall table: the candidates for its next features, the active milestone's "done when" checks, long-term goals, and open questions. Only what's still open lives here. It's the one list of the table's features to come: an app adopts one as a milestone of its own and links here, and never restates the spec.

**Goal:** the table's own features on its f64-row scroll model, each a Cargo feature off by default, so a host pays only for what it turns on. `DataTable`'s interactions are built (how each differs, and what wasn't carried over: [`README.md`](README.md), "How it differs from `DataTable`"); what comes next is a candidate from `DataTable`'s later releases or from TanStack Table, each researched before it's built ("Candidates", below). The observatory adds a feature level only for a feature both its sides build (`.claude/rules/comparison-protocol.md`).

**Where everything else lives:** what it offers today, and how it compares with `DataTable` and TanStack Table, in [`README.md`](README.md); its rules and architecture in [`CLAUDE.md`](CLAUDE.md); how a feature's cost is measured in [`perf/CLAUDE.md`](perf/CLAUDE.md), "Measuring a feature"; finished milestones in [`docs/milestones.md`](docs/milestones.md); decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md) (why this file exists: root [`docs/DECISIONS.md`](../../docs/DECISIONS.md), "Repo structure", 2026-10-23); surprises in [`docs/LESSONS.md`](docs/LESSONS.md); what it measures of itself in `perf/results/`.

---

## Status

M1–M26, the two hardenings (between M7 and M8, and after M17), and the public API's review are done, the last on 2026-11-24: `DataTable`'s features, the observatory's and Kirkwood's asks, their follow-ups, the features tested together, `replace_rows`, the table's part of Tycho's filters, `hide`, its column visibility, `find`, its search that keeps every row, `popover`, a cell's full value with a button to the host's view of its row, `header-icon`, a column's icon the host sets, its press reported, the popover's three settings (the cue and Enter on a cut text alone, a cue that fades with a mark for the open cell, a button the popover's width), with a long value's cell drawn from its start, and `clicks`' header tap, a finger's tap on a header's arrow or band its header's press, `resize`'s fit as a call a host makes, and `select`'s selection in view as a call ([`docs/milestones.md`](docs/milestones.md)).

| Milestone | Title | Status |
|---|---|---|
| M26 | The selection in view, as a call | Done 2026-11-24 |
| M27 | Column summaries in the header, and the footer row | Active, opened 2026-11-27: part A done (the header strip ended), part C done 2026-11-28 (the footer built), part D next |

Next: none after it; every other candidate waits for a host ("Candidates").

**Closing a milestone:** every "done when" check passes; a milestone that changed the paging has passed `just tall-table soak` on its final build (`CLAUDE.md`, rule 5); the numbers are in `perf/results/` with a note; new decisions are in `docs/DECISIONS.md`; a `docs/LESSONS.md` entry links the note; the README's Features table has the feature's row and cost, and its comparison tables the feature's row; and the spec and evidence move from here to the end of `docs/milestones.md`, leaving one row above. For a feature, also flip its row in each app's "Waiting on" table (listed under "Who's waiting", below) to *Ready* (the date and the milestone); each app adopts it in a milestone of its own.

---

## Candidates

**The dividing line.** The engine (DuckDB, or whatever source a host uses) decides which rows exist and in what order. The table decides how they're shown, and reacts when the meaning of a row index changes. The table never knows SQL. Every candidate is judged by it: its *Table's part* is what the table would build, and its *Engine's or host's part* what stays outside it (a source's query, a host's UI). A candidate whose part is all outside isn't the table's. Decided 2026-11-16 ([`docs/DECISIONS.md`](docs/DECISIONS.md), "Features").

**How a candidate is assessed:** its research comes first, as every feature's did ("Long-term goals"), and weighs its pros and cons for this table; a milestone's part A that finds it shouldn't be built closes the milestone with a decision and nothing built. Once built, its cost is measured in the bare host as any feature's. A drafted candidate whose research is needed before other work moves up, with a decision.

**Where candidates come from:**
- **`DataTable`'s later releases:** at each gpui-kit bump, its `src/table/` is read for what's new (`.claude/rules/toolchain.md`); each new feature gets a row in the README's "How it differs from `DataTable`" (same, differs, or not built), and one worth building a row here. Right-pinned columns (gpui-kit 0.9.1) is the first.
- **TanStack Table (v8):** what it does that `DataTable` lacks or does narrower, since people reach for it in a data grid. Its features and where each stands: the README's "TanStack Table's features".
- **An app's ask**, which moves ahead of the rest ("Who's waiting").

### Drafted

Spec rows with research questions, not specs yet; each one's research settles them, and may end it ("How a candidate is assessed", above). None is drafted now: Tycho's asks for its first release are milestones (the header icon M22, the popover for cut text M23, touch presses M24, the fit as a call M25), and the footer row is the active one (M27; the header strip it was researched with was ended there); every other candidate waits for a host ("Notes").

### Notes

Not planned; each waits for a host to ask, and is researched as any candidate is. None is built past what its note says: a candidate leaves this list when its milestone opens (Tycho's header icon was M22, its popover for cut text M23, and touch presses M24, all built; the footer row is M27's). Global filtering left it built: its table's part was `replace_rows` alone (M18), and the README's "TanStack Table's features" has its row.

#### Reading the shown columns only

A source told which columns are shown reads fewer.

- **Table's part:** Telling the delegate the shown columns (off unless the source asks); a show re-reads every loaded page without a flash (`live`'s re-read); a copy reads only what it writes
- **Engine's or host's part:** The page query's column list (`sql.json` grows a case)
- **Notes:** Left out of M19 (2026-11-18, [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features"): it changes what a page holds and reaches the paging, the cache's bytes, and the soak. Researched if Tycho measures a wide file's page reads as its cost; weighed with "Pages of the visible columns only" ("Open questions"), its sideways twin

#### Column filtering

A predicate per column; the row count follows.

- **Table's part:** Built: `replace_rows` (M18, closed 2026-11-18), which is all a filter needs of the table. Still open, only if a host asks: a filter control drawn in a header, which `header-icon` (M22, closed 2026-11-21) may already be: an icon whose path or color the host changes, its press an event of its own
- **Engine's or host's part:** The `WHERE`, the new `count(*)`, pages over the filtered rows; the filter's UI and its state
- **Notes:** Like `sort`, a source paging by row-group range can't page a filtered result; how it does is the source's (the DuckDB engine's research, as `sort`'s was). Tycho's ask is met (M18, closed 2026-11-18); the header control is built only if it asks for one. Advice for that research: start from `header-icon`'s decisions ([`docs/DECISIONS.md`](docs/DECISIONS.md), "Features", 2026-11-21): a "filtered" state is another path or color (`set_column_icon`), the press is reported on release with the icon's bounds for a host's popover, and a new `ClickTarget` was weighed and rejected there. What's left to weigh is a second icon in one header, and a public reader of a header cell's bounds if a host needs one with no press

#### Multi-column sort

Sort by several columns, Shift-click to add; priority numbers on the arrows.

- **Table's part:** The arrows' Shift-click and their numbers; the list of keys
- **Engine's or host's part:** `ORDER BY a, b`, and its cost
- **Notes:** The API's shape is settled (2026-11-17, [`docs/DECISIONS.md`](docs/DECISIONS.md), "Component API"): the delegate's `sort`, `sort()`, `set_sort`, `Sorted`, and `SortRefused` carry a list of keys, and the table sorts by one at most (`set_sort` refuses two, the state holds one). Left for the feature, each to research: the state's list, what the arrows draw (a priority, with no room in the box today), what a plain click does to a two-key sort, what `set_columns` keeps when one key's column is gone, the bridge's published shape (the first key today), and the cost in a source (`ORDER BY a, b`). It waits for a host

#### Right-pinned columns

Columns fixed at the right.

- **Table's part:** An extension of `pin`, which is left only
- **Engine's or host's part:** —
- **Notes:** Only if a host asks. How `DataTable` does it (`ColumnFixed::Right`, `fixed_right`, since gpui-kit 0.9.1): [the 0.9.1 note](perf/results/2026-11-10-gpui-kit-0.9.1.md)

#### Row pinning

Data rows kept at the top or bottom while the rest scroll.

- **Table's part:** Rows drawn above or below the body, outside the scroll, read apart from the pages
- **Engine's or host's part:** Which rows are pinned, held by an identity the source gives, since the table knows only indices and `sort` (or `replace_rows`) changes what an index means
- **Notes:** TanStack's (`row.pin('top' | 'bottom')`, state `{ top, bottom }` of row ids, `getTopRows`/`getCenterRows`/`getBottomRows`; `keepPinnedRows`, on by default, keeps a pinned row in view when a filter drops it) pins rows by id. The table has no row identity: research first. The footer row (`footer`, M27) stands in for a summary row kept in view, its values the host's, and a host can show one row's values there meanwhile; it isn't a pinned data row (no index, no selection, no copy), so this stays a candidate (2026-11-27, [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features")

#### Tree rows

A flattened list in which expanding a row inserts its children below it, with an indent and a disclosure arrow, at the fixed row height.

- **Table's part:** The indent, the arrow, and its press; a row's depth and whether it's open, from the page; an insert of *k* rows after row *r* (every index past *r* shifts: the pages after it are re-read or moved, what's kept by index past it moved)
- **Engine's or host's part:** Which rows exist, open or closed, in order (`GROUP BY`, a parent's children); a group's sums
- **Notes:** Merges TanStack's grouping and aggregation and expanding. Its gap is the insert mid-list, which `set_rows` (the tail) and `replace_rows` (everything) don't cover. **Ruled out:** detail panels of variable height: they break the uniform f64 row index every scroll, jump, and page is built on (a cell's full value is the cell popover's, `popover`). Tycho's grouping starts as a new table (`replace_rows` with `set_columns`: the root's research, "`replace_rows`"); tree rows only if it asks for groups expanded in place

#### Row marks

Bookmarks or tags on rows, drawn in the row-number gutter.

- **Table's part:** The mark drawn in the gutter, and its press through `clicks`
- **Engine's or host's part:** Which rows are marked, held by an identity the source gives, and what a mark means (a tag, a note)
- **Notes:** Tycho's ask, after its first release. The same gap as row pinning: the table knows only indices, and `sort` or `replace_rows` changes what an index means. Researched with row pinning, so row identity is settled once for both

### Not the table's, not listed, and editing

**Not the table's:** faceting (each column's distinct values, or its min and max, for a filter's UI) is aggregate queries and a host's UI; the table has no part in it.

Not listed: TanStack's pagination (the table scrolls instead) and fuzzy filtering (a kind of global filtering, the source's query through `replace_rows`).

**Editing is not on the list** (the table is read-only, and a paste lands in another app, which undoes it). If editing or paste-into-cells is ever added, undo and redo come in the same milestone, not after: a mistaken paste needs a quick remedy (noted 2026-10-26).

### Who's waiting

Only this file builds the table's features, whichever app asks (root `CLAUDE.md`, "Docs: one home per fact"). An app that needs one keeps a row in its PLAN's "Waiting on" table; closing the feature's milestone flips that row to *Ready*. When an app asks for a new feature, it gets a row under "Candidates" and one here.

In the order they're built:

| App | Asks for | Why | Built in | Status |
|---|---|---|---|---|
| Tycho ([its PLAN](../../apps/tycho/PLAN.md), "Waiting on") | Multi-column sort | Its sort editor as a list, after its first release | Not planned ("Notes") | *Not ready* |
| Tycho | The footer row | Its pivot's totals row, a view's totals kept in view; asked 2026-11-27 so it's researched with the strip (the owner's choice), ahead of its "Pivot" | M27 ("Active milestone"), parts C and D | *Not ready* |
| Tycho | Row marks | The investigator's bookmarks and tags, after its first release | Not planned ("Notes"), with row pinning's research | *Not ready* |
| Tycho | The sort arrow's color, set by the host | Headers A draws the sorted column's arrow in the accent; the table draws it in the header's text color. Not urgent, but before Tycho's first release ships | "Follow-ups to built features" ("The sort arrow's color") | *Not ready* |

Every earlier ask is built and *Ready* in its app's PLAN.

---

## Active milestone

### M27: column summaries in the header, and the footer row (opened 2026-11-27)

**What it adds** (one Cargo feature, `footer`, off by default): **the footer row**, under the body and kept in view as the rows scroll, a cell per column from values the host gives, drawn as its column's cells. Asked by Tycho for its pivot's totals, with the header strip, so the two siblings were researched once (the owner's choice, 2026-11-27). **The header strip is ended** (part A, the owner's choice, 2026-11-27: [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features"): on Tycho's 42 M-row file its profile of a 1440 px view's columns took 42 s to every sample, against the "few seconds" it was asked on, so nothing of it is built and its parts are dropped. The research for both, the strip's timings, and the footer's design: root [`docs/research/tall-table-features.md`](../../docs/research/tall-table-features.md), "Column summaries in the header, and the footer row (`footer`)". The table draws; it never reads a total: what the footer holds, and when it's set again, is the host's ("The dividing line").

**The spec** (the research's decisions, [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features", 2026-11-27):
- **The host's values:** `set_footer(Option<Vec<CellValue<'static>>>)`, a value a column by index (as `set_columns`' list), `None` taking the row away; a shorter list leaves the rest blank, a longer one is cut at draw; `footer()` gives back what was set. No event. Kept across a sort, `replace_rows`, `set_rows`, a move, a hide, a resize, and `set_columns`.
- **Drawn** as the design draws it (Tycho's [design canvas](https://claude.ai/artifact/CR8skvUDrUsVxE4zXJtRmK), the Pivot page's totals board): in the body, under its rows and over the horizontal scrollbar, a row at the row height (`sizes()`), the gutter's cell empty, `table_foot` behind and `table_foot_foreground`, a 1 px top border in `border`, each value at weight 500 in its column's alignment, digits, and `format` (a `Text` cut to its column, `Null` muted), drawn by `cells_text`; `pin`'s run kept at the left with its edge line; a hidden column's value not drawn; the first column's label the host's `Text` ("All 122 groups").
- **The scroll:** `viewport()` subtracts the footer, so the rows fit what's left (`fit_viewport`), the last row ends at the footer's top at the scroll's end, the vertical track ends there, and `follow`'s tail stays in sight above it; set or removed while following, the bottom stays where it was. No index changes; no page is read for it.
- **Its presses and text:** a cut value's tooltip, as a body cell's; with `clicks`, `ClickTarget::Footer(place)` (its gutter cell `Blank`). No selection (a press selects nothing and starts no drag, no tint, a drag-select clamps at the last visible row), no `copy`, no `popover`, no `find`; no move or resize from a press there.
- **Probes:** `TallTableLayout::footer` (its top and height in the body) and its drawn values as `CellProbe`s marked as the footer's.

**What Tycho has settled, which the build takes as given:** the footer is the view's totals and never a selection's (a selection's summary is a line in Tycho's status bar), and a total of an average is the average of every row (root [`docs/research/tycho-workbench.md`](../../docs/research/tycho-workbench.md), "Grouping and the pivot"): both the host's.

**Split into parts,** one session each, in order. Each part ends with its notes in `perf/results/` (where it measures) and `docs/LESSONS.md`. Part B (the strip) is dropped: part A ended it.

- **A. Research and spec** (no shipped code). *Done 2026-11-27:* the strip ended with a decision, the footer spec'd. Checks A1–A3.
- **C. The footer row, built and tested:** the feature, its setter and reader, the drawing, the viewport, the tooltip, `clicks`' target, the probes, the docs, the window tests, the random test's step, the bare host's switch and hooks, the soak, `pairs`. Checks C1–C4. *Done 2026-11-28.*
- **D. The cost and the close.** Checks D1–D3.

**Done when:**
- [x] **A1. The host's case, timed:** the strip's queries on `drop/asteroids-x27.parquet` for every column in a 1440 px view at once, unfiltered and while a filter runs, against one pass, what's free, a distinct estimate, and a page read and Tycho's profile beside them; the verdict with the owner. *Evidence (2026-11-27):* Tycho's release build, headless Chromium, an Apple M1, through `?bench`'s bridge (a scratchpad script, thrown away): the view's 10 columns (4 numbers, 3 few-valued text, 3 many-valued) as Tycho's profile reached every sample at 42.1 s and every row at 58.7 s; a sample's shape a query a column 20.5 s in all, one pass 17.2 s, one pass without the many-valued text 5.8 s (filtered 5.8 s); the footer's range and nulls 0.10–0.26 s; row-group statistics a histogram only of the file's ordered column (total variation 0.03 against 0.13–0.89); the approximate distinct count 5.7 s against the exact 7.1 s, 4–13% off; a page read beside a background pass 0.54–0.73 s against 0.50 s alone (every number, and all 18 columns and ×3 beside them: root [`docs/research/tycho-workbench.md`](../../docs/research/tycho-workbench.md), "The column profile's cost"). **The verdict, the owner's: the strip is ended**, offered beside the narrower form and a build for small files only; the footer goes on alone.
- [x] **A2. The research and the spec:** *Evidence (2026-11-27):* root [`docs/research/tall-table-features.md`](../../docs/research/tall-table-features.md), "Column summaries in the header, and the footer row (`footer`)": the prior art (TanStack's footer slot and row pinning, gpui-kit's `TableFooter` and its `table_foot` tokens, `DataTable` with none, the header summaries of Quak and others), the timed case and the verdict, the strip's settled questions kept for a later ask, and the footer's design (what the host gives, where it's drawn, the f64 scroll and `follow`, its presses, every built feature, frame-work risk, canvas gaps, the random test); five decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features", 2026-11-27, four of them the owner's choices (two features, the strip's press, the footer's tooltip and press, no null share) and the verdict; the spec above and checks C tightened; Tycho told (its PLAN's "Waiting on", its `docs/DECISIONS.md`, "Scope", 2026-11-27).
- [x] **A3. Row pinning read against it:** *Evidence (2026-11-27):* the research's "Is the footer row pinning's stand-in?": for a summary row kept in view, yes; for a data row pinned by id, no, since that needs the row identity the table lacks. Its note ("Notes", "Row pinning") revised to say so; a decision in [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features", 2026-11-27.
- [x] **C1. The base unchanged:** `just tall-table test`, `lint`, and `pairs` pass; `size` shows none of the footer's symbols in the base, and `size --against <part A's commit>` reports the base unchanged. *Evidence (2026-11-28, [`perf/results/2026-11-28-m27-c.md`](perf/results/2026-11-28-m27-c.md)):* on the code review's fixes, `test` (every feature off, each alone, `footer` among them, and all on), `lint`, and the whole `pairs` (18 features: 169 clippy builds, 127 pairs' tests, 169 rustdoc builds, 3,244 s) pass; `size --against 391fc85` reads the base 9,849.3 KiB after wasm-opt at both, and `seiza_tall_table5state6footer` in no build but `footer`'s (10 symbols). Each base site compiles as before without the feature (`viewport()`'s `bar_y`, the hover's `same`, `decide_tooltip`'s `on_row`, the layers' `rows_bottom`, `forget_row_hover`).
- [x] **C2. The footer, natively:** window tests, each guard's failing without it: its values drawn at their columns' places, widths, alignments, digits, and formats, a cut text, `Null`, the label, a blank past a short list, the gutter empty; kept in view at the top, the middle, and the end of the scroll, the last row ending at its top there and reachable by keys, `jump_to`, and the scrollbar, the vertical track ending at its top; set and removed (the rows refitted, no page read for it), and while following (`follow`'s tail in sight above it, the bottom kept); kept across a sort, `replace_rows`, `set_rows`, `set_columns` (cut to the new columns), a move (`reorder`, by index), a hide, `resize`'s drag, `pin`'s run and its edge line, `group-headers`, and `density`'s sizes; the tooltip of a cut value and none of a whole one; with `clicks`, `Footer(place)` for a press, a double press, and a context press, `Blank` on its gutter cell; with `select`, a press selecting nothing and starting no drag, no tint, a drag-select clamped above it; `copy` writing no footer value; a press there starting no move or resize. Without the feature, every earlier test passes unchanged. *Evidence (2026-11-27):* `src/state/fixtures/footer.rs`, 21 window tests through the element in a host view, all passing alone and all on: each value's box its body cells' (a float right-aligned at its column's digits, the label left, a long text cut, `NULL` muted, nothing past a five-value list on six columns, nothing in the gutter); at the top, the middle, and the end, its values at the viewport's foot and no body text under it; the end reached by `jump_to`, the End key through the bindings, and the scrollbar pressed at its track's foot and dragged past it, the last row's bottom at the footer's top each time, the track `Scrollbar`'s event reports and the thumb ending there; set and removed, a row fewer and back, no page read; new values drawn with no refit; kept across `replace_rows`, `set_rows` (to none), `set_columns` (cut to two), a sort, a move (the label at its column's new place, `reorder`), a hide, `resize`'s drag (the footer cell's width its body cells'), `pin` (the pinned value still, a scrolled one moved and clipped at the run's edge, the edge line drawn), group rows, and `density`'s 40 px row; `format`'s text (`1,234.57`) and its tooltip; the tooltip of a cut text and of a rounded float, none on a whole value, `NULL`, or the label, beside the footer's cell; `Footer(2)` for a press, a double press, and a context press, `Blank` on its gutter cell (`clicks`); no selection or drag from a press, a drag-select's head on the last visible row (`select`); a copy of every row without the label (`copy`); no move from a drag on it (`reorder`), no resize from a press (`resize`); the layout probe's box and none once removed; the cell probes marked; and the control, a viewport that doesn't subtract it, ending the last row under it. One guard the spec didn't name, found by reading: `popover`'s cue target isn't clipped by the cells layer, so on a row the footer half covers it reached under the footer; it's left out there, its test failing without it. `just tall-table test` passes every earlier test unchanged in each build.
- [x] **C3. The random test and the soak:** a step that sets or removes the footer, from a stream of its own after the last one's, no existing case's draw changed; its invariants (no row of the viewport under the footer's top; the last row's bottom at its top at the scroll's end; with `follow` following, the tail drawn after the step) and its control (a viewport that doesn't subtract the footer) failing; `just tall-table soak` passing (CLAUDE.md, rule 5: the footer moves the viewport's height). *Evidence (2026-11-27):* `Step::Footer` from `with_footers` (SHA-384's first word), placed after every other stream; invariant 30 (the viewport's rows fit the body less the scrollbar and a row, none starts under the footer's top, the last ends there at the scroll's end, no body text drawn below it), worked out apart from `viewport()`; the following tail is that check at the end; the control `Unsubtracted` fails at 30 in the all-on run's 48 cases, and every earlier control still fails at its own. The soak's first run failed `header-icon`'s invariant 27 at `SEED=1`, with no footer step in the shrunk case and the same without `footer` built: the first soak to hold `header-icon`'s steps found its zone pressing an icon slid under `pin`'s edge by the last pinned column's band, which the design draws over icons; the zone now skips an icon whose middle a band covers ([`docs/DECISIONS.md`](docs/DECISIONS.md), "Fixtures", 2026-11-27). Then `just tall-table soak` passed, 500 cases on each of `SEED` 1–4 (131, 128, 130, 139 s).
- [x] **C4. The host draws it:** the bare host's switch (`?footer`) and hooks (values set, changed, and removed; a long one cut), so `size`, `perf`, and `smoke` measure it. *Evidence (2026-11-27):* `tall-table-host/footer` (and the bridge's): `?footer` sets `rows::footer_values` before the first frame (the label "All rows", each float column a total its digits round, each later text column a text its cell cuts, `NULL` for the rest; a native test of both shapes), and with `?perf` `__tallTableFooter(values)` sets, changes, or (`null`) removes it, `false` for anything but strings, numbers, and nulls; the bridge writes the layout's `footer` box, each cell's `footer`, and a press's `footer` target; `perf.ts` sets `?footer` when built with it (`--footer off` the control, checked at open against the layout); `size.ts` knows its symbol. Built for wasm32 and clippy-clean. `smoke`'s checks of it are D2's.
- [ ] **D1. Its cost:** the feature's bytes alone and with every feature, against the base, in a `perf/results/` note, and each app that builds the table in its own `perf/results/` (root `CLAUDE.md`, rule 1); frame work in the protocol's scroll and a fling at the wide shape with the footer on, against off, within the spread (else a decision on what's cached).
- [ ] **D2. In the browsers:** `just tall-table smoke` draws the footer at the bottom while scrolling, its tooltip, and its press reported, in Chromium, Firefox, and WebKit; the weight each browser draws the footer at (Regular where only Regular is loaded, every repo app: [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features", 2026-11-27), read off the screens; the reference screens saved.
- [ ] **D3. The README and waiting apps:** the README's section, API lines, Features row and cost, the `DataTable` and TanStack tables' rows (TanStack's "Column footers" built; "Row pinning" naming the footer for a summary row), the Canvas tradeoffs (the footer's values unread by a screen reader and by Ctrl+F), its limits (weight 500 only where the host loads a medium face); Tycho's footer row in "Waiting on" flipped to *Ready* (2026-…, tall-table M27).

---

## Follow-ups to built features

### Bugs

Found by the code review of 2026-11-19 (after `find` closed), a nit; fixed in a session of its own, with a check that fails before its fix. (The review's `find` and harness findings are fixed: [`docs/milestones.md`](docs/milestones.md), "M20 follow-up".)

- **Docs: milestone IDs in the bodies of `docs/DECISIONS.md` entries** ("part A's draft", "Revises check C1's remedy", and others since 2026-10-24), where the root `CLAUDE.md` allows them only in the *[source]* tags. Fix: name the thing in each; and `check-terms` made to read `DECISIONS.md`'s bodies (outside its tags), so it can't drift again.

### A sort's wait

Found on a phone (2026-11-22, by hand, an iPhone 13 in Safari and Chrome): every sort in the bare host froze the table for a noticeable while, its scroll included. Its in-memory source works out a column's order of 1.57 M rows inside the delegate's `sort`, on the main thread, so no frame draws until it returns; the table can show nothing then, an indicator included. Researched before anything's built: how long a sort takes on a phone; whether the bare host sorts off the main thread (or in steps) so its sorts look like a real source's; and whether the table shows a sort in progress (its arrow, the header, or the placeholders already drawn while the first page of the new order is out) for a source that sorts in the background, as Tycho's DuckDB does in a worker. The owner asked for a "working" indicator.

### The sort arrow's color

Asked by Tycho (2026-11-26, its sort's header icons): the table draws every arrow from `table_head_foreground`, at half its alpha on a column at rest and whole when sorted or hovered, so a host can't draw the sorted column's arrow in its accent, as Tycho's Headers A board does. The ask: the arrows' colors from the host, as a feature's theme colors come in, a `Stop` each (the sorted arrow's, and at rest), the defaults today's, so a host that sets nothing draws as now. Small; whether it rides on `SortIcons` or a setter of its own, and whether a glyph's color follows too, is its own session's call.

### A sideways scroll over the header

Found by M24's research (2026-11-22): a wheel or a finger's pan that starts on the header scrolls nothing, since the table's wheel is the body's. With a mouse nobody noticed; at a phone a finger that lands on the header to pan the columns reads as stuck. The base's scroll, not `clicks`'. Built if a host's phone layout needs it (Tycho's hasn't asked): a sideways delta over the header scrolls the columns, a vertical one still nothing, with its size reading on the base.

### `custom-cells`

Built 2026-10-25 ([`docs/milestones.md`](docs/milestones.md), "M2 follow-up"); what's left:

**Later, as notes** (each adds without breaking; built when a host asks):

- **Stepped ramps** (`Ramp::stepped`, the nearest stop, no mix): bucketed heat maps, as Grafana's thresholds are. Not needed for categories: a category mapped to its stop's place (k / (n − 1)) lands on the stop already.
- **A bar-only column** (the text hidden, Excel's "Show Bar Only"): it widens the color-alone tradeoff (README, "Canvas tradeoffs"), since the number is no longer drawn, so the tooltip must show every hovered cell's exact value in it, not only a rounded or cut one, and the README says so.

### Rules in `CLAUDE.md` files that could be checks

Each through `/code-review` as code; once built, its sentence in the `CLAUDE.md` shrinks to a pointer.

- **The served build's gpui-kit** (`perf/CLAUDE.md`, "A build from another commit is labeled with this tree's gpui-kit"): the scripts record `versions` from the lockfile, so an A/B's results are hand-corrected. Shape: each script that writes results records gpui-kit from the served wasm (`shared-web/perf/`'s `wasmCrateVersion`, as the observatory's metric scripts do), and the gotcha goes.
- **`Filled`'s mark lands in the presenting task** (`CLAUDE.md`, rule 4): Tycho's table check asserted it, and was retired with Tycho's measurements on 2026-11-23 (Tycho M11 part A's code review); `smoke` asserts `live`'s and `follow`'s marks and not the base's. Shape: the bare host marks after `Filled` as Tycho did, and `smoke` checks it with `presentedMark` after the first rows and after a scroll that loads a page, in all three browsers.
- **Every length through `sizes()`** (`src/CLAUDE.md`, "Rules"): a row height, padding, or text size read from a constant skips `density`. Shape: a lint in `just tall-table lint` failing on a `px(<literal>)` length in `src/` outside `density.rs`, `column.rs`'s stand-in, and an allowlist.

---

## Next milestones

Specs drafted ahead, so a waiting app can read what's coming; each one's checks are tightened when it becomes active. None is drafted now.

Tycho's asks for its first release, the header icon (M22), the popover for cut text (M23), touch presses (M24), and the fit as a call (M25), and the selection in view (M26) are built ([`docs/milestones.md`](docs/milestones.md)).

---

## Long-term goals

### Research each feature's design before building it

Research opens each feature's milestone, not one study of them all. It's recorded in the root's [`docs/research/tall-table-features.md`](../../docs/research/tall-table-features.md), a section a feature, and covers what applies:

- **Reuse:** whether gpui-kit's pieces can sit on top of the row-based scroll model, or have to be rebuilt.
- **The delegate's calls**, for a feature that reaches the source: what the table asks and how a source answers in pages. The table asks for rows by index; what a source does to answer (an `ORDER BY` over the whole file, a sorted copy, an index) is the source's cost, measured by the engine, and the table's design must never make it hold the whole result.
- **Frame-work risks:** what could cost per frame while scrolling (hit-testing, per-column state, state across 25 M rows), checked with a spike in the bare host when it's unclear.
- **The built features:** how it meets each one already built (`pin`'s count, `select`'s ranges, `copy`, `reorder`, `group-headers`, `sort`), and the fixtures each pins.
- **Canvas gaps:** how it meets the canvas tradeoffs the README tracks (text selection, a11y, Ctrl+F).
- **Layers:** where it draws among the layers: the row's background and stripes; `custom-cells`' fill and bar, with `live`'s flash over the fill; `select`'s tint over those and under the text; the text; the jump's edge over filled cells.

### Readable values in the bare host

Not planned; noted 2026-10-24 after the manual check of `custom-cells`. The host's values are a hash of each cell's row and column, so every run draws the same cells and its numbers are the table's alone. A paint of them is noise: a heat map shows no pattern, and its bars no trend. A by-eye check can only confirm that something drew, not that it drew right.

- **What it would be:** `?values=gradient`, the float columns' values rising steadily down the rows and across the columns (the same ranges, so the paint and the rounding stay realistic). A heat map would then read as a smooth gradient, bars would lengthen row by row and cross zero at a known row, and `?cells=color` would turn from red to green at that row too.
- **How it would help:** a misplaced quad, a ramp mixed out of order, a bar drawn from the wrong edge, or a cell painted from its neighbour's value would show at a glance in the manual check each milestone ends with. Later features would gain the same: a sorted read (`sort`) or a moved column (`reorder`) shows as an unbroken gradient or a visible break.
- **What it must not touch:** the perf runs keep the hashed values, so a feature's cost is never read over data the branch predictor can learn. A gradient is for looking, not measuring.
- **Why not now:** the observatory's wide sheet will show heat and bar cells over real data once it adopts `custom-cells`; build this if a feature's manual check needs it before then.

---

## Open questions

- **Pages of the visible columns only** (two-dimensional paging): a page holds every column of its rows, so at the wide shape's 500 floats it's ~4 MB of Arrow and the 64 MiB cache holds ~16 pages. A page of the visible column range would cut the bytes read, sent, and decoded per frame of a sideways scroll, but it changes the delegate's unit and every paging decision, and a sideways scroll would then read pages too. Noted 2026-10-30 from the observatory's wide sheet, which keeps full-row pages (the same on both sides); worth research only if its data path measures the page's cost as the wide sheet's bottleneck.
- **Vertical cell borders** (`DataTable`'s `bordered`): the base draws row lines but no column lines. Nobody has asked; a wide sheet of heat cells may want them.
