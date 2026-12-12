# duckdb

DuckDB-Wasm for GPUI apps on the web: a Rust client (`seiza-duckdb`) that sends SQL and reads the answers as Arrow, and a JS package (`@seiza/duckdb`) that runs DuckDB in a Web Worker behind six calls. It's built to stay off the first-paint path: nothing loads until the first call, and everything is served from the host's own origin.

**Used by:** [Tycho](../../apps/tycho/), and [the observatory](../../apps/observatory/)'s GPUI contender. **Crate:** `seiza-duckdb`. **Package:** `@seiza/duckdb` (an npm workspace; not published).

## Use it

The JS host creates the bridge and hands it to its wasm:

```ts
import { createBridge } from '@seiza/duckdb/bridge';

const bridge = createBridge(); // loads nothing yet
start(fontBytes, bridge);      // your wasm-bindgen entry point
```

Its Vite config adds the plugin, and its build fills `public/duckdb-ext/` with the pinned extensions:

```ts
import { duckdb } from '@seiza/duckdb/vite';
export default defineConfig({ plugins: [duckdb()] /* + COOP/COEP headers */ });
```

```sh
node engines/duckdb/web/scripts/extensions.ts <host>/web/public
```

The Rust side installs the engine, starts it after first paint, and queries it:

```rust
seiza_duckdb::init(cx, bridge);                  // at startup: the Engine global, EngineStatus::Loading
seiza_duckdb::start(cx, |event, cx| { /* … */ }); // after first paint: warm-up, then the Parquet prefetch
// or, locked down to the files registered under one directory:
seiza_duckdb::start_locked(cx, Lockdown::new("app").before("ATTACH …"), |event, cx| { /* … */ });

let engine = cx.global::<seiza_duckdb::Engine>().clone();
let (id, result) = engine.query("SELECT count(*) FROM 'a.parquet'");
// engine.cancel(id) stops it, and so does dropping `result` before it answers;
// `result` resolves to an arrow::QueryResult or an EngineError.
```

**Rust (`seiza-duckdb`):**

- `init(cx, bridge)`: installs the `Engine` and `EngineStatus` globals.
- `start(cx, on_event)`: starts the engine (call it after first paint). `on_event` hears each `EngineEvent`: `Loading`, `Ready`, `Failed`, `ParquetReady`, `ParquetFailed`, each with its times in ms from `performance.timeOrigin`, for the host's load steps and marks.
- `start_locked(cx, lockdown, on_event)`: `start`, then the `Lockdown` once the Parquet extension has loaded: the host's statements (`Lockdown::before`: what it can't send once locked, each safe to run twice), `allowed_directories` set to its directory, external access off, the configuration locked. `EngineStatus::Ready` waits for it, with `EngineEvent::Locked`; a failed load or step is `EngineStatus::Failed` with `EngineEvent::LockFailed`, and `retry` runs the steps that didn't finish. Name every file `Lockdown::path(name)`: a locked engine reads nothing else.
- `retry(cx)`: starts a new engine after `EngineStatus::Failed` or `Stopped`. Calls fail without reaching the bridge until then.
- `Engine::stop()`: stops the worker, loaded, loading, locking, or wedged (a host's restart), and is reported later as any stop is: `EngineStatus::Stopped`, every call in flight failing with `EngineError::Stopped`. Asked again before that, it's still one stop; with no worker to stop (a load that failed, a stop already reported) it does nothing. `Engine::stop_heard()`: the host heard `createBridge`'s `stopped`; one call is sent for the dead worker to refuse, which reports the stop (nothing if it's down already). `Engine::is_down()`: whether calls are refused until `retry`, set as the first call hears a stop, before `EngineStatus` changes: what tells a failure that came with the engine from a query's own.
- `Engine::query(sql)`: sends now; returns its `RequestId` and its `Answer`, a future of the decoded result. `Engine::cancel(id)` stops it, and so does the `Answer` dropped before it's in: a replaced task's query stops in DuckDB rather than running on unheard. A statement that must run however its answer goes (a `DROP`, a `CHECKPOINT`, a cleanup awaited inside a future that may itself be dropped) is sent `.keep()`, which still answers whoever awaits it (`docs/DECISIONS.md`, "Engine and bridge", 2026-12-11). A write (`CREATE`, `DROP`, `INSERT`, `UPDATE`, `DELETE`, `ALTER`, `CHECKPOINT`, `COPY`) waits until no other query that mentions its database (`<database>.` in its SQL) is in flight, and runs each slice only then, so it lands after the reads of its database before it; reads never wait for a write (`docs/DECISIONS.md`, "Engine and bridge", 2026-12-02).
- `Engine::query_background(sql)`: the same, but the query runs only while no other query is in flight, so a page read waits for no more than the one slice of it already running. It can wait as long as other queries keep coming: a host says so where it shows the answer. `Runner::query_background` sends one through a view's runner (a test's stand-in runs it as any other).
- `Engine::register_file(name, FileSource::File | Url | Remote)`: makes a dropped file or a URL, on any origin, readable from SQL as `name`. Its `FileInfo` carries the size and a live `ReadCounter`, and for a URL its `RemoteFacts`: the host's `Last-Modified` as sent (with the size, how a host of the engine notices a file replaced) and the file's first 16 bytes and last 8, to tell what the file is before DuckDB is asked. `FileSource::Remote` is a URL with a wait (`wait_ms`, 30 s unset) and a `GiveUp`, whose `now()` ends the open: `register_file` answers `EngineError::Cancelled` and the name is left unregistered. A host that can't be read by range is refused before anything is registered, with `EngineError::Remote(Refusal)`: `Network` (a request threw: a host that isn't there, a network down, and a host that allows no other origin read alike to a page), `Status(n)`, `Page(n)` (an HTML page where a file was asked), `Unsized`, `TimedOut`. Its words are the engine's plain ones and never hold the address; an app writes its own from the kind.
- `Engine::register_writable(name, path)`: makes a file of the origin's private file system, given by its path there (`<dir>/<file>`, one the host has made), writable from SQL as `name`; DuckDB's worker opens it by that path, so no handle crosses to it (Safari won't send one), for a host that writes files: a `COPY … TO '<name>' (…, USE_TMP_FILE false)` sent through `query` writes it in place, outside DuckDB's memory. The file is the host's to make, name, and remove, and it reads it through a handle of its own (its size while it's written; the whole file once the name is dropped). `Engine::drop_file(name)` un-registers a name: the worker closes its handle, and a file DuckDB wrote to its own file system under it is freed; a name it doesn't hold is no error. `Engine::read_file(name)` hands out, whole, a file a `COPY` wrote to a name nothing was registered as: the page's own `Uint8Array`, never copied into the app's wasm memory. A host drops every name it wrote to, however the write ended (Limits, below).
- `Engine::load_parquet()`: loads the Parquet extension, or joins the load running. Every Parquet query waits for it.
- `EngineError::is_read_failure()`: whether registering the file again under a new name could fix the error.
- `arrow::decode(bytes)`: the Arrow IPC reader, for null, bool, ints, floats, decimal128, utf8, binary, dates, times, and timestamps; any other type decodes as a column that shows its type name.
- `sql`: `ColumnInfo` (a column's name and DuckDB type), `string_literal`, `quote_identifier`, `keep_case` (a condition as the `CASE` a row is kept by, for a host's own filtered SQL), `union_all` and `added` (a `UNION ALL`, or a sum, of many parts nested as a balanced tree, for a count that grows with a file: a long chain runs out of stack in WebKit), and typed reads of metadata results (`column`, `text`, `count`).

**The `tall-table` feature** makes DuckDB a [`seiza-tall-table`](../../components/tall-table/) source (in the browser; natively there's no engine, so `QueryRows::new` takes only the query and every page fails):

```rust
use seiza_duckdb::tall_table::{ParquetFile, QueryRows};

let (summary, read_counter) =
    seiza_duckdb::tall_table::open_parquet(&engine, "file-1.parquet", source, &["my.credit"], |_| {}).await?;
let columns = summary.columns.iter().map(ColumnInfo::tall_table_column).collect();
let state = cx.new(|cx| {
    TallTableState::new(QueryRows::new(engine, ParquetFile::new("file-1.parquet")), columns, summary.rows, Paging::default(), cx)
});
```

- `QueryRows<Q: PageQuery>`: a `TallTableDelegate` that reads each page with `Q::page_sql(rows)` through the engine; a read failure (`EngineError::is_read_failure`) becomes the table's `ReadFailed`. `query_mut()` changes the query (a source that grows, a file registered again).
- `ParquetFile`: the page query for a registered Parquet file, filtered on `file_row_number` (reads only the row groups that hold the page). `set_name` points it at the file registered again.
- `ParquetSummary` and `open_parquet`: register a file and read its columns, row and row-group counts, and the key/value metadata under the keys you ask for, from the footer only. `read_parquet_summary` is its second half alone, for a host that reads what registering answered (a URL's size and `RemoteFacts`) before DuckDB reads the file; the Parquet extension must be loaded first (`Engine::load_parquet`).
- `ColumnInfo::tall_table_column()`: the table's `ColumnKind` for a DuckDB type.
- `QueryResult` is a `TallTablePage`.

**A view of a source** (`view`, with `tall-table`): `ViewRows<Q: RowSource, R: Runner>` is a table delegate over a source's rows chosen by a filter and ordered by a sort, built in an in-memory database the host attaches `(COMPRESS)` before any lockdown (`ViewSettings`: the database, a prefix of the view's own for its tables' names, and the DuckDB memory past which nothing more is built).

- `RowSource`: a `PageQuery` that can number its rows in the source's order (`numbered_sql`, the row number in `ROW`), read a range of them, and say why it can't be filtered or sorted now (`busy`) or sorted at all (`refuse_sort`). `ParquetFile` is one; a host's CSV is its own.
- **What a view built:** `built()` gives its filter's index's table and its sort's copy's (once built, and not if it failed), by name; a name is never used twice, so a host comparing two answers sees one replaced. DuckDB gives no size per table: a host that wants one measures `duckdb_memory()`'s `IN_MEMORY_TABLE` around the build (Tycho does).
- **A filter** is an index of row numbers written by one query, in the source's order: `filter_job(where_sql)` gives the `CREATE TABLE` to run (off the table, cancelled by its `FilterHandle`; `in_background()` sends it in the background lane, for a host's long task, a view's own filter staying in the foreground; `after(turn)` holds it for the host's turn, given before its handle is taken), and `set_filter(Some(Filtered))` gives the table its result, whose `rows()` is the new count for `replace_rows`. A `Filtered` the view is never given (its view closed first) goes to `discard`, or its index stays in DuckDB; a job stopped by its handle must still run to its end, since it drops what a late cancel let DuckDB build. A page is its slice of the index joined to the source's rows between the slice's first and last row number, so a Parquet file reads only those row groups. A range of the view's rows for one query over them all (a selection's summary) is `range_rows(rows)`: the source's by number, a sort's copy by `rowid` (`None` while it isn't built: building, or failed), and under a filter a `FilteredRange`, whose `bounds_sql()` is read first and whose `rows_sql(&bounds)` is the source's rows between them that the condition's `CASE` keeps, never the join, whose hash holds the whole range; `RangeRows::table` and `RangeRows::filtered` write the same for a host's own tables. Every row in view at once, in the view's order (a host's export: one `COPY` of it), is `whole_sql()`: the source, a filter's rows by its `CASE`, or a sort's copy, with no `ORDER BY` (DuckDB keeps a scan's order while `preserve_insertion_order` is on); `None` while the copy isn't built. The host writes the condition as SQL; `ViewRows` keeps the rows it holds for through a `CASE` projection, never a `WHERE` (the index, its sort's copy, and find's count and place alike), since DuckDB-Wasm runs a text comparison pushed into a Parquet scan about 10× slower.
- **A sort** (feature `sort`, which turns on the table's): the delegate's `sort` writes a sorted copy of the rows in view and pages it by `rowid`; `on_order` hears when one starts, is built, or fails. **A host can give each build its turn** (a `Turn`), so builds run one at a time across views: with `on_turn` set, a sort tells the host its `SortAsked` (its turn, column, and rows) and builds only once the host gives the turn (`sorting()` is true meanwhile, and its pages wait), checking the budget then; without it, a copy builds at once. A filter's job waits the same way for a turn given with `after`. A host may refuse a turn instead (`Turn::refuse`, with its reason: its own admission, a build's peak not fitting), and the build fails with that reason, sending nothing: a sort as `OrderEvent::Failed`, a filter's job as its error. Each ends its turn once built, failed, refused, or given up, or when it's dropped, run or not; one replaced or cleared while it waits ends its turn and sends nothing. **Views sorted the same share one copy:** a host gives every view of a file one `Copies` (`share_copies`), and a sort whose rows and order another view's copy holds already (the same source, filter, column, and direction), built or building, reads that copy, asks no turn, and sends nothing; the copy is dropped with the last view reading it (cancelled if it's building, given up if it waits its turn), and one that failed isn't read again. `copy_table()` names a view's copy built, building, or waiting, and `SortAsked` carries its table's name, so a host can tell which views read one copy (to move a build's task to another reader when its own view stops reading it). **A copy can be built off the table,** so a host keeps the rows on screen while it builds: `prepare_sort(key)` asks the copy a sort by `key` would read (its turn and its sharing as a sort's), without setting the view's order, and `prepare_sort_over(key, filter)` the copy of the rows a filter's index keeps (`None`: every row) before the view is given them; the `PreparedSort` holds the copy until it's dropped (given up then, unless a view reads it) and answers `ready()` once it's built or failed. Then `sort_ready(keys)` is true (with the filter given, for one prepared over it), and the table's sort reads the copy at once, its first page included.
- **Find** (feature `find`, which turns on the table's): the delegate's `find` searches the rows in view in their order, in windows from 16,384 rows doubling to 1,048,576, each a query of its own, a cancel landing between them; `find_count_sql` and `find_place_sql` are the host's queries for the count of matching cells and the current match's place among them.
- `set_columns(names)` gives the view its table's columns again, by index, for a source whose columns are known only after the view is made (a table still being stored); for a view with no sort and no find out, since both name a column by its index there.
- `Runner` sends a query: the `Engine`, or a test's stand-in, each answering with an `Answer` (`QueryLoad`; a stand-in's `Answer::new` takes the cancel a drop runs, `Answer::uncancelable` none). The view's own drops and checkpoints are kept. `close()` drops the view's tables. **After the engine stops,** `forget()` lets them go without a word to DuckDB, and `Copies::forget()` does so for every copy the views share: nothing of them is sent again (no `DROP`, cancel, or `CHECKPOINT`), a copy still building fails, and a sort asked again builds its own under a new name, so no late `DROP` can reach a table of the next engine.

Every index and copy is checked against the count it was built from, and the memory DuckDB holds (`sql::MEMORY_SQL`: all of it but its cache of file bytes, which it evicts) against the budget before it's built: a short one fails, never "no rows" (Limits, below).

**JS (`@seiza/duckdb`):**

- `createBridge({ extensionDir?, extensionBase?, sliceMs?, stopped? })`: the six calls (`registerFile`, `query`, `cancel`, `stop`, `dropFile`, `readFile`: each is described on `Bridge`, in `web/src/bridge.ts`); `stop()` stops the worker, loaded or still loading (locking, or wedged: it needn't answer), as its `error` event would, every call in flight and `stop()` itself rejecting with `EngineStopped`, and resolves starting nothing when no engine is held. Its rejection is the stop's report, as any call's is, and the engine is forgotten at it: call it from Rust (`Engine::stop`), never around it. `stopped(message)` is called once when a loaded worker stops, as it happens: a host passes it to `Engine::stop_heard`, so a stop with nothing in flight is heard at once. `query(sql, id, { background })` runs a query in the background, as `Engine::query_background` does. `sliceMs` is how long DuckDB runs a query before it answers a poll (DuckDB-Wasm's `queryPollingInterval`, its own when unset): one setting for every query, so a host that runs long queries beside page reads sets a short one (Tycho, 10 ms; `docs/DECISIONS.md`, "Engine and bridge", 2026-11-27). `registerFile` takes a URL as its address or as `{ url, waitMs?, signal? }`, and rejects one whose host can't be read by range with a `RemoteRefused` error (its `kind` and `status`, `web/src/engine.ts`), an open given up with an `AbortError`. `extensionDir` is the directory under the host's Vite `base` the extensions load from: one name, no slashes, `duckdb-ext` by default. A host that picks another (`duckdb`) gives `duckdb()` and `extensions.ts <public dir> duckdb` the same name; a name with a slash throws. `extensionBase` is the path that directory sits under (starting and ending in `/`), Vite's `BASE_URL` by default: a host whose builds share one engine path apart from their bases (the observatory's contenders, `/observatory/duckdb/`) names it, and serves the directory there itself.
- `duckdb({ extensionDir? })` (`/vite`): answers a missing extension under `<base><extensionDir>/` with a 404, not the SPA fallback.
- Marks: `duckdb:engine-start` when DuckDB starts loading, `duckdb:engine-ready` when it's open.

A host must be cross-origin isolated (COOP/COEP): the read counters are `SharedArrayBuffer`s.

## Features

| Feature | What it adds | Cost (wasm, brotli) | Measured in |
|---|---|---|---|
| *(base)* | The client, its status and events, the Arrow reader, and the SQL helpers | +12.3 KiB when first built, with Tycho's bridge self-test (arrow-rs would have added 127 KiB more) | [Tycho's 2026-09-23 note](../../apps/tycho/perf/results/2026-09-23-m2.md) |
| `tall-table` | A `seiza-tall-table` source: query results as pages, Parquet files read a page at a time, their summary | — | [Tycho's results](../../apps/tycho/perf/results/) |
| `sort` | A view's sort: a sorted copy of the rows in view; turns on the table's `sort` | With Tycho's filter and its controller, +20.0 KiB on Tycho; the table's own `sort` +23.4 KiB in its bare host | [Tycho's milestones](../../apps/tycho/docs/milestones.md) ("Sort, filter, and find") |
| `find` | A view's find: the rows in view searched in windows, and the count's and the place's SQL; turns on the table's `find` | In the same +20.0 KiB; the table's own `find` +7.4 KiB in its bare host | [Tycho's milestones](../../apps/tycho/docs/milestones.md) ("Sort, filter, and find") |

The JS side loads after first paint and costs no first-paint bytes: the engine chunk (38.8 KiB br), DuckDB's worker (~152 KiB br), its wasm (~5 MiB br, EH), and the Parquet extension (~487 KiB br), as Tycho's `just tycho build` reports them.

## Limits

- **A URL's file is read by byte range only, and its host has to allow it.** What a host must answer, on any origin but the page's own: **(1)** `Access-Control-Allow-Origin` (`*` or the page's origin) on every answer, a redirect's own included; **(2)** a 206 to a ranged `GET`, the bytes as they lie (no `Content-Encoding`); **(3)** the file's size, either as a 206 with `Content-Length` to a ranged `HEAD` (`Range: bytes=0-`), or, where its `HEAD` answers anything else or is refused (Hugging Face's `resolve` addresses, a link signed for `GET`), as the ranged `GET`'s `Content-Range`, which the host must then expose (`Access-Control-Expose-Headers`). No browser sends a preflight for these, so a host needn't answer `OPTIONS`. Anything else is refused at `registerFile`, told apart as far as a page can tell (`Refusal`); a host that compresses a range's body registers in Firefox and WebKit, and is told by its last bytes not being the file's. `registerFile` asks three small requests of the host (a `HEAD` and the file's two ends); a host whose `HEAD` isn't a 206 costs one more one-byte `GET` at each open in the worker. A redirect is followed on every request and never remembered: each read asks both hosts.
- **What a URL's read costs:** an open, the footer and one page's read-ahead (7 to 12 requests; 1.4 to 6.2 MB on files of 1.8 MB to 1 GB); a query, each column it names whole, a request or two a row group and column. **The worker keeps up to 160 MB of what it fetched,** outside what `duckdb_memory()` counts, for its life: DuckDB-Wasm's read-ahead, ten buffers of up to 16 MB shared by every URL's file. What they hold is read again without a request; `dropFile` empties them of a file and gives no memory back. A read in flight can't be taken back ([`CLAUDE.md`](CLAUDE.md), gotchas; measured by Tycho's `perf/remote-cost.ts`).
- **Every page read costs at least ~1.39 MB** over HTTP, and a page query costs ~0.4 ms per row group in the worker, whatever the page's size ([`CLAUDE.md`](CLAUDE.md), gotchas).
- **One query runs at a time;** pending ones share the worker round-robin, and a started read can't be cancelled.
- **A file a query writes is written in place only with `USE_TMP_FILE false`.** Without it a `COPY` to a registered handle answers as done and leaves the storage's file empty, the bytes in the worker's heap. Only a file of the origin's private file system can be registered to write, by its path there: a file the visitor picked has none (and its handle would be refused anyway: "Access Handles may only be created on temporary file systems", read by hand in Chrome below the bridge); copy to it from storage. A path is refused as it's registered if a part of it is empty, `.`, or `..`, or no file is there. The worker holds a registered file open, exclusively, from `registerFile` until `dropFile`; the host can read its size meanwhile, and nothing else.
- **`readFile` costs the file several times over in the worker's heap** (5 to 8 times by the time it's read out, measured by Tycho to 371 MB), which DuckDB's own memory doesn't count and which is never given back: a host caps what it writes to DuckDB's own file system. It rejects for a name DuckDB doesn't hold. No call reads such a file's size while it's written.
- **Nothing un-registers a file a host is done reading unless the host asks** (`dropFile`), and each Parquet file's parsed footer stays in memory either way (~2.2 MiB per open of a 1,378-group file; [Tycho's measurement](../../apps/tycho/perf/results/2026-10-08-m7-footers.json)).
- **A file opens whole past 2 GiB of DuckDB's heap,** where DuckDB-Wasm 1.32.0 alone reads its size as 0 (an empty CSV, a Parquet file "too small"): the worker's wrapper patches the open and reads it back, and an open it can't keep whole fails in DuckDB's words, naming the file, never reads short. The engine fails to load rather than run without it ([`CLAUDE.md`](CLAUDE.md), gotchas). DuckDB's own memory limit, 3.1 GiB, still stands.
- **A view's sort copies the rows in view into memory,** reading the whole source: ~145 MiB and 7.5–8 s for a 108 MiB Parquet file's 4.7 M rows; a sorted index paged instead reads every row group a page (~2 s a page there). A filter's index holds row numbers alone. A host refuses a sort its source is too large for (`RowSource::refuse_sort`). Find's count and place are each a whole scan (67 s on a 970 MiB file). Every number: [`docs/DECISIONS.md`](docs/DECISIONS.md), "Table source", 2026-11-26.
- **`DATE 'infinity'` isn't written as `infinity`:** DuckDB stores it as `i32::MAX` days (native DuckDB 1.4.5), so a source that writes a date from its days writes `5881580-07-11`, where DuckDB's own text is `infinity`; the tall table's date forms read that as a date. Whether DuckDB-Wasm's Arrow export carries the stored days unchanged isn't checked in a browser yet.
- **A source with a column named `__seiza_row`, `__seiza_at`, or `__seiza_keep`** (the names the view's SQL gives its own columns) can't be filtered, sorted, or searched: each is refused with the column's name, before anything is sent; its pages still read.
- **Locked (`start_locked`), a query reaches the directory's files and nothing else:** a URL, a file outside it, a `../` path, `COPY` outside it or to a URL, `ATTACH` of a file or URL, `LOAD` of an extension not yet loaded, and every `SET` and `RESET` are refused. Still allowed, since none reaches outside: `ATTACH ':memory:'`, an `ATTACH` or `COPY` inside the directory, `LOAD` of a loaded extension, and `INSTALL` (DuckDB-Wasm fetches at `LOAD`). Checked in Chromium, Firefox, and WebKit by Tycho's `perf/lockdown.ts`.

## Docs

| File | What's in it |
|---|---|
| [`CLAUDE.md`](CLAUDE.md) | Rules, a map of its files, DuckDB-Wasm gotchas. |
| [`docs/DECISIONS.md`](docs/DECISIONS.md) | Why it's built the way it is, by area. |

Its work is planned and measured in the app that drives it; there's no PLAN.md here.
