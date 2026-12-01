# PLAN.md — tall-table

What's next for the tall table: the candidates for its next features, the active milestone's "done when" checks, long-term goals, and open questions. Only what's still open lives here. It's the one list of the table's features to come: an app adopts one as a milestone of its own and links here, and never restates the spec.

**Goal:** the table's own features on its f64-row scroll model, each a Cargo feature off by default, so a host pays only for what it turns on. `DataTable`'s interactions are built (how each differs, and what wasn't carried over: [`README.md`](README.md), "How it differs from `DataTable`"); what comes next is a candidate from `DataTable`'s later releases or from TanStack Table, each researched before it's built ("Candidates", below). The observatory adds a feature level only for a feature both its sides build (`.claude/rules/comparison-protocol.md`).

**Where everything else lives:** what it offers today, and how it compares with `DataTable` and TanStack Table, in [`README.md`](README.md); its rules and architecture in [`CLAUDE.md`](CLAUDE.md); how a feature's cost is measured in [`perf/CLAUDE.md`](perf/CLAUDE.md), "Measuring a feature"; finished milestones in [`docs/milestones.md`](docs/milestones.md); decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md) (why this file exists: root [`docs/DECISIONS.md`](../../docs/DECISIONS.md), "Repo structure", 2026-10-23); surprises in [`docs/LESSONS.md`](docs/LESSONS.md); what it measures of itself in `perf/results/`.

---

## Status

M1–M27, the two hardenings (between M7 and M8, and after M17), and the public API's review are done, the last on 2026-11-28: `DataTable`'s features, the observatory's and Kirkwood's asks, their follow-ups, the features tested together, `replace_rows`, the table's part of Tycho's filters, `hide`, its column visibility, `find`, its search that keeps every row, `popover`, a cell's full value with a button to the host's view of its row, `header-icon`, a column's icon the host sets, its press reported, the popover's three settings (the cue and Enter on a cut text alone, a cue that fades with a mark for the open cell, a button the popover's width), with a long value's cell drawn from its start, and `clicks`' header tap, a finger's tap on a header's arrow or band its header's press, `resize`'s fit as a call a host makes, `select`'s selection in view as a call, and `footer`, a row of the host's values kept in view under the rows (the header strip researched beside it and ended) ([`docs/milestones.md`](docs/milestones.md)).

| Milestone | Title | Status |
|---|---|---|
| M27 | Column summaries in the header, and the footer row | Done 2026-11-28 (the header strip ended, the footer row built) |
| M28 | A date's format, a date column's shown text set by its host | Active: part A done 2026-12-01 (the research and the spec); part B done 2026-12-01 (the forms built and reviewed); part C next |

Next: M28 part C ("Active milestone"); every other candidate waits for a host ("Candidates").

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

Spec rows with research questions, not specs yet; each one's research settles them, and may end it ("How a candidate is assessed", above). None is drafted now: Tycho's asks for its first release are milestones (the header icon M22, the popover for cut text M23, touch presses M24, the fit as a call M25), and the footer row (M27; the header strip it was researched with was ended there) are built; a date's format is the active milestone (M28); every other candidate waits for a host ("Notes").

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
| Tycho | Row marks | The investigator's bookmarks and tags, after its first release | Not planned ("Notes"), with row pinning's research | *Not ready* |
| Tycho | The sort arrow's color, set by the host | Headers A draws the sorted column's arrow in the accent; the table draws it in the header's text color. Not urgent, but before Tycho's first release ships | "Follow-ups to built features" ("The sort arrow's color") | *Not ready* |
| Tycho | A date's format, set by the host | A grouped view's period key reads `2025`, `2025 Q1`, `2025-03` where its value is the period's start date (Grouping 3) | M28 ("Active milestone"), opened 2026-12-01 | *Not ready* |
| Tycho | Its loaded pages given up while it isn't shown, as a call of its own | A parked view's table drops its pages through `live`'s `invalidate_rows` today, which works; a call that needs no `live` would be the fitting one. Not required, and behind every other ask: Tycho isn't waiting on it | "Follow-ups to built features" ("Pages given up while a table isn't shown") | *Not ready* |

Every earlier ask is built and *Ready* in its app's PLAN.

---

## Active milestone

### M28: a date's format, a date column's shown text set by its host

Opened 2026-12-01, asked by Tycho (2026-11-28, its grouped views, "Who's waiting"): a period key's value is the period's start (`2025-01-01`), where its Grouping 3 board draws the period (`2025`). The research: root [`docs/research/tall-table-features.md`](../../docs/research/tall-table-features.md), "A date's format"; the decisions: [`docs/DECISIONS.md`](docs/DECISIONS.md), "Features" (2026-12-01, M28 part A, four entries, the first chosen with the owner).

```rust
// format.rs, behind `format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DateFormat { Year, Quarter, Month, Week, Day, Minute, Second }
impl DateFormat {
    pub const ALL: [DateFormat; 7];                          // in this order
    pub fn for_kind(kind: ColumnKind) -> &'static [DateFormat]; // Date: Year..=Week; Timestamp: all; else none
    pub fn label(self) -> &'static str;                      // "Year", "Quarter", …
    pub fn example(self) -> &'static str;                    // "2025", "2025 Q1", "2025-03", "2025-W11", "2025-03-14", "2025-03-14 09:30", "2025-03-14 09:30:15"
}

// column.rs, behind `format`: the setter and its reader (as `format` and `number_format`).
impl TallTableColumn {
    pub fn date(self, form: DateFormat) -> Self;
    pub fn date_format(&self) -> Option<DateFormat>;         // as set, taken by its kind or not
}

// state.rs, behind `format`: once a column per form set, at the first frame that draws a cell as written.
TallTableEvent::DatesAsWritten { column: usize }             // the column's index
// probe.rs, behind `format`: the frame's cells drawn as written, a column.
ColumnProbe::as_written: usize                               // the bridge's `asWritten`
```

**The spec** (part B builds it; each rule's reason is in the research):

- **The text:** a cell's `Text` in a `Date` or `Timestamp` column with a form the kind takes is read strictly (a year: an optional `-` and digits, four or more characters together; `-MM-DD` within the proleptic Gregorian calendar; for a timestamp, ` ` or `T`, `HH:MM` or `HH:MM:SS`, an optional fraction of 1–9 digits, an optional zone ` UTC`, `Z`, `±HH`, `±HHMM`, `±HH:MM`; DuckDB's ` (BC)` after the date, before any time) and drawn as its form: Year `2025`, Quarter `2025 Q1`, Month `2025-03`, Week `2025-W11` (ISO week and week-year, on the astronomical year), Day `2025-03-14`, Minute `2025-03-14 09:30`, Second `2025-03-14 09:30:15`. The year is copied as written; Minute and Second keep a zone as written after the time, the others drop it; a ` (BC)` is kept after the form, or at Minute and Second between the date and the time, where DuckDB writes it. Left-aligned, cut at its end with "…" as any text. A form the kind doesn't take is ignored (the column draws as the base); `Null` is `NULL`; a `Float` in a date column draws as today.
- **Drawn as written:** a text that doesn't read (`2025-13-01`, `2025-02-30`, `infinity`, a timestamp's text in a date column) is drawn as the base draws it, and counted: the layout probe's per-column count of cells drawn as written in the frame, and `DatesAsWritten { column }` emitted once per column per form set (a `set_columns` or a changed form sets it again), at the first frame that draws one.
- **The tooltip:** opens for a cell drawn with a form whose value isn't its period's start (anything the form drops is non-zero: a month or day past `01`, a weekday other than Monday at Week, a time or a fraction at Day, seconds at Minute, a fraction at Second; a dropped zone doesn't count), with its exact text; and for a cut text, as today. Its text, `copy`'s, the popover's, the sort's, and `find`'s match stay the exact text.
- **The width:** a column with a form and no set width is its form's example shaped once in the cells' font at the size in effect (as a format's suffix is), plus the padding and a pixel, rounded up; at Minute and Second, which keep a zone, the example has ` +00:00` after it (the longest zone the reading takes, wider than ` UTC`), so a zoned column's cells aren't cut, and a column with none has that room spare. With `resize`, the fit takes the widest visible loaded shown text.
- **`footer`:** a footer value in a date column is drawn with its form.
- **Off by default, the base unchanged:** every site under `#[cfg(feature = "format")]` or an inlined stand-in; with `format` on and no date form, every date as the base draws it.
- **The bare host:** with `format`, `first_obs` (the narrow shape's one date) at Month, as its other columns are formatted; `?format=off` builds it with none.
- **Fixtures:** `cells.json` gains `dates`: cases (a form, a kind, the source's text → the shown text, drawn as written or not, the tooltip open or not, each with a `why`): each form on a period's start and on a mid-period value; Week across a year's end (`2024-12-30` → `2025-W01`, `2021-01-03` → `2020-W53`); a leap day and `2025-02-29`; `2025-13-01`; a `T` separator, fractions of 3 and 9 digits, each zone shape; ` UTC` kept at Minute and dropped at Day; `infinity` and `-infinity`; a year past 9999 and a negative one (`-044-03-15`); DuckDB's `0044-03-15 (BC)`; a form the kind doesn't take; `NULL`. Negative controls in `format.rs`: an unchecked day (`2025-02-30` read), the quarter from the day, the week by the calendar year, the tooltip opened on a period's start, the year re-padded, the zone dropped at Minute. Native only: no observatory level asks for it.
- **No paging change,** so no soak; the random test unchanged.

**Split into parts,** one session each, in order. Each part ends with its notes in `perf/results/` (where it measures) and `docs/LESSONS.md`. The milestone closes after part C.

- **A. Research and spec** (no shipped code). *Done 2026-12-01:* the research section, four decisions, a `docs/LESSONS.md` entry, the spec above, and the checks below.
- **B. The forms.** `DateFormat`, the column's setter and reader, the reading and the text, drawn as written and its event and probe count, the tooltip's rule, the width and `resize`'s fit, the footer; `cells.json`'s `dates` and its native test and controls; the window tests; the bare host's `first_obs` at Month. Checks B1–B3.
- **C. The browsers, the measurement, and the close.** The smoke check's date run, the cost (bytes; the narrow shape's scroll and fling formatted against `?format=off` and the base, reference, median of 10, throttled once), the README, Tycho told, and the close-out ("Closing a milestone", above). Checks C1–C3.

**Done when:**

- [x] **A1. The research and the spec:** the research in the root's `docs/research/tall-table-features.md`, "A date's format"; its decisions in `docs/DECISIONS.md`; the API, spec, and checks here. *Evidence (2026-12-01):* the research section (how a date reaches the table, as the source's text; the three ways, the owner choosing named forms read from ISO text; the forms, Week added for Tycho's week periods; the strict reading and its shapes; where a reading fails and how a host hears; the tooltip by the period's start; the width; the built features; the cost's risk; what it leaves out); `docs/DECISIONS.md`, "Features" (2026-12-01, M28 part A, four entries).
- [x] **B1. Off by default, the base unchanged:** `just tall-table size --against <M28's parent>`: the base's wasm after wasm-opt unchanged; no `format` symbol in the base. *Evidence (2026-12-01):* `size --against 7ae67dd`: the base 9,849.2 KiB after wasm-opt at both, its brotli 2,763.4 → 2,764.0 (+0.6, brotli's swing); no `format` symbol in the base, the date's modules counted too (`seiza_tall_table6format4date` and `5state4date`: base 0, `format` 17 and 2; now among `size`'s markers); [`perf/results/2026-12-01-m28-b.md`](perf/results/2026-12-01-m28-b.md).
- [x] **B2. The forms, natively:** `cells.json`'s `dates` cases pass and each control fails; the rest of `cells.json` unchanged. `DateFormat::for_kind` and `ALL` tested. In a window: each form drawn (through `DrawnText`); a text drawn as written, the probe's count, and `DatesAsWritten` once per form set (not again on a scroll, again after `set_columns`); the tooltip closed on a period's start and open on a mid-period value with its exact text; `copy` and the popover the exact text; the width from the example, at a small and a large `density`, and a zoned timestamp (` UTC`) at Minute and Second drawn uncut; with `resize`, a fit to the widest shown text; with `footer`, a date total formatted; a form a kind doesn't take ignored. `just tall-table test` and `lint` pass; `pairs --only clippy` and `--only doc` before the code review if a `cfg` names two features, the whole run after its fixes. *Evidence (2026-12-01):* `cells.json`'s `dates`, 57 cases, pass (`dates_fixture`), and each of its six controls fails it (`dates_controls_fail`); the rest of `cells.json` unchanged (one line of its `about`, for the new section); `DateFormat::ALL` and `for_kind` tested (`format/date.rs`, `the_forms_a_kind_takes`, each example the form of `2025-03-14 09:30:15`). In a window (`src/state/fixtures/dates.rs`, 9 tests): each form drawn; `2025-02-30` drawn as written, the layout probe's `as_written` its column's count, `DatesAsWritten` once, not again on a scroll, again after `set_columns`; the tooltip closed on `2025-01-01` at Month and open on `2025-02-15` with its exact text; the popover's text the exact text, and the copy's (`copy/tests.rs`, `a_date_columns_copy_is_the_exact_text`); the width from the example, at 8 and 24 px text, and ` UTC` at Minute and Second drawn uncut; with `resize`, a fit to the widest shown text; with `footer`, a date total at Month and its tooltip, and one longer than a long text's bound drawn at its form (the code review's finding: drawn from its text's start before the fix); Day on a date column and a form on a text column ignored. `just tall-table test` (2,684 tests) and `lint` pass; `pairs --only clippy` (169 builds, 233 s) and `--only doc` (504 s) pass, before the code review; after its fixes, `test` (2,684) and `lint` again and the whole `pairs` (169 clippy builds, 128 pairs' tests, 169 rustdoc builds, 3,174 s), all passing.
- [x] **B3. The host builds it:** the bare host's `first_obs` at Month with `format`, none with `?format=off`; the host's tests. *Evidence (2026-12-01):* `rows::with_format` sets the narrow shape's `first_obs` at Month, and `?format=off` skips `with_format` as before; `the_format_and_the_pages_decimals` checks the narrow shape's one date at Month and the wide shape's none; the host's tests pass (`cargo test -p tall-table-host --features format`).
- [ ] **C1. In the browsers:** `just tall-table smoke` with `format`, the narrow shape, in Chromium, Firefox, and WebKit: `first_obs`' drawn cells (`__tallTableCells`) its month against the source's exact text; `?format=off`'s screens equal to the base's.
- [ ] **C2. Its cost, in the host:** the added wasm (brotli 11, after wasm-opt) against M27's, and its effect on each app that builds `format` (the observatory's market contender, Tycho), recorded in its `perf/results/` with its `check` run (root `CLAUDE.md`, rule 1; found by part B's code review); the narrow shape's scroll and fling with `first_obs` at Month against `?format=off` and the base, reference, median of 10 (throttled once, recorded); frame work within the base's range. In `perf/results/` and the README's Features row.
- [ ] **C3. Told:** the README ("Format": the date forms, the ISO contract, the reading, drawn as written and its event, the tooltip, the zone the source's; "Limits": no patterns, locales, or zone conversion); Tycho's "Waiting on" row flipped to *Ready* (the date and tall-table M28).

---

## Follow-ups to built features

### Bugs

Found by the code review of 2026-11-19 (after `find` closed), a nit; fixed in a session of its own, with a check that fails before its fix. (The review's `find` and harness findings are fixed: [`docs/milestones.md`](docs/milestones.md), "M20 follow-up".)

- **Docs: milestone IDs in the bodies of `docs/DECISIONS.md` entries** ("part A's draft", "Revises check C1's remedy", and others since 2026-10-24), where the root `CLAUDE.md` allows them only in the *[source]* tags. Fix: name the thing in each; and `check-terms` made to read `DECISIONS.md`'s bodies (outside its tags), so it can't drift again.

### A sort's wait

Found on a phone (2026-11-22, by hand, an iPhone 13 in Safari and Chrome): every sort in the bare host froze the table for a noticeable while, its scroll included. Its in-memory source works out a column's order of 1.57 M rows inside the delegate's `sort`, on the main thread, so no frame draws until it returns; the table can show nothing then, an indicator included. Researched before anything's built: how long a sort takes on a phone; whether the bare host sorts off the main thread (or in steps) so its sorts look like a real source's; and whether the table shows a sort in progress (its arrow, the header, or the placeholders already drawn while the first page of the new order is out) for a source that sorts in the background, as Tycho's DuckDB does in a worker. The owner asked for a "working" indicator.

### The sort arrow's color

Asked by Tycho (2026-11-26, its sort's header icons): the table draws every arrow from `table_head_foreground`, at half its alpha on a column at rest and whole when sorted or hovered, so a host can't draw the sorted column's arrow in its accent, as Tycho's Headers A board does. The ask: the arrows' colors from the host, as a feature's theme colors come in, a `Stop` each (the sorted arrow's, and at rest), the defaults today's, so a host that sets nothing draws as now. Small; whether it rides on `SortIcons` or a setter of its own, and whether a glyph's color follows too, is its own session's call.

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
