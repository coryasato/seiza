# Tycho: a view written as JSON Lines, tried

Research for Tycho's "Export as JSONL" (`apps/tycho/PLAN.md`): how a `COPY` writes a view as JSON Lines, what each value is written as, and how its size is known before the write. **Everything here is a finding with its evidence, or a proposal that follows from one.** The decisions are in `apps/tycho/docs/DECISIONS.md`, "Scope", 2026-12-22; where one differs from this file, the decision holds.

Tried 2026-12-22 with throwaway scripts, not kept: on native DuckDB 1.4.5 (`apps/tycho/data/`'s), one thread, UTC; and where it says so in Playwright's Chromium, Firefox, and WebKit, headless, on macOS, the release build of `5ca93702`, through `?bench`'s bridge, each file written to the browser's storage as the app writes one (`USE_TMP_FILE false`), on DuckDB v1.4.3 (DuckDB-Wasm 1.32.0). The three browsers ran at once, so their times compare two forms and are no measure of either.

## The writer

### DuckDB's own changes values, and its lines aren't always JSON

`COPY … (FORMAT json)` runs under the lock, since the JSON extension is loaded before it. It is `to_json` of each row, with what that does to a value:

| The value | `FORMAT json` writes |
|---|---|
| `FLOAT` 0.8116034 | `0.8116034269332886` |
| `DECIMAL(9,2)` 1.10 | `1.1` |
| `DOUBLE` NaN, infinity | `NaN`, `Infinity`, bare |
| a `JSON` value's `1.10`, `1E5`, `-0` | `1.1`, `100000.0`, `0` |

- **The sample itself comes out broken.** GCAT's orbits that leave Earth have an infinite apogee: of its first 3,682 lines, `JSON.parse` refuses 9, each at `"apogee_km":Infinity`, in all three browsers.
- **An embedding is nearly twice its size:** 302.4 MB for `embeddings.parquet` where its own digits take 160.4.
- **It refuses names that differ only by case** ("Duplicate struct entry name"), which a pivot's headers can be.
- **Its number can't be mended from outside:** a number handed over as `JSON` is parsed and written again, and a long decimal loses digits (`1234567890123456789.1234567890` as `1234567890123456800.0`).

### Each line built as text keeps every value

**Proposed:** one `concat(…)` a row, each column's name as a constant and its value by its type, written by `COPY … (FORMAT csv, HEADER false, QUOTE '', ESCAPE '', DELIMITER E'\x01')`, which adds nothing but the line's end. A control character inside a text is written by `to_json` as `\u0001`, so the delimiter never stands in a line. **A NULL needs its own `'null'`:** `concat` drops a NULL argument.

- **`concat`, never a chain of `||`.** The chain overflowed WebKit's stack on GCAT's 36 columns ("Maximum call stack size exceeded"). The flat `concat` wrote 36, 101, 300, 1,000, and 3,000 columns in all three browsers.
- **It is about as fast as DuckDB's.** The range over the browsers and two runs each:

| File | `FORMAT json` | The flat `concat` |
|---|---|---|
| GCAT, 71,431 rows, 58.1 MB | 332–583 ms | 284–329 ms |
| `nested-wide`, 101 columns, 97.2 MB | 675–937 ms | 643–884 ms |
| 1,000,000 asteroids, 276.9 MB | 2.2–3.1 s | 2.5–3.0 s |
| 3,000 made columns, 500 rows, 29 MB | 262–283 ms | 448–551 ms |

- **Runs of columns that `to_json` writes exactly, given to one `to_json` each,** were slower than either (GCAT 552 to 762 ms). One form for every column.

`nested-wide`'s values there went through `to_json`, which is exact for what that file holds. A list of floats walked item by item took 2.0 to 2.7 s for `embeddings.parquet`, against 1.1 to 1.4 for `FORMAT json` and 2.0 to 2.9 for the CSV.

### A nested value

The same rule at every depth: a list by `list_transform`, a struct field by field, a map through `map_entries`, the type's name read into a tree as the Row tab's is (`crate/src/nested/types.rs`). Tried natively on the five hand-written nested Parquet files (`nested-typed`'s 13 columns of what JSON has no form for among them): every line parses, and every number keeps DuckDB's digits.

- **A `DECIMAL(2,2)` prints `.10`,** which isn't a JSON number: it gains its zero.
- **A `JSON` value is written as its text** (a JSON Lines file's nested key, or a Parquet file's `JSON` column), so nothing in it is respelled again. **A line break in it would split the line:** a Parquet file's `JSON` column keeps a pretty-printed value's breaks. A break inside a valid JSON string is escaped, so each bare one, `\n` or `\r`, is white space and can be made a space.
- **A bare `NaN` or a trailing comma inside a `JSON` value stays,** as the file had it (DuckDB calls both valid), so that line isn't strict JSON: SQL has no way to change it without parsing the value, which respells its numbers.

## What each spelling reads back as

Two lines, `1.5` and an infinity, read by DuckDB as Tycho's reader does:

| The infinity as | The column reads as | Read by |
|---|---|---|
| `null` | `DOUBLE`, the infinity a NULL | every JSON reader |
| `"inf"` | `JSON`: every value of the column a mix of kinds, with no sort and no sum in Tycho | every JSON reader |
| `Infinity` | `DOUBLE`, whole | DuckDB and Python's `json`; `JSON.parse` refuses the line |

A bare `inf`, DuckDB's own text, is refused by Python too. The Row tab's "Copy this value" writes these in quotes (decided 2026-12-21), for one value a person reads and not a column a loader types.

**Decided 2026-12-22: in quotes, spelled `"NaN"`, `"Infinity"`, and `"-Infinity"`,** with Tycho's reader keeping such a column a number. What that rests on, tried natively:

- **DuckDB reads the three words whole where the column's type is named** (`columns = {'v': 'DOUBLE'}`), and casts each from a `JSON` value too. Sniffed, the column is `JSON`.
- **Tycho's reader** (`crate/src/jsonl.rs`) would call that column `Read::Mixed`, and a number column's guard would widen it to text at the first such value past the first chunk. So both ends need the words: the first chunk's typing (`typing_sql` counts them, `typed` and `Column::of` take the count) and a number column's guard; and the file's facts, `jsonl/check.rs`, and `data/jsonl-expected.ts` with them. **A first chunk holding the words alone** is sniffed as `VARCHAR` with a NaN among them and as `DATE` with infinities alone ("Tried at the decisions", below), and a column read as `VARCHAR` takes later numbers as text with no misfit (`1.5` and `7`, tried): a view sorted largest first puts its infinities there. **A whole number beside a word** never comes from Tycho's own writer, whose floats always print a point or an exponent (`1.0`, `1e+20`).
- **Saying how many were written takes a second read,** since a `COPY` answers only its rows. Counted over every float column: 2 to 7 ms for GCAT (51, all `apogee_km`), 0.2 to 0.3 s for 4.5 million asteroids, 1.9 to 2.9 s for the 1 GB file. What it fetches again on a remote file wasn't tried.

**A time:** DuckDB's `2024-03-05 12:34:56.789` reads back as a `TIMESTAMP`. ISO 8601's `2024-03-05T12:34:56.789` is text to DuckDB's own sniffer and a time to Tycho, which reads a column of ISO times as times. A zoned time is `2024-03-05 12:34:56+00` in DuckDB's text, `2024-03-05T12:34:56Z` in ISO's.

## Its size, before the write

The writer's own lines over the view's first 2,048 rows, their bytes counted (`sum(strlen(line) + 1)`), then by the rows: natively, 1.000 of the size written for GCAT, 1.034 for a million asteroids, 1.000 for `embeddings`, 0.999 for `nested-wide`, in 15 to 135 ms. No second count of quotes and escapes is needed, as the CSV's sample has.

**On a remote file no query is sent** and the rows the table holds are measured instead (`Sample::of_rows`). That is the cells' text, not the writer's line: it has no key names, a struct's is DuckDB's (`{'role': user}`) and not its JSON, and a nested value is cut a character past 10,000. So it is off on every row, not only on a long one.

## Tried at the decisions

2026-12-22, natively (1.4.5, UTC), one column a file, with the options `crate/src/jsonl.rs` reads a first chunk by:

| The column holds | Sniffed | Cast to a time (`time_sql`) |
|---|---|---|
| `"Infinity"`, `"-Infinity"`, alone or with NULLs | `DATE` | every one |
| those with `"NaN"`, or `"NaN"` alone | `VARCHAR` | not `"NaN"` |
| `"Infinity"` and `1.5` | `JSON` | |
| a time and `"infinity"` | `VARCHAR` | every one, so it is a time |
| a date and `"infinity"` | `DATE` | every one, but the reader's guard on a date wants digits, so it is widened to text (the guard with `-?infinity` added, in any case, keeps it a date, and still refuses `inf`) |

DuckDB reads the word in any case as an infinite date or time, so only its exact spelling tells a number's `"Infinity"` from a date's `"infinity"`.

A CSV's column of dates with `infinity`, or `Infinity`, is sniffed as `DATE`, and each reads as infinite. An infinite date truncated to a year or a month stays infinite, and its epoch and its year are NULL.

**The figures on the boards** are this writer's over GCAT's 29,118 payloads, 33 columns shown: 21.8 MB, 45 infinite apogees. The whole file's 36 columns are 58.1 MB, with 51.

## Not run

- DuckDB's memory through the write (`perf/peaks.ts`' `export-` cases; the reserve is 32 MiB, measured on CSV and Parquet).
- The nested walk of a struct or a map in WebKit, where the stack is the limit; a list of floats was.
- A zoned time written with its `Z` in the browser, whose DuckDB has no ICU.
- A file read back by a tool other than DuckDB, `JSON.parse`, and Python's `json`.
