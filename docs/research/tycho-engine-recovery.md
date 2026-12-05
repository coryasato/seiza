# Tycho: when DuckDB runs out — the research

Research for Tycho's "When DuckDB runs out" (`apps/tycho/PLAN.md`): recovery after the engine stops, the Engine tab's "Restart DuckDB", and a grouping's memory warning. Written 2026-12-04 from a read of the code and three experiments; no code changed. **Temporary:** removed when the item closes, what holds of it moved to the recovery module's header and `.claude/rules/tycho/`.

Paths are relative to the repo root. "The machine" is a view's rows' state machine (`apps/tycho/crate/src/rows.rs`); "the workbench" is `apps/tycho/crate/src/workbench.rs` and `workbench/`.

## What was found, in short

1. **Nothing reaches a view's rows when the engine stops today.** The file closes, the log is cleared, every table and machine is dropped, and the frame says "Retry starts a new engine; then open the file again". In the moments before that, each query in flight fails on its own, and those failures reach the machines as ordinary failures (a filter "couldn't be built", a grouped view "couldn't be made"). Recovery has to catch them first.
2. **The page doesn't hold what recovery needs to open the file again.** A Parquet file's handle is kept only while the file is open and cleared by the close; a CSV's handle is owned by its load and gone when the load ends. Both are one field to keep. A held handle reads again from a new worker with no press, in Chromium, Firefox, and WebKit (tested).
3. **The "Prefetch registered for bytes outside file … file size: 0" failure has a cause, and it is the 2.1 GiB cliff's cause too.** DuckDB-Wasm's file open writes the file's size through a signed shift. Once DuckDB's heap has passed 2 GiB, an open can read its file as 0 bytes: a Parquet read fails with that error, and a `CREATE TABLE … AS` over a CSV chunk answers normally and stores no rows. Reproduced on the pinned 1.32.0, and gone with a 15-line patch around the open, inside the worker. The heap never shrinks, so every later open is a coin toss until the worker is replaced.
4. **A second machine is the right shape,** and a small one: six states for the file's recovery, above the views'. A view's machine needs two new events and one new fact, and reuses what it has for a view whose rows have no table yet.
5. **The spec's suggested order (every view rebuilt in a queue, the shown one first) contradicts a decision already made:** a parked view starts no build. The recommendation is that a view is rebuilt when it is shown, which needs no change to the queue.
6. **Restart by hand needs a way to stop a healthy worker, and there is none:** the bridge has three calls, and the engine's `retry` runs only on an engine that is already down. It is a fourth bridge call, which the engine's rule 2 asks to be decided in writing.
7. **The checks can stop the engine on demand with no change to the app:** a synthetic `error` event on the `Worker` object, which runs the engine's own listener. Tested in three browsers. Naming the step it lands on needs one small probe in the app.

## Decided, and folded in

**Decided with the owner, 2026-12-04** (`apps/tycho/docs/DECISIONS.md`, "Scope"; the engine's `docs/DECISIONS.md`, "Engine and bridge"):

- **The 0-byte open is fixed first,** in the engine, as the part after this research (question 1).
- **The shown view is rebuilt at once, each other view when it is shown** (question 4).
- **"Restart DuckDB" is a fourth bridge call** (question 11), and after it stops the worker it is the same "the engine stopped" event as any other stop: one recovery path, under one model test. Section 3's machine already has it so; it is now a rule.

**Decided at the design session, 2026-12-04** (`apps/tycho/docs/DECISIONS.md`, "Scope", "…decided at its design session"; the boards are the Frame page's "When DuckDB runs out" 1 to 15 and the Grouping page's warning board). Where this file's sections 3 and 4 say otherwise, these hold:

- **Question 2, the owner's own rule, not the recommendation:** recovery begins by itself where the file's first open was quick and is asked, with the estimate, where it was slow, whatever the file's type. Section 3's Stopped state takes that fact with the stop; the offer has two presses (Read it again, Close the file). The page always says what happened. The line between quick and slow is set from timed reloads in the build.
- **Question 5:** a stop is heard when it happens (the rule above needs it).
- **Questions 6, 9, 14:** as recommended: what the queue ran is "what was running", its step fails once and is not run again, the rest wait; the log gains an entry of its own.
- **Question 7:** as recommended, and the toolbar's controls are disabled on a waiting view; the notice's line goes when the rows are back. Section 3's "the owner's cell" for a step while `down` is: refused whole by the workbench.
- **Question 8:** as recommended, and a Stop of a view being built again lands in the same state. Section 3's empty cell is decided.
- **Question 10:** closed, with Retry. **The second stop's Retry** starts DuckDB and opens nothing, as today.
- **Questions 11, 12:** Restart asks once in place (with the estimate for a slow file; recovery then asks nothing); a long silence is said in the Engine tab alone.
- **Question 13:** a rebuilt view lands at its top.
- **The warning:** said before the press (section 6's check, if it separates).

**Folded in from a second read of the findings,** each checked first:

- **A guard beside the patch:** after every open, the size DuckDB will read is read back and compared with the size the runtime wrote; where they differ the open fails. The patch fixes this fault; the guard turns the next one, or the patch no longer working, from a wrong answer into a refusal.
- **The patch checks itself:** if the wrapper can't find what it reaches for, the engine fails to load. A bump can't leave it quietly unapplied.
- **Upstream, checked:** DuckDB-Wasm's main branch has the shift fixed (`packages/duckdb-wasm/src/bindings/runtime_browser.ts` writes `HEAPF64[(result >>> 3)]`; the commit is "Unsigned pointers in the JS glue", `12139576b`, 2026-10-21). The `v1.32.0` tag has the signed shift in 24 places in that file. No stable release is newer than the pin (npm's `latest` and `next` are `1.33.1-dev` builds), so there is nothing to file, and the patch is dropped at the bump that carries the commit.
- **The words never claim a cause:** "DuckDB stopped while *step* was running". And the step that was running is not run again by recovery: the view is rebuilt from the state before it. Questions 6 and 9 recommended both; they stay the owner's to confirm at the design session.
- **A file that changed on disk is never rebuilt over silently** (a new invariant, section 5). But not by the check suggested, comparing the `File`'s size and `lastModified` with those recorded at the open: tested 2026-12-04, a held `File` reports the same size and the same `lastModified` after its file was rewritten at twice the size, in Chromium and in Firefox (WebKit's `lastModified` moved, and its reads fail anyway). They are a snapshot, so in Firefox, the one browser that needs the check, it compares a value with itself. What does tell: the bytes. Recorded at the open, a hash of the file's first and last 64 KiB (a Parquet file's footer is in its tail and changes with its data); read again before recovery reopens it. A CSV rewritten in its middle at the same size passes it, in Firefox alone, which the file's README line on limits should say.

**Not folded in, and why:**

- **"A visitor could be told 'no duplicates' or '0 rows match' about a file that's full of them."** Not as Tycho stands. A Parquet file that opens as 0 bytes fails loudly (the prefetch error, or "too small to be a Parquet file"); the silent case is a CSV chunk read during its load, which the budget and the empty-chunk check were built to stop. The fix is worth doing first all the same: the guards sit on a fault they don't remove, and a build's peak can pass 2 GiB under them.
- **The cliff as the reason builds are admitted by their peak.** The decision the cliff is behind is the CSV budget of 2026-10-08 (`apps/tycho/docs/DECISIONS.md`, "Files and CSV"); the admission by peak of 2026-11-30 is a separate line, and stays.

---

## 1. Today, read end to end

### From the worker's error to the page

| Step | Where | What happens |
|---|---|---|
| The worker throws, or its script reports a rejection | `engines/duckdb/web/src/engine.ts`, `startEngine` | The `error` listener rejects one shared promise, `workerFailed`, with an error named `EngineStopped`, and terminates the worker. Every call races that promise (`guard`), so each call in flight rejects at once, and so does every call made after. |
| The first rejected call | `engines/duckdb/web/src/bridge.ts`, `call` | The bridge forgets the engine. Its next call would start a new one. |
| Each rejection reaches Rust | `engines/duckdb/crate/src/bridge.rs`, `check_stopped` | The first one sets `down` (calls now fail in Rust, without reaching the bridge, as `EngineError::Engine("the engine isn't running; Retry starts it")`), moves the generation on, forgets the Parquet load and the lockdown's steps, and **spawns** an update that sets `EngineStatus::Stopped`. Every call is watched for this whether or not anyone awaits it (`Engine::watch`). |
| Each awaiting caller gets its own error, before the status is set | the callers | See "What each part hears", below. |
| The status changes | `Workbench::engine_changed` | If a file is open or opening and none is held: `close_current`, then `Load::Failed { engine_stopped: true }`. |
| The frame | `Workbench::message`, `EngineView::of` | The status bar reads "DuckDB stopped · Retry"; the first screen's line reads "The engine stopped while *name* was open, and the file closed with it. Retry starts a new engine; then open the file again." |
| Retry | `frame::retry_engine` → `seiza_duckdb::retry` | Only if the status is down: a new generation, `Loading`, the warm-up (which makes the bridge start a new worker), the Parquet extension, the lockdown, `Ready`. 0.6 to 1.4 s after the press on the release build (the engine's check, 2026-11-24). Nothing opens the file again. |

With nothing in flight, nobody is told: the listener rejects a promise no call is racing. The app learns at its next call (a scroll's page read, a reading for the Engine tab). How long that is wasn't traced: in the stop experiment of section 2, a stop sent right after the sample opened was heard within 0.8 s with no key pressed, so something was still calling then (the profile's queries, most likely); a page left idle has nothing to hear it with.

### What each part hears, or doesn't

- **A view's machine:** no event for the stop. `close_current` drops the views and their machines; `Event::Replaced` exists in the machine and its model test but the workbench never sends it. Before the close, a build in flight fails like any other: an index or a copy as `Event::Failed { why: "the engine stopped (…)" }`, which ends the waiting steps as failed and may close a view it opened; a grouping's, `duplicates`', or "Show all rows"' task through `Workbench::view_failed`, which writes the error on the view and its log entry and sends `Event::Unmade` ("it has none, and never will"). Which of these land before the close depends on the order the rejections and the spawned status update run in.
- **The task queue:** the running task fails as above and ends its turn, which starts the next (`start_tasks`). The next one's admission reads DuckDB's memory, which fails on the down engine, so it is refused or failed in turn, each with "the engine isn't running; Retry starts it" as its reason. Then `close_current` clears the queue (`stop_tasks`). A sort's or a filter's turn that is running isn't stopped there: it ends when its own call is rejected.
- **The log:** cleared by `close_current`. Whatever the failures wrote in the window before is lost with it. Nothing marks the step that was running.
- **The Engine tab:** its figures are the last reading's; a reading sent after the stop fails. It has no control for the engine: its header says starting DuckDB again "comes with" this item.
- **Page reads:** a read that fails with a stopped engine isn't a read failure (`EngineError::is_read_failure`), so nothing registers the file again; the table is closed a moment later.
- **A file held before the lock** (`Workbench::held`) never reached the engine: it stays held and opens when Retry's engine is ready. This is the one thing that survives a stop today.
- **Drops sent on the way out:** `close_current` and each view's stored table (`viewing::Stored`'s `Drop`) send `DROP TABLE` to the down engine; they are refused in Rust and nothing is lost by it. They would matter if the tables were kept: see "The old engine's names", below.

### What a view is rebuilt from

Held by the page, with no engine:

| What | Where it lives | Survives a stop today |
|---|---|---|
| Filters, sort, the grouping or "Show all rows" a view is of, column order, widths, formats, hidden, pinned | each view's `Controller` (`view::ViewState`); the shown view's in `Load::Open`, a parked view's in its `Slot` | No: dropped with `Load::Open` |
| Every step's state, for `undo` and the way back | `log::Entry::view`, with the view it was taken in | No: `log.clear()` |
| The rows on screen, the rows asked, the steps waiting | each view's `rows::Machine` | No |
| A view's name, kind, place in the list | `views::Views` | No |
| Scroll position, selection, the active cell | each view's table (`TallTableState`), a GPUI entity | No: `table.close` |
| The profile's answers, find's term, the notice | the workbench | No (cleared) |

Everything in the table is page state, so all of it can be kept: it is dropped today only because `close_current` is the one path.

Held by the engine, and gone with the worker:

- **The file's registration,** and a parsed Parquet footer.
- **A CSV's rows:** its chunk tables in `tycho_csv` are the only copy of the file DuckDB reads.
- **Every table in `tycho_view`:** a filter's index, a sort's copy, a grouping's groups (also what `duplicates` and "Show rows" views read from, and what a duplicate of a sorted view shares through the engine's `Copies`).

Each of these is derived from the file and the view state, so each can be built again. Two cautions:

- **A table's name can repeat.** `ViewRows::table_name` numbers a view's tables from a counter of its own (`<database>.<prefix>v<n>`), and the prefix names the open and the view. A table made again for the same view on the new engine can take a name an old handle still holds, and a late `DROP` from that handle would then drop the new table. Nothing of the old engine may be named after the restart: the old handles are forgotten without a `DROP`, which the engine's `ViewRows` and `Copies` have no call for today (`forget` cancels and drops).
- **A grouping's rows come back in the same order** only where its `ORDER BY` is total. `Grouping`'s stored order is its count, then its keys, so it is; a new kind of stored view would have to check.

What can't be had again:

- **A file that changed on disk since it was opened** (table below).
- **A CSV whose handle wasn't kept:** today, every CSV once its load ends.
- **A reading of what DuckDB held,** and each view's measured size (`holds::Sizes`), which are gains between readings of the old engine.
- **Anything after the tab itself is ended by the browser:** there is no page left. Views kept on the device are a later item.

### The handle

What the workbench holds: `parquet_source` (the SQL name and the `FileSource`) while a Parquet file is open, for registering it again after a failed read; the sample is a `File` made in memory from its download, held the same way. `close_current` clears it. A CSV's `File` is a field of `csv::Ingest`, inside the load's task: when the load ends, nothing holds it. Recovery keeps both: one handle a source, kept until the file is replaced.

Whether a held `File` reads again from a new worker, with no press, tested 2026-12-04 on the release build's origin (a 5 MB file chosen through a file input, read by `FileReaderSync` in one worker, then in a second made after the first was terminated; headless, Playwright's builds):

| | Chromium | Firefox | WebKit |
|---|---|---|---|
| A second worker reads the same `File` | yes | yes | yes |
| A `File` made in memory (the sample) | yes | yes | yes |
| After the file was rewritten on disk, same size | `NotReadableError` | **reads the new bytes** | `NotFoundError` |
| After it grew | `NotReadableError` | **reads the new bytes** | `NotFoundError` |
| After it was removed | `NotFoundError` | `NS_ERROR_FILE_NOT_FOUND` | `NotFoundError` |

So a handle needs no press anywhere. A changed file fails loudly in two browsers with errors `is_read_failure` already knows; in Firefox it reads as whatever is there now, under the old name and size, which is true of every page read today as well. Recovery catches it before it reopens anything, by a hash of the file's first and last 64 KiB taken at the open and again then ("Decided, and folded in"; the `File`'s own size and `lastModified` don't move), and after, by the reopened file's row count and columns against the ones the views were built on; either differing closes the file with a message and an offer to open it fresh. A dropped file and a picked one are the same kind of object; a drop from Finder wasn't run (Playwright can't make one), so it stays a check by hand.

### Reading a CSV again, whole

There is no shorter way: the chunk tables were the rows. The cost is the first load's, since nothing is cached: the 1 GB CSV loaded in 15.4 s at 69.5 MB/s in the headless reference run and about 20 s in real Firefox and Safari, holding 300 MiB in DuckDB once in (`apps/tycho/perf/results/2026-09-30-m6.md`; `apps/tycho/docs/DECISIONS.md`, "Files and CSV", 2026-09-30); a file at the 6 GB limit is about a minute and a half and stops at the budget where it did before. Memory starts from an empty engine, so the reload fits wherever the first load did. Its first rows show in about 0.2 s, and every view of it is waiting for the whole of it: a filter's index over a file still loading is refused today (`rows_refusal`). A CSV whose load was itself what stopped the engine would stop it again: see the questions.

### The spec's claims, checked

| The spec says | The code says |
|---|---|
| A stopped worker closes the file with Retry, and that is all it does | Right. |
| The file is opened again "from the handle the page holds" | The page holds none after the close, and none for a CSV once its load ends. To build. |
| Views are rebuilt "from their state" | The state is all page state, and all of it is dropped by the close. Kept, it is enough. |
| Recovery reaches a view's rows as events of its machine | Nothing does today. And the failures in flight reach it first, as ordinary failures: the workbench has to tell a stopped engine from a failed build before it sends either, and a failure's reason is text by then (the engine's `view.rs` answers `Result<_, String>`). The engine's `down` flag is set before any caller sees its error, so one getter on `Engine` answers it. |
| "Every view needs the engine for each of its queries, so the rebuild can fill the task queue in order, the shown view first, each view a task" | Half right. A view of every row needs no build, only the file. A view's rebuild is whatever its machine's plan already asks for rows that have no table: an index, then a copy, or its task. And a parked view starts no build (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-03): a queue filled with every view's builds needs that rule changed, and the queue has no place for the shown view (an open question). Rebuilding a view as it's shown needs neither. |
| "The log marks the step that stopped it" | Nothing knows which query stopped the worker. The best the page has is what was running: the queue's running task, or a CSV's load. And only if the stop is heard when it happens: heard at the next call, the call that discovers it would be blamed. |
| "Restart DuckDB" is this recovery asked by hand | The recovery, yes; the stop, no. `seiza_duckdb::retry` returns at once unless the engine is down, and nothing can stop a healthy worker from Rust. |
| No grouping has stopped the worker in any measurement | Right (`apps/tycho/docs/milestones.md`, "Views and grouping", its second check). |
| `perf/engine.ts` stops it with a throw in the worker, which can't choose its step | Right: `worker.evaluate` runs when the worker is next idle. |
| "a down engine is replaced, never reused" | Right, and it sets the boundary: section 3. |

---

## 2. The ways the engine stops or fails

| The way | What the page sees | How a check makes it happen |
|---|---|---|
| **The worker throws** (an uncaught error, a rejection its wrapper reports) | The path of section 1 | A synthetic `error` event on the `Worker` (below), or the check's throw today |
| **DuckDB aborts out of memory** (Emscripten's `abort`: a `RuntimeError` in the worker) | The same path: an `error` event. Never met: a grouping too large fails with DuckDB's "Out of Memory Error", the engine up. | The same event; the abort itself can't be forced |
| **A query fails with "Out of Memory Error"** | Not a stop: the build fails, said on its view or as a refusal. Built. | A large grouping (the warning's test files) |
| **The browser ends the tab** (its own memory limit; a phone, mostly) | No page. Chromium shows its crash page, Safari reloads. Nothing in the page can recover; a reload starts empty. | Not made. Out of reach until views are kept on the device |
| **A wedge:** the worker spins and never answers (a write's commit over a paused reader, `engines/duckdb/CLAUDE.md`; two failing `LOAD`s at once) | No `error` event, so nothing is rejected: every query waits for good, and the status bar reads "DuckDB ready" | A worker sent a loop (`worker.evaluate(() => { for (;;) {} })`); the lanes keep the real one from happening |
| **"Restart DuckDB" pressed** | To build | The press, with builds running and waiting |
| **A file opens as 0 bytes** (below) | A failed build or page read in DuckDB's words; or, for a CSV chunk, rows silently missing | Hold more than 2 GiB of heap, then open a file |

Two things follow. A wedge has only one cure, a restart by hand, so the restart must not depend on the worker answering anything: it terminates the worker from the page's side and rejects what's in flight, which is what the `error` listener does. And every row but the fourth and fifth ends at the same event, so the machine needs one "the engine stopped", with a reason.

### "Prefetch registered for bytes outside file … file size: 0"

Seen once in four runs on 2026-11-29: a sort started with DuckDB near its limit failed reading the file.

**The trackers.** A search of GitHub's issues for the message (2026-12-04) finds nothing in `duckdb/duckdb` or `duckdb/duckdb-wasm`. It finds a pull request in an unrelated project (`jeyabbalas/data-table` #171, merged 2026-09-29) describing this failure in DuckDB-Wasm's browser runtime, with a cause; the claim was checked here, not taken.

**The cause, read from the shipped bundle.** The message is the Parquet extension's (`parquet.duckdb_extension.wasm`), raised when a read is planned past the size the file handle reports. The size comes from the runtime's `openFile` (`duckdb-browser-eh.worker.js`), which allocates 24 bytes in DuckDB's heap and writes the size into them as `mod.HEAPF64[(ptr >> 3) + 0] = file.size`. `>>` is a signed shift. For a pointer at or past 2^31, `ptr >> 3` is negative, and a write to a negative index of a typed array does nothing. DuckDB then reads the size from memory nobody wrote: zero. The C++ side (`lib/src/io/web_filesystem.cc`, at the `v1.32.0` tag) takes it as the file's size.

**Reproduced** on DuckDB-Wasm 1.32.0, Chromium, through the engine package's own bridge on Tycho's dev server (a second, unlocked engine; a 10,000-row CSV registered as a `File`; each `openFile`'s pointer logged from inside the worker):

| | Rows `read_csv` counts | `CREATE TABLE … AS` over it | Rows stored | The opens' pointers |
|---|---|---|---|---|
| Fresh engine | 10,000 | ok | 10,000 | 0.005 GiB |
| Holding a 2.3 GiB table, four tries | 0, 10,000, 0, 0 | ok, every time | 0, every time | 2.25 to 2.77 GiB; the one read that counted 10,000 opened at 0.84 GiB |
| After the table was dropped, three tries | 0 | ok | 0 | 2.46 to 2.99 GiB (the heap stayed 3.24 GiB) |
| The same, with a patch around `openFile` | 10,000, every time | ok | 10,000, every time | |

Every open above 2 GiB read an empty file; the one below read it whole. The patch replaces the module's `HEAPF64` for the length of the call with a view that moves a write at a negative index up by 2^29, and puts the module's own back after; it follows the heap if the call grows it.

**What it explains.**

- **The prefetch failure, and why one run in four:** it depends on where 24 bytes land in a heap that a sort's peak has pushed past 2 GiB.
- **The 2.1 GiB cliff** (`engines/duckdb/CLAUDE.md`, "Past ~2.1 GiB of in-memory tables, `CREATE TABLE … AS` stores nothing and says nothing"): each CSV chunk is a registered file, opened to be read. Past 2 GiB of heap its size reads as 0, `read_csv` reads no rows, and the statement answers normally. It was never DuckDB refusing to store.
- **Why dropping tables doesn't cure it:** a wasm heap never shrinks, and the allocator keeps handing out high addresses. Once any build's peak has taken the heap past 2 GiB, the engine opens files at a coin toss for the rest of its life.

**Is the engine whole after it?** The registration isn't lost, and a later open that lands low reads the file. But the condition stays, so the answer for Tycho is no: an engine that has shown this failure will show it again, and only a new worker (a new heap) clears it. Today a sort admitted under the peak's line can still take the heap past 2 GiB (the line is DuckDB's 3.1 GiB limit less 256 MiB), after which page reads of a Parquet file can fail the same way.

**What to do about it** was the first of the owner's questions (section 4), and is decided: fixed first, with a guard and a self-check ("Decided, and folded in"). It is one more failure to the machine either way, as the spec says; the finding is that it can be removed at its root, in the worker's wrapper the engine already has (`startWorker`), and that what the root holds up is larger than this item: the 1.5 GiB budget sits under a cliff that the same patch removes. Whether the budget moves stays the open question's session; that session now starts from a cause.

### Decided: how the checks stop the engine on demand

**The stop:** the check's init script wraps `Worker` (as `perf/engine.ts` already does to count errors) and keeps each one; to stop the engine it dispatches `new ErrorEvent('error', { message })` on DuckDB's. The engine's own listener runs: it rejects every call in flight, and terminates the worker. No bytes in the app. Tested 2026-12-04 on the release build in Chromium, Firefox, and WebKit: the worker is gone, the status bar reads stopped, the file closes, Retry locks a new engine, and the sample opens again; a stop sent two frames after a key that starts a page read was heard 51 to 216 ms after the key with no further call. It is synchronous in the page, so it lands where the script puts it, which the worker's own throw can't.

**The step:** to stop at a named step of the recovery, the script has to know the step is about to run. A probe alone (the recovery's state, published as the workbench's is) leaves a race between reading it and stopping. So, while measuring only (`targets::measuring`, as every probe is), the workbench awaits a gate before it carries out each of the recovery's effects: if `globalThis.__tychoGate` is a function, it is called with the step's name and its promise awaited. The check's gate stops the worker and resolves. Every step is then reached every run, before its call and (a second gate, after the call is sent) with its call in flight. The cost is one optional JS call an effect and a few hundred bytes; its size is recorded when it's built.

Dropped: a `?bench` switch that makes the app stop its own engine at a step (the app can't stop a worker today, and a test-only path through the bridge is worse than an event the engine already handles); the throw timed by a probe (it lands when the worker is next idle).

---

## 3. The table of transitions, and the recovery's machine

### The boundary

The engine crate owns whether DuckDB can take a call: `EngineStatus` (`Loading`, `Ready`, `Failed`, `Stopped`), the `down` flag, the generation, the lockdown's steps, and `retry`, which is the only thing that starts a new worker. None of it is mirrored. Tycho's recovery owns what the stop means for the open file: whether to start again, the file's reopening, the views, the log's mark. It hears the engine's status as events and asks for `retry`; it never asks whether the worker is alive.

What the engine would need for it, each small, each its own decision in the engine's files:

1. **A stop** (a fourth bridge call, `stop()`): the listener's own body, callable. For "Restart DuckDB" on a healthy or a wedged worker.
2. **`Engine::is_down()`:** so a caller holding a failure's text can tell a stopped engine from a failed query.
3. **Forgetting without dropping:** a `ViewRows` and a `Copies` told the engine is gone forget their tables and send nothing.
4. **Optionally, the stop told to the host when it happens** (an option on `createBridge`, as `refusal` is): so a stop at rest is heard at rest. See the questions.
5. **The patch around `openFile`,** if the owner takes it.

### The recovery's machine

One a file, pure, natively tested, events in and effects out, in `apps/tycho/crate/src/recovery.rs`; the workbench carries its effects out (`workbench/recovering.rs`). It replaces `Load::Failed { engine_stopped }` and the branch in `engine_changed`.

**States**

| State | The page |
|---|---|
| **Running** | As today. |
| **Stopped** { why, blamed } | The engine is down, the file and its views kept. Either recovery begins by itself, or it is offered (a question). `blamed`: what was running when it stopped, if anything. |
| **Starting** | A new engine loads and locks. |
| **Opening** | The file is registered again, or a CSV read again. |
| **Restoring** | The file is back; the shown view's rows are being built again. Every other view waits to be shown. |
| **Closed** { why } | Today's end: the file closed, the first screen's line, Retry. |

**Events and transitions.** Every event is defined in every state; a blank cell means it does nothing there.

| Event | Running | Stopped | Starting | Opening | Restoring | Closed |
|---|---|---|---|---|---|---|
| **The engine stopped** (why) | → Stopped; `Lose(blamed)` to every view, `Mark(blamed)` to the log, then begin (or offer) | (a second report of the same stop: nothing) | → Closed | → Closed | → Closed | (stays; the line names the new reason) |
| **Restart pressed** | `StopEngine`, then as "the engine stopped", blamed nothing, said as the visitor's | (begin, if it was only offered) | | | → Stopped again by the visitor's own press: recovery starts over, not Closed | |
| **Begin** (by itself, or the offer's press) | | → Starting; `Retry` | | | | |
| **The engine is ready** | | | → Opening; `OpenFile` | | | (as today: a held file opens) |
| **The engine failed to load or lock** | | | → Closed, Retry (the engine's own retry runs on from the step that failed) | | | |
| **The file is open** (rows, columns) | | | | Same rows and columns: → Restoring; `Restore` to every view. Different: → Closed, "*name* changed since it was opened" | | |
| **The file couldn't be opened** (why) | | | | → Closed | | |
| **The shown view's rows are in, or ended** (landed, refused, unmade) | | | | | → Running | |
| **Another file is opened, or this one closed** | as today | → Running on the new file: recovery is given up, the engine still started | the same; the open is held until the engine is ready, as today | the same | the same | as today |
| **Retry pressed** | | | | | | as today: the engine starts, and the file is not reopened |

**Effects:** `Retry` (the engine's), `StopEngine` (the fourth call), `OpenFile` (register the kept handle under a new name, or start a CSV's ingest), `Lose { blamed }` and `Restore` (each view's machine's events, below), `Mark` (the log's entry), `Close { why }` (today's `close_current` and its line), `Say` (the frame's line while it runs).

"The engine stopped" in Starting, Opening, or Restoring is the second stop, and always ends Closed: one rule, three cells. A CSV is in Opening until its last chunk is in; the views wait for all of it.

### The rows' machine, extended

One new fact, two new events, one new effect, and one cell that was empty.

**The fact: `down`.** The engine is gone or not yet back: the machine starts no build, as while parked or while a task makes its rows. And the existing fact `unbuilt` ("no rows are chosen yet") gains its second use: rows on screen that no table holds.

**`Lost { blamed }`:** the engine stopped. `blamed`: this view's build was the one running.

**`Restored`:** the engine and the file are back.

**The effect `Forgotten`:** everything the view's table held of the old engine (its index, its copy, a job's handle, a stored table) is forgotten with no `DROP`, and the table draws no rows until the next `TableTakes`. No effect after it names an old job.

**`Lost`, in every stage:**

| The view is | `Lost { blamed: false }` | `Lost { blamed: true }` |
|---|---|---|
| **At rest, every row of the file** | `down`. `Forgotten`. | (can't be: nothing was building) |
| **At rest, filtered or sorted** | `down`, `unbuilt`: the rows on screen have no table. `Forgotten`. Its count is kept. | (can't be) |
| **Its index building** (steps waiting, "Counting the rows…") | The job is forgotten, not given up: no effect names it. The steps go on waiting, their replies unchanged. `unbuilt` if the rows on screen need a table. | The steps that asked its filters end, failed: "DuckDB stopped while this was built". A view it opened closes. As a failure today, but nothing lands until `Restored`. |
| **An index in hand, its sort's copy building** | Both forgotten. The steps wait on. | The step that set the sort fails, whole, as a refused sort does today; what the entry left current asks is built after `Restored`. |
| **The sort's copy building over the rows on screen** | The job forgotten; the sort stays asked. | The same as above: the sort is the step that fails; an arrow's sort goes, with nothing said in the log (an arrow has no entry) and "Couldn't sort: DuckDB stopped while it was built" in the notice. |
| **A task is making its rows** (waiting or running) | Still being made. The holder queues its task again when it is next shown. | `Unmade`, in the stop's words: the view stays, with no rows and its error, as a grouping out of memory does. |
| **Its rows were made by a task** (a grouping, `duplicates`, "Show all rows") | Being made again: `making`, its count kept. `Forgotten`. | (can't be) |
| **Unmade** (its task failed before) | Nothing: it had no rows. | (can't be) |
| **Parked, any of the above** | The same; its held lines stay held. | The same; a line it says is held until it's shown. |
| **Closed** | Nothing. | Nothing. |

**`Restored`:** `down` is cleared and the plan runs, by the rules it has: nothing starts while the view is parked or a task makes its rows. A shown view of every row lands at once (`TableTakes`, every row, the table pointed at the new registration). A shown view with `unbuilt` rows asks their index, then their copy, then lands: the path a view of every group's rows takes at its opening. A view being made again has its task queued by the holder when it is shown.

**Every other event while `down`:**

| Event | While `down` |
|---|---|
| A step, an arrow, `undo`, the way back | **The owner's cell** (section 4, "A view not yet rebuilt"). Recommended: refused whole by the workbench before the machine, as a sort on a CSV still loading is, in one line ("DuckDB is starting again"). The machine then needs no cell, and the table stays honest. The alternative is defined too: `asked` changes, nothing starts, and the plan at `Restored` builds for what's asked then. |
| Stop of the build, of the sort, of one filter | As ever: they end what waits. Nothing is given up in DuckDB (there is no job). A view still counting its first rows closes. |
| An answer for a job (`IndexIn`, `CopyIn`, `Failed`) | The job isn't the one out (none is): it changes nothing. It drops nothing either: the holder forgot the old tables, and a job's id is never given twice. |
| `Made`, `Unmade` | From a task of the old engine: can't arrive, the task was forgotten. Defined as nothing. |
| Parked, shown | As ever, and no plan runs: `down` holds it. |
| Closed, replaced | As ever; nothing is dropped in DuckDB. |
| `Lost` again | Nothing (the second stop closes the file from above). |
| `Restored` with no `Lost` before | Nothing. |

**The cell that was empty: rows on screen whose rebuild is refused.** A rebuild is admitted at its turn like any build, and can be refused at the peak's line, or fail.

- **The sort's copy:** there is a cell already. The rows land unsorted, and a step is added: "Couldn't keep the sort by *column*: *why*. The rows are unsorted."
- **The filters' index, with a step waiting:** there is a cell. The step fails; what's left is built.
- **The filters' index, with no step waiting** (the rows were on screen before the stop): nothing in the machine says what happens. Today's rule would end no step and ask the same index again, for good. **The owner's cell**; recommended: the view keeps its filters and its place, shows no rows, and says why with "Try again", which is `Restored` once more. The alternatives: the filters are dropped and every row shown with a step saying so (the sort's answer, but it shows rows the visitor filtered out), or the view closes.
- **A task-made view's task:** there is a cell. `Unmade`, the view stays with its error.

### The cases, traced

Each with the recommended answers of section 4 (recovery begins by itself; a view is rebuilt when shown).

1. **A stop at rest.** Three views: every row (shown), a filtered and sorted duplicate, a grouping. Heard when it happens (question 5) or at the next call. Recovery: Running → Stopped, `Lose(false)` to all three, the log marked "DuckDB stopped and was started again", blamed nothing → Starting → Opening (the Parquet file registered under a new name, its row count and columns the same) → Restoring: `Restore` to all; the shown view lands at once → Running. Each other view is `unbuilt` or being made until it is shown; then its index and copy, or its grouping's task, run as a first build does. The log, `undo`, the views list, widths, and names are as they were.
2. **With a build out.** The shown view's filter is building its index, one step waiting. The worker stops under it; the queue's running task is that build, so it is blamed. `Lose(true)`: the step ends, failed, "DuckDB stopped while this was built"; the log's mark is that entry's reply. After `Restored` the rows on screen (the filters before the step) are built again if they need a table, and land. The step is not tried again. Its way back is gone, as a failed step's is; typing it again is the visitor's choice.
3. **With steps waiting.** Two steps wait on one index (a filter, then a hide). Not blamed (a grouping in another view was running): both wait on, "Counting the rows…" unchanged; after `Restored` the index is asked again and they are answered as they would have been. The grouping's view is `Unmade` in the stop's words.
4. **A view parked mid-build.** A parked view starts no build, so it was waiting, not building: `Lose(false)`, its steps wait on, and nothing happens until it is shown. Its row in the views list says it isn't rebuilt yet. If it had been building when it was parked (a build goes on when its view is parked) and that build was the running one: blamed; its failure's line is held and said when it's shown, as a parked sort's refusal is today.
5. **While a CSV still loads.** The load is what was running: blamed. The recommended answer is that the file closes (Closed, with the reason and Retry): reading it again would likely stop the engine again, and it never finished once. The alternative (read it again, once) is a question.
6. **During a grouping's task.** The task is blamed: its view is `Unmade`, "Couldn't group by *keys*: DuckDB stopped while it was built", on the view and in its log entry. Every other view is restored. This is the case the warning exists to make rare.
7. **During each step of recovery.** In Starting (the engine loading), in Opening (the registration; any chunk of a CSV's reload), in Restoring (the shown view's index, its copy, its task): the same cell each time, → Closed, the first screen's line saying it stopped twice, Retry. The views and the log go, as today.
8. **A restart by hand.** "Restart DuckDB" in the Engine tab, with a sort's copy running in one view and a filter waiting in another. `StopEngine`; then case 1's path with nothing blamed: both builds are forgotten, their steps wait on, and each is asked again when its view is rebuilt. The log's mark says the visitor restarted it. Pressed again during Restoring: back to Stopped, not Closed.
9. **A wedge.** Nothing is heard. The visitor presses "Restart DuckDB": case 8. Without the press, nothing recovers; whether the page offers it after a long silence is a question.
10. **The file changed on disk.** Before Opening, the file's first and last 64 KiB no longer hash as they did at the open (any browser; a read error in Chromium and WebKit); or, in Opening, its row count or columns differ → Closed, "*name* changed since it was opened", with an offer to open it fresh.

---

## 4. The owner's questions

Each with a recommendation and its cost. The first seven decide the build; the rest are words and boards.

1. **The 0-byte file open: fix it at its root, in this item?** **Decided 2026-12-04: yes, first.** *Recommended: yes, first, as a part of its own in the engine.* The patch wraps `openFile` in the worker's wrapper the engine already has. It removes the prefetch failure this item was left with, and stops every later open from failing once a build has peaked past 2 GiB. Cost: about 20 lines of worker source that reach into DuckDB-Wasm's runtime by name (`DUCKDB_RUNTIME.openFile`, `HEAPF64`), to be checked at every DuckDB-Wasm bump and reported upstream; a browser check that holds 2.3 GiB (about 10 s). Not in it: moving the budget, which stays the open question's session. If not taken: the failure is an ordinary failed build to the machine, in DuckDB's words, and may recur until a restart.
2. **Recovery by itself, or offered?** *Recommended: by itself for a Parquet file and the sample; a CSV is asked first above a size.* A Parquet file is back in about a second with nothing to weigh. A CSV's reload is the whole load again (15 s a GB) and takes the memory again. Cost of "by itself": the page changes under the visitor with only a line and a log entry to say why. Cost of "offered": one more press in the commonest case.
3. **Recover, or start over?** *Recommended: recover, with starting over as the fallback it already is.* The second stop, a changed file, and a CSV whose own load stopped the engine all end at today's closed file.
4. **The order of the rebuild.** **Decided 2026-12-04: as recommended.** *Recommended: the shown view now, each other view when it is shown.* It keeps "a parked view starts no build", needs nothing of the queue, and never rebuilds a view nobody looks at again, on an engine that just ran out of memory. Cost: the first switch to each view after a restart waits for its build, and the views list has to show which aren't rebuilt. The spec's suggestion (every view queued, the shown one first) rebuilds everything unasked: it needs a parked view to build, a place in the queue for the shown view, and an answer for the budget refusing the seventh sort's copy that fitted before.
5. **Is a stop heard when it happens, or at the next call?** *Recommended: when it happens,* by an option on the bridge that tells the host, which makes one call. Cost: a few lines in the engine's JS and the host. Without it, a stop at rest waits for the visitor's next scroll, and the call that discovers it is the one that would be blamed.
6. **What "the step that stopped it" is.** *Recommended: what the queue was running when the stop was heard; else a CSV's load; else nothing.* It is a guess the page can't do better than, and the words say so ("DuckDB stopped while this was built", never "this stopped DuckDB"). A page read or a profile's query is never blamed.
7. **A view not yet rebuilt: what it shows, and what it takes.** *Recommended: its columns and header as they were, its rows under the haze a task-made view has, saying what it waits for; steps, arrows, and `undo` on it refused in one line until its rows are in; Stop and Close work.* Cost: for the second or two of a Parquet restart the shown view takes nothing. The alternative (it takes steps, built when the engine is back) is defined in section 3 and costs a table whose chips and rows disagree for the whole of a CSV's reload.
8. **Rows on screen whose rebuild the budget refuses** (section 3's empty cell). *Recommended: the view keeps its state, shows no rows, says why, and offers "Try again".*
9. **What the pending steps become.** *Recommended: they wait, and are answered by the rebuild,* but for the blamed one, which fails. The alternative, every waiting step ended as a Stop ends them, is simpler to say and throws away work the visitor asked for.
10. **A CSV that was still loading when the engine stopped.** *Recommended: closed, with Retry.* The alternative reads it again once and closes on the second stop, which the machine gives for free; its cost is a minute's reload that likely ends the same way.
11. **"Restart DuckDB" on a healthy engine: a fourth bridge call.** **Decided 2026-12-04: yes,** and the restart then goes through the one "the engine stopped" event. *Recommended: yes, `stop()`.* The engine's rule 2 asks for the decision in writing. Without it the button can only exist while the engine is already down, where Retry is.
12. **A wedge.** *Recommended: nothing automatic; the Engine tab's "Restart DuckDB" is the answer, and the tab says when a query has gone unanswered for long.* A watchdog that restarts by itself can't tell a wedge from a long commit.
13. **Scroll position and selection after a rebuild.** *Recommended: not kept at first:* a land goes to the top today, and recovery's is a land. Keeping the top row and the selection is a later ask of its own.
14. **The log's mark:** an entry of its own ("DuckDB stopped and was started again", or "Restarted DuckDB" for the visitor's), with the blamed step's reply changed to its failure; or only the reply. *Recommended: both,* so a stop that blames nothing still leaves a line.
15. **The words:** "stopped", "ran out of memory" (the page can't know it did), "restarting", "rebuilding". And whether the status bar's "DuckDB stopped · Retry" becomes "Restarting DuckDB…" while it recovers.

**Which need a board:** 2 (offered against begun), 4 and 7 together (the frame, the views list, and the table while the engine starts and a view waits), 8 (the view that couldn't be rebuilt), 10 and the second stop (the closed file's line), 11 and 12 (the Engine tab, its button, its confirmation, the long-silence line), 14 (the log's mark), and the warning's words and place (section 6). Questions 3, 5, 6, 9, and 13 are decided from this page; 1, 4, and 11 are decided.

---

## 5. The invariants, for the model test

The model is the rows' model widened: several views' machines, the recovery's machine above them, and one fake engine. Each invariant is checked after every event; after a drain (the engine ready, the file open, every view shown, every job answered) everything is at rest.

**What must hold**

1. **After recovery, each view's state is what it was, less the blamed step.** At the drain after a stop: every view's `shown` is its `asked`; each is the state of its log's current entry; and against the same sequence with the stop taken out, every view's rows and every entry's reply are the same, but for the blamed step (ended, failed) and what the mark adds.
2. **No table of the old engine is named after a stop.** The fake engine numbers its generations. No effect carried out after a `Lost` names a job started before it; no table the fake holds in one generation is read, dropped, or landed in another.
3. **A second stop during recovery always ends closed.** From Starting, Opening, or Restoring, "the engine stopped" leaves the recovery Closed, with Retry, whatever the views were doing; and from Closed, nothing reopens the file but the visitor.
4. **Every task's outcome reaches its view.** Every job and task the fake engine was given ends as exactly one of: answered to its machine, failed to it, stopped by it, or forgotten by a `Lost` its machine heard. None is left out, and no machine waits on a job the engine doesn't have.
5. **The log marks a stop once.** Each stop adds one mark; the blamed step, if any, is ended once, in the stop's words; no other entry's reply names the engine.
6. **The page says what is so.** While the recovery isn't Running, the frame has a line saying so; a view whose rows aren't in is said to be waiting (never drawn as if it had rows, never "0 rows"); and when it is Running again no line or view still says the engine is down.
7. **A press gets an answer.** "Restart DuckDB", Retry, "Try again", and a Stop pressed in any state each change the state or leave a line. A step refused while the engine is down leaves its refusal. None does nothing.
8. **Nothing starts while the engine is down.** No `StartIndex`, `StartCopy`, or task is given to the fake engine between a `Lost` and its `Restored`.
9. **Recovery ends.** From any state, with no further stop, a drain reaches Running or Closed: nothing asks for the same refused rebuild twice without a press.
10. **The rows' own invariants hold throughout** (`Model::always`, `parked`, `undone`), with a stop allowed anywhere.
11. **A changed file is never rebuilt over.** Where the fake engine reopens the file changed (its fingerprint, its rows, or its columns), the recovery ends Closed, saying so; no view's rows are built on it, and no entry's reply is rewritten from it.

**What the fake engine must be able to do**

- **Stop at any event:** before a call, with a call in flight, and between an answer and the next call; during each step of recovery (the start, the lock, the file's registration, each CSV chunk, each rebuild), which is what makes invariant 3 mean something.
- **Fail to start, or to lock,** and be retried.
- **Reopen the file as it was, changed** (other rows, other columns), **or not at all.**
- **Refuse a rebuild at its admission,** by kind: an index, a copy, a task.
- **Answer late:** an old generation's answer delivered after the stop, and after the restart.
- **Not answer** (a wedge), until a restart.
- **Name its tables as the real one does,** so a name reused across generations is a failure the test can see, not an accident it can't.
- **Blame:** stop with a given job running, or with none.

Faults are planted to show each invariant catches one, as before: a `Lost` that leaves a job named; a `Restored` that starts a parked view's build; a blamed step tried again; a second stop that goes back to Starting; a mark written twice; a refused rebuild asked again without a press; a press that changes nothing. The generator makes every new event, and counts how often each cell of section 3's tables is reached.

---

## 6. The warning's measurement, planned

### What is known

On 2026-11-28: groupings of up to 1.57 million groups with medians and distinct counts always fit (four held at once, 334 MiB). Over a Parquet file of 30 million distinct keys, `count` alone stored all 30 million groups; a median, two keys, whole rows, or `duplicates` failed in 8 to 10 s with DuckDB's "Out of Memory Error", the engine up. Nothing between 1.57 and 30 million was measured. A grouping is admitted today on a reserve that doesn't know its groups (`peak::Build::Group`).

### The question

Is there a figure the page can work out before a grouping runs (from the groups it expects, the summaries, and the keys' width) that separates the groupings that run out from those that don't, with room between? If so, the warning is said above it. If not, there is none.

### The matrix

| Axis | Levels |
|---|---|
| **Groups** | 1, 2, 5, 10, 20, 30 million |
| **Summaries** | `count` alone; with `sum` and `avg` (expected cheap: the control); with one `median`; with one `distinct`; with one of each |
| **Keys** | one `BIGINT`; one text key of about 16 characters; one of about 64; two keys (a `BIGINT` and the 16-character text) |
| **Memory held** | none; 768 MiB; 1,400 MiB (tables in `tycho_view`, built first) |

In full that is 6 × 5 × 4 × 3 = 360 cases. Run in three passes, so the long one is only where it's needed:

1. **Groups × summaries,** one `BIGINT` key, nothing held: 30 cases. Finds the boundary on the groups axis for each summary.
2. **Keys,** at `count` alone and at one `median`, across the groups: 36 more. Says what a key's width adds a group.
3. **Memory held,** only for the cases within one level of each boundary found: about 40. Says whether held memory simply adds.

Each case is a fresh page (as `perf/peaks.ts` runs them), the counted memory polled every 250 ms, its outcome one of: stored (every group there), "Out of Memory Error", a stopped worker, stored short, or another error (named). Each case within one level of a boundary is run three times.

### The test files

One Parquet file of 30 million rows, built by `data/drop_files.ts` on native DuckDB (a new recipe beside the others; the 30-million-key file of 2026-11-28 was built by hand and has no builder). A grouping's keys are columns, so each level of groups is a column: for each of the six levels, `hash(i) % G` as a `BIGINT`, the same as 16-character and as 64-character text; a `DOUBLE` and a `BIGINT` of random values to summarize. Twenty columns, a few GB; under the 10 GB limit. Hashed, so no level is a sorted run. Held memory is made by sorting views of `data/drop/asteroids-x3.parquet`'s rows, or by a table the check stores itself through `?bench`'s bridge.

### "Separates cleanly," as numbers, before any are read

For each grouping, one predictor *P*, in bytes, worked out from what the page knows before it runs: the groups expected × (the keys' bytes + a state's bytes for each summary), plus what DuckDB holds. The per-group bytes are fitted from pass 1 and 2's peaks, then fixed.

It separates cleanly if all of these hold:

- **Every case's outcome is the same in its three runs.** One that passes twice and fails once is not clean.
- **There is a gap:** the smallest *P* among failing cases is at least 1.25 times the largest *P* among passing ones.
- **It holds with memory held:** adding what's held to *P* puts pass 3's cases on the right side of the same gap, with no case more than 10% of the gap's width inside it.
- **Nothing stopped the worker or stored short** below the smallest failing *P*.

Then the warning is said at or above the smallest failing *P*, never in the gap: "a threshold well inside what failed". Nothing that passed in any run is ever warned about. If any of the four fails, no warning is built, and the item says so.

### What the page knows of the groups, before

The predictor needs the groups expected, and the page has it only sometimes: a column's exact distinct count when the profile has reached that stage; otherwise a floor counted from a sample (`approx_count_distinct` isn't close enough, `engines/duckdb/CLAUDE.md`); for two keys, at most the product, capped at the rows in view. So the check that follows the measurement warns only where the floor alone is over the threshold, and its words say what's known: "at least 12 million groups". This is decided with the measurement's numbers, not before them.

### How long it runs

About 106 cases plus repeats, about 150 runs. Each is a fresh page (about 5 s), a 30-million-row grouping (8 to 50 s by the timings of 2026-11-28), and for pass 3 the held tables' build (up to a minute). About 2 hours in Chromium, on a quiet machine, in a session of its own. It is over 20 minutes, so it waits for the code review of whatever it runs on.

### Where the budget's open question touches it

- **The levels of memory held are absolute** (MiB), and *P* is compared with DuckDB's own limit, not with the 1.5 GiB budget. If the budget moves, the table of results is read again; nothing is run again.
- **The 0-byte open would foul the outcomes:** a grouping over a Parquet file that peaks past 2 GiB of heap can fail reading the file instead of running out of memory, one run in several. If question 1 is taken, the measurement runs after the fix. If not, "another error" is its own outcome, and the three-run rule will likely show no clean separation near the limit.
- **The warning may turn out to be the admission's estimate, made better.** If held memory simply adds, the same *P* is what `peak::Build::Group` would use where the groups are known. Admission refuses and the warning must not, so they stay two things; whether they share the figure is decided from the numbers.

### The run, 2026-12-04

The warning's measurement (`apps/tycho/perf/groupings.ts`, over `data/drop/groupings.parquet`, 30 million rows, 8,617.5 MiB), against the dev server in Chromium, on the owner's laptop (`local`), the load average 2 to 7 (not quiet: its noise is in the runs' agreement below). 110 runs: pass 1 (30 cases), pass 2 (36), each case on either side of a boundary run twice more (16 cases, and the two 30M cases stored at the limit with no boundary in reach), and pass 3 (8 cases). Each cell is the peak of DuckDB's counted memory in MiB, of every run where more than one (×n), or **OOM**, DuckDB's "Out of Memory Error", the engine answering after every one. Keys: `int` a BIGINT, `t16` and `t64` text of 16 and 64 characters, `int+t16` both. Summaries: `count` alone; `sum-avg`, sum and avg of a DOUBLE; `median` of it; `distinct`, a count of a BIGINT's distinct values; `each`, all four. Held: MiB stored in `tycho_view` first (790 and 1,410 counted).

| keys | summaries | held | 1M | 2M | 5M | 10M | 20M | 30M |
|---|---|---|---:|---:|---:|---:|---:|---:|
| int | count | 0 | 40 | 100 | 243 | 654 | 1479 | 2278 |
| int | sum-avg | 0 | 80 | 262 | 575 | 1150 | 2459 (×3) | **OOM** (×3) |
| int | median | 0 | 64 | 188 | 502 | 985 | 2063 | 3101 (×3) |
| int | distinct | 0 | 1109 | 1149 | 1271 | 1505 | 2045 | 3093 (×3) |
| int | each | 0 | 1169 | 1281 | 1561 | 2047 (×3) | **OOM** (×3) | **OOM** |
| t16 | count | 0 | 111 | 217 | 699 | 1441 | 2888 (×3) | **OOM** (×3) |
| t16 | median | 0 | 128 | 338 | 813 | 1656 (×3) | **OOM** (×3) | **OOM** |
| t64 | count | 0 | 243 | 613 | 1567 | 3179 (×3) | **OOM** (×3) | **OOM** |
| t64 | median | 0 | 252 | 605 | 1682 (×3) | **OOM** (×3) | **OOM** | **OOM** |
| int+t16 | count | 0 | 126 | 244 | 837 | 1666 (×3) | **OOM** (×3) | **OOM** |
| int+t16 | median | 0 | 193 | 285 | 956 | 1998 (×3) | **OOM** (×3) | **OOM** |
| int | each | 768 |  |  |  | 2841 |  |  |
| int | each | 1400 |  |  |  | **OOM** |  |  |
| int | sum-avg | 768 |  |  |  |  | **OOM** |  |
| int | sum-avg | 1400 |  |  |  |  | **OOM** |  |
| t16 | median | 768 |  |  |  | 2519 |  |  |
| t16 | median | 1400 |  |  |  | 3093 |  |  |
| t64 | count | 768 |  |  | 2384 |  |  |  |
| t64 | count | 1400 |  |  | 2984 |  |  |  |

DuckDB's limit is 3.1 GiB (3,174 MiB). Raw runs: `apps/tycho/perf/results/raw/groupings-d3-*.jsonl` (gitignored).

**What it shows:**
- **The limit decides, and passing cases reach it:** the stored cases' peaks go to 3,179 MiB (10M groups, `t64`, `count`), 3,101 (30M, `median`), and 3,093 (30M, `distinct`). DuckDB runs to its limit and stores if what it needs fits under it; no case failed below about 2,750 MiB.
- **A group's cost isn't the sum of its summaries:** `sum-avg`, expected to be the cheap control, costs more a group than `median` (131 MiB a million groups from 10M to 20M, against 108), and fails at 30M where `median` stores. `distinct` costs a fixed 1.1 GiB (the distinct values, which scale with rows, not groups) and then little a group. `each` is less than the sum of its parts (2,047 at 10M, where adding them gives 2,332).
- **A group's cost grows with the groups:** `count` alone is 40 MiB a million at 1M and 76 at 30M (the hash table doubling).
- **Held memory adds:** each of pass 3's cases stored or ran out as its peak with nothing held plus what was held said it would, within 3% (10M `each`: 2,047 + 790 = 2,837, measured 2,841, stored; + 1,410 = 3,457, out of memory).

**By the four conditions,** *P* fitted per case from its last two stored levels (the most generous fit to a gap) and then fixed:
1. **The same outcome in three runs:** holds. Each of the 16 cases on either side of a boundary gave the same outcome three times, and so did the two stored at the limit.
2. **A gap of 1.25×:** fails. The smallest failing *P* is 20M `each` (about 3,017 MiB: 2,047 at 10M, 97 MiB a million groups more), under the largest passing one (10M `t64` `count`, 3,179). Without `each`, the nearest is pass 3's 20M `int` `sum-avg` with 790 MiB held (2,459 + 790 = 3,249, out of memory), 1.02 times the largest pass; of passes 1 and 2 alone, 20M `int+t16` `count` (about 3,324), 1.05 times. The levels are twice apart and the cases land on both sides of a hard limit, so the gap is as narrow as the fit's error.
3. **Held memory adding:** holds (above).
4. **Nothing stopped the worker or stored short:** holds, in all 110 runs.

**Verdict, by the rule fixed before the numbers: no warning.** Condition 2 fails: a line under every failure would sit under passing cases' peaks. The owner decided no warning (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-04, "No memory warning before a grouping").

**For admission, asked, not assumed:** today's reserve for a grouping (`peak::Build::Group`: at most 256 MiB for two columns, whatever the groups) is under every peak here past 5M groups; the largest are twelve times it. Admission doesn't refuse these groupings, and they end in DuckDB's own "Out of Memory Error" with the engine up, as on 2026-11-28. Since held memory adds, the peaks measured here would make a better estimate where the groups are known; admission refuses, so its line wants the measured peak, not a gap.

---

## The experiments

Run 2026-12-04 on the owner's laptop (machine label `local`), Playwright's headless Chromium, Firefox, and WebKit, against Tycho's dev server and its release build. Scripts were throwaway and aren't in the repo; each is small enough to write again from its description.

- **A file opened past 2 GiB of heap** (section 2): Tycho's dev page, a second engine from `@seiza/duckdb`'s `createBridge`, `DUCKDB_RUNTIME.openFile` wrapped from Playwright's handle on the worker to log each returned pointer and, in the second run, to apply the patch. `CREATE TABLE big AS SELECT random() AS r FROM range(308700000)` holds 2.3 GiB (4 s to build; DuckDB counts 3,141 MiB with it).
- **A held `File` read from a second worker** (section 1): a file input on the release build's origin, a worker reading bytes 1,024 to 4,096 through `FileReaderSync`, terminated, and another; then the file rewritten, grown, and removed on disk between reads.
- **A synthetic `error` event** (section 2): the release build with `?bench`, `Worker` wrapped by an init script; the sample opened, the event dispatched on DuckDB's worker, Retry pressed, the sample opened again; then the event two frames after a key.
