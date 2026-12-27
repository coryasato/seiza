# PLAN.md — duckdb

What's next for the DuckDB engine: the active milestone's "done when" checks, the work after it, and open questions. Only what's still open lives here. It's the one plan for the engine's core: what an app must do when the core changes is in that app's `PLAN.md`, linked below, and a change to an app's plugin is that app's.

**Goal:** the newest DuckDB each app can rest on, behind the same six calls, with nothing an app relies on changed unsaid.

**Where everything else lives:** what it offers today in [`README.md`](README.md); its rules and gotchas in [`CLAUDE.md`](CLAUDE.md); decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md); finished milestones in [`docs/milestones.md`](docs/milestones.md); surprises in [`docs/LESSONS.md`](docs/LESSONS.md). It has no budgets: each app measures a change against its own.

---

## Status

| Milestone | Title | Status |
|---|---|---|
| M1 | The DuckDB upgrade, researched: which version, what it changes, and take it or wait | Done 2026-12-27: taken, 1.33.1-dev136.0 ([`docs/milestones.md`](docs/milestones.md)) |
| M2 | The upgrade, taken | **Active**: Parts A and B done 2026-12-27; Part C next |

**Closing a milestone:** every "done when" check passes, `just duckdb check` among them if the core changed; new decisions are in `docs/DECISIONS.md` (one that binds every app in the root's, "Toolchain and build"); a `docs/LESSONS.md` entry is written; and the spec and evidence move from here to the end of `docs/milestones.md`, leaving one row above. **M2 closes with the core's part and Tycho's "The DuckDB upgrade" section ticked,** and the observatory's contenders building and linting on it, their changed bytes a line in its drift note. The observatory's and Kirkwood's own sections are theirs to tick as they catch up, and neither app deploys on the new DuckDB before it has.

---

## Active milestone: M2, the upgrade, taken

DuckDB-Wasm **1.32.0 → 1.33.1-dev136.0** (DuckDB 1.4.3 → 2.0.1) in the core and in Tycho, and Tycho deployed on it. Decided 2026-12-27: root [`docs/DECISIONS.md`](../../docs/DECISIONS.md), "Toolchain and build"; [`docs/DECISIONS.md`](docs/DECISIONS.md), "Engine and bridge"; Tycho's, "Scope". The evidence: [`docs/research/duckdb-upgrade.md`](../../docs/research/duckdb-upgrade.md). How each check of a bump is done: `.claude/rules/toolchain.md`.

**Not in it:** the spill turned on, the memory budget moved, Excel, the threaded bundle, a workaround taken out whose fault is gone (but Tycho's `open-file`), and any measurement of the observatory's.

**Four parts, five sessions** (D has two). Parts A, C, and D are Tycho's, and their checks are in [its PLAN](../../apps/tycho/PLAN.md), "The DuckDB upgrade", under the same letters; the core's are here.

| Part | What | Checks |
|---|---|---|
| A | What is right on both versions, done first on 1.32.0, so what breaks after is the upgrade's | Tycho's |
| B | The core moved, and its gate | below |
| C | Tycho working on it | Tycho's |
| D | Tycho's figures measured again; then every check on the final build, the deploy, the close | Tycho's |

**Between B and C Tycho isn't expected to work:** its `open-file` plugin was written for the old runtime, and its checks name the old bundles. No check of Part B needs it to, and it isn't deployed.

### Part B: the core (one session)

- [x] **B1. The pins:** `@duckdb/duckdb-wasm` at exactly `1.33.1-dev136.0`; the Parquet extension's at `v2.0.1`, `wasm_eh` alone (`base` loads from that folder; `wasm_mvp` has no 2.0.1 build); and with it, since its fetch fails at another version than the engine's, Tycho's JSON extension. apache-arrow stays 17. `deps.ts pins` passes. *2026-12-27:* `deps.ts pins` ok, apache-arrow still 17.0.0; both extensions fetched by their recipes and match their SHA-256.
- [x] **B2. The bundle and how it's opened:** `selectBundle` given `base` alone (given both, it picks `threads` on our pages); `db.open` with `opfs: { disabled: true }` and `spill: false`. The gate holds both: a query over a small `memory_limit` is refused as out of memory, and nothing of DuckDB's is in the origin's storage after a start. *2026-12-27:* the gate's `memory` and `start` cases, each seen to fail with the setting taken out: a sorted copy of 3 million rows is refused at 128 MB, and finishes there with the spill on; the origin's storage is empty, and holds DuckDB's `duckdb/scratch/…` with `opfs` left alone. The storage is read in Chromium and Firefox; in WebKit, whose test pages have none, once by hand on a profile on disk: empty.
- [x] **B3. A browser without wasm exceptions is told so.** There is no `mvp` to fall back to, and `selectBundle` throws: the engine is `Failed` in words that name the browser as the reason, tried by a check that takes the feature away. *2026-12-27:* "This browser can't run DuckDB: it has no WebAssembly exception handling", the gate's `unable` case, in three browsers: no worker made, and a retry says the same.
- [x] **B4. A file broken by a failed read is known by its new words too:** `EngineError::is_read_failure` takes "don't know what type:" beside "TProtocolException", with a native test. Until it does, a page that meets a file another query's read broke doesn't register it again. *2026-12-27:* **and by a third,** "invalid TType": which one comes is chance (`docs/DECISIONS.md`, "Engine and bridge", 2026-12-27). All three in the native test, and the gate's `unread` case breaks a file and reads it again.
- [x] **B5. `just duckdb check` passes in three browsers,** the bare `NULL`'s text changed to Arrow's `null`. *2026-12-27, on the final build:* 140 checks in each of Chromium, Firefox, and WebKit; lint; 33 native tests.
- [x] **B6. The start that stalled, looked for again:** 1,000 starts in Chromium and 100 each in Firefox and WebKit on this build, on a busy machine as well as a quiet one, each keeping the engine's status, its calls, and the last thing it said. If one stalls, what stalled is written down and the owner is asked before Part C. None is not a proof: Tycho's Retry (Part A) is built either way. The Retry is Tycho's alone: a contender of the observatory's that stalls is a failed run, or a reload, as today. *2026-12-27:* **none stalled or failed.** Chromium 1,000 (200 one at a time on a quiet machine, 800 five at once), Firefox 100 and WebKit 100 (two at once), half of each under the lock, the busy ones beside release builds at a load average of up to 28 on 8 cores. From the start to Parquet loaded, or locked: 0.46 s at the median when quiet, 8.9 s at the longest when busy.
- [x] **B7. The workarounds stay,** each comment and gotcha saying what is so on this version: the canceled query's roll-back (`runQuery`), `sql::keep_case`, `sql::union_all`, `readFile`'s guard (its fault is still there). Taking one out is a change of its own later, with a check that fails without it on 1.32.0. *2026-12-27:* all four stay, each saying which version its fault is on.
- [x] **B8. The documents name what's in the tree:** the gotchas' heading and entries (`CLAUDE.md`: gone, changed, and the two new ones, compression at a `CHECKPOINT` and the workbook's stray byte), `README.md`, `crate/src/bridge.rs`, `web/src/engine.ts`, and `.claude/rules/toolchain.md`. Found by `git grep -nE '1\.32\.0|v?1\.4\.[3-5]|duckdb-\(?(eh|mvp)|wasm_\(?(eh|mvp)|two (oversize |DuckDB )?(wasm )?bundles'`, whose Tycho lines are Part C's; a data file's `MANIFEST.json` keeps the version that wrote it. *2026-12-27:* what the search still finds outside Tycho's and the observatory's files is history, or says which version a fault was found on.
- [x] **B9. The observatory's contenders build and lint on it,** the bundles' names changed where either needs them, and `just observatory bytes`' changed files are a line in its drift note. Nothing is measured. *2026-12-27:* all ten builds pass, and `just observatory lint`; the bundle's name changed in the justfile's two `--compressed` lists alone. The line is in the drift note.

*Part B's code review, 2026-12-27:* three findings, all fixed: a damaged Parquet file was registered again without end (Part B's two new words made more files read so), and, from Part A, a Retry pressed as the start fails was never forgotten, and `just tycho engine` couldn't run its silent-start runs against a deployed address. The gate again on the final build: 140 checks in each browser. Of the diff's 31 mutants, 22 caught, 9 that don't compile. What only a browser shows of the first two is Part C's (C3).

### The way back

- **Before the deploy,** Parts B to D are reverted. Part A stays: it's right on 1.32.0. The extensions' and the native DuckDB's pins go back with it.
- **After it,** the tree is reverted and `just tycho deploy` run again, which finds the old bundles still in R2. `wrangler rollback` would be quicker, but nobody has run it here: whether it brings a version's static assets back is read before the deploy (Tycho's D6). The old bundles are deleted by hand, once the deploy is checked, on the owner's word.
- **The decisions of 2026-12-27** that a revert undoes are superseded by the one that says why, and `.claude/rules/toolchain.md`'s rule for a dev build stands or goes with them.
- **Nothing of a visitor's needs undoing:** no app keeps a file in DuckDB's own format, and with `opfs` disabled DuckDB leaves nothing in the browser.
- **What sends it back to the owner:** a wrong answer, a lock that doesn't hold, or a fault of Tycho's checks that dev136 brought and we can't cure on our side.

---

## What happens next

The owner's order (2026-12-26; the memory session placed 2026-12-27):

| | What | Whose |
|---|---|---|
| 1 | M2: the upgrade, taken, and Tycho deployed on it | this file, and Tycho's "The DuckDB upgrade" |
| 2 | DuckDB's memory: the budget, the spill, and "Show all rows" | Tycho's |
| 3 | Excel files, read and exported | Tycho's |
| 4 | The observatory's one re-measure, over the dependency upgrade, the engine split, and DuckDB together; and Kirkwood's catch-up | theirs |
| 5 | The first screen, drawn again | Tycho's |

**If the memory session turns the spill on,** the core changes with it (`db.open`'s `spill`, for every host or as a value a host gives; the cap; the README's "Limits": a locked query may then write to `js_buffer://tmp`, in the tab's memory). It's before the observatory's re-measure, so that is still run once.

**Beside any of these,** sessions that are no milestone may run, each with its own code review if it changes code: Kirkwood's dependency runs, the observatory's four jobs that don't wait (its PLAN, "Catching up"), and Tycho's "Between milestones".

## What the upgrade asks of each app

The tasks are each app's own; this is where to find them, and why each is touched.

| App | Uses DuckDB for | Its section |
|---|---|---|
| Tycho | Everything: the engine's core and Tycho's plugins, its JSON extension, its bundles in R2, its data scripts. In M2 | [`apps/tycho/PLAN.md`](../../apps/tycho/PLAN.md), "The DuckDB upgrade" |
| The observatory | Both contenders load the engine's core, and its data files are built with native DuckDB. The builds in M2; the rest as it catches up | [`apps/observatory/PLAN.md`](../../apps/observatory/PLAN.md), "The DuckDB upgrade" |
| Kirkwood | Nothing in the app; two offline data scripts use native DuckDB. As it catches up | [`apps/kirkwood/PLAN.md`](../../apps/kirkwood/PLAN.md), "The DuckDB upgrade" |

---

## A faster start

Two ideas from Haybarn, in no milestone yet, neither needing it. Either is taken after M2, on its version, and measured before and after.

- **The extensions downloaded side by side.** Each `LOAD` fetches its file with a blocking request, one after the other, once the engine is up. Fetched into the browser's cache while the engine starts (after first paint), each `LOAD` would find its file there. To check: that the worker's blocking request is answered from that cache in three browsers, and that nothing is fetched twice. Worth more with each extension added (Excel, next).
- **The compiled engine kept between visits.** Chrome can keep compiled wasm, but DuckDB-Wasm counts the download's progress on a wrapped response, which by upstream's account hides it from that cache (dev136's source still does; the fix, duckdb-wasm #2278, is open). Haybarn, with the fix, reports 87 ms to open a database on a repeat visit, from about 230. To check: whether a worker plugin can do it for us with the progress kept, and whether Chrome's cache is written soon enough to matter (Haybarn says current Chrome waits minutes). Safari keeps none.

---

## Open questions

None of the engine's own. What Tycho asks of a newer DuckDB (its memory budget, "Show all rows"' condition) is in its `PLAN.md`, "Open questions".
