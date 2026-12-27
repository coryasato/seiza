# Research: the engine as a core, and plugins

What the DuckDB engine (`engines/duckdb/`) holds today, piece by piece, and which of it is the core every app builds, which is the core's mechanism run with a host's policy, and which is Tycho's alone; the slot a host hands its plugins through; whether the observatory's builds repeat byte for byte; and the tests the core takes as its own. Read on 2026-12-18, at commit `872bc0f`, for the split planned in Tycho's [`PLAN.md`](../../apps/tycho/PLAN.md). Nothing was moved to write this.

Each item is marked **Decided** (the owner said so, logged in the engine's [`docs/DECISIONS.md`](../../engines/duckdb/docs/DECISIONS.md)), **Proposed**, or **Open**. A usage below is from a search of the source on that commit, never from memory: the GPUI contender's crate (`apps/observatory/contenders/tall-table/gpui/crate/src/`), both contenders' `web/src/` and Vite configs, and the TanStack contender's tests. A contender's levels (`base`, `wide`, `market`, `tail`, `wall`) are builds of one source, so one search covers them; where a use belongs to one level, the row says which.

**The three sorts:**

- **Core:** what a contender uses, or what any consumer of DuckDB-Wasm needs to be correct. It stays in `engines/duckdb/`.
- **Mechanism:** the core's own code, at a point no plugin can reach, run with a value or a callback a host gives. It stays, and adds nothing to a query's or a registration's path when the host gives nothing.
- **Tycho's:** code only Tycho uses. It moves to Tycho's crate or `web/`, as a plugin.

---

## What the contenders use

The whole of it, so every other row can say "neither".

| | GPUI contender | TanStack contender |
|---|---|---|
| `createBridge` | `{ extensionDir, extensionBase }` (`web/src/main.ts`) | the same (`web/src/main.ts`) |
| Bridge calls from JS | none: the bridge is handed to the wasm | `registerFile(name, url)`; on the tail level `registerFile(name, file)` (`data/replay.ts`); `query(sql, request)` with no options; `cancel(request)` (`data/table.ts`) |
| The `Bridge` and `FileInfo` types | | its tests' two fakes spell all six calls and all four of `FileInfo`'s fields (`test/fixtures.test.ts`: `stop`, `dropFile`, `readFile`, and `{ name, size: 0, bytesRead: null, remote: null }`), so a call or a field added to or taken from either type edits that file |
| Rust | `Bridge`, `init`, `start` (its handler ignores every event), `Engine` (`cancel`; on the tail level `register_file`), `FileSource::Url` and, on the tail level, `FileSource::File`, `EngineStatus` (`Ready`, `Failed`, `Stopped`), `RequestId`, `tall_table::{ParquetFile, QueryRows, PageQuery, open_parquet}`, `sql::{ColumnInfo, string_literal}`, `arrow::{Value, TimeUnit}` | |
| Never named | `EngineEvent`, `EngineError`, `retry`, `Engine::{stop, stop_heard, is_down, query_background, register_writable, drop_file, read_file}`, `start_locked`, `Lockdown`, `FileSource::Remote`, `GiveUp`, `RemoteFacts`, `Refusal`, `ReadCounter` (`open_parquet` hands one back and each caller drops it), anything of `view` | in `src/`: `dropFile`, `readFile`, `stop`, a `RemoteSource`, a `StoragePath`, `FileInfo`'s `size`, `remote`, and `bytesRead`, `QueryOptions` (the tests' fakes name the calls and the fields, above, and use none) |

Neither contender reads a registered file's size: the GPUI side never reads `ParquetSummary.bytes` (where `open_parquet` puts it), and the TanStack side awaits `registerFile` for its error alone.

**One script of the observatory's reads Tycho's build.** `apps/observatory/perf/data-read.ts` routes in Tycho's release build and calls its `?bench` bridge (`__tychoBridge.registerFile`, reading `bytesRead`). It measures the data's host, not a contender. Whatever Tycho's `?bench` bridge answers after the split, this script reads it.

## What of Tycho's runs in a contender today

Both contenders' engine chunk holds every worker fragment, the lanes, the probe, and the two policies (each one's marker found in the built chunk: `__seizaWatch`, `__duckdbCountReads`, `__seizaHead`, `__seizaOpenFile`, `__seizaStorageOpen`, `RemoteRefused`, `parked`, `seiza-duckdb-worker`, `queryPollingInterval`). The chunk is 213,676 B raw and 44,545 B brotli on the GPUI side (DuckDB-Wasm's JS is in it) and 44,177 B raw and 12,506 B brotli on the TanStack side. The five fragments' source is 10,339 characters and `lanes.ts` 7,365, before minifying.

It doesn't only ship; it runs, at five points of a contender's reads:

- **Every worker message** passes the listeners of three fragments before DuckDB's own (the read counter's, the 0-byte open's check, the storage's), each testing `event.data`.
- **Every range read** (a synchronous `XMLHttpRequest`) goes through the read counter's `open` and `send` and the remote-size fragment's `open`, `setRequestHeader`, and `send`. On the tail level, every slice of the dropped `File` goes through the counter's `Blob.prototype.slice` and `FileReaderSync` wrappers.
- **Every open of a file** inside DuckDB goes through the 0-byte open's `openFile`: `HEAPF64` swapped for a `Proxy` for the call, each write read back after.
- **Every query** goes through `Lanes.run`: its SQL read by `writesTo`, and its lane tested against every other before each slice.
- **Every registration of a URL** asks three requests of the data's host (`probeRemote`: a ranged `HEAD`, the first 16 bytes, the last 8); and every registration, of a URL or a `File`, makes a shared counter and posts it to the worker.

And once a load: `checkOpens` is awaited before the engine is ready.

---

## The inventory

"Path" is whether the piece runs for a contender on every query (Q), every registration (R), every load (L), or never (–).

### `createBridge`'s options

| Option | Sort | Contenders | Path | Where it goes |
|---|---|---|---|---|
| `extensionDir`, `extensionBase` | Core | both set both | L | stays |
| `stopped` | Mechanism | neither | – | stays: one call in the core's own stop, which no plugin can stand in |
| `sliceMs` | Mechanism | neither | – | stays: one value into `db.open` |
| `loading` | Mechanism | neither | – | stays: one callback into `db.instantiate` |
| `trustedTypes` | Mechanism | neither | – | stays: it is how the core starts its own two scripts (the wrapper's `blob:` worker, DuckDB's `importScripts`); the names stay in `@seiza/duckdb/trusted-types` |
| `watch` | Tycho's | neither | – | Tycho's `web/`: its fragment (`WATCH_SOURCE`), first in Tycho's list, and its page-side half (`watchWorker`: the port posted first, each report passed on) |
| `plugins` (new) | Core | | L | the slot, below |

`stopped`, `sliceMs`, and `loading` are Tycho's alone to set, and each is a line of the core's at a point a plugin has no way to: what the callback does is Tycho's already (`web/src/main.ts`, `trust.ts`). **Decided:** they stay as options. The rule: an option stays in the core only when it is a value or a callback the core passes on at a point no plugin can reach, and costs nothing unset. Rejected: one pass-through of DuckDB-Wasm's own `open` configuration and progress handler, which hands a host more of DuckDB-Wasm's API than it uses; and `trustedTypes` moved to a host through two hooks, which would let a host rewrite the core's import line.

### The bridge's calls, and `Engine`'s (JS)

| Piece | Sort | Contenders | Path | Where it goes |
|---|---|---|---|---|
| `registerFile` of a `File` | Core | both, tail level | R | stays |
| `registerFile` of a URL (its address alone) | Core | both | R | stays, asking the host nothing (below) |
| `query(sql, requestId)` on the pending-query API, a connection each | Core | both | Q | stays |
| `query`'s `background` option | Mechanism | neither | – | stays in the API, since it crosses the bridge; what it means is the scheduler's (the lanes, below) |
| `cancel`, and a canceled query's roll-back (`ROLL_BACK_CANCELED`) | Core | both cancel | Q | stays: any consumer that cancels a write meets the open transaction |
| `stop`, the per-load `AbortController`, every call racing the worker's `error` (`guard`) | Core | neither calls `stop`; every call races | Q | stays: it is the path every stop takes |
| `dropFile`, `readFile` (with its `globFiles` test) | Mechanism | neither | – | **Decided:** they stay. Each is DuckDB's own file-system call behind the bridge, on no query's path, and the TanStack tests' fakes spell them |
| The chunk imported on the first call, retried under `?retry=<n>`; a down engine forgotten at its refusal | Core | both | L | stays |
| `selectBundle`, `RANGE_READS_ONLY`, `useSelfHostedExtensions`, the two marks | Core | both | L | stays |

### A file's source, and what registering answers

| Piece | Sort | Contenders | Path | Where it goes |
|---|---|---|---|---|
| `File` (`BROWSER_FILEREADER`) | Core | both, tail level | R | stays |
| A URL's address | Core | both | R | stays |
| `RemoteSource` (`{ url, waitMs, signal }`), `REMOTE_WAIT_MS`, an open given up dropped again | Tycho's | neither | – | Tycho's `web/`, with the probe |
| `probeRemote` (the three requests, `cache: 'reload'`), `RemoteFacts`, `RemoteRefused` and its kinds | Tycho's | neither names them; **the probe runs at each contender's open** | R | Tycho's `web/`: it probes, then registers the address with the core |
| `StoragePath` (`{ storage }`), `openInWorker`, the close messages, the opens a stop ends | Tycho's | neither | – | Tycho's `web/`, with its fragment |
| A handle DuckDB takes as it is (`BROWSER_FSACCESS`) | Core, with one user | neither | – | the core keeps this one source, a line that passes what it's given to DuckDB: the storage plugin's token rides in as the handle, and its fragment swaps it in the worker. It isn't a mechanism by the sort above (it is a branch of `registerFile`, not a value passed on), and it is the one piece of the core only a plugin uses: a plugin can't register a handle without it, short of being handed DuckDB-Wasm's database object. A real `FileSystemFileHandle` given to it is posted to the worker, which Safari refuses (the engine's decision of 2026-12-10): the engine's `README.md` says so with the source |
| `FileInfo.name`, `.size` | Core | neither reads `size` | R | stays; a URL's `size` is null (the core asks its host nothing) |
| `FileInfo.remote`, `.bytesRead` | Tycho's | neither reads them; the TanStack tests' fakes spell them | R | gone from the core's answer: Tycho's own calls answer them, and the two fakes lose the two fields |

**Decided: the core asks a URL's host nothing.** The contenders use no size and no facts, and DuckDB sizes the file itself at its first open (its own ranged `HEAD`). So `registerFile(name, url)` in the core is `registerFileURL` alone, and a host that can't be read by range fails at the first query, in DuckDB's words. **This changes what a contender sends:** three fewer requests at each open, on both sides alike. It is part of the one re-measure the observatory already owes after the split. Rejected: one ranged `HEAD` in the core (a size nobody reads), and the probe kept whole in the core, where every change Tycho makes to how it reads a stranger's host stays a change to both contenders.

**What leaves the core with the probe:** its cure for Chromium's cached compressed body (every request sent with `cache: 'reload'`). The core then has no answer to it: a host that fetches a URL whole from a server that compresses it, and then registers that address, reads a short size and a 416, and the engine's gotcha says so and points to Tycho's probe. The observatory can't meet it: its data goes out with no `Content-Encoding` and `no-cache, no-transform` on both servers, and the tail level's whole fetch caches the file at its true length. This decision replaces the engine's of 2026-12-10 ("`registerFile` reads a file on any origin, and asks of its host what the worker will", and "`FileInfo.size` is always a number") for the core; they are archived when it's built.

### The worker's wrapper

As `startWorker` assembles it today, in order.

| Part | Sort | Contenders | Path | Page-side half | Where it goes |
|---|---|---|---|---|---|
| The `unhandledrejection` line | Core | both | L | the `error` listener | stays, first |
| `WATCH_SOURCE` (only with `watch`) | Tycho's | neither | – | `watchWorker`: its port is the page's first message | Tycho's, first in its list |
| `COUNT_READS_SOURCE` | Tycho's | installed in both, read by neither | Q, R | `readCounter`, `fileKey`: a counter posted at each registration | Tycho's |
| `REMOTE_SIZE_SOURCE` | Tycho's | installed in both; never answers for the observatory's host (next section) | Q | `probeRemote`, changed together with it | Tycho's, after the read counter's (it calls the counter's wrappers) |
| `OPEN_FILE_SOURCE` | Tycho's | installed in both; the observatory's data is 22.8 MB, three orders under 2 GiB of heap | Q, L | `checkOpens`, awaited before ready; the worker name (`WITHOUT_PREFIX`) that leaves part of it out for `perf/heap.ts` | Tycho's: the fragment that says it is in place |
| `STORAGE_SOURCE` | Tycho's | installed in both | Q (its listener) | `registerFile`'s storage branch, `openInWorker`, the close messages | Tycho's |
| `importScripts` of DuckDB's script, through the script policy with `trustedTypes` | Core | both | L | `workerScriptUrl` | stays, last |

**Decided: every fragment but the rejection line is Tycho's.** The 0-byte open is a fault of DuckDB-Wasm's, not a need of Tycho's, which is the case for keeping it in the core. It is sorted Tycho's because only a host that holds gigabytes can reach it, it sits on every open a contender makes, and it goes at the DuckDB-Wasm bump that carries the fix. The engine's gotcha stays in the engine's `CLAUDE.md` and points to Tycho's fragment.

**Its guard doesn't separate from its patch.** The owner asked for the guard in the core (a silent empty table is the worst failure, and a guard would cover any app) and the patch in Tycho, if the two separate cleanly. They don't. The guard reads back each value the open wrote, and it knows those values only because the patch's `Proxy` over `HEAPF64` caught each write; the control that leaves the patch out (`without-patch`) keeps the same `Proxy`. A guard with no `Proxy` has two ways to know an open went wrong, and neither is clean: learn the file's true size from DuckDB-Wasm's private file table, or fail every open whose pointer is past 2^31. The second fails the very opens Tycho's patch has just fixed, unless the core knows the plugin is there. So the fragment moves whole.

After the split the core's wrapper is the rejection line, the host's fragments in the host's order, and the import. The two orders the wrapper keeps today (`watch` first; the remote-size fragment after the read counter's) are both inside Tycho's list.

### The other JS modules

| Piece | Sort | Contenders | Path | Where it goes |
|---|---|---|---|---|
| `lanes.ts` (`Lanes`, `writesTo`, `mentions`) and `lanes.test.ts` | Tycho's | neither sends a background query or a write | Q | Tycho's `web/`, behind a scheduler slot that is plain by default (**Decided**; the lanes' own part of the plan builds it; the seam is the one call around `runQuery`) |
| `trusted-types.ts` (the two names) | Core | neither; Tycho's Worker reads it | – | stays |
| `extensions.ts`, `vite.ts` (`duckdb()`), `scripts/extensions.ts`, `duckdb-extensions.json` | Core | the contenders call the script and serve the directory themselves (`contenders/engine.ts`); Tycho uses the plugin | – | stays |

### Rust

| Piece | Sort | GPUI contender | Where it goes |
|---|---|---|---|
| `answer.rs` (`Answer`, `Answered`) | Core | through `QueryRows` and `open_parquet` | stays |
| `arrow.rs` | Core | `Value`, `TimeUnit`, and every page | stays |
| `bridge.rs`: `Bridge`, `init`, `start`, `retry`, `Engine::{new, query, cancel, load_parquet, register_file, is_down}`, `RequestId`, `FileSource::{File, Url}`, `FileInfo::{name, size}`, the stop's watch (`watch`, `check_stopped`), the marks, `WARM_UP_SQL` | Core | all but `retry` and `is_down` | stays |
| `Engine::{stop, stop_heard}`, `EngineStatus`, `EngineEvent`, `EngineError::{Engine, Cancelled, Stopped, Decode}`, `is_read_failure` | Core | the status alone | stays: the stop's one path |
| `Engine::query_background` | Mechanism | no | stays, with the bridge's option |
| `start_locked`, `Lockdown`, `Engine::lock`, `locked_steps`, the `Locked` and `LockFailed` events | Mechanism | no; it links (`run` holds both paths) and never runs | stays. **Confirmed:** it is sequenced inside the start, between the Parquet load and `Ready`, and `start`'s path sends what it sent |
| `Engine::{drop_file, read_file}` | Mechanism | no | stays, with the bridge's calls |
| `FileSource::Remote`, `Remote`, `GiveUp`, `RemoteFacts`, `FileInfo::remote`, `Refusal`, `EngineError::Remote`, the `RemoteRefused` branch of `engine_error` | Tycho's | no; `register_file`'s arm and the error's branch link | Tycho's crate, with its remote module |
| `ReadCounter`, `FileInfo::bytes_read`, `Atomics.load` | Tycho's | handed back and dropped | Tycho's crate |
| `Engine::register_writable` | Tycho's | no | Tycho's crate, with its export |
| `sql.rs`: `ColumnInfo`, `string_literal`, `column`, `text`, `count` | Core | the first two; `tall_table.rs` the rest | stays |
| `sql.rs`: `quote_identifier`, `same_name`, `name_starts`, `keep_case`, `union_all`, `added`, `MEMORY_SQL` | Core, for plugins | no; nothing a contender calls reaches them, so its build should hold none (read by hash when the view moves) | stays: each holds a DuckDB-Wasm gotcha's answer, and Tycho and the view use them |
| `tall_table.rs` (`PageQuery`, `QueryRows`, `ParquetFile`, `ParquetSummary`, `summary_queries`, `open_parquet`, `read_parquet_summary`, the SQL fixture test) | Core | yes | stays; `open_parquet`'s second value (the counter today, which both of the contender's callers drop) becomes the registration's plain answer or goes, said when the counter moves |
| `view.rs`, and the `sort` and `find` features | Tycho's | compiled in (it is under `tall-table`), nothing of it named | Tycho's crate, whole, with its 34 tests |

`view.rs` leans on nothing private: `crate::arrow::{QueryResult, Value}`, seven of `sql`'s helpers, `tall_table::{PageQuery, ParquetFile}`, `Answer`, `EngineError`, and, for `Runner`, `Engine::{query, query_background, cancel}` and `RequestId`. Moved, its `impl RowSource for ParquetFile` and `impl Runner for Engine` are a local trait on a foreign type, which Rust allows.

---

## The observatory's data host and DuckDB's ranged `HEAD`

Asked on 2026-12-18 of both local servers, with `curl`: `HEAD /observatory/data/asteroids.parquet` with `Range: bytes=0-`, and a `GET` of `bytes=0-0`.

| Server | Ranged `HEAD` | `GET bytes=0-0` |
|---|---|---|
| The contender's preview (`contenders/data.ts`) | 206, `Content-Length: 22812292`, `Content-Range: bytes 0-22812291/22812292` | 206, `Content-Range: bytes 0-0/22812292` |
| The Worker under `wrangler dev` (`worker/src/index.ts`, with `DATA_FILES` from the staged build) | 206, `Content-Length: 22812292`, the same `Content-Range` | 206, the same |

The file is 22,812,292 bytes on disk. `nasa-http-jul95.parquet` answered the same way on the Worker (9,719,404). **A 206 with a length on both: the remote-size fragment never answers for the observatory, and is Tycho's.** Production wasn't asked; its Worker is the code `wrangler dev` ran, and `just observatory worker-check` holds the ranged `HEAD`'s 206 there (it reads its `Content-Range`, not its `Content-Length`: the observatory's catch-up adds that line).

---

## The slot

**Decided.** One option of `createBridge`, and one method of the Rust `Engine`.

### In JS

```ts
/** A host's plugin: code of the host's own that runs with DuckDB's worker. */
export interface EnginePlugin {
  /** Named in the error when it fails. */
  name: string;
  /** Plain JS, run in the worker's wrapper before DuckDB's script, in a
   *  block of its own, in the list's order. */
  fragment?: string;
  /** Called on the page for each new worker, once it's made and before
   *  DuckDB's first message to it. */
  attach?(worker: PluginWorker): PluginLife | void;
}
/** All a plugin gets of the worker: answers come back on a port it posts. */
export interface PluginWorker {
  postMessage(message: unknown, transfer?: Transferable[]): void;
}
export interface PluginLife {
  /** Awaited once DuckDB is open and before the engine is ready, in the
   *  list's order; rejects with why the fragment isn't in place. */
  inPlace?(): Promise<void>;
  /** The worker stopped, or its load failed: end every wait on it. */
  ended?(): void;
}

createBridge({ plugins: () => import('./engine/plugins.ts').then((m) => m.plugins) });
```

- **How a host hands them over:** `plugins` is a function that answers the list, which the bridge calls at each load (its first call, and a retry's), beside its own chunk's import, and awaits before it makes the worker: the wrapper needs every fragment, and `attach` runs before DuckDB's first message. So the fragments' source and their page-side halves are a chunk of the host's that loads after the first frame, as the engine's does (root rule 2; Tycho's smoke check fails a request before first paint). A list imported statically would put the fragments' text in the entry.
- **Order:** the wrapper is the core's rejection line, each plugin's fragment in the list's order, then the import. The core knows no more of order than that. `attach` and `inPlace` run in the same order.
- **A plugin's life is a worker's.** `attach` runs again for each new worker (a retry after a failed load, a restart after a stop), and what it answers belongs to that worker: its pending waits end at `ended`, which the core calls where it ends the storage opens today (`stop`) and when a load fails. A plugin's module is the host's chunk, so it isn't imported again when a retry imports the engine's chunk under `?retry=<n>`: what it keeps across workers, it keeps in its module. The Trusted Types policies stay the core's, on the global.
- **A fragment that throws as it installs** throws at the wrapper's top level before DuckDB's script: the worker's `error` fires before the engine is ready, and the load rejects as any failed load does. The core wraps each fragment so the message carries the plugin's name. **One that says it isn't in place** (`inPlace` rejects, or a host's own wait on it runs out) fails the load the same way, and the worker is terminated. Either way the engine is `Failed` with the plugin's name and its words, never `Ready`: the host is told as it is of any failed load (`EngineEvent::Failed`, `EngineStatus::Failed`), and its Retry starts a new worker.
- **A loader that rejects** (the host's chunk didn't arrive) fails the load too. Importing it again under a new address, as the bridge does for its own chunk, is the host's loader's to do. So does **a list that isn't one** (a fragment that isn't a string, two plugins of one name), checked before the worker is made, and **an `attach` that throws**, with its plugin's name.
- **A fragment that doesn't parse** stops the whole wrapper, which is one classic script: the worker's `error` fails the load, in the browser's words and with no plugin's name, since nothing ran to say which. The core can't parse each alone first (a strict policy forbids evaluating text). A host's fragments are its own source, checked by its own build and checks.
- **A plugin's function never starts an engine.** It posts to the worker of its last `attach`, and `ended` takes that worker away: called with none, it rejects as the engine's own calls do while it's down. Without this, a call made between a stop and the retry would post to a dead worker and then have the bridge start a new engine unseen. Rust's `host_call` refuses first; this covers a call made from JS (`?bench`'s bridge).
- **A scheduler** (the lanes) is a second, later slot, not a plugin of this shape: it wraps each query, where a plugin of this shape never sees one. *(Built otherwise: as `schedule` on a plugin's life, one worker's as a scheduler is; `engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-18, "The scheduler as built".)*

### What a plugin does with a call

A fragment's page-side half is of two kinds. One belongs to the worker (the watch's port, the 0-byte open's check): `attach` and `inPlace` carry it. The other belongs to a call: a counter posted before a registration, a file opened in the worker before DuckDB registers it, a host probed before its address is registered. None of those needs a hook in the core:

- The plugin holds the worker it was attached to, and the host holds the bridge. So Tycho's `web/` has functions of its own that post what they need and then call the core's `registerFile`: `openRemote` (probe, count, register the address, drop it again if the open was given up), `openFile` (count, register the `File`), `registerWritable` (open in the worker, register the token as a handle, close).
- The worker takes messages in order, so a counter posted before the core's call is in place before DuckDB's register message, as it is today.
- Tycho's `?bench` bridge (`__tychoBridge`) is those functions behind the six calls' names, so every check that calls `registerFile` with a storage path or reads `bytesRead` reads what it read (Tycho's, and the observatory's `data-read.ts`).

### In Rust

One new public method, so a host's own call into its JS is held to the engine's rules:

```rust
/// A host's own call that reaches DuckDB's worker: refused while the engine
/// is down, and watched for a stop as every bridge call is.
pub fn host_call(&self, send: impl FnOnce() -> Promise)
    -> impl Future<Output = Result<JsValue, HostCallError>> + 'static;

pub enum HostCallError {
    /// Down, stopped, or canceled: the engine's own.
    Engine(EngineError),
    /// Any other rejection, for the host to read (its name, its fields).
    Rejected(JsValue),
}
```

**Decided:** Tycho's crate imports its `web/`'s functions itself (as it imports the page's calls today) and sends them through `host_call`; `Refusal` is read from `Rejected` in Tycho's remote module. Rejected: leaving `FileSource::Remote`, `RemoteFacts`, `Refusal`, `ReadCounter`, and `register_writable` in the core as the bridge's wire types, with Tycho's JS wrapping the bridge object Rust is given. That is less to move, but every later change to a refusal's kinds or a remote's facts stays a change to the contender's wasm.

### The calls only Tycho makes, against "keep the bridge narrow"

| Call | After |
|---|---|
| `register_writable` | Tycho's, through `host_call` |
| `ReadCounter` | Tycho's: a type of its crate over the counter its own call answers |
| `drop_file`, `read_file` | the core's, unchanged: the bridge stays six calls, and rule 2 keeps its wording but for `registerFile`'s sources |

So the rule holds as written: six calls cross the bridge, and a plugin adds none. A plugin's function is the host's JS, called from the host's Rust; it reaches DuckDB only through the six.

### The core's public API, for a plugin

**A plugin may use:**

- `Engine`: `query`, `query_background`, `cancel`, `is_down`, `register_file`, `drop_file`, `read_file`, `load_parquet`, `host_call`; `FileSource` (a `File`, an address) and `FileInfo` (its name and size).
- `Answer` (`new`, `uncancelable`, `keep`), `Answered`, `RequestId`, `EngineError` and `is_read_failure`, `EngineStatus` (read as a global).
- `arrow`: `QueryResult`, `Value`, `TimeUnit`, `decode`, `DecodeError`.
- `sql`: all of it.
- `tall_table`: `PageQuery`, `QueryRows`, `ParquetFile`, `ParquetSummary`, `summary_queries`, `read_parquet_summary`, `ColumnInfo::tall_table_column`.
- In JS: `EnginePlugin`, `PluginWorker`, `PluginLife`, and the `Bridge` it was given.

**Public, and not for a plugin** (the host's own start, once):

- `Bridge` as a type to construct, `init`, `start`, `start_locked`, `retry`, `Lockdown`, `Engine::new`, `Engine::stop`, `Engine::stop_heard`, `EngineEvent`.
- `ENGINE_START_MARK`, `ENGINE_READY_MARK`, `WARM_UP_SQL`: the core's own, read by a host's scripts.
- `tall_table::open_parquet`: a host's open; a plugin that looks at a registration's answer first uses `read_parquet_summary`.

The view's move makes nothing public: every item it uses is in the first list already. What the core then owes a plugin is that list kept stable: a change to one of its items is a change to the core, shown by the byte check and planned as one.

---

## Builds repeat

Each contender's base level, release, built three times from `872bc0f` on 2026-12-18 (Apple M1, macOS 26.6.2, machine `local`): in the repo as it stood; again after `cargo clean -p tall-table-gpui -p seiza-duckdb -p seiza-tall-table -p seiza --release --target wasm32-unknown-unknown`; and in a new worktree at another path, with its own `node_modules` (`npm ci`), its own `target/` (every crate compiled from nothing), and the extensions fetched again. Every file of each `dist` hashed with SHA-256.

| | Files | Second build here | Worktree |
|---|---|---|---|
| GPUI contender's `dist` | 12 | identical | identical |
| TanStack contender's `dist` | 15 | identical | identical |
| Cargo's wasm, the wasm after `wasm-opt`, wasm-bindgen's JS | 3 | identical | identical |

So the wasm, the engine's chunk, the entry and every other chunk, the HTML, DuckDB's four bundles, and the two extension builds repeat, across checkouts and paths. **Nothing differs, so nothing is named.** The byte check can compare whole files by hash, with no file left out and no tolerance.

Two limits the check's design keeps in view:

- **It repeats on one machine and one toolchain.** A recorded list is good for the pins it was made under: the nightly, `wasm-bindgen`, `wasm-opt`, Vite, and npm's lockfile. A bump of any is a change the check names on every file it touches, and its list is recorded again with the bump.
- **Two commits differ wherever a panic site's line number moves** (`build-paths.md`). An edit to a core file a contender links that adds or removes a line above a panic site changes the wasm with no change in behavior. The check can't tell that from a real change, and shouldn't try: it names the wasm, and the reader says "lines moved" in the drift line. The split's own proof uses the other direction, which is exact: an edit outside the core leaves every file identical.

---

## The core's gate

**Decided** (the shape; the host's part of the plan fixes each case). Every check of Tycho's loads its page, and the page starts the engine after its first frame, so every browser recipe of its justfile starts the engine. Each, by what it holds:

| Recipe | Holds | After the split |
|---|---|---|
| `engine` | **The core's:** the self-test (SELECT 42, every type the table shows, a cancel), the engine's chunk refused and Retry, a worker stopped, `Engine::stop` asked twice and while it loads. The page's: the status bar's words, the file recovered, the lock reported again | the core's half is written again in the core's host; Tycho keeps the check, for the page's half |
| `lockdown` | **The mechanism:** what a locked engine refuses, the read-back, a failed `LOAD` and its Retry, `dropFile` and `readFile`. A plugin's: a storage's file by its path, a remote file. The page's: nothing sent before the lock but Tycho's own statements | stays Tycho's: Tycho is the lockdown's one caller, and its list of refusals is its own. The core's host takes one small case (a lockdown of its own directory: locked, read back, a read outside refused, `Ready` after) and `dropFile` and `readFile` on DuckDB's own file system |
| `heap` | A plugin's: the 0-byte open's fragment and its controls | Tycho's, with the fragment |
| `recovery` | The page's (the recovery's machine) over the core's stop; its wedge, the lanes' | Tycho's |
| `remote-hosts`, `remote-cost`, `remote` | A plugin's: the probe, the remote-size fragment, the read counter; the page's | Tycho's |
| `export-routes`, `export` | A plugin's: the storage fragment; the mechanism's `readFile`; the page's | Tycho's |
| `policy`, `trust` | A plugin's: the watch; the mechanism's `trustedTypes` and `loading`; the page's | Tycho's; the core's host adds one start with `trustedTypes` under a policy that requires it |
| `builds`, `interplay` | The lanes': a write never commits over a paused reader, `drop-waits` | Tycho's |
| `smoke` | The page's: the first frame, the load's order | Tycho's |
| `table`, `filter`, `views`, `group`, `sorts`, `sort-rows`, `selection`, `parked`, `profile` | The page's, over the view (the ones that read a filtered, sorted, or grouped view) | Tycho's |
| `command`, `view`, `context`, `read` | The page's | Tycho's |
| `memory`, `sizes`, `peaks`, `groupings`, `pivots`, `totals`, `summary`, `read-options` | By hand, below the app through `?bench`'s bridge: DuckDB's own behavior | Tycho's |

Natively: `lint` runs `lanes.test.ts` (the lanes', moving with them) and Tycho's crate's tests; `cargo test -p seiza-duckdb --all-features` is the engine's own already, and loses the view's 34 tests to Tycho's crate when the view moves.

**What the core's host takes, in Chromium, Firefox, and WebKit:** a start; a dropped `File` and a URL registered and read; a query of every type the Arrow reader reads; a cancel, and a query after it; an answer dropped, its query canceled; the engine's chunk refused, and a retry; a worker stopped (its `error`), `Engine::stop` asked twice at once and while it loads, a retry after each; the lockdown's small case; `dropFile` and `readFile`; a start with `trustedTypes`. Then, with the slot: no plugin, plugins in order, again on a new worker, one that throws, one not in place.

**The host's shape:** the Rust client runs only in a browser and needs a GPUI `App`, so the host is a small wasm, laid out as the tall table's is: `engines/duckdb/host/crate/` (a `cdylib` over `seiza-duckdb` alone, opened through `seiza`'s bootstrap without the panel, drawing one line of status) and `host/web/` (a Vite host with `duckdb()` and the pinned extensions), which publishes what the checks read (the status, each event, a call into `Engine` by name). For the start with `trustedTypes`, the check serves the host's page with a policy of its own that requires Trusted Types and names the engine's two (a header the check's route adds; nothing outside Tycho's Worker serves one today). Its checks are Playwright scripts in `engines/duckdb/checks/`, and `just duckdb check` is the engine's lint (its `tsc`, its native tests, the line that fails if `@seiza/duckdb` imports anything outside itself and DuckDB-Wasm), the host's build, and the checks. Its data is made in the check (a small Parquet file written by native DuckDB, as Tycho's `data-deps` does) or by SQL alone; no app's file is read.

---

## Decisions

The owner's, 2026-12-18, each logged in the engine's [`docs/DECISIONS.md`](../../engines/duckdb/docs/DECISIONS.md) under that date ("Engine and bridge"; the view's under "Table source").

| Question | Decided |
|---|---|
| The slot's shape | `plugins`, a loader of `{ name, fragment, attach }`; not a list passed directly, not source strings with events |
| Where Tycho's Rust wire types live | Tycho's crate, through `Engine::host_call` |
| What the core asks of a URL's host | nothing; the probe and the remote-size fragment are Tycho's |
| The 0-byte open | Tycho's, patch and guard together (they don't separate) |
| The watch, the read counter, the storage open | Tycho's, all three; the core keeps one source for the last, a handle DuckDB takes as it is |
| `stopped`, `sliceMs`, `loading` | stay the core's options |
| `trustedTypes` | stays a core option |
| The lanes, and `background` | Tycho's, behind a scheduler slot; `background` stays in the bridge's API |
| `dropFile`, `readFile` | the six calls stay the bridge's |
| The core's gate | a wasm host in `engines/duckdb/host/`, `just duckdb check` |
| The root's adapter rule | kept, with one clause: what an app builds over the adapter is the app's until a second app needs it |
| A `PLAN.md` for the engine | not yet: at its first core-only change (opened 2026-12-26, for the DuckDB upgrade) |
| The plan's parts | the slot split in two: the plugins that belong to the worker (the watch, the 0-byte open) with the slot, then the ones that belong to a call (the read counter, the remote, the storage) with `host_call` and their Rust |
