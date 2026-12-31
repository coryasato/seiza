//! Tycho: a local-first data workbench. DuckDB-Wasm queries, GPUI draws.

pub mod catalog;
pub mod chunked;
pub mod command;
pub mod consent;
pub mod csv;
pub mod dataset;
pub mod engine;
pub mod export;
pub mod fetch;
pub mod files;
pub mod filter;
pub mod find;
pub mod frame;
pub mod group;
pub mod group_editor;
pub mod gzip;
pub mod holds;
pub mod instructions;
pub mod jsonl;
pub mod jump;
pub mod limits;
pub mod log;
#[cfg(test)]
#[path = "../../xlsx/src/memory_cap.rs"]
mod memory_cap;
pub mod nested;
pub mod opening;
pub mod opens;
pub mod panel;
pub mod peak;
pub mod preview;
pub mod profile;
pub mod read;
pub mod recovery;
pub mod register_again;
pub mod remote;
pub mod row;
pub mod rows;
#[cfg(target_family = "wasm")]
mod selftest;
pub mod sources;
pub mod summary;
pub mod table;
mod targets;
pub mod task;
pub mod theme;
pub mod totals;
pub mod trust;
pub mod view;
pub mod view_rows;
pub mod views;
mod workbench;
pub mod written;
pub mod xlsx;

pub use workbench::Workbench;

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;

/// The window's and the perf panel's title.
pub const TITLE: &str = "Tycho";

/// Entry point called by the JS host once the wasm and the UI font are in.
/// `bridge` is `@seiza/duckdb`'s bridge; it loads nothing until the first
/// call, which the post-paint callback makes. `sample_url` is the sample's
/// hashed asset ([`dataset::sample`]), fetched only when its row is pressed.
/// `frame` is the page's frame, which [`frame::publish`] keeps up to date;
/// `dark`, the theme the page shows; `remote`, the page was served in its
/// remote state (the Worker's mark), where a file from a URL opens
/// ([`remote::served_remote`]).
#[cfg(target_family = "wasm")]
#[wasm_bindgen]
pub fn start(
    ui_font: Vec<u8>,
    bridge: seiza_duckdb::Bridge,
    calls: sources::Calls,
    sample_url: String,
    frame: frame::Frame,
    dark: bool,
    remote: bool,
) {
    use gpui_kit::AppContext as _;

    remote::set_served_remote(remote);
    frame::set_sink(frame);
    sources::set_calls(calls);
    seiza::Bootstrap::new(TITLE, ui_font)
        .assets(table::icons::Icons)
        .after_first_paint(|_, cx| engine::start(cx))
        .run(move |window, cx| {
            frame::first_theme(dark, cx);
            table::init(cx);
            workbench::init(cx);
            seiza_duckdb::init(cx, bridge);
            cx.set_global(dataset::sample::Url(sample_url.into()));
            cx.new(|cx| Workbench::new(window, cx)).into()
        });
}
