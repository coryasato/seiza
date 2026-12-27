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

## M1 part C: the DuckDB upgrade, decided (2026-12-27)

- **A figure in a question is checked where it's used, not only where it's defined.** The owner was asked about the spill on the reason that Tycho refuses a build at 1.5 GiB, so it would almost never start. That constant caps what is kept; a build is admitted to about 2.9 GiB, and large groupings reach DuckDB's own 3.1. The cross-check found it, and the question was asked again.
- **The setting that looked risky was how it already runs.** A checkpoint at every commit read as bringing a wedge back; it is what 1.32.0 does today, under the lanes built for it. A new default is compared with what's in the tree, not only with its own faults.
- **"The page would stay at loading" was worse than it read.** "Restart DuckDB" can stop a stalled load, but it's drawn only with a file open, so the first screen, where a first start stalls, has no way out.

## M2 part B: the core moved (2026-12-27)

- **A new wording found once isn't the wording.** The trial read "don't know what type:" for a file broken by a failed read, and the plan was to add it. Breaking files over and over gave two more, because the words come from whatever bytes lay in the heap. A text matched in code is first provoked many times, in more than one build.
- **A check of a setting is run with the setting taken out.** The first test of the spill being off, a `GROUP BY` far over the limit, was refused with the spill on as well, on one 64 MiB allocation. A sorted copy tells the two apart.
- **A model that can't reach a fault passes with it in.** The code review found a Retry pressed as the start fails, never forgotten; the recovery's model always reported a press's stop, so it never met one. It needed the step made likely, and what must hold said of the press itself, before it failed without the fix.

The findings of M1, parts A and B: [`docs/research/duckdb-upgrade.md`](../../../docs/research/duckdb-upgrade.md).
