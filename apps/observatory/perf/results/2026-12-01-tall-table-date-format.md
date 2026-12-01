# The tall table's date forms (2026-12-01)

tall-table M28 added a date column's form (Year, Quarter, Month, Week, Day, Minute, Second: `TallTableColumn::date`, read from the source's ISO text) to the Cargo feature `format`, which the market, tail, and wall levels build. Neither contender sets a form, and no scenario's column changes, so nothing either side draws changes and the comparison is unchanged (`.claude/rules/comparison-protocol.md`, "The same scope"). The code is in those levels' wasm all the same: a column's form is read at run time, so the optimizer can't strip it. The base and wide levels don't build `format`.

Its wasm effect, release, wasm-opt with the apps' flags, brotli 11, each level's crate (`tall-table-gpui`, the level's feature) built alone at M28's parent (`7ae67dd`) and at its part B (`7591a67`), in one worktree with a target of its own, every Rust source touched first, on Apple M1, machine `local`, gpui-kit 0.10.0:

| Level | Before | After | Change |
|---|---|---|---|
| Market watch | 10,201,790 bytes after wasm-opt, 2,804.2 KiB brotli | 10,208,950 bytes, 2,808.0 KiB brotli | +7.0 KiB after wasm-opt, +3.8 KiB brotli |
| Live tail | 10,204,946 bytes, 2,805.6 KiB brotli | 10,212,419 bytes, 2,807.7 KiB brotli | +7.3 KiB, +2.1 KiB brotli |
| The monitoring wall | 10,216,030 bytes, 2,810.7 KiB brotli | 10,223,457 bytes, 2,812.7 KiB brotli | +7.3 KiB, +2.0 KiB brotli |

`just observatory check` passes on these builds, every level's numbers under their budgets; the three levels with `format`, its cold run (reference, median of 10): market watch TTFP 156.9 ms (limit 195.8), wasm 2,805.0 KiB brotli (limit 3,209.2); live tail 156.7 ms (189.0), 2,805.4 KiB (3,208.7); the monitoring wall 155.2 ms (176.6), 2,811.0 KiB (3,218.6). Each level's checks and the fixtures pass, the cell fixture matching what the contender draws. No scenario re-measured: neither side draws anything new.

The table's own note: [`components/tall-table/perf/results/2026-12-01-m28-c.md`](../../../../components/tall-table/perf/results/2026-12-01-m28-c.md).
