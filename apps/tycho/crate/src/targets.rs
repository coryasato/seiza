//! What Tycho publishes for the Playwright checks: what the workbench
//! shows, while [`measuring`]. What the table shows goes out through
//! `tall-table-bridge` (`crate::table::publish`). The frame's controls are
//! DOM, which the checks press as a visitor does.

/// Whether the page was opened for measuring (`?perf` or `?bench` in the
/// URL). Hooks only the scripts read, like the table's probes and its
/// `tycho:viewport-filled` mark, run only then.
pub fn measuring() -> bool {
    thread_local! {
        static MEASURING: bool =
            seiza::url::has_param("perf") || seiza::url::has_param("bench");
    }
    MEASURING.with(|measuring| *measuring)
}

/// A path held not to happen, met: a console error while [`measuring`],
/// which every browser check fails on, so a check that reaches it says so
/// rather than passing over it. Nothing for a visitor: what the path says
/// on the page is its caller's.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build lands rows on a table")
)]
pub fn unexpected(what: &str) {
    #[cfg(target_family = "wasm")]
    if measuring() {
        console_error(&format!("tycho: not expected: {what}"));
    }
    #[cfg(not(target_family = "wasm"))]
    let _ = what;
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(text: &str);
}

/// Whether the page asked for every visible cell's text (`?cells`, with
/// `?perf` or `?bench`): the table's drawn cells, published to
/// `globalThis.__tychoCells` every frame. Off in the perf runs, which it
/// would slow.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build makes tables")
)]
pub fn probing_cells() -> bool {
    thread_local! {
        static CELLS: bool = measuring() && seiza::url::has_param("cells");
    }
    CELLS.with(|cells| *cells)
}

/// What the workbench shows, for [`publish_workbench`].
#[derive(Debug, Clone, PartialEq)]
pub struct WorkbenchProbe<'a> {
    /// `idle`, `opening`, `open`, or `failed`.
    pub state: &'static str,
    /// The file opening, shown, or failed.
    pub name: Option<&'a str>,
    pub rows: Option<u64>,
    /// Why the open failed.
    pub message: Option<&'a str>,
    /// The inline line about the last file choice (e.g. not a Parquet file).
    pub notice: Option<&'a str>,
    /// A CSV's load: `loading`, `done`, or `stopped`; null for Parquet.
    pub ingest: Option<&'static str>,
    /// A CSV's bytes read so far, and chunks made.
    pub read_bytes: Option<u64>,
    pub chunks: Option<u64>,
    /// What has focus: `table`, `workbench`, or null for none.
    pub focused: Option<&'static str>,
    /// The engine: `loading`, `ready`, `failed`, or `stopped`.
    pub engine: &'static str,
    /// The workbench's line in the frame (`crate::frame::FrameView`'s
    /// `message`), if any.
    pub status: Option<&'a str>,
}

/// Publishes what the workbench shows to `globalThis.__tychoWorkbench`:
/// `{state, name, rows, message, notice, ingest, readBytes, chunks,
/// focused, engine, status}`.
/// Called every render; the
/// caller checks [`measuring`].
pub fn publish_workbench(probe: &WorkbenchProbe<'_>) {
    #[cfg(target_family = "wasm")]
    {
        use js_sys::{Object, Reflect};
        use wasm_bindgen::JsValue;

        let text = |value: Option<&str>| value.map_or(JsValue::NULL, JsValue::from_str);
        let object = Object::new();
        let set = |key: &str, value: JsValue| {
            let _ = Reflect::set(&object, &JsValue::from_str(key), &value);
        };
        set("state", JsValue::from_str(probe.state));
        set("name", text(probe.name));
        set(
            "rows",
            probe
                .rows
                .map_or(JsValue::NULL, |rows| JsValue::from_f64(rows as f64)),
        );
        set("message", text(probe.message));
        set("notice", text(probe.notice));
        let number = |value: Option<u64>| {
            value.map_or(JsValue::NULL, |value| JsValue::from_f64(value as f64))
        };
        set("ingest", text(probe.ingest));
        set("readBytes", number(probe.read_bytes));
        set("chunks", number(probe.chunks));
        set("focused", text(probe.focused));
        set("engine", JsValue::from_str(probe.engine));
        set("status", text(probe.status));
        let _ = Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__tychoWorkbench"),
            &object,
        );
    }
    #[cfg(not(target_family = "wasm"))]
    let _ = probe;
}
