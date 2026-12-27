# Finished milestones: specs and evidence

Each milestone's spec, "done when" checks, and evidence, moved here from [`../PLAN.md`](../PLAN.md) when it closed. History: don't edit it, except to fix a broken link. Paths are relative to `engines/duckdb/`.

---

## M1: The DuckDB upgrade, researched

Opened 2026-12-26, closed 2026-12-27: **taken.** As it stood in `PLAN.md`: "below" and "What happens next" are that file's of the day, and an app's section is its own `PLAN.md`'s.

**Why now.** The pin is DuckDB-Wasm 1.32.0 (DuckDB 1.4.3), a year old. Tycho's next work rests on the version: the Excel extension is built for one DuckDB, and the memory budget's questions are measurements of the pinned one. And the observatory has a re-measure waiting, which should be run once and not twice.

**What is known** (read, then tried, 2026-12-27): [`docs/research/duckdb-upgrade.md`](../../../docs/research/duckdb-upgrade.md) at the repo root, with the evidence. In short:

- **Tried, dev136 holds** (Part B): the gate, the lock, the spill's answers, the extensions, and remote reads, in three browsers; and seven of 1.32.0's faults are gone or no longer seen. **Against it:** one start in some 1,200 that never came to its Parquet extension, not explained.

- **No stable release to take.** 1.32.0 is npm's newest stable. GitHub's v1.33.0 says it has "no real differences from 1.32.0" and never reached npm; one on DuckDB 2.0 is asked for (duckdb-wasm #2334, open, unanswered).
- **Two lines of dev builds:** DuckDB 1.5's (npm's `latest`, dev57, on 1.5.4; the newer dev65, on 1.5.6), with the `mvp` and `eh` bundles and no builds since September; and 2.0's (`next`, 1.33.1-dev136.0, 2026-12-14, on DuckDB 2.0.1 exactly), with `base` and `threads` in their place.
- **The 2.0 line is the one to try.** The 1.5 line costs Tycho the same SQL change (`date_trunc`) and fixes neither the open past 2 GiB nor the wide file.
- **The blocker isn't ours:** the URI-encoded `If-Match` (duckdb-wasm #2306, open) is the `httpfs` extension's, which no app loads. B5 confirms it by the requests.
- **Staying isn't free:** DuckDB 1.4's support ended 2026-11-17.
- **apache-arrow doesn't have to move:** dev136 still asks for `^17`.
- **The extensions are published for both,** Excel among them: 1.4.3 and 2.0.1, `wasm_eh` in each and `wasm_threads` in 2.0.1. `base` loads `wasm_eh`'s.
- **A fallback, if dev136 falls short:** Haybarn, another build of DuckDB 2.0.1, for threads that can't load extensions or for a large extension (the note, "Haybarn, a fallback").
- What the 2.0 builds change, and what each bump must check: `.claude/rules/toolchain.md`, the bullets on a DuckDB-Wasm bump.

**Not in it:** the pin moved, an app's code changed, or a scenario measured. The trial is thrown away.

### Part A: read (one session; no code), done 2026-12-27

- [x] **A1. The candidates, each with what it fixes and breaks:** stay on 1.32.0; the dev57 line (and which DuckDB it holds); the newest `next`. From upstream's log and issues, read again on the day, with #2306's and #2334's state and whether #2306 can be fixed from our side. *The note, "The candidates" and "The 2.0 line's open faults": dev136 to try, the 1.5 line set aside. #2306 is open with its fix (PR #2297) unmerged, and doesn't reach our reads; #2334 is open, unanswered.*
- [x] **A2. What each app rests on, checked against the tables below** by a search of the tree, so nothing of a bump is found late. *The note, "What each app rests on". Found beyond the tables: `date_trunc`'s type and the scripts' lambdas (Tycho's section), `opfs.disabled` and `spill` (the core's part, below).*
- [x] **A3. What a dev build costs to depend on:** the pin exact with its hash as any package's, its extensions' pins, how long upstream keeps them served, and the way back to 1.32.0. *The note, "What a dev build costs to depend on": the pin is as firm as a stable one, the way back is a revert, and if one is ever pinned, its DuckDB should be a release's own commit, since only a release's extensions stay served (C1 decides).*

### Part B: tried in the engine's bare host (one session; in a worktree, not merged), done 2026-12-27

The candidate was 1.33.1-dev136.0, still the newest `next`, its `base` bundle, opened with `opfs: { disabled: true }`. The findings: the note, "Tried".

- [x] **B1. The engine's own gate** (`just duckdb check`) on the candidate, in three browsers: what fails, and why. *127 of 128 checks in each browser; the one is a pinned text (a bare `NULL` is now Arrow's `null` type). 1.32.0 passed all 128 first, in the same worktree.*
- [x] **B2. The lockdown holds,** read back, with the 2.0 line's spill (`js_buffer://tmp`) on and off. **On:** the spill works once locked; **a spilled join and a spilled `GROUP BY` of known answers are right, run twice** (duckdb-wasm #2277: wrong rows with no error, or a hang, on the older builds' spill), the `memory_limit` set small before the lock; and the tab's memory before, during, and after is recorded. **Off:** the same queries are refused as out of memory, as on 1.32.0, and the lock still reads as held. *As written, in three browsers. The heap 172 MiB, the buffers at most 1.3 GiB and given back; `max_temp_directory_size` caps them.*
- [x] **B3. The extensions load before the lock** and read a file each: Parquet, JSON, and **Excel, on 1.32.0 as well**, so Tycho's Excel research starts from a fact. No request for `httpfs` as they load (#2352), counted at the server. *All three load and read, on both versions, no `httpfs`. Found: a workbook written to DuckDB's own file system has a stray first byte, on both (Tycho's Excel section).*
- [x] **B4. The gotchas tried again** (`CLAUDE.md`, "DuckDB-Wasm 1.32.0 gotchas"), those a check or a short script can settle: which are gone, which stay. The open past 2 GiB, the wide file's first rows, and the filter's `WHERE` against its `CASE` first; then a canceled query's roll-back and `readFile`'s guard against a one-byte file. *Gone: the open past 2 GiB, a wide file's pages (its first rows are the footer's time on both, 4.9 s), and the `WHERE`'s cost. The roll-back isn't needed on it; `readFile`'s guard is. The note has the table, with what stays, what wasn't settled, and one new: a `(COMPRESS)` table is compressed only at a `CHECKPOINT`.*
- [x] **B5. Remote reads** from a host that checks `If-Match` and one that doesn't: no `If-Match` and no whole-file `GET` among the requests, counted at the server (Playwright doesn't see them; the host that checks the header is written for this). The bytes are recorded beside 1.32.0's. *None of either; 5.39 MB for 5.26.*
- [x] **B6. The bundles' sizes,** compressed, and the engine's start, against 1.32.0's: figures for C1 to weigh, not a measurement for the record. *The wasm +11% at brotli 9 (6,425 KiB); the start 4 to 8% quicker, the download left out.*
- [x] **B7. Two engines started at once on one origin,** as two tabs or the observatory's two contenders do: both ready, 20 times of 20, with the private file system disabled, and nothing of DuckDB's left in the origin's storage. The control, without the setting, 20 times too: if it never fails, the note says #2303 wasn't reproduced (it's a race). *20 of 20 both ways, in each of three browsers: not reproduced. The control left 135 entries in the storage; the setting, none.*
- [x] **B8. A spill to disk, tried only if B2's costs the tab too much memory;** else this is ticked as not needed. *Not tried. No limit for "too much" was written down, so "not needed" is this session's judgment, the owner's to confirm at C1: at most 1.3 GiB of buffers under a 128 MB limit, given back as each query ends, and capped if we ask.* B2's spilled queries again, with DuckDB's temp directory in the browser's private file system (`temporaryDirectory`, that file system mounted), one tab, three browsers. **It stops, and the idea is dropped, at the first** wrong answer, hang, or crash; a lock that doesn't hold; a query over twice B2's time; the tab's memory no lower than B2's; or a file still there after a clean close, or after a killed tab's next start. **Nothing here is adopted by the upgrade:** M2 ships the default spill or none. A trial that passes is only written down, and using it would be a milestone of its own, the owner's to open (the note, "A spill to disk").

### Part C: decided (one session, the owner's forms), done 2026-12-27

Read again on the day first: npm's `next` was still dev136, nothing stable on 2.0, #2306 and #2334 still open.

- [x] **C1. Take it, wait, or take a dev build,** with A's and B's evidence. *Taken, on 1.33.1-dev136.0, with a rule for pinning a dev build (root `docs/DECISIONS.md`, "Toolchain and build", 2026-12-27). The four B left: **the start that stalled:** Tycho offers a Retry when a start goes silent and never gives up by itself, and the starts are repeated on the engine's new build with DuckDB's last words kept (against a time limit, which would cut off a slow download); **the spill:** off, and decided with the memory budget (asked twice, the first time on a wrong reason: `docs/DECISIONS.md`); **B8:** stays untried; **`checkpoint_threshold`:** set low, by Tycho, before its lock.*
- [x] **C2. If it's taken,** M2 is specced here and each app's section made exact, with which bundle each app loads, and how the upgrade is backed out: no app deployed until its own section is ticked. *Done: `PLAN.md`, "Active milestone: M2". Every app loads `base` alone.*
- [x] **C3. The order after,** confirmed. *Changed by the owner: Tycho's memory session comes right after the upgrade, ahead of Excel; the rest as it was. Tycho deploys as M2 closes, not with Excel.*
- [x] The findings are a note in `docs/research/duckdb-upgrade.md` at the repo root, Part A's and B's.
