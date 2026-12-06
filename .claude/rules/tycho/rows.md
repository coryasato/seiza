---
paths:
  - "apps/tycho/crate/src/recovery.rs"
  - "apps/tycho/crate/src/rows.rs"
  - "apps/tycho/crate/src/rows/**"
  - "apps/tycho/crate/src/workbench/rowing.rs"
  - "apps/tycho/crate/src/workbench/recovering.rs"
---

# A view's rows (Tycho)

The rows' state machine: what a view's rows are, the one build out for them, and its contract with the workbench. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

- **`crate/src/rows.rs` is one pure machine a view** (`docs/DECISIONS.md`, "Scope", 2026-12-03): no GPUI, no engine, no `wasm` gate. It holds the rows on screen (`shown`), what the controller asks (`asked`), the one build out with an id it gives (`job`, from one counter across views and files, `rows::Ids`), an index waiting for its sort's copy (`in_hand`), and the log's entries not answered yet (`pending`). One rule run after every event decides what's built (`Machine::plan`); "Counting…" and "Not counted" are read from the facts, never stored beside them. The module's header says the rules event by event; its tests' header, the cases.
- **The contract:** events in (`Machine::handle`), effects out as a closed list (`rows::Effect`). `crate/src/workbench/rowing.rs` sends each view's machine what happened, one event at a time (`Workbench::rows_event`), and carries out what it answers, in order: effects carried out of order would write an older reply over a newer.
- **The workbench decides nothing about a view's rows.** What a source refuses before a build is asked is checked first (`rows_refusal`) and refuses the action whole. A Stop (the build's, the sort's, one filter's) asks the machine what it would be (`Machine::sort_step`), tries it on a copy, and sends with it why the controller would refuse the state it makes current (`Workbench::falls_back_refused`); a fallback the controller refuses is told back (`Event::BackRefused`); every task that makes a view's rows answers them, made (`Event::Made`) or not (`Event::Unmade`, from `Workbench::view_failed`, where every failed answer ends). A land the table refuses is the one path where the workbench says something itself, kept as a fallback (`docs/DECISIONS.md`, "Scope", 2026-12-04): loud while measuring (`targets::unexpected`, `perf/CLAUDE.md`); its fix is a machine event, never another branch. Revisit it when a check meets that error, or a change makes a refusal expected (`table::land`, `Rows::sort`, `hold_sort`, a source rebuilt under a view).
- An event for a job that isn't the one out changes nothing but drops what it made. A parked view's machine is its slot's: it holds the notice's lines until shown, starts no build until then, and its rows land on its table as they come in.
- **A new way the rows change** (a kind of build, of refusal, of view) is an event or an effect: its rule in the module's header and its case in `rows/tests.rs` first, then the model test over more seeds; never a field or a branch in the workbench.
- **The model test** (`rows/model.rs`; its header says how to run more seeds, its invariants are `Model::always`, `parked`, `undone`, and `recovered`) prints a failure as its shortest sequence, a test to paste. Its engine stops at any event, the file's recovery above the views (`.claude/rules/tycho/recovery.md`: its machine, its holder, and its check). Run the model test and the native tests after any change to `rows.rs`, `recovery.rs`, `rowing.rs`, `recovering.rs`, or `Log::carry`; a new event of either machine goes into its generator and its tally in the same change.
