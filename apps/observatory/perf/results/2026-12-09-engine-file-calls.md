# The engine's file calls (2026-12-09)

Tycho M27 part B gave the DuckDB engine two bridge calls, `dropFile` and `readFile` (`Engine::drop_file`, `Engine::read_file`, and `Engine::register_writable` in Rust), and let `registerFile` take a writable handle of the origin's private file system (`engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-09). Neither contender calls them, and no page SQL changed, so nothing either side runs or draws changes and the comparison is unchanged (`.claude/rules/comparison-protocol.md`): no scenario was re-measured.

Its size effect, read against the last sizes recorded here ([`2026-12-01-tall-table-date-format.md`](2026-12-01-tall-table-date-format.md)), not by an A/B build: the GPUI contender's wasm, release, wasm-opt with the apps' flags, brotli 11, on Apple M1, machine `local`, gpui-kit 0.10.0, built by `just observatory builds` on 2026-12-09:

| Level | 2026-12-01 | 2026-12-09 | Change |
|---|---|---|---|
| Market watch | 2,805.0 KiB brotli | 2,805.0 KiB | 0 |
| Live tail | 2,805.4 KiB | 2,805.3 KiB | −0.1 KiB |
| The monitoring wall | 2,811.0 KiB | 2,811.7 KiB | +0.7 KiB |
| Base | not recorded | 2,783.8 KiB | |
| Wide | not recorded | 2,808.9 KiB | |

The Rust calls have no caller in the contender, so they aren't linked; the changes are within what unrelated builds move. The bridge's JS grew by the two calls in both contenders' engine chunk, which loads after first paint: the TanStack contender's data layer is 34.7 KiB at base (its baseline 34.7, limit 38.2), 39.1 wide, 40.9 market, 39.1 tail, 43.3 wall, each under its limit.

The 2026-12-09 cold run (reference, median of 10), every level under its budget: base TTFP 150.3 ms (limit 187.6), wasm 2,783.8 KiB (limit 3,113.3); wide 152.8 ms (168.7), 2,808.9 KiB (3,219.4); market watch 155.5 ms (195.8), 2,805.0 KiB (3,209.2); live tail 154.3 ms (189.0), 2,805.3 KiB (3,208.7); the monitoring wall 152.3 ms (176.6), 2,811.7 KiB (3,218.6). The sizes check, the reach, the engine's files, the scenarios' checks, and the fixtures pass, the cell fixture matching what the contender draws.

**`just observatory check` fails at its lint,** before any of the above, and the steps above were run by hand after it: the TanStack contender's test stubs a `Bridge` with the four calls it had (`contenders/tall-table/tanstack/web/test/fixtures.test.ts`, two stubs), so its typecheck wants `dropFile` and `readFile`. Nothing that ships or runs is affected. The fix is in this app's `PLAN.md`, "Known bugs", for a session of its own.
