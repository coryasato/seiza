---
paths:
  - "Cargo.toml"
  - "Cargo.lock"
  - "rust-toolchain.toml"
  - "**/justfile"
  - "engines/duckdb/web/package.json"
---

# Toolchain, pins, and the release profile

These add to the root `CLAUDE.md`'s "Stack and pins".

- **The pin covers the whole gpui family through `Cargo.lock`.** `=0.9.1` on `gpui-kit` alone lets its caret deps float (`gpui-component`, `gpui-base`, `gpui-pre-*`). `Cargo.lock` is committed and was seeded from gpui-kit 0.9.1's published lock. To bump, copy the new release's `Cargo.lock` from the registry source, then `cargo fetch`, and pin back any of the workspace's own dependencies that resolved to a newer version than before (`cargo update -p <crate> --precise <old>`). `--precise` applies to the first `-p` only, so pin a family (`arrow`'s crates) one call per crate, the dependents first (`arrow-cast` before `atoi`, which it requires at the newer version). Don't run a bare `cargo update`. A gpui-kit bump also moves the tall table's `cosmic-text` dev-dependency pin (`components/tall-table/Cargo.toml`) to gpui-pre-wgpu's new locked version: `src/format.rs`'s test shapes IBM Plex Sans with it (`components/tall-table/src/CLAUDE.md`).
- **A gpui-kit bump reads `DataTable` for what's new.** Diff gpui-component's `src/table/` between the old and new release; each new feature gets a row in the tall table's README, "How it differs from `DataTable`" (the same, differs, or not built), and one worth building a candidate in its `PLAN.md`, "Candidates", researched before it's built. Why: `components/tall-table/docs/DECISIONS.md`, "Features", 2026-11-16.
- **A DuckDB-Wasm bump checks for its open fix.** The engine's worker wraps `openFile` for a file opened past 2 GiB of heap (`engines/duckdb/CLAUDE.md`, the gotchas); upstream's main fixes it ("Unsigned pointers in the JS glue", `12139576b`). At a bump, read the new runtime's `openFile`: if it shifts with `>>>`, the wrapper, its self-check, and the check's `--without` control go in the same change, and `just tycho heap` passes without them; if not, the wrapper stays and `just tycho heap` passes with it. A runtime renamed under the wrapper fails the engine's first load in every check, with the reason. The extensions' pins move with it (`engines/duckdb/CLAUDE.md`, rule 6).
- **Toolchain:** dated nightly in `rust-toolchain.toml`, because `gpui-pre-web` pulls in `wasm_thread`, which needs `#![feature]`. `wasm-bindgen-cli` must match the locked `wasm-bindgen` exactly (`cargo install wasm-bindgen-cli --version <locked> --locked`). Also needed: `just`, `wasm-opt` (binaryen), Node.js.
- **Release profile:** Cargo reads `[profile.release]` only from the workspace root `Cargo.toml`, so its settings apply to every app. If an app needs different settings, use `[profile.release.package.<crate>]` and note why in that app's `docs/DECISIONS.md`. Per-package overrides can't set `lto`, `panic`, or `rpath`; those stay workspace-wide. It sets `trim-paths = "object"` (unstable, so `cargo-features = ["trim-paths"]` heads the manifest): the repo is public, and without it every wasm's panic locations name the builder's home directory. Each app's check fails on a home path in its shipped wasm (`shared-web/perf/home-paths.ts`, its control a build with `CARGO_PROFILE_RELEASE_TRIM_PATHS=none`). Why: `docs/DECISIONS.md`, "Toolchain and build".
- **`wasm-opt` needs `--enable-threads`.** `wasm_thread`'s atomics land in the binary even on the single-threaded platform, and wasm-opt refuses to validate without the flag.
