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
- [`../../docs/research/tycho-excel.md`](../../docs/research/tycho-excel.md): a workbook read by DuckDB's extension and by a reader in Rust, tried, and what each costs to load, its export, and a full sheet: the bench behind Excel files.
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
| M45–M46 | DuckDB's memory (how much a file and its views may hold, the spill, and "Show all rows"), and Excel files, read and exported | Done 2026-12-28 to 2027-01-01, deployed together |
| Next | The first screen, drawn again | After the observatory's and Kirkwood's catch-up ("The order") |

**Closing a milestone:** every "done when" check passes; every part that changed the crates' Rust has its diff's mutants counted under it, `just tycho mutants` passing (`mutants/CLAUDE.md`); new decisions are in `docs/DECISIONS.md`; a `docs/LESSONS.md` entry is written; and the milestone's spec and evidence move from here to the end of `docs/milestones.md`, its row above folded into its range. Tycho records no measurements (root `docs/DECISIONS.md`, "Measurement protocol", 2026-11-17); what it still checks is in M11.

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

None. Excel files closed 2027-01-01 ([`docs/milestones.md`](docs/milestones.md), M46) and are live with DuckDB's memory (M45). The observatory's and Kirkwood's catch-up is next, then "The first screen, drawn again", which opens here.

---

## Roadmap

Each links to its section of [the research](../../docs/research/tycho-workbench.md), which holds the reasoning and what's marked decided, proposed, or open; a proposed part is checked and reviewed when its item is opened, before it's built.

### The order

Set with the owner, 2026-12-26 (`docs/DECISIONS.md`, "Scope"), and theirs to change. Each numbered heading is a milestone, or a few where it says so; its items keep the names other files know them by.

| | Milestone | Why it's there |
|---|---|---|
| — | The observatory's and Kirkwood's catch-up | Theirs (each `PLAN.md`, "Catching up"); they waited while Tycho was rebuilt |
| 1 | The first screen, drawn again | It then names every kind of file, Excel's among them |
| 2 | Finding a column, and picking a date | Everyday slowness the sweep by hand found |
| 3 | Recipes | The spreadsheet professional's monthly job |
| 4 | Charts | The quick checker's "a chart of the answer" |
| 5 | A shorter link | After the milestones that add to what a link holds |
| 6 | More than one file | Joins, lookups, and two files compared |
| 7–12 | Files refused today; the rows; the rest of grouping; SQL; offline and trust; assistants | In this order until one is asked for |

### 1. The first screen, drawn again

One design session for the first screen, the settings panel, and the file handle's decision, since they share the screen, and it leaves room for a second sample's row ("More samples") and for a list of recipes. **A phone is tried first** ("Tycho on a real phone"), since the phone's layout is part of why it's drawn again.

- **Tycho on a real phone,** moved here by the owner from "Ship the rebuild", 2026-12-26. Every check at a phone's width so far is a desktop browser's narrow window; no phone has been tried, which `README.md` says from the release on. Against the deployed build, in iOS Safari and Android Chrome: an export saved (it was M27's F2 before); the sample sorted, grouped, and pivoted; and a larger CSV opened, to see whether the phone ends the tab under DuckDB's memory budget. What it finds of the budget goes to "Open questions", "DuckDB's memory budget".
- **The first screen drawn again,** the owner's, 2026-12-19: the files with kept views in a section of the right panel, opened as a drawer from the first screen, since a list under the box suits a phone poorly; with it, whatever arrives after the first paint keeps moving nothing (`docs/DECISIONS.md`, "Scope", 2026-12-23, "The first screen's heading never moves"). Start 5's list is built as one piece so it can move. A design session first. **From the sweep by hand, 2026-12-24** ("An address pasted on the first screen…"; the owner's, for the redesign): what a pasted address offers beside the URL row's press (built 2026-12-25), what the sample's and the file's rows do beside a typed address, and keys that read as keys.
- **A setting of the device's over each file's permissions, and a settings panel.** Asked by the owner at kept views' decisions (`docs/DECISIONS.md`, "Scope", 2026-12-19, "The switch is one file's…"): a master switch that turns every granular permission on (the first, "Keep on this device" for every file), for a visitor who chooses to loosen them, in a settings panel not designed yet. Kept views are built for it: whether a file is kept is asked in one function, and the page's settings have one entry in storage. Open: which permissions it covers (a remote file's reads never, by the ledger's rule that no allowance is kept), where the panel lives, and what the first screen says while it is on. A design session first.
- **A remembered file handle,** placed here by the owner, 2026-12-19, to be decided again: in Chromium a kept file could open on one press. Its price, read at kept views (`docs/DECISIONS.md`, "Scope", 2026-12-19, "Not built…"): IndexedDB as a second store, the dialog and the drop changed to hand out a handle, a pointer to the visitor's disk kept on the device, and a permission asked on return; nothing in Firefox or Safari.

### 2. Finding a column, and picking a date

The filter's, the sort's, and the group editor's lists are one component (`Choice`, `web/src/frame/toolbar.tsx`), so typing in a column's list is built once, as a setting of that component: it also draws the short lists (an operator, a direction, a period), which don't need it. The jump waits on a small milestone of the tall table's, whose own `column_into_view` is private ("Waiting on"). One design session covers the date picker and the "From" field.

- **A column found by typing in the editors' lists,** asked by the owner in the sweep by hand, 2026-12-24: the filter editor's "Keep rows where" and the sort editor's "Sort by" list every column and can only be scrolled, slow on a file with many. The list narrows as a name is typed, as the column list's search does. The group editor's lists (a key, a value, the pivot's column) take the same one (the owner, 2026-12-26: every list of columns).
- **A jump to a column,** asked by the owner in the sweep by hand, 2026-12-24: finding a column in a wide file takes most of the time. The column list's search finds its name, and the table must then be scrolled sideways by eye. Proposed: in the column list and in the toolbar's Columns panel, whose search is nearer to hand, a press that brings the column into view in the table (none on a hidden one). Open: a row's own press or a button on it, and whether `jump` takes a column's name. The tall table brings a column into view only as find lands on a match, so a call for it is asked of the table first ("Waiting on").
- **A date picker in the filter editor,** asked by the owner in the sweep by hand, 2026-12-24: typing `2025-03-01` in "is between", dashes and all, is slow. A picker offered beside the typed field, never in its place, and the dashes not needed when typing. A design session first, over how other apps do it; it covers a time beside the date, years far from today, and a phone.
- **The group editor's first field names the view it reads, and can change it,** asked by the owner in the sweep by hand, 2026-12-24. "New view", then "Group or pivot…", reads the view in front, and a visitor can expect it to read the whole file. Over a grouped view (`duplicates` too) the Group button is then disabled, which looks like a fault. The view read is named today only in small text: the menu's head ("From duplicates of name · 1,311 groups") and the editor's last line, with the refusal's reason above it (`docs/DECISIONS.md`, "Scope", 2026-11-29, "The view a new one reads is named where it's asked"). Proposed: a "From" field at the top, the view in front chosen, All rows and every other view of the file's rows in its list. Open: what it starts on over a grouped view, which can't be grouped (All rows, or the view the grouping came from), and how the command's line names another view, which the grammar can't do today.
- **"Expand all" on a nested value,** asked by the owner beside "Collapse all", 2026-12-25: every level of a field's tree opened by one press. A level's lines are asked for as its twist opens, one call a level, so a value of thousands of levels would be thousands of calls and lines in the panel. It needs one call that walks a value breadth first up to a bound of lines, says where it stopped, and leaves what is past it closed; the bound is measured on the messy file's and the embeddings' values. Estimated at one session, the walk and its words in `nested/tree.rs`.

### 3. Recipes

- **Recipes:** a view's steps saved under a name and applied to another file: this month's file dropped, the recipe picked, the view built, the export pressed. Kept on the device, renamed and removed there, and saved to a file or brought in from one, so a team runs the same steps. For the spreadsheet professional's monthly job, and useful on any file; it reopens 2026-11-27's "Repeating a file's steps on a new file is the view link's job…" (`docs/DECISIONS.md`, "Scope", 2026-12-19). It needs only kept views and the link, and works on a CSV as on a spreadsheet's file. A recipe grows with what follows (a lookup from "More than one file", a computed value from "Checked SQL expressions"), so its form carries a version, as the written view's does, and a recipe of several files waits for that item. Research first, then a design session:
  - **What a recipe is beside a kept view and a link,** so one job has one way: a kept view comes back for a file of its own name; a link carries one view to any file with its columns, and is kept nowhere in Tycho; a recipe has a name, a list, and no file's name.
  - **Its form:** the view's written form, which a link carries and the column check reads, kept under a name; or the grammar's JSON, which the instructions teach and an agent can write from the column names alone; or one read into the other. And whether a recipe is one view or several.
  - **The export:** remembered as a format and offered, never run, since an export runs on a line of its own at the visitor's press and a link never saves a file.
  - **A file the recipe doesn't fit:** each step listed before it runs, a missing or renamed column named, and whether it can be matched to one the file has.
  - **Where it is kept and what it may hold:** a recipe holds column names and filter values, the file's text, so its save is a press and it is listed under the Connections section's "Kept on this device" with a way to remove it; one brought in from a file is input from outside, read as a link is.
  - **Two decisions read again** (2026-12-19): "A kept file is matched by its name…", which rejected trying every dropped file against every entry, and "Not built: a kept file's views saved to a file or brought in from one…".
- **A column's values replaced by a rule,** a step of the view: `NY` read as `New York` in `city`, in every row that has it. The owner's wish, 2026-12-30, in place of editing cells (`docs/DECISIONS.md`, "Scope", 2026-12-30): it undoes, rides in a link, and runs on next month's file, which a cell typed over can't. Put here since a recipe is where it pays most; the owner may move it. Open: whole values alone or a part of a text, several replacements in one step, what a sort, a filter, and a grouping made before it do, how the column says its values aren't the file's, and whether it is the first of the computed columns ("Checked SQL expressions") or a step of its own. A design session first.

### 4. Charts

The three pieces of grouping are here since a chart needs them: without them a bar chart has too many bars, a histogram has no ranges, and a chart over time hides its gaps. The planning session confirms it.

- **Charts,** after a planning session of their own. *("Charts".)*
- **From "More of grouping":** a number key in ranges, the first N groups and "Other", and empty periods filled. *("Grouping and the pivot", its last paragraph.)*
- **How long a text column's values are,** in its profile: the ML engineer's "text length spread" (`docs/personas.md`), which the sweep by hand found without an answer. A list's profile already says its lengths (`crate/src/profile/nested.rs`), and is how this one could be drawn. What is open: characters or tokens, and its cost on a remote file, whose text it would read whole.
- **Outliers:** a number column's values far from the rest, named in its profile with a way to their rows (`docs/personas.md`; the research's catalog, the Numbers row). What counts as one is decided first. Until then a column's extremes are found by a sort each way.

### 5. A shorter link

After Excel files, recipes, and charts, since each may add to a view's written form: a dictionary both ends hold is written once the form has settled, because every one sent must be read for good.

- **A shorter link to a view,** asked by the owner, 2026-12-26, after the links sent by hand. It opens with research into the options, then the owner's choice. A link today is the view's JSON, deflated, as base64url (`crate/src/written/address.rs`). A first try, on four made-up views of 210 to 433 characters, in Node:
  - **A dictionary both ends hold** (the text every link repeats, such as `"filters":[{"column":`): 18 to 52% shorter, a little flattered, since it was written beside those views. `miniz_oxide` has no call for one, so how the crate would do it is to be found.
  - **Brotli in deflate's place:** 4 to 17% shorter, with a check of its own to add and an encoder's bytes in the wasm, not measured.
  - **Characters denser than base64url:** about 5% more, in punctuation that can end a link early in a mail or a chat.
  - **Not tried:** a form shorter than JSON (short keys, or binary), and a column named by its number, which a file with other columns would read wrongly.
  - **What any of them keeps:** the view stays after the `#`, never in a `?` (`README.md`, "Kept views and links: limits"; `docs/DECISIONS.md`, "Scope", 2026-12-19), so a short address that looks the view up on a server is out; the checksum, so a link cut short is never read as another view; the cap on what a link inflates to; and every link already sent still opens: a new form takes the next letter after `view=`, which an older build reads as a newer Tycho's.

### 6. More than one file

- **More than one file,** and joins; and with them, **comparing two files** by a key: the rows only in one, the rows only in the other, and the rows whose values differ. A join that adds a column from another file is called a lookup in the menus and the help. *("Opening a file".)*

### 7. Files refused today

- **A CSV's export can pass its estimate by a few MiB where its rows are wide.** Measured beside an XLSX file's (2027-01-01, `perf/peaks.ts`' way): 20,000 rows of 768 numbers in a list peaked at 40 MiB in DuckDB's count for the 32 reserved, 60,000 rows of 12 kB of text at 32. Nothing failed: 256 MiB are kept free past the line a build is admitted under. A file of many columns, or of large row groups, may pass it by far more: an XLSX file's query held up to 1,629 MiB of such a file's pages (`docs/DECISIONS.md`, "Scope", 2027-01-01), and a CSV's, JSONL's, and Parquet file's `COPY` reads the same pages, in steps too long for a reading to land in. The fix is likely the footer's pages (`export::Footer::pages`) in every format's estimate, and a CSV's width as a JSONL's; measure first, by DuckDB's worker's heap on a file whose open hasn't grown it already.
- **A CSV opened by a link's way of reading it, read the old way on the next visit:** the bug of that name ("Bugs"), fixed here if it isn't before.
- **A CSV's `as numbers` empties its strays, and `as dates` comes to CSVs.** The owner's, 2026-12-30: in a workbook both empty what isn't of the kind, counted and quoted, where a CSV's `as numbers` widens the column back to text at the first stray, so one word has two meanings until this is built (`docs/DECISIONS.md`, "Scope", 2026-12-30, "A column of mixed cells…"). It reverses a part of 2026-12-08's "A read again's edges" for the visitor's own correction.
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

### 8. The rows: a sample, find that stops, and a sort for large files

- **A random sample of the rows,** a new step and a new kind of view: `docs/personas.md` names it among the reasons to export, and a filter can't make one. Left out of Export (`docs/DECISIONS.md`, "Scope", 2026-12-09); what is open is which rows, and whether they are kept as the view changes.
- **Find as a task that can be stopped.** Find is one foreground query over every column of every row, with no Stop, and `clear all` doesn't cancel it (measured in "Open from a URL": seconds on a dropped file, 17 to 19 minutes and nearly the whole file fetched on a 1 GB remote one). Until this is built, find is refused on a remote file past 32 MB (`docs/DECISIONS.md`, "Scope", 2026-12-10). What it is: find as a task with Stop, over the columns shown, its bytes said first on a remote file; then that refusal leaves. After the release, by the owner's choice (`docs/DECISIONS.md`, "Scope", 2026-12-26).

- **A sort for Parquet files past 256 MiB,** which draw no arrow today: the file's row numbers stored in the column's order, in place of a copy of its rows (`docs/DECISIONS.md`, "Scope", 2026-12-29; measured in [the note](../../docs/research/tycho-memory.md), "A sort as row numbers"). On the 1 GB file it takes 4 to 18 s to build and keeps 93 to 174 MiB. Under 256 MiB the copy stays, its pages far faster. Open: a column whose order follows nothing in the file, 7 s a page; the first page, up to 5 s; and a page read of its own, since a filter's would read nearly the whole file.

### 9. The rest of grouping, and more samples

- **More of grouping:** a pivot of several values with a header row over each, a value as its share of its row or column, a running total and the change from the period before, and text keys; a number column shaded by its values in any view, the pivot's switch on a column; a pivot's shade "by sign", a third setting of its switch offered where a pivot has negative cells, its second hue as decided (`docs/DECISIONS.md`, "Scope", 2026-12-06); a report filter, a candidate: the source's filters edited from a grouped or pivot's view (its "from All rows, 1 filter"), every cell built again, as a spreadsheet's report filter or slicer does, a feature of its own and never a second meaning of `filter`, worth building if pivots are often built again over other filters; and unpivot, a wide table's columns turned into rows, a view of its own as a grouping is. A number key in ranges, the first N groups with "Other", and empty periods filled go with "Charts". *("Grouping and the pivot", its last paragraph.)*
- **More samples,** each with a job the others don't do. GCAT's is "readable, with stories"; the next is "too big for a spreadsheet, and still instant": over a million rows, with text and categories a visitor recognizes. Its data is its own research, and the asteroids aren't a candidate: they left Tycho in the reset. If a sample is one another app builds too, its fetch moves to a folder both read; until then each built file has one owner, the app that reads it (`docs/DECISIONS.md`, "Sample data", 2026-11-23). No sample goes in R2: one Tycho serves stays under the static-asset limit, and a larger one is a Parquet file on someone else's host, read by range through "Open from a URL". A second sample reopens the first screen's one sample row. *([The sample's research](../../docs/research/tycho-sample.md).)*

### 10. SQL

Two milestones, in this order; the typed pieces are the first one's first part.

- **SQL written from typed pieces:** `Ident`, `Literal`, `TypeName`, and `TableName` made only by the engine's helpers (a type's name by a list of the ones allowed), and the builders taking those in place of `&str`. Nothing is unquoted today; what it closes is the few places text is put in bare because only safe values reach them (a CSV's decimal mark, `csv.rs` l.271 and `read.rs` l.370; a type's name in a `CAST`, `group.rs` l.1788 and 1974, `profile.rs` l.274, `read.rs` l.1610), and the four copies of the rule that doubles a quote. Taken when "Checked SQL expressions" opens, as its first part, since it and "A SQL editor" widen what reaches SQL.
- **Checked SQL expressions,** after an ideation session of their own; a computed value before a grouping comes with them. *("Later: checked SQL expressions".)*
- **A SQL editor,** once the lockdown is proven. *("Later: a SQL editor".)*

### 11. Offline and trust

- **The page opened with no network: a service worker.** Today the page needs the network to open (a reload or a visit offline fails at the navigation), and says so in `README.md`; once loaded, a file from the device needs none (decided out of the first release at Trust, `docs/DECISIONS.md`, "Scope", 2026-12-16). Priced at Trust ([the notes](../../docs/research/tycho-trust.md), "Offline", 7): it would hold the 13 files of a load, 9.3 MiB as brotli (DuckDB's wasm 4.9, the app's 3.3) and 49 MiB decoded, the sample another 1.7; every answer it serves must carry the isolation headers and the connection policy, so the policy has a second place to be right; a fix to the policy reaches a returning visitor a visit late unless the update is forced; it registers after the first frame (rule 2), scoped to Tycho's own origin; and it is storage on the device the Connections section must then list, with its way out. A restart of DuckDB with no network (the Parquet extension, `no-cache`) is its question too.
- **The policy tested at DuckDB's start, proposed:** DuckDB's worker tries one connection the policy must refuse as it starts, so the section knows before any refusal is heard whether this browser reports one from the worker (WebKit's line said or not, with the confidence of a test), and a connection *not* refused says the policy isn't holding, an alarm in the section, not a footnote. Suggested at the dependency upgrade's runs (`docs/DECISIONS.md`, "Scope", 2026-12-18), where the line is decided from a refusal heard. Open: an address refused in both states (`http://`, since the remote state allows `https:`; `.invalid`, so no lookup answers); the console error each browser logs for it, which every check fails on today and a visitor opening the tools would read on a page whose point is trust; the section and the live region leaving it out of the counts; and its place in the engine's start, before or after the lockdown (`lockdown.ts` hears what is sent before the lock).

### 12. Assistants

- **The whole context as a file.** The copied context lists 200 columns at most, a cap set by what an assistant's paste box takes (`docs/DECISIONS.md`, "Scope", 2026-12-15), and its confirmation says how many it listed. Asked by the owner at that decision: a way to take every column. Proposed: one thing, a saved file, offered where a file passes the cap ("200 of 1,000 columns. Save the whole context as a file"), since an assistant takes a long text as an attachment (one in the clipboard trial took about 8,000 pasted characters only as one); against a second, uncapped clipboard copy, which is two copies for one job. Open: whether the file also carries the sample rows, and its name.
- **A tool surface in the browser,** when a browser ships one by default and an agent in use calls it (`docs/DECISIONS.md`, "Scope", 2026-12-15; the research, `tycho-instructions.md`, "A tool surface in the browser, and a model on the device: where each stands"). The capability schema is shaped for it: each verb's object is a tool's input schema, and a tool's call goes through `App.command`, the one path.

### Between milestones

Sessions, not milestones, as the docs trim was: one at a time, in no order, taken when there is room for one.

- **The browser checks, several at once: what is left** (the runner is built, 2026-12-31: `just tycho checks`, `perf/CLAUDE.md`; why, and what its first runs showed, `docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-31). What is left:
  - **Every check it knows, once through it, as sessions run them anyway:** no session runs them all for this. A session that runs a check whole through the runner (every scenario, three browsers; a job that passed only alone read from its first log) ticks it here as it ends, with the date. What to watch on a check's first run: a job that fails only through the runner (its flags or its ports, wired from reading its script), a check whose every job pays a setup the whole check paid once (`read` writes the sample as a CSV, `nested` its files), a scenario that needs marking `heavy` (`CHECKS`; today's marks are by judgment, none measured), and the machine's memory, which the runner says at its end. `recovery` runs in three browsers there, where its recipe's default is Chromium.
     - [x] `remote`, 2026-12-31
     - [x] `export`, 2026-12-31
     - [x] `kept`, 2026-12-31
     - [x] `read`, 2026-12-31
     - [x] `recovery`, 2026-12-31
     - [x] `jsonl`, 2026-12-31
     - [x] `xlsx`, 2026-12-31
     - [ ] `nested`
     - [x] `context`, 2026-12-31
     - [x] `trust`, 2026-12-31
     - [x] `engine`, 2027-01-01
     - [ ] `group`
     - [ ] `filter`
     - [ ] `views`
     - [ ] `table`
     - [ ] `profile`
     - [ ] `selection`
     - [x] `command`, 2026-12-31
     - [ ] `view`
     - [x] `smoke`, 2026-12-31
     - [x] `lockdown`, 2026-12-31
  - **When it's done:** the list full, and this item taken out.
  - **Beside it, the native tests' own 16 s:** most of it is the gzip loads and the model tests, in an unoptimized build. Optimizing one package (`miniz_oxide`) may remove most of the gzip loads' share.
- **The browser checks, faster still** (a follow-up to the item above, taken only if the owner finds a pass still costs too much). The queue is already packed: `remote` and `export` whole took 27.2 minutes for 107.3 minutes of jobs, and 107.3 over four places is 26.8 (`docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-31). So more comes only from more jobs at once, less work a job, or fewer jobs. The first two decide whether the rest is worth doing; all are *proposed,* none tried:
  1. **Jobs admitted by free memory, not a fixed four.** The processor wasn't the limit (load 5 to 14 on 8 cores, each job as long as alone); memory was (macOS's warning level, 2.9 GB more swap). Six or eight light jobs together, a heavy one alone, by the machine's free share as each starts.
  2. **What a job's start costs, measured.** Every job launches a browser, loads the app, and repeats its script's setup; `remote` is 96 of them. If that share is large, a few short scenarios of one check and browser go in one job.
  3. **The longest jobs split.** `export`'s `shapes` is about 6 minutes in each browser and sets a pass's floor; `remote`'s `ask` and `big` follow at 2 to 3.
  4. **A part's checks picked from its diff:** the changed files against each rule's `paths:` (`.claude/rules/tycho/`), each rule naming its checks.
  5. **A scenario that passed isn't run again on the same build,** known by the built bytes, the script, and its files. Worth little: most fixes change the wasm.
  6. **The fixed waits and sleeps:** `remote`'s add up to about 3 minutes a browser. Several at once hides most of it; the smallest gain.
- **The gaps in the modules written since 2026-12-14,** found by a trial run over all 18 (2026-12-31, 2,497 mutants): outside the wasm-only code, 250 mutants that no test noticed, in 95 functions; 117 of the 250 are in code no test reaches. 87 of the functions are in files that `mutants/files.txt` marks `answer`, and they are answered in four sessions, two before Excel files (M46) reaches the files they cover and two after it closed. The other 8 are in `read` files and get a case only if a visitor would notice (`mutants/CLAUDE.md`). The gaps are in the tests, not known faults, and a part's own mutants run reads only its changed lines, so none of this holds a part or the milestone's close; the two sessions before are placed so that M46 changes no `answer` code that tests don't hold, and so that its sessions' own runs don't fail on an older gap in a line they touch.
  - **Each session,** tests only (no browser check, no deploy, no size note):
    1. `just tycho mutants --files <the session's files>` prints its list again, in a few minutes; one run at a time.
    2. The functions under "no test reaches" first: a case that reaches each.
    3. One case a function, its expected answer written out by hand, never computed with the module's own functions.
    4. A gap no case can show is checked against every caller, then given a line in `mutants/skip.txt` with its reason.
    5. The same run again until it passes, then the native tests and `just tycho lint`.
    6. The session ticked here with its date and its counts (functions answered, lines skipped).
  - **Before M46 reaches them** (with each file's count of functions):
     - [x] **Session 1, the chunked load and its readers (26 functions),** before Part D's second session (D5 to D8), since Part D changes `chunked.rs` (D3's `projection`) and a fault in a reader shows a wrong value: `chunked.rs` (6), `chunked/zipped.rs` (7), `jsonl.rs` (12), and `gzip.rs` (1). Done 2026-12-31: of 847 mutants, the 40 no test noticed and the 12 no test reached, in 28 functions as this run counted them, are now 0 and 0; 25 functions answered with a case, 3 mutants skipped as changes that alter nothing (`mutants/skip.txt`: a page's last table, `LineScan`'s default, the inflater's step).
     - [x] **Session 2, what is kept, a link, and the export's newer files (18 functions),** before Part D's third session (D9 to D12), which changes `keep.rs` and `link.rs` (D9, D10), and so before Part E, which changes the export: in `written/`, `keep.rs` (5) and `link.rs` (2); in `export/`, `jsonl.rs` (4), `texts.rs` (1), and `width.rs` (6). Done 2026-12-31: of 471 mutants, the 36 no test noticed and the 28 no test reached, in 18 functions, are now 0 and 0; 17 functions answered with a case, 1 mutant skipped as a change that alters nothing (`mutants/skip.txt`: `kb`'s 0.1).
  - **After M46,** closed 2027-01-01, in files none of its parts named:
     - [ ] **Session 3, nested values (19 functions):** in `nested/`, `tree.rs` (6), `types.rs` (3), and `whole.rs` (3), and `profile/nested.rs` (7); `nested.rs` has none.
     - [ ] **Session 4, `view_rows.rs` (24 functions),** `find_in_windows` the largest.
  - **When it's done:** the four ticked, and this item taken out.
- **The advisories set aside, attended to** (asked by the owner 2026-12-31; a session of the whole repo's, kept here since Tycho's `check` is what meets them). Each was put aside so a build could go on, never judged for good:
  - **Cargo's, ignored in `deny.toml`:** RUSTSEC-2026-0724 and RUSTSEC-2026-0752 (`zbus`, versions 5 and 6) and RUSTSEC-2026-0751 (`zvariant`), all on the gpui family's Linux desktop side, in no wasm. For each: whether a fixed version is out that its parents (`ashpd`, `accesskit_unix`, `gpui_platform_linux`) take, by a `cargo update` of that crate alone or with the next gpui-kit bump (`.claude/rules/toolchain.md`); if neither, whether it is reported upstream, and the line's date read again.
  - **npm's, held by an override:** `ws` (four advisories), until `wrangler` takes the fix (`docs/DECISIONS.md` at the root, "Toolchain and build", 2026-12-30). Nothing of npm's is ignored today (`IGNORED_NPM`, `shared-web/scripts/deps.ts`).
  - **Then, in every app:** `node shared-web/scripts/deps.ts advisories` read whole, for what was published since.
  - **When it's done:** each line gone from its file, or its reason read again and dated; and this item taken out.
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

- **A file opened while a host stalls DuckDB's read, before the 20 s are up, waits with nothing said.** Read in the code and met by the open's model test, not yet tried in a browser (2026-12-30). An address whose host answers and then stalls holds DuckDB's worker; past its deadline every open is refused in words, with "Restart DuckDB" (the machine's `Stalled`). A file dropped, or Cancel and then a file, before the deadline gives that open up, and its deadline with it: the worker is still held, so the new file shows as opening until the host lets go, with no word of why. Try it with `just tycho remote --only stalled`'s host first. A likely fix, once the workbench runs on the machine (`crate/src/opening.rs`): a read given up keeps its deadline until its name's drop answers.
- **A CSV opened by a link's way of reading it is read the old way on the next visit.** Found by the code review of a workbook's kept views, where it is fixed; for a CSV read in the code, not yet tried in a browser (2026-12-31). A CSV's views are kept, and a link is followed to it whose view reads it otherwise (another delimiter, a column as text): the file opens the link's way, and the link's view is kept with it. But how a file is read next is what its All rows says, and that keeps the old reading until the visitor changes All rows or corrects the file. So the next visit reads it the old way, and the link's view comes back over other columns, or is said not to fit. The fix is small: where the file opened otherwise than it was kept, give the new reading to the tab as a sheet's is (`Tab::read_as`, in `Workbench::kept_ready`), with a case beside `perf/xlsx.ts`' `rereads` in `perf/kept.ts`. One thing to settle with it: a correction dropped as the file opens, its column not in this file (`Corrections::carried`), must not be forgotten for good because one month's file lacks the column. Taken by itself, or at the latest with the CSV's items of "Files refused today".
- **Two rare sequences the rows' model still stops at:** 2 of the last 8 random blocks of 100,000 seeds, and then the four models after `rows` don't run (2027-01-01; the bug listed here before them was the model holding too much, and is settled with four more of its kind). (1) `just tycho models 1 116597858468784`: "a sort that couldn't be kept is asked again by undo". A pivot's filter and sort on its values given late, its task failed, a step, a correction that makes it again, then its sort's copy refused: `undo` may ask that sort again, and be refused again in words. Either the step is taken from the wrong entry (`Machine::sort_gone`'s `From::Before`) or the model holds too much, as it does of rows built again after a stop. (2) `just tycho models 1 165753834678784`: "parked and shown, a view ends elsewhere". A pivot whose table ran out, a step asking it again while it's parked, then its values read: with the view shown and parked between, the opening's log entry lacks the filter on a value. Likely the model's, whose task isn't queued while the view is parked; read it against `Log::spread` first. Neither is tried in a browser.

## Open questions

Named, not numbered: a question leaves when it's answered, its answer in `docs/DECISIONS.md`. Read through 2026-12-26. DuckDB's memory budget, a grouping's admission, and "Show all rows"' condition were answered 2026-12-29 (`docs/DECISIONS.md`, "Scope").

- **`cf` in `wrangler`'s place.** `wrangler` 4.176.0 says on every run that `cf` 1.0 is Cloudflare's recommended default CLI, to use beside it (the owner's note, 2026-12-26). It would touch every app's Worker (`deploy`, `wrangler dev` under the checks, the secrets, a rollback), so it's a session of its own for the whole repo, after the release. To read first: what `cf` replaces, whether `wrangler` has an end date, whether the override of `ws` (the root `package.json`, `OVERRIDDEN_NPM` in `shared-web/scripts/deps.ts`) goes with it, and what `npx cf migrate --dry-run` says of each `wrangler.toml`.
