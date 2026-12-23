---
paths:
  - "apps/tycho/crate/src/jsonl.rs"
  - "apps/tycho/crate/src/jsonl/**"
  - "apps/tycho/crate/src/chunked.rs"
  - "apps/tycho/crate/src/chunked/**"
  - "apps/tycho/crate/src/files.rs"
  - "apps/tycho/crate/src/gzip.rs"
  - "apps/tycho/crate/src/gzip/**"
  - "apps/tycho/data/jsonl-check.ts"
  - "apps/tycho/data/jsonl-expected.ts"
  - "apps/tycho/data/fixtures-src/jsonl/**"
  - "apps/tycho/data/jsonl_files.ts"
  - "apps/tycho/perf/jsonl.ts"
  - "apps/tycho/perf/jsonl-read.ts"
  - "apps/tycho/perf/jsonl-limits.ts"
  - "apps/tycho/perf/json-extension.ts"
---

# A JSON Lines file (Tycho)

How a JSON Lines file is told, read, and read again; its late and widened columns; its facts; and their checks. Its load is a CSV's (`crate/src/chunked.rs`, `crate/CLAUDE.md`'s CSV paragraph); a nested value's text and its tree, any source's, are `.claude/rules/tycho/nested.md`'s; the JSON extension's pin and fetch, `web/CLAUDE.md`'s. Why each choice: `docs/DECISIONS.md`, "Scope" and "Files and CSV", 2026-12-20; what DuckDB answers to each case, the notes (`docs/research/tycho-jsonl.md` at the repo root). Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`.

## In the crate

- **The file told** (`files::kind_of`, natively tested): `.jsonl`, `.ndjson`, and the three MIME types are JSON Lines; a `.json` file by its first character past a UTF-8 mark and white space (`[` is one array, refused); a `.txt`, no extension, and `application/json` on another name aren't guessed. Refused with the way on, before the engine is asked: one array, a file compressed with anything but gzip, and UTF-16's or UTF-32's mark. A pretty-printed object, a line that isn't JSON, lines that aren't objects, and keys DuckDB can't name apart (case, empty, NUL) are refused at the first chunk in DuckDB's words read (`jsonl::first_failed`); past it the read stops there, the rows before it kept. The size limit is a CSV's, 6 GB, its line naming the kind (`limits::too_large`).
- **The reading is `crate/src/jsonl.rs`** (its header: the options, the sniff, each column's guard, a misfit's widening, a late key, DuckDB's refusals in words, the line ends, the checkpoint), a `Reader` of the chunked load beside `csv::Reader`. **Every chunk is read with its columns fixed, and a fixed read changes values with no error** (`7.5` as `8`, `5` as true), so each column a fixed read could bend is read as its JSON and cast under a guard: never drop a guard to save a cast without the notes' cases read again. **`CHECKPOINT tycho_csv` after every chunk** (tried again for "other write transactions active"): without it DuckDB's own compaction stalled a chunk 5 s on long text. A CSV sends none.
- **`"NaN"`, `"Infinity"`, and `"-Infinity"`, spelled exactly so, are numbers in a column of decimals and in one that holds nothing else** (`docs/DECISIONS.md`, "Scope", 2026-12-22): looked for before a time is (`Column::of` over `Held`, what `typing_sql` counts), since DuckDB sniffs `"Infinity"` alone as a date. A column says it holds them (`Column::words`); the guard casts them only there, and a chunk with the first in another decimal column is noted and sent again (`Misfit::Word`, `note_words`), never widened. Widened to text later, the words are written back as the file had them (`spelled_sql`, `Chunks::spelled`): never read an earlier chunk's floats as DuckDB's text, whose infinity is `inf`. Beside whole numbers the column stays JSON; after the words alone, a whole number past 2^53 widens the column to text, never rounded (`Column::words_alone`). **An infinite date is a date** (`DATE_FORM`, any case); `"inf"` among dates is text, though it casts to a time (`Held::days`).
- **A late key is a column given once, at the load's end** (its last chunk, a stop at the budget, a part that can't be read, the visitor's stop): `Chunks::finish`, then `Controller::append` (after the file's own columns, the view kept), then one notice and one log entry (`jsonl::Reading::late_said`), the loaded pages read again (`invalidate_rows`), then kept views and a link checked by their columns. A widened column is given as it happens, as a CSV's (`jsonl::widened_said`). A load that DuckDB's stop or another open ends says nothing of its late columns.
- **A read again fixes the columns the load ended with** (`jsonl::start_again`: no sniff, the late and widened columns in every chunk, the first included; each column's earlier reads before a widening kept, `jsonl::Earlier`): a first chunk with a key they don't have is the file changed. Only a load that ended is read again; one stopped mid-load closes, but for one that ended where a compressed file is cut (`.claude/rules/tycho/recovery.md`).
- **A `.jsonl.gz` or a `.csv.gz` is told by its first two bytes, whatever its name, and loaded as the file inside it** (`crate/src/chunked/zipped.rs`, a `Host` that inflates forward with `gzip.rs`): it pauses for a frame after every `STRETCH` inflated or handed out, so **a new loop over its bytes goes through `Host::read` and `reach`**, and no borrow of its state is held across a wait; every chunk's name is dropped once read, since the name keeps the bytes in the tab.
- **What it has that a CSV hasn't, and the reverse:** its facts (`jsonl::Reading::facts`: nested keys, times read from ISO text, numbers whose NaN and Infinity were text, a late key's first row, a widened column's row) and no correction: `read` on one answers in its own words (`plan::read_jsonl_refused`), and the frame sends no editor. "Copy as SQL" names `read_json` with the columns the load ended with (`jsonl::copied_sql`), refused while it loads; a file that starts with UTF-8's mark gets a comment line (`jsonl::MARK_NOTE`). Its kind is `jsonl` in the view state, the written form, and the context, a nested column's type one word there (`context::column_word`).

## On the page

- **The facts** are the file menu's "How it was read" (`HowRead`, `view.tsx`; at a phone in the views list's head), with no "Read it differently…": the button is drawn only where the frame sends an editor. A late column's profile says its first row (`columns.tsx`, `[data-first]`). The dialog's `accept` (`core.ts`) and the first screen's row name the third format. **Its name is "JSONL" wherever a visitor or an agent reads it,** in a list or a sentence (`docs/DECISIONS.md`, "Scope", 2026-12-22); "JSON Lines" is left to comments and these notes.

## Its checks

- **A change to the reading runs `just tycho jsonl-check`** (`data/jsonl-check.ts` with `crate/src/jsonl/check.rs`): each case of `data/fixtures-src/jsonl/` replayed as the load reads it on native DuckDB, read again too, against `data/jsonl-expected.ts`'s values by hand; and GCAT, written by the crate's JSONL export and read back, against the file's own values (needs `just tycho data`); a JSONL file saved and opened again through the page is `just tycho export`'s `lines`. It runs DuckDB on one thread, as the page does.
- **Through the page** (`just tycho jsonl [url] [--only …] [--browsers …]`, `perf/jsonl.ts`; scenarios in its header): the same values through the dialog, a drop, and the bar, each refusal, a late and a widened column under the visitor's state, the features on flat and nested columns, DuckDB stopped mid-load and after, an export read back, kept views and a link, a phone, the log compressed (`gzip`; a CSV's is `read.ts`'s), in three browsers, nothing left held and no request off the origin. `nested` needs `just tycho nested-files nested-`. Run it on the release build after a change to the reading, the late columns, the facts, or a read again, with `recovery` and `read` (the load is shared).
- **By hand, in Chromium on the release build with `?perf`:** the load stopped at the memory budget, on `data/drop/text-4g.jsonl` (`just tycho jsonl-files text-4g`), in its words with the rows before it kept; and the panel's "File chunks" on `text-1g.jsonl`, its slowest chunk under half a second (the checkpoint's work). Run them after a change to the checkpoint, the budget, or a DuckDB-Wasm bump.
- **The benches below the app** (`jsonl-read`, `nested-text`, `jsonl-limits`): `perf/CLAUDE.md`. Run them before changing the options a chunk is read with, or after a DuckDB-Wasm bump.
