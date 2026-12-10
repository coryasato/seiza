---
paths:
  - "apps/tycho/crate/src/export.rs"
  - "apps/tycho/crate/src/export/**"
  - "apps/tycho/crate/src/workbench/exporting.rs"
  - "apps/tycho/web/src/frame/export.ts"
  - "apps/tycho/data/export-check.ts"
  - "apps/tycho/perf/export.ts"
  - "apps/tycho/web/src/frame/share.tsx"
---

# Export and the view as SQL (Tycho)

The view in front written as a file, CSV or Parquet, and the same view as SQL text; Share's menu; their checks. Its verbs, `export` and `sql`, are the command bar's (`.claude/rules/tycho/command.md`). Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/export.rs` is pure** (natively tested): it writes SQL and reads answers, and the workbench runs them. Why each choice: `docs/DECISIONS.md`, "Scope", 2026-12-09.
- **The file is one `COPY` of what the view already built** (`copy_sql`), its rows the engine's `ViewRows::whole_sql` in the view's order with no `ORDER BY`, its columns those drawn under their headers (`columns`). Never write the export's rows another way: what a page reads and what the file holds must stay one relation.
- **The CSV's estimate samples the view's first rows as a page reads them** (`ViewRows::range_rows`, a filter's through its index), never `whole_sql`, whose filter scans the whole file before its `LIMIT` is met (`csv_sample_sql`).
- **Its words are `export.rs`'s too:** the log's entry as it goes (`Said`: waiting, writing with its bytes, saved, stopped, failed; a kept copy's "Save again" gone, `COPY_GONE`), the task's line (`task_reads`, `progress_words`, in the estimate's unit), and Share's items (`item`, `Item`: the rows, "about" a size or "smaller than the CSV", the spreadsheet's line, the room's refusal).
- **The workbench runs it as a task** (`crate/src/workbench/exporting.rs`; `.claude/rules/tycho/tasks.md`): the press (the command's run, `Workbench::export`) reads the storage first if it isn't yet (the route), opens the save dialog where the browser has one (a cancel logs nothing; one the browser refuses downloads instead), waits out a sort of its view still held (`sort_held`), then logs its entry and queues it; **at its turn** it's admitted, writes the view's rows as they stand then (`export_rows`) **in the engine's background lane**, so page reads go first, to a file of the browser's storage the page made and DuckDB holds registered, its bytes read every 250 ms through the page's handle (`watch_bytes`), or with no storage to DuckDB's own file system, read out after; DuckDB drops the name however it ends, then the page saves. **Whatever ends it, nothing is left:** a running one's `Written` holds its stored file for the cleanup, its future's own or, after DuckDB stopped, `forget_tasks`'. A downloaded file's stored copy is kept for "Save again" (`Kept`, the log's `keep`) until the next export, the file's close (`close_current`), or the next start (the page's sweep).
- **The estimates of the shown view are read as what they'd write changes** (`sync_export`, every render, by a cheap `Gate`, then the relation and columns themselves, `Key`), in the background lane: the CSV's sample through `range_rows` (a filter's bounds first), the Parquet file's footer only for a view of a Parquet file's own rows. With the storage's room (the page's, read with them, at a file's open, after each export, and as Share's menu opens, `App.export_room`) they're the catalog's `ExportFacts` (the plan refuses a format over its room, `room_refusal`) and the frame's `export` (`ExportView`: Share's items, the views being written, the question, the live region's news).
- **Closing an exporting view or opening another file asks first.** The page asks where the press is (Close, Close all, the Engine tab, the file dialog, the sample) from the frame's `export.writing`; `undo` of the step that opened an exporting view (`Held::Undo`, its view's exports alone) and a file dropped on the page that would open (after the sniff and the size check) are held in the crate (`Held`), the question dropped with its notice, its exports, or its file, asked in the notice (`About::StopExport`, "Stop it"), and answered by `App.export_stop_answer`. A close that goes ahead stops the export.
- **The copied SQL** (`as_sql`) reads the file by its own name; its `ORDER BY` reads through the relation's name wherever a column's header would shadow a sorted column's name, since DuckDB binds an `ORDER BY` name to the select list's aliases first. `sql` is refused for a CSV whose read stopped part way (`Workbench::view_sql`).

## On the page (`web/src/frame/`)

- **`export.ts` is the page's half,** what only a page can touch: the storage's directory `tycho-export/`, each file held under a `navigator.locks` lock named for it while this tab writes or keeps it, the save dialog, the copy to a picked file (`pipeTo`), the download, the byte-order mark put before a CSV on every path, the prompt on leaving while a file is written (`exportWriting`), and, after the first frame, the sweep of files no tab holds. The app calls it through the frame's sink (`frameSink`'s `export*`, `frame.rs`'s `Frame`).
- **Share** (`web/src/frame/share.tsx`): its items, their lines, and the refusing panel are the frame's `export` (every word the crate's); an export's press runs the command a click runs (`export csv`), the one path; "Copy as SQL" writes the clipboard in the press's own task (`App.view_sql`), and where the browser refuses it, `sql` puts the SQL in the log. The panel never holds a name: it saves nothing while refused. At a phone Share is the top bar's icon and its menu a sheet.

## Its checks

- **Export through the page** (`just tycho export [url] [--only shapes,odd,long,nostore,phone] [--browsers …]`, `perf/export.ts`; steps in its header): in three browsers, on profiles on disk, every path a visitor takes, each saved file read on native DuckDB against the rows the view's copied SQL gives over the same file; the save dialog, the clipboard, the storage's quota, and its refusal are stubbed by an init script, and the real dialog, a private window, and a spreadsheet are read by hand. `long` and `nostore` need `data/drop/asteroids-x3.parquet`. Run it on the release build after a change to `exporting.rs`, `export.ts`, `share.tsx`, the task queue, or the questions before a close.
- **An export on native DuckDB** (`just tycho export-check`, `data/export-check.ts` over the cases `export/check.rs` prints; steps in its header): each case's files read back against the view's rows, its copied SQL against the same rows, its estimates against the sizes written. Run it after a change to `crate/src/export.rs`, a grouping's SQL, or the engine's `whole_sql`. A new shape of view is a case in `check.rs`'s `cases`.
