# PLAN.md — duckdb

What's next for the DuckDB engine: the active milestone's "done when" checks, the work after it, and open questions. Only what's still open lives here. It's the one plan for the engine's core: what an app must do when the core changes is in that app's `PLAN.md`, linked below, and a change to an app's plugin is that app's.

**Goal:** the newest DuckDB each app can rest on, behind the same six calls, with nothing an app relies on changed unsaid.

**Where everything else lives:** what it offers today in [`README.md`](README.md); its rules and gotchas in [`CLAUDE.md`](CLAUDE.md); decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md); finished milestones in [`docs/milestones.md`](docs/milestones.md); surprises in [`docs/LESSONS.md`](docs/LESSONS.md). It has no budgets: each app measures a change against its own.

---

## Status

| Milestone | Title | Status |
|---|---|---|
| M1 | The DuckDB upgrade, researched: which version, what it changes, and take it or wait | **Active**: Part A done 2026-12-27; Part B next |
| M2 | The upgrade, taken | Only if M1 decides so; specced at M1's close |

**Closing a milestone:** every "done when" check passes, `just duckdb check` among them if the core changed; new decisions are in `docs/DECISIONS.md` (one that binds every app in the root's, "Toolchain and build"); a `docs/LESSONS.md` entry is written; and the spec and evidence move from here to the end of `docs/milestones.md`, leaving one row above. **M2 closes with the core's part and Tycho's "The DuckDB upgrade" section ticked,** and the observatory's contenders building and linting on it, their changed bytes a line in its drift note. The observatory's and Kirkwood's own sections are theirs to tick as they catch up, and neither app deploys on the new DuckDB before it has.

---

## Active milestone: M1, the DuckDB upgrade, researched

**Why now.** The pin is DuckDB-Wasm 1.32.0 (DuckDB 1.4.3), a year old. Tycho's next work rests on the version: the Excel extension is built for one DuckDB, and the memory budget's questions are measurements of the pinned one. And the observatory has a re-measure waiting, which should be run once and not twice.

**What is known** (Part A, read 2026-12-27, no DuckDB-Wasm build run): [`docs/research/duckdb-upgrade.md`](../../docs/research/duckdb-upgrade.md) at the repo root, with the evidence. In short:

- **No stable release to take.** 1.32.0 is npm's newest stable. GitHub's v1.33.0 says it has "no real differences from 1.32.0" and never reached npm; one on DuckDB 2.0 is asked for (duckdb-wasm #2334, open, unanswered).
- **Two lines of dev builds:** DuckDB 1.5's (npm's `latest`, dev57, on 1.5.4; the newer dev65, on 1.5.6), with the `mvp` and `eh` bundles and no builds since September; and 2.0's (`next`, 1.33.1-dev136.0, 2026-12-14, on DuckDB 2.0.1 exactly), with `base` and `threads` in their place.
- **The 2.0 line is the one to try.** The 1.5 line costs Tycho the same SQL change (`date_trunc`) and fixes neither the open past 2 GiB nor the wide file.
- **The blocker isn't ours:** the URI-encoded `If-Match` (duckdb-wasm #2306, open) is the `httpfs` extension's, which no app loads. B5 confirms it by the requests.
- **Staying isn't free:** DuckDB 1.4's support ended 2026-11-17.
- **apache-arrow doesn't have to move:** dev136 still asks for `^17`.
- **The extensions are published for both,** Excel among them: 1.4.3 and 2.0.1, `wasm_eh` in each and `wasm_threads` in 2.0.1. `base` loads `wasm_eh`'s.
- **A fallback, if dev136 falls short:** Haybarn, another build of DuckDB 2.0.1, for threads that can't load extensions or for a large extension (the note, "Haybarn, a fallback").
- What the 2.0 builds change, and what each bump must check: `.claude/rules/toolchain.md`, the bullets on a DuckDB-Wasm bump.

**Not in it:** the pin moved, an app's code changed, or a scenario measured. The trial is thrown away.

### Part A: read (one session; no code), done 2026-12-27

- [x] **A1. The candidates, each with what it fixes and breaks:** stay on 1.32.0; the dev57 line (and which DuckDB it holds); the newest `next`. From upstream's log and issues, read again on the day, with #2306's and #2334's state and whether #2306 can be fixed from our side. *The note, "The candidates" and "The 2.0 line's open faults": dev136 to try, the 1.5 line set aside. #2306 is open with its fix (PR #2297) unmerged, and doesn't reach our reads; #2334 is open, unanswered.*
- [x] **A2. What each app rests on, checked against the tables below** by a search of the tree, so nothing of a bump is found late. *The note, "What each app rests on". Found beyond the tables: `date_trunc`'s type and the scripts' lambdas (Tycho's section), `opfs.disabled` and `spill` (the core's part, below).*
- [x] **A3. What a dev build costs to depend on:** the pin exact with its hash as any package's, its extensions' pins, how long upstream keeps them served, and the way back to 1.32.0. *The note, "What a dev build costs to depend on": the pin is as firm as a stable one, the way back is a revert, and if one is ever pinned, its DuckDB should be a release's own commit, since only a release's extensions stay served (C1 decides).*

### Part B: tried in the engine's bare host (one or two sessions; in a worktree, not merged)

The candidate is 1.33.1-dev136.0, or a newer `next` whose DuckDB is a release's own commit (2.0.2 is planned for 2027-01-13), its `base` bundle, opened with `opfs: { disabled: true }`.

- [ ] **B1. The engine's own gate** (`just duckdb check`) on the candidate, in three browsers: what fails, and why.
- [ ] **B2. The lockdown holds,** read back, with the 2.0 line's spill (`js_buffer://tmp`) on and off. **On:** the spill works once locked; **a spilled join and a spilled `GROUP BY` of known answers are right, run twice** (duckdb-wasm #2277: wrong rows with no error, or a hang, on the older builds' spill), the `memory_limit` set small before the lock; and the tab's memory before, during, and after is recorded. **Off:** the same queries are refused as out of memory, as on 1.32.0, and the lock still reads as held.
- [ ] **B3. The extensions load before the lock** and read a file each: Parquet, JSON, and **Excel, on 1.32.0 as well**, so Tycho's Excel research starts from a fact. No request for `httpfs` as they load (#2352), counted at the server.
- [ ] **B4. The gotchas tried again** (`CLAUDE.md`, "DuckDB-Wasm 1.32.0 gotchas"), those a check or a short script can settle: which are gone, which stay. The open past 2 GiB, the wide file's first rows, and the filter's `WHERE` against its `CASE` first; then a canceled query's roll-back and `readFile`'s guard against a one-byte file.
- [ ] **B5. Remote reads** from a host that checks `If-Match` and one that doesn't: no `If-Match` and no whole-file `GET` among the requests, counted at the server (Playwright doesn't see them; the host that checks the header is written for this). The bytes are recorded beside 1.32.0's.
- [ ] **B6. The bundles' sizes,** compressed, and the engine's start, against 1.32.0's: figures for C1 to weigh, not a measurement for the record. (By the packages alone, the wasm is +11% at brotli 9.)
- [ ] **B7. Two engines started at once on one origin,** as two tabs or the observatory's two contenders do: both ready, 20 times of 20, with the private file system disabled, and nothing of DuckDB's left in the origin's storage. The control, without the setting, 20 times too: if it never fails, the note says #2303 wasn't reproduced (it's a race).
- [ ] **B8. A spill to disk, tried only if B2's costs the tab too much memory;** else this is ticked as not needed. B2's spilled queries again, with DuckDB's temp directory in the browser's private file system (`temporaryDirectory`, that file system mounted), one tab, three browsers. **It stops, and the idea is dropped, at the first** wrong answer, hang, or crash; a lock that doesn't hold; a query over twice B2's time; the tab's memory no lower than B2's; or a file still there after a clean close, or after a killed tab's next start. **Nothing here is adopted by the upgrade:** M2 ships the default spill or none. A trial that passes is only written down, and using it would be a milestone of its own, the owner's to open (the note, "A spill to disk").

### Part C: decided (one session, the owner's forms)

- [ ] **C1. Take it, wait, or take a dev build,** with A's and B's evidence. DuckDB-Wasm has only been pinned at a stable release, so a dev build is a repo-wide decision and goes in the root `docs/DECISIONS.md`, revising its 2026-12-17 bullet there ("Toolchain and build"), which holds the pins until a stable DuckDB-Wasm on DuckDB 2 ships. The rule for picking one (its DuckDB a release's own commit) is decided with it.
- [ ] **C2. If it's taken,** M2 is specced here and each app's section made exact, with which bundle each app loads, and how the upgrade is backed out: no app deployed until its own section is ticked. **If it waits,** what would reopen it is written down (a stable release on 2.0, or the fix of whatever B found), each app's section is cut to a line that says so, and Tycho's two memory questions are given an answer of their own: measured on 1.32.0, or left waiting. Then 1.32.0's `mvp` fallback is tried too: by its script, it may lose every error's words (#2267).
- [ ] **C3. The order after,** confirmed: "What happens next", below.
- [ ] The findings are a note in `docs/research/duckdb-upgrade.md` at the repo root (Part A's are; B's go beside them).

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

The core's own part, for M2: `db.open`'s two new settings (`opfs: { disabled: true }`, and `spill` said either way; if it's on, the README's "Limits" says a locked query may write to `js_buffer://tmp`, in the tab's memory), `selectBundle` given the one bundle chosen (given both, it picks `threads` on our pages), the words of a load refused where wasm exceptions are missing (no `mvp` to fall back to), the bundles' names (`web/src/engine.ts`), the Parquet extension's pins, by platform (`web/duckdb-extensions.json`: `wasm_mvp` has no 2.0.1 build), the gotchas' heading and entries (`CLAUDE.md`), and every other place the version or a bundle is named (`README.md`, `crate/src/bridge.rs`): `git grep -nE '1\.32\.0|v?1\.4\.[3-5]|duckdb-(eh|mvp)|wasm_(eh|mvp)'`.

---

## A faster start

Two ideas from Haybarn, in no milestone yet, neither needing it. Either is taken after M1, on the version it picks, and measured before and after.

- **The extensions downloaded side by side.** Each `LOAD` fetches its file with a blocking request, one after the other, once the engine is up. Fetched into the browser's cache while the engine starts (after first paint), each `LOAD` would find its file there. To check: that the worker's blocking request is answered from that cache in three browsers, and that nothing is fetched twice. Worth more with each extension added (Excel, next).
- **The compiled engine kept between visits.** Chrome can keep compiled wasm, but DuckDB-Wasm counts the download's progress on a wrapped response, which by upstream's account hides it from that cache (dev136's source still does; the fix, duckdb-wasm #2278, is open). Haybarn, with the fix, reports 87 ms to open a database on a repeat visit, from about 230. To check: whether a worker plugin can do it for us with the progress kept, and whether Chrome's cache is written soon enough to matter (Haybarn says current Chrome waits minutes). Safari keeps none.

---

## Open questions

None of the engine's own. What Tycho asks of a newer DuckDB (its memory budget, "Show all rows"' condition) is in its `PLAN.md`, "Open questions".
