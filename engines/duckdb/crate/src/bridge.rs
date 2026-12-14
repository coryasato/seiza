//! The Rust half of the bridge to DuckDB (`web/src/bridge.ts`).
//!
//! Only six calls cross it: `registerFile`, `query`, `cancel`, `stop`,
//! `dropFile`, and `readFile` (the engine's CLAUDE.md, rule 2). The JS side
//! loads DuckDB on the first call, so the engine starts when [`start`] runs
//! its warm-up query (the host calls it after first paint), and never earlier.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::{App, AsyncApp, Global};
use js_sys::{Promise, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use crate::arrow::{self, Value};
use crate::{Answer, EngineError, EngineEvent, EngineStatus, Lockdown, Refusal};

#[wasm_bindgen]
extern "C" {
    /// `web/src/bridge.ts`'s `Bridge`, created by the host and handed to `start`.
    #[derive(Clone)]
    pub type Bridge;

    #[wasm_bindgen(method, js_name = registerFile)]
    fn register_file(this: &Bridge, name: &str, source: &JsValue) -> Promise;

    #[wasm_bindgen(method)]
    fn query(this: &Bridge, sql: &str, request_id: u32, options: &JsValue) -> Promise;

    #[wasm_bindgen(method)]
    fn cancel(this: &Bridge, request_id: u32);

    #[wasm_bindgen(method, js_name = stop)]
    fn stop_worker(this: &Bridge) -> Promise;

    #[wasm_bindgen(method, js_name = dropFile)]
    fn drop_file(this: &Bridge, name: &str) -> Promise;

    #[wasm_bindgen(method, js_name = readFile)]
    fn read_file(this: &Bridge, name: &str) -> Promise;

    type JsFileInfo;

    #[wasm_bindgen(method, getter)]
    fn name(this: &JsFileInfo) -> String;

    #[wasm_bindgen(method, getter)]
    fn size(this: &JsFileInfo) -> Option<f64>;

    #[wasm_bindgen(method, getter, js_name = bytesRead)]
    fn bytes_read(this: &JsFileInfo) -> Option<js_sys::BigInt64Array>;

    #[wasm_bindgen(method, getter)]
    fn remote(this: &JsFileInfo) -> Option<JsRemoteFacts>;

    type JsRemoteFacts;

    #[wasm_bindgen(method, getter, js_name = lastModified)]
    fn last_modified(this: &JsRemoteFacts) -> Option<String>;

    #[wasm_bindgen(method, getter)]
    fn head(this: &JsRemoteFacts) -> Uint8Array;

    #[wasm_bindgen(method, getter)]
    fn tail(this: &JsRemoteFacts) -> Uint8Array;

    /// `Atomics.load` with a number index. js-sys's `load_bigint` passes the
    /// index as a BigInt, which `Atomics.load` rejects.
    #[wasm_bindgen(js_namespace = Atomics, js_name = load)]
    fn atomics_load(array: &js_sys::BigInt64Array, index: u32) -> JsValue;
}

/// The `performance.mark` the JS side sets when DuckDB starts loading. Must
/// match `ENGINE_START_MARK` in `web/src/engine.ts`.
pub const ENGINE_START_MARK: &str = "duckdb:engine-start";

/// The `performance.mark` the JS side sets once DuckDB is instantiated and
/// open. Must match `ENGINE_READY_MARK` in `web/src/engine.ts`.
pub const ENGINE_READY_MARK: &str = "duckdb:engine-ready";

/// The name of the error every bridge call rejects with once DuckDB's worker
/// has stopped. Must match `ENGINE_STOPPED` in `web/src/engine.ts`.
const ENGINE_STOPPED: &str = "EngineStopped";

/// The name of the error `registerFile` rejects a URL with when its host
/// can't be read by range (`REMOTE_REFUSED` in `web/src/engine.ts`).
const REMOTE_REFUSED: &str = "RemoteRefused";

/// The warm-up query. It starts the engine load, and its answer proves a query
/// makes the whole round trip: bridge, worker, Arrow IPC, decoder.
pub const WARM_UP_SQL: &str = "SELECT 42 AS x";

/// `performance.now()`: ms from `performance.timeOrigin`, the clock every
/// [`EngineEvent`] time is on.
fn now() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map_or(0.0, |performance| performance.now())
}

/// The last `performance.mark` named `name` (the JS side's; a retry sets
/// them again), in ms from `timeOrigin`.
fn mark_time(name: &str) -> Option<f64> {
    let performance = web_sys::window()?.performance()?;
    let entries = performance.get_entries_by_name_with_entry_type(name, "mark");
    let entry = entries.get(entries.length().checked_sub(1)?);
    entry
        .dyn_into::<web_sys::PerformanceEntry>()
        .ok()
        .map(|entry| entry.start_time())
}

/// Identifies one query, so it can be cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RequestId(u32);

/// What to register, to read: a dropped file, or a URL, on any origin
/// (alone, or as a [`Remote`] with a wait and a way to give the open up).
/// A file to write is [`Engine::register_writable`]'s.
#[derive(Clone)]
pub enum FileSource {
    File(web_sys::File),
    Url(String),
    Remote(Remote),
}

/// A URL to read by range (`web/src/engine.ts`, `RemoteSource`).
#[derive(Clone)]
pub struct Remote {
    pub url: String,
    /// How long the host may take to answer what registering asks of it,
    /// in milliseconds, before [`Refusal::TimedOut`]; the engine's own
    /// (30 s) when None.
    pub wait_ms: Option<u32>,
    /// Gives the open up ([`GiveUp::now`]).
    pub give_up: Option<GiveUp>,
}

/// The way to give a URL's open up: `register_file` then answers
/// [`EngineError::Cancelled`] and the name is left unregistered, whenever
/// it lands. For an open replaced by another, or a visitor's Cancel.
#[derive(Clone)]
pub struct GiveUp(web_sys::AbortController);

impl GiveUp {
    /// None only where the browser has no `AbortController` (none Tycho
    /// supports).
    pub fn new() -> Option<Self> {
        web_sys::AbortController::new().ok().map(Self)
    }

    pub fn now(&self) {
        self.0.abort();
    }
}

/// What `registerFile` reports back.
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub name: String,
    /// Bytes. Always given by the bridge as it stands: a `File`'s own, or a
    /// URL's as its host answered (a host that gives none is refused).
    pub size: Option<u64>,
    /// How much of it DuckDB has read, live. None for a CSV chunk.
    pub bytes_read: Option<ReadCounter>,
    /// A URL's facts; None for any other source.
    pub remote: Option<RemoteFacts>,
}

/// What registering a URL read of its file as it asked its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFacts {
    /// The host's `Last-Modified`, as sent; None where it sends none. With
    /// the size, how a host notices a file replaced.
    pub modified: Option<String>,
    /// The file's first bytes (16, or all of a shorter file) and its last
    /// eight: enough to tell what the file is before DuckDB is asked.
    pub head: Vec<u8>,
    pub tail: Vec<u8>,
}

/// The bytes DuckDB has read from one registered file, counted inside its
/// worker as they arrive (`web/src/engine.ts`, `readCounter`): a URL's
/// range responses, or a dropped file's slices. Rides on `registerFile`'s
/// answer, so reading it isn't a bridge call (rule 2).
#[derive(Debug, Clone)]
pub struct ReadCounter {
    counter: js_sys::BigInt64Array,
    /// What earlier registrations of the same file read (see
    /// [`ReadCounter::continuing`]).
    base: u64,
}

impl ReadCounter {
    pub fn get(&self) -> u64 {
        self.base
            + i64::try_from(atomics_load(&self.counter, 0)).map_or(0, |bytes| bytes.max(0) as u64)
    }

    /// This counter, for a file registered again: it counts on from what
    /// `before` (the last registration's, which stops counting) read.
    pub fn continuing(self, before: &ReadCounter) -> Self {
        Self {
            base: before.get(),
            ..self
        }
    }
}

/// A cheap handle to the engine. Installed as a global at startup.
#[derive(Clone)]
pub struct Engine {
    bridge: Bridge,
    next_request: Rc<Cell<u32>>,
    /// The Parquet extension's load: see [`Engine::load_parquet`].
    parquet: Rc<RefCell<ParquetLoad>>,
    /// Counts engine starts: an answer from an engine a retry replaced
    /// can't report the new one stopped.
    generation: Rc<Cell<u32>>,
    /// Where [`EngineEvent`]s and [`EngineStatus`] changes go (set by [`start`]).
    host: Rc<RefCell<Option<Host>>>,
    /// The Parquet prefetch has reported its result. Until then, `run`
    /// reports whichever load finished first; after, a load reports itself.
    /// So every start reports Ready (or Failed) before any Parquet event.
    prefetch_settled: Rc<Cell<bool>>,
    /// The engine failed to load or stopped: calls fail here, without
    /// reaching the bridge, until [`retry`]. The bridge starts a new engine
    /// on its next call, and that must be the retry's, not a stray page read
    /// or a file dropped meanwhile.
    down: Rc<Cell<bool>>,
    /// The host's lockdown, if it asked for one ([`start_locked`]).
    lockdown: Rc<RefCell<Option<Lockdown>>>,
    /// How many of the lockdown's steps this worker has run. A retry after
    /// a failed step runs on from it, on the same worker; a new worker (a
    /// failed load, a stopped one) starts again from none.
    locked_steps: Rc<Cell<usize>>,
}

/// The handler [`start`] was given for [`EngineEvent`]s.
type OnEvent = Rc<dyn Fn(&EngineEvent, &mut App)>;

/// The app, and its handler for [`EngineEvent`]s.
#[derive(Clone)]
struct Host {
    cx: AsyncApp,
    on_event: OnEvent,
}

/// Where loading the Parquet extension is.
#[derive(Default)]
enum ParquetLoad {
    /// Not loaded, and no attempt running (none yet, or the last one failed).
    #[default]
    Idle,
    /// An attempt is running; it resolves when `LOAD parquet` does.
    Loading(Promise),
    /// Loaded, at this time (ms from `timeOrigin`).
    Loaded(f64),
}

impl Global for Engine {}

impl Engine {
    pub fn new(bridge: Bridge) -> Self {
        Self {
            bridge,
            next_request: Rc::new(Cell::new(1)),
            parquet: Rc::default(),
            generation: Rc::default(),
            host: Rc::default(),
            prefetch_settled: Rc::default(),
            down: Rc::default(),
            lockdown: Rc::default(),
            locked_steps: Rc::default(),
        }
    }

    /// Runs `update` in an app update of its own: the engine's futures
    /// don't run inside one.
    fn update_later(&self, update: impl FnOnce(&mut App, &OnEvent) + 'static) {
        let Some(Host { cx, on_event }) = self.host.borrow().clone() else {
            return;
        };
        cx.spawn(async move |cx| {
            cx.update(|cx| update(cx, &on_event));
        })
        .detach();
    }

    /// Tells the host about `event`, in an update of its own.
    fn emit_later(&self, event: EngineEvent) {
        self.update_later(move |cx, on_event| on_event(&event, cx));
    }

    /// Tells the host about `event` now, from inside an app update.
    fn emit(&self, event: EngineEvent, cx: &mut App) {
        let on_event = self
            .host
            .borrow()
            .as_ref()
            .map(|host| host.on_event.clone());
        if let Some(on_event) = on_event {
            on_event(&event, cx);
        }
    }

    /// The error a call gets while the engine is down.
    fn down_error() -> EngineError {
        EngineError::Engine("the engine isn't running; Retry starts it".into())
    }

    /// Notes `result`'s error if it says the engine stopped: the Parquet
    /// extension went with the worker, and the app hears of it once.
    fn check_stopped<T>(
        &self,
        generation: u32,
        result: Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        if let Err(EngineError::Stopped(message)) = &result
            && self.generation.get() == generation
        {
            self.generation.set(generation.wrapping_add(1));
            self.down.set(true);
            *self.parquet.borrow_mut() = ParquetLoad::Idle;
            self.locked_steps.set(0);
            let message = message.clone();
            self.update_later(move |cx, _| cx.set_global(EngineStatus::Stopped(message.into())));
        }
        result
    }

    /// Watches a call's answer for [`EngineError::Stopped`], whether or not
    /// anyone awaits its future: a caller that gave up (an open replaced by
    /// another drops its task) must not leave the engine marked up after
    /// the bridge has forgotten it, or the next call starts a new engine
    /// unseen, without the Parquet extension (code review).
    fn watch(&self, promise: &Promise) {
        let (engine, generation) = (self.clone(), self.generation.get());
        let answer = JsFuture::from(promise.clone());
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(error) = answer.await {
                let _ = engine.check_stopped::<()>(generation, Err(engine_error(error)));
            }
        });
    }

    /// Loads the Parquet extension, or joins the load already running.
    /// Every Parquet query waits for this first, so no query autoloads the
    /// extension. A success is remembered; after a failure, the next call
    /// tries again.
    ///
    /// DuckDB-Wasm 1.32.0 crashes inside its worker ("table index is out of
    /// bounds") when two loads of an extension fail at once, and no worker
    /// error fires, so every later query hangs. Found by testing: with the
    /// extension unreachable, a sample click racing the prefetch hung the
    /// retry in 4 of 8 runs. Only one attempt ever runs at a time here.
    pub fn load_parquet(&self) -> impl Future<Output = Result<(), EngineError>> + 'static {
        // The borrow ends before `start_parquet_load` takes a mutable one.
        let current = match &*self.parquet.borrow() {
            ParquetLoad::Loaded(_) => Some(None),
            ParquetLoad::Loading(attempt) => Some(Some(attempt.clone())),
            ParquetLoad::Idle => None,
        };
        let attempt = current.unwrap_or_else(|| Some(self.start_parquet_load()));
        async move {
            match attempt {
                None => Ok(()),
                Some(attempt) => JsFuture::from(attempt)
                    .await
                    .map(drop)
                    .map_err(engine_error),
            }
        }
    }

    /// Runs the lockdown's steps this worker hasn't run yet, in order,
    /// stopping at the first that fails, then reads the lock back
    /// ([`Lockdown::read_back_sql`]) whether it ran any or not: a step that
    /// answered without taking hold fails the lock.
    ///
    /// A lock that didn't hold gives its worker up, where a failed step
    /// keeps it: whichever setting did take refuses the steps run again
    /// (a locked configuration refuses every `SET`, external access off
    /// refuses `allowed_directories`), so [`retry`] needs a new worker. It's
    /// stopped here without the stop's report, under a generation of its
    /// own: a call still out on it is refused as stopped, and its watch
    /// (`check_stopped`) reports nothing over the lock's failure, which is
    /// the inner `Err`, what it read. The bridge forgets the worker at the
    /// stop's own refusal, so the retry's warm-up starts the next.
    async fn lock(&self, lockdown: &Lockdown) -> Result<Result<(), String>, EngineError> {
        let steps = lockdown.steps();
        while let Some(step) = steps.get(self.locked_steps.get()) {
            self.query(step).1.await?;
            self.locked_steps.set(self.locked_steps.get() + 1);
        }
        let read = self.query(&lockdown.read_back_sql()).1.await?;
        let held = Lockdown::judge(
            read.value(0, 0),
            read.value(0, 1),
            read.value(0, 2),
            read.value(0, 3),
        );
        if let Err(reason) = held {
            self.generation.set(self.generation.get().wrapping_add(1));
            self.down.set(true);
            self.locked_steps.set(0);
            *self.parquet.borrow_mut() = ParquetLoad::Idle;
            // Its refusal is the stop's answer; nothing else hears it.
            let _ = JsFuture::from(self.bridge.stop_worker()).await;
            return Ok(Err(reason));
        }
        Ok(Ok(()))
    }

    /// When the Parquet extension loaded (ms from `timeOrigin`), if it has.
    fn parquet_loaded_at(&self) -> Option<f64> {
        match *self.parquet.borrow() {
            ParquetLoad::Loaded(at) => Some(at),
            _ => None,
        }
    }

    fn start_parquet_load(&self) -> Promise {
        let (_, load) = self.query(LOAD_PARQUET_SQL);
        let engine = self.clone();
        let state = self.parquet.clone();
        let attempt = wasm_bindgen_futures::future_to_promise(async move {
            let result = match load.await {
                Ok(_) => engine.query(PARQUET_METADATA_CACHE_SQL).1.await,
                failed => failed,
            };
            *state.borrow_mut() = match result {
                Ok(_) => {
                    let at = now();
                    // Before the prefetch settles, `run` reports this load.
                    if engine.prefetch_settled.get() {
                        engine.emit_later(EngineEvent::ParquetReady { at });
                    }
                    ParquetLoad::Loaded(at)
                }
                Err(_) => ParquetLoad::Idle,
            };
            result
                .map(|_| JsValue::UNDEFINED)
                .map_err(|error| js_sys::Error::new(&error.to_string()).into())
        });
        // Set before the attempt can finish: it runs on a later microtask.
        *self.parquet.borrow_mut() = ParquetLoad::Loading(attempt.clone());
        attempt
    }

    /// Sends `sql` now and returns its id (for [`Engine::cancel`]) and its
    /// decoded result.
    ///
    /// Dropped before it answers, the answer cancels its query
    /// ([`Answer`]); a statement that must run anyway is sent
    /// [`Answer::keep`].
    pub fn query(&self, sql: &str) -> (RequestId, Answer) {
        self.send(sql, false)
    }

    /// As [`Engine::query`], but run only while no other query is in flight
    /// (`web/src/engine.ts`, `QueryOptions`): a page read then waits for no
    /// more than the one slice of it already running. It can wait as long
    /// as other queries keep coming, so the host says when it's waiting.
    pub fn query_background(&self, sql: &str) -> (RequestId, Answer) {
        self.send(sql, true)
    }

    fn send(&self, sql: &str, background: bool) -> (RequestId, Answer) {
        let id = self.next_request.get();
        self.next_request.set(id.wrapping_add(1));
        let promise = if self.down.get() {
            Promise::reject(&js_sys::Error::new(&Self::down_error().to_string()))
        } else if background {
            let options = js_sys::Object::new();
            // Setting a plain property on a new object can't fail.
            let _ = js_sys::Reflect::set(&options, &"background".into(), &JsValue::TRUE);
            self.bridge.query(sql, id, &options)
        } else {
            self.bridge.query(sql, id, &JsValue::UNDEFINED)
        };
        self.watch(&promise);
        let sent = JsFuture::from(promise);
        let (engine, generation) = (self.clone(), self.generation.get());
        let result = async move {
            let bytes = engine.check_stopped(generation, sent.await.map_err(engine_error))?;
            arrow::decode(Uint8Array::new(&bytes).to_vec()).map_err(EngineError::Decode)
        };
        // Dropped unanswered, it stops its query, on the engine it was sent
        // to (a retry's engine never hears an old one's id).
        let (engine, generation) = (self.clone(), self.generation.get());
        let cancel = move || {
            if engine.generation.get() == generation {
                engine.cancel(RequestId(id));
            }
        };
        (RequestId(id), Answer::new(result, cancel))
    }

    /// Stops a query. Its future resolves to [`EngineError::Cancelled`]
    /// unless it already finished. Unknown or finished ids are ignored.
    pub fn cancel(&self, id: RequestId) {
        self.bridge.cancel(id.0);
    }

    /// Stops DuckDB's worker, healthy, wedged, still loading, or locking
    /// (a host's restart): reported as any stop is, through the one path
    /// ([`EngineStatus::Stopped`], every call in flight failed with
    /// [`EngineError::Stopped`]), later, never in this call. Asked again
    /// before that report, it reports one stop. It reaches a worker this
    /// engine refuses calls to (a lockdown that failed leaves one up) and
    /// stops it too. With no worker to stop (a load that failed, a stop
    /// already reported) it does nothing: [`retry`] starts the next.
    pub fn stop(&self) {
        let stopped = self.bridge.stop_worker();
        self.watch(&stopped);
    }

    /// Whether the engine is down (failed to load, stopped, or locked out
    /// of its lockdown) and refusing calls until [`retry`]: what tells a
    /// caller holding a failure's text that it failed with the engine,
    /// not as a query. It turns as the first call hears the stop, before
    /// [`EngineStatus`] does (that's set in an update of its own).
    pub fn is_down(&self) -> bool {
        self.down.get()
    }

    /// The host heard the worker stop (`createBridge`'s `stopped` option),
    /// maybe with no call in flight to say so: one call is sent, which the
    /// stopped worker refuses, and that refusal reports the stop as any
    /// does. The bridge forgets a stopped engine only at such a refusal,
    /// so nothing can start a new one unseen before the stop is reported.
    /// Down already (the stop reported first), it sends nothing; heard
    /// late, after a retry, the call goes to the new engine and answers.
    pub fn stop_heard(&self) {
        if !self.down.get() {
            // Kept: it's sent for its refusal, which `watch` hears.
            drop(self.send(WARM_UP_SQL, false).1.keep());
        }
    }

    /// Makes `source` readable from SQL as `name`. Files are read lazily,
    /// never copied whole.
    pub fn register_file(
        &self,
        name: &str,
        source: FileSource,
    ) -> impl Future<Output = Result<FileInfo, EngineError>> + 'static {
        let source = match source {
            FileSource::File(file) => JsValue::from(file),
            FileSource::Url(url) => JsValue::from(url),
            FileSource::Remote(remote) => {
                let source = js_sys::Object::new();
                let set = |key: &str, value: JsValue| {
                    let _ = js_sys::Reflect::set(&source, &JsValue::from_str(key), &value);
                };
                set("url", JsValue::from(remote.url));
                if let Some(wait) = remote.wait_ms {
                    set("waitMs", JsValue::from(wait));
                }
                if let Some(give_up) = remote.give_up {
                    set("signal", give_up.0.signal().into());
                }
                source.into()
            }
        };
        let sent = self.call(|bridge| bridge.register_file(name, &source));
        async move {
            let info: JsFileInfo = sent.await?.unchecked_into();
            Ok(FileInfo {
                name: info.name(),
                size: info.size().map(|size| size as u64),
                bytes_read: info
                    .bytes_read()
                    .map(|counter| ReadCounter { counter, base: 0 }),
                remote: info.remote().map(|facts| RemoteFacts {
                    modified: facts.last_modified(),
                    head: facts.head().to_vec(),
                    tail: facts.tail().to_vec(),
                }),
            })
        }
    }

    /// Makes a file of the origin's private file system writable from SQL
    /// as `name` (the bridge's `registerFile`, given `{ storage: path }`):
    /// `path` is the file's from the storage's root (`<dir>/<file>`), one
    /// the host has made, and DuckDB's worker opens it there itself, since
    /// Safari won't post a handle to a worker. A `COPY … TO '<name>' (…,
    /// USE_TMP_FILE false)` then writes it in place, outside DuckDB's
    /// memory; without the option the `COPY` answers and the file stays
    /// empty. The file is the host's, to make and to remove, and it keeps a
    /// handle of its own to read it by. DuckDB's worker holds the file
    /// open, exclusively, from this call until [`Engine::drop_file`]; a path
    /// with an empty, `.`, or `..` part, or with no file there, is refused.
    pub fn register_writable(
        &self,
        name: &str,
        path: &str,
    ) -> impl Future<Output = Result<(), EngineError>> + 'static {
        let source = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&source, &"storage".into(), &path.into());
        let sent = self.call(|bridge| bridge.register_file(name, &source));
        async move { sent.await.map(drop) }
    }

    /// Un-registers `name`: DuckDB's worker closes its handle to a file
    /// registered as it, and a file a `COPY` wrote to DuckDB's own file
    /// system under it is freed. A name DuckDB doesn't hold is no error. A
    /// host drops every name it wrote to, however the write ended; while
    /// the engine is down it fails as any call does, and there is nothing
    /// to drop (the files went with the worker).
    pub fn drop_file(&self, name: &str) -> impl Future<Output = Result<(), EngineError>> + 'static {
        let sent = self.call(|bridge| bridge.drop_file(name));
        async move { sent.await.map(drop) }
    }

    /// A file in DuckDB's own file system, whole: what a `COPY … TO` wrote
    /// to a name nothing was registered as. The bytes stay the page's (a
    /// `Uint8Array`, never copied into this wasm's memory, which wouldn't
    /// give them back): a host hands them on as they are. It costs the
    /// worker's heap several times the file (`web/src/bridge.ts`,
    /// `readFile`), so a host caps what it writes this way, and drops the
    /// name after ([`Engine::drop_file`]).
    pub fn read_file(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<Uint8Array, EngineError>> + 'static {
        let sent = self.call(|bridge| bridge.read_file(name));
        async move { sent.await.map(JsValue::unchecked_into) }
    }

    /// One bridge call, refused here while the engine is down, and watched
    /// for a stop as every call is.
    fn call(
        &self,
        send: impl FnOnce(&Bridge) -> Promise,
    ) -> impl Future<Output = Result<JsValue, EngineError>> + 'static {
        let promise = if self.down.get() {
            Promise::reject(&js_sys::Error::new(&Self::down_error().to_string()))
        } else {
            send(&self.bridge)
        };
        self.watch(&promise);
        let sent = JsFuture::from(promise);
        let (engine, generation) = (self.clone(), self.generation.get());
        async move { engine.check_stopped(generation, sent.await.map_err(engine_error)) }
    }
}

/// Maps a bridge rejection: an `AbortError` means the request was cancelled.
fn engine_error(error: JsValue) -> EngineError {
    match error.dyn_ref::<js_sys::Error>() {
        Some(error) if error.name() == "AbortError" => EngineError::Cancelled,
        Some(error) if error.name() == ENGINE_STOPPED => {
            EngineError::Stopped(error.message().into())
        }
        Some(error) if error.name() == REMOTE_REFUSED => {
            let field = |key: &str| js_sys::Reflect::get(error, &JsValue::from_str(key)).ok();
            let kind = field("kind").and_then(|kind| kind.as_string());
            let status = field("status")
                .and_then(|status| status.as_f64())
                .map(|status| status as u16);
            match Refusal::parse(kind.as_deref().unwrap_or_default(), status) {
                Some(refusal) => EngineError::Remote(refusal),
                None => EngineError::Engine(error.message().into()),
            }
        }
        Some(error) => EngineError::Engine(error.message().into()),
        None => EngineError::Engine(
            error
                .as_string()
                .unwrap_or_else(|| "unknown engine error".into()),
        ),
    }
}

/// Loads the Parquet extension from our origin (`web/src/engine.ts` points
/// DuckDB's extension repository there). [`start`] sends it right after the
/// warm-up, so a sample click with the engine warm doesn't wait for the
/// download; [`Engine::load_parquet`] keeps it to one attempt at a time.
const LOAD_PARQUET_SQL: &str = "LOAD parquet";

/// Keeps each Parquet file's parsed footer, so a file's metadata is parsed
/// once, not by every query. Off by default, and `GLOBAL` because every
/// query has its own connection. On a 1 GB file with 1,378 row groups, each
/// parse costs ~165 ms in the worker: a file's summary queries paid it once each,
/// and every page read once more (`apps/tycho/perf/results/2026-09-27-m5.md`).
/// The cache keeps a footer for the rest of the session: each dropped file
/// registers under a new name, and un-registering one ([`Engine::drop_file`])
/// doesn't free its footer (the engine's CLAUDE.md, gotchas), so no host
/// drops a file it has closed for it. So each opened file costs its parsed
/// footer in the worker (a few MB at 1,378 row groups). Known cost, recorded
/// in `apps/tycho/perf/results/2026-09-27-m5.md`; revisit if a session opens many big files.
const PARQUET_METADATA_CACHE_SQL: &str = "SET GLOBAL parquet_metadata_cache = true";

/// Installs the engine as a global, with [`EngineStatus::Loading`]. Loads
/// nothing: `bridge` (`@seiza/duckdb`'s `createBridge()`) loads DuckDB on its
/// first call, which [`start`] makes.
pub fn init(cx: &mut App, bridge: Bridge) {
    cx.set_global(Engine::new(bridge));
    cx.set_global(EngineStatus::Loading);
}

/// Starts the engine: call it after first paint (DuckDB must never delay
/// it). Runs the warm-up query, which makes the bridge load DuckDB, then
/// sets [`EngineStatus`], then prefetches the Parquet extension. `on_event`
/// hears each step ([`EngineEvent`]), now and after a [`retry`].
pub fn start(cx: &mut App, on_event: impl Fn(&EngineEvent, &mut App) + 'static) {
    start_with(cx, None, on_event);
}

/// [`start`], and then the [`Lockdown`]: once the Parquet extension has
/// loaded, its steps run, and only then is [`EngineStatus::Ready`] set
/// ([`EngineEvent::Locked`]). If the extension doesn't load or a step
/// fails, the engine is [`EngineStatus::Failed`] ([`EngineEvent::LockFailed`])
/// and [`retry`] goes on from there: an engine that stays unlocked is never
/// reported ready.
pub fn start_locked(
    cx: &mut App,
    lockdown: Lockdown,
    on_event: impl Fn(&EngineEvent, &mut App) + 'static,
) {
    start_with(cx, Some(lockdown), on_event);
}

fn start_with(
    cx: &mut App,
    lockdown: Option<Lockdown>,
    on_event: impl Fn(&EngineEvent, &mut App) + 'static,
) {
    let engine = cx.global::<Engine>().clone();
    *engine.lockdown.borrow_mut() = lockdown;
    *engine.host.borrow_mut() = Some(Host {
        cx: cx.to_async(),
        on_event: Rc::new(on_event),
    });
    run(cx);
}

fn run(cx: &mut App) {
    let engine = cx.global::<Engine>().clone();
    let started = now();
    // `check_stopped` moves it on when the worker stops under this start.
    let generation = engine.generation.get();
    engine.emit(EngineEvent::Loading { at: started }, cx);
    cx.spawn(async move |cx| {
        let status = match warm_up(&engine).await {
            Ok(()) => EngineStatus::Ready {
                ready_ms: mark_time(ENGINE_READY_MARK)
                    .filter(|at| *at >= started)
                    .unwrap_or_else(now),
            },
            Err(error) => {
                engine.down.set(true);
                // The bridge forgot this worker: the next one starts unlocked.
                engine.locked_steps.set(0);
                match error {
                    // Stopped while it loaded (`Engine::stop`): a stop, which the
                    // warm-up's own call has reported.
                    EngineError::Stopped(message) => EngineStatus::Stopped(message.into()),
                    error => EngineStatus::Failed(error.to_string().into()),
                }
            }
        };
        let lockdown = engine.lockdown.borrow().clone();
        // The JS side marks when it actually began loading: this attempt's
        // mark, not an earlier one's (a retry can fail before it sets one).
        let started = mark_time(ENGINE_START_MARK)
            .filter(|at| *at >= started)
            .unwrap_or(started);
        cx.update(|cx| {
            let event = match &status {
                EngineStatus::Ready { ready_ms } => EngineEvent::Ready {
                    started_ms: started,
                    ready_ms: *ready_ms,
                },
                _ => EngineEvent::Failed {
                    started_ms: started,
                    at: now(),
                },
            };
            engine.emit(event, cx);
            // Locked, it's ready only once the lockdown is on (below). A
            // stop is the warm-up's to report (`check_stopped`), once: set
            // here too, its late update could land on a quick Retry's load.
            if !matches!(status, EngineStatus::Stopped(_))
                && (lockdown.is_none() || status.is_down())
            {
                cx.set_global(status.clone());
            }
        });
        if !matches!(status, EngineStatus::Ready { .. }) {
            return;
        }
        // A load that an open started can finish before the prefetch's
        // answer comes back, or after it failed: either way it's reported
        // here, after Ready, and loads that finish later report themselves.
        // A retry after a failed lockdown step runs on the same worker, whose
        // extension is still loaded: it's ready as this start is, not when
        // an earlier start loaded it.
        let loaded_before = engine.parquet_loaded_at().is_some();
        let ready_ms = match status {
            EngineStatus::Ready { ready_ms } => ready_ms,
            _ => now(),
        };
        let loaded = engine.load_parquet().await;
        let failed = loaded.is_err().then(now);
        cx.update(|cx| {
            engine.prefetch_settled.set(true);
            if let Some(at) = failed {
                engine.emit(EngineEvent::ParquetFailed { at }, cx);
            }
            if let Some(at) = engine.parquet_loaded_at() {
                let at = if loaded_before { ready_ms } else { at };
                engine.emit(EngineEvent::ParquetReady { at }, cx);
            }
        });
        let Some(lockdown) = lockdown else {
            return;
        };
        let locked = match loaded {
            Ok(()) => engine.lock(&lockdown).await,
            Err(error) => Err(EngineError::Engine(format!(
                "the Parquet extension didn't load ({error})"
            ))),
        };
        cx.update(|cx| match locked {
            // The lock didn't hold, and `lock` gave its worker up under a
            // generation of its own: no stop of it is reported, so the
            // status is this, whatever the generation says.
            Ok(Err(reason)) => {
                engine.emit(EngineEvent::LockFailed { at: now() }, cx);
                cx.set_global(EngineStatus::Failed(
                    format!("couldn't lock the engine down: {reason}").into(),
                ));
            }
            // The worker stopped under it (during the load or a step): the
            // lock failed, and `check_stopped` has set the status.
            _ if engine.generation.get() != generation => {
                engine.emit(EngineEvent::LockFailed { at: now() }, cx);
            }
            Ok(Ok(())) => {
                cx.set_global(status);
                engine.emit(EngineEvent::Locked { at: now() }, cx);
            }
            Err(EngineError::Stopped(_)) => {
                engine.emit(EngineEvent::LockFailed { at: now() }, cx);
            }
            Err(error) => {
                engine.down.set(true);
                engine.emit(EngineEvent::LockFailed { at: now() }, cx);
                cx.set_global(EngineStatus::Failed(
                    format!("couldn't lock the engine down: {error}").into(),
                ));
            }
        });
    })
    .detach();
}

/// Starts the engine again after it failed to load or stopped: the bridge
/// forgot the dead one, so the warm-up starts a new worker. The handler
/// given to [`start`] hears this start too.
pub fn retry(cx: &mut App) {
    if !cx
        .try_global::<EngineStatus>()
        .is_some_and(EngineStatus::is_down)
    {
        return;
    }
    let engine = cx.global::<Engine>();
    engine
        .generation
        .set(engine.generation.get().wrapping_add(1));
    engine.down.set(false);
    engine.prefetch_settled.set(false);
    // A load the old worker made went with it (`check_stopped`, or a load
    // that failed before any). On the same worker, after a lockdown step
    // failed, it's still loaded, and `LOAD` may be refused by then.
    cx.set_global(EngineStatus::Loading);
    run(cx);
}

async fn warm_up(engine: &Engine) -> Result<(), EngineError> {
    let (_, result) = engine.query(WARM_UP_SQL);
    let result = result.await?;
    match result.value(0, 0) {
        Some(Value::Int(42)) => Ok(()),
        other => Err(EngineError::Engine(format!(
            "warm-up query returned {other:?}, expected 42"
        ))),
    }
}
