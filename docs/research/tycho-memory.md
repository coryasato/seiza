# DuckDB's memory in Tycho

How much DuckDB may hold and take on DuckDB 2.0.1 (DuckDB-Wasm 1.33.1-dev136.0): the budget, the spill, a grouping's reserve, and "Show all rows". For Tycho's "DuckDB's memory" ([`docs/milestones.md`](../../apps/tycho/docs/milestones.md), "DuckDB's memory"). Every run on an Apple M1 with 16 GB, in Chromium on the release build, unless it says otherwise.

## What each answer is judged by

Fixed with the owner on 2026-12-28, before a number was read:

1. **No row lost, no answer wrong.** No limit is raised and no spill turned on if one row is lost or one answer is wrong, in Chromium, Firefox, or WebKit.
2. **DuckDB answers after a refusal.** Nor if it stops answering after it refuses something, or the tab ends.
3. **The tab takes at most 6 GiB,** DuckDB's heap and the spill's buffers together, at its worst moment. The page's own memory and the graphics' come on top. (Dropped: 4 GiB, no more than the heap can reach by itself; 8 GiB, half of a 16 GB laptop.)
4. **Times are recorded, not judged.** No slowdown rules an answer out beforehand; the owner weighs them at the decision. (Dropped: at most 10% slower, and 25%, for what finishes today.)

## How it's measured

`just tycho limits` (`apps/tycho/perf/limits.ts`), `just tycho groupings` with `--limit`, `--spill`, and `--check`, and `just tycho row-ways` (`perf/row-ways.ts`: "Show all rows", and a sort as row numbers): below the app, through `?bench`'s bridge, each case in a page of its own. No build is made for it: DuckDB's limit and its spill are `SET GLOBAL`s sent before the lock. Every stored answer is held to native DuckDB 2.0.1's of the same SQL.

- **Counted:** what `sql::MEMORY_SQL` says, the figure Tycho's budget and its admission rest on.
- **Heap:** DuckDB's worker's wasm memory. It only grows.
- **Spill:** the runtime's buffers outside the heap, read where it keeps them. **Both:** the most the two held at once, what line 3 above is about.
- **Tab:** what macOS counts for the page's whole process, the page's own memory in it.

## Found while the scripts were made

At small limits (256 to 1,500 MiB), so what a real limit does is still to be read:

- **`SET GLOBAL temp_directory = 'js_buffer://tmp'` before the lock turns the spill on by itself,** whatever `db.open` was told. The engine's core needn't change for it. The lock reads back as it should, its directories DuckDB's own temp directory and Tycho's, and nothing of DuckDB's is in the origin's storage.
- **A kept table is spilled too:** a sorted copy at a 512 MiB limit left 298 MiB in memory and 190 in the buffers. `MEMORY_SQL` counts the first alone; `duckdb_memory()`'s `temporary_storage_bytes` has the second.
- **A checkpoint that runs out of memory ends its database, every table in it gone** ("The database has been invalidated"), with the spill off, and with it on once its cap is reached. DuckDB says so at every query after, and the engine itself stays up. A `CREATE TABLE … AS` that runs out ends nothing.
- **A spilled grouping can take far more in buffers than it takes in memory:** a sum, an average, a median, and a distinct count over 1 M groups pass 3 GiB of them at a 1,500 MiB limit.

## Loads and builds past 2 GiB

2026-12-28, DuckDB's own limit, the spill off, in Chromium, Firefox, and WebKit, one run a case. The three gave the same counts and the same words, and heaps within 20 MiB of each other.

| Case | Read | Counted | What happened |
|---|---|---|---|
| `text-1g.csv` twice, 2,252 MiB held | 1.96 GB, 628,022 rows | 3,249 MiB | whole, never refused, 26 to 31 s |
| `text-1g.jsonl` twice, 2,252 held | 2.00 GB, 628,022 rows | 3,207 | whole, never refused, 27 to 33 s |
| `text-1g.csv`, 2,730 held | 1.03 GB, 330,149 rows | 3,262 | refused, "could not allocate block"; every row before it whole; the checkpoint after it fine |
| `text-1g.jsonl`, 2,730 held | 1.06 GB, 332,465 rows | 3,235 | the same |
| `text-4g.jsonl`, nothing held (Chromium) | 4.00 GB, 1,256,046 rows | 1,909 | whole, 64 s |
| `asteroids-x3.parquet` copied again and again, 2,252 held | two copies of 4.7 M rows, each whole | 2,561 | **the third copy's checkpoint ran out and ended the database** |

- **No row was lost past 2 GiB,** in any browser: each chunk's rows against the lines handed over, every value against native DuckDB's.
- **A `CREATE TABLE … AS` DuckDB refuses costs nothing but itself. A checkpoint it refuses costs every table in that database,** in all three browsers, with 600 MiB between the last count and the limit: a checkpoint compresses the table it writes, and needs room for it. A load's chunks (8 MiB) never met it; a build's table did.
- **The app drops a checkpoint's error** (`view_rows.rs`, `checkpoint`), so it would learn of an ended database only at the next read.

## A sort, medians, and kept tables, by DuckDB's limit and the spill's cap

2026-12-28, Chromium. Limit and cap in MiB; "own" is DuckDB's 3.1 GiB. Every stored answer is native DuckDB's. In each cell the seconds, then heap and spill at their most together ("both") in MiB.

| Build | own, off | own, 2,048 | 2,560, 3,072 | 2,048, 3,584 |
|---|---|---|---|---|
| A sort's copy, 4.7 M rows | 5.8 s, 1,602 | 5.9 s, 1,601 | 5.9 s, 1,602 | 5.8 s, 1,602 |
| The same twice over, 9.4 M | 11.0 s, 3,132 | 11.1 s, 3,131 | 11.9 s, 3,162 | 12.2 s, 3,032 |
| Three medians, 42 M rows, 1.57 M keys | 12.6 s, 1,510 | 12.5 s, 1,510 | **refused**, 5,825 | **refused**, 5,888 |
| Five medians, the same | 14.6 s, 2,491 | **refused**, 5,521 | **refused**, 5,876 | **refused**, 5,826 |

- **The spill made medians that finish without it fail.** Five of them peak at 2,394 MiB counted with it off; with it on, DuckDB fills a 2 GiB cap and is refused. Read twice at DuckDB's own limit.
- **A sort spills well:** half a GiB of buffers and a second more.
- **A page read beside a build** answers in 0.1 to 0.4 s beside the medians, and up to 1.3 s beside the sort's copy, 3 s beside the one twice over, 4 s where it spills.
- **Every refusal leaves the engine answering,** its buffers given back.
- **Tycho doesn't run the five today:** a median's reserve is 20 bytes a row (`peak::GROUP_MEDIAN_ROW`), 4,036 MiB for five over ×27, so admission refuses them. Three are admitted.

Tables that don't compress, 64 MiB each, kept until DuckDB refused:

| Limit, cap | Kept whole | `MEMORY_SQL` after the last | Heap | Spill | How it ended |
|---|---:|---:|---:|---:|---|
| own, off | 2,944 MiB | 3,140 | 3,305 | 0 | a checkpoint ended the database |
| own, 2,048 | 4,928 | 3,203 | 3,401 | 2,112 | the same |
| 2,560, 3,072 | 5,248 | 2,487 | 2,631 | 3,136 | the same |
| 2,048, 3,584 | 5,184 | 1,975 | 2,150 | 3,680 | the same |

- **The spill holds kept tables too, and `MEMORY_SQL` doesn't count them:** at a 2,048 MiB limit it says 1,975 where 5,184 are kept. A budget over the spill needs `temporary_storage_bytes` beside it.
- **Past the cap the end is the same,** a checkpoint that ends the database.
- **The buffers pass the cap** by up to 160 MiB here, 224 at most in any run ("The cap").
- **An ended database's buffers aren't given back** while it's attached: its tables can't be dropped. Detached, most are ("Read for the decisions").

## Where a grouping runs out, the spill off

2026-12-28, at DuckDB's own limit (3.1 GiB), over `data/drop/groupings.parquet` (30 M rows), one run a case. In each cell the peak DuckDB counted, in MiB, on 2.0.1 and then on 1.32.0 (2026-12-04, three runs a case), or **out**, "Out of Memory Error". The engine answered after every one.

| Keys | Summaries | 5 M groups | 10 M | 20 M | 30 M |
|---|---|---:|---:|---:|---:|
| a `BIGINT` | `count` | | | | 2,113 (2,278) |
| | sum, average | | | 2,552 (2,459) | **out** (out) |
| | median | | | | **out** (3,101) |
| | distinct | | | | 2,898 (3,093) |
| | all four | | 2,484 (2,047) | **out** (out) | |
| 16 characters | `count` | | | 2,824 (2,888) | **out** (out) |
| | median | | 2,159 (1,656) | **out** (out) | |
| 64 characters | `count` | | 3,124 (3,179) | **out** (out) | |
| | median | 2,237 (1,682) | **out** (out) | | |
| both | `count` | | 1,592 (1,666) | **out** (out) | |
| | median | | 2,370 (1,998) | **out** (out) | |

The levels beside each boundary with memory already held (random doubles in `tycho_view`), at most, in MiB:

| Keys | Summaries | Groups | 768 held | 1,400 held |
|---|---|---:|---:|---:|
| a `BIGINT` | `count` | 20 M | 2,229 | 2,936 |
| | sum, average | 10 M | 2,031 | 2,700 |
| | | 20 M | **out** (out) | **out** (out) |
| | median | 10 M | 2,251 | 2,920 |
| | distinct | 10 M | 2,110 | 2,767 |
| | all four | 5 M | 2,897 | **out** |
| | | 10 M | **out** (2,841) | **out** (out) |
| 16 characters | `count` | 10 M | 2,251 | 2,902 |
| | median | 5 M | 2,260 | 2,914 |
| | | 10 M | 2,897 (2,519) | **out** (3,093) |
| 64 characters | `count` | 5 M | 2,252 (2,384) | 2,993 (2,984) |
| | median | 2 M | 1,998 | 2,604 |
| both | `count` | 10 M | 2,412 | 3,058 |
| | median | 5 M | 2,369 | 3,023 |

- **Three cases that 1.32.0 stored now run out,** all with a median: 30 M groups with nothing held, 10 M with all four beside 768 MiB, and 10 M of 16 characters beside 1,400. A median, alone or among all four, costs a fifth to a third more than it did, since its state holds every value on 2.0; the rest are within 8% of what they were.
- **Run again twice, the ones near the limit agree:** 30 M with a median out, 5 M with all four beside 1,400 out, 30 M distinct (2,861 to 2,930) and 10 M of 64 characters (3,115 to 3,150) stored.
- **Every refusal is in DuckDB's words, the engine answering after,** what was held still there.
- **The heap ends 60 to 400 MiB over the peak counted** (3,397 MiB at most), and the tab up to 900 over the heap (4,031 at most).

### What a reserve from known groups would refuse

Over these 47 cases, 32 stored and 15 out, against the line a build is admitted under (`peak::PEAK_LINE`, 2,918 MiB), what is held counted:

| A reserve of | Refuses of the 15 that run out | Refuses of the 32 that pass |
|---|---:|---:|
| Today's, 192 MiB and 32 a column | 0 | 0 |
| The groups × the most any level took a group (70 bytes for a `count` by a `BIGINT`, 147 with a median, 419 with all four, 599 for a median by 64 characters) | 15 | 12 |
| Exactly what each took | 15 | 6 |

- **Even a perfect figure refuses six that pass,** since they pass above the line. A figure a group refuses twelve: a hash table doubles as it grows, so a group costs up to 1.7 times as much at one level as at another.

## The same groupings with the spill on

2026-12-28, nothing held, every stored answer native DuckDB's. In each cell the seconds, then heap and spill together at their most in MiB (line 3 above is 6,144).

| Runs out without it | own, 2,048 | 2,560, 3,072 | 2,048, 3,584 |
|---|---|---|---|
| 30 M, sum and average | 32 s, 4,047 | 19 s, 4,183 | 21 s, 3,780 |
| 30 M, median | 33 s, 4,799 | **out**, 5,932 | **out**, 6,172 |
| 20 M, all four | 61 s, 5,824 | **out**, 6,080 | **out**, 6,080 |
| 30 M of 16 characters, `count` | 61 s, 4,787 | 48 s, 5,129 | 48 s, 4,574 |
| 20 M of 16 characters, median | 38 s, 5,426 | **out**, 4,396 | **out**, 5,964 |
| 20 M of both, median | 40 s, 5,729 | **out**, 6,410 | **out**, 5,942 |
| 20 M of 64 characters, `count` | **out**, 5,805 | **out**, 6,143 | **out**, 6,203 |
| 20 M of both, `count` | 21 s, 3,641 | 23 s, 3,608 | 26 s, 4,044 |
| 10 M of 64 characters, median | 27 s, 5,305 | 47 s, 5,371 | **out**, 6,099 |
| **Stored** | **8 of 9** | **4 of 9** | **3 of 9** |

| Passes without it | Off | own, 2,048 |
|---|---|---|
| 30 M, `count` | 9.2 s, 2,292 | 9.9 s, 2,292 |
| 30 M, distinct | 17.4 s, 3,086 | 19.8 s, 3,281 |
| 20 M, sum and average | 12.8 s, 2,783 | 12.8 s, 2,783 |
| 10 M, all four | 17.0 s, 2,644 | 20.4 s, 3,780 |
| 10 M of 16 characters, median | 18.9 s, 2,242 | 16.9 s, 2,242 |
| 20 M of 16 characters, `count` | 24.6 s, 2,933 | 23.1 s, 2,933 |
| 10 M of 64 characters, `count` | 22.1 s, 3,278 | 17.8 s, 3,279 |
| 5 M of 64 characters, median | 18.7 s, 2,408 | 19.8 s, 2,409 |

A median over 10 M groups, whose run with the spill off was at other levels, stored too (7.9 s, 1,533).

- **DuckDB's own limit is the best of the three:** a lower one spills sooner and more, finishes fewer, and passes 6 GiB.
- **These times are one run's:** 20 M with all four took 61 s here, and 35 to 44 in the runs after, in three browsers.
- **Nothing of these that passes without it stopped passing.** The five medians over ×27 above did: 1.57 M groups of 27 rows, where these have few rows a group.

### The cap: 1,792 MiB, not 2,048

A case these tables left out, 30 M groups with all four summaries, reaches **6,357 MiB** before a 2,048 MiB cap refuses it (6,293 in Firefox and WebKit): over line 3. The heap goes to 4,085 there, past DuckDB's own limit of 3,174, and the buffers pass their cap by up to 224. A whole heap of 4,096 and that overshoot leave 1,824 of 6,144; 1,792 is the round figure under it (7 × 256), at most 6,112 by the same sum.

| At 1,792 (Chromium) | Outcome | Heap | Spill | Both | Tab |
|---|---|---:|---:|---:|---:|
| 30 M, all four | **out**, the engine answering | 4,085 | 1,952 | **6,037** | 6,405 |
| 20 M, all four | 35 s | 4,031 | 1,792 | 5,823 | 6,335 |
| 20 M of both, median | 32 s | 3,905 | 1,824 | 5,729 | 5,527 |
| 20 M of 16 characters, median | 33 s | 3,947 | 1,472 | 5,419 | 5,048 |
| 10 M of 64 characters, median | 29 s | 3,889 | 1,408 | 5,233 | 5,405 |
| 30 M of 16 characters, `count` | 37 s | 3,539 | 1,280 | 4,819 | 4,848 |
| 30 M, median | 19 s | 3,743 | 1,056 | 4,799 | 4,578 |
| 30 M, sum and average | 19 s | 3,407 | 672 | 4,079 | 4,013 |
| 20 M of both, `count` | 21 s | 3,385 | 224 | 3,609 | 3,556 |
| 20 M of 64 characters, `count` | **out**, as at 2,048 | 3,659 | 1,888 | 5,547 | 5,546 |

Each that stored is native DuckDB's answer (`--check`), so the 8 of 9 stand at 1,792; 20 M with all four has nothing to spare. The tables' other cases at this cap end as at 2,048: the sort twice over right (11 s, 3,131), three medians right (13 s, 1,510), five refused (5,233), and kept tables ending the database after 4,672 MiB (5,257).

## "Show all rows", three ways

2026-12-28, Chromium, one run a case, at DuckDB's own limit with the spill off (×3's copies three runs, and two of find's counts beside a build run again: one of the first run's was slowed by the machine's other work). The SQL is the crate's; every answer, the index's and the copy's rows among them, is native DuckDB's, asked another way (a window's count, no join). The ways: **`EXISTS`**, today's, the grouping aggregated again inside the condition; **stored**, a semi join to the grouping's stored table; **keys**, one to a table of the kept keys alone, made from it. "None" is the same query with no condition, what the ways add to. In each cell the seconds, then the most DuckDB counted, in MiB.

| Over 1.57 M groups (`pdes`) | None | `EXISTS` | Stored | Keys |
|---|---|---|---|---|
| ×3, its index | 0.2 s, 37 | 1.8 s, 119 | 1.1 s, 130 | 1.1 s, 130 |
| ×3, a sort's copy over it | 3.8 s, 1,589 | 4.8 s, 1,576 | 4.2 s, 1,586 | 4.2 s, 1,572 |
| ×3, a profile's exact stage, a number | 0.7 s, 51 | 3.0 s, 136 | 1.4 s, 147 | 1.5 s, 147 |
| ×3, the same, a text | 1.0 s, 109 | 2.5 s, 194 | 1.9 s, 205 | 1.9 s, 205 |
| ×3, find's count | 3.5 s, 1 | 4.4 s, 92 | 3.8 s, 97 | 3.8 s, 97 |
| ×3, a sum over 1,000 rows | 0.1 s | 0.9 s, 97 | 0.2 s, 44 | 0.1 s, 11 |
| ×27, its index | 1.3 s, 647 | **16.5 s, 653** | 8.6 s, 669 | 8.8 s, 671 |
| ×27, a number | 3.2 s, 386 | 17.1 s, 458 | 10.6 s, 469 | 10.8 s, 469 |
| ×27, a text | 7.5 s, 116 | 20.4 s, 197 | 14.3 s, 207 | 14.8 s, 207 |
| ×27, find's count | 30.2 s, 3 | 39.9 s, 109 | 33.1 s, 99 | 32.7 s, 99 |
| ×27, a sum over 1,000 rows | 0.2 s, 2 | **7.2 s, 113** | 0.2 s, 98 | 0.2 s, 98 |

The same reads beside a build (three medians by `pdes` over the same file, stored each time):

| Beside a build | None | `EXISTS` | Stored | Keys |
|---|---|---|---|---|
| ×27, 1.57 M groups: a number | 6.0 s, 1,475 | 28.7 s, 1,645 | 10.5 s, 1,482 | 10.5 s, 1,482 |
| a text | 15.2 s, 1,589 | 30.9 s, 1,670 | 14.0 s, 1,482 | 14.3 s, 1,482 |
| find's count | 29.6 s, 1,475 | 38.2 s, 1,475 | 32.7 s, 1,482 | 32.6 s, 1,482 |
| ×27, 13 groups: a number | 6.8 s, 1,475 | 9.3 s, 1,524 | 3.9 s, 1,476 | 3.9 s, 1,476 |
| a text | 17.9 s, 1,589 | 19.6 s, 1,587 | 8.5 s, 1,476 | 8.6 s, 1,476 |
| find's count | 30.1 s, 1,475 | 32.3 s, 1,475 | 31.2 s, 1,476 | 31.4 s, 1,476 |
| ×3, 1.57 M groups: a number | 0.9 s, 459 | 3.2 s, 510 | 1.4 s, 571 | 1.5 s, 571 |
| a text | 2.1 s, 498 | 3.7 s, 488 | 2.0 s, 629 | 2.0 s, 629 |
| find's count | 3.4 s, 425 | 4.5 s, 516 | 3.9 s, 521 | 3.9 s, 521 |
| ×3, 13 groups: a number | 0.8 s, 475 | 1.6 s, 445 | 0.5 s, 478 | 0.5 s, 478 |
| a text | 2.2 s, 498 | 2.3 s, 490 | 1.1 s, 536 | 1.1 s, 536 |
| find's count | 3.4 s, 425 | 3.5 s, 427 | 3.6 s, 427 | 3.6 s, 428 |

- **On 2.0.1 the `EXISTS` costs time, no memory to speak of.** The index that took 1,685 MiB on 1.32.0 takes 653, 6 more than with no condition; a sort's copy takes what any does. A read beside a build passed it by at most 200 MiB.
- **So today's reserve for the condition is for a cost that is gone from an index and a sort's copy:** 128 MiB and 28 bytes a row for an index, a filter's typed in the view too (1,258 MiB on ×27), a row's width once more for a sort. An export reserves that width as well (`peak::Through`), and no export was run here, nor a copy over filtered rows: `peaks`' cases say whether those go too.
- **A semi join takes a third to three quarters of the `EXISTS`' time over many groups** in the index and a profile's reads, and about nine tenths where a query is mostly its own work (a copy, find's count). The stored table and the keys are alike.
- **Over 13 groups there's little in it alone** (×27's index 2.9 s against 2.3, find 31.2 against 31.3), **and half or more of a profile's time beside a build,** where a join is faster than no condition at all. Why wasn't looked into: how the two share DuckDB's turns moves these times.
- **One run tells no small difference:** the same text read with no condition took 10.1 s and 7.5 on ×27.
- **A selection's sum is where a visitor meets it.** Each selected range aggregates the whole grouping again: 7.2 s for 1,000 rows of ×27, 0.2 with either join.
- **A NULL key's rows are kept in all three** (`first_obs`, the days of more than 1,000 rows a catalog, NULL's group among them).
- **Not measured:** a sort's copy on ×27, which `SORT_LIMIT` refuses before it starts; a CSV or a JSON Lines file; a NULL key's case on ×27 past its index.

**What each way needs, read from the code:**

| | `EXISTS` | Stored | Keys |
|---|---|---|---|
| Held beside the index, 1.57 M groups | nothing | the grouping, 7 to 9 MiB | the keys, 7 MiB |
| To make | nothing | nothing, while the grouped view is open | 0.4 s from the grouping's table; the grouping again (7.6 s on ×27) where that is gone |
| The grouped view closed | nothing changes | its table is dropped with the last view reading it (`viewing.rs`, `Stored`), so this view would have to be one | nothing changes: the table is this view's |
| The grouped view filtered again | nothing changes, in any: the filters are kept as they were at the press (`Of::AllRows`) | | |
| DuckDB stopped, the file read again, a kept view or a link opened | its index alone is built again | the grouping first, though its view may not be shown or there may be none | its keys, then its index, in its own task |

- **Either join is a relation where today's condition is an expression.** `kept_sql` takes the text, and so do the index and its recount, a sort's copy (whose text also says which views may share one), a selection's rows, find's count and place, the profile's scan and the bar's questions (`Scan::filtered`), and an export's rows. Each would take the rows kept in place of the `CASE`; a filter typed in the view stays a `CASE` over them. What only counts for the condition moves with it: the columns a remote file's reads are figured from (`condition_reads`) and the estimates (`peak::Condition`, `Through`).
- **What a table of the keys adds that an expression hasn't:** its own bytes (7 MiB over 1.57 M groups) in the budget and in the Engine tab's sizes; an owner, shared by a view's duplicates as a grouping's table is (`Stored`); and on a remote file, a fetch of its own when it is made from the file again, asked for as any is. It names no file, so one registered under another name leaves it whole. A renamed view changes nothing in any way, nor does an edit of the grouping: the view holds the grouping as it was at the press.
- **The SQL the log shows stays the `EXISTS`** (`export::as_sql`): it's run outside Tycho, where there's no table to join.

## A sort as row numbers

2026-12-28, Chromium. The file's row numbers in a column's order, stored, and pages of 1,024 rows at five places of it, by the faster of two reads (a join to the file's rows; a list of the numbers). `H` has 2,700 values, `full_name` 1.57 M; "shuffled" is a hash of the row number, a column that follows nothing in the file.

| | Its build | Keeps | Its pages, every column | Six columns | The copy it replaces |
|---|---|---:|---|---|---|
| ×3, `H` | 1.1 s, 150 MiB | 11 MiB | 0.07 to 0.3 s, the first 1.0 | 0.04 to 0.2, the first 0.6 | 4.8 s, 1,536 MiB, keeps 151; pages of 4 to 10 ms |
| ×3, `full_name` | 1.7 s, 274 | 13 | 0.05 to 0.5 | 0.03 to 0.3 | 4.3 s, 1,623, keeps 155 |
| ×3, shuffled | 0.6 s, 151 | 15 | 1.2 | 0.6 | 3.7 s, 1,542, keeps 210 |
| ×27, `H` | 8.9 s, 1,648 | 93 | 0.2 to 0.4, the first 5.3 | 0.1 to 0.3, the first 4.9 | none: refused (`SORT_LIMIT`) |
| ×27, `full_name` | 18.3 s, 1,687 | 174 | 0.6 to 0.7, the first 1.4 | 0.3 to 0.4, the first 0.7 | none |
| ×27, shuffled | 4.4 s, 1,662 | 174 | **6.8 to 7.0** | **3.1 to 3.3** | none |

- **On ×27 a page takes 0.2 to 7 s, where 1.32.0 took 25 to 33** (on ×3, 0.05 to 1.2 s for about 2): DuckDB 2.0 skips what a page's row numbers rule out.
- **It rests on the column.** ×27 is one catalog 27 times over, which gathers a page's rows more than most files would: the shuffled order is the honest worst, 7 s a page.
- **Read as a filter's page is today** (every row between the first and the last), a page takes up to 4 s on ×3 (by `H`), and up to 975 MiB over what was held (shuffled): a sort's pages would need a read of their own.

## By browser, and what a page knows of its device

2026-12-28, the cases that decide, in Playwright's Firefox 162 and WebKit 27.2 on the same machine: every outcome Chromium's, the same words, the figures within 70 MiB.

| MiB | Chromium | Firefox | WebKit |
|---|---:|---:|---:|
| The most a heap reached, the spill off (tables kept to a refusal) | 3,305 | 3,304 | 3,304 |
| The same, under a 2,048 cap (30 M, all four) | 4,085 | 4,085 | 4,085 |
| Heap and buffers there | 6,357 | 6,293 | 6,293 |
| The same case under 1,792 | 6,037 | 6,069 | 6,037 |
| 20 M, all four, stored, under 2,048 | 5,824 | 5,792 | 5,791 |
| The same under 1,792 | 5,823 | 5,824 | 5,824 |
| 10 M of 64 characters, `count`, the spill off, stored | 3,278 | 3,281 | 3,281 |

No tab ended, and DuckDB answered after each refusal. The kept tables, the sort twice over, and the five medians under 1,792 are Chromium's too, within 4 MiB. Playwright gives no figure for the tab in these two.

**Safari 26.6.2, run by the owner,** in a page made for this one check, over the same engine. The tab is macOS's count of its process; the heap and the buffers weren't read apart. Its two highest are over 6,144, as Chromium's tab is in the same cases (6,335 and 6,405). Line 3 counts the two alone, with the page's own memory on top, and those can't pass 6,112 at this cap by the sum above; **whether the line should hold the whole tab is the owner's to say.**

| Safari | Outcome | Tab |
|---|---|---:|
| Tables kept, the spill off | refused after 2,944 MiB, at a checkpoint: the database ended, the engine answering | 3,407 |
| Tables kept, 1,792 | the same after 4,672 MiB | 5,301 |
| A sort of ×3 twice over, 1,792 | 12 s, right | 3,288 |
| Five medians over ×27, the spill off | 18 s, right | 2,761 |
| 10 M of 64 characters, `count`, the spill off | 26 s, right | 3,730 |
| 20 M, all four, 1,792 | 40 s, right | 6,376 |
| 30 M, all four, 1,792 | refused after 21 s, the engine answering | **6,516** |

**Of the device's memory, only Chromium says anything:** `navigator.deviceMemory` is 16 there, which is right, rounded to a power of two and [held between 2 and 32 (8 at most on Android)](https://groups.google.com/a/chromium.org/g/blink-dev/c/vXtAmrVZeDk); Firefox and WebKit have none. All three let a page declare a 4 GiB wasm memory, so growing one tells nothing. A figure by device would be Chromium's alone, and a guess elsewhere.

## Read for the decisions

2026-12-29, Chromium on the release build, one run a case, what the tables above left open.

**Builds admitted at the line, the spill on.** Each beside as much held as admission lets it start with (`limits`, `--held`):

| Build | Held | Off | own, 1,792 |
|---|---:|---|---|
| Three medians, 42 M rows, 1.57 M keys | 176 | 14.7 s, heap 1,812 | 13.6 s, 1,813 |
| A sort's copy, 4.7 M rows | 1,152 | 6.9 s, 2,836 | 7.3 s, 2,838 |

Every answer right, and no buffer used in either.

**Groupings beside 2,048 MiB held, the cap 1,792** (`groupings`, `--held 2048`): a median over 10 M groups stored in 8.9 s, heap and buffers 4,101 at most (with the spill off it already runs close to the limit beside 1,400); 10 M with all four summaries refused after 9.7 s at 5,505 ("Allocation failure"), the engine answering.

**A build's checkpoint has the cap for its room.** `asteroids-x3.parquet` copied again and again beside 2,252 MiB, as above: 12 copies kept where 2 were with the spill off. The thirteenth's checkpoint filled the cap and ended the database, in new words ("failed to offload data block", the setting named).

**An ended database can be put back under the lock.** At a 512 MiB limit, `DETACH tycho_view` and `ATTACH ':memory:' AS tycho_view (COMPRESS)` were both taken with the configuration locked and external access off, in Chromium and WebKit. The new database stores and checkpoints, `tycho_csv`'s rows are untouched, and DuckDB's count falls to nothing; of 288 MiB of buffers, 96 to 128 stayed.

**What DuckDB 2.0.1 says as a checkpoint ends a database is an `IO Error`,** not the `FATAL Error` of 1.32.0: "IO Error: Checkpoint failed for database "tycho_csv". The database has been invalidated. Original error: could not allocate block…", and at each read after, "IO Error: Database "tycho_csv" has been invalidated because checkpointing failed." `chunked::ended_by` and `out_of_memory` look for the old words alone, so a load whose last checkpoint ends its database is taken for whole.

**"Show all rows", a fourth way: a selection's sum by the view's own index.** The index holds the row numbers kept, so a range's rows are a semi join to its slice, with no grouping and no table more (`row-ways`, `--ways slice`, `--range`). On ×27 over 1.57 M groups:

| Rows summed | `EXISTS` | Keys | The view's index |
|---|---|---|---|
| 1,000 | 7.6 s, +113 MiB | 0.2 s, +89 | **0.0 s, +0** |
| 1 M | 8.5 s, +184 | 0.5 s, +89 | **0.2 s, +32** |
| 42.3 M, every one | 17.1 s, +1,209 | not run | 4.7 s, +1,556 |

A row number is never NULL, so the join can be written as a condition (`IN`) wherever the rows are numbered, which a join to the keys can't. Its hash is the range's size: past some millions of rows it needs a bound. A profile's reads and find's count weren't timed this way.

## Read before the limits were built

2026-12-29, release build, DuckDB's limit lowered to 512 MiB, the cap 1,792, Chromium, Firefox, and WebKit alike.

- **A block is never counted twice.** 12 kept tables: 438 MiB in `memory_usage_bytes` and 373 in `temporary_storage_bytes`, 811 together; three of them read back, 511 and 302. So what is held is the two columns' sum.
- **What is spilled keeps its owner's tag** (`IN_MEMORY_TABLE`, `ORDER_BY`), and kept tables can lie wholly in the spill (0 and 809): the in-memory tables' own size counts both columns too, or they'd read as a query under way.
- **A canceled build gives its buffers back:** a sort stopped partway went from 1,472 to 864 MiB of buffers in Chromium, 1,120 to 864 in Firefox, 1,440 to 832 in WebKit, the kept tables' own left. A grouping refused at the cap does too, and with every table dropped the buffers are 0.
- **DuckDB says its limit to a tenth of a GiB** ("3.1 GiB"), so the crate's copy, 3,174 MiB, is held to that and no nearer (`perf/lockdown.ts`).

## Read again at the figures as built

2026-12-29, the release build, one run a case in Chromium, Firefox, and WebKit, the cap 1,792: no answer wrong, DuckDB answering after every refusal, heap and buffers under 6,144 in all.

- **`limits`:** kept tables end their database after 4,672 MiB, the engine answering, as before the build (5,257 MiB of heap and buffers at most). A sort of ×3, the same twice over, and the medians over ×27 are right in all three, in 6 to 15 s with no buffer used; so are the sort beside 1,152 MiB held (2,837 at most) and the medians beside 176 (1,813).
- **`groupings`:** of the failures measured with the spill off, those run again are stored, but for 30 M groups with all four summaries and 20 M of 64 characters, refused at the cap. The most is 6,101 MiB (30 M with all four, Firefox). Beside 2,048 MiB held, a median over 10 M groups is stored and all four summaries are refused. The slowest stored took 128 s (20 M with all four, Firefox; 39 and 48 in the others).
- **A file at its load's limit** (a CSV and a JSON Lines file of 5 GB, stopped at 2,048 to 2,052 MiB after 1.3 M rows of long text): a filter, a grouping of 30,000 groups with six summaries, and 7 to 19 pages read beside it, all right, at most 2,556 MiB counted. The 4 GB JSON Lines file is read whole, at 1,910.

## "Show all rows" by the view's index, as built

2026-12-29, Chromium on the release build, "Show all rows" of `duplicates pdes` (1.57 M groups, every row kept). A range's sum of one number (`just tycho summary --views all-rows`), the median of three; "index" is the filter's `CASE` over the slice's row numbers, as fast as a semi join. In each cell the time, then what DuckDB counted over what was held.

| Rows summed | ×27, the condition | ×27, the index | The 1 GB CSV, the condition | The CSV, the index |
|---|---|---|---|---|
| 1,000 | 13.6 s, 105 MiB | 0.1 s, 0 | 1.8 s, 283 | 0.05 s, 9 |
| 1 M | 14.5 s, 186 | 0.3 s, 36 | 2.2 s, 490 | 0.08 s, 0 |
| 4 M | 8.1 s, 293 | 0.4 s, 133 | 1.6 s, 661 | 0.34 s, 133 |
| 8 M | 8.9 s, 391 | 0.8 s, 261 | 2.2 s, 843 | 0.7 s, 261 |

×27's first two rows were slowed by the machine's other work (7.6 and 8.5 s above). **So the bound is 4 million rows on both:** the next step passes 150 MiB.

**A profile's exact stage and find's count** (`row-ways`, one run a case, every answer native DuckDB's): "none" is the same view's own filter with no grouping's condition.

| | None | The condition | The index |
|---|---|---|---|
| ×27, 1.36 M rows of the view's own filter: a number | 1.6 s, 21 MiB | 15.7 s, 109 | 2.2 s, 75 |
| a text | 5.6 s, 11 | 20.8 s, 110 | 6.5 s, 62 |
| find's count | 10.7 s, 3 | 27.2 s, 109 | 18.6 s, 57 |
| ×3, all 4.7 M rows: a number | 0.5 s, 51 | 2.1 s, 136 | 0.8 s, 259 |
| a text | 1.0 s, 109 | 2.6 s, 194 | 1.3 s, 317 |
| find's count | 4.0 s, 1 | 5.0 s, 92 | 3.8 s, 209 |

A sample drawn from a file with its row numbers is the same rows as without them, each rightly numbered (native, 106,496 of ×3's).

**What a build over the condition takes** (`peaks --every 100` on the build as it is): a sort of ×3's "Show all rows" 1,621 MiB where All rows takes 1,590; ×27's index 665 over 13 groups and 629 over 1.57 M; ×3's 118 and 120 over 1.57 M groups, where an index alone is given 90; an export of ×3's to Parquet 19 and, over 1.57 M groups, 100, and a small file's CSV 36, where 32 is given. What followed the rows is gone; the groups are still held.

## What this comes to

Under the four lines:

- **The budget's old reason is gone** (no row lost past 2 GiB in any browser), and there is a new one: **a checkpoint needs room, and one that has none ends the database.** Any new figure is chosen by the room left for the largest table's checkpoint.
- **The spill is worth deciding on, at DuckDB's own limit alone, under a cap of 1,792 MiB:** 2,048 passes 6 GiB. It finishes 8 of 9 groupings that fail today, and refuses none that Tycho runs today: five medians over ×27 are refused with it and finish without, but admission refuses them already. What it does to what's admitted close to the line was read after ("Read for the decisions"): nothing. The two lower limits had larger caps, so a lower limit under this one wasn't tried. Kept tables go into the buffers with everything else, uncounted by `MEMORY_SQL`.
- **A reserve from known groups refuses more that works than it is worth,** unless a refusal can be passed over.
- **"Show all rows" is a question of time now, not of memory.** The reserve that followed the rows is gone from an index, a sort's copy, and an export, and 128 MiB stay for the groups. A table of the kept keys, the view's own, takes a quarter to two thirds off its index and its profile over many groups and makes a selection's sum 30 times faster (×27); joining the grouping's table is as fast and ties the view to another's.
- **A sort as row numbers is worth a milestone for files past `SORT_LIMIT` alone,** where there is no sort today: 1.6 GiB to build, and pages from 0.2 to 7 s by the column, the first up to 5 s. Under it, the copy's pages are far faster.
- **No figure by browser:** the three are alike, and Safari itself with them. **None by device:** two of the three can't say what they run on.

**Decided 2026-12-29:** [Tycho's decisions](../../apps/tycho/docs/DECISIONS.md), "Scope", under that date.
