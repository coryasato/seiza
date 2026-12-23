# Tycho: a compressed file read in chunks, tried

Research for Tycho's "A compressed JSONL file" (`apps/tycho/PLAN.md`): who decompresses a `.jsonl.gz`, what each way costs, and what a damaged or an oddly made file answers. **Everything here is a finding with its evidence, or a proposal that follows from one.** The decisions are in `apps/tycho/docs/DECISIONS.md`; where one differs from this file, the decision holds.

Tried 2026-12-22 with throwaway scripts, not kept, in Playwright's Chromium 161, Firefox 162, and WebKit 27.2, headless, on macOS (Apple silicon), over the release build of `0b2a4fbb` through `?bench`'s bridge (DuckDB-Wasm 1.32.0), and on native DuckDB (`apps/tycho/data/`'s). One run of each, so a time is one reading. The files are `gzip -6` of `data/drop/`'s:

| File | Unzipped | Zipped | Ratio |
|---|---|---|---|
| `flat-1g` | 963 MB | 147 MB | 6.5 |
| `text-1g` | 1,000 MB | 389 MB | 2.6 |
| `embeddings` (made numbers, which repeat) | 302 MB | 27 MB | 11.3 |
| `nested-wide` | 97 MB | 24 MB | 4.0 |

## Three ways to decompress it

### DuckDB's own reader

Given the file whole, it has no line to cut a chunk at, so the file is one statement:

| File, in Chromium | First rows | The whole | A query sent beside it waited |
|---|---|---|---|
| `nested-wide` | 2.0 s | failed at 9.1 s, on a key past the sniff's sample | 6.9 s |
| `text-1g` | 0.8 s | 16.8 s | 8.7 s |

No page is read and no row count moves meanwhile, and the browser's processes reached 2.2 GiB. **It also doesn't check a member's checksum:** a file with a wrong one reads as 10,000 rows and says nothing, natively and in the three browsers.

### The browser's `DecompressionStream`

The fastest: 560 to 1,085 MB/s of output in Chromium, 360 to 750 in Firefox, 620 to 1,300 in WebKit. Read piece after piece it held Chromium's page for 140 to 450 ms and WebKit's for 90 to 400, so it would need pauses of its own.

**It can't read a file of more than one member.** The gzip format lets members follow one another, and `cat a.gz b.gz`, `bgzip`, and a log appended to all make such files; `gzip`, Python, and DuckDB read them as one. The three browsers stop with a `TypeError` ("Junk found after end of compressed data", "Unexpected input after the end of stream", "Extra bytes past the end") at the second member. How much was handed over before the error differs: of 458,340 bytes in two members, 131,072 in Chromium, 32,768 or 130,553 in Firefox, and 225,830 or 225,840 in WebKit, so the first member's rows aren't even all given. Nothing says where the member ended, so a second stream can't be started after it.

`zstd` isn't offered by any of the three, and `brotli` by Firefox and WebKit alone.

### `miniz_oxide`, in Tycho's own wasm

The inflater a view's link is already read with (`crate/src/written/address.rs`; `miniz_oxide` 0.8.9), driven a step at a time through a ring of 1 MiB, with the member's header and trailer read by the caller and its CRC-32 computed (a bench module of its own, not the app's build):

| | Chromium | Firefox | WebKit |
|---|---|---|---|
| `flat-1g`'s first 250 MB, built as Tycho builds (`opt-level = "z"`) | 372 MB/s | 330 | 392 |
| `text-1g`'s first 250 MB, the same | 195 | 162 | 205 |
| `text-1g`, with `miniz_oxide` alone at `opt-level = 3` | 228 | 184 | 211 |

- **The longest step was 4 to 8 ms in most runs** (11 once in Chromium, 15 twice in Firefox), a step being up to 1 MiB of output. A smaller step is shorter; not tried.
- **The checksum costs 10 to 50%** of that time (slicing by 8).
- **`opt-level = 3` for the one crate gains 3 to 25%,** not the difference between usable and not.
- **Every case below reads right,** many members included.

## The load, over each

The crate's load as the page's stand-in (`perf/jsonl-limits.ts`' shape: chunks of 1 to 8 MiB cut at line ends, each registered and copied into its own table, a checkpoint after each). The next chunk is inflated while DuckDB reads this one, in steps that yield:

| File, browser | Unzipped, sliced from the file | Zipped, inflated in the wasm |
|---|---|---|
| `text-1g`, Chromium | first rows 65 ms, all 10.2 s | 75 ms, 11.2 s (4.6 s of it inflating, beside DuckDB) |
| `embeddings`, Firefox | 85 ms, 2.3 s | 90 ms, 2.3 s |
| `embeddings`, WebKit | 49 ms, 2.1 s | 55 ms, 2.0 s |
| `nested-wide`, Chromium | 199 ms, 2.9 s | 172 ms, 2.6 s |

(Firefox and WebKit ran at once.) **The load waits for bytes 5 to 10 ms in all:** DuckDB is the slower half, so a zipped file loads about as fast as an unzipped one. The same rows, and the same memory held by DuckDB. The page's longest gap was 11 to 19 ms in Chromium, 46 in Firefox (39 with the unzipped file), and 23 in WebKit. **Not tried: a fling of the real table during such a load,** the app drawing on the thread that inflates.

**A chunk's bytes are now the page's to hold.** An unzipped file's chunk is a slice, which holds nothing; an inflated one is a `Blob` of up to 8 MiB, kept for as long as DuckDB has its name. With each name dropped once its table was made (`dropFile`), Chromium's processes ended at 1,483 MiB against the unzipped file's 1,463; with the names kept, as the load keeps them today, at 1,966 (2,093 at the highest).

## What a file can be

458,340 bytes, 10,000 rows, made by hand:

| The file | `DecompressionStream` | DuckDB | The wasm inflater |
|---|---|---|---|
| one member | whole | whole | whole |
| two members, 24 members, a member that ends mid-line | an error, part of the rows | whole | whole |
| zeros after the last member (a tape's or a block device's padding) | an error after every byte (Firefox: before the last 18 kB) | refused whole | every byte, then told apart |
| other bytes after it | the same | refused whole | every byte, then told apart |
| gzip with nothing inside | whole, 0 bytes | refused: "expected records" | 0 bytes, whole |
| cut in its trailer, every byte there | an error after every byte | an error, no rows | every byte, then "cut at its trailer" |
| cut short | an error, the rows before it | an error, no rows | the bytes before the cut |
| a wrong checksum | an error | **read as if right** | every byte, then "its checksum differs" |
| a byte changed inside | an error | a line that isn't JSON | the checksum |
| not zipped, but named `.jsonl.gz` | an error | refused | told by its first two bytes |

**A name isn't enough either way.** A browser that unzips a download can leave its name as it was, and a zipped file can be named `.jsonl`; gzip's first two bytes (`1F 8B`) say which it is. What is inside is then told as any file is, from the name without its `.gz` and the first inflated bytes (a `.json`'s `[`, a UTF-16 mark), so the sniff must inflate the first few hundred bytes.

**The unzipped size isn't known.** A member's trailer has its size modulo 4 GiB, and only the last member's is at the file's end. So a load's progress is the zipped bytes read of the zipped size.

## What in the crate leans on a file's size or name

Read 2026-12-22, by function:

- **`chunked::Host::size` is the end of the bytes a chunk is cut from,** asked by both scans (`jsonl::LineScan`, `csv::RecordScan`), the loop (`Ingest::next`), and `jsonl::first_chunk`; and it is also the size shown (`Ingest::size`: the summary's, and the load's progress against `Chunk::bytes_read`). The two part here: the end isn't known until it's met, and the progress is in zipped bytes. **Read against that size:** a file of one chunk told as done as it opens (`chunked_opened`, `read >= bytes`), a visitor's stop (`Again::read`'s `halted`), the load's percent and its MB/s (`CsvLoad::describe`, `throughput`), the recovery's percent, and the CSV editor's "Reads all … again". The next chunk's end is found while this one's table is made, so the zipped bytes consumed run ahead of the chunk shown: each end needs the zipped bytes at that end. The sizer and `check_chunk` take a chunk's own bytes, inflated on both sides.
- **A read goes back at most to the chunk's start:** the line scan reads the 64 KiB before the size aimed at; a CSV's start cuts its first chunk again from 0 if the dialect changes, and `csv::Reader::after` reads the first chunk's head. Nothing reads behind the chunk being made: `after` reads it once its table is there, with the next chunk's end already found, so a chunk is held until `after` returns; and a scan that failed is run again from its own start.
- **A read forward has no bound today,** which costs nothing over a file: a CSV's quote that never closes, or a line with no end, is followed to the file's end. Inflated, it would all be held. 1 GB of zeros is 1 MB zipped. **A CSV whose real dialect has no quotes may hold a stray `"`:** its first scan, RFC 4180's, runs to the file's end, the whole is sniffed, and the chunk is cut again with the dialect found, so a bound there must not refuse the file.
- **An export's name takes one ending off** (`export::file_name`): `evals.jsonl.gz` would save as `evals.jsonl-all-rows.csv`.
- **A build's memory estimate reads the tables, not the file** (`table::Source::bytes_per_row`), so a zipped size misleads none of them.
- **A read again after DuckDB's stop** opens the kept `File` and its fingerprint, both the zipped file's, and starts from its first byte. It makes a host of its own and holds its progress against the file's size (`read_again`, `Again::read`'s `halted`), so both change with the load's.
- **"Copy as SQL":** native DuckDB reads a zipped file by its name's `.gz`, many members too, and needs `compression = 'gzip'` where the name doesn't say so. It refuses a file with zeros after its last member, which Tycho could read.

## A compressed CSV

The load is one loop over both formats, and the host is below both, so a `.csv.gz` needs nothing of its own in the reading: the scan reads forward, and the corrections read the file again from its start. What it adds is its cases in `read`'s checks, its refusals' words, and its first chunk's second cut, whose first name (`file-<n>-0`) never becomes a table and is to be dropped too.

## What the findings point to

**Proposed:** the inflater in Tycho's wasm, as a second `Host` under the chunked load. The browser's stream is faster where speed isn't the limit, and can't read a file of several members; DuckDB's freezes the table and passes a damaged file as sound.

## Not tried

A fling of the real table during the load; a member's header with an extra field (`bgzip`'s), a comment, or a header checksum (`gzip`'s own, with the file's name, was); a file past 4 GiB unzipped, whose trailer wraps; the app's own wasm size with the inflater's streaming form, whose core is already linked; `zstd`, which would need a decoder of its own.
