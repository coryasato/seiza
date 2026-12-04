---
paths:
  - "apps/tycho/crate/src/task.rs"
  - "apps/tycho/crate/src/peak.rs"
  - "apps/tycho/crate/src/workbench/tasks.rs"
  - "apps/tycho/web/src/frame/tasks.tsx"
---

# Tasks (Tycho)

The queue every build in `tycho_view` waits in, each build's admission, and the task component. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **Every build in `tycho_view` is a task in one queue** (`crate/src/task.rs`, natively tested; `docs/DECISIONS.md`, "Scope", 2026-11-30): one running across views, the next waiting and saying for what, the latest of a kind for a view replacing it. `crate/src/workbench/tasks.rs` is what each sends. A Stop of a sort's copy or a filter's index is an event for its view's rows (`.claude/rules/tycho/rows.md`).
- **A sort's copy and a filter's index are the engine's to build, at the turn the queue gives** (`seiza_duckdb::view::Turn`): a table's `on_turn` tells of a sort (`Workbench::sort_asked`), and a filter's job gets its turn as its view's rows start it (`Workbench::start_index`, `queue_turn`). **One running keeps its place until DuckDB answers its cancel,** so the next never meets the canceled one's memory (`drop_work`); it stays listed meanwhile as `stopping`, until its turn's end removes it (`task_ended`).
- **A sort is held `SORT_HOLD` (half a second) before it's queued** (`Workbench::queue_sort`), so one replaced within it sends nothing.
- **A view sorted as another is reads its copy** (the engine's `Copies`; `docs/DECISIONS.md`, "Scope", 2026-11-30, "Shared copies"): no turn is asked, and the copy goes with its last reader. A copy's task belongs to the first view in the list reading it, and is handed on to the next first reader (`sync_sort_tasks`), never stopped or replaced while one reads it; its Stop gives every reader back the sort its rows show.
- **Each build is admitted at its turn** (`crate/src/peak.rs`, natively tested; `docs/DECISIONS.md`, "Scope", 2026-11-30): its estimated peak (`peak::Build`, carried as `Task::estimate`: a sort's from the rows in view and each column's type, `peak::row_bytes`; an index's from the rows it reads; a grouping's a reserve by the columns it reads, since its groups aren't known before) plus what DuckDB counts then (read after a checkpoint, `Workbench::admit`) must fit under `peak::PEAK_LINE`, DuckDB's own limit less 256 MiB; else it's refused in `peak::refusal`'s words, a sort's or a filter's turn through the engine's `Turn::refuse`, a grouping's, `duplicates`', or "Show all rows"' as its view's error. A build over a grouping's condition counts that condition too (`peak::Condition`). **A new kind of build gets an estimate measured as `perf/peaks.ts` measures them.** Two lines hold memory: the budget (`csv::MEMORY_BUDGET`) caps what's kept, checked by the engine before each `CREATE`; the peak's line caps what a build takes while it runs.
- **Every build checkpoints `tycho_view` before it answers** (`seiza_duckdb::view::checkpoint`), since the queue starts the next build at its answer: a `DROP` landing mid-build leaves it uncompressed otherwise. A view's own filter takes its index first and finishes its `Settle` after (`Workbench::start_index`). **A grouping, `duplicates`, and "Show all rows" run in the engine's background lane,** so page reads go first; a view's own index and sort's copy don't (`FilterJob::in_background`: never a view's own filter). A grouping and `duplicates` are a `CREATE TABLE … AS` then one read of its counts (`Grouping::stored_rows_sql`); "Show all rows" is the engine's filter job. `Running::stop` cancels it in DuckDB and drops what it may have stored; a task's Stop closes the view it was making (`Workbench::stop_task`).
- **A view whose rows a task makes takes nothing that reads them until they're in** (`Workbench::shown_building`, the catalog's `building`), and is marked as being made before it's shown (`set_making`; until its task is queued it reads nothing, `Slot::making`), or the switch builds its rows itself. A plan's opening goes through `Workbench::open_view`.
- **Every word the task component says is written here** (each task's name, `TaskFacts::reads`, what it waits for, `Tasks::head`), written again only when the queue moves (`Tasks::written`, by its `revision`: the table renders the workbench every frame of a scroll). No task knows how far it has read, so each draws the ring (`docs/DECISIONS.md`, "Scope", 2026-11-29).

## On the page (`web/src/frame/tasks.tsx`)

- **Nothing is drawn of a task the page first saw under 0.4 s ago** (`useShownTasks`). Every word is the app's; Stop is `App.task_stop`.
- **A view a task makes** (a grouping's, `duplicates`', "Show all rows"'), while shown, is hazed under the table's header row (`TaskHaze`, `--veil`, the page's own ground in either theme) over placeholder rows the page draws, its Stop giving the table focus. A view that ends with nothing to show (the frame's `answer`) keeps the haze, its answer in the task's place and "Close this view" where Stop was. Its row in the views list shows a ring (`useReadingViews`) and × alone, "Stop reading x".
- **A sort's copy and a filter's index don't make their view's rows** (`making` false): no haze, a ring on the view's row (`useBuildingViews`) and on the chip that asked, and Stop in the top bar's list. One stopped while DuckDB builds it stays listed as `stopping`, with no Stop and no ring.
- **The top bar's button** (`TasksButton`, which replaces the theme button at a phone) is there while a task is drawn or its list is open; the list closes once none is left, focus to the table. A Stop in it keeps focus in the list; focus in a haze that goes goes to the table.
- **One live region** (`TaskNews`) says each task as it's drawn, as one that waited starts, and as it leaves, each news a new node so the same words twice are heard.
