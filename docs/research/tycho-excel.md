# Tycho: Excel files read and written, tried

Research for Tycho's Excel files (`apps/tycho/PLAN.md`): whether DuckDB's Excel extension or a reader in Rust gives a workbook's right cells, and what each costs to load. **Everything here is a finding with its evidence, or a proposal that follows from one;** the owner decided by forms on 2026-12-30, and the decisions are in `apps/tycho/docs/DECISIONS.md`, "Scope". Where one differs from this file, the decision holds.

The reading and the loading were tried first, then a view written and a full sheet (both 2026-12-30).

Tried on the release build of `a4b50882` (DuckDB 2.0.1, DuckDB-Wasm 1.33.1-dev136.0, the Excel extension `81bb84b115`), headless, in Playwright's Chromium, Firefox, and WebKit on macOS (Apple silicon), and on native DuckDB 2.0.1. The scripts: `just tycho xlsx-read`, `xlsx-rust`, `xlsx-load`, `xlsx-write`, `xlsx-full`. Nothing of the app or the engine was changed.

## The lines it is judged by

The owner's, fixed before a workbook was read; the milestone's plan holds them whole. In short: (1) no wrong value with nothing said, right being the stored value with the kind its format gives it; (2) a visitor who opens no workbook pays at most 200 KiB and 100 ms, and no start can fail on it; (3) the open file is lost only once the workbook is open; (4) between two that pass, right beats warned over ten common cases, then less code kept in Tycho, then fewer bytes; (5) a full sheet within 30 s and 2 GiB.

## The answer

**DuckDB's extension fails the first line, and Tycho can't catch it without reading the workbook's XML itself. The Rust reader passes it.** It reads a full sheet in 8 to 10 s, inside the fifth line. *Proposed: the Rust reader for reading.*

**For writing, both can be made to pass, and the Rust writer needs less of Tycho.** The extension as it comes changes values and can write a file Excel opens empty; at its best it still loses the spaces at a text's ends, unsaid. *Proposed: `rust_xlsxwriter`, in one module with the reader* ("What each pair comes to", below).

## The workbooks

- **32 written by a script** (`apps/tycho/data/xlsx_files.ts`), one case each, their cells by hand (`xlsx-expected.ts`), and eleven more kept as made: one with a password, one `.xls`, and three (`types`, `mixed`, `formulas`) saved again by each of LibreOffice 26.8, Google Sheets, and Numbers. The cells by hand were written before any reader ran, and an independent reader (openpyxl) agreed with them but for day 60 of 1900 and the ISO's Strict form, where it is known to be wrong. `formats.xlsx` came later, from reading the extension's source. **Excel itself agrees** (for Mac, the owner's, 2026-12-30): `CHF 120.50`, `5-Jan`, `1/5`, and `7.5 hrs` in `formats.xlsx`, and all 17 cells of `dates.xlsx`, 2/29/00 for day 60 and `###` for a date out of range among them.
- **47 more that Excel itself saved,** by what each file says of its program: test files of calamine's and of DuckDB's extension (both MIT), fetched and not kept here. **No workbook was saved from Excel for this:** the owner's, the Mac app without a subscription, opens a file (`types.xlsx` did) and saves none.

## The common cases

| | DuckDB's extension, at its best | The Rust reader |
|---|---|---|
| 1. Dates and date-times keep their kind | **Silently wrong** for formats Excel's own menus write: a `d-mmm` or `m/d` date reads as 46027, and 120.50 in Swiss francs as the time 12:00:00 | Right |
| 2. A zip code kept as text | Right in a column of text. **In a column of numbers it is made a number,** its zeros or its long digits lost | Right |
| 3. A number shown `00000` | Can't tell | Shows them |
| 4. Rows after a blank row | Dropped unless asked (`stop_at_empty = false`), then right | Right |
| 5. Numbers, or dates, with text far down | Refused as it comes. Read as text and typed after: right, but **a date-time in a column of dates loses its time, and a date in a column of text is 46027** | Right |
| 6. A first empty cell | Refused, or NULL, as it comes; right typed after | Right |
| 7. A formula's saved result | Right; yes and no are 1 and 0 beside text | Right |
| 8. An error told from an empty cell | As its text; NULL if errors are ignored | Right |
| 9. Title lines passed over | **As it comes, one column of three and the rows after the blank one gone;** right with a range | Right |
| 10. The sheets listed | **Can't:** its error names five at most, by the alphabet, a hidden one like any other | Right, with which are hidden and which are charts |
| A formula with no saved result (not scored; not noticing it fails a way) | **Not noticed:** empty | Noticed |

"At its best" is the most the extension's own answers can be made to say: the sheet read whole as text, then each column typed by asking the reader the type of its first cell with a value.

**Why it can't be caught:** the extension answers a column's type and a cell's text, never a cell's kind or its format. As text, a date is `46027`, the same as the number. It decides a date by looking for letters in the format's code (`dd`, `yy`, `h`), so `CHF` holds a time and `d-mmm` holds nothing. It never reads the 1904 setting, so every date of such a workbook is four years and a day early. To tell any of these Tycho would read the zip's styles and cells itself, which is the reader the extension was to save it.

**Over the 47 files Excel saved:**

| | Every cell right, or as its text | Refused | A silent difference |
|---|---|---|---|
| The extension as it comes | 28 | 3 | 16: rows or columns missing in 11 |
| The extension at its best | 39 | 1 | 7: dates as numbers, date-times as numbers, yes and no as 1 and 0, an escaped character kept |
| The Rust reader | 47 | 0 | 0 |

The first two are held to the Rust reader's cells, so the third row rests on another check: **the Rust reader against openpyxl, over 117 public files and 11,686 cells.** In the files Excel saved, two cells differed, both where openpyxl leaves an escape (`_x000D_`) unread. In the others: a time of day under a date's format (we say 1899-12-31 12:00), spaces at a text's ends where the file doesn't ask to keep them, and an ISO date in a cell marked text.

## The other cases

- **1904 dates:** right in Rust; four years early in the extension, with nothing said.
- **Day 60 of 1900,** a day that never was: Rust says 1900-02-29, as Excel shows it, which no date type holds, so the reading has to choose. The extension is a day early for every date before March 1900.
- **20-digit numbers** are the double the file stores in both. **20-digit text in a column of numbers** keeps its digits in Rust, not in the extension.
- **What can't be opened:** Rust tells a password by name; a file cut short, a CSV under the name, and an `.xls` all say "invalid Zip archive"; a zip with no workbook says which file is missing. The extension's words are the same but for the password, which it can't tell.
- **An `.xls`** is read by calamine too, through another door this bench doesn't open.
- **Files calamine refuses,** of the public ones, that another reader opens: one, a cell with an extension list inside it, which no program we know of writes.
- **Hidden rows and columns:** neither says. In Rust it is a scan of the sheet's `<cols>` and of each row's `hidden`, some 40 lines (an estimate, not built). **Merged cells:** calamine lists them; the extension doesn't.

The extension's answers (42 workbooks, five ways each, and `formats.xlsx` three ways) are the same in native and the three browsers, and so are the Rust reader's of all 43.

### What Google Sheets and Numbers write

Found in their own files, each read in the XML before it was judged:

- **Numbers keeps a time of day as a date-time on day 1:** 8:30 is 1.354, under a format that shows the time alone. Our code read it as 1900-01-01 08:30:00, and now says a time for days 0 and 1. *A time's format over a real date is still a date-time, so the date isn't lost unsaid; the extension answers the time alone.*
- **Numbers saves a formula that fails (`1/0`) with no result,** so the error isn't in the file, and "no saved result" is all that can be said. The extension says empty.
- **An empty text as a formula's result:** Numbers writes the cell's type and no value. calamine gives nothing for it, as for a result never saved, so **the Rust reader would count that cell as "no saved result" where it has one:** the one cell of the 43 workbooks it gets wrong, a warning too many and never a value wrong unsaid. LibreOffice's and Google's are told apart.
- **Google saves an error as the text `#DIV/0!`,** which nothing can tell from the same text typed.

## The Rust reader

- **`calamine` 0.41.0,** MIT, and 50-odd crates under it; `deny.toml`'s bans, sources, and advisories pass.
- **175 KiB as brotli 11** (524 raw), with a CSV writer and this bench's own code in it, against the extension's 152 (652 raw). It holds readers of `.xls`, `.xlsb`, and `.ods` that can't be left out by a feature. Only a visitor who opens a workbook fetches it.
- **What Tycho would keep beside it:** some 250 lines in the bench: what a number's format says it is (a date, a time, a length, zeros), a serial number as a calendar date, and the rows as CSV. calamine says "date or time" and no more.
- **A formula with no saved result takes a second pass over the sheet:** calamine gives a cell's style or its formula, not both in one read. It needs to be made only where the first pass met a cell with nothing in it, and after the rows are shown, since such a cell is empty either way.
- **A full sheet:** "A full sheet read", below.
- **A small workbook is a table in 25 to 50 ms** (`types.xlsx`, `mixed.xlsx`), three browsers. The extension takes 150 ms in Chromium, 6 in Firefox, and 360 in WebKit to say the columns of a file of 3 KB, by its many small reads of the file (inferred: a query that reads nothing answers in 1 ms), and its best way asks once a column more.
- **Its rows reach DuckDB as CSV,** in pieces, read with each column's type said (`auto_detect = false`), so nothing is guessed twice: every cell the same after, in three browsers, on the three workbooks tried. The types come from the kinds each column held, so they are known only once the sheet has been read to its end.
- **Where it runs.** In a worker of its own, the page's policy refuses it: Trusted Types want a policy of its own named, one more word in `trusted-types`. **Inside DuckDB's worker, as a plugin's fragment, it runs under the policy as it is,** in three browsers; there it holds DuckDB's queries while it reads.
- **It touches nothing of the start, the lock, or the open file:** no byte before a workbook is chosen, and a workbook that fails to read has replaced nothing.

## The header row

*Tried 2026-12-30, for the owner's form: a rule over the cells by hand (`xlsx-expected.ts`), in a scratch script.*

**The rule:** of the first 50 rows, each with a cell is looked at in turn. One with fewer filled cells than 0.8 of the median of the 20 rows under it (those with a cell) is passed over. The first that isn't is the header if its cells are all text, or if some are and the rest are years (1900 to 2099) or dates that rise from left to right; otherwise it is data, and the sheet has no header. A row with nothing under it is the header.

**38 of 39 workbooks, and 10 of 11 more shapes.** The misses: `merged.xlsx`, whose header is two rows, the upper one merged (it takes the upper), and a table of text alone with no header (its first row becomes the names). The shapes: years across; months across, as dates; a title, a row holding only a year, then the header; two lines of a name and its value, a blank row, then four columns; one such line, a blank row, then three columns; data whose second column is a year, with no header; text alone with no header; a row of units under the header; a header over rows mostly empty; one column; a long note, then the table.

**DuckDB's extension over the same sheets as raw text** (`all_varchar`, native) gives each cell's stored number, dates and times as their serial numbers and errors as their text, so with each column's kind known SQL can convert them: right for every value converted in `formats`, `dates-1904`, and `types`. A date inside a column of text can't be told from a number there.

## How the extension would load

Kept for the writer, which is decided apart.

### Before the lock, for every visitor

From DuckDB's start to its lock, median of 5 (the range), a local server:

| | As it stands | `LOAD excel` before the lock | All three extensions fetched ahead |
|---|---|---|---|
| Chromium | 608 ms (589–700) | 623 (590–666) | 617 (607–658) |
| Firefox | 1,033 (1,031–1,105) | 1,098 (1,066–1,125) | 1,061 (1,050–1,129) |
| WebKit | 1,536 (1,499–1,708) | 1,514 (1,475–1,541) | 1,567 (1,510–1,608) |
| **Each extension 100 ms away:** Chromium | 838 (818–973) | 975 (970–1,001) | **622 (620–719)** |
| Firefox | 1,256 (1,245–1,322) | 1,393 (1,379–1,519) | **1,149 (1,118–1,169)** |
| WebKit | 1,714 (1,694–1,800) | 1,846 (1,835–1,859) | 1,846 (1,829–1,852) |

- The `LOAD` itself is 17 to 27 ms, and then the network's distance once more, since each is asked for only when the last has loaded. **So it is under the 100 ms line on a near server and over it (130 to 140 ms) at 100 ms away.**
- **Fetched ahead, side by side, all three cost less than today's two** in Chromium and Firefox: the worker's own request is answered from the browser's cache, one request an extension. **WebKit asks again,** two requests an extension and nothing gained. *This would make every visitor's start faster with no Excel in it:* for the engine's `PLAN.md`, "A faster start".

### A load that fails

- **As JSON's is loaded, a 404 fails the lock, and an extension that never answers holds the start for good** (not locked in 12 s, three browsers): DuckDB's request waits on the worker with no limit.
- **Fetched ahead with a limit, and `LOAD` sent only if it came,** the start goes on without it in both cases, in three browsers (at 3 s with a 3 s limit). It took a wrap of Tycho's own around the bridge's `query` that answers the step with a `SELECT 1`, **and no change to the engine's core.**

### A second DuckDB beside the first

Tycho's page, a 1 GB CSV open in it (9,405,186 rows), and a second engine started from the shipped chunk: Parquet and Excel loaded, locked, a small workbook read into a table. One run each.

| | Locked | The workbook read | The first engine after |
|---|---|---|---|
| Chromium | 0.4 s | 0.6 s | answers, every row |
| Firefox | 1.1 s | 1.1 s | answers, every row |
| WebKit | 1.3 s | 1.9 s | answers, every row |

**The tab's whole memory (Chromium): 770 MiB with the file, 880 with both engines,** 823 a second and a half after the second ended. So the engine's JS holds two, and nothing needs bringing back. **Not tried: the swap itself.** Tycho's Rust holds one engine as a global, its plugins keep one worker (`web/src/engine/worker.ts`), and a swap would move the open file's whole machinery to the new one. That is work of Tycho's own and not in the engine's core, by a reading of both.

### DuckDB started again

Under the same file: locked 0.7 s after the stop in Chromium, 1.2 in Firefox, 1.4 in WebKit, **and the file's last row back 29, 38, and 27 s after,** once its offer was pressed, by the recovery that exists. So a workbook that failed after a restart would cost the open file half a minute. The checks before a restart (the file fetched, the zip read, the sheets listed) need a zip reader outside DuckDB, which is most of the Rust reader. A file from a URL wasn't tried: its grant is the recovery's, by its rules.

### What each way comes to under the lines

| | A visitor with no workbook | The open file | Code of Tycho's own |
|---|---|---|---|
| Before the lock, as JSON's | 152 KiB; 17 to 65 ms near, 130 to 140 far; **a start can fail or hang on it** | Untouched | The least |
| Before the lock, fetched ahead with a limit | 152 KiB; nothing in two browsers, up to 130 ms far in WebKit; no start fails on it | Untouched | A wrap of the bridge's `query`, a fetch |
| Started again for a workbook | Nothing | **Lost for half a minute if the workbook fails** | The restart's states, a zip reader |
| A second engine | Nothing | Untouched | The swap, a zip reader |
| The Rust module | Nothing | Untouched | A plugin or a worker, some 250 lines |
| A setting of the visitor's | Nothing | Untouched | Needs the settings panel, which isn't built |

**With two files open together in mind** ("More than one file"): a restart would drop both, a second engine can't join a table of one to the other's, and the module's rows are tables of the one engine like any CSV's.

## A view written

`just tycho xlsx-write`: 73 values of every type Tycho shows (`apps/tycho/data/xlsx-values.ts`), each with its cell by hand, each written to a workbook of its own on native DuckDB, its cell then read from the file's XML by a small reader of the bench's (`perf/xlsx-cells.ts`), so neither way is judged by a reader that was tried.

**The three ways:** the extension as it comes (`COPY … (FORMAT xlsx)`); the extension at its best, the values asked about first and what a cell can't hold cast to text in the `SELECT`; and `rust_xlsxwriter` 0.107.0, its rows handed over as a CSV that DuckDB writes, with each column's kind.

| | The extension as it comes | At its best | The Rust writer |
|---|---|---|---|
| Right | 48 | 52 | 52, four of them counted: three finer than a sheet shows, one with its zone gone |
| Kept as text | 3 | 17 | 17, counted |
| Changed | 20 | 4 | 3, counted |
| An empty text written as nothing | 0 | 0 | 1, counted |
| A file no XML reader takes whole | 2 | 0 | 0 |

Eight of the 73 came from the code review, after the real programs had been tried with the first 65. Four of them, and the zone, were wrong or uncounted in the bench's own Rust until then: a whole number past a double (written `INF`), a round decimal of 16 digits (text for no reason), `24:00:00`, and the last instant of 9999. **So the values by hand are what holds a writer, and the app's check starts from these.**

- **Long numbers.** The extension writes every digit in the XML, and each program reads them as a double: LibreOffice saved 9007199254740993 again as …990. Past 15 digits both others write text. The extension types a whole column, so **one long number makes its column text;** the Rust writer changes that cell alone.
- **Dates before March 1900** come a day late from the extension, since Excel counts a 29 February 1900 that never was, and one before 1900 is a negative number, which Excel can't show. An infinite date is day 2,147,509,216.
- **NaN and the infinities** are written by the extension as numbers no program reads (LibreOffice: 0).
- **A control character** is written by the extension as it is. **Excel opens that workbook with nothing in it** (whether it offered a repair first wasn't noted); LibreOffice drops every cell after it, and the formats too, so dates turn to numbers. It takes some thirty `replace`s in the `SELECT` to avoid. The Rust writer escapes it.
- **Spaces at a text's ends** are lost in Excel from the extension, which never asks for them to be kept (`xml:space`): the one loss no cast was tried for that is neither said nor seen.
- **A text past 32,767 characters** is written whole by the extension, and Excel cuts it. The bench's Rust cuts it and counts it. The limit is in UTF-16 units, two to an emoji, which DuckDB's `left` doesn't count, so the extension at its best cuts such a text shorter than it must.
- **Times to the microsecond** are held in the cell's number, and Excel shows the millisecond, rounded: 23:59:59.999999 shows as the next day. Nanoseconds are lost.
- **A zoned time** is written in UTC by both, its zone gone; the Rust writer counts it.
- **`24:00:00`,** a time DuckDB allows, shows as midnight from the extension as it comes, and the last 20 microseconds of 9999-12-31 round to a day no sheet has. Both others write text.
- **An empty text** is dropped by the Rust writer, so it reads as NULL does. The extension keeps the two apart.
- **Text that starts with `=`,** a zip code, `TRUE`, line ends, Japanese, emoji, and a nested value as its text: right in both.
- **How dates look in Excel.** The extension's are `05/01/26` for 5 January, day first, and its date-times show `####` until the column is widened. The Rust writer's format and widths are ours to say: `2026-01-05`.

**The shapes a view can have:** no rows, a column of NULLs, odd names, 16,384 columns, and a full sheet of rows are right in both. One row more is refused by both. **One column more is refused by the Rust writer, and written by the extension.**

**In the real programs,** the extension's at its best beside the Rust writer's, each of the first 65 values in one row:

| | The extension at its best | The Rust writer |
|---|---|---|
| Excel for Mac (its cells read by script) | Opens with no repair; the spaces lost | Opens with no repair; every cell as written |
| LibreOffice 26.8 | As written | As written |
| Numbers | As written | As written |
| Google Sheets | As written, but a carriage return dropped and `_x000D_` typed as text read as one | The same two, once its zip was in the plain form |

**Google Sheets refused the Rust writer's first file,** whose zip was in the form for parts past 4 GiB (`use_zip_large_file(true)`); the same workbook without it opened, the one thing changed. So the large form is for a sheet whose XML may pass 4 GiB and no other (fifty columns of a full sheet are 1.8 GB), and such a workbook is one Google may refuse.

Excel offered to repair some of the three files made to break it (a control character, a text too long, a column too many), all the extension's; which of them wasn't noted.

**An existing file isn't shortened by the extension** under `USE_TMP_FILE false`: a shorter workbook written over a longer one keeps the longer one's end. An export's file is always new, so it doesn't arise.

### Its time, its memory, and its size

`just tycho xlsx-full --only write`, one run each, to a file of the browser's storage. **Safari's engine writes there too, both ways, the file clean:** what wasn't tried before. Each sheet's checksum is native's.

| | | The extension | The Rust writer (of it, the CSV) | The file |
|---|---|---|---|---|
| The sample, 71,431 rows by 36 | Chromium | 2.1 s | 2.4 s (0.3) | 9.3 MiB |
| | Firefox | 2.6 | 2.8 (0.4) | |
| | WebKit | 2.1 | 2.1 (0.2) | |
| 1,048,575 rows by 10 | Chromium | 11.7 | 11.5 (1.0) | 56 MiB |
| | Firefox | 12.5 | 12.0 (1.2) | |
| | WebKit | 11.2 | 9.6 (0.9) | |
| 1,048,575 rows by 50 | Chromium | 45.7 | 54.3 (3.8) | 170 and 180 MiB |

- **The most the tab grew by:** 67 MiB with the extension and 205 with the Rust writer (both WebKit, a full sheet by 10). The module itself holds 10 to 12 MiB whatever the rows, since the workbook's bytes leave as they are made.
- **The Rust writer needs room for the CSV beside the workbook:** 95 MiB for a workbook of 56, 475 for one of 180.
- **With no storage,** out of DuckDB's own files: 14 s for a full sheet by 10 either way, with DuckDB's heap at 358 MiB for the extension and 613 for the Rust writer. **The extension's file has its stray first byte there, still, and so must be cut;** the Rust writer's doesn't pass through DuckDB.
- **The size can be said before the write.** The first 1,000 rows written and scaled up came within 4% on the sample, long text, and made-up keys, and 21% over on the asteroids, whose later rows are emptier.
- **DuckDB is free while the Rust writer works,** but for the CSV's second or so; the extension's `COPY` holds it throughout, as an export does today. By design, not timed.

## A full sheet read

`just tycho xlsx-full --only read`: workbooks of 1,048,575 rows (`just tycho xlsx-full-files`), the Rust reader in a worker of its own, each 8 MiB of its CSV made a table as it lands. **Every row was the source's in all nine runs,** by a digest over the tables against native's over the rows the workbook was made from. One run each.

| | | First rows | Last row | The tab, before and at most |
|---|---|---|---|---|
| Ten mixed columns: 57 MiB, 370 MB of XML | Chromium | 1.1 s | about 9 s (the sheet read at 8.8) | 334 → 589 MiB |
| | Firefox | 1.3 | 9.7 | 484 → 793 |
| | WebKit | 1.0 | 7.6 | 383 → 770 |
| Fifty: 181 MiB, 1.8 GB of XML | Chromium | 1.2 | 41.7 | 327 → 1,030 |
| | Firefox | 1.3 | 45.1 | 489 → 1,299 |
| | WebKit | 1.0 | 34.6 | 391 → 1,356 |
| Ten of text, 4.2 million different: 63 MiB, 414 MB of XML and 248 of strings | Chromium | 3.0 | 11.3 | 335 → 1,061 |
| | Firefox | 3.0 | 11.7 | 492 → 1,424 |
| | WebKit | 2.6 | 9.5 | 383 → 1,310 |

The tab "before" for the ten columns is the same browser's in its other runs: it was added to the bench after them.

- **The fifth line holds with room:** under 10 s of 30, and under 400 MiB more of 2 GiB.
- **It can be read as a CSV is, in chunks.** Rows show after a second, and the reader's worker ended after its third piece left 276,607 rows in their tables, in three browsers. The extension reads a sheet in one statement: 7.1 s for ten columns in Chromium, nothing to show before its end.
- **The page never stops for it:** its longest pause was 62 ms.
- **This needs the worker of its own,** and so one more name in the policy's `trusted-types`. Inside DuckDB's worker the reader is one call that holds every query until it ends, so no row could show early.
- **The pass for formulas with no saved result** takes 6 to 7 s more on ten columns. Made after the rows, and only where a cell came out empty, most sheets of plain values skip it.
- **Built for speed (`opt-level = 3`), the ten columns take 5.6 s in place of 8.9** (Node), for 105 KiB more as brotli.
- **What it holds** is the zipped file and every shared string: 82 MiB of the module's memory for ten columns, 206 for fifty, 400 for the text. The sheet's own XML costs time and no memory: some 40 MB of it a second.
- *Proposed, what is refused before it is read:* the zip's directory says each part's size inside, so nothing need be unzipped to know. **Refuse where the file and its shared strings together pass 1 GiB,** some 1.4 GiB of the module's memory by the text sheet's figures, over three times what was tried. The sheet's XML by itself is no reason to refuse, since Stop keeps what was read. DuckDB's own limit on a load holds for the tables, as for a CSV.

## What each pair comes to

| | The Rust reader and writer, one module | The Rust reader, the extension to write |
|---|---|---|
| 1. No wrong value unsaid | Holds: every change is counted a column, so it can be said | **Fails on the spaces at a text's ends,** unless Tycho asks after them and says so. What it changes to text takes a query before each write to count |
| 2. A visitor with no workbook | Nothing | 152 KiB for every visitor, and a wrap of the bridge so no start can fail on it |
| 3. The open file | Untouched | Untouched, if loaded before the lock. Loaded later it means a restart, or a second engine that hasn't the view's rows |
| 4. Right over warned | The one cell that can't hold its value is text | Its whole column is |
| 4. Code kept in Tycho | Some 300 lines to write; the worker is the reader's | The casts and the thirty `replace`s, the query before them, the pin, its hosting, the wrap, a bump's check |
| 4. Bytes, for who opens or saves a workbook | 329 KiB (the reader alone 174, the writer alone 232) | 174 |
| Room on disk for an export | The CSV beside the workbook | The workbook |

- **The writer's crates** pass `deny.toml`: `rust_xlsxwriter` is MIT or Apache 2.0, and most of what is under it is under calamine already.
- **Not tried:** a writer of Tycho's own, the sheet's XML built by hand over the `zip` crate calamine brings. It would be smaller than 155 KiB more and longer than 300 lines, so by the fourth line it loses to the library.
