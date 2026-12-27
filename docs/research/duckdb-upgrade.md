# Research: the DuckDB upgrade

Which DuckDB-Wasm the apps could rest on next, what each candidate fixes and breaks, what in the tree rests on today's, and what a dev build costs to depend on. For the engine's plan ([`engines/duckdb/PLAN.md`](../../engines/duckdb/PLAN.md)). **Decided 2026-12-27: dev136 is taken,** `base` alone, with the private file system disabled and the spill off ([`docs/DECISIONS.md`](../DECISIONS.md), "Toolchain and build"; the engine's, "Engine and bridge").

**Read, then tried in the engine's bare host, both on 2026-12-27.** "Tried" holds what running dev136 showed; every other section is the reading from before it, and where a line there says *to try*, the answer is in "Tried". What a line rests on is said where it isn't upstream's source at the commit npm names for each build (`d30fb3ae` for dev136, `448ec38a` for dev65):

- **Read:** upstream's source, log, and issues; the packages unpacked; DuckDB's release notes and its 2.0 migration guide.
- **Tried natively:** native DuckDB 1.4.5, 1.5.6, and 2.0.1 (`@duckdb/node-api`), given a few statements like ours. Native isn't the wasm build: see "The lockdown" for one place they differ.
- **To try:** not settled by reading, and left for the trial ("Tried").

---

## In short

- **The 2.0 line is the only candidate worth trying:** the newest `next`, 1.33.1-dev136.0, on DuckDB 2.0.1 exactly. The 1.5 line costs Tycho the same SQL change and fixes neither fault we work around.
- **The known blocker isn't ours.** The URI-encoded `If-Match` (duckdb-wasm #2306) is sent by the `httpfs` extension, which no app loads. Our remote files are read by DuckDB-Wasm's own file system, which never sends the header.
- **Staying has a cost it didn't have in the spring:** DuckDB 1.4's support ended on 2026-11-17, and no DuckDB-Wasm was ever built on 1.4.4 or 1.4.5.
- **Two settings go with a move to 2.0:** `opfs: { disabled: true }`, and a decision on `spill`.
- **One change would break Tycho without an error:** `date_trunc` of a date answers a `TIMESTAMP` from DuckDB 1.5 on, where Tycho counts on a `DATE`.

## Tried

1.33.1-dev136.0's `base` bundle in the engine's bare host, beside 1.32.0 in the same host, in headless Chromium, Firefox, and WebKit (Playwright's) on an Apple M1 with 16 GB. The trial's code is thrown away. **Nothing in it rules dev136 out. One stalled start is unexplained.** Where no browser is named, a figure is Chromium's.

**The engine's own gate:** 128 checks a browser. 127 pass in each; the one that fails is a pinned text, not a fault: a bare `NULL` comes as Arrow's `null` type, which the Rust reader reads, where 1.32.0 sent an int32. Lint and the native tests pass. What the trial changed in the engine: the bundle's name, `opfs: { disabled: true }`, and the Parquet extension's pin.

**One start stalled, once.** In Chromium, on a busy machine, no word of the Parquet extension, loaded or failed, came in 60 s. The script kept neither the engine's status nor its calls, so whether the `LOAD` never answered or the engine had failed to start before it isn't known. It didn't come back in 1,170 more starts (990 in Chromium, 80 in Firefox, 100 in WebKit), many under the same load, so its cause isn't known, nor whether it was DuckDB's or the script's; upstream's #2352 describes a `LOAD` that sometimes never answers. 1.32.0 had none in 240. If it was the `LOAD`, nothing of ours puts a limit on that wait: the page would stay at loading, with no Retry.

### The spill, and the lockdown

Under the lock, with `memory_limit` at 128 MB: a `GROUP BY` of 9 million rows into 3 million groups, a join of 3 million rows to 3 million, and a sorted copy of 3 million, each checked row by row against what it must be, each run twice.

| | Spill on | Spill off | 1.32.0 |
|---|---|---|---|
| The answers | right, every one, in three browsers | refused as out of memory | refused as out of memory |
| The lock | reads as held, `js_buffer://tmp/` beside the directory | reads as held | reads as held |
| `COPY … TO 'js_buffer://tmp/…'` once locked | written | refused | refused |

- **What it costs the tab** (Chromium; the others within 10%): the heap stays at 172 MiB. The buffers outside it reach 1.1 to 1.3 GiB for the `GROUP BY`, 0.5 to 0.7 for the join, and 0.4 to 0.6 for the sorted copy, and are given back when the query ends, or for a table when it's dropped.
- **Against having the room:** the same queries under a 3 GB limit don't spill, run 1.1 to 2 times as fast, and leave the heap at 1.1 GiB for the worker's life.
- **It can be capped.** `SET GLOBAL max_temp_directory_size` before the lock holds: with it at 512 MB, a query that needs more is refused as out of memory, in plain words ("failed to offload data block"), the engine goes on, and one that fits finishes, in three browsers. Uncapped, the only limit is the tab's own, which wasn't tried.
- **A spill to disk wasn't tried:** it was to be only if this one cost too much, and the buffers are given back and can be capped.

### Extensions, and Excel

Parquet, JSON, and Excel load before the lock and read a file each, on both versions, in three browsers. Three requests for extensions, one each; none for `httpfs`, and none to another host.

**Excel, the same on both versions:** `read_xlsx` reads a workbook another program could have written (built by hand: shared strings, two sheets, dates by their style) with the right types, `DATE` among them, by a dropped file and by its URL; a second sheet by its name; and `COPY … (FORMAT xlsx)` writes one. **But a workbook written to DuckDB's own file system has one stray byte in front,** in three browsers, so it isn't a clean `.xlsx`: `unzip` warns of it and reads on, and Excel itself wasn't tried. A new file there starts one byte long (as `copyFileToBuffer` of an unknown name shows), and the Excel writer goes on from the end. Native DuckDB writes it clean, and so does the wasm through a registered handle with `USE_TMP_FILE false` (Chromium and Firefox, both versions; Playwright's WebKit has no storage to try it in); otherwise the first byte must be cut off.

### The gotchas

| 1.32.0's | On dev136 |
|---|---|
| A file opened past 2 GiB of heap reads as empty | **Gone,** in three browsers: ten files opened, seven past 2 GiB, all whole. The same script on 1.32.0 (Chromium) stored nothing from every CSV and refused 3 of 5 Parquet files |
| A page of a wide file (600 columns, 1,000 row groups) | **Gone:** 0.64 s, from 34 s. The first rows are 4.9 s on both, about 3.9 of it the footer |
| A text `WHERE` far slower than a `CASE` | **Gone:** 0.09 s against 0.07 (1.32.0: 1.20 against 0.12) |
| `date_trunc` of a NULL date groups each NULL alone | **Gone:** 175 groups, where 1.32.0 makes 10,881 |
| A canceled write leaves its transaction open | **Gone:** a `CHECKPOINT` answers with no roll-back sent, in three browsers |
| A checkpoint beside a paused reader wedges the worker | **Not seen:** both answer, 10 times of 10 across three browsers; 1.32.0 hung every time (4 of 4, Chromium and WebKit) |
| A long `UNION ALL` runs out of stack in WebKit | **Not seen** at 2,000 parts; 1.32.0 fails at 250 |
| A `COPY` to a handle with a temp file leaves it empty | **Changed:** the file is written |
| `copyFileToBuffer` of an unknown name answers one byte | Stays |
| A name given a second URL, no `Last-Modified`, answers the first file | Stays |
| A failed range read breaks the file's name | Stays, **in other words:** "don't know what type:", where 1.32.0 says "TProtocolException" (*found as it was built, 2026-12-27:* any of three, "invalid TType" the third, by what lay in the heap) |
| No ICU | Stays |
| A page by row number costs time for every row group | Faster: 0.08 s from 0.49 on the 1 GB file, the bytes the same (1.4 MB) |

**New: a table in a `(COMPRESS)` database isn't compressed when it's made,** only at the next `CHECKPOINT`: 58 MiB until then where 1.32.0 keeps 3. `SET GLOBAL checkpoint_threshold = '1KB'` before the lock brings the old way back.

**Not settled:** two failing `LOAD`s at once, and a join to a Parquet file reading every row group. Neither shows on 1.32.0 in the forms tried, so they say nothing of dev136. The gotchas not named here weren't tried.

### Remote reads

From another origin, on a host that checks `If-Match` and one that doesn't: no `If-Match` and no whole-file `GET`, in three browsers. One column of a 113 MB Parquet file: 199 requests and 5.39 MB (1.32.0: 197 and 5.26). A small Parquet file and a small CSV are read by range, with 1.32.0's requests and bytes.

### Size and start

| | 1.32.0 | dev136 |
|---|---|---|
| The engine's wasm, brotli 9 | 5,779 KiB | 6,425 KiB (+11%) |
| Its worker script | 166 KiB | 172 KiB |
| Parquet, JSON, Excel | 560, 138, 157 KiB | 622, 179, 168 KiB |
| Start to open, median of 10: Chromium | 339 ms | 312 ms |
| Firefox | 874 ms | 838 ms |
| WebKit | 650 ms | 605 ms |

The wasm's sizes are a little over the packages' reading below (5.62 and 6.23 MiB), taken apart from these; +11% in both. Served locally, so the download is left out; figures to decide with, not a measurement for the record.

### Two engines at once

Two tabs of one profile started together, 20 times in each browser: both ready 20 of 20 with the private file system disabled, and nothing in the origin's storage after. **Without the setting, 20 of 20 too, so #2303 wasn't reproduced** (it's a race); but 135 of DuckDB's entries were in the storage. So the setting is kept for that.

## The candidates

| | Stay: 1.32.0 | The 1.5 line: dev57, dev65 | The 2.0 line: dev136 |
|---|---|---|---|
| Published | 2025-12-16 | 2026-06-22 (npm's `latest`); 2026-09-29 | 2026-12-14 (npm's `next`) |
| DuckDB | 1.4.3 | 1.5.4; **1.5.6** | **2.0.1**, the release's own commit |
| DuckDB's support | ended 2026-11-17 | to March 2027 | LTS, to October 2027 at least |
| More builds of it | none | none since September: upstream's main is on 2.0 | about weekly; DuckDB 2.0.2 is planned for 2027-01-13 |
| Bundles | `mvp`, `eh` (and `coi`) | the same | `base`, `threads` |
| Its wasm, brotli 9 | 5.62 MiB (`eh`) | 5.89 MiB (dev65's `eh`) | 6.23 MiB (`base`), +11% |
| The Parquet extension, brotli 9 | 560 KiB | not measured | 622 KiB |
| A file opened past 2 GiB of heap | broken (Tycho patches it) | broken | **fixed** |
| A wide file's columns set up again for each column | yes | yes | **fixed in DuckDB 2.0.0** |
| What doesn't fit in memory | refused | refused | spilled outside the wasm heap, by default |
| Extensions published | Parquet, JSON, Excel | the same | the same |

**The plan had missed dev64 and dev65,** newer than npm's `latest` and on DuckDB 1.5.5 and 1.5.6. They are the better builds of the 1.5 line, and don't change the answer: the line ends in March, and moving to it now means moving twice.

**There is still no stable release on 2.0.** duckdb-wasm #2334 asks for one (open since 2026-11-27, no answer from upstream). The last stable, 1.32.0, is a year old.

## The 2.0 line's open faults, against how we use it

| Upstream | What it is | For us |
|---|---|---|
| **#2306**, open; its fix, PR #2297, open since 2026-10-26, a maintainer looking into it, last asked after on 2026-12-27 | `If-Match` sent URI-encoded, so a host that checks it answers 412 | **Doesn't reach us.** The header is `httpfs`'s (the only one of its extensions we looked at whose bytes hold the name), sent through `http_wasm.cc`. A URL registered with `registerFileURL` is read in `runtime_browser.ts`, whose range reads set `Range` alone. If it ever did, two cures are ours to use: `SET unsafe_disable_etag_checks = true` before the lock, or a worker fragment that drops the header. *To try:* the requests, counted, against a host that checks |
| `fcfa7695` | a remote file under 1 MiB, or of a compressible type, is fetched whole | **Doesn't reach us:** the rule is skipped when `allowFullHTTPReads` is false, which the engine sets (`RANGE_READS_ONLY`) |
| PR #2348, open | every remote file is downloaded whole by default | **Doesn't reach us:** the engine sets `forceFullHTTPReads: false`. Keep both settings |
| **#2303**, open; PR #2340, open | `db.open()` mounts the browser's private file system, for an in-memory database too, and two opened at once on one origin can both fail, for that worker's life | **Would reach us:** two Tycho tabs, or the observatory's two contenders on one page. By the source, `opfs: { disabled: true }` in `db.open` cures it, in builds from December on (*to try*). It also keeps DuckDB from writing a home folder into the origin's storage, where Tycho keeps its exports |
| **#2277**, open | a query that spills answers **wrong rows, with no error**, on 1.32.0 to dev65 | Its cause, by the reports there, is the page buffer writing a rewritten block at the file's end. The 2.0 line's spill (`js_buffer://`) goes around that buffer (`buffered_filesystem.cc`). *To try:* a spilled query whose answer is known, before the spill is left on |
| #2352, open; PR #2331, open | in the web shell, a `LOAD` also fetches `httpfs`, and sometimes never answers | The engine loads with autoload off. *To try:* any request for `httpfs` while Parquet, JSON, and Excel load |
| #2320, open; PR #2327, open | a call never settles when the worker fails | Already ours: every call races the worker's `error` event |
| #2335, open | an `INTERVAL` loses its days and time in apache-arrow 17 | The Rust reader decodes all three parts. The TanStack side reads through apache-arrow, as today |

**The threaded bundle can load extensions now.** The published `wasm_threads` extensions couldn't link against a threaded DuckDB-Wasm for years (#1916, #2041): they declared memory that wasn't shared. Read from the files, 1.5.6's still do and 2.0.1's don't. It is still a choice of its own (another worker script, a policy that lets it start, its memory), and `base` is the like-for-like one.

**`base` loads its extensions from the `wasm_eh` folder** (`83970ca9`; the name is in the wasm). So the folder keeps its name while the bundle's changes, and only `wasm_mvp` goes, with the fallback for browsers without wasm exceptions.

**That fallback may already be half broken.** On the 1.5 line's `mvp` bundle every DuckDB error reads "`_setThrew` is not defined" (#2267), and 1.32.0's `mvp` script has the same unbound name. Not run.

## What stays the same

- **The calls the bridge makes** (`open`, `connectInternal`, `startPendingQuery`, `pollPendingQuery`, `cancelPendingQuery`, `fetchQueryResults`, `registerFileURL`, `registerFileHandle`, `globFiles`, `copyFileToBuffer`, `dropFile`): the same names and arguments.
- **The read-ahead's buffer** (`readahead_buffer.h`): the same but for an `#include`. DuckDB's own Parquet reader changed above it (asynchronous reads, more row groups pruned), so Tycho's figures are still measured again.
- **How a remote file is sized with range reads only:** the same ranged `HEAD`, wanting a 206 with a length. Upstream's fix to read `Content-Range` is in the branch our settings skip, so **Tycho's `remote-size` plugin stays.**
- **apache-arrow stays 17** (`^17.0.0`). Results are written by nanoarrow in place of Arrow C++, in the same stream format, with the same options (regular offsets, no views).

## What each app rests on

A search of the tree, beyond the lists each app's `PLAN.md` already had. The search for every place that spells a version, a bundle, or a platform is in the engine's plan for the upgrade (its `PLAN.md`; once closed, its `docs/milestones.md`).

### The engine

- **`db.open`** gains `opfs: { disabled: true }` and a `spill` said out loud, either way.
- **`selectBundle` is given `base` alone.** Given `threads` too, it picks that one on any page that is cross-origin isolated, as every page here is. And it throws where wasm exceptions are missing (`checkPlatformSupport` in `platform.ts`), where it used to fall back: the engine's failed load has to say so.
- **A canceled query's roll-back** (`runQuery`) and `readFile`'s guard against a one-byte file (#2332, open) rest on faults read as still there. *Tried:* the first is gone, the second stays.
- **The worker now queues its messages behind a promise,** each finished before the next. The order our gotchas count on is kept.

### Tycho

| What | What changes | Kind |
|---|---|---|
| **A period's grouping** (`crate/src/group.rs`, `Period::sql`) | `date_trunc` of a date, or of a timestamp to the day or longer, answers a `TIMESTAMP` where 1.4 answers a `DATE` (tried natively: 1.4.5 against 1.5.6 and 2.0.1). `Period::result_type` says `DATE`, and the filter, the pivot, the frame, and the written results read it. A comparison with a `DATE` still holds; a key's text becomes `2020-01-01 00:00:00`. **Cure:** `CAST(… AS DATE)` around it, which is right on 1.4.3 too, so it can go in ahead of any upgrade | silent |
| **The scripts' lambdas** (`data/export-check.ts`, `jsonl_files.ts`, `nested-check.ts`, and `nested_files.ts`; `perf/nested-tree.ts`, `read-options.ts`, `nested.ts`) | `x -> …` lambdas are refused by 2.0. The app's own SQL already writes `lambda x:`. **Cure:** the same spelling, right on 1.4.5 too | an error |
| **`open-file`** (the open past 2 GiB) | fixed in dev136's runtime (`>>> 3` throughout), not in dev65's | the plugin goes, by `just tycho heap` |
| **The worker's other plugins** | `reads` wraps `XMLHttpRequest` and `FileReaderSync`, both still what the runtime reads with; `storage` hands over a sync access handle, which the source takes as it is, private file system mounted or not (`prepareFileHandleAsync`; the export's check tries it); `lanes`, `watch`, and `worker` touch nothing of DuckDB-Wasm's | stay |
| **"Out of memory"** (`crate/src/chunked.rs`; `peak.rs`) | with the spill on, a build that was refused may finish, slower and in the tab's memory | the memory questions |
| **DuckDB's words Tycho reads** (CSV conversion, `sniff_csv`'s `(empty)` and `\n`, malformed JSON) | the four tried natively are the same in all three versions. The rest of `jsonl.rs`'s list wasn't tried | its native tests settle it |

The migration guide's other silent changes don't reach the SQL searched: integer division by zero now fails, and the crate's three divide by a constant, a width of at least 1, and a row group's rows, never 0 (a plain `/` by zero answers as before, tried natively); a column of nothing but bare `NULL`s keeps a type of its own, and every one Tycho stores is cast. The scripts' bare `NULL`s sit in columns another row types.

### The lockdown

- **The read-back should hold with the spill on:** DuckDB adds its temp directory to the allowed ones, and `Lockdown::read_back_sql` already allows for it. `js_buffer://tmp/` is then a place a locked query may write, in the tab's memory: a line for the README's "Limits". *To try.*
- **Native DuckDB can't check this.** From 1.5 on it answers `allowed_directories` as absolute paths, so the read-back run natively says the lock didn't hold. By the source, the wasm's file system keeps `tycho/` as given (*to try*).
- Refused natively once locked, in all three versions: `LOAD`, `SET`, a `COPY` outside the directory, an `ATTACH` of a file, a secret made.

### The observatory

- Both contenders load the core, so the bundle and the two settings reach both sides alike. Its `data/` scripts use no `x ->` lambda and no `date_trunc`.
- `perf/engine-files.ts` lists the bundles by pattern, `wasm_eh` among them: the bundle's name changes, the folder's doesn't.
- **The compressed bundle stays far under the 25 MiB asset limit** (6.23 MiB).

### Kirkwood

Its two scripts (`data/gaia.ts`, `data/stars.ts`) run native DuckDB, reading and writing Parquet with plain SQL. `gaia.ts` also loads `httpfs`, to read Gaia's files from S3. The encoding fault isn't in native DuckDB (it's in DuckDB-Wasm's `http_wasm.cc`), but 2.0's `httpfs` does send `If-Match`, so its next fetch tries one file first.

## What a dev build costs to depend on

- **The pin is as firm as a stable one.** `1.33.1-dev136.0` is one exact version with its own hash; `deps.ts pins` accepts the form; and the package carries npm's provenance, as 1.32.0's does.
- **It isn't likely to vanish.** npm still has 432 of the 434 dev builds published since 2021. The two missing are from one day in October 2021.
- **The extensions stay served, for a release.** `extensions.duckdb.org` still answers for DuckDB 0.10.0 (February 2024), not for 0.9.2. **Only for a release:** the folders of dev builds named by a commit answer 404. So the rule for picking a dev build is that its DuckDB is a release's own commit, as dev136's is.
- **A clean build still needs that server:** the extensions are downloaded and checked by hash, not kept in the repo. The same is true today.
- **What it lacks is a promise.** No release notes, no fixes to that build, and a fix only by moving to the next one, with whatever else landed that week. Each move is a bump, with its checks.
- **The way back is a revert.** Nothing an app keeps is in DuckDB's own format: Tycho's databases are in memory, and its exports are CSV, Parquet, and JSON Lines. (2.0's database files can't be opened by 1.4; we write none.) With the private file system left unmounted, DuckDB should leave nothing in the visitor's storage either; a deploy that mounted it would leave a folder there that a revert doesn't remove. The old bundles stay in R2 until the new deploy is checked.

## A spill to disk

Where DuckDB puts what doesn't fit its memory limit, and whether the browser's private file system (OPFS) could hold it. Read 2026-12-27 in upstream's source and log; nothing run.

- **On 1.32.0 it can't:** DuckDB names its temp files in the middle of a query, and the runtime has no handle for them (#2061); files registered ahead got past that and then crashed (#2271).
- **On 2.0 the default is the tab's memory, outside the wasm heap** (`js_buffer://tmp`). It gets past DuckDB's limit and the heap's 4 GiB, not past what the tab may use. Upstream's own figures, single-threaded in Chrome on a 36 GB machine: TPC-H at scale 2 with no spill, 14 with it, 10.7 GB in those buffers; scale 16 stopped at Chrome's limit with a clean error (`12139576`).
- **Upstream built the spill to OPFS first and replaced it** (`89b7e0eb`, then `764992ba`): that file system isn't always there, and each session churned its files. `temporaryDirectory` can still name a place in it, but no test of upstream's does, and the handling of temp files as temporary went with the change.
- **What it would gain:** the one spill that leaves the tab's memory alone, so the one that could matter on a phone or a small laptop.
- **What it would cost:** the private file system mounted, so #2303's fix first; nothing in a private window of Firefox or Safari, so the default kept as well; at most 64 files a query; likely slower; and pieces of a visitor's file on their disk, left there by a killed tab until the next start, which Tycho's "Kept on this device" would have to say.

**So: the default spill first.** This one is tried only if that costs the tab too much, and dropped at the first fault.

## Haybarn, a fallback

Query.Farm's rebuild of DuckDB, with patches, a signing key, and extensions of its own; its browser package is `@haybarn/haybarn-wasm` (MIT). Read 2026-12-27 at 2.0.1-rc3, on DuckDB 2.0.1 as dev136 is. **Set aside, not ruled out.** The calls are nearly the same, so a trial is mostly the package swapped and the extensions fetched from its server.

**When to try it:**

- **Threads are wanted and dev136's threaded bundle can't load our extensions.** Haybarn publishes shared-memory extensions and fixed several hangs of a `LOAD` there. DuckDB's own 2.0.1 ones read as fixed too; neither was run.
- **A large extension is wanted** (`spatial`: 4.8 MB compressed). Its `prefetchExtensions()` downloads, hashes, and compiles extensions side by side before the first `LOAD`. Its own figures for five extensions on an Apple M3: 3.4 s on DuckDB-Wasm dev114, 2.2 s on Haybarn, 0.9 s with the prefetch.

**Why not now:**

- **It starts faster and weighs more.** Timed here on an Apple laptop: headless Chromium, 9 fresh browsers each, files served locally, so the download is left out.

| | dev136 | Haybarn | with its prefetch |
|---|---|---|---|
| The first query | 355 ms | 304 ms | 300 ms |
| Parquet, JSON, and Excel loaded too | 525 ms | 413 ms | 369 ms |
| The engine's wasm, brotli 9 | 6.23 MiB | 6.99 MiB | the same |
| Parquet and JSON, brotli 9 | 0.78 MiB | 0.92 MiB | the same |

  By those figures a first visit is slower on it under about 50 Mbps; a slower processor moves that its way.
- **It has no `opfs.disabled`:** it left upstream on 2026-10-22, before that setting. Given the setting, it still made a `duckdb` folder in the origin's storage, where dev136 made none; so #2303 probably reaches it (not tried).
- **It is small:** nearly all one developer's work, and release candidates only.
- **It ties us to its extensions:** DuckDB's own don't load in it by default.
- Its remote-read features (HTTP/2, `If-Match`, `Retry-After`) are in its `httpfs`, which no app loads.

Not compared: query speed, memory, Firefox, Safari. Two of its ideas don't need it: the engine's [`PLAN.md`](../../engines/duckdb/PLAN.md), "A faster start".

## Sources

- duckdb-wasm: the repository at `d30fb3ae`; issues and pull requests 1916, 2041, 2061, 2267, 2271, 2277, 2297, 2303, 2306, 2320, 2327, 2331, 2332, 2334, 2335, 2340, 2348, 2352.
- DuckDB: [2.0.0's announcement](https://duckdb.org/2026/10/21/announcing-duckdb-200), [1.5.0's](https://duckdb.org/2026/03/09/announcing-duckdb-150), [the 2.0 migration guide](https://duckdb.org/docs/2.0/operations_manual/migration), [the release calendar](https://duckdb.org/release_calendar.html).
- Haybarn: [its 2.0 post](https://query.farm/blog/haybarn-2-0), [its startup post](https://query.farm/blog/duckdb-wasm-startup-time/), [its fork's notes](https://github.com/Query-farm-haybarn/haybarn-wasm/blob/haybarn-2.0/HAYBARN.md).
- npm's record of `@duckdb/duckdb-wasm` and `@duckdb/node-api`; `extensions.duckdb.org`'s answers.
