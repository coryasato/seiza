# DuckDB's memory in Tycho

How much DuckDB may hold and take on DuckDB 2.0.1 (DuckDB-Wasm 1.33.1-dev136.0): the budget, the spill, a grouping's reserve, and "Show all rows". For Tycho's "DuckDB's memory" ([`apps/tycho/PLAN.md`](../../apps/tycho/PLAN.md), "Active milestone"). Every run on an Apple M1 with 16 GB, in Chromium on the release build, unless it says otherwise.

## What each answer is judged by

Fixed with the owner on 2026-12-28, before a number was read:

1. **No row lost, no answer wrong.** No limit is raised and no spill turned on if one row is lost or one answer is wrong, in Chromium, Firefox, or WebKit.
2. **DuckDB answers after a refusal.** Nor if it stops answering after it refuses something, or the tab ends.
3. **The tab takes at most 6 GiB,** DuckDB's heap and the spill's buffers together, at its worst moment. The page's own memory and the graphics' come on top. (Dropped: 4 GiB, no more than the heap can reach by itself; 8 GiB, half of a 16 GB laptop.)
4. **Times are recorded, not judged.** No slowdown rules an answer out beforehand; the owner weighs them at the decision. (Dropped: at most 10% slower, and 25%, for what finishes today.)

## How it's measured

`just tycho limits` (`apps/tycho/perf/limits.ts`) and `just tycho groupings` with `--limit`, `--spill`, and `--check`: below the app, through `?bench`'s bridge, each case in a page of its own. No build is made for it: DuckDB's limit and its spill are `SET GLOBAL`s sent before the lock. Every stored answer is held to native DuckDB 2.0.1's of the same SQL.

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

Tables that don't compress, 64 MiB each, kept until DuckDB refused:

| Limit, cap | Kept whole | `MEMORY_SQL` after the last | Heap | Spill | How it ended |
|---|---:|---:|---:|---:|---|
| own, off | 2,944 MiB | 3,140 | 3,305 | 0 | a checkpoint ended the database |
| own, 2,048 | 4,928 | 3,203 | 3,401 | 2,112 | the same |
| 2,560, 3,072 | 5,248 | 2,487 | 2,631 | 3,136 | the same |
| 2,048, 3,584 | 5,184 | 1,975 | 2,150 | 3,680 | the same |

- **The spill holds kept tables too, and `MEMORY_SQL` doesn't count them:** at a 2,048 MiB limit it says 1,975 where 5,184 are kept. A budget over the spill needs `temporary_storage_bytes` beside it.
- **Past the cap the end is the same,** a checkpoint that ends the database.
- **The buffers pass the cap** by up to 160 MiB.
- **An ended database's buffers aren't given back:** its tables can't be dropped.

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

- **DuckDB's own limit with a 2 GiB cap is the best of the three:** a lower limit spills sooner and more, finishes fewer, and passes 6 GiB. There the most held was 5,824 MiB, 320 under the line, so the cap can't be much larger; the tab, the page's own memory in it, reached 6,289.
- **Nothing of these that passes without it stopped passing.** The five medians over ×27 above did: 1.57 M groups of 27 rows, where these have few rows a group.

## What this comes to so far

Under the four lines, before "Show all rows", a sort's row numbers, and Safari by hand are read:

- **The budget's old reason is gone** (no row lost past 2 GiB in any browser), and there is a new one: **a checkpoint needs room, and one that has none ends the database.** Any new figure is chosen by the room left for the largest table's checkpoint.
- **The spill is worth deciding on, at DuckDB's own limit alone.** It finishes 8 of 9 groupings that fail today, and refuses one build that finishes today. Kept tables go into the buffers with everything else, uncounted by `MEMORY_SQL`.
- **A reserve from known groups refuses more that works than it is worth,** unless a refusal can be passed over.
