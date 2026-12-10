# Tycho's data (`data/`)

The sample's build, the test files, and their manifest. Claude Code loads this file when a file under `data/` is read. Tycho's rules and the map of its folders are in `apps/tycho/CLAUDE.md`, the repo's in the root `CLAUDE.md`; both apply here. Paths are relative to `apps/tycho/`.

- **The test files are built from the observatory's asteroid sample,** `apps/observatory/data/raw/asteroids/sbdb.parquet`, which `drop_files.ts` checks against the SHA-256 the observatory's `data/MANIFEST.json` pins before reading it. The observatory owns the sample's fetch and prep (its `data/CLAUDE.md`); a repin there changes these files too. Why a second reader: the observatory's `docs/DECISIONS.md`, "Data", 2026-11-23.
- **The test files for how a CSV is read are written by hand,** in `fixtures-src/read/` (committed): a few rows each, one case a file (a ZIP code among numbers, each edge of a value that starts with a zero, dates day first, month first, and both, a decimal comma with and without thousands marks, each delimiter, a first row that is data), and three files with no header that stand for a later chunk. `MANIFEST.json` records each one's bytes and SHA-256; `perf/read-options.ts` and `perf/read.ts` read them (`.claude/rules/tycho/read.md`), and `read-check.ts` holds the crate's reading of each to values written by hand: a new file, or a new case of one, gets its values there, read from the file's own text and never from the check's output. A file that isn't UTF-8 is written by that script as bytes, never kept here.
- **The sample, `gcat.parquet`, is built here from GCAT** (`gcat.ts`; what it holds and how: `docs/data.md`; its spec: the root `docs/research/tycho-sample.md`). It's gitignored, and `web/vite.config.ts` refuses a build without it or with bytes `MANIFEST.json` doesn't record, so a change to the build is a rerun of `just tycho data`, whose new entry is committed with it. A code GCAT adds fails the build: give it a word in `gcat-codes.ts` from the GCAT page its table links. A new date form: `gcat-dates.ts`, with a test.

## Files

```
data/             # gcat.ts (the sample's build) with gcat-dates.ts (+ .test.ts) and gcat-codes.ts; drop_files.ts (the test files); group-check.ts (a grouping's counts and a pivot's cells on native DuckDB, over the crate's SQL), summary-check.ts (the selection's summary on native DuckDB, the crate's SQL and read against figures by hand), export-check.ts (an export on native DuckDB: each view's file read back against its rows, the copied SQL against the same rows, the estimates against the sizes written), read-check.ts (how a CSV is read on native DuckDB: the crate's sniff, options, and guarded chunks over fixtures-src/read/ against values by hand, and the guard's cast against read_csv's own), fixtures-src/ (tricky_rows.csv and read/, hand-written), MANIFEST.json (committed: each file's rows, bytes, SHA-256, source); gcat.parquet, raw/, fixtures/, and drop/ gitignored
```

## Commands

What each builds, and its flags, are in its script's header (`data/gcat.ts`, `data/drop_files.ts`) and the justfile's comment above its recipe.

```
just tycho data [--refresh]   # the sample, data/gcat.parquet, and its MANIFEST.json entry; GCAT's files are reused from data/raw/gcat/ unless --refresh
just tycho drop-files [names] # the CSV fixture (fixtures/asteroids.csv) and the test files in data/drop/: ~64 GB in all, so pass names; needs `just observatory data --only asteroids` first, but for groupings.parquet (~9 GB, generated, 12.5 min)
just tycho group-check        # a grouping's counts on native DuckDB over the sample: each key's group against its rows, "Show all rows", `duplicates`, `in` and `not in`; and a pivot's: every cell against its rows and against a `GROUP BY` written by hand (needs data/gcat.parquet)
just tycho summary-check      # the selection's summary on native DuckDB over the sample: each kind of range over each source the view reads (the file, a CSV's chunk tables, a filter's index, a sort's copy, a grouping's table) and a table of odd values, the crate's figures against figures by hand (needs data/gcat.parquet)
just tycho read-check         # how a CSV is read on native DuckDB: each test file in fixtures-src/read/ read as the crate reads a CSV (the sniff with the visitor's corrections, the dates' formats, a column read as numbers, the opening's two lines, each chunk guarded and what it widens) against values written by hand, and the guard's cast against read_csv's own read under each numbers' setting; run it after a change to `crate/src/read.rs` or `csv.rs`, and after a bump of data/'s DuckDB
just tycho export-check       # an export on native DuckDB over the sample and the test files: each view the crate writes (its `COPY`, over what the view built) read back against the view's rows, its copied SQL run over the same file, and its size's estimate against the size written; run it after a change to `crate/src/export.rs`, a grouping's SQL, or the engine's `whole_sql`
just tycho data-deps          # data/'s native DuckDB (its own lockfile; not an npm workspace, so `just setup` skips it)
```
