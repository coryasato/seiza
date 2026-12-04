# Tycho: a view's rows, as a table of transitions

**Decided 2026-12-03; the type is built (`apps/tycho/crate/src/rows.rs`), not yet behind the workbench.** The owner read it and chose every cell under "Decisions for the owner" as recommended (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-03). The research part of "The rows' state machine" (`apps/tycho/PLAN.md`), written from a read of the code after [`tycho-rows-state-machine.md`](tycho-rows-state-machine.md), the guidance it starts from. When the milestone closes, what holds of this moves to `apps/tycho/crate/CLAUDE.md` and the module's own comments, and this file goes with the guidance.

Paths are relative to `apps/tycho/crate/src/` unless they start elsewhere. "Today" is the code at `e91ed37`.

## What the read found

**The guidance's account holds.** Its three causes are in the code as it says: the state is in `Workbench::rows_applied`, `filtering`, `uncounted`, the controller, the log's current entry and replies, each waiting entry's tag, `Parked`'s five fields (`rows_applied`, `filtering`, `finished`, `sort_cleared`, `landing`), and three more it didn't name in the table's source (`table::Rows`' `asked`, `asks`, and `landed`). A late answer is matched by its filters' value (`filtered`). A build replaced for other filters loses its entries (`sync_rows`: stored in `uncounted`, discarded by the next build whose filters differ), and `stop_one_filter` rebuilds their tags three ways (`uncounted`, `Log::waited_for`'s walk, the entry's reply).

**The sort side keeps no tags at all.** A filter's waiting steps are a list with how each asked. A sort's are found afresh at each Stop or failure, by walking back from the current entry while each entry has that sort (`Log::sort_ended`). That is the same reconstruction that produced the filter side's faults, and reading it gives the same kind:

| Found by reading, not run | Sequence | Today, as read | Should hold |
|---|---|---|---|
| A sort's Stop over `undo`'s build | `sort a` lands, `sort b` lands, `undo` (a's copy asked again), the sort chip's × | The walk finds `sort a`'s own step, landed long before, and says it "Stopped before it was built"; the current entry falls to the one before it, and the rows lose sort b | The rows keep sort b; one step says the going back stopped; `sort a`'s step is as it was (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-01: "A Stop of a build that `undo` or the way back alone asked…", written of any build) |
| The same, refused | The same, a's copy refused at its admission or failed | `sort a`'s step becomes a "Couldn't sort" refusal, the view thrown back the same way | The sort's half of "A going back refused" (Q1) |
| One refusal, two answers | Rows asked with a sort whose copy is refused | Refused as it's asked (`apply_filtered`, `stop_one_filter`): the steps fail and the rows go back. Refused at its admission or failed in DuckDB (`land_shown`): the rows land without the sort and the steps are counted | One answer (Q3) |
| A parked sort's Stop | Stop of a parked view's sort | Its step is said stopped when the view is shown (`Parked::sort_cleared`); a parked filter's Stop is said at once (2026-12-03) | One rule (Q4) |

The first is the sort side's twin of the guidance's "`undo`'s entry taken as a build's own", and is the guidance's fourteenth case now. None of the browser scenarios stops a sort after an `undo`: `interplay.ts`' `chips` gains that step, run first on the build this replaces, where it should fail as read.

**Not read closely:** `workbench/tasks.rs` beyond `stop_task` and where a turn is refused, `open_view` and `duplicate_view`'s bodies, and the engine's `ViewRows` (its API only, as the table's source calls it). The model below asks nothing new of them, but the part that builds it reads them first.

## The model

One value for each view of rows, shown or parked, with no GPUI and no engine. It holds five facts:

| Fact | What it is | Today |
|---|---|---|
| `shown` | The filters and sort of the rows the view's table draws | `rows_applied`, the table's sort |
| `asked` | The filters and sort the controller holds | the controller; an arrow's sort only in `Rows::asked` |
| `job` | The one build out for these rows, with an id the machine gave it: an index, or a copy (of the rows on screen, or of rows to come) | `Filtering`, `Rows::asked`, the queue's task |
| `in_hand` | An index built for `asked`'s filters whose rows wait for their sort's copy | `Filtering::copying`, `Over::Rows` |
| `pending` | The log entries not answered yet, oldest first, each with the filters and sort after it, what its step changed (filters added, filters removed, the sort), and how it came: **own** (its step changed the rows), **later** (a step taken meanwhile that didn't), **back** (`undo` or the way back made it current, and it wasn't pending), **opened** (it opened its view) | `Filtering::entries`, `uncounted`, the log's walks |

Everything else is read from those:

- **The stage:** *at rest* (no job, `shown` is `asked`), *index* (a filter's index builds), *rows' copy* (the index is in hand, or every row is asked, and their sort's copy builds), *sort's copy* (the filters are the ones on screen and a sort's copy builds).
- **A pending entry's reply:** "Counting the rows…" where its filters are `asked`'s and differ from `shown`'s; "Not counted: a later step changed the filters first." where its filters aren't `asked`'s. Neither is stored: while it is still pending (no land, and no rest, since), a step said not counted counts again the moment its filters are the ones asked, with no slot to keep it in and no walk to find it.
- **What to build,** one rule run after every event (today's `sync_rows`, `apply_filtered`, and `sort_to` together):
  1. `asked` is `shown`: stop any job, give up an index in hand; at rest, and the pending are settled as a land settles them (rule 4's last clause; Q10), so nothing is pending at rest.
  2. The filters differ, some are asked, and no index for them is in hand: the job is their index (any other job is stopped).
  3. The rows are settled (the filters on screen, an index in hand, or every row) and the sort asked needs a copy that isn't built: the job is that copy.
  4. Otherwise **land**: the table takes the rows and the sort in one update, `shown` becomes `asked`, every pending entry whose filters are those is answered with their count and leaves, and every other is answered "Not counted" for good and leaves.

**Parked is not state.** Every transition is the same for a parked view. What differs is what waits for it to be shown: the effects that touch its table or the frame's notice, held in a list and carried out in order, and any build the plan would start (Q5), which the plan starts then. Stops, the log, and the controller are at once. That makes "park and show anywhere changes nothing, once shown and settled" true by construction, and removes `Parked`'s `filtering`, `finished`, `sort_cleared`, and `landing`. One cell changes by it (Q4).

**A sort's copy can be read by several views; an index never is.** The engine keeps each copy alive while any view reads it and finds it for a view sorted the same way (`seiza_duckdb::view::Copies`: held by its readers, not by the pool). So ownership has two kinds. An index has one owner, its view's rows or its view's job. A copy has holders, each a view's rows or a view's job, and goes with the last. A job's id is the machine's name for *its view's wait* for a table, not for the table: two views waiting on one copy have two jobs with two ids, each told "is in" or "failed" on its own, so an answer is never stale for one and live for the other. Which view's row lists the copy's task, and a Stop of that task reaching every reader as its own "Stop of the sort", stay the workbench's (`copy_readers`, `sync_sort_tasks`, `stop_task`). The model test runs several views over one fake pool for this.

**An event for a job that isn't the one out changes nothing,** and its one effect is dropping the table that job made.

## The table

Events down, stages across. "Plan" is the rule above. A cell names the decision it follows, or **Q**n for the owner's.

| Event | At rest | Index builds | Rows' copy builds | Sort's copy builds |
|---|---|---|---|---|
| **A step** (a command, a click, a drag: its entry, the rows after it) | `asked` is its rows. Pending as own if it changed them, else answered at once. Plan | The same; a step that changed nothing is pending as later. Plan (other filters: the index is stopped and theirs asked; entries for the old filters read "Not counted") | The same. Other filters: the index in hand and its copy go. Another sort: the copy is asked again over the same index | The same. The sort on screen asked back: the copy is given up |
| **An arrow's sort** (the table's own) | `asked`'s sort is its sort; no entry until it lands (2026-12-01). Plan | Taken with the rows as they land | The copy asked again with it | Replaces the one asked |
| **`undo`, the way back** (the entry, its rows) | `asked` is its rows. An entry still pending keeps how it came; any other is pending as back, unless its rows are the ones shown. Plan | The same | The same | The same |
| **The job's index is in** | nothing (stale: dropped) | It is in hand. Plan | stale | stale |
| **The job's copy is in** | stale | stale | Land | Land; an arrow's adds its entry |
| **The job failed, or was refused at its admission** (why) | stale | **End** the waiting steps that asked its rows, failed, why (below); a view it opened closes (Q9). Plan | Its sort couldn't be had: Q3 | The step that asked the sort fails, why; those after keep theirs over the sort on screen; back alone: Q1. `asked`'s sort is `shown`'s |
| **Stop of the build** (a filter's task, its chip's ×) | nothing | **End** every waiting step, stopped (Q8), and `asked` is `shown`: nothing is built again. The view closes if one opened it and still counts its first rows (2026-12-01) | The same; the index in hand goes | nothing (a sort's Stop is the next row) |
| **Stop of the sort** (its task, its chip's ×) | nothing | Can't be sent: no copy is asked until the index is in, so no sort's task is listed and the sort's chip isn't waiting (`table::sort_waits`); its × is the chip's own command, `clear sort`, a step (the first row). Ignored if it arrives | `asked`'s sort is `shown`'s, or none if they're the same; pending entries follow. Plan (2026-12-01) | The step that asked the sort is said stopped, those after keep theirs over the sort on screen; an action that did more goes back whole; an arrow's says nothing; back alone, a step says the going back stopped (2026-12-01; today's fault above). `asked`'s sort is `shown`'s |
| **Stop of one filter** (its row's ×; it is asked and not shown) | nothing | Its step, the pending entry that added it, is said stopped; the entries after it lose what it added; `asked` loses it. Plan: the rest's index, or every row at once (2026-12-02). The whole build stops instead, as the row above, where no pending step added it (it came back with `undo`), its step opened the view, its step did more than add, or the rest are the rows on screen | The same | nothing |
| **The view closes** | Its tables go | The job is stopped; pending entries still counting read "Not counted: its view closed first." | The same; the index in hand goes | Its wait is given up; the copy itself is stopped only if no other view reads it (the engine's) |
| **The file is replaced or closed** | Everything goes, the log with it | The same | The same | The same |
| **Parked, shown** | Held effects are carried out on show; nothing else | The same | The same | The same |
| **Its rows are in** (a view whose rows a task makes: a grouping's, `duplicates`', "Show all rows"') | Until then it starts no build, as a parked view starts none; the plan runs now | The same | The same | The same |

**Ending the pending** (a filter's build stopped or failed), by how each came, as decided 2026-12-01 to 2026-12-03. **Which entries:** the waiting steps, those back from the current entry through the entries each was taken from, while each is pending (an entry left behind by `undo`, said not counted, isn't among them and keeps its way back). A Stop ends them all (Q8); a failure ends those whose filters are the ones that failed, and the others wait on (a filter that fails leaves an earlier one's step to count once its own index is asked again).

- **Own:** said stopped, or failed with the reason; no way back; the current entry goes back past it.
- **Later:** keeps its step over the rows on screen, answered with their count.
- **Back:** left as it was. If one is among them and none is own, nothing went forward: a step is added, "Stopped going back: the rows stayed as they were". For a failure or a refusal: Q1.
- **Opened:** as the table says (a Stop closes its view; a sort's Stop never ends it).
- Then `asked` is the current entry's rows, and the plan runs: a failed step that leaves an earlier one current asks that one's rows again, its entries counting again.

**What never reaches the machine:** anything refused before a build is asked (filters that don't compile, a column that can't be sorted, a file still loading, a pin that can't be drawn, a state the controller won't restore) is checked first, as a command's plan is checked, and the action refused whole, as today. A way back the controller refuses during a Stop is that check failing: the whole build stops and the refusal is always said, from the event, never by reading whether a notice is up.

## Decisions for the owner

| | The cell | Today | Recommended |
|---|---|---|---|
| **Q1** | **A going back refused:** `undo` or the way back whose index or copy is refused at its admission or fails | The current entry stays on the state asked while the rows stay (filter); the landed step becomes a refusal (sort) | A step, as a Stop's, naming the entry it couldn't reach by that entry's words, as `undo`'s answer in the bar names it ("Back to: …"): "Couldn't go back to *filter class = MBA*: *why*. The rows stayed as they were", its state the rows on screen. The words are the owner's. The log then says what is shown. *Why* is the refusal's words, which name the way out already (`peak::refusal`: "it needs about 2,040 MiB of DuckDB's memory while it builds, and 310 MiB is free", then `peak::FREE_SOME`, and the notice's "What it holds"). The same going back refused again while that step is current rewrites it and adds none. Where `undo` goes from it: Q7. The other way, the current entry moved back to where it was, leaves nothing in the log |
| **Q2** | **A way back to a step said not counted** (its build replaced, then left without landing), then its build stopped | The step is said stopped, as its own (through `uncounted`) | As today: it is pending still, so it keeps how it came. Listed because the rule "still pending keeps how it came; anything else is back" is what settles the guidance's open case too |
| **Q3** | **Rows asked with a sort whose copy can't be had** | Two answers by timing (above). The first is decided for a filter's Stop (2026-12-02, "A filter's Stop as built": the steps kept fail), so choosing the other supersedes that clause. Where the rows do land unsorted today, the table's cleared sort is logged as the visitor's own "Clear the sort" | One, whenever the refusal comes: the rows land without the sort and their steps are counted. Losing a sort an earlier step had set is a step of its own, in the refusal's words as they're written today (`refusal_words`, `peak::refusal`): "Couldn't keep the sort by launch_date: *why*. The rows are unsorted", its state the filters with no sort, so the chip goes and the view state, a link, and `undo` never carry a sort the rows don't have. The filter's step keeps the state it asked, so the way back to it asks the sort again (`undo` from the new step: Q7). A pending step that itself set the sort fails with the reason; an action that set it with other changes fails whole, the view back to the entry before it |
| **Q4** | **A parked sort's Stop or failure in the log** | Said when the view is shown | Said at once, as a parked filter's Stop is (2026-12-03); the notice waits for the view to be shown |
| **Q5** | **An index that lands while its view is parked, under a sort** | Held; its copy is asked when the view is shown, which then waits for it | As today, by one rule and no exception: **a parked view starts no build; what the plan would start, it starts when the view is shown.** Builds out when it was parked run on, as today. Asking the copy at once was the first recommendation; it waits on the queue: builds run in the order asked, with no place for the shown view's (`task.rs`, `Tasks::start_next`), so a parked view's copy would run ahead of whatever the visitor asks next, and a copy for a view never shown again would be held for nothing. Every build is admitted at its turn whoever asked it, and a parked view's refusal is said on show, so nothing else stands in the way. Revisited if the queue ever puts the shown view first (`apps/tycho/PLAN.md`, "Open questions") |
| **Q7** | **`undo` from a step that says something couldn't be had** (Q1's, and Q3's "Couldn't keep the sort") | No such step. A Stop's "Stopped going back" is taken from the entry gone back to, so `undo` from it asks that entry's rows again | Such a step is taken from the entry *before* the one that couldn't be had, so `undo` from it asks something else each time and always moves back: taken from the refused entry, as a Stop's is, `undo` would ask the same rows, be refused the same way, and never pass it. Trying again stays one press away, the way back on that entry in the log. The skip is said where it happens: the step names the entry it couldn't reach, and the bar answers the next `undo` with where it went ("Back to: …", as today). A sentence in the entry about what `undo` will do ("Undo goes to the step before it") is true only while that entry is current and then stays in the log, so it's left out; if it's wanted, its place is the notice, which goes. It needs one small addition to the log (a step taken from a named entry). A Stop's step stays as decided: a Stop is the visitor's own, and its build, left alone, lands. The other choice, `undo` tries again, keeps the log's rule whole and traps `undo` behind an entry that doesn't fit |
| **Q8** | **A Stop of the whole build while an earlier step waits for other filters:** `filter A`, `filter B` while A's index builds (A's step reads "Not counted"), then the task's Stop. Found by the read before the type was built; decided 2026-12-03 | B's step is said stopped, the log's current entry falls to A's while the controller takes the rows on screen: the log and the rows part | **Every waiting step stops:** A's and B's are both said stopped, the rows stay, nothing is built again. One filter taken out stays its own row's Stop. Where the entry left current isn't the rows on screen (one `undo` went back to), the "Stopped going back" step is added. A sort's Stop is the same: every waiting step that set a sort is said stopped |
| **Q9** | **A view's first rows can't be had:** a view opened with rows of its own (a group's "Show rows", a duplicate of a filtered view, `duplicates`' count once its groups are in) whose first index is refused at its admission or fails. Found by the same read; decided 2026-12-03 | Its opening step reads "Counting the rows…" for good, and the view shows every row under its name | **The view closes, as its Stop closes it:** its opening step a refusal with the reason, the view it came from shown, the notice saying why there. Its sort's copy refused is Q3's: the rows come without it |
| **Q10** | **A step left behind when the view comes to rest without a land:** `filter A`, cleared (or undone) before it lands, then `filter A` typed again. Found by the code review of the type; decided 2026-12-03 | The machine as first built kept the old step pending, so its line went back to "Counting…" and took the new step's count; had anything landed between, it was "Not counted" for good. Two answers by timing | **Rest settles the pending as a land does:** every entry whose filters are the ones shown is answered with their count (a sort's step among them), every other is "Not counted" for good, and all leave. An entry counts again only if `undo` or the way back makes it current, and then it came back. This narrows Q2: a step said not counted is still its own only where no rest came between (its build replaced, then gone back to while the other builds) |
| **Q6** | **`?sort_rows=reset`,** the sort that resets the rows, kept for one by-hand comparison (`perf/sort-rows.ts`) | A second path through `Rows::sort`, `stop_sort`, and `order_done` | Retired with its script's `reset` mode, so a sort has one path. Searched: nothing else sets it (no recipe, no other check; `perf/sort-rows.ts` is run by hand, and `perf/CLAUDE.md` has its line) |

## What the build's read added

The part that built the type read first what the research hadn't (`workbench/tasks.rs`, `open_view`, `duplicate_view`, the table's source over the engine's `ViewRows`). Two cells were the owner's (Q8, Q9, above). The rest is today's behavior, placed in the model:

- **A view whose rows a task still makes starts no build** (`Workbench::shown_building`: `sync_rows` returns at once): the same hold as a parked view's, lifted by "its rows are in" (the table's last row). `duplicates`' count's filter is asked from the view's opening and built then. Its opening entry waits as **opened**, so a Stop or a failure of that index closes the view, but its reply is its task's ("Finding duplicates…", then how many repeat): the machine writes none for it.
- **Every group's rows keep a condition, filters or none** (`Of::AllRows`): for such a view "every row" is an index too, and a duplicate of one starts with no rows chosen (`sync_rows`' `unbuilt`), so its first plan builds that index whatever `asked` says.
- **A view opens as an event of its own** (its entry, its rows): `asked` is its rows, and its entry waits as opened unless they are the rows its table starts with.
- **An entry that came back keeps its reply while it waits** ("A's step keeps its count", cases 10 and 11): "Counting…" and "Not counted" are written for own, later, and opened entries only; one that came back is answered with its rows' count if they land, and left as it was if they don't.
- **An entry a Stop or a failure leaves current, that wasn't waiting and whose rows aren't on screen, came back:** it is pending as back from then, as one `undo` goes to is, so what it asks is a going back's to stop or to be refused (Q1), and an index is never out with no step waiting for it.
- **Job ids come from one counter the workbench keeps,** across views and files, passed with each event beside the log's next id: an answer brought to the wrong machine is stale there and only drops what it made.
- **A step taken after an arrow's press carries the arrow's sort** (the controller has it from the press), so the arrow adds no entry of its own once a step has: its sort lands, stops, or fails with that step's.
- **A sort's Stop over rows to come, where `undo` alone asked them,** is the Stop of the build: the going back stops whole, as the same Stop over the rows on screen and as its failure (Q1) already do. Over the rows on screen, a going back under a sort the visitor typed after it stops with that sort's step too (Q8's rule: nothing is built again where one was just stopped).
- **Each step the machine adds has the id the log gives next:** the workbench passes it with the event, so the machine names its own steps and the effects stay one-way.

## The cases, traced

Each of the guidance's cases, by the table, and one this read added. `#`n are entries; `[A]` is the filters.

1. **A Stop of one filter of a shared build.** `filter A`: #1 own, index [A]. `filter B`: #2 own, index [A, B]; #1 reads "Not counted". Stop A: #1 added it, only added, the rest [B] aren't on screen: #1 stopped, #2 now [B], index [B], #2 counting, then counted.
2. **A parked view's rows' copy stopped.** Sorted; `filter A`: index in hand, rows' copy builds. Parked. Stop of the sort in "rows' copy": the sorts are the same, so none is asked; the plan lands [A] with no sort, held. Shown: the filter, no sort, nothing built.
3. **A Stop leaving no filter.** [A] shown. `filter B`: #2. `clear filter A`: #3, index [B]; #2 "Not counted". Stop B: #2 stopped, #3 now no filter, `asked` none: every row lands at once, #3 counted with every row. Sorted: the copy of every row is the job, #3 counting until it lands.
4. **A refused sort read as an answer.** The same, sorted, that copy refused: Q3. #3 itself asked no sort, so by the recommendation every row comes unsorted, #3 counted with them, and a step says the sort couldn't be kept; the same whether the refusal comes as the copy is asked or at its admission. (Today's fix fails #3: the 2026-12-02 clause, superseded in part.)
5. **A going back refused, unsaid.** The check before the event; the refusal is an effect of its own.
6. **A clear's step while its copy waits.** Sorted, [A] shown. `clear filter A`: #2, rows' copy of every row. `filter B`: #3, index [B]; #2 "Not counted". Stop B: #3 stopped and was current, #2 current, `asked` none, the copy asked again, #2 counting until it lands.
7. **A parked view's Stop of `undo`'s build.** [A, B] shown. `undo`: #1 back, index [A]. `hide x`: #3 later. Parked. Stop: back and none own, so the step "Stopped going back"; #3 keeps its step over [A, B] with their count; `asked` is `shown`. Shown: nothing built.
8. **A step between two filters.** `filter A` #1, `hide x` #2 later, `filter B` #3; #1 and #2 "Not counted". Stop B: #3 stopped, #2 current, index [A], #1 and #2 counting, then counted.
9. **A build with only later steps.** The same, then Stop of the build: #1 is own, so it is stopped and #2 keeps its step; none came back, so no "Stopped going back".
10. **`undo`'s entry taken as a build's own.** [A, B] shown. `undo`: #1 back. `filter C`: #3 own. Stop C: #3 added it: stopped; `asked` [A], #1 still pending as back. Stop of the build: back alone: the step, rows [A, B], #1 as it was.
11. **The same, A never counted.** #1 was answered "Not counted" for good when B landed, and left. `undo` finds it not pending: back. The rest as 10. How it came is a fact kept, not read from its reply.
12. **A stale notice hides a refused way back.** No transition reads the notice; each refusal is its own effect.
13. **A going back refused.** Q1.
14. **A sort's Stop over `undo`'s build** (new, from this read). `sort a` lands (#1), `sort b` lands (#2), `undo`: #1 isn't pending, so it comes as back, and a's copy is the job. The sort chip's ×: back alone, so the copy is stopped, a step says "Stopped going back: the rows stayed as they were", `asked`'s sort is b again, and #1 is as it was.

## The design questions

- **"Parked":** held effects, as above.
- **How much of a sort's ask the type owns:** all of the deciding. `table::Rows` keeps the mechanism (preparing a copy, holding it and an index in hand until the table reads them, telling when one is built, by the job's id) and loses its decisions: the latest ask replacing the one before, the same ask twice, giving up when the order on screen is asked back, rows waiting taking a new sort (`Rows::ask`, `sort`, `sort_to`, `land`, the `landed` flag). An arrow's press, which the table sends to its delegate, becomes an event from `Rows::sort`. Its native tests move to the model's.
- **One home for each fact:**
  - *Counting and "Not counted"* are read from `pending`, and written to the log by the machine as effects whenever what it reads changes, so `log.rs`' stored reply and `EntryView` stay as they are and nothing else writes them.
  - *A count, "Stopped…", a refusal* are history: the log's, written once.
  - *The filters and sort asked* stay the controller's too: it is the serializable view state and a command's plan writes it. The machine is told them with each step and is the only other writer (an effect, after a Stop or a failure). Two homes, checked equal after every event; one home would mean rebuilding the controller, which this isn't.
- **The log's helpers that go:** `filter_step`, `stop_filter_step`, `waited_for`, `changes_filters`, `opening`, and `sort_ended`'s walk (`sort_stopped` and `sort_failed` become an entry ended by its id and the rest rebased by theirs). `step`, `note`, `settle`, `rebase`, `failed`, `stopped`, `go`, `undo`, and `back_target` stay.
- **Shortening a failing sequence:** by hand. The events are plain data and every one is defined in every state, so deleting one event at a time while the invariant still fails is some forty lines with a seeded generator, and adds no crate. `proptest` alone doesn't shrink a sequence of dependent steps well; `proptest-state-machine` would be a new dependency for what the model's shape gives free.

## Where each function goes

| Today | Becomes |
|---|---|
| `sync_rows`, `apply_filtered`, `rows_in`, `count_every_row`, `sort_refused`, `count_current` | The plan and "land"; gone. Carrying out "start this index", "start this copy", "the table takes these rows" stays in the workbench |
| `filtered`, `sort_built`, `order_done` | The events "is in" and "failed", by the job's id; gone |
| `land_shown`, `table::land`, `table::sort_to` | "Land", carried out by one function over the table; `sort_to` gone |
| `stop_filter` (both branches), `stop_filter_task`, `stop_sort`, `sort_given_back`, `sort_ended`, `stop_one_filter` | The three Stop events; gone |
| `end_entries`, `fail_entries`, `asked_back_alone`, `Filtering`, `Waiting`, `Asked`, `uncounted` | "Ending the pending"; gone |
| `stop_chip`, `undo`, `back_to`, `restore`, `give_back`, `run_steps`, `table_changed` | Stay, deciding nothing about rows: each checks what can be refused first, then sends its event and carries out the effects |
| `switch_view`, `close_view`, `Parked` | Send parked, shown, closed; `Parked` keeps the table, the controller, the widths, and the view's machine |
| `rows_condition`, `sort_asked`, `queue_sort`, `copy_readers`, `sync_sort_tasks`, `queue_turn` | Unchanged: the SQL and the queue's side (which view lists a shared copy's task) aren't a view's rows |
