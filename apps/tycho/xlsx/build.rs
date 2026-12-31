//! The most memory the module may take: a workbook whose zip says less of
//! its strings than they are ends there, in the module's own worker, with
//! DuckDB and the page untouched (`book.rs`, [`crate::book::MOST`]'s note).

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|family| family == "wasm") {
        println!("cargo::rustc-link-arg-cdylib=--max-memory={}", 2_u64 << 30);
    }
}
