---
paths:
  - "apps/tycho/crate/src/read.rs"
  - "apps/tycho/crate/src/read/**"
  - "apps/tycho/web/src/frame/read.tsx"
  - "apps/tycho/data/read-check.ts"
  - "apps/tycho/data/fixtures-src/read/**"
  - "apps/tycho/perf/read.ts"
  - "apps/tycho/perf/read-options.ts"
---

# How a CSV is read, and read again (Tycho)

What the sniffer chose for a CSV, the visitor's corrections to it, the opening's lines, the guard against zeros, the refusals, and their checks. A JSON Lines file's reading, which has no correction, is `.claude/rules/tycho/jsonl.md`'s, and so is how a compressed file of either format is told, loaded, and cut. A read again is the recovery's machine's (`.claude/rules/tycho/recovery.md`); its verb, `read`, the command bar's (`.claude/rules/tycho/command.md`). Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **`crate/src/read.rs` is the reading** (natively tested): `Corrections` (the visitor's, the view state's `source.read`, optional, so a state without it reads as before and one with none is stored as nothing) kept apart from the sniffer's answer, so the facts can say which is whose ("by you"); `Reading` (the corrections, the sniffer's dialect and columns asked with them, and the type each column read as numbers takes). **Every correction is the sniffer asked again of the first chunk with the visitor's option** (`csv::sniff_sql`), and a column's type alone is written over its answer (`columns`): Tycho parses nothing (`docs/DECISIONS.md`, "Scope", 2026-12-08). A new correction is one of `read_csv`'s options tried in `perf/read-options.ts` first.
- **The opening** (`Reading::opening_sql`, `Opening::said`) reads the first chunk once more, every column as text, for its two lines (a text column of zeros, a date both orders read) and the facts (`Reading::facts`). **The guard** (`Reading::create_sql`) reads every chunk's number columns as text and casts them, `read_csv`'s rule for the marks where the visitor set them: a value that starts with a zero, then a digit (`read::LEADING_ZERO`, the sniffer's own rule; the opening's line says all-digit ones alone, `read::ZEROS`), or that the type can't hold, widens its column from that chunk (`read::widen`), said in the log and the facts. A column the visitor read as numbers is never guarded.
- **The editor's words, and its line,** are the crate's (`read::Editor`; `command::read_editor_line`, what changed between two readings): the page writes no word and no command.
- **A correction under an export asks "Stop it?" first** (`docs/DECISIONS.md`, "Scope", 2026-12-13), in the notice, the bar under its command saying so; kept, the bar says "Not read again: the export goes on."; the rest is `.claude/rules/tycho/export.md`'s ("Closing an exporting view…").
- **What a screen reader hears of a read again is the crate's news** (`frame::ReadNews`, set by `workbench/recovering.rs` as the read begins and as it ends, `undo`'s read's too), never inferred on the page from the state's changes: a read of a small file begins and ends between two renders (`docs/DECISIONS.md`, "Scope", 2026-12-08, "A read again's news is the crate's").
- **A `.csv.gz` is read and corrected as the CSV inside it,** the whole file unzipped again for each read. Its first scan, before the dialect is known, refuses nothing at the 64 MiB bound: what was read is sniffed, its first 4 MiB of whole lines (`csv::SNIFFED_MOST`, a file read as it is too), and only the cut with the dialect found can say a quote never closes.
- **The refusals:** `files::kind_of` (a UTF-16 or UTF-32 mark, a spreadsheet's file by its name or first bytes) before the engine is asked; DuckDB's own words (`csv::not_utf8`) or sniffed names holding NUL bytes at the first chunk, and a first chunk of lines that became no rows (`csv::first_chunk_rows`: a quote that never closes); past it, the read stops there with the rows before it kept (`csv::stopped_words`).

## On the page (`web/src/frame/read.tsx`)

- **The facts** are the file menu's "How it was read" (`HowRead`, `view.tsx`; at a phone in the views list's head). **The editor** opens from that menu, from a CSV column's menu with the column added ("Read as text…", or "Read as numbers…" on a column the sniffer kept as text; `menus.tsx`), and from the opening's lines in the log; a popover under the file's name, at a phone a sheet. Read again runs only on the plan's verdict on the editor's line (`App.line_preview`). `ReadNews` says each new news once.

## Its checks

- **A change to how a CSV is read runs `just tycho read-check`** (`data/read-check.ts` with `crate/src/read/check.rs`): each test file in `data/fixtures-src/read/` read as the crate reads it, on native DuckDB, against values by hand.
- **Through the page** (`just tycho read [url] [--only …] [--browsers …] [--gcat-csv <path>]`, `perf/read.ts`; scenarios in its header): the facts, the editor, a column's menu, each correction's cells against `read-check`'s values, the views kept across a read and `undo`, Stop and "Read the whole file", DuckDB stopped around a read, the refusals, a phone's sheet, the live region, how a load that ends by itself is said (`ends`), each test file compressed read as it is unzipped (`zipped`), and quotes that run on (`quotes`), in three browsers, nothing left held after each. **Its `stop` slows each chunk's `CREATE` in the page** (`__checkSlowChunks`), since the 178 MB fixture is read again in about 3 s, faster than the steps it takes during a read; a read again reuses the chunks' registrations, so slowing those slows nothing. It needs the fixture (`just tycho drop-files fixtures/asteroids.csv`) and `data/`'s native DuckDB for GCAT as a CSV (`just tycho data-deps`). Run it on the release build after a change to the reading, the editor, a read again, or the refusals, with `recovery` (its `reading` scenario).
- **`read_csv`'s options, tried below the app** (`just tycho read-options`, `perf/CLAUDE.md`): after a DuckDB-Wasm bump, or before changing which options a correction writes.
