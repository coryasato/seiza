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
- [`../../docs/research/tycho-excel.md`](../../docs/research/tycho-excel.md): a workbook read by DuckDB's extension and by a reader in Rust, tried, and what each costs to load; its export and a full sheet come next.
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
| M45 | DuckDB's memory: how much a file and its views may hold, the spill, and "Show all rows" | Done 2026-12-28 to 2026-12-29; deployed with Excel files |
| M46 | Excel files, read and exported | Open since 2026-12-30 ("Active milestone"); Part A's first session done |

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

### M46: Excel files, read and exported

Opened 2026-12-30, from the roadmap's head (called "Messy inputs" until 2026-12-26). Planned in six parts, about nine sessions: tried (two), decided, the open as one machine (two), the reading (two), the export, and the check with the close and the deploy. Parts C to F are finished at B4, from what A finds and the owner picks: until then their checks are the least each must hold.

**What it is:** an `.xlsx` dropped as any file is, its sheet and its header row chosen, every feature working on it as on a CSV but for what B1 decides of its corrections, and any view saved as an `.xlsx`. Whatever it needs of DuckDB is Tycho's own (a pin, a lockdown step, a plugin), never the engine's core. For the spreadsheet professional (`docs/personas.md`; `docs/DECISIONS.md`, "Scope", 2026-12-19), whose file is small and whose team expects a workbook back. The saved one is plain and new: values on one sheet, 1,048,576 rows at most with the header, no formatting, formulas, or other sheets carried, which the Share menu says.

**It ships with DuckDB's memory** (M45, closed 2026-12-29 and not deployed: `docs/DECISIONS.md`, 2026-12-29, "DuckDB's memory ships with Excel files…"). Production stays on the build of 2026-12-28 until F4, so one deploy carries both.

**Not in it:**
- **A workbook from a URL.** A URL is Parquet only, as decided (the research, "Opening a file"), though DuckDB can read a workbook by one. Its refusal stays with new words: today's send the visitor to save a CSV (`remote.rs`, `Refused::Spreadsheet`), and a downloaded workbook will open as it is.
- **Two sheets open together, or joined,** proposed: "More than one file"'s. What is built here mustn't stand in its way.
- **Carrying a workbook's formatting, formulas, or other sheets:** not at first, and not ruled out (2026-12-19). **No cell is edited** until the owner asks or a planning session adds it to a persona's needs (`docs/DECISIONS.md`, "Scope", 2026-12-30).
- **`.xls`, `.xlsb`, `.ods`, and a compressed workbook** (`.xlsx.gz`), proposed: refused as today. DuckDB's reader takes no `.xls`; which endings are opened, `.xlsm` among them, is a form of B1's.
- **Other encodings of a CSV:** "Files refused today".

**What is known already,** so it isn't tried again:
- **DuckDB's Excel extension runs here** (2026-12-27, on 1.4.3 and 2.0.1, in three browsers; `docs/research/duckdb-upgrade.md`, "Extensions, and Excel"). It loads before the lock, reads text, numbers, and dates with their types, reads a sheet by its name, and writes a workbook. For 2.0.1 it is 652 KiB, 152 as brotli 11, against JSON's 159 (read 2026-12-30; that note's 168 and 179 are brotli 9, and 1.4.3's were 141 and 123 at 11).
- **A workbook it writes to DuckDB's own file system has a stray first byte.** Written through a file handle with `USE_TMP_FILE false`, as every export with storage is, it was clean in Chromium and Firefox. Not tried: Safari, and any of them opened in Excel itself.
- **What loading an extension costs** (JSON's, 2026-12-20; `docs/research/tycho-jsonl.md`, "The reader"). Before the lock, for every visitor: 40 to 50 ms of the start and its fetch after first paint, and one that fails to load fails the lock, so every start rests on it. A second `LOAD` on the same worker after one that failed succeeds, so Retry needs no new worker. DuckDB started again for one file: 0.6 to 1.4 s, the open file lost, and a network needed. Excel's weighs about the same, but fewer visitors need it.

**What DuckDB documents of its reader and writer** (its Excel page for 2.0, read 2026-12-30; only the lost digits tried, on native 2.0.1). Each of these would show or save a wrong value with nothing said, which is what Tycho is chosen over a spreadsheet to avoid:
- **It stops at the first empty row** unless told not to (`stop_at_empty`), so the rows under a blank line would be missing.
- **A column's type is its first data row's.** An empty cell there makes the column a number, and a text further down is then an error, or NULL with `ignore_errors`.
- **The writer makes every number a double,** so a whole number past 2⁵³ or a long decimal loses digits (12345678901234567890 came back as 12345678901234567000); a zoned time becomes UTC.
- **No function lists a workbook's sheets.** The names are in the zip's `xl/workbook.xml`.

#### Part A: tried (two sessions: A1 to A4, the owner beside for A1's lines, then A5 to A7)

No app code changes. What a case needs changed goes in a scratch build in the session's own folder, or through a script's own proxy, as JSON's trials did (`perf/json-extension.ts`). Chromium, Firefox, and WebKit unless a check says otherwise.

- [x] **A1. What the two ways are judged by, fixed with the owner before a result is read,** and the workbooks they are judged on.
  - **The lines, the owner's, fixed 2026-12-30 before a workbook was read.** Reading and writing are scored apart; then the pair picked is priced against one way for both.
    1. **No wrong value with nothing said.** Right is the value the cell stores, with the kind its format gives it: a date read as a number is wrong. A way that shows or saves a wrong one is out, unless Tycho can catch the case and say it. An error cell, a formula with no saved result, or a row dropped, each unsaid, is wrong. A number shown `00000` should become text with its zeros, as a CSV's do; each way is marked *shows them*, *can say they're lost*, or *can't tell*. Percent, currency, and rounding are display alone: not wrong, not announced.
    2. **What a visitor who opens no workbook pays:** at most 200 KiB as brotli after first paint, at most 100 ms more of the start in the slowest browser, and **no start that can fail on it**; the last without a change to the engine's core.
    3. **The open file is lost only once the workbook is open,** as a new file replaces it today. A failed restart or a failed workbook brings it back: its views, its log, and a remote file's grant, by the recovery that exists; a failed workbook isn't a stop of DuckDB. Before any restart or swap, the extension is fetched, the container checked (a password, damage, not a workbook), and the sheets listed, so a failure there touches nothing. A second worker beside the first is tried too: Excel loaded in it, locked, the workbook opened there, swapped in only on success.
    4. **Between two that pass:** right beats warned, over the common cases below; then the less code kept in Tycho, counting all a way needs (its load, its hosting, a second worker or a restart, the bumps' checks, the handoff to DuckDB, its wrong cases caught); then the fewer bytes for the visitor who opens a workbook.
    5. **A floor, not a tie-breaker:** a full sheet (1,048,576 rows by 10 columns of mixed values) has its last row within 30 s, and at most 2 GiB more of the tab's memory at its peak, in the slowest of three browsers.
  - **The common cases,** listed before the trial so its results can't choose them: (1) dates and date-times keep their kind; (2) a zip code kept as text keeps its zeros; (3) a number shown `00000` shows them; (4) rows after a blank row are kept; (5) a column of numbers, or of dates, with text far down keeps both, the dates as dates and never as serial numbers; (6) a column whose first cells are empty gets its type; (7) a formula shows its saved result; (8) an error cell is told from an empty one; (9) title lines above the header can be passed over; (10) the sheets are listed, and one but the first opened. **4 and 10 must be right: a warning doesn't pass them.** Tested and not scored, though not noticing it fails a way: a whole column of formulas with no saved result, as a report script writes. Hidden rows and columns, and merged cells: whether each way can detect them, and if not, what it would take Tycho to read that itself.
  - **The workbooks,** in `data/fixtures-src/xlsx/`, built by a script with made-up data, each with its expected cells written by hand: several sheets, one hidden and one empty; title lines above the header; a blank row and a blank column in the middle; a column of mixed types, and one whose first cells are empty; dates and times, the 1904 system among them; a zip code kept as text, and one kept as a number shown `00000`; percents and currencies; merged cells; formulas with a kept value and without one; error cells (`#N/A`); hidden rows; 20-digit numbers; a chart sheet; a password; a file cut short. With them, a few saved by Excel itself, by LibreOffice, and by Google Sheets, since each writes the format its own way. *The owner's Excel is the Mac app without a subscription, which opens a file and saves none (2026-12-30): theirs are Google Sheets' and Numbers', LibreOffice is driven by script, and Excel's own are public test files that say Excel saved them.*
  - *Done 2026-12-30: the lines; 32 workbooks by a script; a password, an `.xls`, and three saved again by each of LibreOffice, Google Sheets, and Numbers; Excel's own are 47 public files, compared and not kept.*
- [x] **A2. DuckDB's extension reads each,** under the lock: what each case answers with the defaults, and with `all_varchar`, `stop_at_empty = false`, `empty_as_varchar`, a `range`, and `header` set. The question to settle is whether a sheet read as text, whole, then typed over all its rows, gives the right cells. A CSV's types are DuckDB's sniffer's, which reads a file and not a table, so what would type a sheet's text is to be found too (its cells written out for the sniffer, or a cast tried over the whole column). With it: what a date and a number shown `00000` are as text, and whether an error cell or an empty formula can be told from an empty one. How the sheets are listed without a zip reader of ours, or what one costs. *Done 2026-12-30 ([`docs/research/tycho-excel.md`](../../docs/research/tycho-excel.md)): **out as the reader, by the first line.** A whole sheet read as text gives a date as its serial number, and no answer of the extension's says a cell's kind or format, so what is wrong can't be caught without reading the XML ourselves: a `d-mmm` date reads as 46027, 120.50 in Swiss francs as 12:00:00, a 1904 date four years early, a formula with no result as empty. Its error names five sheets at most. The same in native and three browsers.*
- [x] **A3. A reader in Rust** (`calamine`, 0.41 on 2026-12-30) over the same workbooks, as a wasm module of its own loaded when a workbook is dropped or exported: what each case answers, how its rows reach DuckDB, its bytes as brotli, and the memory it holds. Its dependencies are read against `deny.toml`. *Done 2026-12-30: **every cell of 43 workbooks right but one,** in three browsers and native, and of 47 that Excel saved, on native. The one: a formula's empty text as Numbers saves it is taken for no saved result, a warning too many. 175 KiB as brotli, loaded for a workbook alone; 100,000 rows in 1.6 s and 18 MiB; its rows reach DuckDB as CSV with their types said; some 250 lines of Tycho's own; `deny.toml` passes. In a worker of its own it needs one more Trusted Types name in the policy; inside DuckDB's worker, as a plugin's fragment, none.*
- [x] **A4. How the extension loads,** three ways, each priced on 2.0.1 where JSON's figures don't already say: before the lock for every visitor; DuckDB started again with it as a workbook is dropped; and a setting of the visitor's, which needs the settings panel of "The first screen, drawn again" and so couldn't be built here. For the second, designed with "More than one file" in mind: what happens to an open file, to its views and its exports, and with no network; and how it meets the recovery's machine, where a restart is a stop, a start gone silent, and what a remote file's reads were allowed. For the first, two things: the extensions fetched side by side (the engine's `PLAN.md`, "A faster start"), and whether a failed Excel load can leave the engine ready without it. The second was kept out for JSON, since a step allowed to fail is a slot in the core every app would build (`docs/DECISIONS.md`, "The engine's plugins", 2026-12-20), so it is taken only if it needs no change there. *Done 2026-12-30: before the lock, 17 to 65 ms on a near server and 130 to 140 at 100 ms away, and an extension that never answers hangs the start; fetched ahead with a limit, no start fails on it, with no change to the core, and in Chromium and Firefox (not WebKit) all three extensions then cost less than today's two. A restart under a 1 GB file costs it 27 to 38 s; a second engine beside it 110 MiB and 0.6 to 1.9 s, the first untouched, the swap itself not tried. None of it is needed by the Rust reader; it is for the writer's choice.*
- [ ] **A5. A view written, both ways:** `COPY … (FORMAT xlsx)` through the storage's file and out of DuckDB's memory with its first byte cut, and `rust_xlsxwriter` (0.107). Every type Tycho shows, against the values by hand: a 20-digit number, a decimal past 15 digits, a date before 1900, a time to the microsecond, a zoned time, NULL beside `""`, infinities, a text past a cell's 32,767 characters, characters XML can't hold, a text starting `=`, a nested value, more columns than a sheet's 16,384. The rows cap at the header plus 1,048,575. Its seconds, its peak, and whether an estimate of its size is possible before it's written. **The results opened in Excel, LibreOffice, Google Sheets, and Numbers,** Excel's by the owner, with no repair offered. *Excel for Mac without a subscription does for this: it opened `types.xlsx` (2026-12-30). It can only look, so nothing is saved from it. AppleScript reads its cells, each as stored and as shown, so they can be compared by script; a repair offered is for the owner's eye.*
- [ ] **A6. A large workbook:** a full sheet (1,048,576 rows by 10 and by 50 columns), and one mostly of shared strings: seconds to its first rows and to its last, the heap, the tab's whole memory, whether it is one statement or can be read in ranges as a CSV is in chunks, so that rows show early and Stop keeps them, and the page's longest pause. What size is refused before it's read is proposed from it, on the size inside the zip and not only the file's.
- [ ] **A7. The note,** `docs/research/tycho-excel.md` at the repo root: A1's lines, what each case answered each way, every figure, and what each answer comes to under them. `docs/LESSONS.md`'s entry, and `perf/CLAUDE.md` and `data/CLAUDE.md` for the scripts and the workbooks.

#### Part B: decided (one session, the owner beside: B1 to B4)

- [ ] **B1. The owner's forms,** one at a time, each with A's evidence and a recommendation:
  1. the reader and the writer: the extension, Rust, or one of each; and if the extension, when it loads;
  2. which sheet opens first, and how another is chosen: before the open, or after it from the file's menu, as a new delimiter opens a CSV anew;
  3. how the header row is found, what is said when lines above it are passed over, and how it is corrected;
  4. what is said of what isn't shown as Excel shows it: hidden rows, merged cells, formulas with no kept value, errors, blank rows;
  5. a column of mixed types, a number shown with its zeros, and which of a CSV's corrections (`read`) a workbook takes;
  6. what the export does with a value a cell can't hold (long numbers, long texts, old dates): text, a refusal, or a line that says so;
  7. the sizes refused, each way, and whether a load can be stopped;
  8. which files are taken: `.xlsm`, a workbook named `.csv`, and `.xls` and the others if the Rust reader is picked;
  9. a sheet or a header row changed while views are kept, an export runs, or `undo` follows; and a kept view or a link made on another sheet of the open workbook. A kept file is matched by its name, so a workbook's sheets would share one entry; over an open CSV a link's corrections aren't taken, and that is said.
- [ ] **B2. Drawn on the design canvas:** the first screen's row and refusals, the opening, the sheet and the header row chosen, the file's facts, Share's item, the export's lines, and each at a phone. The first screen changes in its words alone: its layout is "The first screen, drawn again"'s. The canvas's page is new or "Reading a CSV"'s, whichever the boards need.
- [ ] **B3. Each is a decision** in `docs/DECISIONS.md`, with what was dropped and why; A1's lines among them; the research's "A CSV read wrongly" (its last bullet still says no `.xlsx` is exported) and the 2026-11-27 refusal of a spreadsheet's file marked where they are replaced.
- [ ] **B4. Parts C to F finished here,** a session's checks each, and read again in a fresh session (`cross-check`) before C is built.

#### Part C: the open as one machine (two sessions: C1 and C2, then C3 and C4)

Asked by the owner 2026-12-12 for after the release, and placed here since a sheet and a header row chosen are one more branch of the open. Read against the code 2026-12-30: the flow is `Load::Opening`, `sniffing`, `held`, `remote`, `opens`, `origin`, and the recovery's kept file, as first listed, and what that list doesn't name: `probing`, `held_by`, `footer_wait`, `ask`, `over`, `file_open`, and `parquet_source`, with a link's view waiting on its file (`linking.rs`) and the kept views brought back after it (`keeping.rs`) as what an open tells. `remote` is still kept right by hand: `open_from` takes it before `replace_for` clears it, and puts it back in two places. No behavior changes here; the Excel branch is D's.

- [ ] **C1. The machine, pure,** in a module of its own as the export's is: *proposed* `Idle`, `Sniffing`, `Held`, `Registering`, `Reading`, then `Open`, `Refused`, or `Failed`, with the CSV's and the JSONL file's branch, an address's probe over a file still shown, and a footer's ask. It hears events and answers with a closed list of effects. What B1 picked is in its shape from the start: a DuckDB started again for a file, if that is the way, is a state of it.
- [ ] **C2. Its cases and its model test,** random sequences over a fake engine and a fake host. The rows' model's engine (`rows/model/recovering.rs`) is private to its tests and knows no sniff and no registration of a new file, so it is shared or a smaller one written. The host answers, refuses, never answers, or answers then stalls. It holds: an open's number given once; one deadline an open; every registered name dropped or owned; an address kept with its own file and never another's; a choice replaced leaves nothing of itself. It joins `just tycho models`, which the nightly run calls.
- [ ] **C3. The workbench carries out its effects and decides nothing of an open,** the fields that are an open's alone gone from it; what the open file keeps (a remote one's address, which some twenty places read) is the file's, handed over once as it opens. A new way a file opens is an event there, never a branch in the workbench: a rule in `.claude/rules/tycho/` says so, with its row in `CLAUDE.md`.
- [ ] **C4. Nothing a visitor sees changed:** `just tycho check`, the crate's native tests, and `just tycho models`; `smoke`, `engine` (a file held across Retry), `read`, `jsonl`, `remote`, `recovery`, `kept`, `export` (an open held behind "Stop it?"), `lockdown`, and `trust` in three browsers, by `--browsers` where a check's default is Chromium. After the code review, the diff's mutants counted.

#### Part D: the reading (two sessions, split at B4)

- [ ] **D1. A workbook told and opened** by the dialog, a drop, a kept view's file, and a link's, whatever its name's case; a workbook named `.csv` as B1 has it; one chosen before the lock held as any file is (`Held` knows two kinds). What can't be opened says what to do: a password, an old `.xls`, no sheet with a cell, a zip that isn't a workbook, one cut short.
- [ ] **D2. Every cell right or said to be otherwise:** A1's workbooks through the app against their cells by hand, in three browsers and by a native check. The cells by hand are what both are held to, never DuckDB's own reading of the workbook. No row under a blank line lost, no value NULL because its type didn't fit.
- [ ] **D3. The sheet and the header row** shown in the file's facts and changed as B1 has it; both in the view state's source, so a kept view and a link read the workbook the same way. **The written form's version goes up,** `VERSION` with `ENTRY_VERSION` (`written.rs`): at today's, a build that doesn't know the kind says such a link "may have been cut short", and drops a kept workbook's views as unreadable. Whether only a workbook's views carry the new version, so an older tab still reads a CSV's, is settled here. `written/tests.rs` has its case, and `written/model.rs` runs.
- [ ] **D4. Every path that names a file's kind takes the new one:** the recovery's read again (`Handle`, `ReadAs`), "Copy as SQL", the context and `/llms.txt`, the bar and its completion, the Engine tab, the tasks, the kept file's and the link's words (`written/entry.rs`, `keep.rs`, `link.rs`), the file dialog's `accept` (`core.ts`), and the first screen's words. **Three take what they don't know for Parquet,** so the compiler won't name them: the size limit's format and the open's route after the sniff (`workbench.rs`), and `read`'s refusal (`command/plan.rs`). The tests and checks that hold a workbook as refused are turned around or kept by B1: `files.rs`, `remote/tests.rs`, `perf/read.ts`.
- [ ] **D5. If the extension is served:** its pin in Tycho's `web/duckdb-extensions.json`, served by Tycho since the policy allows no other host, its load where B1 put it with its failure's words, and the words that count two extensions: the Connections section's line (`trust.rs`), the restart's (`recovery/words.rs`), and `README.md`'s. The two tests that use it as an extension that isn't there take another: `worker/test/index.test.ts`'s missing path, and `perf/lockdown.ts`'s `LOAD excel` and `INSTALL excel`. *If it is a module of Tycho's own:* it is fetched after first paint, from Tycho's origin, and the policy's text is unchanged or the change is a decision.
- [ ] **D6. The first frame waits on none of it** (`smoke`), and the wasm's size is under its gate, its added bytes in the part's evidence.
- [ ] **D7. It holds,** in three browsers: `read`, `jsonl`, `recovery`, `kept`, `context`, `command`, `export`, `remote`, and `messy`, with `read-check`, `export-check`, and `values-check`; and `lockdown`, `engine`, and `trust` if an extension loads. After the code review, the diff's mutants counted.

#### Part E: the export (one session)

- [ ] **E1. A fourth format beside CSV, Parquet, and JSONL:** `export xlsx` in the grammar, the panel, and Share, through the export's one machine; the capability schema, `/llms.txt`, and the frame's fixture written again with it. The tests that hold it as an error (`command/mod.rs`, `instructions/tests.rs`) turned around; completion, the format offered where another doesn't fit (`smallest_other`), and the save dialog's endings (`export.ts`, `perf/export.ts`) know it.
- [ ] **E2. The file is what the view shows,** its columns under their headers, in its order. Each saved file's cells, as its XML holds them, are held to the view's rows (`export-check`, `export`): read back through DuckDB's reader, a number past 2⁵³ would be rounded on both sides and look right. What a cell can't hold is what B1 decided and is counted and said, as a JSONL file's texts are.
- [ ] **E3. Its limits said before the write:** more rows than a sheet holds, more columns, the room, and a window with no storage, where the file is clean of the stray byte. Where A5 finds no estimate of its size, what the room is judged by is said. Share says it is a plain new workbook.
- [ ] **E4. Its peak has an estimate** (`peak::Build::Export`), held by `just tycho peaks --estimate` with an `.xlsx` case of its own and how it is judged written there; Stop, DuckDB's stop, and a view closed end it as they do the others.
- [ ] **E5. It holds,** in three browsers: `export`, `command`, `context`, and `lockdown`, with `export-check`, `export-routes`, and `just tycho models`; a private window and the file in Excel by hand. After the code review, the diff's mutants counted.

#### Part F: the check, the docs, the close, and the deploy (one session, the owner beside: F1 to F4)

- [ ] **F1. The round trip through the page** in three browsers: a workbook opened, a sheet chosen, filtered, grouped, and saved as an `.xlsx`, that file opened in Tycho again and, by the owner, in Excel. The checks a change to the open and the export meets pass on the final build: `check`, `worker-check`, `models`, the native checks, `sweep`, `read`, `jsonl`, `messy`, `export`, `kept` (not beside `export` in WebKit), `recovery`, `remote`, `command`, `context`, `engine`, `smoke`, `lockdown`, and `trust`.
- [ ] **F2. The docs true:** `README.md` (what it opens and saves, a section of a workbook's limits), a rule in `.claude/rules/tycho/` with its row in `CLAUDE.md`, `docs/personas.md`'s needs met, and the canvas's built notes.
- [ ] **F3. If the engine's core changed:** `just duckdb check`, and `just observatory bytes` with its drift note. Neither is expected.
- [ ] **F4. The close,** by "Closing a milestone", then **the deploy, on the owner's word,** carrying DuckDB's memory with it: `just tycho deploy`, its checks against production, a workbook opened and saved there, and M45's limits seen there (a CSV past the old 1.5 GiB). The engine's `PLAN.md` ("What happens next") loses its first row; the observatory's and Kirkwood's catch-up is next.

---

## Roadmap

Each links to its section of [the research](../../docs/research/tycho-workbench.md), which holds the reasoning and what's marked decided, proposed, or open; a proposed part is checked and reviewed when its item is opened, before it's built.

### The order

Set with the owner, 2026-12-26 (`docs/DECISIONS.md`, "Scope"), and theirs to change. Each numbered heading is a milestone, or a few where it says so; its items keep the names other files know them by.

| | Milestone | Why it's there |
|---|---|---|
| 1 | Excel files, read and exported (M46, "Active milestone") | The spreadsheet professional can't arrive without it |
| — | The observatory's and Kirkwood's catch-up | Theirs (each `PLAN.md`, "Catching up"); they waited while Tycho was rebuilt |
| 2 | The first screen, drawn again | It then names every kind of file, Excel's among them |
| 3 | Finding a column, and picking a date | Everyday slowness the sweep by hand found |
| 4 | Recipes | The spreadsheet professional's monthly job |
| 5 | Charts | The quick checker's "a chart of the answer" |
| 6 | A shorter link | After the milestones that add to what a link holds |
| 7 | More than one file | Joins, lookups, and two files compared |
| 8–13 | Files refused today; the rows; the rest of grouping; SQL; offline and trust; assistants | In this order until one is asked for |

### 1. Excel files, read and exported

M46 since 2026-12-30 ("Active milestone"), and "The open as one machine" with it, its Part C.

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
- **A column's values replaced by a rule,** a step of the view: `NY` read as `New York` in `city`, in every row that has it. The owner's wish, 2026-12-30, in place of editing cells (`docs/DECISIONS.md`, "Scope", 2026-12-30): it undoes, rides in a link, and runs on next month's file, which a cell typed over can't. Put here since a recipe is where it pays most; the owner may move it. Open: whole values alone or a part of a text, several replacements in one step, what a sort, a filter, and a grouping made before it do, how the column says its values aren't the file's, and whether it is the first of the computed columns ("Checked SQL expressions") or a step of its own. A design session first.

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
