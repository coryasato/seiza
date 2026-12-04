# Tycho: a state machine for a view's rows

**Temporary.** Guidance for one session (and the milestone it opens), written 2026-12-03 by the session that closed "Builds under every interplay". It is that session's findings and advice, not a spec: verify each claim against the code before building on it. When the milestone it guides closes, this file is deleted, and what it decided lives in `apps/tycho/docs/DECISIONS.md` and the crate's `CLAUDE.md`.

Paths are relative to `apps/tycho/` unless they start at the repo root.

## Why

"Builds under every interplay" wrote a check of every way a build starts and stops (`perf/interplay.ts`), ran it at random and in named scenarios, and fixed what it found. What DuckDB's side does held up: across 40 random sessions and every scenario twice, no two builds overlapped, no table leaked, nothing was left uncompressed, and memory came back. The engine's lanes, the queue, the admission, and the table are sound and are **not** this work.

What didn't hold up is the workbench's bookkeeping of one view's rows: which filters and sort the rows on screen have, which are asked, what build is out, which log steps wait for it and how each came to wait, and what the log's current entry says. The thirteen cases below were found there, nearly all **by reading, not by running**: four code reviews in a row each found one in the same function (`Workbench::stop_one_filter`), each one step further back in a visitor's session than the last (a filter typed; a `hide` before it; an `undo` before that; a step said "Not counted" before that). Two faults and one decision are still open (below). The random session can't find them: it varies the turns, not the states between them, at four minutes a seed.

Three causes, as this session reads them:

1. **The state is spread over about eight fields with unwritten rules between them:** `Workbench::rows_applied`, the controller's filters and sort, `Workbench::filtering` (a `Filtering`, with `copying` for rows asked with a sort), `Workbench::uncounted`, the log's current entry, each entry's reply (`Counting`, a count, "Not counted…", "Stopped…"), each waiting entry's tag (`Asked::Own`, `Later`, `Restored`), and the table's own ask (`Rows`' sort ask, `table::Over`).
2. **Every operation is written twice,** once for the shown view and once for a parked one (`workbench/viewing.rs`' `Parked`: `filtering`, `finished`, `landing`, `sort_cleared`, `rows_applied`). Two faults were a parked twin that had drifted from its shown one; a fix to one copied the other's fault.
3. **No native test reaches it.** The workbench is the web build's (`#[cfg(target_family = "wasm")]`), so every fix was checked by a browser scenario of two to three minutes. The pieces that are natively tested (`Log`, `Tasks`, `Views<P>`, `Rows` over a fake runner, `peak`) produced almost none of these faults.

And one thing the code can't know today: **how an entry came to be current.** A waiting entry's tag is its history (its own step, a later step, given back by `undo`), but the tag lives on the build, and a build replaced by another for different filters drops its entries (`sync_rows` stores them in `uncounted`, then takes and discards them a few lines on when the next build's filters differ). Three fixes tried to reconstruct the tag afterwards (from `uncounted`, from the log's walk, from the entry's reply); each was partly wrong.

## The faults, as cases

Each is a sequence of events and what must be true after. They are the new design's first test cases. Where a browser step exists, it's named; the full account of each is in `PLAN.md`'s active milestone until it closes, then `docs/milestones.md`.

| Case | Sequence | Must hold | Was | Step |
|---|---|---|---|---|
| A Stop of one filter of a shared build | `filter A`, `filter B` while A's index builds; Stop A's row | A gone, its step stopped; B's step kept, its index built alone | both filters stopped | `filters`, "two filters…" |
| A parked view's rows' copy stopped | a sorted view, a filter (its rows wait for their copy), park, Stop the copy; show | the filter, no sort, nothing built again | sort and copy asked again on show | `stops`, "a parked view's rows' copy" |
| A Stop leaving no filter over rows that keep one | A landed; `filter B`, `clear filter A` while B builds; Stop B | no filter, the clear's step counted with every row | the clear's step counting for good | `filters`, "a Stop leaving no filter…" (three forms) |
| A refused sort read as an answer | the same, sorted, the copy of every row refused | the kept steps fail with the reason | settled as counted | none (read) |
| A going back refused, unsaid | a Stop whose way back the controller refuses | said in the notice; log and controller agree | dropped | none (read) |
| A clear's step while its copy waits | the clear first, under a sort, then B added and stopped | the clear's step "Counting…" until its copy lands | "Not counted" | `filters`, "the same, the step stopped the current one" |
| A parked view's Stop of `undo`'s build | A, B landed; `undo`; `hide x`; park; Stop the index | rows stay [A, B]; a step says the going back stopped; the `hide`'s step counted over them; nothing built on show | `hide` counting for good, no step, index rebuilt on show | `stops`, "a parked view's index `undo` asked" |
| A step between two filters | `filter A`, `hide x`, `filter B` while A builds; Stop B's row | A's own step counted once its index is in, and the `hide`'s | A's step "Not counted" for good | `filters`, "the later's Stop past a step between" |
| A build with only later steps | the same, then Stop the rebuilt index | no "Stopped going back" step (nothing went back) | one was said | none (read) |
| `undo`'s entry taken as a build's own | A, B landed; `undo`; `filter C`, Stop C's row; Stop the rebuilt index | rows stay [A, B]; one "Stopped going back" step; A's step keeps its count | filters cleared, A's step "Stopped before it was built" | `filters`, "a filter's Stop over `undo`'s build" |
| **Open:** the same, A never counted | `filter A`, `filter B` while A builds (A "Not counted" for good), B lands; `undo`; `filter C`, Stop C's row; Stop the rebuilt index | as above | A is read as the build's own (its reply isn't a count), said stopped; the log and the rows part | none (read, by the fourth review) |
| **Open:** a stale rows notice hides a refused way back | an old "Couldn't filter…" still up; a later failure moves the log and its way back is refused | the refusal said | `end_entries` can't tell the failure's own notice from an older one about the rows | none (read) |
| **Open, the owner's words:** a going back refused | A, B landed; `undo`; the index of A refused at its admission (or failed) | the log describes the rows shown | the current entry stays on A's state while the rows stay [A, B]; no step says so | none (`?bench&peak_line_mib=` can reach it, as `perf/group.ts` does) |

The last is `PLAN.md`'s open question "A going back refused": a Stop says "Stopped going back: the rows stayed as they were" as a step; a refusal has no words yet.

## What is decided already

The behavior is specified; the faults were the code not following it in some state. In `docs/DECISIONS.md`, "Scope": 2026-12-01 ("A chip's × and a task's Stop… are one act: the view gets back what its rows show"; a sort's rows kept while its copy builds), 2026-12-02 ("A filter's Stop stops that filter alone", "A filter's Stop as built"), 2026-12-03 (a parked view's Stop is a shown view's). And 2026-11-30 (one queue, admission) for what surrounds it. The new design implements these; where they leave a cell empty, the owner decides before it's built.

## What this session would build

Not a spec. One way to do it, to be checked against the code first.

- **One pure type for a view's rows, the same for a shown view and a parked one,** in a module of its own with no GPUI, no engine, and no `wasm` gate. Its state: the filters and sort the rows on screen have; those asked; the build out, if any (an index, a copy of rows, a copy of every row; waiting, running, stopping); and the steps waiting, each with how it came to wait, kept for as long as the step can still be counted (not dropped with a build).
- **Events in, effects out.** Events: a step asked (filters changed, sort changed, neither); `undo` or a way back; a build landed, failed, or was refused; Stop of the build; Stop of one filter; the view parked, shown, closed; a file replaced. Effects, returned as data: start a build, cancel one, drop a table, settle / stop / fail / rebase a log entry, add a step, set the controller, say a notice. The workbench only carries effects out, so its `wasm`-only code stops deciding anything.
- **Whether "parked" is state or just where effects are held** is the first design question: most parked faults were effects applied at the wrong time (at show, or never), so a view that queues the effects that need its table, and applies them on show, may be all "parked" needs to mean.
- **A model test, native, over random event sequences,** thousands a second, against invariants the reviews kept rediscovering:
  - no entry says "Counting" unless a build holds it;
  - the log's current entry's filters and sort are the controller's, and are what the rows show or what the build out will give;
  - a Stop never changes the rows on screen;
  - a step that landed is never said stopped or failed;
  - any sequence with park and show inserted anywhere ends in the same state as without them;
  - every build started is ended exactly once (landed, failed, refused, or canceled), and its table dropped unless a view holds it.
- **The table of transitions written down first,** states against events, as a document the owner reads. Its empty or surprising cells are decisions. "A going back refused" is one; expect a few more.

## What it must not touch

- `engines/duckdb/` (the lanes, `ViewRows`, `FilterJob`, `Copies`, the checkpoint): sound under every run.
- `crate/src/task.rs` (the queue) and `crate/src/peak.rs` (admission): natively tested and sound.
- `components/tall-table/`: no change asked.
- The log's own model (`crate/src/log.rs`: entries, `from`, per-view current): keep, but its helpers that exist only to reconstruct history (`filter_step`'s walk, `waited_for`, `changes_filters` as a tag's source) should become unnecessary; say which go.
- What the page shows: `FrameView` and its words are unchanged. This is a refactor with the decisions as its spec, so a visitor sees no difference except the open faults fixed.

## Where to read

- The functions that hold the logic today, all in `crate/src/workbench.rs` unless said: `sync_rows`, `filtered`, `apply_filtered`, `rows_in`, `stop_filter` (shown and parked branches), `stop_one_filter`, `count_every_row`, `stop_filter_task`, `end_entries` / `fail_entries`, `give_back`, `restore`, `undo`, `back_to`, `sort_built`, `land_shown`, `stop_sort`, `sort_ended`, `queue_sort`, `sort_asked`; `workbench/viewing.rs`' `switch_view`, `close_view`, `Parked`; `crate/src/table.rs`' `Rows::sort`, `ask_rows`, `land`, `sort_to` (the table's half of a sort's ask).
- `crate/CLAUDE.md`: "The controller", "The command bar and the log", "Views", "Tasks".
- `docs/LESSONS.md`: the entries for "Builds under every interplay" (three parts) and "The chips' wait".
- This session read the filter side closely and the sort side (`stop_sort`, `sort_cleared`, `landing`, `Rows`' ask) much less. Start the research there: the sort's ask lives partly in the table's delegate, which may decide how much one type can own.

## How to know it worked

- The model test, with each case above as a named sequence.
- `just tycho interplay --no-skip` (every scenario) and seeds 1 to 10: they pass on the build this replaces, and their steps are the reproductions above. `perf/CLAUDE.md` describes each.
- `just tycho filter`, `group`, and `views` in three browsers; `sorts`, `sorts --shared`, `builds`, `memory` in Chromium.
- `just tycho check`: the wasm's size against the last close (the new module should cost little; say what it does).
- Fewer lines in `workbench.rs` that are `cfg(target_family = "wasm")` and decide something.

## Constraints

- It lives in Tycho's crate: there's no second consumer (root `CLAUDE.md`, "Tiers").
- The pattern for native tests exists: `Rows` over a fake runner (`crate/src/table.rs`' tests), `Views<P>` over any payload.
- One milestone, planned in parts (the `milestone` skill), research and the transition table first, reviewed by the owner before code. A part per side (filters, then sorts, then parked) may be right; the swap behind the workbench is its own part, gated by the browser checks.

## The cleanup that goes with it

The owner's ask (2026-12-03): once this succeeds, the back-and-forth about these faults is cleaned out of the codebase. Where it is:

- `docs/DECISIONS.md`, "Scope", 2026-12-02 and 2026-12-03: three long bullets that narrate fixes and their reviews. The rule is that a replaced decision is marked *Superseded*, never deleted (root `CLAUDE.md`, "Docs: one home per fact"): the new milestone writes one bullet for the model, and asks the owner whether these are marked superseded as they stand or condensed.
- `crate/CLAUDE.md`, "The command bar and the log", "Views", and "Tasks": clauses added fault by fault (`uncounted`, `count_every_row`, `waited_for`, `asked_back_alone`, the parked Stop). Rewritten from the new module, current state only.
- `perf/CLAUDE.md`: `interplay.ts`' entry and `filter.ts`' grew a sentence per fault. Condensed to what each scenario covers; the scripts' headers keep the detail.
- `perf/interplay.ts`, `perf/duckdb-side.ts`, `perf/filter.ts`: comments that retell a fault's history ("seed 4", "it was read as…"). Kept where they say why a wait or a guard exists; cut where they narrate.
- `crate/src/workbench.rs`: the comments on the functions above, which argue with earlier fixes. Most go with the code they describe.
- `docs/milestones.md` and `docs/LESSONS.md` are history and are never edited (root `CLAUDE.md`); their entries for "Builds under every interplay" are long. If the owner wants them shortened, that is a ruling against that rule, asked for explicitly, not done in passing.
- This file: deleted.
