# Tycho: a state machine for a view's rows

**Temporary.** Guidance for one session (and the milestone it opens), written 2026-12-03 by the session that closed "Builds under every interplay". It is that session's findings and advice, not a spec: verify each claim against the code before building on it. When the milestone it guides closes, this file is deleted, and what it decided lives in `apps/tycho/docs/DECISIONS.md` and the crate's `CLAUDE.md`.

Paths are relative to `apps/tycho/` unless they start at the repo root.

## Why

"Builds under every interplay" wrote a check of every way a build starts and stops (`perf/interplay.ts`), ran it at random and in named scenarios, and fixed what it found. What DuckDB's side does held up: across 40 random sessions and every scenario twice, no two builds overlapped, no table leaked, nothing was left uncompressed, and memory came back. The engine's lanes, the queue, the admission, and the table are sound and are **not** this work.

What didn't hold up is the workbench's bookkeeping of one view's rows: which filters and sort the rows on screen have, which are asked, what build is out, which log steps wait for it and how each came to wait, and what the log's current entry says. The cases below (thirteen, and a fourteenth the research's read added) were found there, nearly all **by reading, not by running**: four code reviews in a row each found one in the same function (`Workbench::stop_one_filter`), each one step further back in a visitor's session than the last (a filter typed; a `hide` before it; an `undo` before that; a step said "Not counted" before that). Two faults and one decision are still open (below). The random session can't find them: it varies the turns, not the states between them, at four minutes a seed.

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
| A refused sort read as an answer | the same, sorted, the copy of every row refused | every row comes unsorted, the kept steps counted, and a step says the sort couldn't be kept (decided 2026-12-03, superseding "the kept steps fail with the reason") | settled as counted, nothing said | none (read) |
| A going back refused, unsaid | a Stop whose way back the controller refuses | said in the notice; log and controller agree | dropped | none (read) |
| A clear's step while its copy waits | the clear first, under a sort, then B added and stopped | the clear's step "Counting…" until its copy lands | "Not counted" | `filters`, "the same, the step stopped the current one" |
| A parked view's Stop of `undo`'s build | A, B landed; `undo`; `hide x`; park; Stop the index | rows stay [A, B]; a step says the going back stopped; the `hide`'s step counted over them; nothing built on show | `hide` counting for good, no step, index rebuilt on show | `stops`, "a parked view's index `undo` asked" |
| A step between two filters | `filter A`, `hide x`, `filter B` while A builds; Stop B's row | A's own step counted once its index is in, and the `hide`'s | A's step "Not counted" for good | `filters`, "the later's Stop past a step between" |
| A build with only later steps | the same, then Stop the rebuilt index | no "Stopped going back" step (nothing went back) | one was said | none (read) |
| `undo`'s entry taken as a build's own | A, B landed; `undo`; `filter C`, Stop C's row; Stop the rebuilt index | rows stay [A, B]; one "Stopped going back" step; A's step keeps its count | filters cleared, A's step "Stopped before it was built" | `filters`, "a filter's Stop over `undo`'s build" |
| **Open:** the same, A never counted | `filter A`, `filter B` while A builds (A "Not counted" for good), B lands; `undo`; `filter C`, Stop C's row; Stop the rebuilt index | as above | A is read as the build's own (its reply isn't a count), said stopped; the log and the rows part | none (read, by the fourth review) |
| **Open:** a stale rows notice hides a refused way back | an old "Couldn't filter…" still up; a later failure moves the log and its way back is refused | the refusal said | `end_entries` can't tell the failure's own notice from an older one about the rows | none (read) |
| **Decided 2026-12-03:** a going back refused | A, B landed; `undo`; the index of A refused at its admission (or failed) | a step names the entry it couldn't reach and says the rows stayed; `undo` from it goes to the entry before | the current entry stays on A's state while the rows stay [A, B]; no step says so | none (`?bench&peak_line_mib=` can reach it, as `perf/group.ts` does) |
| **Open, found by the research's read:** a sort's Stop over `undo`'s build | `sort a` lands, `sort b` lands; `undo`; the sort chip's × while a's copy builds | the rows keep sort b; one "Stopped going back" step; `sort a`'s step as it was | `Log::sort_ended`'s walk finds `sort a`'s own step and says it stopped; the view falls to the entry before it and the rows lose their sort | none yet (read): `chips` gains it |

The one before it was `PLAN.md`'s open question "A going back refused", answered 2026-12-03 (`apps/tycho/docs/DECISIONS.md`, "Scope"): a refusal is a step too, as a Stop's is.

## What is decided already

The behavior is specified; the faults were the code not following it in some state. In `docs/DECISIONS.md`, "Scope": 2026-12-01 ("A chip's × and a task's Stop… are one act: the view gets back what its rows show"; a sort's rows kept while its copy builds), 2026-12-02 ("A filter's Stop stops that filter alone", "A filter's Stop as built"), 2026-12-03 (a parked view's Stop is a shown view's). And 2026-11-30 (one queue, admission) for what surrounds it. The new design implements these; where they leave a cell empty, the owner decides before it's built.

## What this session would build

Not a spec. One way to do it, to be checked against the code first.

- **One pure type for a view's rows, the same for a shown view and a parked one,** in a module of its own with no GPUI, no engine, and no `wasm` gate. Its state: the filters and sort the rows on screen have; those asked; the build out, if any (an index, a copy of rows, a copy of every row; waiting, running, stopping); and the steps waiting, each with how it came to wait, kept for as long as the step can still be counted (not dropped with a build).
- **Events in, effects out.** Events: a step asked (filters changed, sort changed, neither); `undo` or a way back; a build landed, failed, or was refused; Stop of the build; Stop of one filter; the view parked, shown, closed; a file replaced. Effects, returned as data: start a build, cancel one, drop a table, settle / stop / fail / rebase a log entry, add a step, set the controller, say a notice. The workbench only carries effects out, so its `wasm`-only code stops deciding anything.
- **Every build has an id the machine gives it, and every event about a build names it.** Today a late answer is recognized by value: `filtered` takes a result if the filters it was built for equal the build's out (`filtering.filters == filters`), so an index stopped and asked again for the same filters (the `undo` cases above ask one twice) can't be told from its replacement. The queue's `TaskId` isn't enough as it stands: rows waiting for their sort's copy are a `Filtering` with no task (`Filtering::copying`). The rule, and an invariant below: an event naming a build that isn't the one out changes no state, and its only effect is dropping what that build made.
- **Every event is defined in every state.** The table has no cell that can't happen, only cells whose answer is "nothing": a late answer and a press on a stale control both arrive in states that didn't ask for them. It is also what lets a failing sequence be shortened by deleting events (below).
- **Where one fact has two homes, the research says which is the source.** The machine as sketched tells the controller its filters and sort and tells the log each entry's reply, so three places hold what must agree, and the second invariant only checks that they do. For each field the research says whether it can be read from the machine instead of stored beside it. Likely derivable: an entry's "Counting…" (`log::Reply::Counting`, stored on the entry today) is "the machine holds this step waiting", which would make the first invariant true by construction. Not derivable: a reply that is history (a count, "Stopped…", "Not counted…"), which stays the log's; and the controller's view state, which is the app's serializable center and stays. `FrameView` and `EntryView` don't change either way.
- **Whether "parked" is state or just where effects are held** is the first design question: most parked faults were effects applied at the wrong time (at show, or never), so a view that queues the effects that need its table, and applies them on show, may be all "parked" needs to mean. The lean, the research's to confirm or overturn: held effects. It is what `Parked::finished` already is for one case (an index built while parked, given to its table on show), and it makes the park-and-show invariant true nearly by construction. What could overturn it: a parked view's Stop must act at once (2026-12-03: it is a shown view's), and a parked view's table is still there to be asked, so not every effect can wait.
- **A model test, native, over random event sequences,** thousands a second, against invariants the reviews kept rediscovering:
  - no entry says "Counting" unless a build holds it;
  - the log's current entry's filters and sort are the controller's, and are what the rows show or what the build out will give;
  - a Stop never puts rows on screen that the view hasn't had or doesn't still ask: after it the rows are what they were, with one exception that is decided (`docs/DECISIONS.md`, "Scope", 2026-12-02, "A filter's Stop as built"; the third case above). Where what's still asked is no filter over rows that keep one, every row comes back, at once where the view has no sort and through the sort's copy of them where it has one (a build, which can be refused: the fourth case). The table says, cell by cell, which of the two a Stop does; the test reads it from there and allows nothing else;
  - a step that landed is never said stopped or failed;
  - any sequence with park and show inserted anywhere ends in the same state as without them, where "ends" is after a last show and a drain (below): a view left parked holds what it will apply on show, by design, and differs until then;
  - no build is ended twice (landed, failed, refused, or canceled) at any point, and after a drain every build started has ended once, its table dropped unless a view holds it. A drain is the generator's last step in every sequence: every view shown in turn and every build out landed or failed until none is, so the invariants that speak of an end have one;
  - an event naming a build that isn't the one out changes no state;
  - every index has one owner, a view's rows or that view's build, and every sort's copy at least one holder (views sorted alike read one copy, which the engine keeps while any does); a close, a rebuild, a failure, or a file replaced gives up exactly what its view held, and a table goes with its last holder: the test's fake engine keeps the set of tables made and not dropped, over several views, and after every event that set is the set the views' machines name. (A set of names, not bytes: sizes are `crate/src/holds.rs`' readings of DuckDB and admission is `peak.rs`', neither the machine's. The browser's I3 and I8 stay the check of the real tables.)
  - the filters and sort the machine has as asked are the controller's, after every event;
  - `undo` pressed again and again, with no other event of the visitor's between, asks an entry earlier in the log each time, whatever is refused on the way, so it ends at the view's first entry and never adds a second step saying the same going back was refused (a Stop between is another event: `undo` from a Stop's step asks the stopped entry again, as decided);
- **A failure comes back as the shortest sequence that still fails,** printed as a named test to paste beside the cases above ("hide, filter, undo, Stop", not a seed to replay). The requirement is decided; the tool is the research's: `proptest` is in `Cargo.lock` already (GPUI's test support brings it) and would be a dev-dependency, never in the wasm; `proptest-state-machine` would be a new crate; and deleting events one at a time while the invariant still fails is a few dozen lines over a machine that is pure and defined in every state.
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
- This session read the filter side closely and the sort side (`stop_sort`, `sort_cleared`, `landing`, `Rows`' ask) much less. Start the research there: the sort's ask lives partly in the table's delegate, which may decide how much one type can own. The table of transitions isn't complete until every function above, the sort's as much as the filter's, is placed in it: which event it becomes, which cells it decides today. The thirteen cases are nearly all on a filter's path (a sort enters three as what the rows wait for) because that is where the reviews read; the sort side's own cells are unread, not known sound.

## How to know it worked

- The model test, with each case above as a named sequence.
- `just tycho interplay --no-skip` (every scenario) and seeds 1 to 10: they pass on the build this replaces, and their steps are the reproductions above. `perf/CLAUDE.md` describes each.
- A browser run's events, replayable natively (proposed; decided in the part that swaps the machine in, since it needs the machine behind the workbench): under `?bench`, the workbench keeps the events it gave each view's machine, and a failing `interplay` run prints them as a native test. What it buys: a seed that fails after four minutes becomes a case that runs in a millisecond, and the orders a real browser produces are checked to be ones the generator can make. What it doesn't: a replay tests the machine against itself, so the browser runs stay the only check of DuckDB and of timing, and none is retired by it. It is a new probe (`perf/CLAUDE.md`, "The probes") and bytes in the wasm, which the part says.
- `just tycho filter`, `group`, and `views` in three browsers; `sorts`, `sorts --shared`, `builds`, `memory` in Chromium.
- `just tycho check`: the wasm's size against the last close (the new module should cost little; say what it does).
- Every function listed under "Where to read" either only carries out effects or is gone, and the research's table says which, function by function, before code: that list is checked off at the close.
- Every cell of the table the owner decided has its bullet in `docs/DECISIONS.md`, "Scope" ("A going back refused" first, with its words), so the answers have a home once this file is deleted.

## Constraints

- It lives in Tycho's crate: there's no second consumer (root `CLAUDE.md`, "Tiers").
- The pattern for native tests exists: `Rows` over a fake runner (`crate/src/table.rs`' tests), `Views<P>` over any payload.
- **The contract has one home, where the next session will meet it.** The machine's rules (events in, effects out; the workbench decides nothing; the invariants; a new kind of build, refusal, or view is a row and a column of the table first) go in `crate/CLAUDE.md`, which loads with any file of the crate, or in the module's own `CLAUDE.md` if it becomes a folder. Not a `.claude/rules/` file: those are for a concern that spans folders (root `CLAUDE.md`, "Where the detail is"), and this one lives in one crate. So that the roadmap's next items extend it and don't patch around it, "When DuckDB runs out" and "Pivot" each gain a line in `PLAN.md` saying their refusals, recovery, and kind of view enter through the machine's table.
- One milestone, planned in parts (the `milestone` skill), research and the transition table first, reviewed by the owner before code. A part per side (filters, then sorts, then parked) may be right; the swap behind the workbench is its own part, gated by the browser checks.

## The cleanup that goes with it

The owner's ask (2026-12-03): once this succeeds, the back-and-forth about these faults is cleaned out of the codebase. Where it is:

- `docs/DECISIONS.md`, "Scope", 2026-12-02 and 2026-12-03: three long bullets that narrate fixes and their reviews. The rule is that a replaced decision is marked *Superseded*, never deleted (root `CLAUDE.md`, "Docs: one home per fact"): the new milestone writes one bullet for the model, which restates what a Stop does for a visitor (still the decision in force), and marks these *Superseded* with a pointer to it. The owner's ruling, 2026-12-03: superseded bullets then move whole to an archive file, a one-line pointer left in their place, so a grep of the decisions finds what's in force. That move changes "never deleted" for every app, so it is a root decision and the work of a docs session of its own right after this milestone closes (Tycho's `CLAUDE.md` files split and condensed, current decisions cut to the ruling, a word cap for each `CLAUDE.md` in `just <app> lint`), not of this milestone, which marks and points only.
- `crate/CLAUDE.md`, "The command bar and the log", "Views", and "Tasks": clauses added fault by fault (`uncounted`, `count_every_row`, `waited_for`, `asked_back_alone`, the parked Stop). Rewritten from the new module, current state only.
- `perf/CLAUDE.md`: `interplay.ts`' entry and `filter.ts`' grew a sentence per fault. Condensed to what each scenario covers; the scripts' headers keep the detail.
- `perf/interplay.ts`, `perf/duckdb-side.ts`, `perf/filter.ts`: comments that retell a fault's history ("seed 4", "it was read as…"). Kept where they say why a wait or a guard exists; cut where they narrate.
- `crate/src/workbench.rs`: the comments on the functions above, which argue with earlier fixes. Most go with the code they describe.
- `docs/milestones.md` and `docs/LESSONS.md` are history and are never edited (root `CLAUDE.md`); their entries for "Builds under every interplay" are long. If the owner wants them shortened, that is a ruling against that rule, asked for explicitly, not done in passing.
- This file: deleted.
