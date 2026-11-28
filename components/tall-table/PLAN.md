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
| M27 | Column summaries in the header, and the footer row | Active, opened 2026-11-27: part A, the research |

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

Spec rows with research questions, not specs yet; each one's research settles them, and may end it ("How a candidate is assessed", above). None is drafted now: Tycho's asks for its first release are milestones (the header icon M22, the popover for cut text M23, touch presses M24, the fit as a call M25), and column summaries in the header, with the footer row, is the active one (M27); every other candidate waits for a host ("Notes").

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
- **Notes:** TanStack's (`row.pin('top' | 'bottom')`, state `{ top, bottom }` of row ids, `getTopRows`/`getCenterRows`/`getBottomRows`; `keepPinnedRows`, on by default, keeps a pinned row in view when a filter drops it) pins rows by id. The table has no row identity: research first. Whether the footer row stands in for it is M27's question ("Active milestone", A3)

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
| Tycho | Column summaries in the header | Its column profile's strip, asked 2026-11-27 once its panel's profile proved fast enough; ships only if a full row of strips on a 42 M-row file settles in a few seconds | M27 ("Active milestone"): its research first | *Not ready* |
| Tycho | The footer row | Its pivot's totals row, a view's totals kept in view; asked 2026-11-27 so it's researched with the strip (the owner's choice), ahead of its "Pivot" | M27, with the strip | *Not ready* |
| Tycho | Row marks | The investigator's bookmarks and tags, after its first release | Not planned ("Notes"), with row pinning's research | *Not ready* |
| Tycho | The sort arrow's color, set by the host | Headers A draws the sorted column's arrow in the accent; the table draws it in the header's text color. Not urgent, but before Tycho's first release ships | "Follow-ups to built features" ("The sort arrow's color") | *Not ready* |

Every earlier ask is built and *Ready* in its app's PLAN.

---

## Active milestone

### M27: column summaries in the header, and the footer row (opened 2026-11-27)

**What it adds** (two Cargo features, off by default; their names settled in part A, proposed `header-strip` and `footer`): two rows outside the body's f64 index, drawn at the columns' widths from values the host gives. **The strip**, under each column's header: a small histogram, a bar of shares, or a short note, with a placeholder and a muted look for a summary still being read, and its press through `clicks`. **The footer row**, under the body and kept in view as the rows scroll: a cell per column, formatted as its column's (`format`). Asked by Tycho: the strip on 2026-11-27, once its columns panel's profile proved fast enough (Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-27); the footer row for its pivot's totals, asked in the same session so the two siblings are researched once (the owner's choice, 2026-11-27, which brings forward Tycho's plan to ask when its "Pivot" opens). The table draws; it never reads a profile or a total: what the strip and the footer hold, and when they're read again, are the host's ("The dividing line").

**What the design draws** (Tycho's [design canvas](https://claude.ai/artifact/CR8skvUDrUsVxE4zXJtRmK); the table follows it, a gap spec'd and decided in part A, never silent):
- **The strip** (the Columns page's Headers B; the Profile page's Strip 1 to 3): 18 px under the header's 30 px row, the header's bottom padding 7 px, inside the cell's 10 px side padding. Three kinds by column: a **histogram** for a number or a time (12 to 16 bins, bars 1 px apart with 1 px corners, heights to 18 px, the column's type color at 60%); a **bar of shares** for a text column with few values (one 6 px bar of up to five segments 1 px apart, 2 px corners, the type color from 75% down by 16% a segment, the last "the rest"); a **note** for a text column with many values ("28,694 distinct", "unique"; 10.5 px, `muted_foreground`). **Stages:** at once, placeholders (a histogram's 12 bars or a share bar at 5–6 px in a border color); a sample's, the same marks at 45% of their strength, a note prefixed "about"; every row's, full strength. While the view itself loads, one 6 px bar in the border color. The design draws no null share in the strip: the candidate's "a null share" is part A's question, settled with the owner if kept.
- **The footer row** (the Pivot page's "Later: a totals row" board): 28 px, as a body row; `background` one step up (the board's `bg1`), a top border a step stronger than the row lines; the gutter's cell empty; each cell its column's alignment and format at weight 500; the first column a label ("All 122 groups"). Pinned to the table's bottom, over the horizontal scrollbar, wherever the rows are scrolled.

**What Tycho has settled, which the research takes as given:** the profile's three stages and their costs (root [`docs/research/tycho-workbench.md`](../../docs/research/tycho-workbench.md), "The column profile's cost"); the strip "ships only if a full row of strips on `drop/asteroids-x27.parquet` (42 M rows) settles in a few seconds without slowing Tycho's panel profile or the table"; the footer is the view's totals and never a selection's (a selection's summary is a line in Tycho's status bar), and a total of an average is the average of every row ("Grouping and the pivot").

**Split into parts,** one session each, in order. Each part ends with its notes in `perf/results/` (where it measures) and `docs/LESSONS.md`. The milestone closes after part D; part A may end either row (or both) with a decision, and the parts for a row it ends are dropped.

- **A. Research and spec** (no shipped code). The research section for both rows together, the host's real case timed, the decisions, this spec's API and checks tightened. Checks A1–A3.
- **B. The strip, built and tested,** if part A keeps it. Checks B1–B4.
- **C. The footer row, built and tested,** if part A keeps it; built on what B shares with it (the row outside the index, its layout by place), or B on C's if A orders them the other way. Checks C1–C3.
- **D. The cost and the close.** Checks D1–D3.

**Done when:**
- [ ] **A1. The host's case, timed:** in DuckDB-Wasm on Tycho's release build in Chromium, the strip's queries on `drop/asteroids-x27.parquet` for every column in a 1440 px view at once, unfiltered and while a filter runs: one query a column against one pass over the sample for every visible column; what's free first (the footer's range and nulls, Parquet's row-group statistics as a rough histogram, a dictionary's values); a text column with many values as a distinct estimate alone (DuckDB's approximate count); a time budget a query; and a page read and Tycho's panel profile beside them (A2's background lane). The verdict on "ships only if", with the owner: kept, kept in a narrower form, or ended with a decision (and the footer row goes on alone). The timings are research's, in root [`docs/research/tycho-workbench.md`](../../docs/research/tycho-workbench.md), "The column profile's cost", not a Tycho measurement (Tycho records none).
- [ ] **A2. The research and the spec:** a section in root [`docs/research/tall-table-features.md`](../../docs/research/tall-table-features.md) for both rows: the prior art (TanStack's column `footer`, a render slot with no rows; `DataTable`'s; Quak's and Observable's header summaries); one feature or two, and what they share (a row outside the index at the header's widths, `pin`'s run, `reorder`'s and `hide`'s places, `resize`'s drag, `group-headers`' rows over them, `density`'s sizes); what the host gives (a summary's kinds as data the table draws, its stage, its color, `Stop`s as `custom-cells`' and `header-icon`'s come in) and how it changes one column without `set_columns`; what a summary does across a sort, `replace_rows`, `set_columns`, a move, and a hide; the strip's press (`clicks`, with `header-icon`'s and `sort`'s presses beside it) and a footer cell's (`select`? `copy`? `popover`?); the footer and the f64 scroll (the body's height less the footer's, the last row reachable, `follow`'s tail); the frame-work risk at the wide shape's 500 columns; the canvas gaps (a strip's shape and a total said to a screen reader, Ctrl+F); and the design's gaps above. Its decisions in `docs/DECISIONS.md`, "Features"; this spec's API, rules, and checks B and C tightened; Tycho told of each decision that reaches its side.
- [ ] **A3. Row pinning read against it:** whether the footer row is row pinning's stand-in ("Notes", "Row pinning"), answered by the research, its note revised to say so either way.
- [ ] **B1. The base unchanged:** `just tall-table test`, `lint`, and `pairs` pass; `size` shows none of the strip's symbols in the base, and `size --against <A's commit>` reports the base unchanged.
- [ ] **B2. The strip, natively:** window tests for each rule the spec settles (each kind drawn at its column's width; each stage; a column with no summary; the values set and changed for one column; across a sort, `replace_rows`, `set_columns`, a move, a hide, `pin`'s run, `resize`'s drag, `group-headers`, `density`; its press reported, and none for a press that's another feature's), each guard's test failing without it.
- [ ] **B3. The random test:** its step after the last one's, no existing case's draw changed, a planted bug failing its invariant; the soak only if B touches the paging (CLAUDE.md, rule 5).
- [ ] **B4. The host draws it:** the bare host's switch and hooks (the strip at each stage, a summary changed, its press read), so `size`, `perf`, and `smoke` measure it.
- [ ] **C1. The base unchanged,** as B1, for the footer.
- [ ] **C2. The footer, natively:** window tests for each rule the spec settles (kept in view at every scroll, the last body row reachable above it, `follow`'s tail with it on, its cells formatted as their columns', a label in the first column, across the same changes as B2), each guard's test failing without it; the random test's step as B3, the soak if the footer changes the body's height in the paging.
- [ ] **C3. The host draws it,** as B4.
- [ ] **D1. Its cost:** each feature's bytes alone and with every feature, against the base, in a `perf/results/` note, and each app that builds the table in its own `perf/results/` (root `CLAUDE.md`, rule 1); frame work in the protocol's scroll and a fling at the wide shape with a strip on every column and the footer on, against neither, within the spread (else a decision on what's cached).
- [ ] **D2. In the browsers:** `just tall-table smoke` draws the strip at each stage and the footer at the bottom while scrolling, and presses what's pressable, in Chromium, Firefox, and WebKit; the reference screens saved.
- [ ] **D3. The README and waiting apps:** the README's sections, API lines, Features rows and costs, the `DataTable` and TanStack tables' rows, the Canvas tradeoffs; Tycho's "Waiting on" rows flipped to *Ready* (2026-…, tall-table M27).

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
