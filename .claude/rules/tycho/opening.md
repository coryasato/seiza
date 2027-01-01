---
paths:
  - "apps/tycho/crate/src/opening.rs"
  - "apps/tycho/crate/src/opening/**"
  - "apps/tycho/crate/src/opens.rs"
  - "apps/tycho/crate/src/files.rs"
  - "apps/tycho/crate/src/dataset.rs"
  - "apps/tycho/crate/src/workbench/opening.rs"
---

# A file's open (Tycho)

From a drop, a pick, the sample's press, or an address, to the file shown, refused, or failed: one machine, its contract with the workbench, and what checks it. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`. Why: `docs/DECISIONS.md`, "Scope", 2026-12-30, "The open is one machine…".

- **`crate/src/opening.rs` is one pure machine for the page:** no GPUI, no engine, no `wasm` gate. Events in (`Machine::handle`; `chosen` and `anew`, which answer the number they gave), effects out as a closed list (`opening::Effect`), what a decision needs of the moment with the event (`Facts`). Its header says what it holds and the rules; its cases are `opening/tests.rs`.
- **A new way a file opens is an event, an effect, or a state there, never a branch or a field in the workbench:** its rule in the header and its case first, then the model test's generator and tally (`opening/model.rs`), then the workbench. What a visitor chose of how a file is read rides in `ReadAs`: a CSV's comes with `Event::Sniffed`, a workbook's sheet and its corrections with `Event::Listed`. A step that can take seconds or fail before the file shown gives way is one more `Beside` (a workbook's sheets being listed is one: `Listing`), never a state of the page's file. **A sheet of the workbook shown asked by its name** (another one, or the same under another header's row: `Machine::sheet`) is that same `Listing` with what was asked: the holder starts its read and hears its start before answering `Listed`, and an export is asked of through `Again::Sheet`.
- **`crate/src/workbench/opening.rs` carries out its effects, in order, and decides nothing.** It keeps what the machine can't know of each open under its number (`Run`: the `File`, the task, the registration's way to be given up, a workbook open in its worker, what a step read), and nothing of one that ended (`GiveUp`, `Show`, `AskExport`). An event sent while an effect is carried out adds its effects after the rest. An answer always goes back as an event, a late one too: the machine drops it.
- **A failed answer goes through `Workbench::failure`,** which asks the engine first: DuckDB's stop is `Failure::Down`, the recovery's to say (`.claude/rules/tycho/recovery.md`), never the open's.
- **The engine's half is two steps** (`dataset::register`, or `probe` over a file shown, then `dataset::read`), the footer's ask between them the machine's. A failed step leaves no name of a URL's in DuckDB before it answers. The recovery's reopen takes both at once (`dataset::open`).
- **What the page says of an open is read from the machine,** never kept beside it: the ask (`frame::AskView::of`), the first screen's alert (`frame::RefusedView::of`) and line (`Unopened::line`), what's coming, what's busy.
- **The file shown is handed over once** (`Workbench::show`): its number, its SQL name and source, its address and what its host said are the open file's (`OpenFile` in `Load::Open`, read through `file_open`, `parquet_source`, and `remote`) and go with it. Never keep one in a field of the workbench. What opens it again after a stop is the recovery's (`Kept`: the `What` it was opened as, and its handle), handed back through `Workbench::open_anew`.
- **Its checks:** the native tests and `just tycho models` after any change to the machine; and by what changed, on the release build in three browsers, `perf/engine.ts` (a file held across Retry), `read` and `jsonl`, `xlsx`, `remote`, `recovery`, `kept`, `export` (an open held behind "Stop it?"), `lockdown`, `trust`, and `smoke`. None opens files alone: each is its feature's rule's.
