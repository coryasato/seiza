# The tall table's paging given with `replace_rows` (2026-12-11)

tall-table M30 added `replace_rows_with(rows, at, paging)` and `paging()` to the table's base: `replace_rows` read from then on at a new `Paging`, and the paging in effect read back. `replace_rows` is now the call with the paging in effect, so Tycho's five calls go through it unchanged; nothing it draws or does changes until M28's G4 gives a filtered view of a remote file its own paging.

Its wasm effect, release, wasm-opt with the apps' flags, brotli 11, the crate built alone at M30's parent (`8f7abfe`) and on M30's tree, each in a worktree with a target of its own, on Apple M1, machine `local`:

| Before | After | Change |
|---|---|---|
| 11,618,684 bytes after wasm-opt, 3,321,684 brotli | 11,619,003 bytes, 3,319,616 brotli | +319 bytes after wasm-opt; −2,068 brotli, the noise of the bytes moving |

No `check` or perf run: 319 bytes, and no code the first paint or a frame runs changed.

The table's own note: [`components/tall-table/perf/results/2026-12-11-m30-b.md`](../../../../components/tall-table/perf/results/2026-12-11-m30-b.md).
