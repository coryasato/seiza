//! The host: the engine started after the first frame, its events and
//! status published, and its calls exported.
//!
//! **The URL:** `?lock` starts the engine locked (`start_locked`, the
//! directory [`DIRECTORY`]); without it, `start`.
//!
//! **Published,** each name a constant below (the checks read them: grep
//! `engines/duckdb/checks/` before renaming one):
//!
//! - `__duckdbHostLog`: an array, one entry per [`EngineEvent`]
//!   (`{ kind: 'event', name, at }`) and per [`EngineStatus`] set
//!   (`{ kind: 'status', name, message, at }`), in the order heard.
//! - `__duckdbHostStatus`: the last status, `{ name, message }`.
//!
//! **Exported** (wasm-bindgen; the page puts them on `__duckdbHost`): each
//! a call into [`Engine`] or the crate's own functions, answering a promise
//! where the call does. An error rejects with an `Error` named for its
//! [`EngineError`] variant (`Cancelled`, `Engine`, `Decode`, `Stopped`).
//! `hostCall` is `Engine::host_call` of a function of the page's own; the
//! page's `registerHandle` sends the bridge's `registerFile` of a handle
//! through it (`host/web/src/main.ts`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use js_sys::{Array, Object, Promise, Reflect};
use seiza_duckdb::{
    Answer, Engine, EngineError, EngineEvent, EngineStatus, FileSource, HostCallError, Lockdown,
    RequestId,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

const TITLE: &str = "DuckDB: bare host";

/// The lockdown's directory under `?lock`: a file registered as
/// `host/<name>` is read, any other refused.
const DIRECTORY: &str = "host";

const LOG: &str = "__duckdbHostLog";
const STATUS: &str = "__duckdbHostStatus";

thread_local! {
    /// The engine and the app, for the page's calls: set as the window opens.
    static LINK: RefCell<Option<(Engine, AsyncApp)>> = const { RefCell::new(None) };
    /// The queries sent, by the host's own handle: for `cancel`.
    static SENT: RefCell<HashMap<u32, RequestId>> = RefCell::new(HashMap::new());
    /// Answers held unanswered, for `release` to drop.
    static HELD: RefCell<HashMap<u32, Answer>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

fn set(target: &JsValue, key: &str, value: impl Into<JsValue>) {
    // Setting a plain property on a plain object can't fail.
    let _ = Reflect::set(target, &key.into(), &value.into());
}

/// Appends an entry to the log.
fn log(kind: &str, name: &str, message: Option<&str>) {
    let global: JsValue = js_sys::global().into();
    let list = match Reflect::get(&global, &LOG.into()) {
        Ok(list) if Array::is_array(&list) => list.unchecked_into::<Array>(),
        _ => {
            let list = Array::new();
            set(&global, LOG, &list);
            list
        }
    };
    let entry: JsValue = Object::new().into();
    set(&entry, "kind", kind);
    set(&entry, "name", name);
    set(
        &entry,
        "message",
        message.map_or(JsValue::NULL, JsValue::from),
    );
    set(&entry, "at", seiza::marks::now());
    list.push(&entry);
}

fn event_name(event: &EngineEvent) -> &'static str {
    match event {
        EngineEvent::Loading { .. } => "Loading",
        EngineEvent::Ready { .. } => "Ready",
        EngineEvent::Failed { .. } => "Failed",
        EngineEvent::ParquetReady { .. } => "ParquetReady",
        EngineEvent::ParquetFailed { .. } => "ParquetFailed",
        EngineEvent::Locked { .. } => "Locked",
        EngineEvent::LockFailed { .. } => "LockFailed",
    }
}

fn status_parts(status: &EngineStatus) -> (&'static str, Option<String>) {
    match status {
        EngineStatus::Loading => ("loading", None),
        EngineStatus::Ready { .. } => ("ready", None),
        EngineStatus::Failed(message) => ("failed", Some(message.to_string())),
        EngineStatus::Stopped(message) => ("stopped", Some(message.to_string())),
    }
}

fn publish_status(status: &EngineStatus) {
    let (name, message) = status_parts(status);
    log("status", name, message.as_deref());
    let shown: JsValue = Object::new().into();
    set(&shown, "name", name);
    set(
        &shown,
        "message",
        message.map_or(JsValue::NULL, JsValue::from),
    );
    set(&js_sys::global().into(), STATUS, shown);
}

/// The window's one view: the engine's status, in a line.
struct Host {
    _status: Subscription,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        publish_status(cx.global::<EngineStatus>());
        let status = cx.observe_global::<EngineStatus>(|_, cx| {
            publish_status(cx.global::<EngineStatus>());
            cx.notify();
        });
        Self { _status: status }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line: SharedString = match cx.global::<EngineStatus>() {
            EngineStatus::Loading => "Engine loading…".into(),
            EngineStatus::Ready { ready_ms } => format!("Engine ready at {ready_ms:.0} ms").into(),
            EngineStatus::Failed(message) => format!("Engine failed: {message}").into(),
            EngineStatus::Stopped(message) => format!("Engine stopped: {message}").into(),
        };
        let theme = cx.theme();
        div()
            .size_full()
            .p_4()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(line)
    }
}

/// Entry point called by the page once the wasm and the UI font are in.
/// `bridge` is `@seiza/duckdb`'s, which loads nothing until the post-paint
/// callback starts the engine.
#[wasm_bindgen]
pub fn start(ui_font: Vec<u8>, bridge: seiza_duckdb::Bridge) {
    let locked = seiza::url::has_param("lock");
    seiza::Bootstrap::new(TITLE, ui_font)
        .after_first_paint(move |_, cx| {
            let heard = |event: &EngineEvent, _: &mut App| log("event", event_name(event), None);
            if locked {
                seiza_duckdb::start_locked(cx, Lockdown::new(DIRECTORY), heard);
            } else {
                seiza_duckdb::start(cx, heard);
            }
        })
        .run(move |_, cx| {
            seiza_duckdb::init(cx, bridge);
            LINK.set(Some((cx.global::<Engine>().clone(), cx.to_async())));
            cx.new(Host::new).into()
        });
}

fn engine() -> Result<Engine, JsValue> {
    LINK.with_borrow(|link| link.as_ref().map(|(engine, _)| engine.clone()))
        .ok_or_else(|| js_sys::Error::new("the host hasn't started").into())
}

/// An `Error` named for the variant, its message the error's own words, and
/// `readFailure`, [`EngineError::is_read_failure`]'s answer.
fn rejection(error: EngineError) -> JsValue {
    let name = match &error {
        EngineError::Cancelled => "Cancelled",
        EngineError::Engine(_) => "Engine",
        EngineError::Decode(_) => "Decode",
        EngineError::Stopped(_) => "Stopped",
    };
    let rejection = js_sys::Error::new(&error.to_string());
    rejection.set_name(name);
    set(&rejection, "readFailure", error.is_read_failure());
    rejection.into()
}

fn next_handle() -> u32 {
    let handle = NEXT.get();
    NEXT.set(handle.wrapping_add(1));
    handle
}

/// Sends `sql` (`Engine::query`, or `query_background`) and answers
/// `{ handle, answer }`: `handle` is the host's own number for `cancel`,
/// `answer` a promise of `{ fields: [{ name, type }], rows: [[text]] }`,
/// each cell as the Arrow reader's `Value` reads.
#[wasm_bindgen]
pub fn query(sql: String, background: bool) -> Result<JsValue, JsValue> {
    let engine = engine()?;
    let (id, answer) = if background {
        engine.query_background(&sql)
    } else {
        engine.query(&sql)
    };
    let handle = next_handle();
    SENT.with_borrow_mut(|sent| sent.insert(handle, id));
    let answer = future_to_promise(async move {
        let result = answer.await;
        SENT.with_borrow_mut(|sent| sent.remove(&handle));
        let result = result.map_err(rejection)?;
        let fields = Array::new();
        for field in &result.fields {
            let entry: JsValue = Object::new().into();
            set(&entry, "name", field.name.as_str());
            set(&entry, "type", field.data_type.to_string());
            fields.push(&entry);
        }
        let rows = Array::new();
        for row in 0..result.num_rows() {
            let cells = Array::new();
            for column in 0..result.fields.len() {
                let text = result
                    .value(row, column)
                    .map_or("missing".into(), |value| value.to_string());
                cells.push(&text.into());
            }
            rows.push(&cells);
        }
        let answered: JsValue = Object::new().into();
        set(&answered, "fields", fields);
        set(&answered, "rows", rows);
        Ok(answered)
    });
    let sent: JsValue = Object::new().into();
    set(&sent, "handle", handle);
    set(&sent, "answer", answer);
    Ok(sent)
}

/// `Engine::cancel` of a query `query` sent; an unknown or answered handle
/// does nothing.
#[wasm_bindgen]
pub fn cancel(handle: u32) -> Result<(), JsValue> {
    let engine = engine()?;
    if let Some(id) = SENT.with_borrow(|sent| sent.get(&handle).copied()) {
        engine.cancel(id);
    }
    Ok(())
}

/// Sends `sql` and holds its answer, never polled, until `release` drops
/// it: an answer dropped before it's in cancels its query. Kept
/// (`Answer::keep`), the drop cancels nothing.
#[wasm_bindgen]
pub fn hold(sql: String, kept: bool) -> Result<u32, JsValue> {
    let (_, answer) = engine()?.query(&sql);
    let handle = next_handle();
    let answer = if kept { answer.keep() } else { answer };
    HELD.with_borrow_mut(|held| held.insert(handle, answer));
    Ok(handle)
}

/// Drops an answer `hold` kept.
#[wasm_bindgen]
pub fn release(handle: u32) {
    drop(HELD.with_borrow_mut(|held| held.remove(&handle)));
}

/// `Engine::register_file` of a dropped `File`, or of a URL where `source`
/// is a string: `{ name, size }`, the size null where the engine gives none
/// (a URL's).
#[wasm_bindgen]
pub fn register(name: String, source: JsValue) -> Result<Promise, JsValue> {
    let source = match source.as_string() {
        Some(url) => FileSource::Url(url),
        None => FileSource::File(source.dyn_into::<web_sys::File>()?),
    };
    let registered = engine()?.register_file(&name, source);
    Ok(future_to_promise(async move {
        let info = registered.await.map_err(rejection)?;
        let answered: JsValue = Object::new().into();
        set(&answered, "name", info.name);
        set(
            &answered,
            "size",
            info.size.map_or(JsValue::NULL, |size| (size as f64).into()),
        );
        Ok(answered)
    }))
}

/// `Engine::host_call` of `send`, a function of the page's own that answers
/// a promise: what it resolved to, or a rejection. An engine's error
/// (down, stopped, given up) rejects as every call's does, named for its
/// variant; any other rejection is handed back as it was thrown, the very
/// value.
#[wasm_bindgen(js_name = hostCall)]
pub fn host_call(send: js_sys::Function) -> Result<Promise, JsValue> {
    let called = engine()?.host_call(move || match send.call0(&JsValue::NULL) {
        Ok(answer) => Promise::resolve(&answer),
        Err(thrown) => Promise::reject(&thrown),
    });
    Ok(future_to_promise(async move {
        called.await.map_err(|error| match error {
            HostCallError::Engine(error) => rejection(error),
            HostCallError::Rejected(value) => value,
        })
    }))
}

/// `Engine::drop_file`.
#[wasm_bindgen(js_name = dropFile)]
pub fn drop_file(name: String) -> Result<Promise, JsValue> {
    let dropped = engine()?.drop_file(&name);
    Ok(future_to_promise(async move {
        dropped.await.map_err(rejection)?;
        Ok(JsValue::UNDEFINED)
    }))
}

/// `Engine::read_file`: the file's bytes, the page's own.
#[wasm_bindgen(js_name = readFile)]
pub fn read_file(name: String) -> Result<Promise, JsValue> {
    let read = engine()?.read_file(&name);
    Ok(future_to_promise(async move {
        read.await.map(JsValue::from).map_err(rejection)
    }))
}

/// `Engine::load_parquet`.
#[wasm_bindgen(js_name = loadParquet)]
pub fn load_parquet() -> Result<Promise, JsValue> {
    let loaded = engine()?.load_parquet();
    Ok(future_to_promise(async move {
        loaded.await.map_err(rejection)?;
        Ok(JsValue::UNDEFINED)
    }))
}

/// `Engine::stop`.
#[wasm_bindgen]
pub fn stop() -> Result<(), JsValue> {
    engine()?.stop();
    Ok(())
}

/// `Engine::stop_heard`: what the page calls from `createBridge`'s
/// `stopped`, under `?heard`.
#[wasm_bindgen(js_name = stopHeard)]
pub fn stop_heard() -> Result<(), JsValue> {
    engine()?.stop_heard();
    Ok(())
}

/// `Engine::is_down`.
#[wasm_bindgen(js_name = isDown)]
pub fn is_down() -> Result<bool, JsValue> {
    Ok(engine()?.is_down())
}

/// `seiza_duckdb::retry`, on GPUI's next turn: the page calls in outside
/// GPUI's update cycle.
#[wasm_bindgen]
pub fn retry() {
    let Some(cx) = LINK.with_borrow(|link| link.as_ref().map(|(_, cx)| cx.clone())) else {
        return;
    };
    cx.foreground_executor()
        .spawn({
            let cx = cx.clone();
            async move {
                cx.update(seiza_duckdb::retry);
            }
        })
        .detach();
}
