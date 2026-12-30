# Tycho: Excel files read and written, tried

Research for Tycho's Excel files (`apps/tycho/PLAN.md`): whether DuckDB's Excel extension or a reader in Rust gives a workbook's right cells, and what each costs to load. **Everything here is a finding with its evidence, or a proposal that follows from one;** the owner decides by forms, and the decisions go in `apps/tycho/docs/DECISIONS.md`. Where one differs from this file, the decision holds.

**Read so far: the reading and the loading** (2026-12-30). A view written as a workbook, and a full sheet's time and memory, are the next session's.

Tried on the release build of `a4b50882` (DuckDB 2.0.1, DuckDB-Wasm 1.33.1-dev136.0, the Excel extension `81bb84b115`), headless, in Playwright's Chromium, Firefox, and WebKit on macOS (Apple silicon), and on native DuckDB 2.0.1. The scripts: `just tycho xlsx-read`, `xlsx-rust`, `xlsx-load`. Nothing of the app or the engine was changed.

## The lines it is judged by

The owner's, fixed before a workbook was read; the milestone's plan holds them whole. In short: (1) no wrong value with nothing said, right being the stored value with the kind its format gives it; (2) a visitor who opens no workbook pays at most 200 KiB and 100 ms, and no start can fail on it; (3) the open file is lost only once the workbook is open; (4) between two that pass, right beats warned over ten common cases, then less code kept in Tycho, then fewer bytes; (5) a full sheet within 30 s and 2 GiB.

## The answer so far

**DuckDB's extension fails the first line, and Tycho can't catch it without reading the workbook's XML itself. The Rust reader passes it.** *Proposed: the Rust reader for reading.* What is left to hold it to is the full sheet.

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
- **A formula with no saved result takes a second pass over the sheet:** calamine gives a cell's style or its formula, not both in one read. The bench always makes it.
- **100,000 rows by 10 columns** (5.4 MiB zipped, 11.5 of CSV): 1.6 s with both passes, 18 MiB of the module's memory, one run in Node. Ten times that is some 16 s, inside the 30 s line but not by much for a slower browser: to be measured on a full sheet, where the build's `opt-level = "z"` and the second pass are what could give.
- **A small workbook is a table in 25 to 50 ms** (`types.xlsx`, `mixed.xlsx`), three browsers. The extension takes 150 ms in Chromium, 6 in Firefox, and 360 in WebKit to say the columns of a file of 3 KB, by its many small reads of the file (inferred: a query that reads nothing answers in 1 ms), and its best way asks once a column more.
- **Its rows reach DuckDB as CSV,** in pieces, read with each column's type said (`auto_detect = false`), so nothing is guessed twice: every cell the same after, in three browsers, on the three workbooks tried. The types come from the kinds each column held, so they are known only once the sheet has been read to its end.
- **Where it runs.** In a worker of its own, the page's policy refuses it: Trusted Types want a policy of its own named, one more word in `trusted-types`. **Inside DuckDB's worker, as a plugin's fragment, it runs under the policy as it is,** in three browsers; there it holds DuckDB's queries while it reads.
- **It touches nothing of the start, the lock, or the open file:** no byte before a workbook is chosen, and a workbook that fails to read has replaced nothing.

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
