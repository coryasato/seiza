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

The engine pins only what every host reads (Parquet). An extension only one host needs is that host's: a pin and a fetch of its own into the same directory, loaded by a `Lockdown::before` step (`LOAD <name>`) so the lock waits for it, a failed load failing the lock with Retry (Tycho's JSON: `apps/tycho/web/duckdb-extensions.json`).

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
- `start_locked(cx, lockdown, on_event)`: `start`, then the `Lockdown` once the Parquet extension has loaded: the host's statements (`Lockdown::before`: what it can't send once locked, each safe to run twice), `allowed_directories` set to its directory, external access off, the configuration locked. `EngineStatus::Ready` waits for it, with `EngineEvent::Locked`; a failed load or step is `EngineStatus::Failed` with `EngineEvent::LockFailed`, and `retry` runs the steps that didn't finish. After the last step the settings are read back (`Lockdown::read_back_sql`, `Lockdown::judge`), on every start: a lock that didn't hold fails the same way, its worker given up, and `retry` locks a new one from the first step. Name every file `Lockdown::path(name)`: a locked engine reads nothing else.
- `retry(cx)`: starts a new engine after `EngineStatus::Failed` or `Stopped`. Calls fail without reaching the bridge until then.
- `Engine::stop()`: stops the worker, loaded, loading, locking, or wedged (a host's restart), and is reported later as any stop is: `EngineStatus::Stopped`, every call in flight failing with `EngineError::Stopped`. Asked again before that, it's still one stop; with no worker to stop (a load that failed, a stop already reported) it does nothing. `Engine::stop_heard()`: the host heard `createBridge`'s `stopped`; one call is sent for the dead worker to refuse, which reports the stop (nothing if it's down already). `Engine::is_down()`: whether calls are refused until `retry`, set as the first call hears a stop, before `EngineStatus` changes: what tells a failure that came with the engine from a query's own.
- `Engine::query(sql)`: sends now; returns its `RequestId` and its `Answer`, a future of the decoded result. `Engine::cancel(id)` stops it, and so does the `Answer` dropped before it's in: a replaced task's query stops in DuckDB rather than running on unheard. A statement that must run however its answer goes (a `DROP`, a `CHECKPOINT`, a cleanup awaited inside a future that may itself be dropped) is sent `.keep()`, which still answers whoever awaits it (`docs/DECISIONS.md`, "Engine and bridge", 2026-12-11). When each query takes the worker is the host's scheduler's ("Plugins", `schedule`); with none, every query runs at once, and a host that writes must give one.
- `Engine::query_background(sql)`: the same, marked as a query that may wait for others, for the host's scheduler to read ("Plugins", `schedule`); with none it runs as any other. Tycho's runs it only while no other query is in flight, so a page read waits for no more than the one slice of it already running. `Runner::query_background` sends one through a view's runner (a test's stand-in runs it as any other).
- `Engine::register_file(name, FileSource::File | Url)`: makes a dropped file or a URL, on any origin, readable from SQL as `name`. Its `FileInfo` carries the name and, for a `File`, its size. A URL is registered by its address alone: the engine asks its host nothing and answers no size (DuckDB sizes the file itself at its first open), so a host that can't be read by range fails at the first query, in DuckDB's words. A host of the engine that wants more of a registration (a URL's host asked first and its refusal told apart, a file's reads counted, a file to write opened in the worker) does it in a call of its own, through `host_call`.
- `Engine::host_call(send)`: a host's own call that reaches DuckDB's worker, where `send` returns the promise of a function in the host's JS (a plugin's: one that posts to the worker its plugin was attached to, then calls the bridge). It is refused while the engine is down, `send` never called, and watched for a stop as every bridge call is: a rejection named `EngineStopped` is reported as one stop (and the bridge asked to stop, so a stop only the host's own wait heard is forgotten there too), an `AbortError` is `EngineError::Cancelled`, and any other rejection comes back whole as `HostCallError::Rejected(JsValue)`, for the host to read. The bridge's own `registerFile` takes a third source from JS, `{ handle }`: a handle DuckDB-Wasm registers as it is, for a query to write (`COPY … TO '<name>' (…, USE_TMP_FILE false)`); a `FileSystemFileHandle` is posted to the worker, which Safari refuses, so a host that must write there passes a token its plugin's fragment swaps for a handle opened in the worker. `Engine::drop_file(name)` un-registers a name: the worker closes its handle, and a file DuckDB wrote to its own file system under it is freed; a name it doesn't hold is no error. `Engine::read_file(name)` hands out, whole, a file a `COPY` wrote to a name nothing was registered as: the page's own `Uint8Array`, never copied into the app's wasm memory. A host drops every name it wrote to, however the write ended (Limits, below).
- `Engine::load_parquet()`: loads the Parquet extension, or joins the load running. Every Parquet query waits for it.
- `EngineError::is_read_failure()`: whether registering the file again under a new name could fix the error; `is_misread()`: whether it's one a damaged file gives too, which no new name fixes.
- `arrow::decode(bytes)`: the Arrow IPC reader, for null, bool, ints, floats, decimal128, utf8, binary, dates, times, timestamps, and intervals, each value written as DuckDB's own cast to text writes it (but for a float, in Rust's shortest text, and a zoned time, which ends in ` UTC`); any other type decodes as a column that shows its type name. A host that shows a nested value (a list, a struct, a map) writes its text in its own SQL over the page's (Tycho's `apps/tycho/crate/src/nested.rs`), so the reader reads text.
- `sql`: `ColumnInfo` (a column's name and DuckDB type), `string_literal`, `quote_identifier`, `keep_case` (a condition as the `CASE` a row is kept by, for a host's own filtered SQL), `union_all` and `added` (a `UNION ALL`, or a sum, of many parts nested as a balanced tree, for a count that grows with a file: a long chain runs out of stack in WebKit), and typed reads of metadata results (`column`, `text`, `count`).

**The `tall-table` feature** makes DuckDB a [`seiza-tall-table`](../../components/tall-table/) source (in the browser; natively there's no engine, so `QueryRows::new` takes only the query and every page fails):

```rust
use seiza_duckdb::tall_table::{ParquetFile, QueryRows};

let summary =
    seiza_duckdb::tall_table::open_parquet(&engine, "file-1.parquet", source, &["my.credit"], |_| {}).await?;
let columns = summary.columns.iter().map(ColumnInfo::tall_table_column).collect();
let state = cx.new(|cx| {
    TallTableState::new(QueryRows::new(engine, ParquetFile::new("file-1.parquet")), columns, summary.rows, Paging::default(), cx)
});
```

- `QueryRows<Q: PageQuery>`: a `TallTableDelegate` that reads each page with `Q::page_sql(rows)` through the engine; a read failure (`EngineError::is_read_failure`) becomes the table's `ReadFailed`. `query_mut()` changes the query (a source that grows, a file registered again).
- `ParquetFile`: the page query for a registered Parquet file, filtered on `file_row_number` (reads only the row groups that hold the page). `set_name` points it at the file registered again.
- `ParquetSummary` and `open_parquet`: register a file and read its columns, row and row-group counts, and the key/value metadata under the keys you ask for, from the footer only. `read_parquet_summary` is its second half alone, for a host that registers the file in a call of its own and reads what that answered before DuckDB reads the file; the Parquet extension must be loaded first (`Engine::load_parquet`).
- `ColumnInfo::tall_table_column()`: the table's `ColumnKind` for a DuckDB type: a list or an array of any type (`DECIMAL(18,3)[]`, `TIMESTAMP[]`) is text.
- `QueryResult` is a `TallTablePage`.

**A view of a source** is Tycho's: `ViewRows`, a source's rows filtered (an index of row numbers), sorted (a sorted copy), and searched, built over this crate's public API (`tall_table`'s `PageQuery` and `ParquetFile`, `Engine`'s queries, `Answer`, the SQL helpers, the Arrow reader), lives in Tycho's crate (`apps/tycho/crate/src/view_rows.rs`), with its tests; what an app builds over the adapter is the app's until a second app needs it (`docs/DECISIONS.md`, "Table source", 2026-12-18). The engine owes it that API kept stable.

**JS (`@seiza/duckdb`):**

- `createBridge({ extensionDir?, extensionBase?, sliceMs?, stopped?, trustedTypes?, loading?, plugins? })`: the six calls (`registerFile`, `query`, `cancel`, `stop`, `dropFile`, `readFile`: each is described on `Bridge`, in `web/src/bridge.ts`); `stop()` stops the worker, loaded or still loading (locking, or wedged: it needn't answer), as its `error` event would, every call in flight and `stop()` itself rejecting with `EngineStopped`, and resolves starting nothing when no engine is held. Its rejection is the stop's report, as any call's is, and the engine is forgotten at it: call it from Rust (`Engine::stop`), never around it. `stopped(message)` is called once when a loaded worker stops, as it happens: a host passes it to `Engine::stop_heard`, so a stop with nothing in flight is heard at once. `query(sql, id, { background })` marks a query as `Engine::query_background` does. `sliceMs` is how long DuckDB runs a query before it answers a poll (DuckDB-Wasm's `queryPollingInterval`, its own when unset): one setting for every query, so a host that runs long queries beside page reads sets a short one (Tycho, 10 ms; `docs/DECISIONS.md`, "Engine and bridge", 2026-11-27). `registerFile` takes a `File` (or a `Blob` cut from one), an address, or `{ handle }`, and answers `{ name, size }`, the size a `File`'s and null otherwise; it asks a URL's host nothing. `extensionDir` is the directory under the host's Vite `base` the extensions load from: one name, no slashes, `duckdb-ext` by default. A host that picks another (`duckdb`) gives `duckdb()` and `extensions.ts <public dir> duckdb` the same name; a name with a slash throws. `extensionBase` is the path that directory sits under (starting and ending in `/`), Vite's `BASE_URL` by default: a host whose builds share one engine path apart from their bases (the observatory's contenders, `/observatory/duckdb/`) names it, and serves the directory there itself. `trustedTypes`, for a host whose page requires Trusted Types for scripts (`require-trusted-types-for 'script'`), passes the engine's two script addresses through two named policies, each taking only the address the engine built: `new Worker` of the wrapper's `blob:` address on the page (made once a page) and `importScripts` of DuckDB's worker script in the wrapper (made once in each worker); the host names both in its `trusted-types` directive, from `@seiza/duckdb/trusted-types`' `TRUSTED_TYPES_POLICIES`. Off by default, and nothing changes in a browser without Trusted Types. `loading(bytes)` is called as DuckDB's wasm arrives, its decoded bytes so far, from DuckDB-Wasm's own instantiation progress (0 as each load starts, then at most every 20 ms while chunks come, none on a quick load; no total, since the one DuckDB-Wasm reads is a compressed answer's length). Both off by default. `plugins` is the slot for a host's own code in DuckDB's worker ("Plugins", below).
- `duckdb({ extensionDir? })` (`/vite`): answers a missing extension under `<base><extensionDir>/` with a 404, not the SPA fallback.
- Marks: `duckdb:engine-start` when DuckDB starts loading, `duckdb:engine-ready` when it's open.
- **Plugins** (`createBridge`'s `plugins`; the types on `EnginePlugin`, in `web/src/engine.ts`): a host's own code that runs with DuckDB's worker, kept in the host. `plugins` is a function that answers a list of `{ name, fragment?, attach? }`, called at each load (the first, and each retry's) as the engine's own chunk arrives, so a host imports its plugins there and their source loads after the first frame: `createBridge({ plugins: () => import('./plugins.ts').then((m) => m.plugins) })`. Each `fragment` is plain JS, run in the worker's wrapper in the list's order, before DuckDB's script. Each `attach(worker)` is called on the page for each new worker (a retry's and a restart's too), before DuckDB's first message to it: what it posts is the worker's first, and it gets `postMessage` alone, so an answer comes back on a port it posts. It may answer `{ inPlace?, ended? }`: `inPlace()` is awaited once DuckDB is open, in the list's order, and the engine isn't ready until each resolves; `ended()` is called once when that worker stops or its load fails, to end every wait on it. **One plugin's life may also answer `schedule(query, run)`,** the worker's scheduler: every query the bridge sends that worker (the warm-up first) is handed to it with its `{ sql, background, signal }`, and `run(between)` runs it, calling `between` before its first slice and between each two, so what a scheduler holds back it holds there; a cancel aborts `signal`, and a query held is the scheduler's to free then; a `between` that rejects ends the query with that rejection, canceled in DuckDB and rolled back. Cancellation and the slices' polling stay the core's. With none, every query runs at once and `background` changes nothing. **A host that writes needs one:** a write's commit beside a reader paused between its slices wedges the worker for good (`CLAUDE.md`, gotchas, "A write's commit can wedge the worker"); Tycho's is its lanes (`apps/tycho/web/src/engine/lanes.ts`). **A plugin that fails, fails the load** (`Failed`, never `Ready`, and a retry starts over): a loader that rejects, a list that isn't one, a fragment or an `attach` that throws, a `schedule` that isn't a function or a second one, and an `inPlace` that rejects, each with the plugin's name where one is known; a fragment that doesn't parse stops the whole wrapper, in the browser's words or none (Firefox and WebKit give no message). With no `plugins`, the worker runs nothing of a host's. `importAgain(() => import('./plugins.ts'))` (`/bridge`) makes a loader's import ask the server again after it failed, as the bridge does for its own chunk: a browser remembers a failed dynamic import.

Nothing in the core needs cross-origin isolation; every seiza host is (COOP/COEP), and a plugin may lean on it (Tycho's read counter is a `SharedArrayBuffer`).

## Features

| Feature | What it adds | Cost (wasm, brotli) | Measured in |
|---|---|---|---|
| *(base)* | The client, its status and events, the Arrow reader, and the SQL helpers | +12.3 KiB when first built, with Tycho's bridge self-test (arrow-rs would have added 127 KiB more) | [Tycho's 2026-09-23 note](../../apps/tycho/perf/results/2026-09-23-m2.md) |
| `tall-table` | A `seiza-tall-table` source: query results as pages, Parquet files read a page at a time, their summary | — | [Tycho's results](../../apps/tycho/perf/results/) |

The JS side loads after first paint and costs no first-paint bytes: the engine chunk (39.1 KiB br; Tycho's plugins are a chunk of their own beside it, 4.4 KiB br), DuckDB's worker (158 KiB), its wasm (5.5 MiB), and the Parquet extension (543 KiB), each at brotli 11.

## Limits

- **A URL's file is read by byte range only, and its host has to allow it.** What a host must answer, on any origin but the page's own: **(1)** `Access-Control-Allow-Origin` (`*` or the page's origin) on every answer, a redirect's own included; **(2)** a 206 to a ranged `GET`, the bytes as they lie (no `Content-Encoding`); **(3)** the file's size, either as a 206 with `Content-Length` to a ranged `HEAD` (`Range: bytes=0-`), or, where its `HEAD` answers anything else or is refused (Hugging Face's `resolve` addresses, a link signed for `GET`), as the ranged `GET`'s `Content-Range`, which the host must then expose (`Access-Control-Expose-Headers`). No browser sends a preflight for these, so a host needn't answer `OPTIONS`. **The core cures only (3)'s first way** (DuckDB-Wasm sizes a file by the ranged `HEAD` alone) and asks the host nothing at `registerFile`: a host that can't be read so fails at the first query, in DuckDB's words. Tycho's plugin asks a host first, tells its refusals apart, and answers DuckDB from the `GET`'s `Content-Range` where the `HEAD` isn't a 206 (`apps/tycho/web/src/engine/remote.ts`; its limits in Tycho's `README.md`). A redirect is followed on every request and never remembered: each read asks both hosts.
- **What a URL's read costs:** an open, the footer and one page's read-ahead (7 to 12 requests; 1.4 to 6.2 MB on files of 1.8 MB to 1 GB); a query, each column it names whole, a request or two a row group and column. **The worker keeps up to 160 MB of what it fetched,** outside what `duckdb_memory()` counts, for its life: DuckDB-Wasm's read-ahead, ten buffers of up to 16 MB shared by every URL's file. What they hold is read again without a request; `dropFile` empties them of a file and gives no memory back. A read in flight can't be taken back ([`CLAUDE.md`](CLAUDE.md), gotchas; measured by Tycho's `perf/remote-cost.ts`).
- **Every page read costs at least ~1.39 MB** over HTTP, and a page query costs up to ~0.4 ms per row group in the worker, whatever the page's size (measured on DuckDB 1.4; less on 2.0) ([`CLAUDE.md`](CLAUDE.md), gotchas).
- **One query runs at a time;** pending ones share the worker round-robin, and a started read can't be cancelled.
- **A file a query writes is written in place only with `USE_TMP_FILE false`.** Without it a `COPY` to a registered handle goes through a temp file in the worker's heap. A file to write is a handle of the origin's private file system, registered as it is (`{ handle }`): a file the visitor picked has none that DuckDB can write ("Access Handles may only be created on temporary file systems", read by hand in Chrome below the bridge); copy to it from storage. Safari won't post a handle to a worker ([`CLAUDE.md`](CLAUDE.md), gotchas), so a host that writes there opens the file in the worker by a plugin of its own (Tycho's `apps/tycho/web/src/engine/storage.ts`, by the file's path). The worker holds a registered file open, exclusively, from `registerFile` until `dropFile`; the host can read its size meanwhile, and nothing else.
- **`readFile` costs the file several times over in the worker's heap** (5 to 8 times by the time it's read out, measured by Tycho to 371 MB), which DuckDB's own memory doesn't count and which is never given back: a host caps what it writes to DuckDB's own file system. It rejects for a name DuckDB doesn't hold. No call reads such a file's size while it's written.
- **Nothing un-registers a file a host is done reading unless the host asks** (`dropFile`), and each Parquet file's parsed footer stays in memory either way (~2.2 MiB per open of a 1,378-group file; [Tycho's measurement](../../apps/tycho/perf/results/2026-10-08-m7-footers.json)).
- **A browser needs WebAssembly exception handling** (Chrome 95, Firefox 100, Safari 15.2): there's no bundle without it, so in an older one the engine is `Failed`, its message "This browser can't run DuckDB: it has no WebAssembly exception handling", and a retry says the same.
- **A query that doesn't fit DuckDB's memory limit, 3.1 GiB, is refused as out of memory:** nothing spills, and DuckDB keeps nothing in the origin's private file system (`db.open`'s `spill` and `opfs`, both off: `docs/DECISIONS.md`, "Engine and bridge", 2026-12-27). A host may turn the spill on in its lockdown, before the lock: `SET GLOBAL temp_directory = 'js_buffer://tmp'` and a cap in `max_temp_directory_size`. DuckDB then writes the blocks that don't fit to buffers of its worker, outside the wasm heap and in the tab's memory all the same, `MEMORY_SQL` doesn't count them (`duckdb_memory()`'s `temporary_storage_bytes`), and a locked query may write under `js_buffer://tmp` too. Tycho does (`apps/tycho/crate/src/engine.rs`).
- **An infinite date or time is written as DuckDB's word** (`infinity`, `-infinity`) in a cell's text; its `Value` holds what DuckDB stores, `i32::MAX` days or `i64::MAX` of its unit and their negatives, which a host that computes with the days must set apart.
- **Locked (`start_locked`), a query reaches the directory's files and nothing else:** a URL, a file outside it, a `../` path, `COPY` outside it or to a URL, `ATTACH` of a file or URL, `LOAD` of an extension not yet loaded, and every `SET` and `RESET` are refused. Still allowed, since none reaches outside: `ATTACH ':memory:'`, an `ATTACH` or `COPY` inside the directory, `LOAD` of a loaded extension, and `INSTALL` (DuckDB-Wasm fetches at `LOAD`). Checked in Chromium, Firefox, and WebKit by Tycho's `perf/lockdown.ts`.

## Docs

| File | What's in it |
|---|---|
| [`CLAUDE.md`](CLAUDE.md) | Rules, a map of its files, DuckDB-Wasm gotchas. |
| [`docs/DECISIONS.md`](docs/DECISIONS.md) | Why it's built the way it is, by area. |

What's next for it is in [`PLAN.md`](PLAN.md); each app measures a change to it against its own budgets.
