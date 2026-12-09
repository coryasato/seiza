---
paths:
  - "apps/tycho/crate/src/recovery.rs"
  - "apps/tycho/crate/src/recovery/**"
  - "apps/tycho/crate/src/workbench/recovering.rs"
  - "apps/tycho/crate/src/rows/model/recovering.rs"
  - "apps/tycho/crate/src/rows/tests/recovering.rs"
  - "apps/tycho/perf/recovery.ts"
---

# When DuckDB stops under an open file (Tycho)

The open file's recovery after the engine stops, "Restart DuckDB", and their check. A view's rows during it are the rows' machine's (`.claude/rules/tycho/rows.md`). Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/recovery.rs` is one pure machine for the page,** above the open file's views' machines (`docs/DECISIONS.md`, "Scope", 2026-12-04): events in (`Recovery::handle`), effects out (`recovery::Effect`). Its header says the states and the rules event by event; every event is defined in every state, each cell a case in `rows/tests/recovering.rs`. What the page says is read from its state (`recovery/words.rs`, natively tested), never kept beside it. **The words never claim a cause:** a step "was running" when DuckDB stopped, and it is never run again.
- **`crate/src/workbench/recovering.rs` carries out its effects and decides nothing,** as `rowing.rs` does a view's. Its header says how a stop is heard once; what it keeps is what the machines can't know: the file's handle, its two ends' hash, the first open's time (`Kept`, held until the file is replaced), and what the queue ran when the stop was heard. Its `holds` and `refused_down` are the model test's (`Model::holds`, `refused_down`), changed there first.
- **A new way the engine stops, or the file comes back,** is an event of the machine: its rule in the header and its case in `rows/tests/recovering.rs` first, then the model test's generator and tally (`rows/model/recovering.rs`, whose header lists what the fake engine does and what is held of a stop). Never a branch in the workbench.
- **A correction to how a CSV is read is the machine's too** (`Event::Correct`, its state Rereading; `docs/DECISIONS.md`, "Scope", 2026-12-08, "What reading again's build settled"): the engine is up, so the views' tables are dropped on it (`Effect::GiveUp`, every drop before any view forgets), then the file is read with the corrections kept beside its handle (`Kept::corrections`, which every read of the file uses from then: the recovery's, an open afresh). Its end is `Opened` with whatever rows and columns it made; the file's bytes are checked by the holder before the machine hears of it (`Workbench::read_file_again`), so a changed file refuses the read and stays open. Each view hears `rows::Event::Reread` before `Restored` (`take_reread`), and the read's step is sent to its view's rows after it (`read_ended`).
- **Restart is a stop.** "Restart DuckDB" asks the engine's own `stop` (the bridge's fourth call) and the stop it makes is reported as any other: one path. A wedge (DuckDB answering nothing) has no other cure, and nothing restarts by itself: a watchdog can't tell a wedge from a long commit. The Engine tab says a long silence (`recovery::UNANSWERED_MS`, 60 s; `.claude/rules/tycho/holds.md`).
- **Quick or slow** is the file's first open against `recovery::SLOW_OPEN_MS` (3 s; `docs/DECISIONS.md`, "Scope", 2026-12-05): a quick file comes back by itself, a slow one waits for the offer's press. A CSV is read again whole: its chunk tables were its only rows.
- **A file changed on disk is never rebuilt over.** Its first and last 64 KiB are hashed at its open and again before it's registered again, and the reopened rows and columns are compared. A held `File`'s `size` and `lastModified` don't move when the file is rewritten, so never read them for this. Chromium and WebKit refuse a changed file's reads; Firefox reads the new bytes, so a CSV rewritten in its middle at the same size passes there (the README's limits say so). A changed file is chosen again in the file dialog, inside the press (`frame::open_now`).
- **Nothing of an engine that's gone is named.** Its tables' handles are forgotten (`ViewRows::forget`, `Copies::forget`): no `DROP`, cancel, or `CHECKPOINT` from them again, and their names never used again, so a late call from an old handle can't reach a table the new engine built.
- **A view built again lands at its top.** Its scroll and selection aren't kept. A grouping's groups come back in the same order only because its `ORDER BY` is total (count, then keys): a new kind of stored view checks the same.

## On the page

Every word is Rust's. The haze holds the recovery's state first (`web/src/frame/tasks.tsx`, `useHazeContent`; `.claude/rules/tycho/tasks.md`); a waiting view's toolbar is a disabled `fieldset`, and a chip that held the focus gives it to the table; the views list's clock and "not rebuilt" (`ViewFacts::clock`) show on a view waiting with nothing building it; Restart and the silence line are the Engine tab's (`.claude/rules/tycho/holds.md`); the first screen's closing lines carry Retry.

## Its check

- **`perf/recovery.ts`** (`just tycho recovery [url] [--only …] [--browsers …] [--time file,…]`; scenarios and flags in its header): the stop landed at rest, in a build, and at each step of the recovery, and what the page draws of each, read as a visitor would. **How a stop is landed** (`docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-04 and 2026-12-05): at rest, a synthetic `error` event on DuckDB's `Worker`, which runs the engine's own listener; at a named step, `__tychoGate` (`crate/src/targets.rs`, `gate`), called, never awaited, as each effect is carried out, which asks `__tychoStopEngine` (never `__tychoBridge.stop()`, whose stop Rust doesn't hear). The slow path reads the CSV fixture (`just tycho drop-files fixtures/asteroids.csv`), and so does `reading`: a stop landed during a correction's read (the gate's `read:sent`), one at rest after it, and one after a read the visitor stopped. Run it after a change to either machine's holder, `recovery.rs`, how a failed answer is passed on, or the haze, the Engine tab, or the views list; and the model test and the native tests after any change to `recovery.rs` or `recovering.rs`.
