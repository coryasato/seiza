# The tall table's footer row (2026-11-28)

tall-table M27 added the footer row (a row of the host's values under the body, kept in view as the rows scroll), behind the Cargo feature `footer`, off by default. The GPUI contender builds no feature the DOM contender lacks, and neither has a footer, so the comparison is unchanged (`.claude/rules/comparison-protocol.md`, "The same scope").

Its wasm effect, release, wasm-opt with the apps' flags, brotli 11, the base level's crate (`tall-table-gpui`, with `--features fonts`) built alone at M27's part A (`391fc85`) and at its part C (`6a4827d`), in one worktree with a target of its own, every Rust source touched first, on Apple M1, machine `local`, gpui-kit 0.10.0:

| Before | After | Change |
|---|---|---|
| 10,144,261 bytes after wasm-opt, 2,784.7 KiB brotli | 10,144,261 bytes, 2,784.4 KiB brotli | none after wasm-opt; brotli −0.3 KiB, its swing |

No `check`, scenario, or fixture run: no code it runs changed.

The table's own note: [`components/tall-table/perf/results/2026-11-28-m27-d.md`](../../../../components/tall-table/perf/results/2026-11-28-m27-d.md).
