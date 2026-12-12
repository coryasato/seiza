# The tall table's paging given with `replace_rows` (2026-12-11)

tall-table M30 added `replace_rows_with(rows, at, paging)` and `paging()` to the table's base. No level calls `replace_rows`, and the default paging (the controlled variable both contenders match) is unchanged, so the fixtures are as they were; `paging.json` gained a scenario for the call, which the TanStack contender's test names among the skipped replace scenarios (`just observatory fixtures`: 145 passed).

The GPUI contender's wasm effect at each level, release, wasm-opt with the apps' flags, brotli 11, the crate built alone at M30's parent (`8f7abfe`) and on M30's tree, each in a worktree with a target of its own, on Apple M1, machine `local` (bytes):

| Level | Before (after wasm-opt; brotli) | After | Change |
|---|---|---|---|
| base | 10,145,319; 2,852,657 | 10,145,319; 2,853,155 | 0 after wasm-opt; +498 brotli |
| wide | 10,221,018; 2,886,969 | 10,221,018; 2,887,042 | 0; +73 |
| market | 10,212,536; 2,876,432 | 10,212,536; 2,875,917 | 0; −515 |
| tail | 10,215,945; 2,876,887 | 10,215,945; 2,877,418 | 0; +531 |
| wall | 10,227,220; 2,881,513 | 10,227,220; 2,882,408 | 0; +895 |

Byte for byte the same after wasm-opt; brotli's differences are its swing. Not rerun: `sizes --check`, `cold --check`, and the scenarios (no byte changed).

The table's own note: [`components/tall-table/perf/results/2026-12-11-m30-b.md`](../../../../components/tall-table/perf/results/2026-12-11-m30-b.md).
