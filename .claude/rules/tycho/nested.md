---
paths:
  - "apps/tycho/crate/src/nested.rs"
  - "apps/tycho/crate/src/nested/**"
  - "apps/tycho/crate/src/profile/nested.rs"
  - "apps/tycho/crate/src/workbench/nesting.rs"
  - "apps/tycho/web/src/frame/nested.tsx"
  - "apps/tycho/web/src/frame/rowview.tsx"
  - "apps/tycho/data/nested-check.ts"
  - "apps/tycho/data/nested_files.ts"
  - "apps/tycho/perf/nested.ts"
  - "apps/tycho/perf/nested-text.ts"
  - "apps/tycho/perf/nested-tree.ts"
---

# Nested values (Tycho)

A list, an object, a map, a union, or a `JSON` value, from a Parquet or a JSON Lines file: the kind its column is, the text its pages read, one value read whole for the Row tab's tree, and their checks. What each feature does with such a column is that feature's rule: the profile (`profile.md`), what tells two values apart (`grouping.md`), the filter editor (`find-filter.md`), an export (`export.md`), the copied context (`instructions.md`), each in `.claude/rules/tycho/`. Why each choice: `docs/DECISIONS.md`, "Scope", 2026-12-20 and 2026-12-21; the figures behind them, the notes (`docs/research/tycho-nested.md` at the repo root). Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **A nested column is a kind of its own** (`filter::Kind::Nested`, by its type alone; what its type holds, `nested::Shape`; `docs/DECISIONS.md`, "Scope", 2026-12-21). It's filtered, found, kept, and spread as text, so **ask `Kind::is_text`, never `== Kind::Text`,** which passes over it in silence; a new feature says what it does on one, tested over `nested::TYPES`. **It has no sort, refused a column at a time** (`Controller::no_order`, `sorts_by`; `unsortable` is the whole view's): the plan, the completion, the table's arrow, and a sort's build ask it, a state that sorts by one is refused (`Refused::Sort`), and a written view that does is a misfit (`written::Misfit::Sort`). A grouping's table keeps a nested key's type though it holds its text, so all of this holds there too. The page is told the type as `nested` (`table::type_name`).
- **A nested column's pages read its text** (`crate/src/nested.rs`; `docs/DECISIONS.md`, "Scope", 2026-12-20): the controller's `TableCalls` carry `texts`, a `REPLACE` of each nested column's cast cut at `row::MOST_CHARS` and one more, and every way a table gets its columns hands it to the view (`table::new`, `TableCalls::apply` and `arrange`, through `table::Paged::set_texts`), which writes it into every page read and a row read outside the table: over the source's page SQL (none over `view_rows::NO_ROWS`, a source with nothing to read yet), into a filter's slice and a sort's copy's page. A build, a range read as one relation (the selection's summary), and an export never read through it: they read the value itself, or its whole text where values are told apart (`nested::key_sql`, `.claude/rules/tycho/grouping.md`). A new way a page is read goes through `ViewRows::read_with`, or its nested cells show the type's name.
- **A nested value read whole** (`crate/src/nested/tree.rs`, `nested/types.rs`): one row's query (`row_sql`), a level's lines, a long text, and the copy, for the Row tab's tree. **A level is split by its own reader, never `serde_json`,** which refuses the `NaN` DuckDB keeps in a `JSON` column; what a leaf is comes from the column's type, never from the JSON's quotes.
- **The Row tab holds one row's nested values at a time** (`crate/src/nested/whole.rs`, `Whole`: pure, natively tested, every line and button of a value with no tree written there; `workbench/nesting.rs` makes its read and drops it). A row the table holds answers its values at once and its trees apart (`Rows::read_whole`); any other row is one query for both (`Rows::read_beside`), asked of the ledger as a page. The next row's read cancels the last in DuckDB, and an answer to any but the last changes nothing. It's dropped with its rows (`sync_nesting`), its row, or its file, and read again where the columns that have trees changed (a JSON Lines column widened). Only a value that isn't NULL and isn't a plain `JSON` one is read; a grouping's table opens a `JSON` key alone. **A remote row is read whole only under a live grant of its row group** (`Consent::read_again`, which asks nothing, whatever the size); its press allows that group (`allow_again`). A copy waits for the read out, and never fetches; one of a row the tab has left (still drawn, faded) writes no nested value (`copy_unheld`).

## On the page

- **A nested value's tree** (`nested.tsx`, drawn by `rowview.tsx`; `docs/DECISIONS.md`, "Scope", 2026-12-21): every count, line, and button is the crate's (`crate/src/nested/tree.rs`, `whole.rs`), and a level's lines are asked for as its twist opens. **One wait a row** (`WAIT`, 100 ms from the ask): the row before stays, faded, until the new row's values are in and either its trees are or the wait has ended; a tree whose field says "Reading…" lands closed in that line, whichever ask it answers (the same row is asked again as a column is hidden), so **nothing moves as a tree lands**. The row drawn is one value (`DrawnRow`: its levels, its long texts, its late columns), kept where the same row is read again; what is open is kept by path across rows (`twistsOf`) until the view or the file changes. An answer to a press changes only the row it was made on. Lists of buttons with `aria-expanded`, never a tree's roles; every key and value a text node. A press whose button goes away hands its focus on, with `preventScroll`. A late value is said once (`data-nested-said`).

## Its checks

- **A nested column's profile and a nested value read whole, on native DuckDB** (`just tycho nested-check`, `data/nested-check.ts` with `crate/src/nested/check.rs`): the crate's SQL over tables made in the script, its answers read by the crate, against words, trees, and copies by hand. Run it after a change to `profile/nested.rs`, `nested/`, or their words in `panel.rs`, and after a bump of `data/`'s DuckDB.
- **Nested values through the page** (`just tycho nested [url] [--only …] [--browsers …]`, `perf/nested.ts`; scenarios in its header): one set of nested values as a JSON Lines and a Parquet file, in three browsers, wide and at a phone: each tree in the Row tab against one the script works out from the values, its copy, by keyboard, held back, refused, and past the limit; each feature on a nested column; a remote row not allowed until its press. Run it on the release build after a change to the tree, a value's whole read (`crate/src/nested/`, `workbench/nesting.rs`), or what a feature does with a nested column. **A tree later than its row's 100 ms lands closed, as decided:** a step that reads a tree as it opens leaves the row and comes back (`showInTime`).
- **The benches below the app** (`nested-text`, `nested-tree`): `perf/CLAUDE.md`. Run them before changing how a nested value's text or its whole value is read, or after a DuckDB-Wasm bump.
