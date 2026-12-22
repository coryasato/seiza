---
paths:
  - "apps/tycho/crate/src/view.rs"
  - "apps/tycho/crate/src/filter.rs"
  - "apps/tycho/perf/view.ts"
---

# The controller (Tycho)

The view's filters, sort, and columns (`view.rs`, `filter.rs`), and the view state's check. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

- **The controller** (`crate/src/view.rs`) holds the view's filters (`crate/src/filter.rs`: each typed against its column, written into SQL only by `filter::literal`; a typed number a float would round is written on a column of whole numbers or decimals as DuckDB's exact literal, `filter::exact_literal`, never compared as the float, and refused past 38 digits, `FilterRefused::Digits`) and its sort. **A filter's time is held in one form, typed or JSON** (`filter::time_normal`, given every filter the plan makes by `Filter::normalize`: midnight the date alone, zero seconds dropped, a fraction cut to the microsecond and its zeros dropped), so two spellings of one time are one filter, never two builds and two chips (`docs/DECISIONS.md`, "Scope", 2026-12-07). The view's rows' machine is the only other writer (`rows::Effect::Controller`), and the two are checked equal after every event. It's held by the table's column indices; `ViewState` is its named, serializable form (`docs/DECISIONS.md`, "Table and paging"). **A field added to the view's state is added to the written form too** (`crate/src/written.rs`, the form a link and a kept view hold, with its version), with a test in `written/tests.rs` that fails without it (`.claude/rules/tycho/kept.md`).
- **A nested column (a list, an object, a `JSON` value) is a kind of its own, with no sort,** filtered, found, and kept as text: ask `Kind::is_text`, never `== Kind::Text`, and `Controller::no_order` before offering a sort (`.claude/rules/tycho/nested.md`).
- Every table is made from its calls (`TableCalls`), and the shown table's `ColumnWidthsChanged`, `ColumnsMoved`, and `Pinned` go into it (`Workbench::watch_table`). **`take` reads the table's order and count as they are when the event is heard, never the event's payload:** events come after the update, so a `set_order` then `set_pinned` reports a stale count. A command changes the controller first, then the table (`TableCalls::arrange`), so its own events come back as no change; a change that does come back is the table's own (a drag), which the log keeps (`Workbench::table_changed`).
- **A pivot's view sets its widths and its pin as it opens, never after** (`docs/DECISIONS.md`, "Scope", 2026-12-07): its first key's and its count's (`fit_pivot`: the boards' 150 px and 104 px, the key 124 px in a table under the phone breakpoint, so the table's half-width rule keeps it pinned; the count pinned beside the keys at or over the breakpoint), and each spread column of counts as wide as its label, 104 px least (`fit_labels`; a value that isn't a count keeps its kind's width, since its cells aren't known yet; past 20 characters 216 px, its header cut).
- `arrange` calls `set_columns` only when widths or formats differ (`Controller::same_columns`): it resets the table's per-column state.

## Its check

- **The view state** (`just tycho view [url]`, `perf/view.ts`; steps in its header): a column dragged, widened, and pinned in three browsers, read back from `__tychoView` against `__tychoTableLayout`, and a CSV arranged while it loads. Run it on the release build after a change to the controller or to the table's features Tycho turns on.
