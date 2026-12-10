---
paths:
  - "apps/tycho/crate/src/export.rs"
  - "apps/tycho/crate/src/export/**"
  - "apps/tycho/data/export-check.ts"
---

# Export and the view as SQL (Tycho)

The view in front written as a file, CSV or Parquet, and the same view as SQL text; their check. Its verbs, `export` and `sql`, are the command bar's (`.claude/rules/tycho/command.md`). Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/export.rs` is pure** (natively tested): it writes SQL and reads answers, and the workbench runs them. Why each choice: `docs/DECISIONS.md`, "Scope", 2026-12-09.
- **The file is one `COPY` of what the view already built** (`copy_sql`), its rows the engine's `ViewRows::whole_sql` in the view's order with no `ORDER BY`, its columns those drawn under their headers (`columns`). Never write the export's rows another way: what a page reads and what the file holds must stay one relation.
- **The CSV's estimate samples the view's first rows as a page reads them** (`ViewRows::range_rows`, a filter's through its index), never `whole_sql`, whose filter scans the whole file before its `LIMIT` is met (`csv_sample_sql`).
- **The copied SQL** (`as_sql`) reads the file by its own name; its `ORDER BY` reads through the relation's name wherever a column's header would shadow a sorted column's name, since DuckDB binds an `ORDER BY` name to the select list's aliases first. `sql` is refused for a CSV whose read stopped part way (`Workbench::view_sql`).

## Its check

- **An export on native DuckDB** (`just tycho export-check`, `data/export-check.ts` over the cases `export/check.rs` prints; steps in its header): each case's files read back against the view's rows, its copied SQL against the same rows, its estimates against the sizes written. Run it after a change to `crate/src/export.rs`, a grouping's SQL, or the engine's `whole_sql`. A new shape of view is a case in `check.rs`'s `cases`.
