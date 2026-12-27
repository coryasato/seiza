# PLAN.md — duckdb

What's next for the DuckDB engine: the active milestone's "done when" checks, the work after it, and open questions. Only what's still open lives here. It's the one plan for the engine's core: what an app must do when the core changes is in that app's `PLAN.md`, linked below, and a change to an app's plugin is that app's.

**Goal:** the newest DuckDB each app can rest on, behind the same six calls, with nothing an app relies on changed unsaid.

**Where everything else lives:** what it offers today in [`README.md`](README.md); its rules and gotchas in [`CLAUDE.md`](CLAUDE.md); decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md); finished milestones in [`docs/milestones.md`](docs/milestones.md); surprises in [`docs/LESSONS.md`](docs/LESSONS.md). It has no budgets: each app measures a change against its own.

---

## Status

| Milestone | Title | Status |
|---|---|---|
| M1 | The DuckDB upgrade, researched: which version, what it changes, and take it or wait | **Active**, not started |
| M2 | The upgrade, taken | Only if M1 decides so; specced at M1's close |

**Closing a milestone:** every "done when" check passes, `just duckdb check` among them if the core changed; new decisions are in `docs/DECISIONS.md` (one that binds every app in the root's, "Toolchain and build"); a `docs/LESSONS.md` entry is written; and the spec and evidence move from here to the end of `docs/milestones.md`, leaving one row above. **M2 closes with the core's part and Tycho's "The DuckDB upgrade" section ticked,** and the observatory's contenders building and linting on it, their changed bytes a line in its drift note. The observatory's and Kirkwood's own sections are theirs to tick as they catch up, and neither app deploys on the new DuckDB before it has.

---

## Active milestone: M1, the DuckDB upgrade, researched

**Why now.** The pin is DuckDB-Wasm 1.32.0 (DuckDB 1.4.3), a year old. Tycho's next work rests on the version: the Excel extension is built for one DuckDB, and the memory budget's questions are measurements of the pinned one. And the observatory has a re-measure waiting, which should be run once and not twice.

**What is known** (read 2026-12-26, nothing run):

- **No stable release to take.** 1.32.0 is npm's newest stable. GitHub's v1.33.0 says it has "no real differences from 1.32.0" and never reached npm; one on DuckDB 2.0 is asked for (duckdb-wasm #2334, open, unanswered).
- **Two lines of dev builds:** npm's `latest`, 1.33.1-dev57.0 (2026-06-22), which keeps the `mvp` and `eh` bundles; and `next`, 1.33.1-dev136.0 (2026-12-14), on DuckDB 2.0.1, with `base` and `threads` in their place.
- **One known blocker on the 2.0 line:** `If-Match` is sent URI-encoded, and hosts that check it refuse every remote read (duckdb-wasm #2306, open), which Tycho's "Open from a URL" rests on.
- **apache-arrow doesn't have to move:** dev136 still asks for `^17`.
- **The extensions are published for both,** Excel among them: 1.4.3 and 2.0.1, `wasm_eh` in each and `wasm_threads` in 2.0.1. `base` has no folder of its own name, so which one it loads is to be found.
- What the 2.0 builds change, and what each bump must check: `.claude/rules/toolchain.md`, the bullets on a DuckDB-Wasm bump.

**Not in it:** the pin moved, an app's code changed, or a scenario measured. The trial is thrown away.

### Part A: read (one session; no code)

- [ ] **A1. The candidates, each with what it fixes and breaks:** stay on 1.32.0; the dev57 line (and which DuckDB it holds); the newest `next`. From upstream's log and issues, read again on the day, with #2306's and #2334's state and whether #2306 can be fixed from our side.
- [ ] **A2. What each app rests on, checked against the tables below** by a search of the tree, so nothing of a bump is found late.
- [ ] **A3. What a dev build costs to depend on:** the pin exact with its hash as any package's, its extensions' pins, how long upstream keeps them served, and the way back to 1.32.0.

### Part B: tried in the engine's bare host (one or two sessions; in a worktree, not merged)

- [ ] **B1. The engine's own gate** (`just duckdb check`) on the candidate, in three browsers: what fails, and why.
- [ ] **B2. The lockdown holds,** read back, with the 2.0 line's spill (`js_buffer://tmp`) on and off: whether the spill works once locked, and what it costs the tab.
- [ ] **B3. The extensions load before the lock** and read a file each: Parquet, JSON, and **Excel, on 1.32.0 as well**, so Tycho's Excel research starts from a fact.
- [ ] **B4. The gotchas tried again** (`CLAUDE.md`, "DuckDB-Wasm 1.32.0 gotchas"), those a check or a short script can settle: which are gone, which stay. The open past 2 GiB, the wide file's first rows, and the filter's `WHERE` against its `CASE` first.
- [ ] **B5. Remote reads** from a host that checks `If-Match` and one that doesn't: the requests and bytes against 1.32.0's.
- [ ] **B6. The bundles' sizes,** compressed, and the engine's start, against 1.32.0's: enough to tell a clear loss, not a measurement for the record.

### Part C: decided (one session, the owner's forms)

- [ ] **C1. Take it, wait, or take a dev build,** with A's and B's evidence. DuckDB-Wasm has only been pinned at a stable release, so a dev build is a repo-wide decision and goes in the root `docs/DECISIONS.md`, revising its 2026-12-17 bullet there ("Toolchain and build"), which holds the pins until a stable DuckDB-Wasm on DuckDB 2 ships.
- [ ] **C2. If it's taken,** M2 is specced here and each app's section made exact, with which bundle each app loads, and how the upgrade is backed out: no app deployed until its own section is ticked. **If it waits,** what would reopen it is written down (a stable release on 2.0, or #2306 fixed), each app's section is cut to a line that says so, and Tycho's two memory questions are given an answer of their own: measured on 1.32.0, or left waiting.
- [ ] **C3. The order after,** confirmed: "What happens next", below.
- [ ] The findings are a note in `docs/research/duckdb-upgrade.md` at the repo root.

---

## What happens next, either way

**Excel comes first,** by the owner's choice (2026-12-26). The observatory and Kirkwood, which have waited while Tycho was built, catch up right after it, before Tycho's "The first screen, drawn again":

| | M1 says take it | M1 says wait |
|---|---|---|
| 1 | M2: the pin moved, the core and Tycho working on it | — |
| 2 | Tycho's "Excel files, read and exported" | the same, on 1.32.0 |
| 3 | The observatory's one re-measure, over the dependency upgrade, the engine split, and DuckDB together; and Kirkwood's catch-up | the same, with no DuckDB in it |
| 4 | Tycho's "The first screen, drawn again" | the same |

**Beside any of these,** sessions that are no milestone may run, each with its own code review if it changes code: Kirkwood's dependency runs, the observatory's four jobs that don't wait (its PLAN, "Catching up"), and Tycho's "Between milestones".

## What the upgrade asks of each app

The tasks are each app's own; this is where to find them, and why each is touched.

| App | Uses DuckDB for | Its section |
|---|---|---|
| Tycho | Everything: the engine's core and Tycho's plugins, its JSON extension, its bundles in R2, its data scripts | [`apps/tycho/PLAN.md`](../../apps/tycho/PLAN.md), "The DuckDB upgrade" |
| The observatory | Both contenders load the engine's core, and its data files are built with native DuckDB | [`apps/observatory/PLAN.md`](../../apps/observatory/PLAN.md), "The DuckDB upgrade" |
| Kirkwood | Nothing in the app; two offline data scripts use native DuckDB | [`apps/kirkwood/PLAN.md`](../../apps/kirkwood/PLAN.md), "The DuckDB upgrade" |

The core's own part, for M2: the bundles' names (`web/src/engine.ts`), the Parquet extension's pins, by platform (`web/duckdb-extensions.json`: `wasm_mvp` has no 2.0.1 build), the gotchas' heading and entries (`CLAUDE.md`), and every other place the version or a bundle is named (`README.md`, `crate/src/bridge.rs`): `git grep -nE '1\.32\.0|v1\.4\.3|duckdb-(eh|mvp)|wasm_(eh|mvp)'`.

---

## Open questions

None of the engine's own. What Tycho asks of a newer DuckDB (its memory budget, "Show all rows"' condition) is in its `PLAN.md`, "Open questions".
