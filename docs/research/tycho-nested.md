# Tycho: a nested value read whole, and a nested column's own answers, tried

Research for Tycho's "Nested values" (`apps/tycho/PLAN.md`): how a list, an object, or an embedding is read whole for a tree in the Row tab, and what a nested column should answer in each feature. **Everything here is a finding with its evidence, or a proposal that follows from one;** the owner decided on 2026-12-21, and the decisions are in `apps/tycho/docs/DECISIONS.md`, "Scope". They follow what is proposed here but in some words, and for what they add: a list's or an object's profile has no Distinct, a `JSON` column's refused sort says it is kept as JSON, a grouped view's nested key has no sort, and a remote tree is read unasked only on a row already allowed, whatever the size. Where a decision differs from this file, the decision holds.

The bench is `apps/tycho/perf/nested-tree.ts` (`just tycho nested-tree`), over the files `just tycho nested-files` generates. Run 2026-12-21 on the release build whose app code is `9e648abf`'s, through `?bench`'s bridge, in Playwright's Chromium, Firefox, and WebKit, headless, on macOS, DuckDB v1.4.3 (DuckDB-Wasm 1.32.0). A figure is Chromium's unless it says otherwise. What a cell's text reads as, and what reads it, is in [`tycho-jsonl.md`](tycho-jsonl.md), "A nested value's way to its text" and "A nested column, feature by feature".

## The tree's data

### As JSON, a typed value loses what it was; with each leaf as text first, nothing

A JSON Lines file's nested key is a `JSON` column, the file's own text: it is read as it is. A Parquet file's has a type, so it has to be written as something the tree can be read from. `drop/nested-typed.parquet` holds 13 columns of what JSON has no form for. Each was read three ways, and the three browsers agree on every value:

| The value | DuckDB's text (the cell) | `to_json` | Each leaf cast to text, then `to_json` |
|---|---|---|---|
| `FLOAT[]` | `[0.8116034, 1.5, 1e-07, NULL]` | `[0.8116034269332886,1.5,1.0000000116860974e-7,null]` | `["0.8116034","1.5","1e-07",null]` |
| `DOUBLE[]` | `[nan, inf, -inf, -0.0]` | `[NaN,Infinity,-Infinity,-0.0]`, which `JSON.parse` and `serde_json` refuse | `["nan","inf","-inf","-0.0"]` |
| `DECIMAL(9,2)[]` | `[1.10, 2.00]` | `[1.1,2.0]` | `["1.10","2.00"]` |
| 23 digits, `DECIMAL(38,0)[]` | whole | whole in the text, lost by a parser that reads doubles | `["12345678901234567890123"]` |
| `MAP(INTEGER, …)` | `{2=[a, NULL], 10=[]}` | `{"2":["a",null],"10":[]}` | the same |
| `MAP(STRUCT, …)` | `{{'k': 1}=2}` | the key as DuckDB's text, `{"{'k': 1}":2}` | the same, its value `"2"` |
| `BLOB[]` | `[\xAA\x00Az]` (from DuckDB 2.0 on, `['\\xAA\\x00Az']`) | the escapes as text | the same |
| names that need quotes | quoted | whole | whole |

**Proposed: the third form.** The value is cast to its own type with every leaf `VARCHAR`, then written by `to_json`. Every leaf is then the text DuckDB prints in a cell of that type, NULL stays `null`, and a leaf's kind (whether it's drawn in quotes) comes from the column's type, not from the JSON. It costs no more to read than plain `to_json` (below; an embedding's is a third smaller, its floats not respelled as doubles). It needs the type's name read into a tree: about 60 lines in the bench's prototype (`textType`), which handled every type here, quoted names with commas, brackets, and doubled quotes among them. An `ENUM`'s name, which holds quoted values, isn't among them and wants a test.

Two things it leaves:

- **A missing field and a NULL one read alike** in a struct, since a struct's every row has every field. The tree says NULL for both, as the cell does.
- **A map's keys are text,** in the map's order; the type says what they were.

With it, neither a query that unnests a level at a time nor the engine's reader learning nested types is needed, so the engine's core isn't touched.

### One value's read

One row's value, the median of five rows far apart; the range over the three browsers, each leaf as text (or the `JSON` as stored):

| From | `meta` (an object four deep) | Ten nested values of 101 columns | An embedding, compressible | An embedding, not |
|---|---|---|---|---|
| The Parquet file | 4–7 ms | 16–28 ms | 53–57 ms | 33–38 ms |
| Through a filter's index | 5–8 ms | 20–29 ms | 52–75 ms | 33–34 ms |
| A sort's copy | 1–2 ms | 3 ms | 4–5 ms | 4–5 ms |
| A JSON Lines file's chunk | 1–3 ms | 2 ms | 16–18 ms | (Parquet alone) |

The compressible embedding is one row group of 20,000 rows with floats that repeat, the slower case; `embeddings-random` has floats that don't, in row groups of 4,096. The older notes' 73 ms for a wide row read all 101 columns.

- **All of a row's nested values cost one query, 16 to 29 ms at the median on 101 columns** (35 at the slowest) so nothing is saved by waiting for a twist.
- **Next row held down** (20 rows asked 33 ms apart, each canceling the one before) never piles up: the last row's value came 2 to 38 ms after its ask on `nested-wide` and 7 to 99 ms on an embedding. Where a read is slower than the key's repeat, most asks are canceled unanswered (1 of 20 answered on the compressible embedding), so the fields wait until the key is let go.

**Proposed:** the tab, open and showing a row, asks for all of that row's nested values in one query as the row is shown, and the next row's ask cancels it. **No layout shift:** the tab keeps the row before it until the new row's trees land or 100 ms pass, so nearly every row is drawn once, its trees open as they will stay. Past 100 ms the row is drawn with each nested field as one line, *"Reading…"*, and its tree lands closed in that same line, with its count, for the visitor to open. That late line is the one state a screen reader is told of.

A read that fails leaves the cell's text, and *"Couldn't read this value whole: "* with DuckDB's reason and Try again. When DuckDB stops, the tab goes the recovery's way, as its other values do. On a JSON Lines file still loading, a column that widens replaces the rows, and the read is sent again (`Moved::ReadAgain`).

### On a remote file

From a host of the bench's own, the switch on, what each read fetched:

| Read | `nested-wide`, 12.2 MB | `embeddings-random`, 56.6 MB |
|---|---|---|
| A page of 1,024 rows, nested values as text | 6 requests, 12.2 MB | 6 requests, 22.4 MB |
| The value of a row in it, whole | nothing | nothing |
| The value of a row whose page wasn't read | nothing (all of it held) | 6 requests, 22.4 MB |
| The page that holds that row | nothing | 1 request, 16 KB |

The 22.4 MB is DuckDB-Wasm's read-ahead (16 KB, 64 KB, 256 KB, 1 MB, 4 MB, 16 MB), which the ledger's figures already count. **A value read for a row on screen fetched nothing.** That it fetches again once later reads have pushed the page's bytes out follows from how the read-ahead works, and wasn't run.

**What the ledger says of that read** (`consent.rs`, `request_page`; `table.rs`, `Rows::read`): asked as a page is, one row of a page that was allowed is granted at once, filtered or not, since its row group is one of the page's. A sort's copy and a grouping's table are DuckDB's own memory, and ask nothing. Two cases aren't that:

- **A row whose page was never read** (jumped past, or held) has no cell text either: its own values wait on the same ask today, drawn in the table's place. Its trees are read in that same query, so there is one ask and one press.
- **A grant that ended while its page stayed loaded** (the view's filter changed and back). A tree's read would then ask over a table that has its rows.

**Proposed: a tree never asks by itself.** Where the ledger wouldn't grant its read at once, the field keeps the cell's text and says *"Not read whole: it would fetch 22 MB"*, with a press that does. Two things to build for it: the ledger answering without making an ask, and a read of its own, since `Rows::read` cuts each nested value at 10,001 characters and holds one row's read at a time (a second would cancel the first).

### The parse

`JSON.parse` reads a number as a double, keeps the last of a repeated key, and moves number-like keys first. So does `serde_json` as this build has it, but for the keys' order, and its feature that keeps digits (`arbitrary_precision`, off in this build by `cargo tree`) would reach every crate in it.

A small reader over `serde_json`'s `RawValue`, already on in this build, loses none of it: it reads one level, giving each key and its value's own text. Tried in a scratch crate: `{"id":12345678901234567890123,"z":1.10,"2":0,"1":"a","a":1,"a":2}` came back whole, in order, both `a`s kept, and a list nested 100,000 deep didn't overflow. Compiled to wasm and run in Node (not in the app; the crate was a throwaway and isn't kept, nor its output), one level's read:

| The value | Size | One level | With least and greatest |
|---|---|---|---|
| 768 numbers | 16 KB | 0.1 ms | 0.2 ms |
| 100,000 numbers | 2.2 MB | 4.9 ms | 6.9 ms |
| 200,000 numbers | 4.3 MB | 9.8 ms | 13.8 ms |
| 1,000,000 numbers | 22 MB | 49 ms | 69 ms |
| 35,000 objects | 4.0 MB | 6.0 ms | |

**Proposed:** the crate keeps the row's texts and reads a level when it is opened; the page is given that level's lines and never the JSON.

**Found as it was built, 2026-12-21 (native DuckDB 1.4.5): `serde_json` refuses some of what a `JSON` column holds.** DuckDB takes a bare `NaN`, `nan`, `Infinity`, or `inf` as JSON and keeps it, and text cast to `JSON` unchecked may hold a comma before a closing bracket. The reader built splits a level itself, by its quotes and brackets, with the same digits, order, and repeated keys. It wasn't timed. Two smaller finds: `read_json` respells a nested number (`1.10` as `1.1`, `1E5` as `100000.0`, `-0` as `0`; a whole number keeps its digits), so a JSON Lines value isn't quite the file's own text; and a `DECIMAL(2,2)` prints `.10`, which isn't a JSON number.

### The caps

- **The read isn't the limit.** A million doubles (22 MB) are read in 146 to 188 ms, 100,000 in 15 to 20, 10 MB already stored as JSON in 5 to 8, and a line's most, 32 MiB, in 17 to 19.
- **The page's lines are.** 100 lines were laid out in 2 to 5 ms, 1,000 in 12 to 37, 10,000 in 110 to 339, and 100,000 in 1.2 s (Chromium) to 3.7 s (WebKit). **Long texts are dearer:** 100 lines of 10,000 characters each took 37 to 134 ms, and 1,000 took 0.4 to 1.4 s. These are lines in a box of the bench's own, as wide as the tab; the tab itself isn't built.
- **An image is long text.** 100 KB of bytes that don't print are 500 KB of escapes, 1 MB are 5 MB.

**Proposed:**

- A value past **4,000,000 characters** isn't read as a tree. The query answers its length alone (`CASE WHEN length(j) <= … THEN j END`; as fast as the read, and nothing crosses), and the field keeps the cell's text, with *"12,400,000 characters: too long to open as a tree. Its first 10,000 are shown."* That holds about 185,000 full doubles, 300,000 floats, or an 800 KB image.
- A level opens **100 lines** at first (a list of numbers, eight: below). The rest come by a press: *"Show all 768"* where they are 1,000 or fewer, else *"Show 1,000 more of 24,000"*, as often as it's pressed.
- A text in the tree is drawn to **300 characters**, then *"Show all"* to the tab's own 10,000, with its length past that, as a long text's is.

## A nested column in each feature

Each starts from what runs today, read in the code. The costs are over every row of `nested-wide` (50,000) and `embeddings` (20,000 lists of 768 floats).

### What it costs

| Over every row | `tags`, 3 texts | `by_user`, a map keyed by ids | `embedding`, Parquet | `embedding`, JSON Lines |
|---|---|---|---|---|
| Grouped by its value | 20 ms | 17 ms | 245 ms | 628 ms |
| Grouped by its text | 13 ms | 13 ms | 1,621 ms | 608 ms |
| Its most common values, as today | 12 ms | 13 ms | 1,600 ms | 617 ms |
| Its lengths | 8 ms | | 114 ms | 1,218 ms |
| Its first-level keys | | 11 ms | | |

The other two Parquet columns grouped by their text are dearer by 5 to 12 ms (`messages` 24 to 28 ms, `usage` 11 to 18), and `tags` and `by_user` cheaper by 2 to 8, across the three browsers. Firefox and WebKit are within a third of these or a few milliseconds, the widest gap an embedding's text in Firefox (2.1 s to group by it, and the same for its most common values). A sort's copy of `embeddings` holds 50 MiB from the Parquet file and 125 MiB from JSON Lines **whichever column it is sorted by**; sorting by the embedding takes 425 ms against 258 by its id (950 against 628 from JSON Lines, 1,483 in WebKit).

**The memory of a grouping by an embedding's text, measured 2026-12-21** (`just tycho nested-tree --only memory`, Chromium; the texts' four runs agreed, the value's is one; each peak over what was held, a floor, since three readings land while one builds):

| 20,000 embeddings grouped into a table | Peak | Kept |
|---|---|---|
| `embeddings`, Parquet, by its value | 198 MiB | 50 MiB |
| `embeddings`, Parquet, by its text | 522 MiB | 66 MiB |
| `embeddings`, JSON Lines, by its text | 887 MiB | 125 MiB |
| `embeddings-random`, Parquet, by its text | 542 MiB | 70 MiB |

The app reserves 2.3 MiB for each. Native DuckDB's own peak (one thread) goes with the text's size: 3.4 to 3.5 times it from Parquet at 5,000, 10,000, and 20,000 rows, and about 4 for each byte more from a table, a plain `VARCHAR` column's the same as a `JSON` one's. The text's `md5` as the key, the text kept beside it, saves little (552 MiB against 604). Near DuckDB's limit it takes less: 160,000 rows grouped at 2,870 MiB; 280,000, or 80,000 beside 1.8 GiB held, end in DuckDB's out-of-memory error with everything given back. Decided the same day: the reserve stays (`apps/tycho/docs/DECISIONS.md`, "Scope").

### Proposed, feature by feature

- **The kind: a fifth, nested,** in `filter::Kind`, so each `match` that lists the kinds has to say what it does. **Many places don't list them, and the compiler would pass over each:** the lists of every kind (`catalog.rs`' `ANY`, `group.rs` twice) and the case left over that makes a column text (`filter.rs`, `Kind::of`); every `== Kind::Text`, which would silently stop reading a nested column as its text (`filter.rs`: `contains` and `starts`, and the filter's own cast; `group.rs`: a spread's cast; `panel.rs` twice); and the `matches!` and wildcard arms in `filter.rs`, `group.rs`, `panel.rs`, `preview.rs`, `written.rs`, `command/plan.rs`, and `command/complete.rs`. So the kind goes in with each of these read, and with a test that a nested column still filters, finds, and spreads by its text.
- **A JSON Lines key whose values mix kinds: nested too, by its type.** The plan proposed text, told by the file's reading (`jsonl.rs`, `Read::Mixed`). But `Kind::of` has only the column's type, at some 35 places; the reading speaks for the first chunk alone; and a Parquet file's own `JSON` column has no reading. All a mixed column loses is its sort, which orders `10` before `9` today. The tree is drawn by the value, not the column: a scalar in a nested column shows as it does today.
- **The cell and its popover: as today,** the value's text cut to the column's width, the popover's "Focus row in panel" the way to the tree. A short form ("3 items: billing, …") would part the cell from what a filter, find, and a copy read, or ask the table to draw one text over another.
- **A filter, find, Keep, Leave out, a table's copy: as today,** over the text. The filter editor gains one line, since a Parquet file's spelling isn't what a visitor would type: *"Matched as the text its cells show, like `{'role': user}`."*, its example a fixed one for each kind of file, so nothing is read for it.
- **Sort: refused.** The same values sort two ways by the kind of file: a Parquet file's list item by item (`[9]` before `[10]`), a JSON Lines file's by its text (`[10]` before `[9]`), both under "A to Z". The cost is no reason either way: every sort's copy holds the column already. The items and the header's arrow are left out; typed: *"tags holds lists: there's no order to sort them by."* (objects: *"meta holds objects: …"*; a `JSON` column: *"extra holds nested values: …"*, since its type doesn't say which). A view's refusal is one for every column today (`Controller::unsortable`), so this needs one a column; the table has it (`.sortable` on a column). What offers a sort and has one flag for all: a header's and the column list's menu, the column list's Sort button, the toolbar's Sort editor (its column choice), and the bar's completion. Against the refusal: as today with words that say the order (two orders to word, by the file); or by a list's length, a different question from the one asked, and none for an object.
- **A grouping's key, `duplicates`, `distinct`, `top`: kept, and by the text on a Parquet file too.** Equal values that print differently are one group today, and its "Show rows" then keeps only the rows with the text shown: `[0.0]` and `[-0.0]`, `[nan]` and `[-nan]`, `[1 day]` and `['24:00:00']`, each checked on native DuckDB. No two different values tried printed alike. **By the whole text, never the page's 10,000 characters** (two long values that start alike would be one group), a grouping, the profile, and a pivot agree. A summary's `distinct` the same way. The grouped table's key is then text in DuckDB, so its column has to go on saying it was nested: that is what cuts it in a page and takes "Show rows" off a cut one. "Show all rows" matches a row to its group by the same cast (`group.rs`, `key_match`). `duplicates` over every column is a grouping by every column, and pays for each nested one. Its price is an embedding's: 1.6 s against 0.25 for 20,000 rows, on keys of about 10 KB each, so about 200 MB of text where the values are 61 MB. The memory wasn't measured.
- **The profile, for a list: its lengths** (least, greatest, median, bars) in place of its most common values. On a Parquet file that is 14 times cheaper for an embedding; on JSON Lines, twice as dear as what it replaces, 1.2 s for a file of 302 MB. The words: *"3 items in every row"*, or *"1 to 40 items, half have 6 or fewer"*. A JSON key can hold a list in one row and an object in the next, so its lengths are taken where `json_type` says a list, and the others counted. Which profile a `JSON` column gets is what most of its values are: lists, objects, or neither, whose most common values stay as today. A fixed array (`FLOAT[768]`) is a list of one length.
- **The profile, for an object: its first-level keys,** each with its share of rows: *"prompt_tokens 100%"*. A struct's keys are its type's, a map's and a JSON object's are read. **Keyed by ids, it says so and lists none:** past 100 different keys where the most common is in under half the rows, *"5,000 different keys, none in more than 23 rows: it looks keyed by an id."* On `nested-wide` this parts `usage` (3 keys, each in every row) from `by_user` (5,000); a test holds it on either side of each line.
- **What the profile's new rows read on a remote file is what today's read:** the column's own bytes, so the figure stays the column's. At which stage they land is unchanged: a sample's first, then every row's.
- **The selection's summary, a format, a width, pin, hide:** as a text column's. The kind's new arm says text in each.
- **A view that sorts by a nested column** (kept on the device, or a link): the written form already has the shape, a filter its column's type no longer takes (`Misfit::Filter`). A sort needs the same: *"The view sorts by tags, which holds lists: there's no order to sort them by."* It then goes as any other misfit does: a link's file opens as All rows; a kept view isn't opened and stays kept, with Forget it; and All rows kept with such a sort opens without anything kept of it. That last is a lot to lose for a sort, but no build is deployed that kept one.

### The Row tab's tree

- **Open at first: the first level of an object (its first 100 keys), and of a list of up to 20 items that aren't all numbers.** A longer list and deeper levels start closed, each with its count ("3 fields", "4 items").
- **A list of numbers: its first eight, its count, and its least and greatest,** then "Show all 768". `nan` and the infinities are left out of least and greatest, and said with NULLs where there are any: *"768 numbers, 2 of them NULL, 1 NaN"*. They are compared as doubles and drawn in their own digits, so of two integers alike in their first 15 digits either may be named.
- **Empty and absent are told apart:** `[]` as "no items", `{}` as "no fields", NULL as the tab's own NULL.
- **On the next row, the twists stay as they were by their path** (`meta.model` open stays open), until the view or the file changes: reading one key down the rows is what the tab is for. The page holds them, since the crate is asked a level at a time; the check presses Next row with one open.
- **A list of buttons with their state, not a tree's roles.** A `tree` takes the arrow keys and needs one focus stop for the whole field, and the browser's own reading of lists (levels, "3 of 4") comes free with `<ul>` and `aria-expanded`. Every key and value is a text node, so the browser's find and select-all reach what is open.
- **Opening a twist moves nothing above it,** and the tab's scroll stays; at a phone, the same tree in the sheet.
- **The field's copy: the whole value as JSON,** one button with one meaning. A JSON Lines file's is the file's own text. A Parquet file's needs care, since the tree's data has every leaf in quotes: numbers and booleans are written bare by the type, with DuckDB's digits, but for `nan` and the infinities, which JSON can't write bare and which stay in quotes. Pressed while the value reads, it waits for it (the clipboard takes a promise already, `copyRowText`). Past the cap, or where the read failed, it copies the cell's text, as today, and says so. Against it: a second item in the field's menu, "Copy as JSON", which leaves the button as it is and hides the whole value one step further.
- **In a grouped view, a nested key from a Parquet file is its text,** as in its cell: grouped by the text, there is no value left to open. A JSON Lines file's key is JSON either way, and opens.
- **Keep, Leave out, and "Show rows" stay off a value past the page's cut,** whole in the tab or not, as decided 2026-12-20.

## What is left open

- The parse was timed in Node, not in the app's wasm on a visitor's machine.
- An `ENUM` inside a nested type: its name holds quoted values, which the bench's reader of type names wasn't given; the crate's reads one (2026-12-21, `just tycho nested-check`). (A `UNION` can't come up: a Parquet file has none, and a JSON Lines file's nested keys are `JSON`.)
- A remote value's read once the read-ahead has let its page go: not run yet. The tab's own frame is built and was timed (2026-12-21, the release build, `nested-long` as JSON Lines and as Parquet, one reading each, the three browsers running at once, from the press to its frame's end, the crate's answer included): 100 lines in 22 to 23 ms in Chromium, 19 to 29 in Firefox, and 33 to 49 in WebKit; 1,000 more in 40 to 48, 46 to 65, and 68 to 80.

## Reproducing it

`just tycho nested-files`, `just tycho preview`, then `just tycho nested-tree`. By pass and by browser (`--only`, `--browsers`): `typed`, `caps`, and `remote` take seconds, `value` under 20 s a browser, `features` about a minute, most of it loading the JSON Lines files. Each run is written to the gitignored `apps/tycho/perf/results/raw/`.
