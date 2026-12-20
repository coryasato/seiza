# Tycho: JSON Lines read, and a nested value's text, tried

Research for Tycho's "JSONL" (`apps/tycho/PLAN.md`): how DuckDB-Wasm reads a JSON Lines file at the pinned version under the lockdown, and how a nested value becomes the text its cell shows. **Everything here is a finding with its evidence, or a proposal that follows from one;** nothing is decided. The owner decides at the milestone's boards and forms, and the decisions go in `apps/tycho/docs/DECISIONS.md`. Where a decision differs from what this file proposes, the decision holds.

The benches are `apps/tycho/perf/jsonl-read.ts` (`just tycho jsonl-read`) and `apps/tycho/perf/nested-text.ts` (`just tycho nested-text`), over the hand-written cases in `apps/tycho/data/fixtures-src/jsonl/` and the files `just tycho nested-files` generates. Run 2026-12-20 on the release build at `6f85dba9`, served by the preview through each script's own proxy, in Playwright's Chromium, Firefox, and WebKit, headless, on macOS, DuckDB v1.4.3 (DuckDB-Wasm 1.32.0). Nothing in the app or the engine was changed: the JSON extension is served by the proxy and loaded by an init script that sends `LOAD json` where a lockdown step would (`apps/tycho/perf/json-extension.ts`). Every case answered the same in the three browsers; times are medians of five on one machine with a local server, so they say what a step costs DuckDB and nothing of a network.

Still to try, in the next session: the file's limits (memory a byte, time to first and last rows, the scanner), how a file is told to be JSON Lines, and what the decisions leave open.

## The reader

### JSON is an extension, and the locked engine has none of it

On the engine as it stands (`core_functions` and `parquet` loaded), each of these is refused as "not in the catalog, but it exists in the json extension": `read_json`, `read_ndjson_objects`, `json_extract`, `->>`, `to_json`, `json_valid`, and a cast to `JSON`. `LOAD json` sent after the lock: "Permission Error: Loading external extensions is disabled through configuration". With no extension, DuckDB still writes a nested value as its own text (`{'source': support-queue, 'tags': [a b, 'c,d'], 'n': NULL, 'when': 2026-01-05}`).

The extension, from extensions.duckdb.org at v1.4.3:

| Build | Raw | Brotli (quality 11) | SHA-256 |
|---|---|---|---|
| `wasm_eh` | 820,646 bytes (801 KiB) | 125,634 (123 KiB) | `b997276c…f79302e9` |
| `wasm_mvp` | 722,006 bytes (705 KiB) | 110,422 (108 KiB) | `5771b6d5…7b4e9313` |

Parquet's, for scale: 3,045,039 bytes raw, 498,915 brotli (`wasm_eh`). Every browser here fetched `wasm_eh`. Loaded, it adds 41 functions, and all of the above answer under the lock.

### Whose it is, and what the core already gives

The core needs no change for the load. `Lockdown::before` takes any statement a host can't send once locked, runs it after the Parquet extension has loaded and before the three statements that lock, one at a time (so rule 8's one `LOAD` at a time holds), and runs a failed step again at Retry. `LOAD json` is safe to run twice: a second `LOAD` before the lock answered in 0 to 1 ms with one fetch, and one sent under the lock, once loaded, answers in 1 ms with no error. The bench's init script sends it in exactly that place.

What isn't Tycho's today is the pin and the fetch: `engines/duckdb/web/duckdb-extensions.json` and `scripts/extensions.ts` are the engine's, and they pin Parquet alone. A host's own extension needs one of: a pin file and a fetch of Tycho's own beside the engine's (the script is short; the file lands in the same `public/duckdb-ext/`, which the engine's Vite plugin's 404 rule and its repository setting cover whatever the extension's name), or the engine's script taught to read a second pin file a host names. The first touches no core code. **Proposed: Tycho's own pin file and fetch, and `Lockdown::before("LOAD json")`; the core's code unchanged,** so the observatory's byte check reads "unchanged".

**What the load does change outside the core's code,** each read in the tree and none built here:

- `apps/tycho/perf/lockdown.ts` lists `LOAD json` among what a locked engine must refuse ("LOAD an extension not loaded"); once it is loaded, that statement answers in 1 ms with no error. The check needs another extension for that line, and its `INSTALL json` line read again.
- `apps/tycho/worker/test/index.test.ts` uses the JSON extension's address as its example of a file that isn't there.
- The Connections section's label names one extension (`crate/src/trust.rs`: "DuckDB: its worker, its wasm, the Parquet extension", held by a test), and the restart's words and the offline cases reason from one (`recovery/words.rs`, `perf/trust.ts`).
- The engine's rules 6 to 8 (`engines/duckdb/CLAUDE.md`) and the toolchain rule name the engine's pin file and script as the pins that move with DuckDB-Wasm: a pin of Tycho's own is a second one to bump, and the rules have to say so.
- `just tycho dev` and `build` run the engine's fetch (`just tycho extensions`); Tycho's joins them.

With the extension missing (a 404), the load fails in DuckDB's words: "IO Error: Extension …/json.duckdb_extension.wasm is not available". As a lockdown step that is a failed lock, `EngineStatus::Failed`, and Retry runs the step again (read from `bridge.rs`; the bench's init script goes on past the error, so it never showed this). **So a JSON extension that doesn't load would stop the engine for every visitor,** a Parquet file's and a CSV's too, as a missing Parquet extension does today. The other way, the engine `Ready` without it and only a JSON Lines file refused, isn't something a lockdown step can do: a question for the owner's form.

### When it loads, each moment priced

From `duckdb:engine-start` to `tycho:engine-locked`, five cold contexts each:

| Browser | As it stands | `LOAD json` before the lock | The `LOAD` alone |
|---|---|---|---|
| Chromium | 607 ms (553–615) | 624 ms (599–632) | 40 ms (37–43) |
| Firefox | 1,050 ms (1,027–1,058) | 1,095 ms (1,070–1,163) | 37 ms (37–41) |
| WebKit | 1,474 ms (1,466–1,517) | 1,534 ms (1,521–1,597) | 50 ms (50–54) |

- **Before the lock, for every visitor:** `Ready` 17, 45, and 60 ms later by browser on a local server (the medians above; the `LOAD` itself is 40 to 50 ms, and a run's spread is as wide as the difference in Chromium), and 123 KiB more fetched, by visitors who never open a JSON Lines file. Nothing moves before first paint: the fetch is the worker's, after the engine starts (the first frame was at 246 to 250 ms in Chromium in both columns). Over a network the fetch is what's added; it is a quarter of the Parquet extension's, which every visitor fetches today.
- **Only for a JSON Lines file, by starting the engine again:** the lock refuses `LOAD`, so a new worker is the one way. Stopped and started again from a locked page: locked again 593 to 615 ms after Retry in Chromium, 1,085 to 1,146 in Firefox, 1,416 to 1,440 in WebKit, with any open file lost and its views to rebuild. Priced so the refusal rests on a number: it costs the JSONL visitor a second engine start to save every other visitor 40 ms.
- **Without DuckDB's reader:** next section.

**Proposed: before the lock.** The number for the owner's form: `Ready` 17 to 60 ms later, the `LOAD` 40 to 50 ms of it, and 123 KiB.

### Without the extension

A chunk of 8.00 MiB of flat JSON Lines (37,901 lines of twelve keys), each read five times:

| Way | Chromium | Firefox | WebKit |
|---|---|---|---|
| `read_json`, columns fixed, into a table | 40 ms | 47 ms | 71 ms |
| `read_json`'s sniff alone, default sample | 80 ms | 75 ms | 111 ms |
| `read_json`'s sniff alone, the whole chunk | 138 ms | 122 ms | 194 ms |
| `read_csv`, each line one text column, into a table | 15 ms | 12 ms | 17 ms |
| Parsed in the page, written as CSV, `read_csv` into a table | 21 + 31 + 32 = 84 ms | 43 + 47 + 38 = 128 ms | 11 + 22 + 33 = 66 ms |

- **Each line as one text column** reads fast (a delimiter no JSON line can hold raw, U+0001, no quote, no escape) and is then rows of text DuckDB can't take apart: with no extension there is no function that reads a key from them. It is a reader only with the extension beside it, and then `read_json` is faster than taking the lines apart after (43 to 75 ms for `json_transform` over them).
- **A parser of Tycho's own** is stood in for by the page's `JSON.parse`, not `serde_json` in wasm: parse, write a CSV, register it, read it. Twice `read_json`'s time or more in Chromium and Firefox (84 ms against 40, 128 against 47) and level with it in WebKit (66 against 71), on a flat chunk, before nested values, which a CSV has no form for but text. It would be new parsing code in Tycho, with every case below to answer itself.

**Proposed against both:** the first isn't a reader, and the second is no faster in one browser and slower in two, for parsing code of Tycho's own.

## What `read_json` answers

Read as Tycho would read a chunk: the first chunk sniffed (`DESCRIBE` of `read_json(file, format = 'newline_delimited')`), then every chunk read with `columns = {…}` fixed from the answer. The options that came out of the cases are gathered at the end.

### The sniff

| A value | Sniffed as |
|---|---|
| `1` | `BIGINT` |
| `9.5`, `1.5e3`, an integer among decimals | `DOUBLE` |
| `true` | `BOOLEAN` |
| `"2026-01-05"` | `DATE` |
| `"2026-01-05 08:30:00"` | `TIMESTAMP` |
| `"2026-01-05T08:30:00"`, with `Z`, with `+02:00` | `VARCHAR`: only the form with a space is read as a timestamp |
| `"08:30:00"` | `TIME` |
| a UUID in quotes | `UUID` |
| `"02134"`, `"42"` | `VARCHAR`: digits in quotes stay text (`convert_strings_to_integers` is off by default) |
| `null` in every line | `JSON` |
| an integer past 64 bits among small ones | `DOUBLE` (`1.2345678901234568e+29`: digits lost) |
| an integer between 2^63 and 2^64 | **`BIGINT`, and then the read fails:** "Failed to cast value to numerical: 18446744073709551615" |

- **The `T` forms** read as timestamps only with a `timestampformat` given, which then un-reads the form with a space: one format a file. After the read, `TRY_CAST(… AS TIMESTAMP)` reads all three forms, and `AS TIMESTAMPTZ` applies an offset (`+02:00` to `06:30:00+00`).
- **An unsigned 64-bit value** is the one case where the sniff's own type can't hold the sampled value. Read as `UBIGINT`, `HUGEINT`, `DOUBLE`, or `VARCHAR` by a fixed column it reads; `ignore_errors` reads it as NULL. A first chunk that fails this way needs a second try with the failing column widened, and the error names no column (below).
- **The keys' order** is first appearance, a later key added at the end.
- **The sample** is `sample_size` lines (20,480 by default), but not always. Seen: 3,000 lines of numbers alone, a change at line 2,049, `sample_size = 10`: the change is seen; the same file with a text key beside them: missed, `n` read as `BIGINT`; 100,000 lines with no text key: sniffed whole at any sample asked for. That fits the count running only over vectors of 2,048 lines in which some key is text, which is an inference from these cases, not read in DuckDB's source. A 40 MB file's change at line 300,001 was missed at the default. A first chunk of 8 MiB held 37,901 lines here, so the default sample can end inside the first chunk. `sample_size = -1` samples all of it, for 138 ms against 80.

### Keys that come and go

- **A key missing from a line:** NULL.
- **A key that first appears after the first chunk, with the columns fixed: dropped, silently.** No error, no row lost; the value is not read. The later chunk sniffed alone names it, so a late key is found only by sniffing each chunk (or its keys) and comparing.
- **A key whose type changes in a later chunk:**
  - text or an object into an integer column: an error, **which names the file and the line (the right one) and no column**: `JSON transform error in file "…", in line 2: Failed to cast value to numerical: "five"`. A CSV's names its column (`csv::conversion_column`); here the column must be found another way (the chunk sniffed alone and its types compared: `n JSON` against `n BIGINT`).
  - **a decimal into an integer column: read, rounded, no error** (`7.5` read as `8`). The one silent change of a value found.
  - an integer past 64 bits into an integer column: the same error.
  - `ignore_errors = true` reads the one failing value as NULL and keeps the rest of its row.
- **Inside the first chunk,** a key that is a number, then text, then `true`, or an object in one line and a list in another, is sniffed `JSON`: each value its own JSON text (`1`, `"two"`, `true`, `{"k":1}`, `[1,2]`), text values in their quotes.

### Names

- **Keys that differ only by case** (`Name`, `name`, `NAME`): sniffed as `Name`, `name_1`, `NAME_2`, each with its value. **Read again with those columns fixed, the second and third are NULL:** a fixed column is matched to a key by its name, and no key is `name_1`. Fixed as the file's own three keys: "Duplicate struct entry name". A fixed column `name` reads the key `name`, and `NAME` the key `NAME`: the match is exact, and DuckDB's column names are not.
- **An empty key:** sniffed under a name DuckDB makes up (a `C` and the column's number) with its value; fixed under that name, NULL; fixed as `''`, a binder error. A key that is one space reads.
- **A key repeated in one object:** an error at the read, which names the key: `Object {"a":1,"a":2,"b":3} has duplicate key "a"`.
- **A key of 1,000 characters:** a column of that name.
- **`rowid`, `__tycho_row`, `file_row_number`, `select`:** columns of those names. A table made from the read answers the file's `rowid` for `rowid`, not DuckDB's, as a CSV's does, so the numbered column is needed here too; a number column named `__tycho_row` beside the file's own is made without an error (DuckDB renames one), so the name must be freed as `csv::NUMBER_COLUMN`'s is.
- **A key holding a NUL:** a column whose name holds the byte (`61 00 62`); a value holding one reads with it.
- **Many keys of one type become one column.** 250 keys of integers in every line, or 2,000: **one column, `json MAP(VARCHAR, BIGINT)`**, where 150 are 150 columns. Forty keys that each appear in one line of forty: the same one `MAP` column. It is `map_inference_threshold` (200 by default) and `field_appearance_threshold` (0.1) applied to the line itself. With `map_inference_threshold = -1`: 250, 2,000, and 2,001 columns. `records = true` alone over such a file is refused ("expected records, but got non-record JSON"), since the map is inferred first; **with both options it opens** (2,000 columns, and 41 for the forty keys, in three browsers).

### Lines

| A file's lines | Answer |
|---|---|
| a blank line, a line of spaces | skipped |
| a last line with no line end | read |
| `\r\n` | read, no `\r` in a value |
| `\r` alone | an error: "unexpected content after document" |
| a UTF-8 byte-order mark | read, the mark in no name |
| UTF-16, either order, with its mark | an error: "UTF-16 encoding is not supported." |
| a Latin-1 byte in a value | an error: "invalid UTF-8 encoding in string." |
| a line that isn't JSON, a record cut short | an error at the sniff: "Malformed JSON in file …, at byte 1 in line 4: invalid literal." |
| two objects on one line | an error: "unexpected content after document" |
| a line that is a list, a number, text, or `null`, among objects | no error: **one column `json`, of type `JSON`**, each line its text |
| every line a list | one column `json BIGINT[]` |
| a line of 15 MB, of 20 MB | read |
| a line of 64 MB | an error naming the option: `"maximum_object_size" of 16777216 bytes exceeded … (>33554428 bytes)`; read with it raised |

- **A "Malformed JSON" error's line number is one more than the line's** (the bad third line is "line 4"; a UTF-16 file's first line, "line 2"). A "JSON transform error" (a value its column can't hold) names the line itself.
- **`ignore_errors = true` keeps a line that isn't JSON as a row of NULLs;** it doesn't skip it.
- **A line that isn't an object changes the whole file's shape** under the default `records = 'auto'`: one `json` column. `records = true` refuses it instead ("expected records").
- **The limit on one object** is twice `maximum_object_size` in practice: 20 MB read at the default 16 MiB, 64 MB did not.

### A file that is one array or one object

Read as lines, a pretty-printed array or object is an error ("unexpected end of data"), and an array on one line is one row of one column, `json STRUCT(…)[]`. `format = 'auto'` and `'array'` read an array's objects as rows; `'unstructured'` reads the one object as one row. So DuckDB can read an array, whole, with no line to cut a chunk at.

### Nesting, as the reader types it

| A value | Sniffed as |
|---|---|
| an object four levels deep | a `STRUCT` of `STRUCT`s, all four levels, a list inside |
| a list of objects | `STRUCT(…)[]`, a key missing from one item NULL in it |
| a list of mixed types | `JSON[]` |
| a list of numbers, integers among decimals | `DOUBLE[]` |
| a list of lists | `BIGINT[][]` |
| a list of 768 floats | `DOUBLE[]`; fixed as `FLOAT[]` or `FLOAT[768]` it reads as either |
| an empty list in every line | `JSON[]` |
| an empty object in every line | `MAP(VARCHAR, JSON)` |
| an object whose keys differ in every line, 150 lines | `MAP(VARCHAR, JSON)`; with no map inferred, a `STRUCT` of every key seen (a type of 2,475 characters) |
| the same, 300 lines | `MAP(VARCHAR, BIGINT)`; a `STRUCT` of 5,009 characters |

- **No option types the top-level keys and leaves what is under them as JSON.** `maximum_depth = 1` makes every column `JSON`, the scalars too (`id JSON`); `= 2` types the top and makes `meta STRUCT(customer JSON, lang JSON)`. What does it: the sniff's columns with each nested one written as `JSON` in the fixed `columns`. Each then reads as the file's own text for that key.

### The options that follow

For the sniff of the first chunk: `format = 'newline_delimited'`, `records = true` (a line that isn't an object refused in words, never a `json` column), `map_inference_threshold = -1` (a wide file keeps its columns; `records = true` needs it beside it, above), `sample_size = -1` (the whole first chunk: 138 ms against 80 on 8 MiB in Chromium, once a file). For every chunk: `format`, `records = true`, and `columns` fixed. `maximum_object_size`, `field_appearance_threshold`, and `ignore_errors` left as they are unless a case decides otherwise; whether Tycho raises `maximum_object_size` past the 32 MiB a line may be today is open, with how a chunk is cut around a line longer than itself (the scanner's, with the file's limits). What the fixed read doesn't protect against, and a decision has to answer: a late key (dropped silently), a decimal into an integer column (rounded silently), an error that names no column, and keys that fixed columns can't name (case twins, the empty key).

## A nested value's way to its text

Four ways, on `nested-wide` (50,000 rows of 101 columns: an id, ninety flat, ten nested; 93 MiB as JSON Lines, 11.6 MiB as Parquet) and `embeddings` (20,000 rows of an id, a label, and 768 floats; 288 MiB as JSON Lines, 9.2 MiB as Parquet with `FLOAT[]`). The JSON Lines file is read whole into one table in `tycho_csv` (the app would read it in chunks; a page's cost by source is what's compared). A page is 1,024 rows, the table's own; each figure is the median of five pages, in Chromium; Firefox's and WebKit's are within about a third of them and point the same way (all three are in the scripts' output).

### What one value reads as

On the hand-written cases, from the JSON Lines file and from a Parquet file of the same values:

- **DuckDB's own text** (`CAST(c AS VARCHAR)`) is the same from both sources. It can't be parsed back: `[a b, 'c,d', 'e\'f', 'g"h', '']`, `{'source': support-queue, 'n': NULL, 'when': 2026-01-05}`. Text is quoted only where it holds a comma, a quote, or nothing; a line break is written raw.
- **JSON text of a typed value** (`CAST(to_json(c) AS VARCHAR)`) is the same from both sources, parses back, and **is not what the file held:** a key missing from one list item is written `"tokens":null`, and `[1,2.5,3]` is written `[1.0,2.5,3.0]`.
- **A key stored as JSON** (read with its column fixed as `JSON`) is the file's own text for it, white space aside: `[1,2.5,3]`, no key added.
- **A `FLOAT` list written as JSON is respelled as doubles:** the Parquet file's `0.8116034` is `-0.8116034269332886` as JSON text, 15,074 characters a row against 8,747 as DuckDB's own text. A `DOUBLE` list (the JSON Lines file's) is the same digits both ways.

So no one expression gives the same text for every source: JSON text is right for a JSON Lines file's values only if they were stored as JSON, and wrong for a Parquet file's `FLOAT`s; DuckDB's own text is the same everywhere and reads back nowhere.

### A page, by its form

`nested-wide`, ten nested columns of short values:

| The page's nested columns | Parquet file | Table, typed | Table, keys as JSON |
|---|---|---|---|
| left out | 69 ms, 751 KiB | 5 ms, 751 KiB | 4 ms, 751 KiB |
| as DuckDB types them | 86 ms, 1,138 KiB | 8 ms, 1,138 KiB | |
| as DuckDB's text | 81 ms, 1,311 KiB | 10 ms, 1,311 KiB | |
| as JSON text | 80 ms, 1,294 KiB | 9 ms, 1,294 KiB | 8 ms, 1,294 KiB |
| one row, whole | 73 ms | 5 ms | 6 ms |

`embeddings`, one list of 768 floats:

| The page's list | Parquet file | Table, typed | Table, key as JSON |
|---|---|---|---|
| left out | 4 ms, 18 KiB | 1 ms, 18 KiB | 1 ms, 18 KiB |
| as DuckDB types it | 76 ms, 3,094 KiB | 15 ms, 6,166 KiB | |
| as DuckDB's text | 146 ms, 8,767 KiB | 123 ms, 15,869 KiB | |
| as DuckDB's text, cut at 200 characters (a later run) | 129 ms, 222 KiB | 115 ms, 222 KiB | |
| as JSON text | 92 ms, 15,102 KiB | 46 ms, 15,102 KiB | 66 ms, 15,102 KiB |
| as JSON text, cut at 200 characters | 85 ms, 222 KiB | 37 ms, 222 KiB | 56 ms, 222 KiB |
| as JSON text, cut at 10,000 characters | 99 ms, 10,022 KiB | 50 ms, 10,022 KiB | |
| one row, whole | 56 ms, 15 KiB | 9 ms, 15 KiB | 57 ms, 15 KiB |

- **On short nested values the form doesn't matter:** a page costs what its file costs, and text adds 15% to its bytes.
- **On an embedding, the text is the cost, and cutting it in SQL saves the bytes but not the time:** DuckDB writes the whole text, then cuts it (37 ms cut against 46 whole from the table). The page shrinks from 15 MiB to 222 KiB.
- **DuckDB's own text of a list of doubles is the slowest form** (123 ms against 46 as JSON): its float writer, not the list.
- **A key stored as JSON costs more to page than a typed list written as JSON** (66 ms against 46) and more to read one row of (57 against 9): the stored text is long strings DuckDB reads whole.

### The tables, by how the nested keys are stored

| File | Read, typed | Read, keys as JSON | Held, typed | Held, keys as JSON |
|---|---|---|---|---|
| `nested-wide` (93 MiB) | 0.8 s | 0.7 s | 10 MiB | 11 MiB |
| `embeddings` (288 MiB) | 0.8 s | 1.2 s | 104 MiB | 125 MiB |

Stored as JSON, the embeddings hold 20% more and read 50% slower. The file's limits are the next session's; this is the one figure of them here: 0.36 of the file's bytes held typed, 0.43 as JSON, on the worst case for either.

### What reads a whole column of the text

A filter over the text and its distinct values (a grouping's key), 20,000 embeddings: 1.1 to 1.2 s and 0.7 to 0.8 s as JSON text from any source; **1.8 to 3.4 s as DuckDB's own text**, which is what the filter writes today. On `nested-wide`'s `messages` (50,000 rows), 14 to 25 ms from a typed source and 1 ms from the stored JSON.

### The app, opening each form

The app as it stands, opening a Parquet file whose nested columns are typed (today: each cell its type's name), already text cut at 200 characters, and already text whole (**JSON text in both: the files were written with `to_json`**, so the whole-text figures are for 15,074 characters a row; DuckDB's own text of the same `FLOAT` list is 8,747, about 58% of it, and cut at 200 characters the two are the same size); then a fling from top to bottom in about 3 s, the work of each frame that drew (Chromium):

| File | Form | First rows | Frame work p50 / p95 / max | The app's memory after |
|---|---|---|---|---|
| `nested-wide` | typed | 374 ms | 3.6 / 4.5 / 5.2 ms | 41 MiB |
| | text, cut | 456 ms | 3.8 / 4.6 / 5.0 ms | 49 MiB |
| | text, whole | 443 ms | 3.7 / 4.5 / 4.9 ms | 49 MiB |
| `embeddings` | typed | 298 ms | 2.6 / 4.3 / 9.8 ms | 68 MiB |
| | text, cut | 306 ms | 4.4 / 5.4 / 5.8 ms | 14 MiB |
| | text, whole | 375 ms | 4.2 / 8.1 / 14.4 ms | 142 MiB |

No frame passed 16 ms in this run; one did in an earlier one (22 ms, the embeddings' text cut). **What whole text costs is the app's memory:** 142 MiB after one fling over embeddings (157 in an earlier run), against 14 with the text cut; the typed pages the reader skips today hold 68. DuckDB's own text whole wasn't flung; by its length it would hold less than the 142 and far more than the 14. A cell draws a line of it either way.

### The reader learning the types, priced without a prototype

Not built or measured here: no decoder was written. What is known of it: the page it would decode is the "as DuckDB types them" row above, the smallest answer for an embedding (3 to 6 MiB against 15) and the fastest from DuckDB (15 ms against 46 from a table); the text would then be written in Rust, 786,432 floats a page, in the core's reader, whose code and tests every consumer builds (the observatory's contenders among them, by `just observatory bytes`). Its text would be Tycho's own spelling, a third one beside DuckDB's two, and every reader of the text below would still be SQL: a filter can't compare against text only Rust writes. That last point is the one that prices it out, and it needs no measurement.

### Who reads the text today

Read in the crate: each of these writes `CAST(column AS VARCHAR)` (the first four for a text-kind column DuckDB doesn't store as `VARCHAR`, the last for every column), so all of them read DuckDB's own text, whole:

- a filter's operand (`filter.rs`: "a text kind DuckDB doesn't store as VARCHAR (a UUID, a list) is compared as the text the table shows");
- find (`view_rows.rs`, `lower(CAST(… AS VARCHAR))`);
- the profile's values and the catalog's top values (`profile.rs`, `value_sql`; `catalog.rs`);
- a pivot's spread values (`group.rs`, `Spread::value`);
- an export's CSV size estimate (`export.rs`, `csv_sample_sql`).

And these read the value itself, never its text, so neither the cut text nor the whole: a sort (`ORDER BY` the column, DuckDB's own order of a list or a struct), a grouping's key and `duplicates` (`GROUP BY` the column; `group.rs` has no cast on that path), the selection's summary and the totals (no cast), and an export's `COPY` (the typed value, written by DuckDB's writer). A copy reads the page's cell; the Row tab reads the page's cell, or one row by the same page SQL when its page isn't loaded (`row.rs`). So today's one text is DuckDB's own, already shared by every SQL reader; a cell that showed anything else would bring back the gap this milestone closes. Each feature is read in full in the next session.

### A remote file's nested column

Read from the code and the footer, not measured over HTTP: `fetch.rs` reads a row of `parquet_metadata` for every leaf and counts each to its top-level column (`export::owner`), so a nested column's figure is already the sum of its leaves. `nested-wide`'s footer has 113 leaves for its 101 columns (`meta` is five, `tool_calls` three); a cast of the column to text reads all of its leaves, which is what the figure counts. A page with the text cut in SQL fetches the same bytes as one with it whole.

### What the figures point to

Proposals for the forms, each from the tables above:

- **The page SQL writes the text; the reader learns nothing.** A filter must compare in SQL the text the cell shows.
- **The text is DuckDB's own,** the one every SQL reader already shares and the one that is the same from every source, unless the owner wants text that parses back enough to accept it differing by source (`FLOAT` lists respelled, nulls added) or a JSON Lines file's nested keys stored as JSON. **Its cost, on lists of floats:** it is the slowest form to write (a page of embeddings 115 to 146 ms against 37 to 92 as JSON text, cut or whole; a filter or a grouping over the whole column 1.8 to 3.4 s against 0.7 to 1.2), which the filter already pays today.
- **The page carries the text cut, and the Row tab asks for one row's whole** (9 ms from a typed table, 56 from a Parquet file, timed as JSON text): the cut took the app from 142 MiB to 14 on embeddings as JSON text and costs no frame. **The length is the board's to choose** between what was measured, 200 characters (222 KiB a page) and 10,000 (10 MiB a page, `row::MOST_CHARS`); a cell draws a line, so 200 is proposed.
- **A JSON Lines file's nested keys stay typed in the chunk tables:** smaller, faster to page, and what "Nested values" needs for a list's length and a struct's keys.
- **Where the cast is written:** a Parquet file's page SQL is the engine's adapter's, pinned as text for the observatory's contenders. Tycho's `table::Source` already wraps it, so a cast written there leaves the core and the fixture as they are; it has to be written as well where a filtered view's pages and a sort's copy are read, which don't go through the page SQL (`view_rows.rs`: `numbered_sql`, `copy_page_sql`), or those views would show the typed value.

## Reproducing it

```sh
just tycho build && just tycho preview      # the release build, at localhost:4173
just tycho nested-files                     # the nested test files, about 0.6 GB
just tycho jsonl-read                       # about 5 minutes, three browsers
just tycho nested-text                      # about 4 minutes
```
