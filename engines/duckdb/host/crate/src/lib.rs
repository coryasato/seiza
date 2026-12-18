//! The engine's bare host: `seiza-duckdb` alone in a window that draws one
//! line of status, where the engine's own browser checks run
//! (`engines/duckdb/checks/`). Never deployed.
//!
//! It knows no app and tests no app: it starts the engine after the first
//! frame, publishes what the engine reports, and takes each call into
//! [`seiza_duckdb::Engine`] by name from the page. What it reads from the
//! URL, and what it publishes, is in `host.rs`.

#[cfg(target_family = "wasm")]
mod host;
