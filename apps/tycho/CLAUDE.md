# Tycho

> *Tycho Brahe catalogued a thousand stars in a lifetime. Tycho scrolls 25 million before your coffee cools.*

**Tycho** is a local-first data workbench in the browser. Drop a CSV, XLSX, JSON Lines, or Parquet file and scroll through every row instantly. The data is queried locally with DuckDB-Wasm, locked down to the files Tycho registers, and the table is drawn by GPUI (via GPUI Kit) on a canvas with WebGPU, or WebGL2 where WebGPU isn't available; the page's frame around it is HTML. Nothing is uploaded.

The project's claim, as Tycho takes it: the canvas for the GPUI components, the heavy parts; the DOM where text lives (root `CLAUDE.md`). Tycho is a utility app (root `CLAUDE.md`, "Tiers"): a tool people use, which grows features as it needs them. Its DuckDB layer is the repo's first engine, `engines/duckdb/`, and its table the first component, `components/tall-table/`.

---

Tycho was rebuilt as a public data workbench (live since 2026-12-26; the research, `docs/research/tycho-workbench.md` at the repo root; who it's for, `docs/personas.md`). This file and each folder's describe the app as it stands; what it grows next is `PLAN.md`'s roadmap.

This is Tycho's context. What's next is in `PLAN.md`; why things are built this way, in `docs/DECISIONS.md`; the sample and the Cloudflare setup, in `docs/data.md` and `docs/hosting.md`; finished milestones, in `docs/milestones.md`; the one budget, the wasm's size, in `perf/budgets.json` (the root `CLAUDE.md`, "Docs: one home per fact", says what goes where). The repo-wide rules in the root `CLAUDE.md` apply here too, but for rules 1 and 3 and the measurement protocol: Tycho is exempt from them, records no measurement, and its `check` times nothing (root `docs/DECISIONS.md`, "Measurement protocol", 2026-11-17). Paint before heavy loads (rule 2), the canvas tradeoffs (rule 4), and `shared/`'s conventions bind it, and so do `.claude/rules/` (the GPUI Kit gotchas, the perf harness, Cloudflare). Paths below are relative to `apps/tycho/` unless they start with `shared/` or `shared-web/`.

---

## Tycho rules

These add to the repo-wide rules.

1. **Never block the shell on DuckDB.** Paint first. Start loading the engine from `shared/`'s post-paint callback. The UI must stay usable (and say "engine loading…") until DuckDB is ready.
2. **Keep the bridge narrow.** Six calls cross the Rust ↔ JS boundary (`registerFile`, `query`, `cancel`, `stop`, `dropFile`, `readFile`): the engine's rule, `engines/duckdb/CLAUDE.md`, rule 2. Get schema, row count, and metadata with SQL through `query`. What comes in goes through `registerFile`, most of it inside a call of Tycho's own that adds what Tycho needs (`web/src/engine/calls.ts`, sent through the engine's `Engine::host_call`; `crate/CLAUDE.md`, "Engine"): a dropped file, the sample (downloaded whole, then registered as a `File`), and a file from a URL, its address registered under a name of Tycho's own and read by range, never downloaded (`.claude/rules/tycho/remote.md`). What goes out is a file a `COPY` writes: to a file of the browser's own storage that Tycho makes and registers by its path (its own call, which its plugin opens in DuckDB's worker before the engine's `registerFile`, then `dropFile`), read by the page through its own handle, so the bytes never cross the bridge; or, where a window has no storage, to DuckDB's own file system and out through `readFile`. A seventh call changes the engine's rule, in the engine's files, before it's built.
3. **Query per viewport.** The table fetches only the visible rows plus a buffer. The app never loads the whole result into memory.
4. **Scope grows through `PLAN.md`.** What Tycho builds next is what `PLAN.md` holds: its roadmap in order, each numbered heading opened as a milestone and "Between milestones" taken a session at a time, and the table's features as each is ready ("Waiting on"). Anything it doesn't hold goes into `PLAN.md`'s roadmap first, and a part marked *proposed* in the research is reviewed when its item opens. If one seems necessary mid-milestone, stop and ask.

## Where the detail is

Each folder's architecture, gotchas, and commands are in its own `CLAUDE.md`, which Claude Code loads when a file in that folder is read. Read the folder's file before changing anything in it, and put a new fact in the file of the folder it's about: a fact stated in two of them drifts.

| Folder | What it is | Its file |
|---|---|---|
| `crate/` | The app: the workbench, the engine's events and Tycho's calls to it, a view's rows over the engine's source, the theme, files, CSV, keys, errors and limits, and what a change anywhere in the crate keeps | `crate/CLAUDE.md` |
| `xlsx/` | The reader and writer of an `.xlsx`: a crate of its own, built to a wasm of its own that only a workbook fetches | `.claude/rules/tycho/xlsx.md` |
| `web/` | The Vite host and the page's frame (React, prerendered): the host, Tycho's plugins of the engine (what runs in DuckDB's worker, the lanes, the calls), the store, the canvas's slot, keys and focus, the token file | `web/CLAUDE.md` |
| `worker/` | Hosting: the Worker, R2 (DuckDB's wasm), the deploy | `worker/CLAUDE.md` |
| `data/` | The sample's build (GCAT), and the test files built from the observatory's asteroid sample | `data/CLAUDE.md` |
| `mutants/` | Mutation testing: every mutant of a change in one build; when it runs, and which gaps must be answered | `mutants/CLAUDE.md` |
| `perf/` | The checks every change meets (the wasm's size, smoke, the lockdown, the engine end to end), the check by hand on the 1 GB file, the probes the crate publishes, every check's command; `results/`, version 1's measurements, as history | `perf/CLAUDE.md` |

Each feature's crate, page, and checks are one rule in `.claude/rules/tycho/`, which loads when a file its `paths:` name is read (its module, its component in `web/src/frame/`, its check in `perf/`):

| Rule | The feature |
|---|---|
| `frame.md` | The frame's seam: what the workbench publishes, the page's calls, a row's values |
| `table.md` | The table's source: `Rows`, paging, a land; what a sort draws while its copy builds |
| `controller.md` | The controller and the view state; its check |
| `opening.md` | A file's open: the state machine, its contract with the workbench, what the open file keeps of it |
| `rows.md` | A view's rows: the state machine, its contract with the workbench, the model test |
| `recovery.md` | When DuckDB stops under an open file: the recovery's machine, "Restart DuckDB", their check |
| `command.md` | The command bar, the log, jump; the bar, the log, and the kept answer on the page; their check |
| `instructions.md` | What an assistant or an agent reads: the instructions, the capability schema, the context and its presses, the two files served; their check |
| `find-filter.md` | Find; the toolbar and find's bar; the check of sort, filter, and find |
| `menus.md` | The menus and the row view; the check of the menus, the column list, the popover, and the row view |
| `nested.md` | A nested value, from any file: its column's kind, its text in a page, the value read whole, the Row tab's tree; their checks |
| `profile.md` | The profile, a nested column's with it, the catalog's questions, the panel's words, the column list; their checks |
| `grouping.md` | Grouping, the pivot, and the group editor; the check of views, grouping, and the pivot end to end |
| `views.md` | Views, the views list, the notice; their checks |
| `kept.md` | Kept views and the link: the written form, the store, two tabs merged, the address's view, the page's settings; the first screen's kept files and link block; their check |
| `holds.md` | What DuckDB holds, the Engine tab; the checks of sizes and memory |
| `tasks.md` | The task queue, each build's admission, the task component |
| `build-checks.md` | The checks by hand of builds: peaks, sorts in several views, interplay, what a build leaves behind |
| `selection.md` | The selection's summary and density; their checks |
| `read.md` | How a CSV is read: the sniffer's choices, the corrections, the opening's lines, the guard against zeros, the refusals; their checks |
| `jsonl.md` | A JSON Lines file: the file told, its reading, its late and widened columns, a read again, its facts; their checks |
| `xlsx.md` | A workbook: the module that reads one and its worker, its cells' kinds, its load, what its opening says, its corrections, its sheets and the views each keeps; their checks |
| `export.md` | Export and the view as SQL: the `COPY`, a workbook written of a streamed query, the name, the estimates, the room, the copied SQL, Share's menu; their checks |
| `remote.md` | A file from a URL: the switch and the page's two states, the address, its words, the open, every figure of what a read fetches; their checks |
| `trust.md` | Trust: the connection policy and the headers beside it, the Connections section and its doors, the offline line; their checks |

A new folder whose detail only its own work needs gets its own `CLAUDE.md` and a row here; a new feature, a rule here, its `paths:` naming its module, its component, and its check.

## When something outside a folder changes it

Rules whose cause is elsewhere, so no folder's file would be read in time:

- **A change to a probe in `crate/`** (a `globalThis.__tycho*` value, a `tycho:*` mark, a `?bench`/`?perf`/`?cells`/`?selftest` behavior) or to an id or `data-action` the checks press in `web/src/frame/` changes the checks that read it: grep `perf/` for its name first (`perf/CLAUDE.md`, "The probes").
- **A change to what the frame shows** goes on both sides: `crate/src/frame.rs`'s `FrameView` and `web/src/frame/state.ts`'s `FrameState` spell the same fields, and the page's calls are `frame.rs`'s `#[wasm_bindgen]` functions and `core.ts`'s `App`. The fixture test holds them together (`.claude/rules/tycho/frame.md`): write it again, then `just tycho lint`.

## Layout

```
apps/tycho/
  crate/            # Rust, package `tycho` (crate/CLAUDE.md)
  xlsx/             # Rust, package `tycho-xlsx`: what reads and writes an `.xlsx`, a wasm of its own (.claude/rules/tycho/xlsx.md)
  mutants/          # Rust, package `tycho-mutants`: mutation testing, by hand, in no build (mutants/CLAUDE.md)
  web/              # the Vite host (web/CLAUDE.md)
  worker/           # the Cloudflare Worker (worker/CLAUDE.md)
  data/             # the sample's build (gcat.ts), the test files, and their MANIFEST.json (data/CLAUDE.md)
  perf/             # the wasm's size gate, the browser checks, budgets.json, baseline.json, results/ (history) (perf/CLAUDE.md)
  docs/             # DECISIONS.md (by area), decisions-archive.md (the superseded ones), LESSONS.md (surprises, per milestone), milestones.md (finished specs), data.md, hosting.md, personas.md (who Tycho is for and what each needs); private/ is gitignored
  README.md         # for visitors: what it does, canvas tradeoffs, file size limits, how to run it
  CLAUDE.md         # this file: context and rules
  PLAN.md           # what's next: status, the active milestone, the roadmap, open questions
  justfile          # loaded from the root as the `tycho` module
```

## Commands

One line each; each recipe's line is in its folder's `CLAUDE.md` (in brackets), what it covers and its flags in its script's header and the justfile.

```
just tycho data | data-deps | drop-files | nested-files | jsonl-files | messy-files | values-check | group-check | summary-check | read-check | jsonl-check | xlsx-files | xlsx-full-files | xlsx-check | xlsx-write-check | nested-check | export-check | figure-check   # the sample, data/'s native DuckDB, the test files, the nested test files, the large JSON Lines test files, the messy file, what the app does with its values, a grouping's counts, the selection's summary, how a CSV is read, how a JSON Lines file is read, the test workbooks, the large ones, how a workbook is read, what a saved one's cells hold, a nested column's profile and values, an export, and a remote read's figures, on native DuckDB (data)
just tycho extensions                                   # the DuckDB extensions the engine pins, then Tycho's own (JSON), into web/public/duckdb-ext/ (web)
just tycho mutants [--since <commit> | --files … | --all] | mutants-check   # the mutants of what changed, each run by the tests that reach it; its own test (mutants)
just tycho worker-check | deploy                        # the Worker's checks, the deploy (worker)
just tycho checks [names] | checks-control | smoke [url] | lockdown [url] | engine [url] | recovery [url] | heap [url] | view [url] | command [url] | context [url] | policy [flags] | trust [flags] | table [url] | filter [url] | profile [url] | views [url] | kept [url] | group [url] | memory [url] | parked [url] | sizes [url] | peaks [url] | spill [url] | groupings [url] | limits [url] | pivots [url] | totals [url] | summary [url] | read-options [url] | jsonl [url] | xlsx [url] | nested [url] | jsonl-read [url] | nested-text [url] | nested-tree [url] | jsonl-limits [url] | export-routes [url] | remote-hosts [url] | remote-cost [url] | view-sizes [url] | storage [url] | remote [url] | export [url] | read [url] | selection [url] | sorts [url] | builds [url] | interplay [url] | messy [url] | sweep [url] | home-paths | deps-control | waits-control | models [count] [first]   # the browser checks several at once and the runner's control, then each check (perf; each feature's check in its rule, .claude/rules/tycho/)
```

```
just setup              # npm ci for every app host, from the lockfile alone (run once)
just tycho dev          # build wasm (debug) + Vite dev server with COOP/COEP (http://localhost:5173), the frame prerendered on each request
just tycho build        # release wasm (+ wasm-opt), Vite build, report asset sizes and the page's weight before first paint (ungated)
just tycho preview      # serve the release build (web/dist) with the same headers
just tycho wasm [debug|release]   # cargo build + wasm-bindgen into web/pkg/ (+ wasm-opt for release)
just tycho check        # lint + release build + the dependencies' advisories (fetched) + no home-directory path in the shipped wasm + the wasm's size (brotli ≤ baseline +15% unless noted in perf/budget-notes.md)
just tycho lint         # the dependencies pinned (offline), cargo fmt --check, clippy on wasm32 and native with -D warnings, tsc, and `check-terms` (fails on a milestone ID outside the history files), the page's rules (`web/scripts/page-rules.ts`), every timer in `perf/` tagged (`perf/wait-rules.ts`), and each `CLAUDE.md`'s and rule's word count (a report, never a failure)
```

The perf panel ("Observation panel": load waterfall, frame interval and work per frame, memory, bytes read, rows/s, cache hits, pages) is on with `?perf` in the URL; toggle it with Cmd/Ctrl+Shift+P, anywhere on the page. (Firefox on macOS keeps Cmd+Shift+P for a private window; use Ctrl+Shift+P or `?perf` there.)

`web/pkg/` is generated by `just tycho wasm` (gitignored). After changing Rust, rerun `just tycho dev` (or `just tycho wasm` while Vite keeps running) and reload the page.
