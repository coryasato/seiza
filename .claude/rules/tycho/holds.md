---
paths:
  - "apps/tycho/crate/src/holds.rs"
  - "apps/tycho/crate/src/workbench/holding.rs"
  - "apps/tycho/web/src/frame/engine.tsx"
  - "apps/tycho/perf/sizes.ts"
  - "apps/tycho/perf/memory.ts"
---

# What DuckDB holds (Tycho)

The views list's foot and the Engine tab's figures, the tab, and the checks of sizes and memory. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/holds.rs`** writes the words and figures (natively tested); `crate/src/workbench/holding.rs` reads them. One query (`holds::READ_SQL`) is sent at each build's admission (`.claude/rules/tycho/tasks.md`), from the render when what the views have built differs from the last reading (`Workbench::built_stamps`) and nothing is building, when the Engine tab is shown (`frame::holds_read`), and every half second while a build runs, for its "so far" alone (`Workbench::poll_build`).
- **A table's size is the tables' gain over its own build** (`holds::Sizes`): DuckDB gives no size per table, and builds take turns, so between two readings one table at most is new, each dropped one giving back its own size; two new at once, or one beside a dropped table of no known size, have none. **An admission reads only while its task is the one running:** a stopped "Show all rows"' future is detached, and would read during the next build. **Never take the whole counted figure for a size:** it carries a query's buffers after it ends (`docs/DECISIONS.md`, "Scope", 2026-11-29).
- A view's size is its tables'; the list shows one from 1 MiB, the tab every one. A table views share is sized and said on the first view in the list reading it, and each other reader says whose it reads (`holds::Shares`); `__tychoBuilt` names each view's own copy, so views sharing one name it alike. A sort's copy counts once built, never one that failed (`table::Rows::held_copies`). **The tab lists every open view as the list does** (`holds::BuiltView`), so the two never disagree.

## On the page (`web/src/frame/engine.tsx`)

- **The Engine tab:** the right panel's third tab, the phone's sheet's fourth, drawn from the frame's `holds`, every word and figure the app's; over "Freeing memory", the Connections section (`connections.tsx`, the frame's `trust`; the tab scrolls, positioned, so a door's press brings the section to its top); Close per view and Close all, as the list's; under "Freeing memory", "Restart DuckDB", asked once in place in the frame's `restart` words, pressable in every state of an open file (`docs/DECISIONS.md`, "Scope", 2026-12-05; with none open it isn't drawn, and a start gone silent has the status bar's Retry, `.claude/rules/tycho/recovery.md`), and over it a running task's long silence (`Tasks::silent`, counted each second past `recovery::UNANSWERED_MS` by `Workbench::watch_unanswered`: a render, never a reading of DuckDB). A view not rebuilt since DuckDB stopped says what it keeps in place of what it built (`recovery::words::not_rebuilt`). It asks for a reading as it's shown (`App.holds_read`): **nothing reads DuckDB on a timer.** The panel has no collapse button of its own: the top bar's `data-action=log` is the one.

## Its checks

- **Whether a size can be measured, by hand** (`just tycho sizes [url] [file.parquet]`, `perf/sizes.ts`): an index, a sort's copy, and a grouping each built twice gain within 16 MiB of each other, and a drop is back where it started. The ~1 GB file is over the sort limit: pass `data/drop/asteroids-x3.parquet` for the copy. Run it after a change to what an admission counts (`holds::HELD_SQL`) or a DuckDB-Wasm bump.
- **DuckDB's memory across a session, by hand** (`just tycho memory [url] [file.parquet]`, `perf/memory.ts`; steps in its header): on `data/drop/asteroids-x27.parquet` (it fails without it; a smaller file ends its builds before they can be stopped), builds made, stopped, and closed leave `tycho_view` empty and the counted memory within 32 MiB of its start. Run it after a change to how a query is canceled (`engines/duckdb/web/src/engine.ts`), to what a view or a task stores and drops, or to what is counted.
