# PLAN.md — duckdb

What's next for the DuckDB engine: the active milestone's "done when" checks, the work after it, and open questions. Only what's still open lives here. It's the one plan for the engine's core: what an app must do when the core changes is in that app's `PLAN.md`, linked below, and a change to an app's plugin is that app's.

**Goal:** the newest DuckDB each app can rest on, behind the same six calls, with nothing an app relies on changed unsaid.

**Where everything else lives:** what it offers today in [`README.md`](README.md); its rules and gotchas in [`CLAUDE.md`](CLAUDE.md); decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md); finished milestones in [`docs/milestones.md`](docs/milestones.md); surprises in [`docs/LESSONS.md`](docs/LESSONS.md). It has no budgets: each app measures a change against its own.

---

## Status

| Milestone | Title | Status |
|---|---|---|
| M1 | The DuckDB upgrade, researched: which version, what it changes, and take it or wait | Done 2026-12-27: taken, 1.33.1-dev136.0 ([`docs/milestones.md`](docs/milestones.md)) |
| M2 | The upgrade, taken: the core and Tycho on DuckDB 2.0.1, Tycho deployed | Done 2026-12-28 ([`docs/milestones.md`](docs/milestones.md)) |

**Closing a milestone:** every "done when" check passes, `just duckdb check` among them if the core changed; new decisions are in `docs/DECISIONS.md` (one that binds every app in the root's, "Toolchain and build"); a `docs/LESSONS.md` entry is written; and the spec and evidence move from here to the end of `docs/milestones.md`, leaving one row above. A change that reaches the observatory's contenders leaves both building and linting, their changed bytes a line in its drift note. The observatory's and Kirkwood's own sections on the upgrade are theirs to tick as they catch up, and neither app deploys on DuckDB 2.0.1 before it has.

---

## Active milestone

None. The core changes next if Tycho's memory session turns the spill on (below).

---

## What happens next

The owner's order (2026-12-26; the memory session placed 2026-12-27, the held read 2026-12-28):

| | What | Whose |
|---|---|---|
| 1 | A read the worker never gets an answer to, in WebKit: a session of its own | Tycho's ("Open questions") |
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
| Tycho | Everything: the engine's core and Tycho's plugins, its JSON extension, its bundles in R2, its data scripts | Done, with M2 ([`docs/milestones.md`](docs/milestones.md)) |
| The observatory | Both contenders load the engine's core, and its data files are built with native DuckDB. The builds are done; the rest as it catches up | [`apps/observatory/PLAN.md`](../../apps/observatory/PLAN.md), "The DuckDB upgrade" |
| Kirkwood | Nothing in the app; two offline data scripts use native DuckDB. As it catches up | [`apps/kirkwood/PLAN.md`](../../apps/kirkwood/PLAN.md), "The DuckDB upgrade" |

---

## A faster start

Two ideas from Haybarn, in no milestone yet, neither needing it. Either is taken after M2, on its version, and measured before and after.

- **The extensions downloaded side by side.** Each `LOAD` fetches its file with a blocking request, one after the other, once the engine is up. Fetched into the browser's cache while the engine starts (after first paint), each `LOAD` would find its file there. To check: that the worker's blocking request is answered from that cache in three browsers, and that nothing is fetched twice. Worth more with each extension added (Excel, next).
- **The compiled engine kept between visits.** Chrome can keep compiled wasm, but DuckDB-Wasm counts the download's progress on a wrapped response, which by upstream's account hides it from that cache (dev136's source still does; the fix, duckdb-wasm #2278, is open). Haybarn, with the fix, reports 87 ms to open a database on a repeat visit, from about 230. To check: whether a worker plugin can do it for us with the progress kept, and whether Chrome's cache is written soon enough to matter (Haybarn says current Chrome waits minutes). Safari keeps none.

---

## Open questions

None of the engine's own. What Tycho asks of a newer DuckDB (its memory budget, "Show all rows"' condition) is in its `PLAN.md`, "Open questions".
