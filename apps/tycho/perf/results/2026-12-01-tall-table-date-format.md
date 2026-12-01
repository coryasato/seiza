# The tall table's date forms (2026-12-01)

tall-table M28 added a date column's form (Year, Quarter, Month, Week, Day, Minute, Second: `TallTableColumn::date`, read from the source's ISO text) to the Cargo feature `format`, which Tycho builds. Tycho sets no form yet, so nothing it draws changes: it adopts the forms for a grouped view's period keys in a milestone of its own (its PLAN's "Waiting on"). The code is in its wasm all the same: a column's form is read at run time, so the optimizer can't strip it.

Its wasm effect, release, wasm-opt with the apps' flags, brotli 11, the crate built alone at M28's parent (`7ae67dd`) and at its part B (`7591a67`), in one worktree with a target of its own, every Rust source touched first, on Apple M1, machine `local`, gpui-kit 0.10.0:

| Before | After | Change |
|---|---|---|
| 11,063,689 bytes after wasm-opt, 3,067.6 KiB brotli | 11,071,140 bytes, 3,071.6 KiB brotli | +7.3 KiB after wasm-opt, +4.0 KiB brotli |

`just tycho check` passes on this build: the wasm 3,073.5 KiB brotli (its gate's own build) against a limit of 3,283.0 (the baseline's 2,854.8 + 15%), no home-directory path. No other check run: no code Tycho runs changed what it does.

The table's own note: [`components/tall-table/perf/results/2026-12-01-m28-c.md`](../../../../components/tall-table/perf/results/2026-12-01-m28-c.md).
