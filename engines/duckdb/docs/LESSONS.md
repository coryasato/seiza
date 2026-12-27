# Lessons learned

One entry per milestone of the engine's own ([`../PLAN.md`](../PLAN.md)), written before starting the next one: what surprised us, and what it taught us. What an app's milestone learned of the engine is in that app's `docs/LESSONS.md`; the decisions are in [`DECISIONS.md`](DECISIONS.md).

## M1 part A: the DuckDB upgrade, read (2026-12-27)

- **The blocker the plan was built around wasn't ours.** The issue says "every remote read fails", and it's true of a query over a URL through `httpfs`. We register a URL and DuckDB-Wasm's own file system reads it, in other code. An upstream issue is read down to the function that has the fault before it's written down as a blocker.
- **What would break us wasn't in DuckDB-Wasm's log at all.** `date_trunc`'s new type came with DuckDB 1.5, in DuckDB's own release notes, and answers with no error.
- **npm's tags hid the better builds.** `latest` is older than every later build of its own line, two of them on newer DuckDB releases; the full list of versions says so, the tags don't.
- **Native DuckDB is a quick way to check a statement and a wrong one to check a path.** It said the lockdown's read-back would fail on the new version; by its source, the wasm build's file system leaves the path as we give it.

- **A search for a syntax covers every folder that holds SQL.** The first one for `x ->` lambdas read the crate and `data/`, and missed three scripts in `perf/`; the cross-check found them.

## M1 part B: the DuckDB upgrade, tried (2026-12-27)

- **A probe that finds nothing proves something only if it finds the fault on the old version.** Four gotchas looked fixed on dev136 and were just as absent on 1.32.0. The NULL dates needed Tycho's real file, and the wedge an explicit `CHECKPOINT`; the other two are still unsettled. So each probe ran on both builds.
- **A fault once in 1,200 starts is still a finding.** One start stalled, and the script kept nothing of it but the timeout, so we can't say what stalled; it was first written down as a `LOAD` that never answered, which the log doesn't show. A wait that gives up prints what the engine last said.
- **What an upgrade fixes can move a cost instead.** The build that no longer wedges also stopped compressing a table as it's made, which no error or release note we read says.
- **Reading a file back with the program that wrote it isn't a check of the file.** DuckDB read its own workbook happily; the first two bytes, compared with native DuckDB's, showed the stray one.

The findings, both parts: [`docs/research/duckdb-upgrade.md`](../../../docs/research/duckdb-upgrade.md).
