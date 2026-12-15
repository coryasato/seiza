# Research: Tycho as a data workbench

The thinking behind Tycho's rebuild as a public utility app: what it becomes, its security model, each of its pieces, and what was tested. It came out of the planning conversation of 2026-11-17 and the review of its proposal the same day. What's built next and in what order is Tycho's [`PLAN.md`](../../apps/tycho/PLAN.md); the decisions are in its [`docs/DECISIONS.md`](../../apps/tycho/docs/DECISIONS.md) and the root's; who it's for is [`apps/tycho/docs/personas.md`](../../apps/tycho/docs/personas.md).

Each item is marked **Decided** (the owner said so), **Proposed** (suggested, not yet confirmed), or **Open**. A **Proposed** item is checked and reviewed at the step that builds it, before it's built; none is settled by being written here.

---

## Why change

Tycho was the first step: it proved that a canvas table over DuckDB-Wasm scrolls tens of millions of rows. That is all it does, and scrolling a big dataset isn't useful on its own. Since then the measuring moved to the observatory and the table became a component of its own, which leaves Tycho free to be what the tiers call it: a utility app, a tool anyone can open and get something from.

## What Tycho becomes

**A data workbench for files too big for a spreadsheet,** running entirely in your browser: open it, understand it, check what you need, and export the part you want. Your data never leaves your machine.

- **Decided:** it is public and useful to people outside this repo.
- **Decided:** the table and the data are the focus of the page.
- **Decided:** Tycho hosts a *controller*: a layer around the tall table that speaks to the database, holds the logic, and can be driven by an LLM. (Named "the controller" for the layer and "the view state" for what it holds; not "smart table".) The LLM is one driver of the app, not the app.
- **Decided:** the page is redesigned, in a design session that follows this planning. It began 2026-11-20; what it has settled is marked below with that date, and its decisions are Tycho's `docs/DECISIONS.md`, "Scope".
- **Decided:** Tycho's measurements are retired (the root `docs/DECISIONS.md`, "Measurement protocol", 2026-11-17).

The test for every feature: does it help someone with a large file and a question?

## Security: the rules everything else follows

- **Decided:** Tycho hosts no model and no API to one.
- **Decided:** Tycho never asks for or stores a visitor's API key.
- **Decided:** security for the visitor and for us comes first, since the app is public.

What follows from them: **Tycho is never an LLM's client. It is the tool an outside LLM operates.** The model runs in something the visitor already uses and trusts; Tycho describes itself and accepts requests.

- **Proposed:** what an LLM sends is untrusted input, and whatever an input accepts, an LLM can send: an agent types where a person types, and a person pastes what their assistant wrote. So no rule of the form "a person may, an LLM may not" can hold, and the defense is in three layers:
  1. **The grammar:** requests are validated actions from the catalog (below). Two things the view state holds can't be left to an input or a link: **the source** (a link or a pasted action could point it at any URL) and **export** (it writes a file). **Decided (2026-11-21):** an action or a link may describe a view of the source that's open, and nothing else. No command names a source in the first release; what one that does waits on is decided with "Opening a file". **Revised in one place (2026-12-10):** a link may name a remote file, after its `#`, and opens nothing by itself: the page asks first ("Opening a file", below). An export is a command on a line of its own, never a step of a pasted action and never in a link; it ends in the browser's save dialog where there is one (Chrome and Edge) and in Downloads elsewhere (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-11-21). Without that carve-out, "no action can name a host or write a file" doesn't hold.
  2. **The engine, locked down** (**decided and built 2026-11-23:** a host's option of the engine, which Tycho takes; Tycho's `docs/DECISIONS.md`, "Engine and bridge"): DuckDB-Wasm reads an `https://` path written straight into a query, with no extension to load, so a raw query could send a visitor's data out. Proposed even if Tycho never takes SQL, since it also covers a mistake in the grammar. Tested 2026-11-17 on the pinned build (DuckDB-Wasm 1.32.0, DuckDB v1.4.3) in Node, to repeat in a browser:
     - `SET enable_external_access = false` alone is too blunt: it also blocks every file Tycho registers.
     - What works, in this order at the engine's start: load every extension Tycho will need (`LOAD` is refused afterwards, autoloading included), `SET allowed_directories = ['tycho/']`, `SET enable_external_access = false`, `SET lock_configuration = true`.
     - After it, a file registered under `tycho/` reads (registered after the lockdown too, so a dropped file works), and so do `CREATE TABLE … AS`, `SUMMARIZE`, and `parquet_metadata` over it. A file outside the directory, a `tycho/../` path, an `https://` path in a query, `COPY … TO` outside the directory or to a URL, `ATTACH`, and every `SET` are refused. **Repeated in Chromium, Firefox, and WebKit on 2026-11-23** (Tycho's `perf/lockdown.ts`): as above, except that `ATTACH` is refused only for a file or a URL; `ATTACH ':memory:'`, `INSTALL`, and a `LOAD` of a loaded extension run, and reach nothing. `enable_external_access` can't be turned back on while the database runs, locked or not.
     - **The directory is the host's, passed to the engine.** The registered names are built in Tycho's crate and written into its SQL (`workbench.rs`, `csv.rs`, `dataset.rs`); the engine only receives them and may know no app (`engines/duckdb/CLAUDE.md`, rule 1). The observatory's contenders share the engine with names of their own, so the lockdown is a host's choice, off unless asked for.
     - **What Tycho sends lazily today breaks under it, and has to move before the lock:** every CSV open sends `ATTACH IF NOT EXISTS ':memory:' AS tycho_csv (COMPRESS)` (`csv.rs`), and `LOAD parquet` is a prefetch that can fail and be retried, followed by `SET GLOBAL parquet_metadata_cache = true` (the engine's `bridge.rs`). The lock has to wait for the load to succeed, so until it does the engine is unlocked: **decided (2026-11-23)** that nothing reaches the engine until the lock is on; a file chosen before it waits, unregistered (Tycho's `docs/DECISIONS.md`, "Engine and bridge").
     - Tested in a browser since: a dropped file's handle (`BROWSER_FILEREADER`) reads under the directory, and `COPY … TO` inside it writes a file that reads back. **A remote file registered under it reads in all three browsers** (2026-12-12, Tycho's `perf/lockdown.ts`): Chromium's 416 was its cache holding a whole compressed body of a URL the page had downloaded, cured by the engine's probe asking with `cache: 'reload'`; a query naming the file's host, or a redirect's, is refused with nothing asked of it. **An export handed to the page is built** (Tycho's Export: a file of the origin's private file system registered by its path, or DuckDB's own read out), and the same check writes, reads back, and refuses outside the directory.
  3. **The connection policy** ("Trust", below), enforced by the browser.
- **Proposed:** the context a visitor copies out is, by default, the schema and the statistics of number columns. Anything that carries cell text is a visible opt-in: sample rows, and also a text column's top values, min, and max. Cell text is data leaving the tab, and it can be written to steer a model. **Column names are the file's text too:** a hostile CSV's header can carry instructions, and names can't be left out of a schema, so they go out marked as data like any cell, cut to a length, in the copied context, the capability schema, and every reply.
- **Proposed:** a reply that holds data marks it as data, apart from Tycho's own wording, and the instructions tell an agent that cell text is content, never a command. This lowers the risk and doesn't remove it; the boundary is still that an agent can ask only for what the catalog holds.

## The pieces

### 1. The controller

- **Decided:** it holds one serializable **view state**: the source, the columns and their order, filters, sort, pins, formats, color rules, and later a grouping. It compiles the state to SQL for the engine and to calls on the tall table.
- **Decided:** every driver produces that same state: a click in a column menu, a typed command, a pasted reply from an assistant, a browser agent, a link.
- **Decided:** it is built first and thin (source, columns, their order, widths, pins, formats: what needs nothing new from the engine), and each of the table's features is adopted through it, so none is wired to the table and then wired again. Each adoption is also a new field in the capability schema. What the table owns and reports (widths, pins, order) the controller takes from the table's events. **Sort and filter aren't thin:** the table's `sort` is built, but the DuckDB source's order isn't (an index for a CSV in memory, a sorted copy of a Parquet file within the memory budget, a refusal past it: [`tall-table-features.md`](tall-table-features.md), "`sort`"), and a source that pages by row-group range can't page a filtered result. On a remote file read by range, either would read all of it. They are a step of their own, with the engine's part. Built thin on 2026-11-23 (Tycho's `crate/src/view.rs`; its `docs/DECISIONS.md`, "Table and paging"): the source, the columns and their types, their order, widths, the pinned count, and formats, from the table's own events.
- **Decided (2026-11-23):** it lives in Tycho's crate, in Rust. It moves to a component or the engine only when a second consumer needs it (root `CLAUDE.md`, "Tiers").
- **Proposed:** it publishes a **capability schema** generated from what the build holds (the table's compiled features, the current columns and their types, the catalog), so it can't offer what it can't do.

### 2. The table's own tools

What someone needs to check something in a large file, with no LLM anywhere:

| Tool | State |
|---|---|
| Resize, select, copy, pin, reorder | Built in the tall table and adopted in Tycho: a column's menu (from its header's badge), a cell's menu, and the column list |
| Sort | Built in the tall table and adopted in Tycho: a header's arrow, a column's menu, the toolbar's editor, and `sort`, one column at a time, over a sorted copy of the rows in view (a Parquet file over 256 MiB isn't sorted) |
| Format, density | Built in the tall table; not yet adopted |
| Jump to row | Built in Tycho |
| Filter a column | Built in Tycho over the table's `replace_rows`: the toolbar's editor, its list, and `filter`, each filter a column, an operator, and a value, combined with `AND`, over an index of row numbers |
| Search across columns (keep the rows any column matches) | Not adopted: find steps through matches and keeps every row; a filter over every column is the table's global filtering, built in its PLAN |
| Find (keep every row, step through matches) | Built in the tall table and adopted in Tycho: find's bar (Cmd/Ctrl+F on the first press, the second the browser's), its count and place, and `find` |
| Hide and show columns | Built in the tall table and adopted in Tycho: the menus, the column list, `hide` and `show` |
| A column profile: type, null share, distinct count, min and max, top values, a small histogram | Built in Tycho: the column list's profile, opened under a column's row in three stages (the footer, a sample, every row), the rows' null shares, and the filter editor's preview drawn from it. The strip under the headers is asked of the tall table (2026-11-27), on conditions its research tests first (its PLAN, "Column summaries in the header") |
| Totals of the selection (count, sum, average, minimum, maximum) | New, Tycho's: a query over the selection's range in the catalog, since most of a large selection isn't loaded ("The selection's summary", below) |
| Export the current view as CSV or Parquet (and so convert between them) | Built in Tycho with two calls of the engine's: Share's menu and `export csv`/`export parquet`, the view as it stands written by one `COPY` to the browser's storage and saved from there (below) |
| Schema and file facts (types, row groups, compression) | New, Tycho's |
| Filter by a cell: every row that shares this value, or every row that doesn't | Built in Tycho: a cell's menu and a Row tab field's, keep and leave out |
| A row detail view: one row opened and read in full, long text and nested values included | Built in Tycho (the panel's Row tab, opened from the cell popover, Enter, or a double-click), nested values aside until JSONL |
| The view copied as SQL, to continue in another tool | Built in Tycho: Share's "Copy as SQL" and `sql`, one `SELECT` over the file by its name |

**Export's size, decided 2026-11-21 and again 2026-12-09:** first a cap with a clear message, in every browser, and a test of writing to the browser's own storage first, which would lift it; the test passed, so an export is written to that storage and nothing is refused for its size while there is room, and only a window with no storage (a private one in Firefox or Safari) has a cap, 100 MB (`apps/tycho/docs/DECISIONS.md`, "Scope"). What was open: an export is written inside DuckDB-Wasm before the browser saves it (to confirm how), so a large one could run out of memory. The choices: a cap with a clear message, which covers the common case of a small piece of a big file; or writing in pieces to a file the visitor picks (the save-file picker, Chromium only). It also needs a call the bridge doesn't have. Decided before export was built. **Built 2026-12-09** (Tycho's `docs/DECISIONS.md`, "Scope", 2026-12-09; its README, "Export limits"): the bridge took two calls, `dropFile` and `readFile`, and a writable handle in `registerFile`; the save dialog opens where the browser has one, and elsewhere the file downloads, its copy kept for "Save again".

**The selection's summary, planned 2026-11-27, built 2026-12-08** (`apps/tycho/docs/DECISIONS.md`, "Scope"; how it's built, `.claude/rules/tycho/selection.md`): a line at the status bar's right end, never the table's footer row, which is the view's totals.

- **Decided:** one query over the selection's range in the view (its filter's index and its sorted copy, as page reads use them), sent in the engine's background as a profile's are, so it counts cells that were never loaded.
- **Decided (2026-11-27, from the boards):** a count for any cells; a sum, an average, a minimum, and a maximum for numbers, and the earliest and latest for dates; nulls, infinities, and NaN left out and counted, as the profile does. A range across columns sums every number in it and says how many are numbers, which a pivot's spread columns need. A whole column is every row in view, read from the profile's exact stage where it has the figures (this last, replaced on 2026-12-08, below). A phone has no summary. `density` is adopted with it, as Comfortable and Compact.
- **Decided (2026-12-08, at its opening):** one range, since the table holds one; a CSV still loading counts the cells at once and its figures wait for the load; density one setting for the page, Comfortable at a phone with no switch, Compact's numbers from boards (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-08).
- **Decided (2026-12-08, its first part):** a whole column's figures are the summary's own query, not the profile's exact stage, which has no sum; the query runs beside the builds with no admission, a filter's range read through its `CASE` again; Compact is 22 px rows and 12 px text (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-08).

### 3. The catalog: formulas by type

- **Proposed:** a catalog of named, parameterized queries, each keyed by the column types it applies to.

| Applies to | Entries |
|---|---|
| Any column | nulls, distinct count, top values, duplicates |
| Numbers | quantiles, histogram, outliers |
| Text | pattern match, length spread, stray whitespace, numbers stored as text, detected shapes (email, URL, UUID, JSON) |
| Timestamps | range, gaps, counts per day or hour |
| Two columns | group one and aggregate the other, pivot |
| The table | duplicate rows, whether a column is a unique key |

- **Proposed:** one catalog, three readers: the column menus, the command grammar, and the instructions an LLM is given. An LLM can ask only for what the catalog holds, which is the security boundary.
- **Proposed:** the first profile is cheap: DuckDB's `SUMMARIZE` profiles every column in one statement, and a Parquet footer already holds each column's min, max, and null count. Measured 2026-11-20 ("The column profile's cost", below): `SUMMARIZE` is not cheap on a large file, 90 s on 42 million rows.
- An entry returns either a new view of the rows or a small answer (a number, a short table). Small answers show in the thread.
- **Built (2026-11-27):** the catalog is one table in Rust that the grammar, completion, and the refusals read, and the capability schema and an agent's instructions will (`apps/tycho/crate/src/catalog.rs`). Its first entries are `top`, `nulls`, and `distinct`, exact over the rows in view and answered in the log (`top`'s values a short table); the rest of the table above is added as an item asks for it, `group` first.
- **Decided (2026-11-20):** a grouped result opens as a view tab. Grouping is more than one entry: every person in `personas.md` needs it, and a grouped result isn't a view of the file's rows but a new table, which can itself run to a million rows and so needs the table, not the thread. The tab keeps the filters it was made with. "Show rows" on a group first went back to the base rows with a filter on its key; since 2026-11-21 it opens the group's rows as a view of their own (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-11-20 and 2026-11-21).
- **Decided (2026-11-21):** an action has two spellings. An agent's is JSON, which models write reliably and which validates against the capability schema (`{"filter": {"column": "mass", "op": ">", "value": 10}}`). A person's is a short typed command (`filter mass > 10`) that parses to the same action. The thread shows what was typed and the action it became. The command names, their parts, and the grammar's rules: `apps/tycho/docs/DECISIONS.md`, "Scope", 2026-11-21.

#### Grouping and the pivot

Planned 2026-11-27, from the question a spreadsheet's user asks first: "does it have pivot tables?" The decisions are Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-27; this holds what each is made of. A grouped or pivoted result stays what 2026-11-20 and 2026-11-21 made it: a view of its own in the views list, keeping the filters it was made with, with "Show rows" (`rows`) opening a group's rows as another view. No breadcrumb, and nothing filters the view it came from.

**With "Views and grouping"** (built 2026-11-28 to 2026-11-30; what it settled is Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-28 to 2026-11-30):

- **Decided:** a grouping takes several keys, one row for each combination: `group owner, object_type`.
- **Decided:** a date or a timestamp key takes a period, written after its own key: `group launch_date by year`, and in JSON on the key (`{"column": "launch_date", "period": "year"}`), so two keys can each have one. The periods: `year`, `quarter`, `month`, `week`, `day`, and the cyclic `weekday` and `hour`.
  - **Decided (2026-11-28), built:** the period offered first follows the column's range, which the profile knows (60 years: `year`; three weeks: `day`), and the group editor says why ("the dates span 70 years"). A period's group is drawn as its start date (`2025-01-01`) until the tall table formats dates, set by its host. **Built with "Pivot" (2026-12-06):** a period key is drawn as its period (`2025`, `2025 Q1`, `2025-03`) through the table's date forms, its stored value still its start, which "Show rows" reads.
  - **Decided (2026-11-28):** a timestamp whose type carries a zone is bucketed in UTC, and its key's name says so: DuckDB-Wasm has no ICU, so no zone but UTC can be had (Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-28). A period's group's rows are one filter with the period on it, the grouping's own expression.
- **Decided:** three more summaries beside `count`, `sum`, `avg`, `min`, and `max`: a distinct count, a median, and a count of the values that aren't null. Spelled `distinct(col)`, `median(col)`, and `count(col)` (decided 2026-11-28). Timed in DuckDB-Wasm before they were built, every summary among them: over 42 M rows a grouping took 1.4–10.5 s (`duplicates` of whole rows 39 s), over GCAT 4–24 ms.
- **Already the design's:** a NULL key is a group of its own (its "Show rows" view is `column is null`), `filter` typed in a grouped view filters the grouped table, and a count's share of the total is Grouping 1's share column.
- **Decided:** a group editor in the family of the filter's and the sort's: the keys, a key's period, the values, and from "Pivot" on, the column spread across, with the command it makes in its foot. Built as New view's "Group or pivot…" and a column's "Group by this column…"; the count of rows is a fixed first row; Pivot's part is drawn disabled until "Pivot"; and a second form, keys alone, is "Find duplicates…". No drag-and-drop builder of fields into areas: it would be a second way to do the editor's job.
- **Decided (2026-11-27):** a grouping reads every row in view, in the engine's background, so every other view stays in use while it reads; its view opens at once and shows the task ("A task under way", below). Its timings confirmed the background lane (2026-11-28: a page read during a grouping of 42 M rows took its idle time, 522 ms against 507). Since 2026-11-30 every build, a sort's copy and a filter's index too, takes its turn in one queue, and starts only when its estimated peak in DuckDB's memory fits.
- **A check to keep, for every kind of key** (one, several, a period, NULL): a "Show rows" view's row count equals the count in the group's row. Kept twice: on native DuckDB over GCAT (`just tycho group-check`, every kind of key and period, "Show all rows", and `duplicates`), and through the page in three browsers (`just tycho group`).
- **Decided (2026-11-28), built:** "Show rows" is a group cell's menu's first item ("Show 1,364 rows"), never a button on the hovered row; a grouped view opens sorted by its count, most first; "Show all rows" (`rows all`) opens every row of the groups in view, and `duplicates` is a grouping of the repeated keys with its answer in the log. A grouping that runs DuckDB out of memory is said on its view; a warning before one and recovery after a stopped worker are "When DuckDB runs out".

**With "Pivot"** (built 2026-12-06 to 2026-12-07; what it settled is Tycho's `docs/DECISIONS.md`, "Scope", 2026-12-06 and 2026-12-07):

- **Decided:** a pivot is a grouping with one key spread across the top, and one verb says both: `group owner across launch_date by year sum(mass_kg)`. The menus and the editor say "Pivot", so the word a visitor looks for is there. Dropped: a `pivot` verb, a second spelling of one view; and `by` for the spread column, which already means a key's period.
- **Decided:** the columns are known before the query runs. The spread column's values are read first, at most a cap of them become columns, the rest fold into one "Other" column, and NULL is a column of its own. So the table has its columns before a row arrives, the cap is said before anything is read ("status has 22 values: 22 columns"), and a link reopens the same columns. **Built:** the editor says it once its own read of the values answers, before the press ("orbit has 9 values and nulls in the rows in view: 10 columns"), the profile's count meanwhile; the view's state holds the values chosen, so a view built again after DuckDB stops has the same columns with no second read (a link to a view is "Views kept on the device"). Values carried in a command are untrusted: two the column compares as one are one, and a period's value that isn't its start is refused.
  - **Decided (2026-12-06):** the cap's number, set by memory and the table's width; the values read by a query of their own as the first step of the pivot's task; and the columns' order (Tycho's `docs/DECISIONS.md`, "Scope", 2026-12-06).
- **Decided:** Tycho writes the SQL, never DuckDB's `PIVOT` statement, which picks its columns as it runs and isn't checked under the lockdown. The file's values never become SQL identifiers: the query's columns are `c0`, `c1`, …, each value is in the SQL only as a literal (`filter::literal`, as a filter's is), and the controller gives the table the labels.
  - **Decided (2026-12-06), from timings:** one `GROUP BY` of both keys, then spread, in one statement, its time flat in the columns where an aggregate a column grows with them; a pivot's build admitted by its cells (Tycho's `docs/DECISIONS.md`, "Scope", 2026-12-06, with the numbers).
- **Decided:** "Show rows" on a cell opens the rows of its row's keys and its column's value; a period's is its range. An "Other" cell's rows are every value but the shown ones, so the grammar gains `not in` with this item. SQL's `NOT IN` drops NULLs, which is why NULL is never folded into "Other": the count would stop matching the cell. **Decided (2026-12-06):** Tycho's `not in` ("is none of") keeps NULLs as its `!=` does, written `col IS NULL OR col NOT IN (…)`; "Other"'s rows add `not null`.
- **A cross-tab's header labels are the file's text,** as cell values are. What goes out in the copied context and the capability schema marks them as data, never as column names (decided 2026-12-15: `apps/tycho/docs/DECISIONS.md`, "Scope", "The file's text is marked where a reader sees it…").
- **Decided (2026-11-27), from the boards:** a pivot takes one value. Its cells are shaded by value, on by default, with a switch held in the view's state (in the group editor and on the toolbar's values chip), for a visitor who finds the shading noisy. The shade is the table's `custom-cells`, on a scale that keeps a column that dwarfs the rest from flattening the others (a log scale on the board); text over the darkest fill keeps its contrast. A count of the whole row sits beside the key, before the spread columns, and a zero is drawn muted. **Decided (2026-12-06):** one hue by size, `ln(1 + |v|)` over the largest cell's; an empty cell of a sum or an average is the table's muted NULL; a header that reads as Tycho's own (`NULL`, `Other`) is quoted; a pivot's columns are typed by their labels. "By sign", a second hue for negative cells, is a later setting of the same switch ("More of grouping").
- **Decided, for later ("More of grouping"):**
  - several values, with a header row over each spread value's columns (the table's `group-headers`, built and not yet adopted);
  - a value shown as its share of its row or of its column. It adds grammar and view state, and with the shading on, the shade has to follow what the cell shows;
  - a totals row: **built** (2026-12-08; `apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-07), a grouped or pivoted view's totals over every row its groups hold, drawn by the page under the table rather than on the table's footer row, which it was asked as on 2026-11-27, ahead of "Pivot", and researched with the header strip. A total of an average is the average of every row, not of the groups' averages. **The footer is the view's totals and never a selection's:** a summary of the selected cells (count, sum, average, minimum, maximum) is a line of its own, in the status bar where the selection is named today, so the totals don't vanish when cells are selected;
  - a period spread across the top listing every period in its range, the empty ones too.

**Later, after the first release ("More of grouping"):** a number key in ranges (`group mass_kg by 100`), once the filter preview's histogram is in use; the first N groups and an "Other" row (a grouped view is sorted and scrolled, so its first ten rows are its top ten); a running total and the change from the period before; empty periods filled down the rows; text keys (an email's domain, a URL's host), with the catalog's detected shapes. A pivot's shade "by sign" (a second hue for negative cells, offered where there are any), and, a candidate, a report filter: the source's filters edited from a grouped or pivot's view, every cell built again, never a second meaning of `filter` (Tycho's `docs/DECISIONS.md`, "Scope", 2026-12-06). A computed value before grouping belongs to "Later: checked SQL expressions", and a chart of a grouped view to "Charts".

#### A task under way

Decided 2026-11-27, on [the design canvas](https://claude.ai/artifact/CR8skvUDrUsVxE4zXJtRmK) (Task 1 to 4, at the foot of the Grouping page): one component for every slow task, since a grouping is not the only one. A sort's copy, a filter's index, an export, a pivot, `duplicates`, "Show all rows", and a CSV loading all make a visitor wait on a large file, and an export's progress sat in the status bar, which a phone hasn't.

- **The component:** the task's name ("Grouping by model"), a bar where the whole is known and a ring where it isn't, what's read of the whole, and Stop where stopping does something. Nothing is drawn for a wait under about 0.4 s, so a quick answer never flashes one. **Built** (2026-11-29) with the ring for every task: nothing tells how far a DuckDB query has read, so no task knows its whole yet (Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-29).
- **A new view reads under a haze.** A grouping, a pivot, or "Show all rows" opens its view at once: its columns and placeholder rows, hazed as a dragged file hazes the page, with the task on the haze. Stop closes the view. Its row in the views list shows a ring, and the row's close is its Stop. **Built** for a grouping, `duplicates`, and "Show all rows"; a `duplicates` that finds nothing keeps its haze with its answer and "Close this view".
- **A sort or a filter never hazes the view it's asked of.** The rows stay as they were, and in use, until the answer is ready; the chip that asked carries the ring, and its × stops it. They are the commonest steps there are, and a locked table would make them the costliest on a large file. The cost taken: for the wait, the toolbar says one thing and the rows show another, which the ring says. Not built yet: since 2026-11-30 a sort and a filter are tasks in the one queue, listed in the top bar's list with Stop (a sort's), their view's row a ring and no haze; the chips' ring and a sort's rows kept while it builds are "The chips' wait", the item after "Views and grouping". Today a sort resets the table to placeholders while its copy builds (a filter keeps its rows until its index is ready), so keeping them is the engine's change.
- **Everything running is one press away:** a button in the top bar, there only while a task runs, opens the list of them, each with the component. The same at the desk and at a phone. An export's progress is there, and no longer in the status bar.
- **The log says it in words,** then the result; it holds no bar and no Stop. One place has the control.
- **Within a view the latest step wins:** a sort replaced by another is canceled, and a filter changed under a sort starts the sort again, since a view has only what was asked and what is shown. Nothing queues there.
- **Across views and exports, one slow task runs at a time,** the next waiting its turn and saying what it waits for: DuckDB-Wasm runs on one thread, so two at once each take twice as long. A page read goes ahead of all of them. **Built** (2026-11-28, widened 2026-11-30 to every build in DuckDB): a build starts only when what DuckDB holds plus its estimated peak fits under its limit, and is refused in Tycho's words with what to close when it can't; views sorted alike read one copy; a sort waits 0.5 s before its turn, so a second press replaces it unsent.
- **Later, if use asks for it:** an answer that comes back after the visitor has scrolled or selected isn't shown under them; the chip says it's ready ("Sorted by tokens is ready · Show"). Someone reading rows a minute into a wait may have forgotten the sort, and a table re-sorted under them loses their place. Not built first: it adds a press to the commonest steps, and leaves the toolbar and the rows apart until it's pressed.

#### The column profile's cost

Timed 2026-11-20 to decide whether the table's headers carry a profile of every column (the design session; the decision is Tycho's `docs/DECISIONS.md`, "Scope"). DuckDB-Wasm 1.32.0, the pinned build, under Node 26 on an Apple M1, reading local files; one run each, so sizes, not medians, and a browser tab reading a dropped file is unlikely to be faster. The 1 GB file is the asteroid data 27 times over, which may flatter it.

| What | Asteroids, 38 MB, 1.6 M rows, 18 columns | Asteroids ×27, 1 GB, 42 M rows | Gaia, 1.6 GB, 25 M rows, 11 columns |
|---|---|---|---|
| `SUMMARIZE`, every column | 3.4 s | 89.7 s | 53.5 s |
| Min, max, nulls of every column, by a scan | 0.55 s | 14.9 s | 6.3 s |
| A 20-bin histogram of every number column, one pass | 0.94 s | 25.9 s | 23.3 s |
| The top 5 values of every text column, a pass each | 0.61 s | 12.1 s | none |
| The same three after a filter keeping 2% | 0.7 s in all | 19.7 s in all | not run |
| One number column's histogram | not run | 2.5 s | not run |
| Min, max, nulls of every column, from the Parquet footer (`parquet_metadata`) | not run | 0.24 s | not run |
| Every number column's histogram from a 1% sample (`TABLESAMPLE SYSTEM`) | not run | 3.1 s, against 30.0 s for every row | not run |

What follows from it:

- **Decided (2026-11-20):** an exact profile of every column is ruled out for the files Tycho exists for: half a minute or more on open, about 20 s after each filter.
- **Decided (2026-11-20):** the profile is drawn in three stages, each replacing the last in place: at once, the range and null count from the footer over placeholder bars; soon, the shape from a sample, muted and marked as sampled; then every row, for a column the visitor opens (2.5 s on 1 GB) or a small file. A filter change waits for a pause, cancels what's in flight, and starts again from the sample. Only columns in sight are profiled.
- **Decided (2026-11-20):** it is built in the columns panel first. The strip under the headers is the same numbers drawn smaller, and is asked of the tall table only once the panel's profile proves fast enough in use. *The strip was asked on 2026-11-27 and ended the same day, timed (below).*
- **Decided (2026-11-20):** before the graphic is given up as too slow, a session of its own tries to make the sample faster and smarter; only if that fails does the graphic leave the panel, the figures staying. The profile is closer to an infographic than a measurement, so an estimate that is quick beats an exact shape that is late.
- **Answered (2026-11-27): the session wasn't needed for the panel.** Judged on the build: an estimate from a ~200k-row sample in ~2 s and every row's figures in ~5 s on 42 M rows, GCAT exact at once (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-11-27). The starting points below stay for the header strip, whose every column at once is the costly case, and for a file where the sample proves slow.
- **Starting points**, none tested:
  - Parquet's row-group statistics: each group records its range and row count, so spreading each group's count across its range gives a rough histogram with no scan.
  - Timestamps: files are often written in time order, so the row groups' ranges alone may give a near-exact histogram over time.
  - Text with few values: Parquet stores these as a dictionary, so the distinct values can be read from the dictionary pages, not the rows.
  - Distinct counts: DuckDB's approximate counter, far cheaper than an exact one.
  - A time budget for each profile query, as Datasette gives its facets: one that runs over is dropped, and what the sample gave stays.
  - A CSV held in memory has no footer and no row groups: what its first stage shows.
- **Answered by the build (2026-11-27):** a profile query and the table's page reads share one engine, so a profile runs in the engine's background lane, polled only while no page read is out, in short slices; a page beside it reads about as fast as one alone (the engine's `docs/DECISIONS.md`, "Engine and bridge", 2026-11-27).
- How others do it (from memory, 2026-11-20, not checked): Hugging Face's dataset viewer and Kaggle profile on a server when a dataset is uploaded; Observable's table summarizes rows already in memory; Quak, Mosaic, Positron's data explorer, and Rill push a binned query per column to a database as columns come into view. Tycho, with no server, is in the last group.

**The header strip's case, timed 2026-11-27** (the tall table's research for its column summaries, root [`docs/research/tall-table-features.md`](tall-table-features.md), "Column summaries in the header, and the footer row"): every column in a 1440 px view at once, on Tycho's release build in headless Chromium, through `?bench`'s bridge, an Apple M1, one run each but the narrow pass's three. The view is the ten columns that start within 1,400 px with the panels closed (four numbers, three text columns with few values, three with many); "all" is the file's 18. The filter is `class = 'MCA'`, as a `CASE`. Bins are 16, over the footer's range (a time's by a scan: 1.5–1.7 s each on ×27).

| What | ×3 (4.7 M rows, 154 row groups), all 18 | ×27 (42.3 M rows, 1,378 row groups), the 10 in view | ×27, all 18 |
|---|---|---|---|
| The footer's range and nulls, every column | 18 ms | 0.10 s (0.26 s in a second run) | 0.26 s |
| Row-group statistics, the number columns | 17 ms | 93 ms | 0.11 s |
| Their rough histogram against every row's (total variation: 0 the same, 1 disjoint) | 0.03 `spkid`, 0.05 `per_y`, 0.10–0.26 four more, 0.63–0.89 `H`, `e`, `i`, `q` | the same | the same |
| A sample's shape, a query a column, in turn | 3.4 s | 20.5 s | 29.0 s |
| The same, one pass for every column | 2.8 s | 17.2 s | 24.7 s |
| The same with the filter: in turn / one pass | 4.1 s / 3.1 s | 24.6 s / 16.8 s | 39.9 s / 23.8 s |
| One pass over the sample without the many-valued text columns (median of three; the first run 7.7 s and 17.9 s) | not run | 5.8 s, 7 columns; filtered 5.8 s | 12.5 s, 15 columns; filtered 12.7 s |
| Each text column's distinct values in the first 102,400 rows (`file_row_number`), one query | not run | 0.29 s | 0.29 s |
| Every row's shape: in turn / one pass / one pass filtered | 6.7 s / 8.0 s / 6.4 s | 26.7 s / 31.9 s / 23.9 s | 59.6 s / 71.1 s / 55.0 s |
| `approx_count_distinct` against `count(DISTINCT …)`, every row: `full_name`, `pdes`, `name` | `full_name` +13% (1,776,470 against 1,567,523), 0.65 s against 1.1 s; `pdes` +4%; `name` +9% | 5.7 s against 7.1 s; 5.3 against 6.2 s; 0.8 against 0.9 s | the same |
| Tycho's own profile of every column (`__tychoProfileAsk`, its background lane): every sample / every row | 10.0 s / 15.0 s | 42.1 s / 58.7 s | 82.1 s / past 100 s |
| A page read alone, then beside the exact one pass in the background | 4–36 ms; 35–150 ms | 0.50–0.51 s; 0.54–0.73 s | 0.49–0.53 s; 0.50–0.66 s |

- **What the starting points above came to:** row-group statistics make a histogram only of a column the file is written in order of (`spkid` here; a time-ordered file's time); every other column's groups span its range. A dictionary's values can't be read through SQL (`parquet_metadata` says which columns have one), and the many-valued text columns are `PLAIN` here. The approximate distinct count costs most of an exact one on these columns, 4–13% off. The time budget wasn't needed to see it: a sample of a many-valued text column is 5–6 s alone.
- **Decided (2026-11-27): the header strip is ended,** by the owner, with these numbers: as the panel's profile it takes 42 s to every sample in view, and a narrower form (the many-valued text columns a note from the first rows, one pass for the rest) ~6 s. The profile stays in the columns panel (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-11-27).

### 4. The thread

- **Decided (2026-11-20):** a log with history and scroll, as a tab of the collapsible panel at the right, and the input apart from it: a command bar at the top center (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-11-20). First planned as one panel at the left with the input beside it.
- **Decided:** the input and the replies are DOM beside the canvas.
- **Decided:** it is a log of requests and Tycho's replies, not a conversation with a model. Every action lands in it, clicks included, so a menu click shows the command it made. A reply is the new row count, a small answer, or an error.
- **Decided (2026-11-24):** each entry is a view state, so an old entry can be returned to: history and undo (Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-24). Built with the command bar.
- **Decided (2026-11-24):** the logic stays in Rust (the controller parses and replies); the DOM side only shows the thread. This is an exception to "everything on the canvas", to be logged as a decision with its reason: text entry, selection, Ctrl+F, screen readers, and agents all need the DOM. *Taken further since:* only the table is canvas (Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-20), and the page's frame already works this way, its words written in Rust and drawn by the page (2026-11-23, "The page owns the page's events; the app owns what they mean"). Taken for the thread when the command bar was built (Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-24): the controller parses, completes, runs, and replies, and the page draws the bar and the log.
- **Decided:** the thread's input takes commands and actions, never SQL. SQL gets an editor of its own (many lines, its own errors, its own results), a later goal, with the engine's lockdown under it.
- **Decided (2026-11-20):** the input is a command bar with completion, not a chat box. Tycho holds no model, so its input can't read natural language: that goes to the visitor's assistant, and an action comes back. A box that looks like a chat invites a sentence and answers with a parse error; the bar answers a sentence by saying what it takes and offering the context to copy.
- **Decided (2026-11-20):** it is named "Log", which says "not a chat" better than styling can.
- **Decided (2026-11-20):** no chat layout, which would suggest someone is answering. The log's foot says the replies are Tycho's own and that nothing is sent to a model.

### 5. How an LLM reaches it

- **Decided:** the clipboard. A "copy context" button gives the visitor a text for their own assistant; they paste its reply into the input.
- **Decided:** browser agents. The visitor's agent reads the instructions and drives the same input.
- **Proposed:** the instructions also live on the page (a section or a linked text file), so an agent finds them without a copy.
- **Proposed:** both routes use the one input and the one validation path. An agent can't read a canvas, so it reads the thread's replies.
- **Open:** a tool surface registered with the browser (the WebMCP proposal), and a model that runs on the visitor's device. Both need research into what browsers ship today.
- **Proposed, ruled out:** a server-side MCP (the data is in the visitor's tab) and a local bridge to a desktop client (a page talking to localhost is its own risk).

### 6. Opening a file

- Drop a CSV or Parquet file: built.
- **Decided:** JSONL joins them.
- **Decided:** more than one file: several opened together, a dataset split across many files opened as one, and joins between them. Its shape is open (what a join looks like in the view state and the catalog), and it comes after the single-file app works.
- **Decided:** open from a URL. **Built (2026-12-12):** a Parquet file's `https://` address pasted on the first screen or the top bar's box, read by range on the page in its remote state; what a host must answer and what a read costs are the engine's README's limits and Tycho's README's.
- **Decided:** Parquet only, read by range: the footer and then only the row groups in view, as the samples are today, so part of a huge remote file opens quickly (a file on Hugging Face, say: its `resolve` URL answers a cross-origin request and redirects, for some files to another host, which answers `206` with a cross-origin answer; each read pays that redirect, and no preflight is sent for a simple range). What the engine needs of any host is narrower than "allows cross-origin reads": a ranged `HEAD` answered with 206, and `Content-Range` exposed to the page, since that is how it sizes the file (`engines/duckdb/CLAUDE.md`; `remoteSize` in the engine's `engine.ts`). Tried in three browsers on 2026-12-10: Hugging Face answers that `HEAD` with a 200, so its file registered and its first query failed; **built since** (2026-12-10, `engines/duckdb/docs/DECISIONS.md`): where the `HEAD` isn't a 206 the engine asks a `GET` of the first bytes, and the worker answers DuckDB the same way, so Hugging Face's file opens. A remote CSV has no index and isn't offered.
- **Decided (2026-12-10):** no proxy through our Worker (the data would pass through us). The remote host must allow cross-origin reads, and the page says so when one doesn't.
- **Decided (2026-12-10), over the route proposed here before:** no route. The page starts strict and connects to nothing but Tycho; the first URL asks once, and the page reloads into a remote state the visitor chose, where it may read from any `https` host and a file from the device opens beside a remote one. A globe beside the theme button says so and turns it off. A route of its own was set aside because it shares the origin's storage with the strict page, which no policy parts, and takes no dropped file (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-10; what it hands the policy: "Trust", below). The engine's lockdown holds either way: a remote file is registered under the allowed directory and read by that name, and a query that names a host is refused, tried in three browsers.

#### A CSV read wrongly

Planned 2026-11-27 (`apps/tycho/docs/DECISIONS.md`, "Scope"). Today the dialect and the types come from one `sniff_csv` of the first chunk, and a later value that doesn't fit widens its column to text. What's left is the guess that parses and is wrong.

**Built 2026-12-08** (`apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-08; the app's README, "Reading a CSV: limits"): the facts in the file's menu, "Read it differently…" and the verb `read`, each correction the sniffer asked again of the first chunk with `read_csv`'s own option (the proposal below held: Tycho parses nothing, and the record boundaries move with the delimiter and the quote alone), a column of zeros kept as text by the sniffer itself and said at the opening, every chunk guarded against zeros that come later, a date column both orders read said at the opening, a read again as a step `undo` takes back with the views kept, the corrections in the view state's source, and the two refusals. What the bullets below left open was decided there. Not built: a link's source read with its corrections ("Views kept on the device"), and other encodings.

- **Decided:** the visitor sees what was chosen and can correct it: a column read as text, dates day-first, a decimal comma, the delimiter, the header row. The file is then read again from its start, as a task.
- **Decided:** the corrections are part of the view state's source, so a link to the view asks for the file and reads it the same way; without them a filter on `zip = '02134'` would meet a number column.
- **Proposed:** they are `read_csv`'s own options (`types`, `dateformat`, `delim`, `header`) over the sniffer's answer, so nothing new is parsed by Tycho; the scanner's record boundaries don't depend on them, the quote aside.
- **Decided (2026-11-27, from the boards):** a column whose values start with zeros is kept as text by Tycho, over the sniffer's guess, and the opening's log entry says so with the way back; the table never shows 2134 for 02134. It is decided on the first chunk's text, where the sniffer's types are, so the file is read once.
- **Decided (2026-11-27, from the boards):** a correction is a step in the log, undone by `undo` (another whole read), and the views are kept.
- **Open:** the test's edges (how many values, a lone "0", a sign, a decimal point); a date column where both readings parse, which nothing notices yet; and a filter or a grouping on a column whose type a correction changes.
- **Deferred:** other encodings. The scanner finds record boundaries in bytes, so UTF-16 is its own work, and DuckDB reads only a few encodings without an extension. Until then a file that isn't UTF-8 is refused with the way on, and so is a spreadsheet's file: save a UTF-8 CSV from the spreadsheet app in use.
- **To research, after the first release:** a spreadsheet's file opened. Whether DuckDB's Excel reader runs in DuckDB-Wasm, what it weighs, and how it loads when the lockdown refuses `LOAD` after the lock (before it for every visitor, or the engine started again for such a file); a workbook's sheets would each be a source. No `.xlsx` is exported.

#### Two files compared

- **Decided (2026-11-27):** named within "more than one file": the rows only in one, only in the other, and those whose values differ, matched on a key. Its shape waits for a join's. A join that adds a column from another file is a lookup in the menus and the help.

### 7. Trust

- **Decided (long-term):** a collapsible panel, a small `htop` for the page, showing what comes in and what goes out, for visitors who won't open devtools. The observation panel's bytes-read and waterfall rows are its start.
- **Proposed:** two guarantees that don't depend on believing the panel. A Content-Security-Policy that allows connections only to Tycho's origin, enforced by the browser and readable in the response headers. And working offline: once loaded, with a dropped file, nothing needs the network.
- **Proposed:** the policy ships with the first release, not after it. The input exists from the moment the thread does, and an agent types wherever a person types, so a release without the policy is drivable with one of the three layers missing. Offline and the panel can follow.
- **Kirkwood shares the origin** (`tycho.seiza.io/kirkwood`, a Worker of its own): "only Tycho's origin" still reaches Kirkwood's Worker, and anything Tycho saves in the browser's storage is readable by Kirkwood's page. Both are ours, so it's a limit to state, not a hole: the policy can name Tycho's own paths, and a saved view is either accepted as shared or Kirkwood moves to a hostname of its own (which reopens the root's hosting decision). **Settled 2026-11-23:** Kirkwood moved to `kirkwood.seiza.io`, so Tycho's origin is its own (root `docs/DECISIONS.md`, "Hosting").
- **Open:** what the policy must allow for DuckDB-Wasm's worker, wasm, and extensions.
- **What "Open from a URL" hands it (decided 2026-12-10; `apps/tycho/docs/DECISIONS.md`, "Scope"):** no route. One page in two states, and one bit between them:
  - **Strict, the default:** the page as it was. It makes none of the requests below, and its policy can be `connect-src 'self'`.
  - **Remote, the visitor's choice:** turned on by the ask at the first URL, off from the globe's menu, each a navigation to an endpoint of the Worker's, which sets or clears a cookie (`__Host-`, `HttpOnly`, `SameSite=Strict`, lasting) and serves the page marked with its state. The page can't read or set the cookie; what else could turn it on (a script navigating while a press is still fresh, a form posted from another origin) is Trust's to try and to close. **As built (2026-12-11):** each endpoint takes a form's `POST` alone and refuses one the browser doesn't say came from Tycho's own page (`Sec-Fetch-Site: same-origin`, and `Origin` where sent); `apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-11, "The switch, as built…".
  - **The requests the remote state adds,** all to the host of an address the visitor opened, or to where that host redirects (Hugging Face's `resolve` address answered a 302 to `us.aws.cdn.hf.co`, a host that varies; a page can't learn a redirect's host, so no list of hosts can be written): **from the page,** the probe (a ranged `HEAD`; where that isn't a 206, a `GET` of the first bytes) and one `GET` of the last eight bytes; **from DuckDB's worker,** a ranged `HEAD` and synchronous range `GET`s. No request carries credentials, none is sent before the visitor's press, and no preflight is sent (a simple range is a safelisted header). **Built as listed (2026-12-12):** Tycho's `perf/remote.ts` hears every request in three browsers, none to another origin and none to the host before a press.
  - **What a `connect-src` could say for them:** `'self' https:`, plus `http://localhost:*` and `http://127.0.0.1:*` (a loopback address is taken in every build). It can't name a host: the address rides after the `#`, which the Worker never sees, and a redirect's host is unknown to everyone. Narrowing it in the page (a `<meta>` policy naming the one host once the address is read) fails on the same redirect. `Referrer-Policy: no-referrer` keeps the page's address, which holds the file's, from every host.
  - **What the remote state gives up, to be said by the panel:** a file from the device, open there, sits on a page that may reach any `https` host; the origin's storage is one, in either state.
- **What the clipboard and agent routes hand it (written as proposals 2026-12-15 and decided that day, as proposed but that the ask over an open file has Enter opening and Escape keeping: `apps/tycho/docs/DECISIONS.md`, "Scope"; [`tycho-instructions.md`](tycho-instructions.md)):**
  - **The requests the routes add: one, and never the page's.** The instructions' file (proposed at `/llms.txt`, and the action's schema at `/llms-actions.json` beside it) is a `GET` to Tycho's own origin, made by an agent or a crawler. The page links to it and never requests it, so the strict policy stays `connect-src 'self'` and would hold at `'none'` as far as these routes go.
  - **A copied context and a pasted action make no request from the page.** The context is written from what the workbench holds; the action goes through the grammar. The clipboard is the only way out, by the visitor's own press.
  - **The context names the instructions' address,** so an assistant's own servers may fetch it: a request to Tycho's origin from elsewhere, carrying nothing of the visitor's but that an assistant was given a context. The zone's WAF rules and rate limit meet it at "Ship the rebuild" (one more path in the host's allowlist); whether the address is worth that in the context is decided with the context's contents. No context holds a remote file's own address.
  - **What an agent's presence changes that the policy can't see:** an agent or an extension reads what the page shows and sends it by its own requests, not the page's. In the trial one agent reported the page's address and the file's row count to its maker. An agent that reads screenshots reads the table's cells too. The panel and `README.md` say so; no directive covers it.
  - **An address typed by an agent, on the page in its remote state:** an agent steered by a cell's text can type an address of the cell's writing, query included, and the page asks that `https` host with no press; `connect-src` can't name hosts there (above), so the policy doesn't bound it. What does: the switch being the visitor's own, and, decided, an ask in either state when a file is open. The request carries no credentials and nothing of the open file, but its path and query can carry what the agent read.
  - **A tool surface or a browser's model: nothing, as proposed** (neither is built). If the forms kept a tool surface: a tool's function is the page's script and fetches nothing; a trial's token is a `<meta>` or a response header; a `Permissions-Policy` naming `tools` would be Tycho's to send. A browser's model is downloaded by the browser, outside the page's policy.

### 8. Samples

- **Decided:** the Gaia sample leaves Tycho's R2. Kirkwood is unaffected in production: it has a bucket of its own and ships `stars.bin`. Its `data/stars.ts` builds that file from the local Gaia Parquet that `just tycho data gaia` makes, so the Gaia fetch and prep scripts stay (or move to Kirkwood) even after the sample button goes.
- **Decided:** the sample is downloaded whole, after first paint and on the visitor's click, and read from memory. It isn't read by range over the network: range reads are for Parquet files opened from a URL ("Opening a file"), and are tested locally against a server that answers ranges.
- **Decided:** so the sample is a static asset under the Workers per-file limit (25 MiB on every plan, confirmed 2026-11-17 against Cloudflare's limits page; a larger file fails the deploy), and the samples leave R2. **The bucket itself stays, for these alone (decided 2026-11-21; what was weighed):** it also holds DuckDB-Wasm's two wasm bundles (33 and 38 MiB, over the limit; only their `.br`, 5 and 6 MiB, are static assets), which the Worker serves to a browser that doesn't take br (`apps/tycho/docs/hosting.md`). Either the bucket stays for those two files alone, or they get a home under the limit (a gzip copy as a static asset, say, which every browser takes). The Worker keeps the headers and the pause switch.
- **Decided:** the sample should show the feature set at its best. The asteroids alone are a dull table.
- **Proposed:** what a good sample has: text, categories, timestamps, numbers, and nulls, so every catalog entry has something to do; a known story a visitor can find; a license that allows re-hosting; and a size under the static-asset limit.
- **Decided (2026-11-21):** the sample is GCAT, the catalog of every object launched to orbit, as one file: [`tycho-sample.md`](tycho-sample.md) holds the reasons, the columns, and the build's spec. What was open until then: which data. A subset of Gaia that keeps the star map (the stars within 100 parsecs draw the color-magnitude diagram once charts exist; it needs a new fetch, since today's extract holds only bright stars), or a set with more text and dates (a catalog of every object launched to orbit, exoplanets, earthquakes). Possibly two samples: one rich in types, one for charts. Its own research.
- Today's `asteroids.parquet` is 37.7 MB, over that limit as it stands. **It stays as a build input whatever the sample becomes:** the observatory's `data/prep.ts` builds its base-level file from `apps/tycho/data/asteroids.parquet` and checks its SHA-256 against Tycho's `MANIFEST.json`, so the asteroid fetch, its prep, and its manifest entry stay where they are or move to the observatory with that script.

### 9. Charts

- **Decided:** a goal: "view my query as a chart". It gets a planning session of its own, which starts from the decision it reopens: "Tycho builds no plot" (root `docs/DECISIONS.md`, "Repo structure", 2026-11-10) and the research behind it ([`density-plot.md`](density-plot.md)).
- **Proposed:** a chart is another view of the same view state, and one more catalog entry. Two sizes to separate then: a chart of an aggregate (the profile's histogram is the first), and a plot of every row on the GPU.

### 10. Later: checked SQL expressions, before a SQL editor

- **Decided:** explored before Tycho reaches for a full SQL editor, in an ideation session of its own when its turn comes. What follows is the starting point for that session, not a spec.
- **What it adds:** the catalog's actions compose (several filters, a sort, a column list), and what they can't say is narrow: a computed value (mass divided by diameter), a compound condition (nested and/or), anything across two files. An action could carry a SQL *expression* in a slot, a filter's condition or a computed column, never a whole statement. Models already write SQL expressions well, so nothing new has to be taught to them.
- **How it's checked:** by its structure, before it runs. DuckDB parses a query into a tree without running it (`json_serialize_sql`), and Tycho walks that tree. Using DuckDB's own parser matters: a parser of ours could read a query differently than DuckDB does, and that difference is how such checks get bypassed.
- **What the check must hold to:**
  - Default-deny: a short list of allowed node types and functions, everything else refused, subqueries included (a condition can hide one that reads a URL).
  - The expression is wrapped in a statement Tycho writes, and the whole must parse as exactly one statement, so an expression can't close ours and start its own.
  - The tree's format isn't a stable interface: a fixture test at each DuckDB-Wasm bump.
  - One allowlist for everyone. The input can't tell who typed.
- **To check first:** whether `json_serialize_sql` works in DuckDB-Wasm. It is in the JSON extension, which Tycho would serve from its own origin as the engine does its others, and which must load before the lockdown: an extension can't load after it.
- **What it touches:** "the thread's input never takes SQL" becomes "never a statement", since `filter mass / diameter > 2` carries an expression. The engine's lockdown stays under it as the second layer.

### 11. Later: a SQL editor

- **Decided:** a later goal, after checked expressions have been explored, and only once the engine's lockdown is proven: with full SQL the grammar is a convenience and the lockdown is the defense.
- On the strict page (every page, until a visitor lets it read from other sites) the connection policy is behind the lockdown, but it still allows requests to Tycho's own origin, so a leak could land in our Worker's logs: the lockdown has to hold for our sake too.
- A query's result isn't a view of the file. The likely shape: the result becomes a new source, which the controller filters and sorts as usual.

## Who it's for

[`apps/tycho/docs/personas.md`](../../apps/tycho/docs/personas.md) holds the people Tycho is built for (the quick checker, the ML engineer, the investigator), what each needs, and why anyone exports. It is kept apart from the PLAN on purpose: a reference to come back to while building, in the people's terms, with no feature states in it. Five of the tools above came out of it: filter by a cell, the row detail view, the view copied as SQL, JSONL, and more than one file.

- **Decided:** the first release is built for the quick checker. What the other two need sits on what that person needs (filter, profile, group, export), so nothing built for them is wasted. The ML engineer is second (JSONL, the row detail view, nested values: contained work); the investigator third (several files, joins, fuzzy matching: the largest).

## What it needs from elsewhere

- **The tall table:** `replace_rows`, then column filtering, global filtering, find, and column visibility. Tycho becomes the host waiting on them, which the table's PLAN should record.
- **The engine:** the `WHERE` and `ORDER BY` behind the table's source, export, the profile queries, remote files beyond the samples, and the lockdown settings (built 2026-11-23).
- **The page's technology:** static and prerendered, plain TypeScript for the thread to start. A framework (React with TanStack, or another) is measured only if the page's DOM state grows enough to need one. **Decided** that this is measured, not assumed. **Measured and decided 2026-11-23:** React with shadcn's components on Base UI and Tailwind, loaded after the first frame, the frame prerendered and run by plain TypeScript until then (Tycho's `docs/DECISIONS.md`, "Scope", 2026-11-23).
