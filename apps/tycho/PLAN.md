# PLAN.md — Tycho

What's next for Tycho: milestone status, the next milestone's "done when" checks, the roadmap after it in order, and open questions. Only what's still open lives here. Context and rules are in `CLAUDE.md` here and at the repo root.

**Goal:** a data workbench for files too big for a spreadsheet, running entirely in the browser: open a file, understand it, check what you need, and export the part you want. The data never leaves the visitor's machine. Tycho is a utility app (root `CLAUDE.md`, "Tiers"): a public tool, built around a *controller* that sits between DuckDB-Wasm and the tall table, holds one *view state*, and can be driven by a person or by an outside LLM. Tycho hosts no model and takes no API key.

**The test for every feature:** does it help someone with a large file and a question? The first release is built for the quick checker, and takes the ML engineer's JSONL with it ([`docs/personas.md`](docs/personas.md); `docs/DECISIONS.md`, "Scope", 2026-11-25). Large files are what Tycho is built for and handles smoothly; it is used on small ones too, where the reason is a link with nothing installed and nothing uploaded, and a feature for a small file names its person in `docs/personas.md` (the spreadsheet professional: `docs/DECISIONS.md`, "Scope", 2026-12-19).

**The first release is live** at https://tycho.seiza.io since 2026-12-26. What comes next is the roadmap.

**Where everything else lives:**
- [`../../docs/research/tycho-workbench.md`](../../docs/research/tycho-workbench.md): the research behind this plan: the security model, each piece, what was tested. Every roadmap item links to its section and never restates it.
- [`../../docs/research/tycho-sample.md`](../../docs/research/tycho-sample.md): the sample: why GCAT, its columns, and the spec its build starts from.
- [`../../docs/research/tycho-kept-views.md`](../../docs/research/tycho-kept-views.md): a view written down, kept, and linked, tried: the bench behind kept views and the link.
- [`../../docs/research/tycho-jsonl.md`](../../docs/research/tycho-jsonl.md): JSON Lines read, and a nested value's text, tried: the bench behind JSONL.
- [`../../docs/research/tycho-nested.md`](../../docs/research/tycho-nested.md): a nested value read whole for the Row tab's tree, and a nested column's own answer in each feature, tried and priced: what "Nested values" is decided from.
- [`../../docs/research/tycho-jsonl-export.md`](../../docs/research/tycho-jsonl-export.md): a view written as JSON Lines, tried: the writer, each value's spelling, and the size's estimate.
- [`../../docs/research/tycho-gzip.md`](../../docs/research/tycho-gzip.md): a compressed file read in chunks, tried: who decompresses it, what each way costs, and what a damaged file answers.
- [The design canvas](https://claude.ai/artifact/CR8skvUDrUsVxE4zXJtRmK): the boards, the spec for the whole app; each page's note says what's built of it.
- [`docs/personas.md`](docs/personas.md): who Tycho is for and what each person needs.
- [`docs/milestones.md`](docs/milestones.md): the specs, checks, and evidence of finished milestones (history; not edited).
- [`docs/DECISIONS.md`](docs/DECISIONS.md): every decision, by area. Repo-wide ones: the root [`docs/DECISIONS.md`](../../docs/DECISIONS.md).
- [`docs/LESSONS.md`](docs/LESSONS.md): what each milestone taught us.

---

## Status

From M10 on, each milestone's spec, checks, and evidence is in [`docs/milestones.md`](docs/milestones.md), with the docs trim's and the hardening sessions'; what the planning and design sessions settled is in `docs/DECISIONS.md` by date ("Scope"; the sample's, "Sample data"). The rows below name the main pieces, not every milestone.

| Milestones | What they built | Status |
|---|---|---|
| M0–M10 | The old Tycho, a table scrolling tens of millions of rows; retired by M11, its last build tagged `tycho-v1` | Done 2026-09-23 to 2026-11-01 |
| M11–M16 | The rebuild's ground: the lockdown, the page's frame, the controller, the command bar, the menus, sort, filter, find, and the profile | Done 2026-11-23 to 2026-11-27 |
| M17–M27 | Views, grouping, the pivot, the rows' state machine, recovery, totals, the selection's summary, how a CSV is read, and export | Done 2026-12-01 to 2026-12-10 |
| M28–M36 | Open from a URL, the ledger, the hardening, the instructions, trust, and the engine split into a core and plugins | Done 2026-12-12 to 2026-12-18 |
| M37–M41 | Kept views and links, JSONL, nested values, and compressed files | Done 2026-12-20 to 2026-12-23 |
| M42–M44 | The sweep by hand, mutation testing, and the release | Done 2026-12-25 to 2026-12-26 |
| M45 | DuckDB's memory: the budget, the spill, and "Show all rows" | Open since 2026-12-28, decided 2026-12-29 ("Active milestone") |
| Next | Excel files, read and exported | After M45 ("The order") |

**Closing a milestone:** every "done when" check passes; every part that changed the crate's Rust has its diff's mutants counted under it, none left alive unanswered (`perf/CLAUDE.md`, "Mutation testing, by hand"); new decisions are in `docs/DECISIONS.md`; a `docs/LESSONS.md` entry is written; and the milestone's spec and evidence move from here to the end of `docs/milestones.md`, its row above folded into its range. Tycho records no measurements (root `docs/DECISIONS.md`, "Measurement protocol", 2026-11-17); what it still checks is in M11.

**Waiting on** (features of a component or engine Tycho needs; only that crate's `PLAN.md` builds them, the session that closes one flips its row to *Ready*, and a row leaves when the milestone that adopts it closes):

| Needs | For | Status |
|---|---|---|
| The tall table's sort by several columns | The sort's editor as a list; after the first release | *Not ready* |
| The tall table's reading of the shown columns only ([its PLAN](../../components/tall-table/PLAN.md), "Reading the shown columns only") | A remote file's pages read fewer bytes: about 3× fewer on a sparse filter's page (`docs/DECISIONS.md`, "Scope", 2026-12-11); after M28, not waited on | *Not ready* |
| The tall table's sorted arrow showing its wait ([its PLAN](../../components/tall-table/PLAN.md), "The sorted arrow's wait") | The header saying what the sort's chip says while its order is built; after the first release, not waited on | *Not ready* |
| The tall table's scroll to a column as a call ([its PLAN](../../components/tall-table/PLAN.md), "A column brought into view, as a call") | A jump to a column, in "Finding a column, and picking a date" (asked 2026-12-26) | *Not ready* |
| The tall table's row marks | The investigator's bookmarks and tags ([`docs/personas.md`](docs/personas.md)); no roadmap item holds them yet | *Not ready* |
| The tall table's loaded pages given up while it isn't shown, as a call of its own ([its PLAN](../../components/tall-table/PLAN.md), "Pages given up while a table isn't shown") | A parked view's pages are dropped through `live`'s `invalidate_rows` (`docs/DECISIONS.md`, "Scope", 2026-11-29), which works, so nothing waits on this and the table may never build it. If it's built: a small milestone of its own swaps it in for `invalidate_rows` (`Workbench::unload_parked`), turns `live` off unless something else needs it by then, reads the wasm's size, and runs `just tycho parked` again | *Not ready*, not required (asked 2026-11-29) |

---

## Active milestone

### M45: DuckDB's memory

Opened 2026-12-28, right after the DuckDB upgrade and ahead of Excel files (the owner's order: `docs/DECISIONS.md`, "Scope", 2026-12-27). In four parts, seven sessions: measured (two), decided, the limits built (three), and "Show all rows" with the close. Decided 2026-12-29; Part C is under way, its first session (C1 to C4) built the same day, C5 next.

**What it is:** how much DuckDB may hold and take, settled once on DuckDB 2.0.1: what Tycho lets a file and its views keep, what a build is admitted to, whether what doesn't fit is refused or spilled into the tab's memory, and what "Show all rows" costs. Measured first, then decided together, since each figure rests on the others.

**Not in it:**
- **A phone's budget:** none has been tried, so it stays with "Tycho on a real phone" ("The first screen, drawn again"). A7 only reads what a page can know of its device.
- **A spill to disk:** untried, and stays so (`docs/research/duckdb-upgrade.md`, "A spill to disk").
- **A 64-bit memory:** the 2.0 builds ship none; both bundles' heaps stop at 4 GiB.
- **A memory warning before a grouping:** decided against, 2026-12-04 ("Scope"), and not reopened by itself.
- **A sort built another way:** A6 times it; building it would be a milestone of its own.

**What stood until C1 to C4 were built** (2026-12-29):

| | Its value | What it does | Where |
|---|---|---|---|
| The budget | 1,536 MiB | Stops a CSV's or a JSONL file's load, its rows kept, and any filter's index or sort's copy; a grouping never meets it | `chunked::MEMORY_BUDGET` |
| The peak's line | 2,918 MiB: DuckDB's limit less 256 | What is held and a build's estimated peak must fit under it, or the build is refused at its turn | `peak::PEAK_LINE` |
| DuckDB's own limit | 3,174 MiB, its default | Past it a query fails, "Out of Memory Error" | `peak::DUCKDB_LIMIT`, a copy of the figure: nothing sets it |
| The spill | Off | On, what doesn't fit DuckDB's limit goes to buffers in the tab's memory, outside the wasm heap | the engine's `NOTHING_KEPT` (`engines/duckdb/web/src/engine.ts`) |
| A sort of a Parquet file | Up to 256 MiB of file | A sort copies its rows | `table::SORT_LIMIT` |

**What is known already,** so it isn't measured again:
- **The budget's reason is gone.** It was set under a cliff, about 2.1 GiB of tables, past which 1.32.0 read a file as empty and stored nothing, unsaid. On 2.0.1 files opened past 2 GiB of heap were whole (`just tycho heap`). No load or build had been taken past 2 GiB of tables since; A2 took both.
- **The peaks on 2.0.1** of every kind of build, on ×3, ×27, and the 1 GB CSV (the upgrade's D1): each under its estimate, a median's raised. **Not the largest groupings:** past 5 M groups a grouping's reserve (256 MiB for two columns) is under what it takes, by up to twelve times (2026-12-04, on 1.32.0), so it is admitted and then fails in DuckDB's words.
- **The spill under a 128 MB limit** (`docs/research/duckdb-upgrade.md`, "The spill, and the lockdown"): right answers under the lock in three browsers, up to 1.3 GiB of buffers, given back as each query ends, and capped by `max_temp_directory_size`. At DuckDB's own limit, with the heap already near 3 GiB, nothing was known before A4.
- **"Show all rows"** keeps its rows by the grouping aggregated again in an `EXISTS` (`Grouping::all_rows_sql`), and every build over them pays for it: on ×27 its index took 1,685 MiB over 1.57 M groups and 665 over 13 (1.32.0). For the totals row, the same rows by a semi join to the grouping's stored table took 45 MiB and 5.9 to 9.5 s over half of those 1.57 M groups, where the `EXISTS` took 820 to 1,812 MiB and 12.6 to 16.7 s (2026-12-07, "Scope"). It can't simply be swapped in: the filter's index takes a condition, not a join, and as a condition it is an `IN`, which drops a NULL key's rows, or an `EXISTS` over the stored table, which saved time and no memory; and the stored table goes when the grouped view is closed.

#### Part A: measured (two sessions: A1 to A4, then A5 to A8)

No app code changes. What a case needs changed (the budget lifted, the spill on) is a scratch build in the session's own folder, or goes through `?bench`'s bridge. Reference machine and Chromium unless a check says otherwise, on the release build. The scripts are reviewed before the long runs.

- [x] **A1. What each answer is judged by, fixed with the owner before a number is read,** in the note A8 keeps. *2026-12-28, the owner:* no row lost and no answer wrong in any browser; DuckDB answers after a refusal, and the tab lives; the tab takes at most 6 GiB, heap and buffers together; and times are recorded, with no slowdown ruling an answer out beforehand ([the note](../../docs/research/tycho-memory.md)).
- [x] **A2. Whether rows are still lost past 2 GiB,** in three browsers: a CSV and a JSONL load taken past 2 GiB of tables with the budget lifted, and a `CREATE TABLE … AS` in `tycho_view` with as much held, each counted and summed against the file. Then on, until DuckDB refuses: at what figure, in which words, whether the last checkpoint ends the database, and whether the rows before it are whole. It settles the budget's ceiling, and whether `EMPTY_CHUNK_SUSPECT`, `check_chunk`'s "stored no rows", and `view_rows.rs`' `short` guard against anything. *2026-12-28:* none lost in three browsers, about 2 GB a load over 2.2 GiB held and 4 GB with nothing held, each chunk's rows and every value held to native DuckDB's. Refused at 3,235 to 3,262 MiB counted ("could not allocate block"), every row before it whole and the load's last checkpoint fine; no chunk was ever stored empty. **A build's checkpoint that runs out ends its database, every table in it gone,** in all three, at 2,561 MiB counted after the last copy that held; `view_rows.rs`' `checkpoint` drops that error ([the note](../../docs/research/tycho-memory.md)).
- [x] **A3. Where a grouping runs out on 2.0.1, the spill off:** `just tycho groupings` at the levels beside each boundary of 2026-12-04, with 0, 768, and 1,400 MiB held; outcomes and peaks beside 1.32.0's. With it, what a reserve could be written from where the groups are known (a profile's exact count, a pivot's row keys), and how many of today's passing cases that reserve would refuse. *2026-12-28:* 47 cases, 32 stored. Three that 1.32.0 stored run out now, each with a median. A reserve of so much a group refuses all 15 that run out and 12 of the 32 that pass; an exact one, 6 ([the note](../../docs/research/tycho-memory.md)).
- [x] **A4. The spill at a real limit:** A3's failures, a sort's copy, and a median over ×27, with it on, at DuckDB's own limit and at two lower ones (`memory_limit` set before the lock). Each: finished or not, its answer checked, its seconds, the heap, the buffers, and the tab's whole memory as the system counts it; a page read beside it; and all of it again under a cap, for its words and the engine after. Also:
  - whether `SET GLOBAL temp_directory` as a step before the lock turns the spill on by itself, the core left as it is, or `db.open` has to;
  - whether a kept table is spilled too, so that what is kept can pass the limit, and what `sql::MEMORY_SQL` counts of what was (`duckdb_memory()` has a column for it);
  - whether the lock still reads back, and the origin's storage stays empty.

  *2026-12-28:* at DuckDB's own limit under a 2 GiB cap, 8 of A3's 9 failures stored, every answer native DuckDB's, at most 5,824 MiB of heap and buffers (A7 found a case at 6,357, and a cap of 1,792); at the two lower limits, 4 and 3. Five medians over ×27, which finish without the spill, are refused with it; admission refuses them today. The step before the lock turns it on by itself, the core as it is; a kept table is spilled too, and `MEMORY_SQL` counts none of what was; the lock reads back, and DuckDB leaves nothing in the origin's storage. A full cap refuses a build and leaves the engine answering, but ends the database at a checkpoint ([the note](../../docs/research/tycho-memory.md)).
- [x] **A5. "Show all rows", three ways,** over 13 groups and 1.57 M, on ×3 and ×27, each as its index, as a sort's copy over it, and as a query beside a build (a profile's exact stage, find's count): the `EXISTS` of today, a semi join to the grouping's stored table, and one to a small table of the kept keys that the view owns. Seconds and peak, the kept rows the same in all three, a NULL key's among them. Beside the figures, what each way needs of the engine's filter job, and what happens as the grouped view is closed, filtered again, or rebuilt after DuckDB stops. *2026-12-28:* every answer right in all three, a NULL key's rows among them. The `EXISTS` costs time on 2.0.1, no memory to speak of: ×27's index over 1.57 M groups 16.5 s and 653 MiB (1,685 on 1.32.0), 8.6 to 8.8 s by either join; a sum over 1,000 rows 7.2 s against 0.2; over 13 groups, all alike. Beside a build (×3 and ×27, 13 groups and 1.57 M), at most 1,670 MiB counted, and a join about halves a profile's reads or better. The grouping's table goes as its view closes and after a stop; a table of the keys is the view's own. Either join needs the filter job, and all that shares its condition, to take a relation. Not run: a copy on ×27, which `SORT_LIMIT` refuses; the NULL key's case on ×27 past its index; an export ([the note](../../docs/research/tycho-memory.md)).
- [x] **A6. A sort as row numbers in its order, not a copy:** its pages timed on ×3 and ×27, since a page is about six times faster on 2.0 (1.32.0: about 2 s a page on ×3, 25 to 33 s on ×27; "A view's rows", 2026-11-26). One session's side question: it only says whether `SORT_LIMIT` is worth a milestone. *2026-12-28:* worth one for files past `SORT_LIMIT` alone: ×27's row numbers stored in 4 to 18 s (1.6 GiB counted, 93 to 174 MiB kept), its pages 0.2 to 0.7 s by two columns (the first 5.3 and 1.4 s) and 7 s by one that follows nothing in the file; on ×3 the copy's pages are 4 to 21 ms, these 0.05 to 1.2 s ([the note](../../docs/research/tycho-memory.md)).
- [x] **A7. By browser and by device:** the most a heap reaches in Firefox and WebKit before a query is refused or the tab ends, A2's and A4's deciding cases among them, and once by hand in Safari itself (the owner); and what a page can know of its device's memory in each (`navigator.deviceMemory` is Chromium's alone), so a figure by device is chosen on something real or dropped. *2026-12-28:* Firefox and WebKit as Chromium, outcome for outcome, within 70 MiB: a heap of 3,304 MiB with the spill off (tables kept to a refusal), 4,085 under a 2,048 MiB cap, where heap and buffers passed 6 GiB (6,357; 6,037 at 1,792, which still stores 8 of A3's 9 failures). Under 1,792 the three are alike again, at most 6,069. Safari 26.6.2, by the owner, the same outcomes in its seven cases, no tab ended, at most 6,516 MiB for the whole tab (B1's seventh form). `deviceMemory` is Chromium's alone and the other two say nothing, so a figure by device is dropped ([the note](../../docs/research/tycho-memory.md)).
- [x] **A8. The note,** `docs/research/tycho-memory.md` at the repo root: A1's lines, every table, and what each answer comes to under them. `docs/LESSONS.md`'s entry, and `perf/CLAUDE.md` for a script that is new or changed. *2026-12-28:* written, with what each answer comes to; `docs/LESSONS.md`'s entry; `perf/CLAUDE.md` has `row-ways` and `groupings`' `--browser`. The part's Rust is one ignored test, so it has no mutants.

#### Part B: decided (one session, the owner beside: B1 to B3)

- [x] **B1. The owner's forms,** one at a time, each with A's figures and a recommendation. *2026-12-29,* each as recommended:
  1. **The budget:** a file's rows up to 2,048 MiB; what views build capped by the peak's line alone.
  2. **The spill:** on, for Tycho alone, at DuckDB's own limit, capped at 1,792 MiB.
  3. **Admission:** the same line; a build that spills says so as it runs; what's spilled counts as held.
  4. **A grouping's reserve:** as it is, its groups known or not.
  5. **"Show all rows":** its condition stays; a selection's sum reads the view's own index, up to about 4 million rows; the reserve for the condition goes.
  6. **By browser or device:** nothing differs.
  7. **What line 3 counts:** DuckDB's heap and the buffers.
  8. **A checkpoint with no room left:** the views' database is put back in place, saying why, and the file stays open; no more room set aside. Asked twice: the first form's facts were wrong for a file that stopped partway.
  9. **A sort as row numbers:** in the roadmap, item 9.

  And the words, as drafted, with the memory meter's ("1,204 of 2,918 MiB"). What A had left open was run first ([the note](../../docs/research/tycho-memory.md), "Read for the decisions"): builds at the line with the spill on, groupings beside 2 GiB, the index's way for a sum, and what an ended database takes.
- [x] **B2. Each is a decision** in `docs/DECISIONS.md` ("Scope", 2026-12-29), with what was dropped and why. None is the engine's: its core doesn't change.
- [x] **B3. Parts C and D specced here,** the words a visitor reads in them the owner's.

#### Part C: the limits, built (three sessions: C1 to C4, C5, then C6 and C7)

- [x] **C1. The spill on:** `SET GLOBAL temp_directory = 'js_buffer://tmp'` and `SET GLOBAL max_temp_directory_size = '1792MiB'` among `engine::lockdown`'s steps before the lock; `db.open`'s `spill` stays off in the core. The lock reads back; `just tycho lockdown` holds what a locked query may now write (`js_buffer://tmp`, and nothing else new) and that the origin's storage stays empty. The engine's `README.md`, "Limits", says a host may turn the spill on so; Tycho's own is D5's. *2026-12-29:* `lockdown` passes in three browsers: a `COPY` and an `ATTACH` taken under `js_buffer://tmp` and refused beside it, `SET` and `RESET` of either setting refused, some 310 of 512 MiB spilled under a limit lowered to 256 and every row read back, and no file more in the origin's storage.
- [x] **C2. The figures:** a load stops at 2,048 MiB (`chunked::MEMORY_BUDGET`, named for the load alone; `perf/jsonl-limits.ts` reads it by name). A view's build meets the peak's line and no budget: `ViewSettings::memory_budget`, `full`, `FULL_MEMORY`, and `refusal_words` go, and a CSV's own check in `table::refuse_sort`, its sort refused at its turn as any build is. DuckDB's limit, the line, and the cap stand in one place, the limit read back from DuckDB rather than copied, or a check that holds the copy to it.
  - **Admission stands alone:** a build whose reading of DuckDB's memory fails isn't let through, as it is today ("the engine's own budget check still stands", `Workbench::admit`).
  - **What is held counts what is spilled** (`duckdb_memory()`'s `temporary_storage_bytes`), in admission, a load, and a table's size alike, natively tested, by a query of Tycho's own: the engine's `MEMORY_SQL` is as it was. The test for reads still under way (counted less the tables) leaves out the tables' own spill. The scripts that judge Tycho's lines read the same query (`peaks`, `sizes`, `memory`, `sorts`). *Read first:* whether a block is ever counted in both columns, and whether a canceled build gives its buffers back.

  *2026-12-29:* a block is never in both columns, and a canceled build gives its buffers back, in three browsers ([the note](../../docs/research/tycho-memory.md), "Read before the limits were built"). `chunked::LOAD_LIMIT`, `peak::DUCKDB_LIMIT`, `PEAK_LINE`, and `SPILL_CAP`, and `holds::HELD_SQL`, which the scripts read; `lockdown` holds the limit's copy to DuckDB's "3.1 GiB", all it says. An admission that can't read what is free refuses, saying so. `read`, `jsonl`, and `group` pass in three browsers; `memory`, `sizes`, and one case each of `peaks`, `limits`, and `jsonl-limits` ran on the new count, the rest being C6's.
- [x] **C3. No message or guard for a fault that's gone:** "past ~2 GiB, DuckDB-Wasm drops rows without an error" goes from `check_chunk` and `short`, and with it `EMPTY_CHUNK_SUSPECT`, `rows_dropped`, and the second count of an index with no rows (`memory_past_half`, and the remote figure that counts it). The checks of a stored table's count that cost no query stay, not blaming memory. **DuckDB 2.0.1's words are known:** `ended_by` and `out_of_memory` take "IO Error: Checkpoint failed for database … has been invalidated" and the cap's "failed to offload data block", and each later statement's "Database … has been invalidated because checkpointing failed", with tests in DuckDB-Wasm's own words. That last is how a database ended in the middle of a load is heard, whose checkpoint's error is dropped there (`make_chunk`, `csv.rs`, `jsonl.rs`): its rows are never said to be kept. *Today a load whose last checkpoint ends its database is taken for whole.* The comment that the lock refuses `ATTACH` (`chunked::ATTACH_SQL`) says what was read. *2026-12-29:* natively tested in DuckDB-Wasm's words, read in Chromium: a database ended at a compaction, in the middle of a load, and at its last checkpoint. Such a load says "Stopped reading after row N: DuckDB ran out of memory storing the rows, and none of them are kept."; its first chunk's keeps DuckDB's words. `recovery` passes in three browsers.
- [x] **C4. What the page says:** the meter against the peak's line with its new note, in the list's foot and the Engine tab, counting what admission counts (a remote file's read-ahead too), its bar full past the line; a task that spills says "using 1.2 GiB more of the tab's memory" on its line and in the haze, from the reading its poll makes, which a totals read and an export then need too; the load's stop, without the old reason; and "Close a view" only where a view holds something. A read that isn't a task (find, a profile, a sum) shows in the meter alone, and at the cap fails in DuckDB's words as it does today. Each word is natively tested, `perf/views.ts` holds the meter's, and one check makes a grouping spill through the page and reads its line. *2026-12-29:* `views` and `group` pass in three browsers, and so does the new `just tycho spill` (DuckDB's limit lowered to 128 MiB): the haze and the task's line both say it, near DuckDB's own figure. The Engine tab has a row for a remote file's read-ahead, so its rows add up to the meter.
- [ ] **C5. A build's checkpoint that ends `tycho_view` has it put back:** `view_rows::checkpoint` answers what happened, and every build and an admission's own checkpoint passes it on. Tycho then detaches the database and attaches an empty one (`table::VIEW_ATTACH_SQL`), nothing building meanwhile. DuckDB stays up and the file is neither read again nor closed. It's an event of the recovery's machine, no stop: its rule in `recovery.rs`' header, defined in every state, and its case in `rows/tests/recovering.rs` first, then the model test.
  - **Whose table ran out:** its rows rest, with the words and "Try again", never built again unasked, so nothing loops. A filter's index and a sort's copy are given to their view before their checkpoint, so there the step had landed: its rows rest all the same, and a shared copy's every reader with them.
  - **An admission's checkpoint, or a dropped table's,** has no build to name: the notice says the views are built again as they're opened, and the build waiting goes on.
  - **A rebuild's** (a recovery under way, or this one's own) rests that view alone; a second in a row closes nothing.
  - **Where the detach or the attach is refused,** the notice offers "Restart DuckDB".
  - Nothing of the ended database is named after. `just tycho recovery` lands it in three browsers (Firefox takes the two statements for the first time) on a Parquet file, a CSV read whole, and one stopped at its limit, whose rows are all there after.
- [ ] **C6. It holds:** `just tycho check`; `lockdown`, `read`, `jsonl`, `group`, `views`, `recovery`, and `engine` in three browsers; `memory`, `sorts`, `builds`, `interplay`, `sizes`, and `heap` by hand; `just tycho peaks --estimate`. **A file stopped at 2,048 MiB** takes a filter, which is refused there today, and a grouping, and pages beside them (the 4 GB JSON Lines file, and a CSV read past the old budget). At the figures as built, `just tycho limits` (kept tables, the sort, the medians, some with tables held) and `just tycho groupings` (A3's failures, 30 M groups with all four summaries, and some beside 2 GiB held) again, in three browsers, held to A1's lines. One run at a time: two would share the machine's memory.
- [ ] **C7. After the code review, the diff's mutants** counted (`peak.rs`, `chunked.rs`, `holds.rs`, `recovery.rs`), and the decisions tagged "Superseded in part 2026-12-29" for this part archived as they were (2026-11-30, 2026-11-26, 2026-12-12, 2026-12-28). The files that state the old budget, the spill as off, or the old guards say what's built: `crate/CLAUDE.md`, `perf/CLAUDE.md`, and in `.claude/rules/tycho/`, `recovery.md`, `frame.md`, `build-checks.md`, `holds.md`, and `tasks.md`; and the comments in `limits.rs`, `peak.rs`, and `perf/sorts.ts`.

#### Part D: "Show all rows", and the close (one session)

- [ ] **D1. A selection's sum over "Show all rows" reads the view's own index:** the source's rows between the slice's bounds whose numbers are in the slice, up to a number of rows whose hash stays under about 150 MiB (some 4 million; set from a run), and the condition past it. Any other filter's `CASE` isn't changed, nor any read of a remote file, its figure with it. A filter typed in the view is in the same index, and a sorted view reads its copy, as now. On ×27, 1,000 rows and a million against today's 7.6 and 8.5 s, every answer native DuckDB's (`just tycho row-ways --jobs range --ways exists,slice --range n`); and on the 1 GB CSV, not timed yet, where the bound may be another.
- [ ] **D2. The profile's exact stage and find's count by the same way, timed first** (`row-ways`, a view of a million rows and one of all): taken where the view is under D1's bound and it is clearly faster, else left, and the decision says which.
- [ ] **D3. The condition's reserve goes** from an index and a sort's copy (`peak::Condition`, `peak::Through`) as `peaks`' `rows-all` cases agree on 2.0.1, and from an export if its own do. `group-check`, `summary-check`, and `export-check` pass, a NULL key's rows among them, and so do `group`, `views`, `selection`, `export`, `kept`, and `recovery` in three browsers.
- [ ] **D4. The diff's mutants** counted after the code review, `group.rs`' and `peak.rs`' among them; the decisions of 2026-12-02 on the condition and 2026-12-08 on the summary's read archived as they were.
- [ ] **D5. `README.md` true:** "File size limits" (what a CSV and a JSONL file reach at 2,048 MiB, "Past 2 GiB…", the spill and what it takes of the tab) and every other figure of memory measured on 1.32.0 and not since, each read again or saying its version; `read.md`, `jsonl.md`, and `selection.md` with it.
- [ ] **D6. The close,** by "Closing a milestone". Whether it is deployed by itself or with Excel files is asked then. The engine's `PLAN.md` ("What happens next") loses its first row.

---

## Roadmap

Each links to its section of [the research](../../docs/research/tycho-workbench.md), which holds the reasoning and what's marked decided, proposed, or open; a proposed part is checked and reviewed when its item is opened, before it's built.

### The order

Set with the owner, 2026-12-26, the memory session placed 2026-12-27 (`docs/DECISIONS.md`, "Scope"), and theirs to change. Each numbered heading is a milestone, or a few where it says so; its items keep the names other files know them by.

| | Milestone | Why it's there |
|---|---|---|
| — | DuckDB's memory: the budget, the spill, and "Show all rows" (M45, "Active milestone") | Measured on the new version while its peaks are fresh, and ahead of the observatory's re-measure, since it may change the engine's core |
| 1 | Excel files, read and exported | The spreadsheet professional can't arrive without it |
| — | The observatory's and Kirkwood's catch-up | Theirs (each `PLAN.md`, "Catching up"); they waited while Tycho was rebuilt |
| 2 | The first screen, drawn again | It then names every kind of file, Excel's among them |
| 3 | Finding a column, and picking a date | Everyday slowness the sweep by hand found |
| 4 | Recipes | The spreadsheet professional's monthly job |
| 5 | Charts | The quick checker's "a chart of the answer" |
| 6 | A shorter link | After the milestones that add to what a link holds |
| 7 | More than one file | Joins, lookups, and two files compared |
| 8–13 | Files refused today; the rows; the rest of grouping; SQL; offline and trust; assistants | In this order until one is asked for |

### 1. Excel files, read and exported

Called "Messy inputs" until 2026-12-26. In order: the research, then the open's machine, then the reading, then the export.

- **A spreadsheet's file opened and exported,** for the spreadsheet professional (`docs/personas.md`; `docs/DECISIONS.md`, "Scope", 2026-12-19): an `.xlsx` dropped as any file is, its sheet and its header row chosen, and `.xlsx` as an export's format beside CSV and Parquet, a plain new workbook (values on one sheet, a sheet's 1,048,576 rows at most; a workbook's formatting, formulas, and other sheets not carried at first, and not ruled out later), which the Share menu says. Tycho's plugin of the engine, never its core. If a file needs DuckDB started again, that is designed with "More than one file" in mind, so a restart under another open file isn't found after it. Research first:
  - **DuckDB's Excel extension:** published as wasm for the pinned DuckDB (1.4.3) and for 2.0.1; 601 KB, 141 KiB as brotli, against JSON's 123. **It loads before the lock, reads, and writes, on both, in three browsers** (tried 2026-12-27; `docs/research/duckdb-upgrade.md`, "Extensions, and Excel"): text, numbers, and dates with their types, and a sheet by its name. **A workbook it writes to DuckDB's own file system has a stray first byte,** on both: write it through a file handle with `USE_TMP_FILE false` (clean in Chromium and Firefox; Safari not tried), or cut the byte off, and open the result in Excel itself. To find: how a workbook's sheets are listed; what its reader does with a column of mixed types, merged cells, and a formula's kept value; its file served by Tycho, since the connection policy allows no other host.
  - **How an extension only some files need loads when the lockdown refuses `LOAD` after the lock.** Candidates: DuckDB started again with it loaded before the lock when a spreadsheet is dropped (the restart needs the network, so offline it fails as "Restart DuckDB" does, and once "More than one file" is built it happens under another open file); a setting of the visitor's that loads it at every start, in the settings panel below. **What JSON Lines found** (2026-12-20; the notes, `docs/research/tycho-jsonl.md`, "The reader"): an extension loaded before the lock for every visitor costs its fetch after first paint and 40 to 50 ms of the start (JSON's, 123 KiB brotli), and one that fails to load fails the lock, so every visitor's start depends on it (JSON took that, with Retry); a second `LOAD` on the same worker after one that failed succeeds, so Retry needs no new worker; DuckDB started again for a file took 0.6 to 1.4 s and lost the open one. Excel's is about JSON's size, so its bytes weigh little against it; what does is that fewer visitors need it, and that every visitor's start would depend on it.
  - **Against it, a reader and a writer in Rust** (`calamine`, `rust_xlsxwriter`) as a module of its own, loaded when a spreadsheet is dropped or exported: no extension and no lock to load before, its bytes and what it keeps of types and dates priced beside the extension's.
  If the extension is served, `worker/test/index.test.ts`, which uses its path as one no asset matches, takes another. *([The research](../../docs/research/tycho-workbench.md), "Opening a file", "A CSV read wrongly".)*
- **The open as one machine** (the owner, 2026-12-12: after the first release; placed here 2026-12-26, since a sheet and a header row chosen are one more branch of it). `Load::Opening`, `held`, `remote`, `sniffing`, `opens`, `origin`, and the recovery's kept file are one flow in seven fields (`remote` set with a device's file open is kept wrong only by a take and a put back around `replace_current`). Proposed: `Idle`, `Sniffing`, `Held`, `Registering`, `Reading`, then `Open`, `Refused`, or `Failed`, the CSV's branch with it, over the recovering model's fake engine and a fake host (answers, refuses, never answers, answers then stalls); its invariants are a number given once, one deadline, and every registered name dropped or owned, which the hardening's fixes to the open hold by hand until then.

### 2. The first screen, drawn again

One design session for the first screen, the settings panel, and the file handle's decision, since they share the screen, and it leaves room for a second sample's row ("More samples") and for a list of recipes. **A phone is tried first** ("Tycho on a real phone"), since the phone's layout is part of why it's drawn again.

- **Tycho on a real phone,** moved here by the owner from "Ship the rebuild", 2026-12-26. Every check at a phone's width so far is a desktop browser's narrow window; no phone has been tried, which `README.md` says from the release on. Against the deployed build, in iOS Safari and Android Chrome: an export saved (it was M27's F2 before); the sample sorted, grouped, and pivoted; and a larger CSV opened, to see whether the phone ends the tab under DuckDB's memory budget. What it finds of the budget goes to "Open questions", "DuckDB's memory budget".
- **The first screen drawn again,** the owner's, 2026-12-19: the files with kept views in a section of the right panel, opened as a drawer from the first screen, since a list under the box suits a phone poorly; with it, whatever arrives after the first paint keeps moving nothing (`docs/DECISIONS.md`, "Scope", 2026-12-23, "The first screen's heading never moves"). Start 5's list is built as one piece so it can move. A design session first. **From the sweep by hand, 2026-12-24** ("An address pasted on the first screen…"; the owner's, for the redesign): what a pasted address offers beside the URL row's press (built 2026-12-25), what the sample's and the file's rows do beside a typed address, and keys that read as keys.
- **A setting of the device's over each file's permissions, and a settings panel.** Asked by the owner at kept views' decisions (`docs/DECISIONS.md`, "Scope", 2026-12-19, "The switch is one file's…"): a master switch that turns every granular permission on (the first, "Keep on this device" for every file), for a visitor who chooses to loosen them, in a settings panel not designed yet. Kept views are built for it: whether a file is kept is asked in one function, and the page's settings have one entry in storage. Open: which permissions it covers (a remote file's reads never, by the ledger's rule that no allowance is kept), where the panel lives, and what the first screen says while it is on. A design session first.
- **A remembered file handle,** placed here by the owner, 2026-12-19, to be decided again: in Chromium a kept file could open on one press. Its price, read at kept views (`docs/DECISIONS.md`, "Scope", 2026-12-19, "Not built…"): IndexedDB as a second store, the dialog and the drop changed to hand out a handle, a pointer to the visitor's disk kept on the device, and a permission asked on return; nothing in Firefox or Safari.

### 3. Finding a column, and picking a date

The filter's, the sort's, and the group editor's lists are one component (`Choice`, `web/src/frame/toolbar.tsx`), so typing in a column's list is built once, as a setting of that component: it also draws the short lists (an operator, a direction, a period), which don't need it. The jump waits on a small milestone of the tall table's, whose own `column_into_view` is private ("Waiting on"). One design session covers the date picker and the "From" field.

- **A column found by typing in the editors' lists,** asked by the owner in the sweep by hand, 2026-12-24: the filter editor's "Keep rows where" and the sort editor's "Sort by" list every column and can only be scrolled, slow on a file with many. The list narrows as a name is typed, as the column list's search does. The group editor's lists (a key, a value, the pivot's column) take the same one (the owner, 2026-12-26: every list of columns).
- **A jump to a column,** asked by the owner in the sweep by hand, 2026-12-24: finding a column in a wide file takes most of the time. The column list's search finds its name, and the table must then be scrolled sideways by eye. Proposed: in the column list and in the toolbar's Columns panel, whose search is nearer to hand, a press that brings the column into view in the table (none on a hidden one). Open: a row's own press or a button on it, and whether `jump` takes a column's name. The tall table brings a column into view only as find lands on a match, so a call for it is asked of the table first ("Waiting on").
- **A date picker in the filter editor,** asked by the owner in the sweep by hand, 2026-12-24: typing `2025-03-01` in "is between", dashes and all, is slow. A picker offered beside the typed field, never in its place, and the dashes not needed when typing. A design session first, over how other apps do it; it covers a time beside the date, years far from today, and a phone.
- **The group editor's first field names the view it reads, and can change it,** asked by the owner in the sweep by hand, 2026-12-24. "New view", then "Group or pivot…", reads the view in front, and a visitor can expect it to read the whole file. Over a grouped view (`duplicates` too) the Group button is then disabled, which looks like a fault. The view read is named today only in small text: the menu's head ("From duplicates of name · 1,311 groups") and the editor's last line, with the refusal's reason above it (`docs/DECISIONS.md`, "Scope", 2026-11-29, "The view a new one reads is named where it's asked"). Proposed: a "From" field at the top, the view in front chosen, All rows and every other view of the file's rows in its list. Open: what it starts on over a grouped view, which can't be grouped (All rows, or the view the grouping came from), and how the command's line names another view, which the grammar can't do today.
- **"Expand all" on a nested value,** asked by the owner beside "Collapse all", 2026-12-25: every level of a field's tree opened by one press. A level's lines are asked for as its twist opens, one call a level, so a value of thousands of levels would be thousands of calls and lines in the panel. It needs one call that walks a value breadth first up to a bound of lines, says where it stopped, and leaves what is past it closed; the bound is measured on the messy file's and the embeddings' values. Estimated at one session, the walk and its words in `nested/tree.rs`.

### 4. Recipes

- **Recipes:** a view's steps saved under a name and applied to another file: this month's file dropped, the recipe picked, the view built, the export pressed. Kept on the device, renamed and removed there, and saved to a file or brought in from one, so a team runs the same steps. For the spreadsheet professional's monthly job, and useful on any file; it reopens 2026-11-27's "Repeating a file's steps on a new file is the view link's job…" (`docs/DECISIONS.md`, "Scope", 2026-12-19). It needs only kept views and the link, and works on a CSV as on a spreadsheet's file. A recipe grows with what follows (a lookup from "More than one file", a computed value from "Checked SQL expressions"), so its form carries a version, as the written view's does, and a recipe of several files waits for that item. Research first, then a design session:
  - **What a recipe is beside a kept view and a link,** so one job has one way: a kept view comes back for a file of its own name; a link carries one view to any file with its columns, and is kept nowhere in Tycho; a recipe has a name, a list, and no file's name.
  - **Its form:** the view's written form, which a link carries and the column check reads, kept under a name; or the grammar's JSON, which the instructions teach and an agent can write from the column names alone; or one read into the other. And whether a recipe is one view or several.
  - **The export:** remembered as a format and offered, never run, since an export runs on a line of its own at the visitor's press and a link never saves a file.
  - **A file the recipe doesn't fit:** each step listed before it runs, a missing or renamed column named, and whether it can be matched to one the file has.
  - **Where it is kept and what it may hold:** a recipe holds column names and filter values, the file's text, so its save is a press and it is listed under the Connections section's "Kept on this device" with a way to remove it; one brought in from a file is input from outside, read as a link is.
  - **Two decisions read again** (2026-12-19): "A kept file is matched by its name…", which rejected trying every dropped file against every entry, and "Not built: a kept file's views saved to a file or brought in from one…".

### 5. Charts

The three pieces of grouping are here since a chart needs them: without them a bar chart has too many bars, a histogram has no ranges, and a chart over time hides its gaps. The planning session confirms it.

- **Charts,** after a planning session of their own. *("Charts".)*
- **From "More of grouping":** a number key in ranges, the first N groups and "Other", and empty periods filled. *("Grouping and the pivot", its last paragraph.)*
- **How long a text column's values are,** in its profile: the ML engineer's "text length spread" (`docs/personas.md`), which the sweep by hand found without an answer. A list's profile already says its lengths (`crate/src/profile/nested.rs`), and is how this one could be drawn. What is open: characters or tokens, and its cost on a remote file, whose text it would read whole.
- **Outliers:** a number column's values far from the rest, named in its profile with a way to their rows (`docs/personas.md`; the research's catalog, the Numbers row). What counts as one is decided first. Until then a column's extremes are found by a sort each way.

### 6. A shorter link

After Excel files, recipes, and charts, since each may add to a view's written form: a dictionary both ends hold is written once the form has settled, because every one sent must be read for good.

- **A shorter link to a view,** asked by the owner, 2026-12-26, after the links sent by hand. It opens with research into the options, then the owner's choice. A link today is the view's JSON, deflated, as base64url (`crate/src/written/address.rs`). A first try, on four made-up views of 210 to 433 characters, in Node:
  - **A dictionary both ends hold** (the text every link repeats, such as `"filters":[{"column":`): 18 to 52% shorter, a little flattered, since it was written beside those views. `miniz_oxide` has no call for one, so how the crate would do it is to be found.
  - **Brotli in deflate's place:** 4 to 17% shorter, with a check of its own to add and an encoder's bytes in the wasm, not measured.
  - **Characters denser than base64url:** about 5% more, in punctuation that can end a link early in a mail or a chat.
  - **Not tried:** a form shorter than JSON (short keys, or binary), and a column named by its number, which a file with other columns would read wrongly.
  - **What any of them keeps:** the view stays after the `#`, never in a `?` (`README.md`, "Kept views and links: limits"; `docs/DECISIONS.md`, "Scope", 2026-12-19), so a short address that looks the view up on a server is out; the checksum, so a link cut short is never read as another view; the cap on what a link inflates to; and every link already sent still opens: a new form takes the next letter after `view=`, which an older build reads as a newer Tycho's.

### 7. More than one file

- **More than one file,** and joins; and with them, **comparing two files** by a key: the rows only in one, the rows only in the other, and the rows whose values differ. A join that adds a column from another file is called a lookup in the menus and the help. *("Opening a file".)*

### 8. Files refused today

- **A CSV in another encoding** than UTF-8, refused until then in words that say what to do (`docs/DECISIONS.md`, "Scope", 2026-11-27, "A file Tycho can't read says what to do"). *("A CSV read wrongly".)*
- **A file compressed with `zstd`** (`.jsonl.zst`), refused until then in its own words (`docs/DECISIONS.md`, "Scope", 2026-12-22). No browser tried decompresses it, so it takes a decoder in Tycho's wasm: which one, its bytes, and its speed are its research. Its reading is a compressed file's, with another inflater under it.
- **A JSONL file whose keys differ only by case, opened.** Asked by the owner at the export's decision, 2026-12-25 (`docs/DECISIONS.md`, "Scope", 2026-12-25, "A JSONL export keeps names that differ only by case…"). Tycho writes such a file and then refuses it.
  - **The example.** A file of sales has the city typed two ways:

    | rep | city | amount |
    |---|---|---|
    | a | NY | 1 |
    | a | ny | 2 |
    | b | NY | 3 |

    `group rep across city sum(amount)` gives a column for each spelling, `NY` and `ny`. "Export as JSONL" writes one line a row, with a key for each column:

    ```
    {"rep":"a","NY":1,"ny":2}
    {"rep":"b","NY":3,"ny":null}
    ```

    Drop that file on Tycho and it is refused: it "has keys that differ only by their case: "NY", "ny". Tycho can't show both." The same view's CSV and Parquet files open, their columns shown as `NY` and `ny_1`. Any JSONL file with such keys is refused, not only Tycho's own.
  - **Why.** To JSON, `NY` and `ny` are two names; to DuckDB, one. Left to choose the names itself, DuckDB's reader renames the second `ny_1` and reads both right. Tycho doesn't leave it to choose: it reads a file in chunks, and names the columns to each chunk so every chunk has the same ones. DuckDB then looks in the line for a key called `ny_1`, finds none, and the column is empty in every row, with no error (native DuckDB 1.4.5, tried 2026-12-20 and 2026-12-25). Refusing the file was the safe answer (`docs/DECISIONS.md`, "Scope", 2026-12-20, "Three cases the decisions above left open…"), which this item would reverse in part.
  - **Wanted:** the file opens with the columns `NY` and `ny_1`, each with its own values, as the CSV does, and the file's facts say which key `ny_1` is.
  - **To settle when it opens:** how a chunk reads the second key's values (one way, set aside in 2026-12-20: from the line's own JSON by the key's exact spelling, a second way to read a column, whose cost on a large file isn't measured); what the second column is called where the file has a key `ny_1` too; a key like this that first appears late in the file, which stops the read there today; and what "Copy as SQL" writes for such a column. An empty key and a key DuckDB can't name stay refused.
  - **When it's built,** the note goes from Share's JSONL item and the bar's preview (`export::not_reopened`), and the refusal's line from `README.md`.

### 9. The rows: a sample, find that stops, and a sort for large files

- **A random sample of the rows,** a new step and a new kind of view: `docs/personas.md` names it among the reasons to export, and a filter can't make one. Left out of Export (`docs/DECISIONS.md`, "Scope", 2026-12-09); what is open is which rows, and whether they are kept as the view changes.
- **Find as a task that can be stopped.** Find is one foreground query over every column of every row, with no Stop, and `clear all` doesn't cancel it (measured in "Open from a URL": seconds on a dropped file, 17 to 19 minutes and nearly the whole file fetched on a 1 GB remote one). Until this is built, find is refused on a remote file past 32 MB (`docs/DECISIONS.md`, "Scope", 2026-12-10). What it is: find as a task with Stop, over the columns shown, its bytes said first on a remote file; then that refusal leaves. After the release, by the owner's choice (`docs/DECISIONS.md`, "Scope", 2026-12-26).

- **A sort for Parquet files past 256 MiB,** which draw no arrow today: the file's row numbers stored in the column's order, in place of a copy of its rows (`docs/DECISIONS.md`, "Scope", 2026-12-29; measured in [the note](../../docs/research/tycho-memory.md), "A sort as row numbers"). On the 1 GB file it takes 4 to 18 s to build and keeps 93 to 174 MiB. Under 256 MiB the copy stays, its pages far faster. Open: a column whose order follows nothing in the file, 7 s a page; the first page, up to 5 s; and a page read of its own, since a filter's would read nearly the whole file.

### 10. The rest of grouping, and more samples

- **More of grouping:** a pivot of several values with a header row over each, a value as its share of its row or column, a running total and the change from the period before, and text keys; a number column shaded by its values in any view, the pivot's switch on a column; a pivot's shade "by sign", a third setting of its switch offered where a pivot has negative cells, its second hue as decided (`docs/DECISIONS.md`, "Scope", 2026-12-06); a report filter, a candidate: the source's filters edited from a grouped or pivot's view (its "from All rows, 1 filter"), every cell built again, as a spreadsheet's report filter or slicer does, a feature of its own and never a second meaning of `filter`, worth building if pivots are often built again over other filters; and unpivot, a wide table's columns turned into rows, a view of its own as a grouping is. A number key in ranges, the first N groups with "Other", and empty periods filled go with "Charts". *("Grouping and the pivot", its last paragraph.)*
- **More samples,** each with a job the others don't do. GCAT's is "readable, with stories"; the next is "too big for a spreadsheet, and still instant": over a million rows, with text and categories a visitor recognizes. Its data is its own research, and the asteroids aren't a candidate: they left Tycho in the reset. If a sample is one another app builds too, its fetch moves to a folder both read; until then each built file has one owner, the app that reads it (`docs/DECISIONS.md`, "Sample data", 2026-11-23). No sample goes in R2: one Tycho serves stays under the static-asset limit, and a larger one is a Parquet file on someone else's host, read by range through "Open from a URL". A second sample reopens the first screen's one sample row. *([The sample's research](../../docs/research/tycho-sample.md).)*

### 11. SQL

Two milestones, in this order; the typed pieces are the first one's first part.

- **SQL written from typed pieces:** `Ident`, `Literal`, `TypeName`, and `TableName` made only by the engine's helpers (a type's name by a list of the ones allowed), and the builders taking those in place of `&str`. Nothing is unquoted today; what it closes is the few places text is put in bare because only safe values reach them (a CSV's decimal mark, `csv.rs` l.271 and `read.rs` l.370; a type's name in a `CAST`, `group.rs` l.1788 and 1974, `profile.rs` l.274, `read.rs` l.1610), and the four copies of the rule that doubles a quote. Taken when "Checked SQL expressions" opens, as its first part, since it and "A SQL editor" widen what reaches SQL.
- **Checked SQL expressions,** after an ideation session of their own; a computed value before a grouping comes with them. *("Later: checked SQL expressions".)*
- **A SQL editor,** once the lockdown is proven. *("Later: a SQL editor".)*

### 12. Offline and trust

- **The page opened with no network: a service worker.** Today the page needs the network to open (a reload or a visit offline fails at the navigation), and says so in `README.md`; once loaded, a file from the device needs none (decided out of the first release at Trust, `docs/DECISIONS.md`, "Scope", 2026-12-16). Priced at Trust ([the notes](../../docs/research/tycho-trust.md), "Offline", 7): it would hold the 13 files of a load, 9.3 MiB as brotli (DuckDB's wasm 4.9, the app's 3.3) and 49 MiB decoded, the sample another 1.7; every answer it serves must carry the isolation headers and the connection policy, so the policy has a second place to be right; a fix to the policy reaches a returning visitor a visit late unless the update is forced; it registers after the first frame (rule 2), scoped to Tycho's own origin; and it is storage on the device the Connections section must then list, with its way out. A restart of DuckDB with no network (the Parquet extension, `no-cache`) is its question too.
- **The policy tested at DuckDB's start, proposed:** DuckDB's worker tries one connection the policy must refuse as it starts, so the section knows before any refusal is heard whether this browser reports one from the worker (WebKit's line said or not, with the confidence of a test), and a connection *not* refused says the policy isn't holding, an alarm in the section, not a footnote. Suggested at the dependency upgrade's runs (`docs/DECISIONS.md`, "Scope", 2026-12-18), where the line is decided from a refusal heard. Open: an address refused in both states (`http://`, since the remote state allows `https:`; `.invalid`, so no lookup answers); the console error each browser logs for it, which every check fails on today and a visitor opening the tools would read on a page whose point is trust; the section and the live region leaving it out of the counts; and its place in the engine's start, before or after the lockdown (`lockdown.ts` hears what is sent before the lock).

### 13. Assistants

- **The whole context as a file.** The copied context lists 200 columns at most, a cap set by what an assistant's paste box takes (`docs/DECISIONS.md`, "Scope", 2026-12-15), and its confirmation says how many it listed. Asked by the owner at that decision: a way to take every column. Proposed: one thing, a saved file, offered where a file passes the cap ("200 of 1,000 columns. Save the whole context as a file"), since an assistant takes a long text as an attachment (one in the clipboard trial took about 8,000 pasted characters only as one); against a second, uncapped clipboard copy, which is two copies for one job. Open: whether the file also carries the sample rows, and its name.
- **A tool surface in the browser,** when a browser ships one by default and an agent in use calls it (`docs/DECISIONS.md`, "Scope", 2026-12-15; the research, `tycho-instructions.md`, "A tool surface in the browser, and a model on the device: where each stands"). The capability schema is shaped for it: each verb's object is a tool's input schema, and a tool's call goes through `App.command`, the one path.

### Between milestones

Sessions, not milestones, as the docs trim was: one at a time, in no order, taken when there is room for one.

- **The modules no mutation run has covered,** a group a session, whole, by `perf/CLAUDE.md`'s "Mutation testing, by hand": those written since the first list was made (2026-12-14), about 2,400 mutants, 4 to 5 hours of runs. In this order, the readers first, since a fault there shows a wrong value (`docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-26). Counts as of 2026-12-26:
  - the chunked load and its readers: `chunked.rs` (243), `chunked/zipped.rs` (95), `jsonl.rs` (359), and `gzip.rs` (89);
  - nested values: `nested.rs` (28), in `nested/`, `tree.rs` (247), `types.rs` (94), and `whole.rs` (74), and `profile/nested.rs` (58);
  - `view_rows.rs` (409), moved in from the engine;
  - the export's newer files: in `export/`, `jsonl.rs` (82), `texts.rs` (45), and `width.rs` (110);
  - what is kept, and a link: in `written/`, `keep.rs` (187) and `link.rs` (42);
  - the instructions (`instructions.rs`, 44, and `instructions/context.rs`, 115) and `trust.rs` (97).
- **Two jobs with a screen reader,** moved here by the owner from the sweep by hand, 2026-12-24: VoiceOver in Safari, a column's profile read, then a value found, its rows kept, and one read whole; what is heard and where it goes silent. It informs the table's own answer, a DOM mirror of the rows in view, which is the tall table's to build (its README, "Canvas tradeoffs"); the first release has the table's name, the active cell, and the row view said (`docs/DECISIONS.md`, "Scope", 2026-12-25). After "Finding a column, and picking a date", so its new list and picker are heard too.
- **The totals row in the page against the table's footer, measured.** Not urgent: the row is drawn by the page, as DOM laid out from the table's layout probe (`docs/DECISIONS.md`, "Scope", 2026-12-07, "The totals row is drawn in the page"), and its accepted cost was never measured: page code that follows the columns, and a row that may trail a frame behind a sideways scroll or a column's drag. A measurement as a decision's evidence, printed by hand as `perf/totals.ts` is (Tycho records no measurements), of both ways on the same views (a pivot of 24 spread columns over `x27`, a grouping of every summary over GCAT), wide and at a phone, in Chromium, Firefox, and WebKit:
  - **Each frame's work** while the rows scroll, while the columns fling sideways, and while a column's edge is dragged (`shared-web/perf/`'s `workRecorder` and the panel's work per frame), with the page's own work apart: the layout and scroll events sent (`Workbench::footing_event`), React's render of `TotalsRow`, the transform each scroll frame.
  - **How far the row trails:** frames in which a totals cell's left isn't its column's, read each frame during a fling and a drag.
  - **From a total read to drawn,** and the wasm's and the page's sizes each way (B3's note: 3,151.9 KiB brotli with the footer on against 3,153.4 drawn in the page, not yet run in an A/B).
  - **How:** an A/B of this build against one setting the canvas footer, built from `4dff3df` (the row on the table's footer, its `footer` feature on) or by setting `set_footer` again behind a switch; the A/B's worktree trap (`.claude/rules/perf-harness.md`).
  - **What the table would build for the footer to carry Tycho's row as the page draws it** (from M24 part B, `docs/decisions-archive.md`, "Scope", 2026-12-07, "The totals row's two gaps"): a footer text a numeric column's format reads as a number, drawn at the column's right (it draws every text as a label, at the left: `70,912` sat left; given as a float, it isn't formatted in an integer column, `71431.0`); a muted value, as a NULL is, for "Stopped" and "Not read"; and a float fitted to its cell by the table's own rule, which Tycho now ports (`totals::fit_float`, from the table's crate-private `format.rs`), so the fit stays one rule. **A research step first:** read the tall table's footer (`components/tall-table/src/state/footer.rs`, its README's "The footer row") against `totals::written` for what else the page's row does that the footer doesn't (a cut value's tooltip is the table's already: `a_cut_footer_value_has_its_tooltip`), and price each in the table's own `perf/results/` as its features are.
  - **What no measurement settles:** a canvas row is missed by a screen reader and the browser's find (the README's "Canvas tradeoffs"), which the page's row closed; going back to the footer reopens that until the table's DOM mirror of the rows exists ("The table for a screen reader", below). The owner decides with the numbers and that beside them.
- **From the hardening audit of 2026-12-12, what is left** (what couldn't wait was the hardening sessions, closed 2026-12-14: `docs/milestones.md`). Each is a structure, not a fix:
  - **The frame's TypeScript generated from the Rust,** or the reverse: `state.ts`'s types written by the build (ts-rs or specta) with a diff failing `lint`, the strings read as enums (`kind`, `state`, `tone`, `busy`, `stage`) real enums on both sides, so the fixture writes each one's every variant, and the page's string arguments (`from`, `source`, `chip`, `density`) enums too (each refuses a word it doesn't know today, `frame.rs`'s `refuse`). The fixture test (`crate/src/frame/fixture.rs`) holds the pair until then.
  - **A task's life in one place, and a task-made view's.** `Tasks.list` and `Works { pending, running, fetches }` are kept alike by repairs (`workbench/tasks.rs`, l.902 and 1116), and a grouped view's making is six fields beside the rows' machine (`making`, `remaking`, `failed`, `answer`, `remake`, `stored`, with `remaking` left true where `remake()` returns early, l.1934). Proposed: `Works` folded into `Tasks` (`Waiting`, `Admitting`, `Running`, `Stopping`, gone), the view's making one enum in its slot or events of the rows' machine, its cases in the rows' model. No finding needs it first.
  - **The checks' sleeps, each written as a condition:** the 146 timers in `perf/` tagged `wait: to convert` (`node apps/tycho/perf/wait-rules.ts` prints how many are left), each changed when its check next is, or all in a session of their own; a check passes in three browsers after its sleeps go (`perf/CLAUDE.md`, "Every timer here says what it waits for").
  - **Small:** the log's entries have no cap and are all published at each change (`log.rs`, l.659 and 1099); a column's name is matched with no Unicode normalization (`command/plan.rs`, l.1444); a release profile for the tests of what reads a file's numbers with overflow checks on (`fetch.rs`, `summary.rs`).

---

## Bugs

Found outside a milestone's diff, or asked and now to be settled, and left for a session of their own: each is confirmed, fixed or decided, and checked there, then leaves this list (its fix in `docs/LESSONS.md` if it surprised, its decision in `docs/DECISIONS.md`). Grouped by session; a new one joins the group it fits, or its own by its importance.

### In no session yet

- **A JSON Lines export from a URL failed once in WebKit, not explained:** "The object can not be found here", an error of the browser's storage, as `just tycho remote --only held` saved it right after a CSV export, with four browsers running (2026-12-28). The ten WebKit runs of `held` after it passed, six of them under load. Look first at the stored file's handle read as the export is saved (`web/src/frame/export.ts`, `exportSave`).

## Open questions

Named, not numbered: a question leaves when it's answered, its answer in `docs/DECISIONS.md`. Read through 2026-12-26. DuckDB's memory budget, a grouping's admission, and "Show all rows"' condition were answered 2026-12-29 (`docs/DECISIONS.md`, "Scope").

- **`cf` in `wrangler`'s place.** `wrangler` 4.176.0 says on every run that `cf` 1.0 is Cloudflare's recommended default CLI, to use beside it (the owner's note, 2026-12-26). It would touch every app's Worker (`deploy`, `wrangler dev` under the checks, the secrets, a rollback), so it's a session of its own for the whole repo, after the release. To read first: what `cf` replaces, whether `wrangler` has an end date, and what `npx cf migrate --dry-run` says of each `wrangler.toml`.
