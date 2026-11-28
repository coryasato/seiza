# The tall table's footer row (2026-11-28)

tall-table M27 added the footer row (a row of the host's values under the body, kept in view as the rows scroll), behind the Cargo feature `footer`, off by default. Tycho doesn't build it yet, so nothing it draws or does changes: it adopts the footer for its pivot's totals in a milestone of its own (its PLAN's "Waiting on").

Its wasm effect, release, wasm-opt with the apps' flags, brotli 11, the crate built alone at M27's part A (`391fc85`) and at its part C (`6a4827d`), in one worktree with a target of its own, every Rust source touched first, on Apple M1, machine `local`, gpui-kit 0.10.0:

| Before | After | Change |
|---|---|---|
| 10,789,213 bytes after wasm-opt, 2,987.3 KiB brotli | 10,789,213 bytes, 2,986.2 KiB brotli | none after wasm-opt; brotli −1.1 KiB, its swing |

No `check` or perf run: no code it runs changed.

The table's own note: [`components/tall-table/perf/results/2026-11-28-m27-d.md`](../../../../components/tall-table/perf/results/2026-11-28-m27-d.md).
