---
paths:
  - "apps/tycho/crate/src/view.rs"
  - "apps/tycho/crate/src/filter.rs"
  - "apps/tycho/perf/view.ts"
---

# The controller (Tycho)

Tycho's the view's filters, sort, and columns (`view.rs`, `filter.rs`), and the view state's check. Claude Code loads this rule when one of the files its `paths:` name is read. Tycho's rules and the map of its folders are in `apps/tycho/CLAUDE.md`, the text each folder shares in its own `CLAUDE.md` (`crate/`, `web/`, `perf/`), and the repo's in the root `CLAUDE.md`; all apply here. Paths are relative to `apps/tycho/`.

## In the crate

- **The controller:** `crate/src/view.rs`. It holds the view's filters (`crate/src/filter.rs`: each typed against its column, written into SQL only by `filter::literal`) and its sort; the view's rows' machine is told them with each step and is the only other writer (`rows::Effect::Controller`, after a Stop or a failure, or an arrow's press), the two checked equal after every event. The open file's view (`Load::Open`'s `view`) is a `Controller`, held by the table's column indices; `ViewState` is its named, serializable form (`docs/DECISIONS.md`, "Table and paging"). Every table is made from its calls (`table::new` takes `TableCalls`), and the shown table's `ColumnWidthsChanged`, `ColumnsMoved`, and `Pinned` go into it (`Workbench::watch_table`; on `Pinned` it reads the table's count, since the event carries the run in effect). **`take` reads the table's order and count as they are when the event is heard, never the event's payload** (events come after the update, so a `set_order` then `set_pinned` reports a stale count): a command changes the controller first, then the table (`TableCalls::arrange`), so its own events come back as no change, and a change that comes back is the table's own, a drag, which the log keeps (`Workbench::table_changed`). `arrange` calls `set_columns` only when widths or formats differ (`Controller::same_columns`): it resets the table's per-column state. `globalThis.__tychoView` publishes the view read-only while measuring, and `?bench`'s `__tychoPin` pins through the table (`frame.rs`).

## Its checks

- **The view state** (`just tycho view [url]`, `perf/view.ts`): in Chromium, Firefox, and WebKit, in the sample, a header dragged, an edge dragged wider, the first column pinned (`__tychoPin`), a column dragged into the pinned run, and 20 pinned (more than the table draws), each read back from `__tychoView` and matched against `__tychoTableLayout` (the view's count as the table pins it in effect: the leading columns within half the cells' width); a header is pressed once before it's dragged, since with the table's `select` only a selected column moves, and pressed at its middle, past its type icon (whose press is the icon's alone) and clear of a CSV's gutter widening as its rows grow; and a generated CSV (298 MiB, its last row turning `code` to text) arranged while it loads, its widened column keeping its place, width, and pin; the CSV is deleted when the run ends. The layout's `left` and `top` are the canvas's pixels: the check adds the canvas's offset in the page. Run it on the release build after a change to the controller or to the table's features Tycho turns on.
