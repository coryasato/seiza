# PLAN.md — Observatory

What's next for the Observatory: milestone status, the active milestone's "done when" checks, long-term goals, and open questions. Only what's still open lives here. The rules are the root `CLAUDE.md`'s, `.claude/rules/comparison-protocol.md` above all; this app's own are in its [`CLAUDE.md`](CLAUDE.md).

**Goal:** one page, at `seiza.io/observatory`, that runs each component against a DOM equivalent and shows with measured numbers what each costs over a session of use: opening data, scrolling, flinging, jumping. The first comparison is GPUI | TanStack: the tall table ([`components/tall-table/`](../../components/tall-table/), at `seiza.io/observatory/tall-table`) against React + TanStack Virtual, on the same engine and the same file.

**Deciding metrics:** per-use cost, as `.claude/rules/comparison-protocol.md` defines it (time to first usable, time to data, input to visible response, behavior under load, reach and correctness, cost). One-time costs (first pixels, bundle size) are footnotes. TTFP still gates each contender's own build (root rule 1).

**Where everything else lives:** the decisions so far are repo-wide, in the root [`docs/DECISIONS.md`](../../docs/DECISIONS.md) ("Comparison protocol", "Hosting", "Repo structure"). This app's own context and rules are in [`CLAUDE.md`](CLAUDE.md), its decisions in [`docs/DECISIONS.md`](docs/DECISIONS.md).

---

## Status

| Milestone | Title | Status |
|---|---|---|
| M0 | Groundwork: the app, its data file, and static hosting (parts A–B) | Done 2026-10-14 ([`docs/milestones.md`](docs/milestones.md)) |
| M1 | Spikes: the DOM scroll model and the input-latency method (parts A–B) | Done 2026-10-15 ([`docs/milestones.md`](docs/milestones.md)) |
| M2 | The GPUI contender and the fixtures (parts A–C) | Done 2026-10-17 ([`docs/milestones.md`](docs/milestones.md)) |
| M3 | The TanStack contender (parts A–D) | Done 2026-10-18 ([`docs/milestones.md`](docs/milestones.md)) |
| M4 | The numbers: cold runs of both contenders (parts A–B) | Done 2026-10-18 ([`docs/milestones.md`](docs/milestones.md)) |
| M5 | The observatory page (parts 0, A, A1–A2, B, C, D1–D4) | Done 2026-10-21 ([`docs/milestones.md`](docs/milestones.md)) |
| M6 | The deploy | Done 2026-10-21 ([`docs/milestones.md`](docs/milestones.md)) |
| M7 | `trim-paths`: no home paths in the shipped wasm; the asteroids credited; redeployed | Done 2026-11-01 ([`docs/milestones.md`](docs/milestones.md)) |
| M8 | The scenarios on the page: the design (a design session, no code) | Done 2026-11-02 ([`docs/milestones.md`](docs/milestones.md)) |
| M9 | Scenario: wide sheet (parts A1–E4) | Done 2026-11-04 ([`docs/milestones.md`](docs/milestones.md)) |
| M10 | Scenario: market watch (parts A1–F) | Done 2026-11-06 ([`docs/milestones.md`](docs/milestones.md)) |
| M11 | Scenario: live tail (parts A1–A2, B1–B2, C1–C2, D1–D2, E, E2, F) | Done 2026-11-09 ([`docs/milestones.md`](docs/milestones.md)) |
| M12 | Scenario: admin table (the control) (parts A1–A3, B1–B2, C1–C2, D–E) | Done 2026-11-10 ([`docs/milestones.md`](docs/milestones.md)) |
| M13 | Scenario: monitoring wall (parts A1–A3, B1–B2, C1–C2, D1–D2, E, F) | Done 2026-11-11 ([`docs/milestones.md`](docs/milestones.md)) |
| M14 | The wide sheet's later steps: a resize drag, a range copied (parts A1–A2, B, C1–C2, D1–D2, E1–E2, F) | Done 2026-11-14 ([`docs/milestones.md`](docs/milestones.md)) |

**Parts are sized to one working session.** Each ends with its own checks passing and its evidence written down, so the next session starts from this file, not from the last one's context. A part that grows past a session splits before it's started, not halfway through.

**Closing a milestone:** every "done when" check passes; the numbers are in `perf/results/` with a note; new decisions are in `docs/DECISIONS.md` (repo-wide ones in the root's); a `docs/LESSONS.md` entry is written; and the milestone's spec and evidence move from here to `docs/milestones.md`, leaving one row above.

**Component and engine changes:** the observatory consumes the tall table and the DuckDB engine; it doesn't reshape them ([`CLAUDE.md`](CLAUDE.md), rule 1). What it has asked of each is recorded with the milestone that asked, in [`docs/milestones.md`](docs/milestones.md).

**Waiting on** (features of a component or engine the observatory needs; only that crate's `PLAN.md` builds them, and the session that closes one flips its row here to *Ready*): nothing. Every feature the six scenarios asked for is built and adopted.

---

## Active milestone

None: M14 closed 2026-11-14 (its spec and evidence in [`docs/milestones.md`](docs/milestones.md)). What comes first is "Catching up", below.

---

## Catching up

The observatory stood still while Tycho was rebuilt. It catches up **now that Tycho's "Excel files, read and exported" has closed,** 2027-01-01 (the engine's `docs/DECISIONS.md`, "Engine and bridge", 2026-12-26), in one re-measure over everything that moved its numbers:

| What moved | Where its checks are |
|---|---|
| gpui-kit 1.0.0, GPUI, TanStack Virtual, Chromium | "The dependency upgrade's runs", below |
| The engine split into a core and plugins, and what `shared-web/` changed since | "The engine split's catch-up", below |
| DuckDB 2.0, and Tycho's memory session if it changes the engine's core | "The DuckDB upgrade", below |

**DuckDB is in it:** the engine is on DuckDB 2.0.1 since its M2 ([its milestones](../../engines/duckdb/docs/milestones.md)), and Tycho's memory session and Excel files, which came before the re-measure, are done and left the engine's core as it was. **Nothing here is deployed on the new DuckDB** until "The DuckDB upgrade", below, is ticked.

**These don't wait:** each finds or fixes a fault that isn't DuckDB's, so the re-measure has less to trip on. The last three are run once more after the DuckDB upgrade.

- [ ] `just observatory lint`, and `just observatory bytes` against the drift note, so any file no line explains is found now.
- [ ] `just observatory tanstack-parity` passing twice running ("The dependency upgrade's runs").
- [ ] The page's first paint over its budget ("Open questions"), which fails `just observatory check` today.
- [ ] The two checks of `tail.ts` that fail under load ("Known bugs").

---

## The DuckDB upgrade

DuckDB-Wasm 1.32.0 → 1.33.1-dev136.0, on DuckDB 2.0.1 (root `docs/DECISIONS.md`, "Toolchain and build", 2026-12-27). Both contenders load the engine's core, so it reaches both sides alike. The engine's M2 leaves both building and linting on it, with a line in the drift note; the rest is here.

- [ ] **The bundles' names,** `eh` and `mvp` now `base` alone (the extensions' folder stays `wasm_eh`, and `wasm_mvp` goes), where this app spells them and the engine's M2 didn't need to: `perf/engine-files.ts`, `perf/bytes.json`, and the Worker's paths (`worker/src/files.ts`, `duckdb/v<version>/…`); and the bundle, compressed, still under the 25 MiB static-asset limit (6.3 MiB in the trial).
- [ ] **Both contenders load the same bundle,** `base`, and `just observatory engine-files` passes. It isn't the threaded one, so the comparison is the one the page describes.
- [ ] **apache-arrow** stays 17 on TanStack's side, which dev136 still asks for.
- [ ] **Native DuckDB in `data/`** (`@duckdb/node-api`) moves to 2.0.1-r.2. The data files stay as they are, unless one is built again for a reason of its own.
- [ ] **The page SQL's answers are the same** on both sides (`just observatory fixtures`, the contract checks), and `tanstack-parity` and `tail` pass again, since both read through DuckDB.
- [ ] **The scenarios it touches** measured again in the one re-measure, their explainers naming the new version.

---

## The dependency upgrade's runs

gpui-kit 1.0.0 is in, and so are the rest of the bumps (Playwright's Chromium and TanStack Virtual among them); the list, and why apache-arrow, DuckDB-Wasm, and `@duckdb/node-api` are held, is in the root `docs/DECISIONS.md`, "Toolchain and build", 2026-12-17. They wait for their turn ("Catching up"), all but `tanstack-parity`, so that everything that moves the numbers moves once, and is measured once. About 1 to 1.5 hours, a long run (root `CLAUDE.md`, "Working agreements"); a cloud session is a fit. The commit before the upgrade is `a57aaa5`.

- [ ] **Decide first, per the protocol** ("Next milestones", "Its versions"): re-measure each scenario or label its numbers with the versions they came from. Recommended: re-measure, since gpui-kit, GPUI itself, TanStack Virtual, and Chromium all move at once and no label would say which moved a number.
- [ ] `just observatory fixtures`, `cell-fixture` first: an end cut now trims the spaces and ASCII punctuation before its "…" (gpui 0.3.0's `truncation_range`), so `cells.json`'s drawn cells and both contenders' tests may move; then `cargo test -p seiza-tall-table`.
- [ ] `just observatory tanstack-parity`, on a quiet machine, until it passes twice running: in the bumps' session it failed 6 of 8 runs, each on a different timing case (a tooltip's grace, the tail's follow, Firefox's Shift+wheel) under load averages of 4 to 6, on Playwright 1.63 and 1.66 and TanStack 3.14 and 3.15 alike, and passed only twice, on the pair from before the bumps. If it still fails, find what before trusting a scenario's numbers. `tanstack-contract` passed.
- [ ] `just observatory check`: each level's TTFP and wasm against `perf/baseline.json`, every scenario's checks, the placeholder against the first frame. The window now opens one task later (`gpui_kit::open_window` is a task since 1.0), so TTFP may move; a re-baseline goes in `docs/DECISIONS.md` with its reason. The page's first paint already fails ("Measurements"), unrelated to the bump.
- [ ] `just observatory ab`, the GPUI contender's TTFP, a build of `a57aaa5` against the new, interleaved, as earlier bumps were.
- [ ] The re-measured scenarios (or their labels), then `just observatory report`.
- [ ] The shaping verdicts read again, now that the offsets are placed ("Measurements", "GPUI's lost mark offsets upstream").
- [ ] The results note, a `docs/LESSONS.md` entry, and the bump's numbers in the root `docs/DECISIONS.md` bullet the tall table's session writes.

---

## The engine split's catch-up

Tycho's M36 split the DuckDB engine into a core and Tycho's plugins (root `docs/DECISIONS.md`, "Repo structure", 2026-12-18), and each part that changed the contenders' bytes added a line to the drift note, [`perf/results/2026-12-17-engine-watch.md`](perf/results/2026-12-17-engine-watch.md), in place of this check. The byte check's list, `perf/bytes.json`, holds every contender build after the split, **not yet measured** (`"measured": false`). Run with the upgrade's runs above, in the same session: both move the same numbers, and the protocol measures once.

- [ ] **`just observatory bytes` first:** unchanged against the list, or each file it names explained by a line of the drift note. A file it names that no line explains is found before anything is measured.
- [ ] **`just observatory check`** against the drift note's list: each line's "named for the re-measure" (the engine's chunk on both sides, both first-paint sets, the GPUI contender's wasm, every query's path) read in the check's numbers and the scenarios' runs. **Each contender's open sends three fewer requests** (the core asks a URL's host nothing): every scenario that times an open, or counts its requests or bytes, is measured again, and `perf/burst.ts`'s count read again.
- [ ] **The first measured list:** `just observatory bytes --record --measured` on the builds the check and the runs measured, committed with their results.
- [ ] **`worker-check` reads the ranged `HEAD`'s `Content-Length`:** DuckDB's ranged `HEAD` at its first open is now the one place a contender learns a file's size, so the check expects it to equal the file's size, beside the `Content-Range` it reads today (`worker/scripts/check.ts`).
- [ ] The drift note closed: a last line pointing to the results, and the rule it carries ended.

---

## Next milestones

None planned: the six scenarios the research laid out are built, measured, and live. A new milestone starts from a long-term goal or an open question below.

**A new scenario milestone** (decided 2026-10-30, [`docs/DECISIONS.md`](docs/DECISIONS.md), "Scenarios"), each item a "done when" check of its own:
- **Its builds:** each contender builds once per feature level (Cargo features are compile-time, and the same scope keeps a level's code out of every other's bundle), at a base of its own under the contender's (`contenders/paths.ts`), staged and served beside the others, with its TTFP and wasm (or first-paint JS) budgets in `perf/budgets.json`, gated by `check` (root rule 1). A scenario on a level that exists shares its build (the admin table the base's; the monitoring wall has a level of its own, `wall`, since it needs `density`, which market watch's lacks).
- **Its data credited:** the credit on the page and in the README, the license in `MANIFEST.json`; a synthetic feed is labelled synthetic on the page.
- **Its runs:** `check` gates its builds' budgets and runs its smoke, fixtures, and contract checks, never the full protocol. The full cold protocol (its stops × both sides × both devices × 10 runs, and its soaks) runs once, in its numbers part, on the final build (a long run: ask about a code review first); its part A estimates that time before fixing the stops. Its results files are labelled with its name, so it re-runs without the others.
- **Its versions:** each results file records what it was measured with (gpui-kit, React, TanStack Virtual, Arrow, DuckDB-Wasm, Chromium), and the scenario's explainer shows them ("measured with …"). A bump of any of them re-measures the scenarios it touches or labels their numbers with the versions they came from, decided per bump.

---

## Measurements

Generated by `just observatory report` from [`perf/budgets.json`](perf/budgets.json) and the newest matching file in `perf/results/`; don't edit between the markers. A metric's history is its dated results files.

<!-- report:plan:start -->
| Metric | Budget | Gate | Local | Production | From |
|---|---|---|---|---|---|
| GPUI contender: time to first paint | ≤ 187.6 ms (baseline 170.5 + 10%) | `check` | 170.5 ms | 329.5 ms | [2026-10-16-m2-b-gpui-cold](perf/results/2026-10-16-m2-b-gpui-cold.json), [2026-10-21-gpui-cold-production](perf/results/2026-10-21-gpui-cold-production.json) |
| GPUI contender: time to first paint, throttled | — | recorded | 3502.5 ms | 3550.5 ms | [2026-10-16-m2-b-gpui-cold](perf/results/2026-10-16-m2-b-gpui-cold.json), [2026-10-21-gpui-cold-production](perf/results/2026-10-21-gpui-cold-production.json) |
| GPUI contender: wasm (brotli) | ≤ 3113.3 KiB (baseline 2707.2 + 15%) | `check` | 2695.4 KiB | — | [2026-10-16-m2-b-gpui-cold](perf/results/2026-10-16-m2-b-gpui-cold.json) |
| GPUI contender at the wide level: time to first paint | ≤ 168.7 ms (baseline 153.4 + 10%) | `check` | 153.4 ms | — | [2026-11-12-gpui-cold-wide](perf/results/2026-11-12-gpui-cold-wide.json) |
| GPUI contender at the wide level: time to first paint, throttled | — | recorded | 3621.1 ms | — | [2026-11-12-gpui-cold-wide](perf/results/2026-11-12-gpui-cold-wide.json) |
| GPUI contender at the wide level: wasm (brotli) | ≤ 3219.4 KiB (baseline 2799.5 + 15%) | `check` | 2799.5 KiB | — | [2026-11-12-gpui-cold-wide](perf/results/2026-11-12-gpui-cold-wide.json) |
| GPUI contender at the market level: time to first paint | ≤ 195.8 ms (baseline 178 + 10%) | `check` | 178 ms | — | [2026-11-05-gpui-cold-market](perf/results/2026-11-05-gpui-cold-market.json) |
| GPUI contender at the market level: time to first paint, throttled | — | recorded | 3610.4 ms | — | [2026-11-05-gpui-cold-market](perf/results/2026-11-05-gpui-cold-market.json) |
| GPUI contender at the market level: wasm (brotli) | ≤ 3209.2 KiB (baseline 2790.6 + 15%) | `check` | 2790.6 KiB | — | [2026-11-05-gpui-cold-market](perf/results/2026-11-05-gpui-cold-market.json) |
| GPUI contender at the tail level: time to first paint | ≤ 189 ms (baseline 171.8 + 10%) | `check` | 171.8 ms | — | [2026-11-07-gpui-cold-tail](perf/results/2026-11-07-gpui-cold-tail.json) |
| GPUI contender at the tail level: time to first paint, throttled | — | recorded | 3595.2 ms | — | [2026-11-07-gpui-cold-tail](perf/results/2026-11-07-gpui-cold-tail.json) |
| GPUI contender at the tail level: wasm (brotli) | ≤ 3208.7 KiB (baseline 2790.2 + 15%) | `check` | 2790.2 KiB | — | [2026-11-07-gpui-cold-tail](perf/results/2026-11-07-gpui-cold-tail.json) |
| GPUI contender at the wall level: time to first paint | ≤ 176.6 ms (baseline 160.5 + 10%) | `check` | 160.5 ms | — | [2026-11-10-gpui-cold-wall](perf/results/2026-11-10-gpui-cold-wall.json) |
| GPUI contender at the wall level: time to first paint, throttled | — | recorded | 3633.9 ms | — | [2026-11-10-gpui-cold-wall](perf/results/2026-11-10-gpui-cold-wall.json) |
| GPUI contender at the wall level: wasm (brotli) | ≤ 3218.6 KiB (baseline 2798.8 + 15%) | `check` | 2798.8 KiB | — | [2026-11-10-gpui-cold-wall](perf/results/2026-11-10-gpui-cold-wall.json) |
| TanStack contender: first-paint JS (brotli) | ≤ 79.3 KiB (baseline 72.1 + 10%) | `check` | 73.8 KiB | — | [2026-11-09-m12-b1-tanstack-sizes](perf/results/2026-11-09-m12-b1-tanstack-sizes.json) |
| TanStack contender at the wide level: first-paint JS (brotli) | ≤ 90.6 KiB (baseline 82.4 + 10%) | `check` | 82.4 KiB | — | [2026-11-12-m14-c2-tanstack-sizes-wide](perf/results/2026-11-12-m14-c2-tanstack-sizes-wide.json) |
| TanStack contender at the market level: first-paint JS (brotli) | ≤ 83.1 KiB (baseline 75.5 + 10%) | `check` | 75.9 KiB | — | [2026-11-09-m12-b1-tanstack-sizes-market](perf/results/2026-11-09-m12-b1-tanstack-sizes-market.json) |
| TanStack contender at the tail level: first-paint JS (brotli) | ≤ 84.2 KiB (baseline 76.5 + 10%) | `check` | 76.9 KiB | — | [2026-11-09-m12-b1-tanstack-sizes-tail](perf/results/2026-11-09-m12-b1-tanstack-sizes-tail.json) |
| TanStack contender at the wall level: first-paint JS (brotli) | ≤ 84.6 KiB (baseline 76.9 + 10%) | `check` | 76.9 KiB | — | [2026-11-10-m13-c1-tanstack-sizes-wall](perf/results/2026-11-10-m13-c1-tanstack-sizes-wall.json) |
| TanStack contender: data layer and Arrow, after first paint (brotli) | ≤ 38.2 KiB (baseline 34.7 + 10%) | `check` | 34.8 KiB | — | [2026-11-09-m12-b1-tanstack-sizes](perf/results/2026-11-09-m12-b1-tanstack-sizes.json) |
| TanStack contender at the wide level: data layer and Arrow, after first paint (brotli) | ≤ 43.1 KiB (baseline 39.2 + 10%) | `check` | 39.2 KiB | — | [2026-11-12-m14-c2-tanstack-sizes-wide](perf/results/2026-11-12-m14-c2-tanstack-sizes-wide.json) |
| TanStack contender at the market level: data layer and Arrow, after first paint (brotli) | ≤ 44.8 KiB (baseline 40.7 + 10%) | `check` | 40.9 KiB | — | [2026-11-09-m12-b1-tanstack-sizes-market](perf/results/2026-11-09-m12-b1-tanstack-sizes-market.json) |
| TanStack contender at the tail level: data layer and Arrow, after first paint (brotli) | ≤ 42.6 KiB (baseline 38.7 + 10%) | `check` | 39.2 KiB | — | [2026-11-09-m12-b1-tanstack-sizes-tail](perf/results/2026-11-09-m12-b1-tanstack-sizes-tail.json) |
| TanStack contender at the wall level: data layer and Arrow, after first paint (brotli) | ≤ 47.7 KiB (baseline 43.4 + 10%) | `check` | 43.4 KiB | — | [2026-11-10-m13-c1-tanstack-sizes-wall](perf/results/2026-11-10-m13-c1-tanstack-sizes-wall.json) |
| Page: first paint (paint timing), /observatory/tall-table/big-file/ | ≤ 72.5 ms (baseline 60.4 + 20%) | `check` | 60.4 ms | 210.2 ms | [2026-11-10-m12-d-page](perf/results/2026-11-10-m12-d-page.json), [2026-10-21-page-production](perf/results/2026-10-21-page-production.json) |
| Page: first paint (paint timing), throttled | — | recorded | 439.3 ms | 474.7 ms | [2026-11-10-m12-d-page](perf/results/2026-11-10-m12-d-page.json), [2026-10-21-page-production](perf/results/2026-10-21-page-production.json) |
| Page: first-paint JS (brotli) | ≤ 95.5 KiB (baseline 86.8 + 10%) | `check` | 86.8 KiB | — | [2026-11-10-m12-d-page](perf/results/2026-11-10-m12-d-page.json) |
| Requests in the busiest 10 s, one visitor (the zone's rate limit counts per IP) | — | recorded | 142 requests | — | [2026-11-14-m14-f-burst](perf/results/2026-11-14-m14-f-burst.json) |
<!-- report:plan:end -->

---

## Long-term goals

Not milestones. Each starts with research.

- **The landing page.** The observatory's Worker holds the apex `seiza.io` (everything outside `/observatory/` a 404). The page is basic (a title, a catchy line, a link to the observatory), built in `site/landing/` on `site/ui/`'s shell (root `docs/DECISIONS.md`, "Repo structure"); when it ships is open. Shipping it moves the Worker to `site/worker/` and adds `/`, `/index.html`, and `/assets/` to the seiza.io WAF rule (`/fonts/` is in it already).
- **Byte-identical as checks, not habits** (decided 2026-11-14, a session of its own; code, so it goes through `/code-review`): a level's change must leave every other level's build byte-identical. Today that's habits written in `contenders/tall-table/tanstack/CLAUDE.md` (the TanStack bundles: `/* @__PURE__ */`, a level's imports after the view's, `new Worker(new URL(…))` only in a level's own module) and `contenders/tall-table/gpui/CLAUDE.md` (market watch's wasm when the wall's code moves), confirmed by an A/B once in the milestone that built each. The check: `tanstack-sizes --check` and `sizes --check` compare each level's chunk and wasm hashes with a committed snapshot (beside `perf/baseline.json`), so an unintended change fails `check` and an intended one rewrites the snapshot on purpose (`--write-baseline`). Then the habits' sentences shrink to a pointer at the check.
- **Remove the benchmark button** (decided 2026-11-14, built in a session of its own): the goal is dropped, but the page still draws the button, disabled. Its case was a sweep of a scenario's stops on each side, drawing where each stops keeping up, and the Compare panel's "Where each side keeps up" already draws that from cold runs; an in-tab run would only add warm numbers that could read as contradicting them, and the dials and the status bar's live readings already give a visitor something to play with. The session:
  - `web/src/numbers.ts`: the status bar's disabled "Run benchmark" (`later(…, 'The benchmark')`) and the phone overflow's "Run benchmark: coming soon" go. `Play` stays imported: live tail's follow toggle uses it.
  - `perf/page.ts` names neither, but its checks of the status bar's boxes and the phone's overflow run on the change: `just observatory page --check`.
  - `web/src/numbers.ts`'s header comment and `web/CLAUDE.md`'s page description ("Run benchmark disabled until it's built") lose it.
  - The replay hooks stay (`__contender.replay`: `perf/burst.ts` and the contract checks drive them); only the comments that call them the benchmark's change (`docs/contender-contract.md`, "Replay hooks"; `perf/burst.ts`'s header).
  - A decision in `docs/DECISIONS.md`, "Page", superseding 2026-10-23's ("deferred to a long-term goal; it stays in the status bar, disabled").
  - The design canvas loses the button, light and dark, desktop and phone.
  - A code change: it goes through `/code-review`.

---

## Known bugs

Found and not yet fixed; each gets a session of its own (a fix in the part that owns the code, or a part of its own).

- **Two of `tail.ts`'s checks fail under load, by their own timing, not the contenders'** (found 2026-12-05, `just observatory check` at a load average of 5–6; each passed when `tail.ts` ran alone again). A code change, so it goes through `/code-review`; `just observatory fixtures` (the clock's fixture) and `tail` run after it.
  - **The clock's drift** ("a clock message 75.55 rows off the rate between stamps", GPUI's side; the limit is 2 rows, passing runs read 0.9–1.3): `contenders/tail/worker.ts`'s `tick` counts the rows at one `performance.now()` and `post` stamps the message with a second, so a stall between the two reads (7.6 ms at the 10k stop) reads as drift. Stamp the message with the `now` the clock counted to.
  - **A pause at the fill** ("1 rows held, 9885 after", want 0, GPUI's side): the script pauses after `contender:filled`, and GPUI starts the clock's worker only once the file is fetched and registered, so a late `evaluate` reaches the worker just after it started (1 row is 0.1 ms at 10k rows/s; an unpaused clock would hold ~15,000). Pause before the clock can start (an init script, or a `?measure` parameter the host reads at the start), or hold the count from the pause's own report rather than from 0.

## Open questions

- **The page's first paint is over its budget.** `page.ts --check` read 82.9, 89.6, and 85 ms on 2026-11-30 against 72.5 (the baseline's 60.4 ms of 2026-11-10, +20%), on three runs, the load average 3–6, so `just observatory check` fails there. That paint is the page's HTML, CSS, entry chunks, and font; 15 commits since the baseline touch their files (`apps/observatory/web`, `site/`, `shared-web/`, `engines/duckdb/web`). Bisect them on a quiet machine, reading the page's first paint at each, or, if no commit moved it (a browser's or the machine's change), re-baseline with the reason in `docs/DECISIONS.md`.
- **Big file's fling, re-measured as the later scenarios read theirs.** Two gaps in the base level's numbers (last run 2026-10-19), settled by one measuring session:
  - **Its input.** A bare `mouse.wheel` reaches a native scroller's compositor every other frame in headless Chromium (`perf/results/2026-11-02-m9-a2.md`), and the base level's TanStack fling and Smooth were read through it; the scenarios use Chromium's gesture scroll (`docs/DECISIONS.md`, "Measurement"). Whether to re-measure them on the gesture, and say so on the page meanwhile, is open; so is whether a real trackpad in a headed Chromium matches the gesture's rate. One of these numbers is the root README's headline (the fling's per-frame work).
  - **The DOM's compositor.** The fling's late frames and lag are main-thread readings on both sides (`underLoad`), which on GPUI are the presented frames but on the DOM aren't: its compositor scrolls on through a late main-thread frame (the README says so). The admin table's Smooth already reads TanStack's compositor frames (`compositorScrolls`); whether Big file's fling reports them too (`cc`'s frames and `Scroll Delta This Frame`) beside the main-thread reading, and which the page headlines, is a protocol change for root `docs/DECISIONS.md`.
- **GPUI's lost mark offsets upstream.** gpui-pre-wgpu 0.3.11 drops cosmic-text's `x_offset` and `y_offset` (`perf/results/2026-11-09-m12-a2.md`), and 0.3.12 (gpui-kit 0.9.1) still does: its `cosmic_text_system.rs` is byte-identical. Fixed upstream: gpui_renderer_wgpu 0.3.0 (gpui-kit 1.0.0) places each glyph at its `x_offset` and `y_offset` (`cosmic_text_system.rs`). Open: the admin table's shaping verdicts (Arabic, Khmer, Sinhala) read again on it.
