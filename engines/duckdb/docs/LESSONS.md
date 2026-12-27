# Lessons learned

One entry per milestone of the engine's own ([`../PLAN.md`](../PLAN.md)), written before starting the next one: what surprised us, and what it taught us. What an app's milestone learned of the engine is in that app's `docs/LESSONS.md`; the decisions are in [`DECISIONS.md`](DECISIONS.md).

## M1 part A: the DuckDB upgrade, read (2026-12-27)

- **The blocker the plan was built around wasn't ours.** The issue says "every remote read fails", and it's true of a query over a URL through `httpfs`. We register a URL and DuckDB-Wasm's own file system reads it, in other code. An upstream issue is read down to the function that has the fault before it's written down as a blocker.
- **What would break us wasn't in DuckDB-Wasm's log at all.** `date_trunc`'s new type came with DuckDB 1.5, in DuckDB's own release notes, and answers with no error.
- **npm's tags hid the better builds.** `latest` is older than every later build of its own line, two of them on newer DuckDB releases; the full list of versions says so, the tags don't.
- **Native DuckDB is a quick way to check a statement and a wrong one to check a path.** It said the lockdown's read-back would fail on the new version; by its source, the wasm build's file system leaves the path as we give it.

- **A search for a syntax covers every folder that holds SQL.** The first one for `x ->` lambdas read the crate and `data/`, and missed three scripts in `perf/`; the cross-check found them.

The findings: [`docs/research/duckdb-upgrade.md`](../../../docs/research/duckdb-upgrade.md).
