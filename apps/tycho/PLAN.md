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
| Next | Excel files, read and exported | Waits on the DuckDB upgrade's answer ("Active milestone") |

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

None of Tycho's. The repo's is the engine's M1, the DuckDB upgrade's research ([`engines/duckdb/PLAN.md`](../../engines/duckdb/PLAN.md)); then the upgrade itself if that decides to take it, Tycho's part below; then "Excel files, read and exported" opens here. The observatory and Kirkwood catch up when it closes, before "The first screen, drawn again".

---

## The DuckDB upgrade

What it asks of Tycho if the engine's M1 decides to take it; its checks are made exact then. If it waits, nothing here is run, and M1's close says what becomes of the two open questions that wait for it. How each is done: `.claude/rules/toolchain.md`, the bullets on a DuckDB-Wasm bump.

- [ ] **The pins that move with it:** the JSON extension's, by platform (`web/duckdb-extensions.json`: `wasm_mvp` has no 2.0.1 build), and native DuckDB in `data/` (`@duckdb/node-api`), so the native checks stay on the engine's generation of DuckDB. 2.0 refuses the `x -> …` lambdas in `data/export-check.ts`, `jsonl_files.ts`, `nested-check.ts`, and `nested_files.ts`, and in `perf/nested-tree.ts`, `read-options.ts`, and `nested.ts`: write `lambda x: …`.
- [ ] **A period's grouping stays a date:** from DuckDB 1.5 on, `date_trunc` of a date or a timestamp, to a day or longer, answers a `TIMESTAMP`, and `Period::sql` (`crate/src/group.rs`) counts on a `DATE`, with no error to say so. `CAST(… AS DATE)` around it is right on 1.4.3 too, so it can go in ahead of the upgrade, with the SQL its tests expect. The checks that spell a period themselves get the same cast: `data/group-check.ts`, `data/messy-check.ts`, `perf/pivots.ts`.
- [ ] **The bundle Tycho loads,** decided at M1: if it is a threaded one, its extra worker file, the connection policy that must let it start, and its memory.
- [ ] **The plugins of DuckDB's worker,** the open past 2 GiB first: kept or removed, by `just tycho heap`. `storage` is tried by the export's check, with DuckDB's own private file system disabled.
- [ ] **The lockdown and the connection policy,** in three browsers (`just tycho lockdown`, `policy`, `trust`), the spill outside the heap among what they read.
- [ ] **A remote read's figures** measured again before one is trusted, remote files from a host that checks `If-Match`, and the wide file's first rows (`just tycho remote-cost --files footer --net local --only open`).
- [ ] **Tables compressed when they were:** the 2.0 builds compress a `(COMPRESS)` table only at a `CHECKPOINT`, not as it's made (58 MiB for 3 until then; tried 2026-12-27). Tycho checkpoints after each view's build, every JSON Lines chunk, and every fourth CSV chunk, so what's held between them grows, and a CSV's last chunks, up to three, may stay uncompressed (read `csv.rs` for a checkpoint at the load's end); a checkpoint refused three times leaves its table so until the next. Either `checkpoint_threshold` set low before the lock, which brings the old way back, or the checkpoints looked at again. Before the next check, which it moves.
- [ ] **What the memory lines rest on** measured again (`just tycho peaks`, `sizes`), with the spill on whether `sql::MEMORY_SQL` counts what is spilled, and whether `chunked.rs`'s `out_of_memory` knows the cap's words inside a commit's error ("failed to offload data block"; on its own it's an "Out of Memory Error", which it does), then the two open questions, "DuckDB's memory budget" and "'Show all rows'' condition".
- [ ] **The bundles in R2,** under their new names, the old ones kept until the deploy is checked; and where the tree spells a bundle, a platform, or the gotchas' heading: the justfile's `--r2` flags, `crate/src/trust/tests.rs`, `worker/test/index.test.ts`, `crate/CLAUDE.md`, `perf/builds.ts`, `crate/src/view_rows.rs`.
- [ ] **Every feature's check,** once, on the final build.

---

## Roadmap

Each links to its section of [the research](../../docs/research/tycho-workbench.md), which holds the reasoning and what's marked decided, proposed, or open; a proposed part is checked and reviewed when its item is opened, before it's built.

### The order

Set with the owner, 2026-12-26 (`docs/DECISIONS.md`, "Scope"), and theirs to change. Each numbered heading is a milestone, or a few where it says so; its items keep the names other files know them by.

| | Milestone | Why it's there |
|---|---|---|
| — | The DuckDB upgrade's research, and the upgrade if it's taken | The engine's ([its PLAN](../../engines/duckdb/PLAN.md)); Excel's extension is built for one DuckDB |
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

### 9. The rows: a sample, and find that stops

- **A random sample of the rows,** a new step and a new kind of view: `docs/personas.md` names it among the reasons to export, and a filter can't make one. Left out of Export (`docs/DECISIONS.md`, "Scope", 2026-12-09); what is open is which rows, and whether they are kept as the view changes.
- **Find as a task that can be stopped.** Find is one foreground query over every column of every row, with no Stop, and `clear all` doesn't cancel it (measured in "Open from a URL": seconds on a dropped file, 17 to 19 minutes and nearly the whole file fetched on a 1 GB remote one). Until this is built, find is refused on a remote file past 32 MB (`docs/DECISIONS.md`, "Scope", 2026-12-10). What it is: find as a task with Stop, over the columns shown, its bytes said first on a remote file; then that refusal leaves. After the release, by the owner's choice (`docs/DECISIONS.md`, "Scope", 2026-12-26).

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

Nothing now.

## Open questions

Named, not numbered: a question leaves when it's answered, its answer in `docs/DECISIONS.md`. Read through 2026-12-26 and grouped, a session each: **memory** (DuckDB's budget with a grouping's admission, and "Show all rows"' condition: both rest on the same measured peaks, so they're measured first and built after), which **waits for the DuckDB upgrade** (the engine's M1; "The DuckDB upgrade", above); and **`cf`**, the whole repo's. Two touch what the mutation testing covers or rests on ("'Show all rows'' condition", `group.rs`; DuckDB's memory budget, a grouping's reserve), so whichever milestone takes one runs its module's mutants again over its diff.

- **DuckDB's memory budget: is 1.5 GiB the right number, and for which device?** *Waits for the DuckDB-Wasm upgrade* (assessed 2026-12-26). Every answer here is a measurement of the pinned version, and the builds on DuckDB 2.0.1 (npm's `next`, 1.33.1-dev136.0, unpacked and read, not run) change what is measured: blocks that don't fit DuckDB's limit are written to a buffer outside the wasm heap by default (`js_buffer://tmp`, on; 1.32.0 has none), so a sort's peak, what a build is refused for, and what a budget protects may all be other numbers; and the runtime's file open has upstream's fix for the 2 GiB fault. Measured now, the peaks, the limits, and "Show all rows"' rewrite would be measured and judged twice. **Whether the upgrade is taken** is decided by the engine's M1 ([its PLAN](../../engines/duckdb/PLAN.md)). One of the questions below is answered in part: the 2.0 builds ship no 64-bit memory (two 32-bit bundles, `base` and `threads`, their heap at most 4 GiB). One is added: whether the spill works under Tycho's lockdown, and what it costs the tab, whose memory it still is (a spill to disk instead is a trial at most, and not planned on: `docs/research/duckdb-upgrade.md`, "A spill to disk"). What a bump does first is `.claude/rules/toolchain.md`'s.

  A follow-up session of its own, not a milestone yet (asked 2026-11-29). What's known: the budget isn't a guess at what's safe, it sits under a cliff. DuckDB-Wasm 1.32.0 (its own `memory_limit` 3.1 GiB, in a 32-bit module's 4 GiB) stops storing rows at about 2.1 GiB of in-memory tables and says nothing: a `CREATE TABLE … AS` answers with an empty table (`docs/DECISIONS.md`, "Files and CSV", 2026-10-08; `engines/duckdb/CLAUDE.md`, the gotchas). So it can't simply be raised: at most a few hundred MiB lie between it and rows lost without an error. **The cliff's cause was found 2026-12-04** (`engines/duckdb/CLAUDE.md`, its gotchas): past 2 GiB of heap, DuckDB-Wasm's file open reads a file's size as 0 (a signed shift in its runtime), so a CSV chunk reads as empty; a patch around the open in the worker removed it in a test holding 2.3 GiB, and "When DuckDB runs out" took it (M21; `docs/DECISIONS.md`, "Scope", 2026-12-04): the open is patched and guarded, so a CSV past the cliff no longer stores nothing unsaid. What the budget becomes with the cliff gone is still this session's; the cliff as this entry first says it is how it stood before the patch. What a view holds is known too (`just tycho sizes`): a filter's index is already row numbers, compressed (12.8 MiB for 40 million rows), a grouping's table is small, and the heavy ones are a sort's copy (150 MiB for a 108 MiB file, which is why a Parquet file over 256 MiB isn't sorted) and a CSV's own rows, which are DuckDB's tables. For the session to answer, by measuring: whether a later DuckDB-Wasm still drops rows silently, and where; whether it ships a 64-bit memory build, and which browsers run it; whether the budget should differ by device, most of all downward at a phone, where the tab may be ended well under 1.5 GiB (what tells a phone from a desk: `navigator.deviceMemory` is Chromium's alone); and whether a sort can be an index of row numbers in its order, not a copy of the rows, which is the engine's question (its `docs/DECISIONS.md`, "Table source", 2026-11-26, timed a copy) and would lift the sort's limit more than any budget would. Its answers go to "When DuckDB runs out" where they change what's warned or recovered. **And a grouping's admission:** its reserve (`peak::Build::Group`, at most 256 MiB whatever the groups) is under every measured peak past 5M groups, up to twelve times (`docs/DECISIONS.md`, "Scope", 2026-12-04, "No memory warning before a grouping"); whether it takes the measured peaks where the groups are known, which held memory adds to.
- **"Show all rows"' condition.** *Waits for the DuckDB-Wasm upgrade, with the budget above* (2026-12-26): what it would save is a peak, which the upgrade changes. Every group's rows are kept by their grouping aggregated again in an `EXISTS` (`Grouping::all_rows_sql`), so every build over them pays for it: on ×27 over 1.57 M groups, "Show all rows"' index peaks at 1,685 MiB where 13 groups take 665, and its sort's copy holds the rows once more. Matching the grouping's table, which a grouped view has stored already, might cost less, but changes how "Show all rows" is built and what it counts when that table's view is closed. Measured in M19 (F2), where the estimate was raised to cover it instead (`docs/DECISIONS.md`, "Scope", 2026-12-02). The builds count it now; the queries that read the same condition beside a build don't (the profile's exact and bins, find's count and place, the catalog's questions, each through `Workbench::rows_condition`), and run in the 256 MiB the peak's line leaves: on ×27 over 1.57 M groups, a profile of "Show all rows" beside an admitted build could pass DuckDB's limit. Not seen in a run; asked 2026-12-02. **Measured for the totals row, 2026-12-07** (`perf/totals.ts`; `docs/DECISIONS.md`, "Scope", 2026-12-07): the same rows as a semi join to the stored table's kept keys took 5.9 to 9.5 s at 45 MiB on ×27 over half of 1.57 M groups, where the `EXISTS` took 12.6 to 16.7 s at 820 to 1,812 MiB (an `EXISTS` against the stored table, in the scan's `CASE`, saved time but not memory); as the condition the engine's filter index takes, it is an `IN`, which drops a NULL key's rows, or an `EXISTS`, which the scan's `CASE` keeps building over every row, so moving "Show all rows" changes the engine's filter job, which is this question's cost. The totals row writes its key match in one function with `all_rows_sql`, so a move shares it.
- **`cf` in `wrangler`'s place.** `wrangler` 4.176.0 says on every run that `cf` 1.0 is Cloudflare's recommended default CLI, to use beside it (the owner's note, 2026-12-26). It would touch every app's Worker (`deploy`, `wrangler dev` under the checks, the secrets, a rollback), so it's a session of its own for the whole repo, after the release. To read first: what `cf` replaces, whether `wrangler` has an end date, and what `npx cf migrate --dry-run` says of each `wrangler.toml`.
