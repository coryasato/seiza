# PLAN.md — tall-table

What's next for the tall table: the candidates for its next features, the active milestone's "done when" checks, long-term goals, and open questions. Only what's still open lives here. It's the one list of the table's features to come: an app adopts one as a milestone of its own and links here, and never restates the spec.

**Goal:** the table's own features on its f64-row scroll model, each a Cargo feature off by default, so a host pays only for what it turns on. `DataTable`'s interactions are built (how each differs, and what wasn't carried over: [`README.md`](README.md), "How it differs from `DataTable`"); what comes next is a candidate from `DataTable`'s later releases or from TanStack Table, each researched before it's built ("Candidates", below). The observatory adds a feature level only for a feature both its sides build (`.claude/rules/comparison-protocol.md`).

**Where everything else lives:** what it offers today, and how it compares with `DataTable` and TanStack Table, in [`README.md`](README.md); its rules and architecture in [`CLAUDE.md`](CLAUDE.md); how a feature's cost is measured in [`perf/CLAUDE.md`](perf/CLAUDE.md), "Measuring a feature"; finished milestones in [`docs/milestones.md`](docs/milestones.md); decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md) (why this file exists: root [`docs/DECISIONS.md`](../../docs/DECISIONS.md), "Repo structure", 2026-10-23); surprises in [`docs/LESSONS.md`](docs/LESSONS.md); what it measures of itself in `perf/results/`.

---

## Status

M1–M29, the two hardenings (between M7 and M8, and after M17), and the public API's review are done, the last on 2026-12-01: `DataTable`'s features, the observatory's and Kirkwood's asks, their follow-ups, the features tested together, `replace_rows`, the table's part of Tycho's filters, `hide`, its column visibility, `find`, its search that keeps every row, `popover`, a cell's full value with a button to the host's view of its row, `header-icon`, a column's icon the host sets, its press reported, the popover's three settings (the cue and Enter on a cut text alone, a cue that fades with a mark for the open cell, a button the popover's width), with a long value's cell drawn from its start, and `clicks`' header tap, a finger's tap on a header's arrow or band its header's press, `resize`'s fit as a call a host makes, `select`'s selection in view as a call, and `footer`, a row of the host's values kept in view under the rows (the header strip researched beside it and ended), `format`'s date forms, a date column drawn as its period, read from the source's ISO text, and `sort`'s arrows in the host's colors ([`docs/milestones.md`](docs/milestones.md)).

| Milestone | Title | Status |
|---|---|---|
| M30 | Paging given with `replace_rows` | Active, opened 2026-12-11: part A done 2026-12-11, part B next |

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

Spec rows with research questions, not specs yet; each one's research settles them, and may end it ("How a candidate is assessed", above). None is drafted now: Tycho's earlier asks for its first release are built (the header icon M22, the popover for cut text M23, touch presses M24, the fit as a call M25, the footer row M27, a date's format M28), paging given with `replace_rows` is the active one (M30), and every other candidate waits for a host ("Notes").

### Notes

Not planned; each waits for a host to ask, and is researched as any candidate is. None is built past what its note says: a candidate leaves this list (or "Drafted") when its milestone opens (Tycho's header icon was M22, its popover for cut text M23, and touch presses M24, all built; the footer row is M27's). Global filtering left it built: its table's part was `replace_rows` alone (M18), and the README's "TanStack Table's features" has its row.

#### Reading the shown columns only

A source told which columns are shown reads fewer.

- **Table's part:** Telling the delegate the shown columns (off unless the source asks); a show re-reads every loaded page without a flash (`live`'s re-read); a copy reads only what it writes
- **Engine's or host's part:** The page query's column list (`sql.json` grows a case)
- **Notes:** Left out of M19 (2026-11-18, [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features"): it changes what a page holds and reaches the paging, the cache's bytes, and the soak. Researched if Tycho measures a wide file's page reads as its cost; weighed with "Pages of the visible columns only" ("Open questions"), its sideways twin. **Tycho measured it (2026-12-11) and asks for it, after its "Open from a URL":** on a 1 GB Parquet file of 18 columns read over a network, its first 8 (what 1440 px shows) cut a sparse filter's 256-row page from 64 to 80 MB to 21 MB and an unfiltered page in the file's middle from 1.39 MB to 0.34 MB; nothing where a page's rows sit in isolated row groups or on the file's first page (its `docs/DECISIONS.md`, "Scope", 2026-12-11). When it's built, a host's figure for a page must count the columns the page reads, pinned ones among them: Tycho asks before a costly page and allows an amount, and a sideways scroll must not fetch columns its ask never counted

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
| Tycho | Paging given with `replace_rows` | A filtered view of a remote file pages 256 rows with no prefetch, and the same view unfiltered 1,024 with prefetch (2026-12-11); its filtered pages wait for it | M30 ("Active milestone") | *Not ready* |
| Tycho | Multi-column sort | Its sort editor as a list, after its first release | Not planned ("Notes") | *Not ready* |
| Tycho | Row marks | The investigator's bookmarks and tags, after its first release | Not planned ("Notes"), with row pinning's research | *Not ready* |
| Tycho | Reading the shown columns only | A remote file's pages read fewer bytes (about 3× fewer on a sparse filter's page, 4× on an unfiltered one in the file's middle); after its "Open from a URL", not waited on | Not planned ("Notes") | *Not ready* |
| Tycho | Its loaded pages given up while it isn't shown, as a call of its own | A parked view's table drops its pages through `live`'s `invalidate_rows` today, which works; a call that needs no `live` would be the fitting one. Not required, and behind every other ask: Tycho isn't waiting on it | "Follow-ups to built features" ("Pages given up while a table isn't shown") | *Not ready* |

Every earlier ask is built and *Ready* in its app's PLAN.

---

## Active milestone

### M30: paging given with `replace_rows` (opened 2026-12-11)

**What it adds** (in the base, no feature: `replace_rows` is): a host that replaces a table's rows gives it new paging with them, whole, applied with the reset `replace_rows` already does (every page forgotten and its read canceled), so the cache is rebuilt at the new page size before any read is planned; and a reader of the paging in effect. `replace_rows` keeps the paging it has, so nothing changes for a host that doesn't ask. The research: root [`docs/research/tall-table-features.md`](../../docs/research/tall-table-features.md), "Paging given with `replace_rows`"; the decisions: [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features" (2026-12-11, part A).

**Asked by** Tycho (2026-12-11), for a filtered view of a Parquet file read over a network: its pages read by their rows, 256 rows a page with no prefetch, while the same view unfiltered keeps 1,024 rows with prefetch. A view's table keeps the paging it was made with, and a filter reaches it through `replace_rows` (its `crate/src/table.rs`' `land`). Its filtered pages wait for this (its `PLAN.md`, "Waiting on"; M28's G4).

**What Tycho has settled, which the research takes as given** (what it measured and why: its `docs/DECISIONS.md`, "Scope", 2026-12-11; the engine's, `engines/duckdb/docs/DECISIONS.md`, "Table source", 2026-12-11): a filtered page on a remote file is read by its rows at 256 rows with no prefetch, since a sparse filter's large page fetches every row group between its first and last row, and an unfiltered one stays at 1,024 with prefetch, since its page sits inside one row group whatever its size. Which paging a set of rows gets is the host's; how its filtered pages are read is the engine's.

```rust
// state/replace.rs: in the base.
impl<D: TallTableDelegate> TallTableState<D> {
    /// `replace_rows`, read from now on `paging`'s way: the cache rebuilt at
    /// its page size, its prefetch, budget, read limit, and settles in effect
    /// from the plan this call makes. `replace_rows` is this with the paging
    /// in effect.
    pub fn replace_rows_with(&mut self, rows: u64, at: ViewAt, paging: Paging, cx: &mut Context<Self>);
}

// state.rs
impl<D: TallTableDelegate> TallTableState<D> {
    /// The paging last given, `new`'s or the last `replace_rows_with`'s, as
    /// given (a page size or read limit of 0 is read as 1).
    pub fn paging(&self) -> Paging;
}
```

**The spec** (why each rule is so: the research and the decisions):

- **Everything `replace_rows` does, unchanged,** in the same order: the count, the sort told again (`sort`), what's kept by row cleared (a copy running fails, a find out is canceled, the hover, the jump's highlight, `live`'s invalidations and flashes, a `Rows` or `Cells` selection), the view at `at`, following as `at` says (`follow`), the reads planned once at the update's end. The paging is taken between forgetting the pages and planning the reads, so no page is read, held, or drawn at the old size after the call, and none at the new size before it.
- **The whole `Paging` applies:** `page_rows` (0 read as 1), `budget_bytes`, and `max_in_flight` (0 read as 1) taken by the emptied cache in place, which keeps what outlives a reset (its draining reads, `live`'s generation and change tracking, its test controls); `prefetch` (0 allowed: the visible pages alone) at each plan; the draining reads still counted against the read limit until they answer, so a lower one holds new reads until enough of them do; `scroll_settle` from the next scroll (the reset drops the running timer), and `drag_settle` at once during a drag (the reset's plan spawns the drag's settle at the new length in place of the running one). Two calls in one update: the last one's paging, the draining reads of both carried. `paging()` returns the `Paging` as given.
- **A read canceled under the old page size** is dropped when it answers, at any page size: its answer is matched to its slot by its request, which is never reused, and it frees its place in flight. No answer from before the call is stored or drawn.
- **A closed table** takes the paging with the count and the view, and reads, cancels, and tells nothing, as `replace_rows`. **Its reset's bug fixed** (the owner's choice, 2026-12-11): with `live`, it kept a loaded page being read again, its rows drawn under indices that now mean other rows; the reset drops that page's rows and keeps its place as a placeholder holding the read, as an unanswered first read is. Its cache then holds only placeholders, and takes the paging as an open one's. In `replace_rows` and its sibling alike.
- **The random test:** `Step::ReplaceWith(u64, u64)`, placed by a stream of its own after every other placed step, in every build, its constant chosen so every existing control is still caught at the default `SEED`: the first number read as `Run::replace` reads its own (the count, the target, the permuted source), and a paging drawn from the second in `case`'s ranges (8 to 64 page rows, 0 to 2 prefetch, 1 to 4 reads in flight, a budget of 2 to 12 pages); the run's paging and its books' page size (`Books::page_rows`) follow it, the count clamped at the new size. Invariant 1 reads each read against the limit in effect when it was sent, and the open count against the larger of the limit in effect and the reads still draining from before it. Negative controls in `pages.rs`: the cache rebuilt at the old page size (`Control::RepageKeepsSize`), and the old read limit kept (`Control::RepageKeepsLimit`).
- **In the base, no feature;** `replace_rows` is `replace_rows_with` with the paging in effect, so its tests cover the rest of the reset for both. The default paging unchanged, so the fixtures' numbers are; `fixtures/paging.json` gains a scenario for the call (its replace scenarios pin `replace.rs`' reads), which the TanStack contender's test skips with the other replace scenarios.

**Split into parts,** one session each, in order (the owner's choice, 2026-12-11). Each part ends with its notes in `perf/results/` (where it measures) and `docs/LESSONS.md`. The milestone closes after part B.

- **A. Research and spec** (no shipped code), done 2026-12-11. Check A1.
- **B. Built, measured, and closed:** the call and the reader, their window tests, the random test's step and controls, the soak, the bare host's hook, the size, the browsers, the README, and the close ("Closing a milestone", above). Checks B1–B5.

**Done when:**

- [x] **A1. The research and the spec:** the research section answers each of the drafted questions (the call's shape, which fields, a read draining under the old size, a copy and a find across it, zero prefetch, the random test and the soak) and reads AG Grid's and TanStack Virtual's; its decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md); the API, spec, and B's checks here; the Drafted row removed (at the open). *Evidence (2026-12-11):* root [`docs/research/tall-table-features.md`](../../docs/research/tall-table-features.md), "Paging given with `replace_rows`", read from the reset, the cache, the state's reads, the delegate's contract, the random test, and Tycho's paging and calls; three decisions in "Features" (2026-12-11), the call's shape, the whole paging, and the reader decided in the owner's forms; a closed table's reset found to keep a `live` page being read again, drawn under indices that mean other rows (confirmed by the cross-check's reading; fixed in B, the owner's choice); the cross-check's findings addressed (a drag's settle, the step's two numbers, what the cache keeps, the settles' and zeros' tests, Tycho's figures pointed to, not copied).
- [ ] **B1. The base:** `just tall-table test` and `lint` pass; `size --against 8f7abfe` (M30's parent; the docs commits between change no code) records what the base gains, its symbols named, in a `perf/results/` note, and each app that builds the table in its own `perf/results/` (root `CLAUDE.md`, rule 1); `pairs --only clippy` and `--only doc` before the code review, and the whole `pairs` after its fixes, only if a `cfg` naming two features is added or moved.
- [ ] **B2. Natively:** window tests in `src/state/fixtures/replace.rs`, each failing without its guard: the first reads after the call at the new page size, at `Top`, `Row`, and `End`; prefetch 0 reading the visible pages alone, at rest and while scrolling; a page size and a read limit of 0 read as 1, `paging()` returning them as given; a lower read limit holding new reads until the draining ones answer, and a higher one sending more at once; a smaller budget evicting by its bytes; a read sent before the call answering after it (loaded, failed, and canceled), dropped and its place freed; two calls in one update, the last one's paging read; `replace_rows` after `replace_rows_with` keeping the new paging; `paging()` before and after; the next scroll's settle at the new length, and a drag held across the call resting at the new drag settle; with `live`, `invalidate_rows`' generation still growing across it, and with `custom-cells` a flash after it; a closed table taking the paging and reading nothing, and with `live` its reset drawing no row of a page being read again (failing before the fix); with `copy`, a copy running failing and one started after reading at the new size; with `find`, a find out canceled; with `follow`, the tail at `End` read at the new size; with `sort`, the source told its sort once, then read at the new size. `fixtures/paging.json`'s scenario for the call, run by `replace.rs`; `just observatory fixtures` after (the contender's test skipping it).
- [ ] **B3. The random test and the soak:** the step as specced, every existing case's draw unchanged (the default `SEED`'s failures and steps as before the step was added) and every existing control still caught there; each of the two new controls failing its invariant in the all-on run; `just tall-table soak` on the final build before the code review, and again if its fixes touch the paging (rule 5).
- [ ] **B4. In the browsers:** the bare host's replace hook (`__tallTableReplace`) taking a page size and prefetch, so `smoke` replaces the rows at a new page size and checks the reads it sends cover the new size's pages, in Chromium, Firefox, and WebKit, with the existing replace runs passing.
- [ ] **B5. The README and the waiting app:** the README's "Replacing the rows" section and API list (`replace_rows_with`, `paging()`, a closed table's reset), `Paging`'s doc; the Features table's base row (the call's bytes beside `replace_rows`'), and the `DataTable` and TanStack tables' rows if one names the paging; a `docs/LESSONS.md` entry; Tycho's "Waiting on" row flipped to *Ready* (2026-…, tall-table M30), and the "Who's waiting" row with it.

---

## Follow-ups to built features

### Bugs

Found by the code review of 2026-11-19 (after `find` closed), a nit; fixed in a session of its own, with a check that fails before its fix. (The review's `find` and harness findings are fixed: [`docs/milestones.md`](docs/milestones.md), "M20 follow-up".)

- **Docs: milestone IDs in the bodies of `docs/DECISIONS.md` entries** ("part A's draft", "Revises check C1's remedy", and others since 2026-10-24), where the root `CLAUDE.md` allows them only in the *[source]* tags. Fix: name the thing in each; and `check-terms` made to read `DECISIONS.md`'s bodies (outside its tags), so it can't drift again.

### Pages given up while a table isn't shown

Asked by Tycho (2026-11-29, its views): a host that keeps several tables and shows one has no call of the table's own that frees the others' loaded pages. Each table's cache may grow to `Paging::budget_bytes` (64 MiB) and keeps it for as long as the table lives, shown or not. Tycho gets there with `live`: `invalidate_rows` over every row marks each page stale, the plan drops the ones outside the viewport, and the viewport's are read again (20 scrolled views of a 1 GB file: 5 pages each once parked, 12.5 MiB together against 83.4; Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-29). It works, but it rides a feature built for rows that change: the host turns on `live` (and with `custom-cells`, its flash) for one call, the pages it keeps are read again at once though nobody draws them, and "invalidate" says the rows changed when they didn't. `replace_rows` isn't it: it tells the source its sort again (a source that builds a sorted copy builds it again), clears a `Rows` or `Cells` selection, and puts the view at a whole row.

The ask: a call in the base, no feature needed, that forgets every loaded page and cancels the reads out, keeping what's held by row and by column (the scroll to the fraction, the selection, the sort told once, a find's term), and reads nothing until the table is drawn again or the host says so; the first frame after it draws placeholders, then the viewport's pages as any scroll's. Whether it's one call or a pair (given up, taken back), whether a table drawn while given up reads at its render or waits for the host, what `stats()` and `Filled` say meanwhile, and what a copy or a find out does, is its own session's call.

**Not required, and no host is waiting:** it doesn't move ahead of anything, and may never be built if no second host wants it. If it is built, Tycho adopts it in place of `invalidate_rows` and turns `live` off unless something else of its own needs it by then (its PLAN's "Waiting on" row), so the session that closes it flips that row to *Ready* as for any ask.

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
