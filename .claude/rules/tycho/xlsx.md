---
paths:
  - "apps/tycho/xlsx/**"
  - "apps/tycho/crate/src/xlsx.rs"
  - "apps/tycho/crate/src/xlsx/**"
  - "apps/tycho/web/src/xlsx/**"
  - "apps/tycho/data/xlsx*"
  - "apps/tycho/perf/xlsx.ts"
---

# A workbook (Tycho)

How an `.xlsx` is told, opened, and read: a wasm module of Tycho's own in a worker of its own, its rows tables of DuckDB's through the chunked load. Tycho's rules and map: `apps/tycho/CLAUDE.md`. Paths are relative to `apps/tycho/`. Why each choice: `docs/DECISIONS.md`, "Scope", 2026-12-30, from "What Excel files' two ways are judged by…" on; how each way was tried, [the notes](../../../docs/research/tycho-excel.md) at the repo root. **To a visitor the format is "XLSX", never "Excel".**

## The module (`xlsx/`, crate `tycho-xlsx`)

- **It knows no DuckDB and no page:** a workbook's bytes in, then why it isn't opened (`book.rs`, `Refused`, one word each) or its sheets, then a sheet as `Said`: its start (the header's row, the columns' names), then pieces of CSV of about 1 MiB, each with the kinds its columns held. It is a workspace member built alone, in the `xlsx` profile (for speed: `docs/DECISIONS.md` has the figures), into `web/pkg/xlsx/` by `just tycho wasm`; `just tycho build` prints its size.
- **A cell's kind is the workbook's own** (`cells.rs`, `Value::letter`), its format's code read there, since `calamine` says "a number"; a format with no code in the file (`Shown::Unsaid`: the dates Excel keeps for Japanese, Chinese, and Korean) is known by `calamine`'s mark on the cell alone. **A value is written once, as it reads in a column of text,** and the app respells an earlier table's the same way (`crate/src/xlsx.rs`, `cell_text_sql`): change one and the other changes with it. That is DuckDB's own text but for two things: a whole number has no `.0`, and a day at midnight no time.
- **A line of the CSV** is the row's errors (`|3=#N/A`, by the column's field), then a field a column, ending at its last value. A text is always quoted, so `""` is apart from an empty cell. A column whose first value comes after the first piece is one more field at the end.
- **Ask `calamine`'s cell reader for nothing past its end** (`Rows::over`): it reads on past the cells and answers an error, which would call every sheet damaged.
- **A file and its strings pass 1 GiB: refused by the zip's directory** (`book::MOST`), before anything is unzipped. A zip that lies ends at the module's own most memory (`build.rs`), its worker with it.

## In the crate

- **The file told** (`files::kind_of`): a workbook's container under `.xlsx`, `.xlsm`, `.xls`, or a CSV's name is `Kind::Workbook`, and what it holds is the module's to say, a password and an `.xls` among them; `.xlsb`, `.ods`, and a compressed one are refused by name.
- **It opens once its sheets are listed** (`opening.rs`, `Beside::Listing`; `opening.md`): nothing open is touched before, and nothing of it reaches DuckDB. The open file is in use meanwhile, so an export begun then is asked of, a pick's too. The workbook stays open in its worker, under the open's number (`Run::book`), until its read takes it. Dropping a `Book` ends its worker.
- **`crate/src/xlsx.rs` is a `Host` (`Rows`) and a `Reader` of the chunked load** (`crate/CLAUDE.md`, "CSV"). Chunks are cut only where a piece ends. **Nothing is sniffed and no `CREATE` is sent twice:** a column's type is what every kind it has held shares (`Kinds::data_type`), known before the chunk is made. So **its types are unknown until its first chunk is in:** ask an `Ingest` for `columns()` after its first `next`, never at its start.
- **A table holds its rows' errors apart** (`chunked::ERRORS_COLUMN`): a column that turns to text reads them back (`Respell::Cells`), one of any other type shows them empty, and one with no value yet takes its first one's type (`Respell::Empty`). Every read of a chunk table goes through `Chunks::projection`, which leaves that column out.
- **The module waits for DuckDB** (`Source::took`, `web/src/xlsx/worker.ts`): 20 MiB handed over and not yet taken, past which it waits inside its one call, unless the load itself is waiting on it (`more`).
- **A sheet damaged partway, or its worker gone, is a file cut there** (`Cut::Sheet`): every whole row before it in, said as any load's end is. **Only damage is met again** (`Ended::repeats`): a worker the browser ended is no fact of the file, so a read again never counts it as one.
- **Read again after DuckDB's stop** from its first cell, in a new worker, its sheet named by `opening::ReadAs::Sheet`: the same file reads the same, so nothing is fixed beforehand.
- **Not yet:** its views aren't kept and have no link (the switch and Copy link say so: the store would take one sheet's views for the whole file's; a link made elsewhere is still followed over one, `kept_opened`), `read` refuses it, and so does "Copy as SQL".

## On the page

- `web/src/xlsx/book.ts` is a chunk of its own, asked for at the first workbook. **The page fetches the module and hands it over compiled:** a fetch in the worker isn't in the page's timeline. A fetch that failed is forgotten, and made again at the next. The worker's text is the module's glue and `worker.ts`'s, in one `blob:`, under the third Trusted Types name of the policy (`names.ts`, `trust.md`).

## Its checks

- **`cargo test -p tycho-xlsx`** (the module: containers, formats, the header's rule over the workbooks and eleven shapes, pieces) and `crate/src/xlsx/tests.rs` (the load over what the module really says, on a fake DuckDB).
- **A change to either half runs `just tycho xlsx-check`** (`data/xlsx-check.ts` with `crate/src/xlsx/check.rs`): every workbook of `data/fixtures-src/xlsx/`, whole and in small pieces, on native DuckDB, against its cells by hand (`data/xlsx-expected.ts`, the table they come to `data/xlsx-table.ts`). `turns.xlsx` holds a column of each kind that turns to text late.
- **Through the page** (`just tycho xlsx [url] [--only …] [--browsers …]`, `perf/xlsx.ts`; scenarios in its header): the same workbooks drawn, every refusal over an open file, the module never fetched, held before the lock, and a full sheet replaced, cut off, filled, and stopped under. `load` and `stops` need `just tycho xlsx-full-files 10`. **`--only full`, by hand, one browser at a time:** a full sheet's seconds and the tab's memory, every row held to native's digest; after a change to the module's build, its pieces, or how it waits.
