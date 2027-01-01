# Lessons learned

One entry per milestone, written before starting the next one: what surprised us, and what it taught us. The milestone's numbers are in its results note (linked from each entry), and the decisions it made are in [`DECISIONS.md`](DECISIONS.md). Entries before 2026-10-11 also repeated their numbers and decisions here; those copies were removed in favour of the results notes and `DECISIONS.md`.

<!-- Template (docs/templates/app/docs/LESSONS.md):
## M<n>: <title> (YYYY-MM-DD)

**Results:** [`perf/results/<date>-m<n>.md`](../perf/results/<date>-m<n>.md)

**Surprises:**
- What didn't go as expected, and what it taught us. Numbers only where the surprise needs them; the rest are in the results note.
-->

## M0: Empty GPUI Kit shell on the web (2026-09-23)

**Results:** [`perf/results/2026-09-23-m0.md`](../perf/results/2026-09-23-m0.md)

**Surprises:**
- `wasm-opt` rejected the release wasm ("Atomic operations require threads") until we passed `--enable-threads`. `wasm_thread`'s atomics end up in the binary even on the single-threaded platform. Browsers accept atomics on non-shared memory.
- No `gpui_kit::open_window` in 0.6.4 (the skill docs describe a later API). The window root is `cx.open_window(...)` returning `Root::new(view, …)`.
- In 0.6.4, `Theme::change`'s `.SystemUIFont` probe (`theme/system_font.rs`) skips itself when no fonts are installed, so init may no longer panic on an empty font database. We still load fonts before init, as the rule says, because the first measured text needs the family either way.
- The debug wasm is 128.6 MiB. Dev loads are slow (~2–4 s to first frame) but fine. If it becomes painful, try `opt-level = 1` for dependencies in `[profile.dev.package."*"]`.
- **Headless DPR emulation breaks GPUI's canvas sizing.** gpui-pre-web sizes the backing store from `ResizeObserver`'s `device-pixel-content-box`. In headless Chromium with `deviceScaleFactor: 2`, that box reports CSS pixels while `devicePixelRatio` is 2, so GPUI draws 2× layout into a 1× backing store. `--force-device-scale-factor=2` does the reverse. Playwright's Firefox `deviceScaleFactor` loses DPR after `setViewportSize`; the `layout.css.devPixelsPerPx` pref is consistent. The M0 screenshots from the first run show it: Chromium's text was twice WebKit's size. This blocks the protocol's reference run (headless Chromium at DPR 2) and is a pending M1 decision.
- `build.rollupOptions` is a deprecated alias in Vite 8 (Rolldown). `onwarn` goes in `build.rolldownOptions`.
- The wasm is big: 2.6 MiB brotli for an empty shell. That's the M1 baseline to beat. Obvious candidates: `opt-level` s vs z, font subsetting, and checking what gpui-component's `init` pulls in (all components' actions and keybindings).

## M1: First-paint baseline and perf overlay skeleton (2026-09-23)

**Results:** [`perf/results/2026-09-23-m1.md`](../perf/results/2026-09-23-m1.md)

**Surprises:**
- **M0's first-frame mark was right on WebGL2 only by luck.** GPUI's window starts at 0×0, so `open_window`'s synchronous draw shows nothing. The first real draw happens in gpui-pre-web's `ResizeObserver` callback, which renders and presents synchronously. With WebGPU it can happen in GPUI's rAF instead, and GPUI first presents an empty frame there. The M0 mark (a rAF requested from the first render, via a spawned task) landed a frame late on WebGPU. Requesting that rAF synchronously made it a frame *early* on WebGL2. The fix is a microtask queued by the first render with a real viewport. It runs right after the callback that presents. The probe in `perf.ts` found both bugs: it hooks WebGL2 draws and WebGPU submits and checks the mark against them on every run. My first two versions of the probe were wrong too: "within 8 ms of the first GPU call" fails when a long callback is still one frame. The right check is a window from a GPU task's last call to its microtask checkpoint.
- **Headless DPR 2 took one line.** Deleting `ResizeObserverEntry.prototype.devicePixelContentBoxSize` makes gpui-pre-web use its Safari path, which is consistent under emulation. So the M0 blocker didn't need headed runs or a `shared/` patch.
- **`vite preview` doesn't compress.** It served the 9.5 MB wasm raw, which would have made the throttled run meaningless. Brotli quality 11 on the wasm takes 19 s, so it's cached by content hash and filled by `asset-sizes.ts` during the build.
- **Noise is close to the budget.** Reference medians for one config across the session ranged 170–191 ms (±6%), against a 10% budget. M2's "within 5% of baseline" check will need more runs or several interleaved A/B passes to be meaningful.
- GPUI logs `[WARN]` lines on WebGL2 ("Dual-source blending not available…"). The perf suite ignores GPUI's own warnings but fails on browser warnings, like an unused preload or an `instantiateStreaming` fallback.
- The Cmd+Shift+P toggle works without clicking the canvas first; gpui-pre-web's input mirror has focus from load. Firefox on macOS keeps Cmd+Shift+P for a private window, so the docs point to Ctrl+Shift+P or `?perf` there.

## M2: DuckDB in a worker, prefetched after first paint (2026-09-23)

**Results:** [`perf/results/2026-09-23-m2.md`](../perf/results/2026-09-23-m2.md)

**Surprises:**
- **A failed engine load hung the UI forever.** The negative control (block DuckDB's wasm or worker in Playwright) caught it: DuckDB-Wasm never rejects `instantiate` when its worker dies. The worker fetches its wasm in a promise nothing awaits, so a failed fetch is just an unhandled rejection inside the worker. Fix: run DuckDB's worker script inside a small classic worker that reports unhandled rejections as errors, and race `instantiate` against the `Worker`'s `error` event. The wrapper had to be a blob: URL: as a Vite worker entry, Vite's dev server serves it as an ES module, which can't `importScripts`. Both controls now run in `just tycho engine`.
- **`perf.ts` measured the wrong wasm.** It took the first `.wasm` in `dist/assets` as the app's, and with DuckDB in the build that became DuckDB's 5 MB wasm. The size budget would have compared the wrong file. It now picks `tycho_bg-*.wasm`.
- **The protocol matters for engine timing.** Playwright's default Chromium (the old headless shell) loaded DuckDB about 3× slower (~1970 ms) than `channel: 'chromium'` (headless=new, ~620 ms). `engine.ts` uses headless=new, like `perf.ts`.
- **`range(1e10)` doesn't bind in DuckDB** (`1e10` is a DOUBLE). The long query is `range(10000000000)`.
- **Firefox cancels in ~97 ms in the release build**, every run, but 0.6 ms against the dev server. It's under the 200 ms budget; the cause is unknown (likely where the cancel lands in DuckDB's poll slice). Worth a look if M4's scrolling cancels feel slow in Firefox.
- The decoder matched DuckDB's real output for all 17 test columns on the first try; the unit tests against arrow-rs-written streams had already caught the two bugs. One: Rust's `Display` for `f64` writes 1e300 as 301 digits, so floats print with `Debug` (shortest round-trip, with an exponent). Two: float32 must stay `f32`, or 0.1 prints as 0.10000000149.
- Playwright traces record no network unless `snapshots: true`.
- **Parquet isn't built into DuckDB-Wasm.** Only `core_functions` is statically linked. The first Parquet call silently autoloaded the extension from extensions.duckdb.org, which the self-hosting rule forbids and which would have made M3 depend on a third-party CDN. The code review caught it; autoload is now off, and M3 self-hosts the extension.
- **The code review found gaps the tests didn't:** a cancel during the result-fetch phase was ignored; a worker dying after load would hang its queries; `registerFile(url)` accepted a 404 (and Vite's SPA fallback answers every unknown path with `index.html` and a 200); the reader's offset math could wrap on wasm32's 32-bit `usize` (the native tests run 64-bit); and the traced perf run counted toward the median. All fixed; see `DECISIONS.md`.
- The engine JS chunk (38 KiB br) carries apache-arrow, which DuckDB's JS API imports but Tycho never calls. It loads after first paint, so it only costs engine-ready time. It could be trimmed later.

## M3: Asteroid sample over HTTP (2026-09-24)

**Results:** [`perf/results/2026-09-24-m3.md`](../perf/results/2026-09-24-m3.md)

**Surprises:**
- **Playwright doesn't see DuckDB's requests** (sync XHRs inside its worker). Its network log showed one "200, whole file" request that the server never sent. Bytes are now counted at the server, with a counting proxy in `perf/sample.ts`.
- **The M3 transfer check can't hold as written.** "Footer + first row group < 2%": row group 0 is 9.5% of the file at 122,880 rows per group, and a `LIMIT 50` pulled ~5.5 MB with readahead. It passes for M3 only because M3 shows no rows. It's now an M4 decision (row-group size, ~20k rows for 2%).
- **WebKit lays the first frame out before the window's real size:** the button's first bounds were off-screen (−91, 1271) at 1440×900. My first early-click runs "failed" in WebKit because the harness clicked there. It may affect what WebKit's first-frame mark means; check before quoting WebKit TTFP.
- **`execFileSync` from a script that hosts the preview server deadlocks it.** The A/B harness hung until it used async `execFile`.
- **The CSV fixture defeats DuckDB's sniffer:** the tricky rows come after 1.5M quote-free rows, so auto-detect picks no quote character. Good for M6: the CSV path can't rely on sniffing a prefix.
- **The code review found what my checks couldn't:** autoload of an extension we don't host got Vite's `index.html` as "wasm"; the byte count skipped requests still streaming at the frame, the exact shape of the bug M3 found (it now has a negative control); R2's clamping was verified only in Miniflare. All fixed; see `perf/results/2026-09-24-m3.md`.
- **The load average (5–12) made the first budget check fail** at 222 ms. The A/B is the tool for telling load from regression; a single protocol run on a busy machine isn't.

## M4: Virtualized table over paged queries (2026-09-25)

**Results:** [`perf/results/2026-09-25-m4.md`](../perf/results/2026-09-25-m4.md)

**Surprises:**
- **DuckDB-Wasm's readahead sets a 1.39 MB floor per page read.** `WebFileSystem` reads sequential regions in growing requests (16 K, 64 K, 256 K, 1 M), and no `db.open` option or Parquet setting changes it. So the M3 goal "first rows under 2% of the file" can't hold for a 38 MB file at any row-group size. On Fast 4G that ramp is four round trips, ~2.1 s per page.
- **A scrollbar drag's stale page reads blocked the page it ended on.** Cancel can't stop a read already in DuckDB's worker, which uses sync XHRs. The throttled jump took 4.3 s, one stale read plus the real one. Waiting for the pointer to rest brought it to 2.2 s, and the reference jump from 184 to 133 ms.
- **Headless DPR 2 halves Playwright's wheel deltas.** `mouse.wheel(0, 1000)` arrives as `deltaY` 500. The first sweep and protocol run flung at half speed. That surfaced only as an intermittent "didn't reach the last row", and it had made 4096-row pages look better than they are. `harness.ts`'s `wheel()` corrects for it.
- **Two failing loads of one extension at once crash DuckDB-Wasm** ("table index is out of bounds") without a worker error, and every later query hangs. The M3 retry check caught it when a click raced the prefetch, in 4 of 8 runs. It likely predates M4; the bigger footer made the race more likely.
- **A quick click on the scrollbar left the drag on.** The drag's move and release listeners were registered at paint, and only while dragging, so a release in the same frame as the press was missed. Playwright's WebKit showed it first; a negative control shows it in Chromium and Firefox too. The listeners now register every frame.
- **Memory:** wasm plateaus at the page-cache budget plus ~21 MiB of allocator slack, and doesn't keep growing over 5 passes. Wasm memory never shrinks. The live JS heap is ~4 MiB, but without a forced GC it swings ~20 MiB between identical passes, so the check forces one.
- **The bigger footer** (52 row groups instead of 13) costs the M3 click → schema ~20 ms (108 ms, budget 300). Bytes before the schema rose from 34.8 KB to 90.8 KB.

## M5: Drop a Parquet file (2026-09-27)

**Results:** [`perf/results/2026-09-27-m5.md`](../perf/results/2026-09-27-m5.md)

**Surprises:**
- **Our own row-group size was the slowest layout for a local 1 GB file.** First measurement: first rows 2.66 s at 30,720-row groups vs 0.59 s at 122,880 and 0.48 s at 1,048,576. M4 picked 30,720 for HTTP, where the readahead's bytes dominate; locally, per-row-group CPU does.
- **A `file_row_number` filter doesn't prune row groups.** Each page query sets up every row group's column readers: ~0.4 ms per group with 19 columns, whatever the page size. That's ~20 ms on the M4 sample, invisible there, and ~490 ms at 1,378 groups. Native DuckDB 1.4.5 does the same. It isn't fixed here; it's carried to M7, where Gaia (25 M rows) picks its row-group size.
- **DuckDB re-parsed the footer on every query.** The metadata cache is off by default, and a plain `SET` is per connection; each of our queries has its own, so the first try changed nothing. With `SET GLOBAL`, a metadata query on the 1 GB file went from ~165 ms to 1–2 ms.
- **Round-robin query slices tripled first rows.** DuckDB-Wasm interleaves every pending query, so the visible page finished only when its two prefetch neighbours did. Holding prefetch until the visible pages are in also cut M4's jump to 90% from 133 to 92 ms.
- **The file dialog needed no workaround in any engine.** The expectation was that Safari would refuse `input.click()` outside a "real" click handler; GPUI's synchronous dispatch was enough.
- **The code review found a fix I'd reported but never landed** (a stale notice after a sample open): my edit script printed the change and never wrote it. Check a change is in the file before reporting it. The review also caught a failed open leaving queries running, a failed page blocking prefetch, and that parsed footers now stay in the worker for the session (recorded as a known cost).
- **A script bug looked like a focus bug.** The memory check hung after Home, which looked like the page had no keyboard focus after a drop. It did; Home landed on cached pages, so the viewport never went unfilled and no `tycho:viewport-filled` mark came. The check now waits on what the table shows.

## M6: Drop a CSV with progressive loading (2026-09-30)

**Results:** [`perf/results/2026-09-30-m6.md`](../perf/results/2026-09-30-m6.md)

**Surprises:**
- **DuckDB's sniffer reads only the head.** The asteroid CSV quotes nothing until its last 8 rows, so the sniffer picked *no* quote character, and the file failed to parse at line 1,567,525: even native DuckDB can't read the fixture with defaults. Its types were wrong too: `pdes` is numeric for 895,910 rows, then "1988 PF1". Tycho forces RFC 4180 quoting, and widens a column to text when a chunk's value doesn't fit (the error names the column; a failed `CREATE TABLE` leaves nothing behind).
- **The append stalls weren't what they looked like.** They weren't GC (40 ms in total over the trace), not wasm memory growth (pre-growing the heap changed nothing), and not parsing (parsing without storing ran a steady ~45 ms per 8 MiB). They were deterministic, at the same chunks every run, inside DuckDB's table append. They weren't explained further; one table per chunk sidesteps them.
- **A page read sent during a `CREATE TABLE AS` waits for it to finish.** M5 found DuckDB-Wasm round-robins query slices; this statement doesn't share. That set the 200 ms chunk target.
- **Throughput depends more on layout than on parsing.** DuckDB parses this CSV at ~190 MB/s. One whole-file `CREATE TABLE AS` stores it at 131 MB/s, compressed per-chunk tables at ~68 MB/s. The price of progressive loading plus compression is about half the throughput. First rows come in 0.2 s rather than after 8 s.
- **The code review found a leak my checks couldn't see.** The supersede check replaced a CSV only *while it loaded*, where the task drops its own tables; once a load finished, the task was gone, and replacing the file left its ~300 MiB in DuckDB. The check now replaces a loaded CSV and a stopped one too. The review also caught a real-world format bug for each assumption: a `rowid` column hides DuckDB's own, and a stray `12"` would have made the rest of a file one "quoted" chunk. The `formats` check generates each.
- **Throttled, the load costs frames.** At CPU 4× a fling during the load reaches 33–50 ms p95 and 66.7 ms at worst (16.7 / 33.3 ms without a load, M5). The budget is the reference run's, which holds at 16.7 ms. Carried to M7 with the per-frame work time to find out why.

## Upgrade: gpui-kit 0.6.4 → 0.7.1 (2026-10-07)

**Results:** [`perf/results/2026-10-07-gpui-kit-0.7.1.md`](../perf/results/2026-10-07-gpui-kit-0.7.1.md)

**Surprises:**
- **A full perf run right after the bump read +6% TTFP. It was load.** A single before/after pair minutes apart under a load of ~4 isn't a comparison. Alternating the builds (after, before, after, before) showed no difference.
- **The overlay code is now linked whether or not it's used.** 0.6.4 made the app render the layers (+26.4 KiB in M0). 0.7 registers per-window presentation for every component in `Root` and cost +31.2 KiB more, though Tycho opens no dialog yet.
- **The perf overlay now sits under dialogs.** It's drawn inside the shell, and `Root` draws its overlays above the shell. M7's observation panel should account for that if it ever needs to cover a dialog.
- One web gotcha is gone: the skill docs' `open_window` now matches the pinned API. Another is fixed upstream but untested here: Input's context-menu Paste falls back to an async clipboard read (#3244). Tycho has no text input until M7's jump to row, which checks it. File drops are still swallowed by gpui-pre-web 0.3.8.

## M7 part A: Observation panel (2026-10-07)

M7 is split into five parts, one session each (`milestones.md`, M7). Part E writes the milestone's full entry; this one covers part A.

**Results:** [`perf/results/2026-10-07-m7-panel.md`](../perf/results/2026-10-07-m7-panel.md)

**Surprises:**
- **The frame interval hid the real cost of scrolling.** Both a fling and a steady scroll pin at 16.7 ms. Work per frame shows the steady scroll at 12.7 ms p50 and 15.1 p95, ~1.6 ms from a dropped frame, while the fling (mostly placeholders) is at 5.2. Loaded rows are what's expensive; part B checks whether that's cell formatting.
- **js-sys's `Atomics::load_bigint` passes its index as a BigInt, which `Atomics.load` rejects.** The JS exception unwound through a GPUI update, and every later `cx.update` panicked "RefCell already borrowed". The first error in the log was the real one. Tycho declares its own `Atomics.load` binding with a number index.
- **A `check` at 194.9 ms against a 195.0 ms limit was load, not the panel** (load 4–7). The interleaved A/B put master at 195.8 ms under the same load.
- **Under CPU 4× throttling, work per frame is ~4× the reference but the interval p95 stays 16.7 ms.** Throttled work times compare with each other, not with a 60 Hz frame.
- **A cached GPUI view saves its own render, not the frame.** Notifying it marks every ancestor dirty, so each 4 Hz refresh redraws the whole window, and a hidden panel that kept notifying redrew the app for nothing (code review). The panel now notifies only while it's visible, and says that its frame rows include the frames its refreshes draw.
- **The code review caught swapped legend colors** that the screenshots missed: `cargo fmt` had rewrapped the sparkline's call, so a text replacement changed only the legend. The sparkline and legend now share one color definition.
- **DuckDB's worker leaves room for counting.** Its main handler is `globalThis.onmessage`, set during `importScripts`, so a listener the wrapper adds first can take our own message (`stopImmediatePropagation`) before DuckDB sees it. Its reads go through `XMLHttpRequest` and `FileReaderSync` on `File.slice`, so wrapping those three counts every byte.

## M7 part B: Gaia sample (2026-10-07)

**Results:** [`perf/results/2026-10-07-m7-gaia.md`](../perf/results/2026-10-07-m7-gaia.md)

**Surprises:**
- **The readahead doesn't stop at 1 MB.** M4 saw 16 K/64 K/256 K/1 M and called 1.39 MB the floor. It keeps growing ×4 (4 M, 16 M) while reads stay sequential, so bytes per page jump in steps with the row-group size: 5.6 MB for Gaia at 30,720 and 61,440 rows, 22.4 MB from 122,880. The row-group choice became "the biggest group under a step", not a curve.
- **A filter pushdown can't help a sky-sorted catalog.** Every HATS partition holds every magnitude, so keeping 2% of Gaia meant reading 100% of its columns. Keeping one extract per partition made every later build local (4–5 s).
- **The source has duplicates.** 17,842 identical rows inside two HATS partitions. The distinct count matched the ESA archive's to the row. Without the archive check they'd have shipped.
- **Part A's own hypothesis was wrong.** Its note guessed that loaded rows cost more than placeholders because of cell formatting. Timed alone, formatting is 0.075 ms of a 13 ms draw; the cost is text layout and drawing.
- **A wrong number came from a script, not the app.** The first Gaia runs read 21 ms of steady-scroll work against 12.7 in a probe. It took a bisection to find: since part A, the panel covers the scrollbar's bottom, so the script's drag after a fling pressed the panel, and the "steady scroll" wheeled against the last row. Its memory pass hung for the same reason. The script now checks where the scroll starts. A visitor hits the same wall (part D).
- `rows += await …` in a pool of concurrent jobs loses updates: the fetch's progress log read 4.6 M rows when the extracts held 36.9 M.

## M7 part C: Jump to row (2026-10-08)

**Results:** [`perf/results/2026-10-08-m7-jump.md`](../perf/results/2026-10-08-m7-jump.md)

**Surprises:**
- **One single-line input links three editors.** gpui-kit's `Input` element dispatches over its single-line, textarea, and code-editor states, so all three engines come along: search panels, LSP sync, completion lists, ropey. That's 194 KiB brotli for a box that takes digits, the largest single addition since M1. gpui-base's own `Input` element renders only the single-line state: with the menu rebuilt in 30 lines, it costs 88 KiB, and the menu is 2.1 KiB of that. The bulk was never the features we use.
- **Cmd shortcuts are compiled out of the web build.** gpui-kit gates them on `target_os = "macos"`, which wasm never is, so a Mac user's Cmd+A did nothing and their next Backspace ate one character. Cmd+V worked anyway, because an unbound Cmd+V falls through to the browser's paste event. That's also why `shared/` must not bind it: the `Paste` action reads the clipboard asynchronously, behind a permission.
- **A fix can show up as a wrong label.** The first Cmd bindings worked, but a screenshot of the context menu read "Win+A": a menu shows an action's latest binding, and wasm spells Cmd "Win". Binding them before `gpui_kit::init` fixed it. None of the checks would have caught it; only the screenshot did.
- **Focus restore runs after the frame that lost focus.** GPUI's focus-lost listeners run in the frame's focus phase, after render, so the published state said `null` for one frame. A check that read it once failed one run in two, and an instrumented counter showed the restore landing every time. The listener now notifies, and the check waits for the restored frame.
- **The panel trap from part B came back on the first try.** The focus check clicked the scrollbar track's center to focus the table, and that's under the open panel. Scripts now check targets against the panel's published bounds, and they focus the table through a jump.
- **The budget had already run out.** After the change, `check` read 196.5 ms against its 195.0 limit, but HEAD read 194.9 right after. Today's machine sits ~10% above the September baseline before any change, so a +3.4 ms change fails or passes on noise. A/Bs against HEAD in the same session are what separate the change from the machine. The decision: keep 195.0 as the target, accept part C's +3.4 ms, re-record the baseline when the machine is quiet, and win back the throttled +101 ms with part E's placeholder shell.
- **A focus fix can steal focus.** Tracking focus on the workbench's root, so lost focus had somewhere to go, also made the root take focus on every press that reached it: a click on the header strip took the table's arrow keys (code review). GPUI focuses a tracked element on mouse-down unless a listener that runs first prevents it. The root now prevents its own, and `jump.ts` presses the header and checks ArrowDown still scrolls; without the fix that check fails.
- **Jumps back to row 1 are always cached.** Its page stays in the 64 MiB cache after the middle and last jumps, so there's no fill to time. The script counts those jumps as cached instead of timing them.

## M7 part D: Hardening (2026-10-08)

**Results:** [`perf/results/2026-10-08-m7-hardening.md`](../perf/results/2026-10-08-m7-hardening.md)

**Surprises:**
- **DuckDB-Wasm lost rows without an error.** Past ~2.1 GiB of in-memory tables (its `memory_limit` says 3.1 GiB), `CREATE TABLE … AS` answered normally with empty tables: an 8.6 GB CSV reported "done" with 8.8 M rows missing. The plan expected the tab to run out of memory, loudly. The guard checks DuckDB's memory after every chunk and treats an empty chunk as out of memory.
- **One failed read breaks a file for good.** After a dropped connection, every later read of those bytes failed with a Thrift error, online, after re-registering the same URL under the same name, and with the external file cache off. Only a new SQL name read again. The first fix (same name) passed a probe that re-registered before anything re-read the bytes, and failed in the app, which re-registers after.
- **The planned fix measured as nothing.** In-flight tracking was meant to keep a replaced file's cancelled reads out of the next open, and part A's review thought they leaked into its "Read". A build without the wait read the same bytes and the same first rows. DuckDB's worker runs messages in order, and every queued poll was posted before the next open's. The negative control is what showed the check had no power, and the code went.
- **Unregistering doesn't free a footer.** `dropFile` and toggling the metadata cache left DuckDB's memory exactly where keeping the files did, to the 0.1 MiB, over 20 opens.
- **A stopped engine restarted itself, unseen.** The bridge forgot the dead worker as soon as it died, so the next stray page read started a new engine without the Parquet extension, and the app showed "ready". A check that counted engine starts between the stop and Retry caught it. The bridge now forgets an engine only after it has told a call that it stopped.
- **A rate limit can strand rows.** A 5 s guard against re-registering in a loop dropped the failure that came during it, and rows in view never retry by themselves. The guard now schedules the next try instead of dropping it.
- **The panel trap, a third time.** Retry, placed after a long status line, sat under the open panel and couldn't be clicked. It's now first in the centered row. The panel itself now keeps clear of the scrollbars.
- **Part B's "wheel at the end still redraws" was the panel.** With the panel closed, wheeling against the last row draws nothing. With it open, its 4 Hz refresh is a ~20 ms whole-window draw.
- **The scanner window wasn't the CSV fling's cost.** 1 MiB, 256 KiB, and 64 KiB gave the same frames during a throttled load. The long tasks are frames that take ~10 ms more work while loading; carried.
- **The code review found the stray-restart bug still open** behind its own check. Rust heard of a stopped engine only through a call whose future someone still awaited, and an open replaced mid-flight drops its futures. Every call's answer is now watched. The new check for that case passes without the fix too (the stop reaches Rust another way in that sequence), so the fix rests on the code path, and the results say so.
- **Chromium remembers a failed dynamic import.** Retry after the engine chunk failed to download failed at once, with no request. The review guessed it, and a check blocking the chunk proved it. The bridge now imports it again under a new query.
- **`check` failed twice after the review fixes, at 203 ms. It was load.** An interleaved A/B in the same minutes read this change at 193 ms and HEAD at 203.

## M7 part E: Close-out (2026-10-08)

**Results:** [`perf/results/2026-10-08-m7-close-out.md`](../perf/results/2026-10-08-m7-close-out.md)

**Surprises:**
- **The decision the plan expected to be close wasn't.** On Fast 4G the HTML arrives at 171 ms and the 2.8 MiB of wasm keeps the canvas blank until 3.7 s; an HTML copy of the shell paints 63 ms after the HTML. 3.46 s of blank page is the biggest number M7 has moved, and it moves without touching TTFP, so the metric the repo is built on never saw it.
- **The font can't be shared for free.** GPUI gets its font bytes through `fetch`, so the preload is `as=fetch`; CSS `@font-face` needs `as=font` and won't reuse it. A placeholder in Plex downloads Plex twice on the slow link it exists for.
- **The suite's first failure was the check.** The panel's wasm memory read 1.3 MiB under the script's in 2 of 10 throttled runs: the script read memory up to 250 ms after the refresh, while pages arrived. Wasm memory only grows, so reads just before and just after the refresh bracket what the panel saw.
- **The helpers had already agreed.** Part A's review found three mark readers disagreeing on first vs last entry; part D's Retry work had moved the outlier to "last" for its own reasons. Merging them changed no number, and cost 1.8 KiB.
- **A blocked event loop looks like a dead server.** The first A/B harness started the preview servers and ran `perf.ts` with `execFileSync` in the same process: every navigation timed out. The children must run async.
- **`check` failed again on the machine:** 201.6 ms, and HEAD read 197.1 in the interleaved A/B (this change 199.8). Three parts in a row now, the September baseline is the problem; today never got below load 2 to re-record it.
- **The code review found the suite trusting stdout.** It scraped `FAIL` blocks from each script's stderr, and `csv.ts` prints `N failure(s):` instead, so a failing CSV part would have kept one line of its failures. Each script now writes its `failures` into its results, and the suite reads them there. The review also caught the panel's new memory row clamping the panel's value into the bracket and comparing it to itself (it couldn't fail; now a range check, said as such), and the placeholder A/B timing with FCP, which the protocol rules out (now Element Timing: same numbers).
- **A worktree on a shared `target/` shipped HEAD's wasm.** The A/B build in a worktree overwrote the main tree's cargo fingerprints, and the next release build called itself fresh: same hash as HEAD's. Caught only because the hash matched the worktree's. Measurements before it were safe (built first); the trap is in CLAUDE.md's perf gotchas.
- **The manual check found what the suite couldn't.** Safari and Firefox passed everything, including a fling through the largest CSV as it loaded. But on Gaia, numbers wider than their column were cut at the front with no ellipsis: right-aligned cells spill left, so `45.12345678901234` can read as `5.12345678901234`. Every scripted check reads values through the bridge, never the drawn text, so none could see it. Part F fixes it and adds a check that compares shown text with values.

## M7 part F: Cell overflow (2026-10-09)

**Results:** [`perf/results/2026-10-09-m7-cells.md`](../perf/results/2026-10-09-m7-cells.md)

**Surprises:**
- **`.truncate()` was on every cell all along.** GPUI cuts text only when the text node's width is definite, and a flex item's isn't: it's measured at its full width. The fix was taking the flex off, not adding truncation.
- **Measuring first was the wrong plan.** Sizing each column to its widest value in the first pages covers only those pages: a jump, a sorted file, or a later CSV chunk shows wider ones. Rounding to a budget has no such gap, and costs a float format per too-long double instead of a measured page.
- **Parquet can't hold a HUGEINT.** DuckDB writes one as DOUBLE, and the CSV sniffer never picks it, so the integer middle cut is a fallback no source reaches today. The fixture tests a 38-digit DECIMAL instead.
- **CJK draws as boxes.** The fixture's Japanese column showed only tofu: the canvas has Plex (Latin, Greek, Cyrillic) and emoji. Not part F's, but a visitor's dropped file will show it; it's in the README's canvas tradeoffs.
- **The first negative control proved nothing.** `cargo fmt` had reflowed one match arm, the patch missed it, and the "old cells" build still rounded. 1,722 rounded doubles in the control's output gave it away; a control has to show it's the control.
- **The code review found a crash the checks couldn't.** A text value with a line break (a quoted CSV field) reached `shape_line`, which debug-asserts there's none: a debug build would abort on hover, and a release build showed one line with no "…" and no tooltip. Cells now show line breaks as `¶`. It also found a DECIMAL end cut losing the magnitude (now a middle cut), a tooltip that never came for a cell whose page landed after the delay, and a fixture branch that never rounded: DuckDB adds `0.1 + 0.2` as DECIMAL, exactly.
- **`max_w` on gpui-kit's `Tooltip` doesn't wrap its text.** It lays the text out in a flex row, so a long value drew as one line across the table, and in the dark theme it read as one more row (manual check). The content is now a width-capped block, with `shadow_lg`.
- **Root's tooltip layer is crate-private** in gpui-kit 0.7.1, so the table draws gpui-kit's `Tooltip` view itself, positioned by gpui-base's public `TooltipPositioner` in a `deferred`. It doesn't get the slide-in animation.

## M7 part G: Static placeholder shell and theme toggle (2026-10-09)

**Results:** [`perf/results/2026-10-10-m7-placeholder.md`](../perf/results/2026-10-10-m7-placeholder.md)

**Surprises:**
- **Every DPR 2 check passed while a DPR 1 screen jumped.** GPUI and the browser round half-pixels in opposite directions: half a CSS pixel at DPR 2, invisible; a whole one at DPR 1. A headed window, opened at the screen's real scale, showed it at once. The checks now run at both.
- **An inlined font still races the first paint.** A `data:` URL decodes asynchronously; Chrome sometimes painted the placeholder laid out in the fallback font's metrics (text invisible under `font-display: block`), then re-laid it out. `document.fonts.check()` said true before that paint. The first steadiness control missed it because the race is timing-dependent; serving the font 300 ms late made both arms deterministic.
- **The same font isn't the same text.** GPUI measures glyphs its own way (a label ~1 px narrower than Chrome's), rasterizes them itself (crisper, ~2 px lower at DPR 1), and rounds line heights to device pixels, half down. Boxes can match exactly; glyphs can't. Skeletons for the buttons and a fade for the rest beat any amount of nudging, and the nudges came out.
- **GPUI's layout rule was readable from outside.** Sampling the published button bounds over window heights 900–906 at DPR 1 and 2 gave it directly: line heights rounded to device pixels, positions of exactly x.5 rounded down. Copying it took four lines of script and a −0.03 px nudge.
- **The first comparison metric couldn't see real errors.** A whole-image differing share had a noise floor of 0.21% and moved 0.05% for a 1 px shift; a wrong title bar height didn't register. Splitting it by region (text and icons as ink boxes, skeletons as edges, the rest as shift-tolerant surfaces) and setting every limit from a negative control fixed that. Twice the controls showed a metric was being satisfied by noise (ink color, then a loose mass limit) rather than by the control.
- **A placeholder that costs nothing still moved TTFP,** through the wasm: the icon toggle cost +11.9 KiB where the same toggle as a text label cost +1.9 KiB, though the two SVGs are a few hundred bytes (likely GPUI's SVG path linking in; not profiled). The four-way A/B (HEAD, no placeholder, no pulse, full) is what separated them.
- **"Step away" isn't quiet.** With the usual apps open and nobody at the keyboard the load sat at 2–4 and TTFP at 195–210 ms; a baseline taken then (210.3) was thrown out. With them closed (load under 1) it read 195.3, matching the interleaved A/B. The September baseline (177.3) was a quieter machine, not a faster build: `check` had been failing on that for four parts. Re-recorded; `check` passes at 194.2. The re-record also caught a flake in part G's own check (the panel's placeholder row, filled when its mark arrives late).

## M8: Deploy to Cloudflare (2026-10-10)

**Results:** [`perf/results/2026-10-10-m8.md`](../perf/results/2026-10-10-m8.md)

**Surprises:**
- **Cloudflare's compression undid the budget.** Every local number assumed br at quality 11, which the preview server serves. Cloudflare compresses on the fly at a low level and picks zstd when Chromium offers it: the app wasm grew by a third on the wire, and the throttled TTFP gap to local (+1.1 s) was almost exactly that extra megabyte at Fast 4G. Static assets can't serve precompressed files; running the Worker first for the build can, at ~5 ms.
- **The zone injected a script.** Cloudflare Web Analytics added `beacon.min.js` to the HTML, which loaded before first paint and failed every cold run. curl never saw it (it was injected only into what Chromium got), and `Cache-Control: no-transform` on the page stopped it whatever the zone's settings.
- **"Within 15% of local" was a zero-network comparison.** 15% of 195 ms is one TLS handshake. Splitting TTFP at wasm ready showed where production's time goes, and that the app's own part didn't move at all. The same held for first rows: ~8 sequential range requests per first page, each a round trip.
- **R2 is the slow hop, not the Worker.** A range from R2 took 55–125 ms, a static asset 20–35. The edge cache (keyed by the file's SHA, so stable names stay safe) halved first rows; the first visitor at a data center still pays R2.
- **A string export broke `wrangler dev` but not production.** workerd treats every named export of the Worker module as an entrypoint; exporting a constant made the local runtime refuse to start, while the deployed Worker ran. The suite's local panel part caught it; Worker modules now export only functions.
- **Small Cloudflare details each cost a check run:** HEAD loses `Content-Length` on an encoded response (count a raw GET's bytes), a new version takes seconds to reach the edge (the deploy's check retries), and `git grep workers.dev` matches `workers_dev` (the dot is a regex; use `-F`).
- **Measurements against production move with the link.** The same build read 304.8 and 327.2 ms TTFP an hour apart; interleaving every production run with a local one is what kept the comparison honest.

## M9: Extract the table component and the DuckDB engine (2026-10-13)

**Results:** [`perf/results/2026-10-13-m9.md`](../perf/results/2026-10-13-m9.md)

**Surprises:**
- **An event can carry a mark that must sit in render.** The first-rows mark was set in the table's render so it would land right after the frame was presented. GPUI flushes the effects of an update after the draw and the present, in the same JS task, so a host's subscriber marking from an event lands in the same microtask checkpoint, 0.005–0.045 ms later. The probe `perf.ts` uses for first paint couldn't see that difference; a next-task boundary (a `MessageChannel` message) could, and is now `table --browsers`' check.
- **The load average isn't a quietness gauge on macOS.** It counts runnable threads: this M1 idled at 1.6–2 with only a terminal and Claude Code open, and the benchmark itself raises it. An interleaved A/B's own spread says whether a run resolves 3%; the A/B now gates on that.
- **`use gpui_kit::*` shadows `#[test]`** with gpui-kit's own `test` attribute ("recursion limit reached while expanding `#[test]`"). A test module beside GPUI code imports by name.
- **`--only` takes one part.** `csv --only fixture,supersede,browsers` matched nothing, ran nothing, wrote an empty results file, and exited 0; the 1-second runtime gave it away.
- **The pre-M9 build couldn't be clicked by the new harness:** it published `__tychoTargets`, which part A renamed. An A/B that clicks needs the old name aliased.
- **The A/B wrote a home-directory path** into four committed results files (`--ab`'s absolute dist path). The script now records it relative to the repo; the pushed history keeps the old ones.

## M10: `trim-paths`, no home paths in the shipped wasm (2026-11-01)

**Results:** [`perf/results/2026-11-01-m10.md`](../perf/results/2026-11-01-m10.md)

**Surprises:**
- **The paths were nearly free on the wire.** 1,015 of them came to 42.9 KiB after wasm-opt but only 0.4 KiB brotli, so the wasm budget could never have caught them; only a search of the bytes does.
- **A home path in a check's search term needs its trailing `/`.** Without it, a builder whose home is `/root` would match every trimmed `src/root.rs` (gpui-kit has one) and fail a clean wasm (code review).

## Research: a density plot linked to the table (2026-11-10)

**Results:** [`perf/results/2026-11-10-plot-research.md`](../perf/results/2026-11-10-plot-research.md)

**Surprises:**
- **"The cost is the grid's, not the rows'" was half right.** It's true of the drawing and false of the query: a bin reads two columns of every row, 165 MB of Gaia's file. The columns' sizes are in the footer, a one-line query that would have said so before any design was written.
- **DuckDB kept the asteroids' bytes and not Gaia's.** After one scan of the 38 MB file every later query read nothing from the server; on the 1.5 GB file every query read its 281 MB again. A design tried only on the default sample would have looked finished.
- **A column scan costs about three requests per column chunk,** because the readahead starts over at each chunk: 155 requests for the asteroids' two columns and 2,448 for Gaia's. The row groups sized for the table's paging are what a scan pays for; the same two columns in a file with large row groups read in 5 and 15.
- **A sparse box is the sorted page again.** One page of 1,652 selected stars read 945 MB: its rows fall in every row group. The `sort` research had already measured this shape, from the other side.
- **The image was free.** `paint_image` on a held grid, cropped and scaled differently every frame, cost what an empty frame does within a few tenths of a millisecond, and +2 KiB of wasm: everything it needs already links.
- **Half of the spike's first "new grid" number was the test data.** The grid was seeded inside the frame (two `exp` a bin): 10.2 ms at 512², 4.9 once the grids were made before the first frame. Time the thing, not its fixture.
- **A worktree with no `node_modules` and no local R2 could still measure:** a copy of the main checkout's built `web/dist`, a 60-line server answering ranges with the two headers, and the bridge through `?bench`. No `wrangler dev`, so nothing shared with the other checkout was written.

## M11 part A: the measurements retired (2026-11-23)

No results note: the part measured nothing.

**Surprises:**
- **"Reported by `build`" wasn't there yet.** The decision kept "the page's weight before first paint, reported by `build`, as it is", but `asset-sizes.ts` printed each file and the total, never the first-paint set's sum: the number lived only in the retired cold-load script. It's a `--first-paint` row now (3044.5 KiB brotli, the app wasm 2942.5 of it), and a part naming no file, or two, fails the build.
- **Keeping one budget kept Tycho in the report.** `report.ts` read every app with a `budgets.json`, so the wasm's budget alone would have left Tycho a "not measured yet" line in the root README. An app with no metrics is skipped now, and naming one is an error.
- **The lint failure the plan named didn't reproduce.** `just tycho lint` passed whole at the part's start, its TypeScript step and `data/`'s included; whatever failed on `ResizeObserverEntry` had been fixed or was a stale `tsc` state.
- **The placeholder rule wasn't Tycho's alone.** "Each app's check compares them" stayed true for the observatory's contender, so the rule names the exception rather than dropping the check.
- **Retiring the timings took rule 2's only check with them** (the code review found it): the cold-load script was also what failed a request before first paint, and the tall table's `Filled` mark and the engine's error states had no other end-to-end check either. A pass/fail request check moved into smoke; the other two are planned where they belong.
- **The wasm grew 102 KiB since it was last measured** (2840.2 KiB at the M9 suite, 2942.5 now), every feature adopted since then without a cold-load run to show it; still under the 3283 KiB limit.

## M11 part B: the old samples out (2026-11-23)

No results note: the part measured nothing.

**Surprises:**
- **The asteroid sample had a second reader the plan didn't list:** Tycho's own test files (the drop files and the CSV fixture) were built from it. They read the observatory's copy now, against its pin.
- **The move was byte-exact.** Built in the observatory from the same pages, the full sample matched Tycho's pin (`4ee7f31e…`), the observatory's file its own (`805f18fa…`), and the CSV fixture and a drop file the bytes they had: the writer's settings and DuckDB's version decide the bytes, not the folder.
- **The sample's origin was a type with one variant left.** With the buttons gone, `Origin` held only `Device`, and clippy's dead-code check walked the removal through every field that carried it; it went whole, the device's marks a constant.
- **Without the samples, nothing local needed `wrangler dev`.** Dev and preview ran it only to proxy `/data/*`; the local bucket had never held the bundles at all, since Vite serves them, so `worker-check` now puts them there from the build.
- **A headless screenshot at DPR 2 isn't GPUI's first frame:** Chromium's GPUI drew at DPR 1 there (the harness's DPR trap), so the placeholder was compared with the first frame at DPR 1.
- **A flag that repins everything was one step from deleting what can't be fetched again** (the code review's catch): `--repin` meant "take today's download" for GHCN, and the asteroids' fetch deletes its pages first. A source whose pinned bytes exist only on disk repins on its own `--only`.

## M11 part C: the new sample, and the close (2026-11-23)

No results note: the part measured nothing.

**Surprises:**
- **GCAT's joins were clean and its dates weren't.** Every launch, org, and site code matched, with no key repeated, so the build fails on any miss instead of a threshold. The end dates held forms the research hadn't counted: decades (`1990s?`, 17 rows), quarters (`2010 Q3?`, 2), a one-space day, a lowercase month.
- **An object's own launch date isn't always its launch's.** `LDate` agreed with the launch list on all but 94 rows: a year alone for debris of unknown origin, a date years later for cargo deployed from a station, and a day early for one Starlink batch launched just after midnight UTC. Taking the launch list's date kept `launch_date` whole and in step with `launch_time`; two rows that would have returned before their launch get no `days_in_orbit`.
- **Zero is written two ways.** Mass's unknown is `0` and span's is `0.0`, so a text match nulled every mass and no span; the build compares numbers now (32,157 and 32,118).
- **GCAT's English short names aren't always the friendly ones.** They read "USA", "USSR", and "KY" (Kapustin Yar), and a site's short name "Canaveral", so the build takes English names for countries and organizations, short names for sites, and five names of our own.
- **The file is a sixth of the guess.** 1.70 MiB against the research's "a few MiB at most"; the 25 MiB limit is far off.
- **No new bridge call was needed to read from memory.** A fetched `Blob` wrapped as a `File` registers as a dropped file does, so "read from memory" cost a few lines in `files.rs`, and no change to the engine.
- **DuckDB's `SUMMARIZE` failed on the finished table** ("STDDEV_SAMP is out of range") on a numeric column. The build counts its nulls itself.

## M12 part A: the lockdown (2026-11-23)

No results note: the part measured nothing.

**Surprises:**
- **The browser corrected the Node test twice.** `ATTACH ':memory:'` runs on a locked engine (the research had ATTACH refused; a file or a URL is), and so do `INSTALL` and a `LOAD` of an extension already loaded, all without I/O. The check's list was written from the research and failed on its first run; a refusal list needs a run before it's trusted.
- **Everything Tycho reads is a registered name, so the lock cost nothing in the app.** A dropped file's `BROWSER_FILEREADER` handle, a CSV's chunk slices, a re-read under a new name, and the sample read under `tycho/` in all three browsers; the only statement Tycho sent that the lock refuses was the CSV database's `ATTACH`, moved into the lockdown.
- **Holding a file was cheaper than refusing it.** The workbench already showed "Waiting for the engine to load…" for a file opened during the load (the bridge used to queue its calls); keeping it in the workbench instead, unregistered, kept that line and sent the engine nothing.
- **A check can see every call the app makes without a probe in the app:** an init script wraps `?bench`'s bridge as `main.ts` assigns it, and wasm-bindgen looks the method up on each call. It also made `LOAD parquet` fail on demand, which the worker's own requests (invisible to Playwright) couldn't.
- **The sample and a dropped copy of it share a name,** so a check waiting on the probe's name passed before the drop was read (Firefox, once). It waits for a new `tycho:file-open` mark now.
- **A remote file read under the directory in Firefox and WebKit, and got a 416 in Chromium** on a URL the page had already downloaded whole. Recorded for "Open from a URL", not chased: no remote file opens before it.
- **SUMMARIZE's failure on GCAT is infinity:** 51 escape trajectories' `apogee_km` (`docs/DECISIONS.md`, "Sample data").

## M12 part B: the frame in the DOM (2026-11-23)

No results note: the part's one number, the weight before first paint (2918.1 KiB brotli against 3044.5), is in PLAN's evidence.

**Surprises:**
- **The slice cost the same code both ways; the bytes didn't.** React with Base UI was 104 KiB brotli to plain TypeScript's 3, for about the same lines. Loading React after the first frame took its bytes off the path for the price of a small core that runs the prerendered page until it hydrates.
- **GPUI adds more than one canvas to `<body>`.** An observer that moved the first canvas it saw and stopped moved the wrong one; it watches for the page's life now.
- **Moving the canvas was free.** gpui-pre-web reads pointer positions and the viewport relative to the canvas itself, so in a slot under a DOM top bar it needed nothing more.
- **A page call that sets a global the workbench observes, made inside the workbench's update, panicked** ("cannot update Workbench while it is already being updated"). The page's calls run with the window and the app now, and only the ones that are the workbench's lease it.
- **A global changed from outside a window event redraws nothing.** The panel's key, called in from the page, flipped the panel's state and drew no panel until the window was refreshed after the call.
- **Firefox's GPUI kept Ctrl+Shift+L from bubbling** with the table in focus, where Chromium's and WebKit's let it through, so the page's keys are taken on the way down. GPUI also takes focus for its own input as its window opens, after the page gave it to the first screen.
- **The new paint check caught a stale frame the old one passed.** Looking inside the canvas, not at a title bar that's DOM now, found WebKit's screenshot right after a resize still holding the last size's image, stretched; one frame's wait settles it.

## M12 part C: the controller, thin (2026-11-23)

No results note: the part's one number, the wasm's size (2834.9 KiB brotli against the 2854.8 baseline, +15.0 on part B's), is in PLAN's evidence.

**Surprises:**
- **No gesture pins a column while none is pinned.** A drag pins only across a run that's already there, so a check of the pin needed a hook; it calls the table, so the view still learns the pin as it learns a drag.
- **`Pinned` reports the run in effect, not the count, and only when the run changes.** A view built from its payload would have lost a pin whenever the window was too narrow for it, and the code review found the subtler half: a pin too wide to draw sends no event at all. The view reads the table's own count on the event and after every pin Tycho makes; the check now pins 20 to prove it.
- **Two events from one `set_columns` were harmless,** since they're delivered after the update: the reset's `ColumnsMoved` and the restored order's both go into the view, the last one winning, so the view needs no flag for "applying".
- **`ColumnsMoved` can't be built outside the table (`non_exhaustive`),** so its half of the native tests drives a real table in GPUI's test app, a memory delegate under it, which was also the more honest test.
- **The layout probe is in the canvas's pixels,** and the canvas has sat in a slot under the top bar since part B: the check's first drags missed the header by the bar's height. It adds the canvas's offset now.
- **WebKit pressed before it hovered** on a drag that started at a column's edge, as the harness's rule says; two frames after the move fixed it.

## M12 part D: the engine's checks, and the close (2026-11-24)

No results note: the part's one number, the wasm's size (2834.9 KiB brotli against the 2854.8 baseline), is in the milestone's evidence.

**Surprises:**
- **The new page needed nothing for the engine's error states.** The status bar's Retry, the frame's lines, and `?selftest` after every lock all worked on the first run in three browsers; the one failure was the check's own, which read the state `failed` left over from the stop as the reopen's answer.
- **Playwright reaches DuckDB's blob worker in Firefox and WebKit too,** so a throw inside it stops the engine in every browser, where the old check ran in Chromium alone.
- **WebKit's import error ends in a period,** so the frame's line read "failed.. Retry" until the message was trimmed.
- **Firefox's cancel takes about 100 ms where Chromium's and WebKit's take under 10,** in every run: within the self-test's 200 ms, but half of it.

## M13 part A: the grammar, the commands, and the log, in Rust (2026-11-24)

No results note: the part's one number, the wasm's size (2854.5 KiB brotli against the 2854.8 baseline, +19.6 on M12's close), is in PLAN's evidence.

**Surprises:**
- **The view's events had to be read from the table, not their payloads.** M12 found two events from one `set_columns` harmless, the last one winning; a command that calls `set_order` and then `set_pinned` sends a `ColumnsMoved` carrying the count before the pin, and the log would have taken it for a drag. Reading the table's order and count when the event is heard made a command's own events no change, with no flag, and made "a change is a drag" true.
- **`set_columns` is too blunt to give a view back each time.** It resets the order, a selection, a drag, and the sort's column, so the bar calls it only when a width or a format differs, which for `pin` and `unpin` is never.
- **Completion can't wait for GPUI's turn,** where every other page call runs. It reads a copy of the open file's view the workbench leaves beside the calls when it changes, compared in place each render, since the table renders every frame of a scroll.
- **Plain edit distance missed the commonest typo:** `pni` is two edits from `pin`, so a swap of neighbors counts as one.
- **A swap of two neighbors reads as either one moving,** and the log can't see which was dragged; the one that crossed the pinned run's edge is told, the rest is the left one moved.
- **The code review found `undo` stepping across a branch.** Undo by the list's order gave back, after a way back and a new step, a state the step never started from; each entry keeps where it was taken from now. It also found the log moving its current entry before the state was given back, and a plan that changed nothing answered as a jump to row 1: the native tests had covered each piece, not the seams between the log and the workbench.
- **Nothing calls the new page calls yet,** so the browser checks still pass unchanged, and the calls' JS side is checked only by `tsc` until the bar is drawn.


## M13 part B: the command bar in the DOM (2026-11-24)

No results note: the part's numbers, the wasm's size (2856.9 KiB brotli against the 2854.8 baseline) and the weight before first paint (2956.7 KiB, +23.6 on M12's), are in PLAN's evidence.

**Surprises:**
- **The design's row letters met a focused input.** The first screen draws O and S beside its rows and the bar's input with focus, so a letter would type; with no file there's nothing to command, so the letters choose rows while the input is empty, and the owner chose one box over a URL field of its own.
- **The prerender broke the dev server on its first request:** `bar.tsx` imports `core.ts` for the bar's calls, and `core.ts` read `document` as it loaded, which the prerender doesn't have. It reads the root when used now.
- **Base UI names each item's DOM id,** since the input's `aria-activedescendant` points at it, so `#open-file` and `#try-sample` couldn't stay; the checks press the rows' `data-action` instead. It also adds a hidden input beside the one typed in, so the bar's input is found by `role=combobox`, not `input`.
- **Enter on a highlighted item is a DOM click,** which bubbles to the page's one `data-action` listener: a row opens its file the same way before React and after, with nothing of its own in React.
- **The code review found what the scripts never pressed:** a paste's change event clearing the paste's own mark, the bar's open state outliving the file it was opened over (a sample chosen from the bar reopened it over the next), and Tab writing back a whole command's hidden match, which renders nothing and left a caret for the next keystroke. It also found Part A's `pin` answered as done when the table couldn't draw it pinned: the count isn't clamped, only the run in effect is, so it's read after the plan is applied and the view given back when a pinned step's column isn't in it.
- **A test's select-all is the platform's:** Ctrl+A in headless Chromium on a Mac selected nothing, so text was appended and read as a mistyped verb; `ControlOrMeta+a` did it.

## M13 part C: the log, the checks, and the close (2026-11-24)

No results note: the part's numbers, the wasm's size (2856.9 KiB brotli against the 2854.8 baseline) and the weight before first paint (2957.6 KiB), are in the milestone's evidence.

**Surprises:**
- **The check found a race the code review had no way to see:** the bar took the newest answer for its command's, so a sentence's answer arriving after the bar had closed was read by the next bar as its own, which then never closed on its `done`. It showed only on the release build in Chromium, two runs in three, where the answer was slower than the keys. Numbering each command and carrying the number on its answer ended it.
- **The check passed on the preview, not the answer:** the sentence's preview says "Tycho reads commands, not sentences" before Enter, so a check waiting on those words passed before the app answered, which is how the late answer got into the next bar. It waits for the answer's period now.
- **Playwright types `insertText` as an IME's composition in Firefox,** so a paste built from it reached the bar as typing; a check's paste is the paste event and one `insertFromPaste` input, as a browser sends it.
- **Base UI's Drawer answered open question 9 with no code of its own:** its snap points (a fraction of the page and a pixel height) and a non-modal mode give the sheet's height, its drag, and a table still in reach above it.
- **The code review found a decision that had drifted from the design:** part B made the first screen's box a command bar for good, with a URL added to it, where the Start boards draw a URL field; its finding (a line typed before React lost its answer) went away once the entry was corrected, with the path it was about.
- **A table's pinned run reads 0 until its first layout,** so a `pin` in that moment looked too wide; nothing in the table says it has a width, so the workbench takes its scrollbar's first report.
- **Narrowing the table's slot needed nothing of the canvas:** a grid column for the panel, and GPUI's resize observer redrew it at the new width in every browser.


## M14 part A: the features through the controller, in Rust (2026-11-24)

No results note: the part's one number, the wasm's size (2907.0 KiB brotli against the 2854.8 baseline, +50.1 on M13's close), is in PLAN's evidence.

**Surprises:**
- **The wasm grew about 10 KiB past the table's rows for the six features:** the rest is Tycho's own around them (its SVGs, the popover's foot, the presses' and the row's serialized forms, the weak pages, the row's promise).
- **The table has no reader for its pages,** so "from the page cache" had no call to make; a source that keeps a weak reference to each page it hands the table reads the same pages with no copy and no change to the table.
- **Turning on `select` changed how a header drag behaves:** only a selected column moves, so two checks that dragged a header moved nothing. Pressing the header first fixed them.
- **The header's icon took the spot the checks pressed:** a press 12 px into a header now lands on the badge, whose press is the icon's alone. The checks press past it, and at the header's middle, since a CSV's growing row count widens the gutter between reading the layout and the press; the failure read as a column that never widened, because the check's detail named `columns[0]` as `code`.
- **The code review found the copy's refusals said from the wrong place:** the table's events can't tell a browser's refusal from no clipboard, and a refusal can come after the last piece, so the line is worded from what the bridge's writer says became of the copy. It also found what the new flag left open around it: `pin` taking a hidden column, a view hiding every column, and a hide the table made missing from the log.
- **Pressing a header before a drag cost the CSV check its margin:** the press waits out a double press, so the arranging sometimes ended after the widening chunk, whose `set_columns` ends a drag; the CSV is twice as long now.
- **Enter needed no change to the table:** its popover action goes on (`cx.propagate()`) when it doesn't open, so a binding in the workbench's own key context hears it.

## M14 part B: the menus and the columns list, in the DOM (2026-11-24)

No results note: the part's one number, the wasm's size, is in PLAN's evidence.

**Surprises:**
- **A menu's item focusing the table left focus on `<body>`:** Base UI's Menu moves focus as it closes, after the item's handler, so the table's input lost it again. Handing the table's input to the popup's `finalFocus` keeps it; Escape keeps Base UI's default, back where the menu came from.
- **The clipboard's write needs the press's own task,** and every page call waits for GPUI's next turn; `copy` alone runs at once. It's safe because the page calls in only from its own events, never from inside GPUI's update.
- **Quoting a name is the grammar's, not the page's:** whether a name needs quotes depends on the verb list, so the frame's columns carry each name as a command writes it, rather than a copy of the rule in TypeScript.
- **A finger's tap on a header is a plain press,** lifted (a pan makes none), so the page tells a phone's tap from a mouse's press by the last pointer it saw, not by anything the table reports.
- **WebKit under Playwright sends no `click` after a touch:** the first screen's sample row, tapped, did nothing in WebKit alone. iOS Safari synthesizes the click; the scripts press DOM controls with `click()` in WebKit (`.claude/rules/perf-harness.md`).
- **The code review found the menus' edges:** a menu left open across another file's opening pointed at the new file's column of the same index (a replace never passes through no file, so the menu now closes on the opening's log entry); Escape in the show-and-hide list also ran the panel's own Escape (React passes a portal's events up to the panel, so the panels skip a key from outside their own DOM); and a menu unmounted at once, its closing never drawn. Its guess that the list closes when an eye's command gives the table focus didn't hold in any browser.

## M14 part C: the popover and the row view (2026-11-24)

No results note: the part's one number, the wasm's size, is in PLAN's evidence.

**Surprises:**
- **Next row needed a call the table didn't have:** it could set a selection without scrolling, or jump a row to the top, and its keys' scroll was private. Before planning a button that moves the table, check the table has a call that moves it as its keys do; the call was built as the table's M26 in the same session.
- **The popover's button can't tell Enter from a press,** and the two open the Row tab with focus in different places. The page's last input decides, as the last pointer decides a phone's tap.
- **Focus at a field didn't land when the row was already drawn:** the tab took focus when its values arrived, and a cell pressed before Enter had loaded them already, so nothing ran. The ask for focus is a store the tab subscribes to now.
- **Select-all took the badges' "Aa":** the text type's badge is a glyph in a span, not an icon, so it went into the selection with the names. The badge is unselectable everywhere.
- **Copying a value the tab shows cut copies the cut:** the tab gets 10,000 characters of a value, so the copies ask for the row again uncut, with the clipboard's write opened before the answer comes.
- **The code review found the tab reading its row at every publish:** the frame's `columns` looked stable, since the app builds its list only when the view changes, but it crosses to the page as a new array each time, so an effect keyed on it ran on every CSV tick. A value the page compares must be compared by what it holds. It also found Next row clearing the selection from an active cell on a hidden column (select-all's anchor is the first place, hidden or not), and a "Show all" carried to the next row by a field keyed by its column alone.

## M14 part D: the browser check and the docs (2026-11-25)

No results note: the part's one number, the wasm's size, is in the milestone's evidence (`docs/milestones.md`), unchanged from Part C.

**Surprises:**
- **The table's selection counts columns by their drawn place, the frame by their index.** `__tychoTable.selection`'s column is where the column is drawn, while the Row tab's `data-field` and the frame's `active` are the column's index. They agree until a column moves, and Unpin moves one: it leaves the column first. A check that reads both finds the column's place in `__tychoTableLayout` first.
- **A menu item's accessible name holds its key's hint:** Copy is named "Copy⌘C" (or "Copy Ctrl C"), so an exact name finds nothing and the click waits out its timeout. The check matches the label at the start of the name.
- **At 390 px most headers are off the screen:** the layout's columns run past the page, and a tap there lands nowhere, with no error. A phone's tap goes on a column the screen shows.
- **The sample's own text tripped the milestone-ID lint:** a GCAT name with "M1-10" in it, quoted in a comment, read as a milestone. Describe the value instead of quoting it.
- **The spec named columns of a file Tycho no longer has:** `nst` and `dmin` are from the quake file the Log board used, not GCAT. The check uses two GCAT columns. Before a check's spec names columns, look at the sample's columns.

## M14 part E: the popover's row, "Focus row in panel", and the close (2026-11-25)

No results note: the part's one number, the wasm's size, is in the milestone's evidence (`docs/milestones.md`).

**Surprises:**
- **Using the build found what the checks didn't:** the popover's button on a cell that wasn't selected opened the selection's row, since the Row tab follows the selection and the button's own row went unread. Every check had pressed it on the active cell. A press on a control that names a cell is checked on a cell that isn't the active one.
- **One control for two audiences confused both:** the foot "Open row · Enter" was a button for the pointer and a promise about a key, and the focus it gave depended on which pressed it. Naming where it goes ("Focus row in panel") and always going there settled it; the double-click stays the one way that leaves focus on the table.
- **A press reached the page before the selection it followed:** the app sent a press at once but the frame at its next render, so the Row tab, mounting on the old row, dropped the focus ask. The press now goes after the frame. Two messages to the page about one change need an order.
- **A focus chosen when a menu starts closing lands when it ends:** Base UI's `finalFocus` is read at the closing's start and applied after its transition, over a field that took focus in between. An item that places focus itself gives the table focus from its handler and leaves `finalFocus` out of it.

## M15 part A: the engine's half, and the view state's filters and sort (2026-11-26)

No results note: Tycho records no measurements; the timings that chose each way are in `engines/duckdb/docs/DECISIONS.md`, "Table source", 2026-11-26.

**Surprises:**
- **A join to a Parquet file reads every row group, however few rows the other side names:** a filter's 1,024-row slice joined to the 1 GB file took 25 s a page, and 0.5 s once the slice's first and last row number were written into the SQL as literals. The research had a sort's index scattering rows across every group; a filter's rows, all in the file's order, paid the same until the bounds were spelled out.
- **What a sort costs follows the file, not the rows kept:** a sorted copy of a 2.7% filter of the 1 GB file took 21 s, a whole file's read, since its rows lie in every row group and each group's columns are read to copy them. The limit had to be the file's size.
- **The count was wrong in a way only DuckDB could show:** find's count summed each row's matches and never aggregated, and the Rust tests, which pin the SQL's text, passed it. Running the view's SQL on native DuckDB over GCAT against a plain query's answer caught it at once: SQL a test pins as text is checked as text only.
- **DuckDB's memory doesn't come back after a `DROP TABLE`:** 2 MiB before the 1 GB file's indexes, 163 MiB after they were all dropped. A budget read from `duckdb_memory()` counts what's freed as held.
- **A test that holds a query back can hold the wrong one:** the sort test held every `CREATE TABLE`, the filter's own included, and hung waiting for it. A held answer is keyed by the query the test means, and armed after the setup that sends others.

## M15 part B: `filter`, `sort`, `clear`, and `find` in the command bar (2026-11-26)

No results note: Tycho records no measurements.

**Surprises:**
- **The bar can't say how many rows a filter kept:** it closes on a step that ran, and the count is the index's, which comes after. The count went to the log's entry instead, settled when the index answers, so the reply a step is given can change after it's written.
- **A sort the source refuses would have been logged as run:** `sync_rows` gives the controller back the table's sort and says why in the frame's line, and `run` then logged the step with a view that no longer held it, which no command could reach until `sort` was one. A refusal that comes inside the run now gives the whole action back.


## M15 part C: the toolbar, the editors, and the menus' items, in the DOM (2026-11-26)

No results note: Tycho records no measurements.

**Surprises:**
- **A popover loses its anchor when its trigger is remounted:** the sort's chip wrapped its trigger in a span only once a sort was in effect (for its remove button), so the sort the editor itself applied remounted the trigger, and the open editor jumped to the page's top left corner. Every chip now keeps one shape whatever its state.
- **An empty field was a filter:** the editor sent `filter jcat in ""` for nothing typed, which plans (text in a list of one empty string), so Apply looked ready. A field with nothing typed now gives no value, and the plan refuses the line.

## M15 part D: find (2026-11-26)

No results note: Tycho records no measurements.

**Surprises:**
- **The table's events don't name every change a count depends on:** a hide, a show, or a move with no step out sends no `Found(Cancelled)`, and a CSV's growth none at all. Rather than list causes, the workbench compares what the count and the place were asked of at each render and sends them again when it differs.
- **The control that opened a bar can be gone when it closes:** the open bar stands in for the toolbar's Find button, so "focus back where it opened" found a node no longer in the page. It's looked for again once it's drawn; and in WebKit, where a click doesn't focus a button, focus had stayed on the table, which is where it goes back.

## M15 part E: the browser check, the docs, and the close (2026-11-26)

No results note: Tycho records no measurements.

**Surprises:**
- **A command typed while the last one's bar is closing is lost:** `clear all` typed straight after `sort launch_date` never ran, and nothing said so: the second Cmd/Ctrl+K landed on the bar that was still going, so the check waits for the bar to close before opening it again. The earlier checks never sent two commands back to back.
- **The page's own key is invisible from `window`'s bubble phase:** the page takes Cmd/Ctrl+F on `document` in the capture phase and stops it there, so a listener on `window` heard only the second press, the one let through. Whether the first was taken is read from the event itself, kept from `window`'s capture phase (before the page's) and read after dispatch.
- **With the log panel open, most of GCAT's columns are off the canvas:** `mass_kg`'s arrow and `launch_site`'s cells are in the layout but not on screen, and a press there lands nowhere, failing as a timeout several steps later. The check presses columns at the table's left.

## M16 part A: the profile's engine half, timed, in Rust (2026-11-27)

No results note: Tycho records no measurements; the timings are in `docs/DECISIONS.md`, "Scope", 2026-11-27, and the engine's, "Engine and bridge" and "Table source", 2026-11-27.

**Surprises:**
- **A text comparison in a `WHERE` on a Parquet file is about 10× slower in DuckDB-Wasm than the same test as a `CASE`:** a filtered profile on 42 M rows took 22 s against 4.8 s unfiltered, and native DuckDB ran both in the same 33 ms, so nothing but a browser run would have shown it. The filter's index pays it too (10.4 s against 1.6 s), which put a part in the milestone that wasn't planned.
- **A 1% sample of a small file is no rows:** `TABLESAMPLE SYSTEM` takes whole 2,048-row vectors, and GCAT has about 35. A sample's share has to follow the rows; and on a large file the share hardly matters, since the row groups' setup is most of a sample's cost.
- **Sampling doesn't cheapen a text column with many values:** its pages are decoded whole, so a sample of 42 M rows' `full_name` cost 5.3 s against 8.8 s for every row.
- **`approx_count_distinct` was 13–18% off even over every row,** so "about N" would have been wrong in the way that matters, and a sample's own count, a floor, is the honest figure.
- **The engine's round-robin isn't the whole story of a page's wait:** a background lane brought a page beside a profile from ~1.0 s to ~0.6 s on 42 M rows, and the rest was the slice already running, about 100 ms; a 10 ms slice took that away too, at no cost found.
- **A test caught the footer's null shares under a filter:** the footer is kept under an unfiltered key, so "is the view unfiltered" read its own key and always passed. The view in front's filters are now kept apart from the footer's.
- **An engine's change runs every app's check that builds it, and the observatory's hadn't run since the last one:** its lint failed on `HEAD`, an `expect(dead_code)` the sort's work left on a struct whose fields a path without `sort` still reads. The engine's own clippy, with every feature, couldn't see it.
- **The addendum, after the code review: a background lane waits behind Tycho's own queries as much as behind page reads.** On 42 M rows find's count for "2001" held a profile's sample for 84 s, longer than every stage of the profile together, and nothing said so; the profile's line now names it. The review's other findings were all wait bookkeeping (a wake scheduled before what it wakes was out, every scroll frame syncing), each invisible on GCAT, whose queries answer within a frame or two.


## M16 part B: the catalog, and `top`, `nulls`, and `distinct` (2026-11-27)

No results note: Tycho records no measurements.

**Surprises:**
- **The grammar already had a `Catalog`:** `command::plan::Catalog` is the open file's view that an action is checked against, and completion reads it, so the catalog of questions became `crate::catalog` beside it, and the two names now mean different things. The bar's column lines ride on the old one (`Catalog::lines`), since that's the copy completion reads.
- **None of the first three entries refuses a type:** `top`, `nulls`, and `distinct` take every column, so the type refusal B2 asks for runs only against an entry made for the test. It will first matter with the entries that take numbers or text alone.
- **A question's answer arrives after its command returns, under that command's number:** the bar showed only answers to its own command, which kept working once the workbench said its answer again under the number it kept with the query. A first hand check read the bar before the question's entry was in the log, so it saw the preview and looked like a fault; wait for the entry, then for its reply to stop reading `asking`.


## M16 part C: the profile in the panel, in the DOM (2026-11-27)

No results note: Tycho records no measurements.

**Surprises:**
- **The board's foot doesn't hold four buttons.** Panel 1 to 3 draw Filter, Sort, and Hide in 264 px; More, added at the milestone's opening, wrapped to a line of its own in every browser, so it's an icon with "More" as its name. A floor's figure ("at least 2,249") truncated "Distinct" in the board's two columns too: the grid falls to one column when a pair won't fit.
- **The toolbar's sort editor has no column,** so the profile's Sort, which the boards draw as one button, needed a menu of its own: the column menu's two sort items alone, the same code.
- **A sample's range is the sample's.** On 42 M rows Panel 1 draws the footer's -1.26 to 34.06, Panel 2 the sample's 2.13 to 32.66 under its bars, Panel 3 the footer's again: the bins are over each stage's own range, so the labels follow them, and the range narrows and widens back as the stages come.
- **WebKit's keys need Option+Tab and a focus a click doesn't give:** a scripted check of the profile's foot in WebKit tabs with Alt+Tab (Safari's default skips buttons) and focuses the row itself before Escape, as `filter.ts` already allows for the Find button. Not a fault of the page: a visitor in Safari tabs with Option.
- **A matching name isn't the name:** a press found by text ("orbit") lands on `days_in_orbit`; the checks find a row by its name's span, whole.

## M16 part D: the filter editor's preview (2026-11-27)

No results note: Tycho records no measurements.

**Surprises:**
- **The bars had no edges.** The panel only needed each bin's count and the figures' range as text; marking what a filter keeps needs the range the bins were cut over, as numbers, and on a large file that isn't the figures' range: every row's figures come seconds before every row's bins, and the sample's bars stay meanwhile. So the bins' range now travels with the bins, and the panel's range under its bars, which had read every row's ends under a sample's bars, follows them too.
- **A field's text outlived its type.** The editor kept what was typed across a change of column; `9x` left in a number's field became a text column's typed list, which then held the checklist back (no value matched). A column of another type now starts empty.
- **The sample's line didn't fit under the bars.** "from a 0.48% sample of the rows in view · reading every row…" wrapped to two lines between the range's ends in the editor's 372 px; it's the panel's shorter words there.

## M16 part E: the filter's index as a `CASE` (2026-11-27)

No results note: Tycho records no measurements; the timings are the engine's decision (`engines/duckdb/docs/DECISIONS.md`, "Table source", 2026-11-27).

**Surprises:**
- **A mixed filter paid twice what a text one did.** `class = 'MCA' AND H >= 18` built its index in 25 s on ×27 against the text filter's 12 s, though it keeps fewer rows and its number test alone costs little. As a `CASE` it's 2.1 s.
- **Find's count was paying it too.** The count of matches over a filtered view scans the filter's rows again, so it fell with the index: 21.6 s to 3.7 s on ×27 under the text filter.
- **A number alone is a little slower as a `CASE`** (0.55 s to 0.76 s on ×27): the scan's own pushdown helps a number test. Kept as one form.
- **A bin's edge isn't where the SQL cuts it.** The preview put the whole numbers from `ceil(lo + i·w)` in bin i, but `15 × 16.6` is 249.00000000000003 while DuckDB's `floor(249 / 332 * 20)` is 15: computing edges and computing a value's bin round apart. The preview now asks the SQL's own sum of each value near an edge.
- **DuckDB writes a timestamp before year 1 with its era in the middle,** `0044-03-15 (BC) 12:30:00`, so cutting at the first space kept the date and lost the era.
- **Native clippy doesn't see the workbench:** it's wasm-only, so a borrow error in `ask` passed `cargo clippy` and the native tests and failed only `just tycho check`'s wasm build.

## M16 part F: the browser check, the docs, and the close (2026-11-27)

No results note: Tycho records no measurements; F2's timings are the parts' before it, judged in `docs/DECISIONS.md`, "Scope", 2026-11-27.

**Surprises:**
- **Polling can't see GCAT's stages.** The sample is read whole, and its footer and every row's figures are each drawn for a frame or two, so a check that polled the probe every 50 ms saw only the end. The check records `data-stage` with a MutationObserver in the page instead.
- **GCAT has no sample at all.** A file of 2 M rows or fewer is read whole, so "back to a sample" under a filter can't happen on the sample: the stage is checked on a 4.7 M-row test file, and a filtered view of it still samples, since a sample's share is set from the file's rows, not the rows in view.
- **The live region stopped one stage short.** It spoke when the stage changed, but every row's shape comes after the figures, whose stage is already `exact`, so a screen reader's last word was "reading its shape…". Part C's own evidence recorded that line as the last one said, and nobody read it as a fault.
- **An empty bin is never marked.** A bar with no rows is drawn as a hairline with no `data-kept`, so `>= 90` marks bins 11 to 19 without 17.

## M17 part A: the grouping's engine half, timed, in Rust (2026-11-28)

No results note: Tycho records no measurements; the timings are in `docs/DECISIONS.md`, "Scope", 2026-11-28.

**Surprises:**
- **DuckDB-Wasm grouped a period wrong, and said nothing:** on a Parquet file, `date_trunc` of a NULL date reads as NULL but leaves a value under it, and `GROUP BY` groups by that value, so each NULL row became a group of its own (x3's 175 years read 10,881 groups; x27's took 25.7 s). Native DuckDB and a CSV's in-memory table group it right, so only the browser on a Parquet file shows it. The guard, a `CASE` around the `date_trunc`, is also 2.5× faster.
- **The test files can't run out of memory:** x27 is one file 27 times, so no grouping of it has more than 1.57 M groups, and every one stored (four at once in 334 MiB). Finding the limit took a file of 30 M distinct keys built for it, and even there DuckDB failed cleanly with its own error, never storing short and never stopping the worker, so two of the three ways A2 named weren't met.
- **The background lane makes the foreground gotcha moot:** a query sent during a `CREATE TABLE … AS` waits for it in the foreground (x27's page reads to 1.3 s), but in the background lane's 10 ms slices it barely waits (522 ms against 507 idle), so a grouping can be a stored table without holding the other views.
- **No ICU:** every function of a zoned timestamp failed, which settled "which time zone" before it was asked: UTC is the only one there is.
- **A day with no launch made a case fail:** the check's 1999-04-07 had no group, so its count was no row rather than a mismatch; the runner fails a case that counts nothing for that reason.

## M17 part B: views and grouped views in the controller (2026-11-28)

No results note: Tycho records no measurements.

**Surprises:**
- **One shown view needed no rewrite of what reads it:** the workbench reads its table and controller everywhere it reads the file, all of it about the one on screen; keeping the shown view's pair where the file's was and parking the rest made views a swap, not a change to every reader. What each place kept for the shown table alone (the filters applied, an index being built, the widths drawn) had to travel with the swap.
- **A view's table published nothing on a switch until it drew:** `__tychoTable` was still the last table's (one row, a grouped view's) when the next view was shown, so a check reads a view's rows only once its own table has reported.
- **The engine's filter job had no background lane:** "Show all rows" as a task needed its `CREATE` sent behind page reads, the engine's first opt-in for that (`FilterJob::in_background`).
- **A grouping by orbit filtered `count > 1000` kept 5 of 10 groups and 70,699 of 71,431 rows:** the file's long tail is a few orbits, so "Show all rows" of the big groups is nearly the file, which is why it's a task and not a filter.

## M17 part C: the views list, in the DOM (2026-11-28)

No results note: Tycho records no measurements.

**Surprises:**
- **The dropdown's second line wasn't published:** Views 2 draws each view's rows or groups and filters under its name, but the views' facts carried only names; the line is written in Rust from each view's table and controller, parked or shown, so the page writes no word of it.
- **A grouping leaves the command bar open:** it answers as a question does (`asking`, then `answer`), so the bar stays on its answer after `group`, and a check that types the next command must close it first. Whether it closes once the view opens is the task component's (Task 1).
- **Firefox's smoke fails on master too:** a hydration mismatch on the first screen's input (`caret-color: transparent` on it before React hydrates), 3 of 3 on the dev server, so the views list didn't cause it.


## M17 part D: the grouped view, the group editor, and duplicates, in the DOM (2026-11-29)

No results note: Tycho records no measurements.

**Surprises:**
- **The bar's preview hides a refusal an editor needs to say:** it reads a line whose caret ends in a name that more typing could change (`group ma`, `group "launch_date (year)"`) as still being typed and says nothing, so the group editor, opened in a grouped view, greyed out Group without a reason. An editor's line is whole as made, so it's read with the plan's verdict instead (`App.line_preview`); the filter editor never met it, since its line ends in a value the completion lists nothing for. (D2)
- **A grouping's count can't be one of its values:** Grouping 4 draws "count of rows" as a value with a select and a remove, but every grouping stores its count first whatever is asked, so the editor's count is a fixed row; the board was drawn before the grouping's SQL was. (D2)
- **`duplicates` counts the null group as a value that repeats:** a grouping keeps NULL as a group of its own, so a column with two or more nulls has one more repeated "value" than the profile's values would say; the lead counts as `duplicates` does, so its button's number is the answer it runs. The count came free: the profile already groups a text column's values for its most common, and one `FILTER` more reads how many repeat. (D3)

## M17 part E: the task component (2026-11-29)

No results note: Tycho records no measurements.

**Surprises:**
- **No task knows how far it has read,** so Task 1's bar has nothing to draw: DuckDB-Wasm does post progress, but only with `enable_progress_bar` set globally, a `SET` the lockdown refuses once it's on, and as one stream for the whole worker, not per query, so the page reads beside a grouping would mix into its numbers. Every task draws the ring and what it reads (`docs/DECISIONS.md`, "Scope", 2026-11-29).
- **A view being read has no rows for placeholders:** a grouping's table isn't made until its answer is in, so the table draws its headers over nothing, not Task 1's placeholder rows; the page draws them under the haze.
- **The sample never shows the component:** GCAT's groupings answer under 0.4 s, and even 4.7 M rows (`asteroids-x3.parquet`) answered before a second task could be asked behind one. Seeing a task wait its turn took the 1 GB file (42 M rows), whose grouping by `class` ran for seconds.

## M17 part F: the owner's check's findings, designed, then built (2026-11-29)

No results note: Tycho records no measurements. The decisions are in `docs/DECISIONS.md`, "Scope", 2026-11-29, and the engine's (`engines/duckdb/docs/DECISIONS.md`, 2026-11-29).

**Surprises:**
- **"Every filter fails" was three faults stacked,** none of them the filter: a canceled `CREATE TABLE … AS` left a write transaction open for the session, the budget counted a cache that only grows, and an index built for a parked view was never dropped. Each alone looked like the whole cause until the next run still failed.
- **The cap nobody could explain was guarding a real leak.** 20 views was sized for a feature not built, but removing it showed what it had been hiding: every view not shown kept its table's loaded pages, up to 64 MiB each, which DuckDB's figures never count. The limit a visitor should meet (memory) only became true once a parked view gave its pages up.
- **The table's one call that forgets every page was the wrong one.** `replace_rows` tells the source its sort again, so parking a sorted view would have built its copy in DuckDB again at every switch. `invalidate_rows` does it, and for a table nobody draws "stale" means "dropped": only the viewport's pages are read again.
- **A size can't be read from the figure the budget counts.** Right after a file opens, 14 MiB of a query's buffers are still counted, so the first index built seemed to free memory. The in-memory tables' own figure gave the same gain twice for each build.
- **The 1 GB file can't be sorted,** so the check of a sort's copy on it measured nothing and passed: it read 0 MiB twice. It took the smaller file to build one.
- **Opening a view before its rows exist broke the one view that opens with a filter.** `duplicates`' view, opened at once, asked for its count's filter between its opening and its task being queued, was refused for having no groups, and lost the filter: every group showed, not the repeating ones. Only WebKit's run looked right, by timing.
- **The page check failed on its own reads twice:** the views probe changes before the frame that draws the log's entry, and the log isn't drawn at all while the Engine tab is shown.
- **"The tab lists 3 of 5" was two faults pulling opposite ways,** read at one moment: a view whose sort was still building was missing, and a view whose sort had failed while it was parked was listed with a copy DuckDB never held. Waited out, the same run listed eleven copies over an empty `tycho_view`. Only a probe of the parked views (`__tychoBuilt`) told them apart; the shown view's probes looked right throughout.
- **A budget checked by each build alone is no budget once builds overlap.** Eleven sorts each read the memory before their `CREATE`, all saw room, and all failed together at DuckDB's own limit, building nothing. Taking turns built all eleven.
- **What looked like a leak was one build's peak, about ten times what it keeps** (F4; `docs/DECISIONS.md`, "Scope", 2026-11-30). A 145 MiB copy of ×3 needs 1,457 MiB while it builds: the sort's buffers, then the copy written uncompressed until it commits. The owner's reading of 2,015 MiB was taken mid-build. Twelve randomized runs found nothing wrong because every one read the memory only after the builds had settled; one reading every 0.5 s through a single build showed it at once.
- **The owner's narrowing found it, not the randomized check.** "Re-sort one view while the others build" led to the build log, which showed each first copy canceled after 3–4 s, its buffers climbing and falling, and then to polling one build alone.
- **Admission by turn isn't admission by size.** Taking turns (F3) stopped builds from all passing the budget together, but each still checked only what was held, never what it was about to use.
- **Putting every build in the queue showed one built twice** (F5). "Show all rows" built its index in its task and again in its own view, shown before the task was queued; at HEAD the two ran side by side and nothing counted the second. With every build a task, `memory`'s "one task when it was stopped" read two.
- **A change of timing turned a race in a check into a steady failure.** `views.ts` opened a row's menu while the last one was still fading, and its wait found the closing menu; WebKit failed it three runs in a row with F5 and passed at HEAD. The check now waits for the last menu to go and the new one to be open.
- **Not every failure of a randomized check is the change's.** A/Bs at HEAD (the same script, the same seed) failed the same way: a sort refused at the budget as a turn began right after a 1.4 GiB build committed (seed 3), and two copies stored uncompressed after one canceled `CREATE` (`--burst` seed 2). The first is F6's admission; the second is new, and unexplained.
- **A check read from the list couldn't fail.** "Never more than one running" sampled the queue 1,049 times, but the queue only ever marks its first task running, so it was true by construction; the code review saw it. One build at a time is DuckDB's to show: the check reads the build log's `CREATE`s now. The same review found the build it described (a canceled copy holding the queue) missing from the list it was read from.
- **What a canceled build left behind was a drop's, not the cancel's** (F5b; the engine's `docs/DECISIONS.md`, "Table source", 2026-11-30). The plan named the suspect from the build log's order: one canceled `CREATE`, then copies stored uncompressed. A check that timed each act through the bridge, in a fresh engine per case, cleared the cancel in eight cases: at once, mid-sort, while writing, with and without a reader. Seed 2 itself pointed to the drop. Every copy that came out uncompressed had been building while another view's old copy was dropped. One `DROP` a third of the way into a build reproduced it every time. DuckDB skips a build's checkpoint at commit when a drop has committed meanwhile.
- **A check that sends its own SQL can't test the engine's fix.** The first drop case built its copy raw through the bridge, below `view.rs`, so it would fail with the fix as it did without. The case that counts sorts through the command bar, and the raw one became a control: it passes only while DuckDB still behaves so.
- **A randomized run's verdict at its end missed what it had shown on the way.** HEAD's seed 2 passed "every table compressed" at the end, the late builds having had no drops beside them. Mid-run, it had printed one table holding 854 MiB. `--burst` now reads every copy a view names at each reading.
- **A build's peak was past the budget on its own** (F6; `docs/DECISIONS.md`, "Scope", 2026-11-30). The plan's admission, held plus peak against the budget, would have refused every sort of ×3 with nothing held: its peak, ~1.7 GiB, is more than the 1,536 MiB the budget allows in all. Measuring first showed it before anything was built; the owner chose two lines, one for what's kept and one for what a build takes while it runs.
- **A reading can't see a sort's commit.** Polled every 250 ms, a ×3 sort's readings stop for 3 s as it commits, its highest point unread. A bound found it instead: with 1,502 MiB already held the sort still built under DuckDB's limit, so what the polls missed is a few percent.
- **Tycho's own estimate for a CSV's sort let through a build DuckDB couldn't make.** The 1 GB CSV filtered to 8.3 M rows passed the old check, which counted what the copy keeps (its share of the CSV's tables), and ran DuckDB out at 3.1 GiB. The peak, not the copy, is what has to fit.
- **One build at a time made sizes exact.** The old sizes guessed across readings and gave up once two views changed between them, so in the owner's session no copy had a size. Reading DuckDB as each build starts puts one new table at most between readings, and a table dropped meanwhile gives back the size it was measured at.
- **A duplicate of a sorted view built its copy all over again** (F7; `docs/DECISIONS.md`, "Scope", 2026-11-30, "Shared copies"). The same rows in the same order, ~150 MiB kept and ~1.7 GiB at its peak on ×3, queued behind the first. Shared, the duplicate sends nothing, and `--random`'s seed 1 met a shared copy on its own.
- **Sharing a build means sharing its task.** The queue's task belonged to the view that asked the sort, so closing that view would have stopped, or ended the turn of, a build another view was still waiting on. The task now moves to another reader, and only the last reader leaving stops it.
- **A check's premise can rest on the waste a change removes.** `sorts.ts`' parked refusal duplicated a sorted view and counted on the duplicate's own build being refused; read from the shared copy, there was nothing to refuse. Its duplicate is now sorted by a direction no view has.
- **Typing two commands within the hold took a different route from typing one.** Opening the bar twice took 844 ms, and the second line was lost while the first's answer still held the bar; filling the open bar took 14 ms.

## M17 part G: the browser check and the docs (2026-12-01)

- **The check's two failures were its own expectations, not the app's.** A duplicate lands right after the view it copies, not at the end of the list, and "Show all rows" in a grouped view with a filter of its own has no count on its button until it's asked ("Show all rows", where `duplicates`' says "Show all 34,811 rows"), so the check reads GCAT's 70,699 from `group-check` instead. Both are as built and decided. A check written from a board, or from memory of one, has to be read against the app before a failure is called a bug.
- **Reading a group's count from its cell menu tied the page to the native check.** "Show n rows" is the app's own reading of the group's count, so the count it shows against the rows view's toolbar count is the in-page form of `group-check`'s rule, and every count matched the native one (86, 34,811, 70,699).
- **The canvas redraw was about as large as the rest of the part.** It moved to a part of its own (H) before it was started.

## M17 part H: the design canvas, and the close (2026-12-01)

No results note: Tycho records no measurements. The canvas is [here](https://claude.ai/artifact/CR8skvUDrUsVxE4zXJtRmK); what it draws now is H1's evidence in `docs/milestones.md`.

**Surprises:**
- **The plan's premise was wrong: nearly every board still drew the header strip.** H1 asked for the Review boards' table "without the header strip, as every other board is", but the sync that took the strip's own boards off left the strip in the shared table, on by default, so the frame's boards drew it too. A thing removed from a canvas made of shared pieces is removed from the piece, and checked by rendering a board that never asked for it.
- **Four shared pieces changed 103 of 123 boards.** The views list, the right panel's tabs, the table's header, and the status bar are in almost every frame. The redraw was mostly reading the built components first, then a few functions; the cost was checking, not drawing.
- **Applying the review made its boards near copies of the ones redrawn from them.** Views 5 and Review 5 now differ by a title. They stay because the code's comments name the Review boards by number, which is a reason to name a board for what it shows the next time a review draws some.
- **A board drawn as built showed a fault in the build.** With the Filter control the build added to a grouped toolbar, Grouping 3's count ("1,281 groups") runs under the toolbar's right end at 1440 px with both panels open, and Grouping 1's is cut off whole. The board draws what the toolbar's code does (its left side clips, and nothing in it shrinks); it wasn't looked at in the browser this session, and joined the roadmap's next item, "The chips' wait".

## M18 part A: the table's part, and the design session (2026-12-01)

No results note: Tycho records no measurements. A1's timings are in `docs/DECISIONS.md`, "Scope", 2026-12-01, from `perf/sort-rows.ts`; A2's boards are on [the design canvas](https://claude.ai/artifact/CR8skvUDrUsVxE4zXJtRmK), the Grouping page.

**Surprises:**
- **The table needed nothing.** The question was whether an arrow's press, which reaches Tycho only through the delegate's `sort`, could wait for a copy without a new answer from the table. A refusal already leaves the table's order and pages untouched, so "asked, building" is a refusal the host reads as none, and `set_sort` later finds the copy built. The one place a refusal still costs is `replace_rows`, which clears a sort its source refuses: the build orders the copy before the replace.
- **The viewport-filled mark can't time placeholders.** It marks a frame that *becomes* filled, so a sort whose first page landed before any frame drew placeholders set no mark, and the timing script waited forever for it, read first as the app hanging. Each frame's drawn cells (`?cells`, timestamped as the frame writes them, not sampled at the next animation frame, which reads the frame before) are what tell placeholders apart.
- **Keeping the rows keeps the old copy.** The rows on screen are read from the sort before, so it stays held while the new copy builds; on a file near the memory line the admission now refuses sooner than a sort that dropped its old copy at the press.
- **The toolbar's count was cut because it sat inside what clips.** Every option board drew the fault at 480 px until the count moved out of the clipped part of the row; whichever thing gives way first, the count must not be inside the part that clips.

## M18 part B: the engine and the controller (2026-12-01)

No results note: Tycho records no measurements. The wasm's size is in PLAN's evidence; the decisions in `docs/DECISIONS.md`, "Scope", 2026-12-01.

**Surprises:**
- **Three of the four faults were one fact about the table: it tells the source its sort again only once an update ends.** A filter's rows replaced before their copy was built were refused there and the sort cleared; the first landing written dropped its prepared copy at the end of the update, so the table's own ask after it found nothing and cleared the sort too (the native test caught it); and a flag cleared on every source sort was cleared by that ask. Anything that must hold until the table asks again has to be held by the view, not the caller.
- **A sort asked back to the order on screen never reached the source.** The table's `set_sort` does nothing for an order it has, so the ask for the sort in between lived on and landed later. The give-up belongs where the controller's sort meets the table (`table::sort_to`), not in the source.
- **Making the table's source generic over the engine's runner moved the four cases from the browser to native tests.** A fake engine that holds a copy's `CREATE` until the test releases it, under a real tall table, is enough to replay each in order.

## M18 part C: the chips, in the DOM (2026-12-02)

No results note: Tycho records no measurements. The decisions in `docs/DECISIONS.md`, "Scope", 2026-12-02.

**Surprises:**
- **A fit that only steps back on a resize never steps forward on one.** The first `useFit` measured overflow after each render and widened on the ResizeObserver, so a narrowed window, which renders nothing, left the row clipped (overflow 122 px at 1280) until something else re-rendered. The observer has to measure both ways.
- **The ring couldn't follow the task.** A sort's task exists only after its hold, and a view sharing a copy has none of its own, so the chip times its own wait.

## M18 part D: the browser check, the docs, and the close (2026-12-02)

No results note: Tycho records no measurements. The evidence is in `docs/milestones.md`, M18's D1.

**Surprises:**
- **Moving the copy off the table hid it from the Engine tab's sharing.** The tab knew which views share a copy by the table each one reads, and a copy building off the table isn't one any table reads yet, so two views asking one sort each showed a copy of its own until it landed. Only `sorts --shared` asked that question; the native tests of the ask never looked at the tab. What a view will read has to be found through its ask, not its table.
- **A view has a typed sort at once; the table has it only once the copy is in.** The checks written before the chips' wait read `__tychoView`'s sort as "landed", so one read "Sorting by…" on its chip, and a timing read a copy still building as done. A check that a sort is in reads `tycho:sorted` (the table), not the view.
- **On a small file the chip's wait is too short to see.** On GCAT a sort's copy is in before the ring's 0.4 s, so the three-browser runs check its words alone; the ring, the × mid-build, and the frames drawn whole need ×3 or the 1 GB CSV, and run in Chromium only.
- **A view has two copies while it re-sorts.** The one it holds (stamped and sized as its own) and the one building off the table; the review found the Engine tab's first fix traded one for the other. Any account of what a view reads has to carry both until the copy lands.

## M19 part A: the check, written and run at HEAD (2026-12-02)

No results note: Tycho records no measurements. The runs and what they found are in `PLAN.md`, M19's A2 and B1; the decision in `docs/DECISIONS.md`, "Scope", 2026-12-02.

**Surprises:**
- **The check changed the app it checked.** The build log wraps the bridge object Rust holds, and its `query` passed on two of the three arguments, so the app's background lane (the profile's queries, groupings, `duplicates`, "Show all rows") ran in the foreground under every check that logged builds, `sorts.ts` and `builds.ts` since they were written. Every run had to happen again, and two of the four kinds of failure seen first didn't come back. A wrapper around something the app calls passes everything on: `(...args) => query.apply(given, args)`.
- **A seed isn't a reproduction.** The random session picks its turns by what the page shows (an arrow drawn, a chip waiting, a task listed), so the same seed takes another path when a build lands a moment earlier: seed 3 hung once, found a stray once, and passed once. Narrowing starts from the turn's line and the build log, not from the seed.
- **A hang looked like a busy page and was an idle one.** The renderer pinned at 100% read as a loop in the app's main thread; paused, the main thread was idle, waiting on a query, and the CPU was DuckDB's worker, in the same process. The queries out name what's stuck; the stack of the page doesn't.
- **Two of the strays were the probe's.** A view holds tables that aren't its rows' yet: an index built while it was parked, rows' index and copy waiting to land. `__tychoBuilt` named neither, so I3 read them as leaks; one was a real fault behind them (F3), found only by showing the view again.

## M19 part B: what the runs found, fixed (2026-12-02, sessions 1 to 8)

No results note: Tycho records no measurements. Each fault's fix, test, and run again are in `PLAN.md`, M19's B1; the decisions in `docs/DECISIONS.md`, "Scope", 2026-12-02.

**Surprises:**
- **Session 1 (F1, F3): the build's own list of steps couldn't name a filter's step.** A filter typed while another's index builds replaces that build, and the first's step leaves it, said not counted, so a Stop matched against the build's entries found only the second's and fell back to stopping both: the first fix passed its native test and failed the page. The step is in the log's history (back from the current entry while each has the filter), not in what's waiting.
- **Session 1: a parked view's landing ran ahead of its own event.** Rows that waited for their copy land as the view is shown, and `switch_view` then runs `sync_rows` in the same update, before the table's `Sorted` reaches the controller: the controller still had the stopped sort and asked its copy again. On a shown view nothing runs between the two, which is why the same Stop worked there. Whatever runs after a table change in the same update reads the controller, so the controller has to be told in that update.
- **Session 2 (F5): a build "never queued" was a command never typed.** The view had no filter at all, which no queue fault could leave: the line had gone to the canvas. A view switch focuses its table in GPUI, but the page's focus moves only at GPUI's next frame, which builds answering hold back, and a command bar opened in between closes as that frame lands. Every probe added to watch it (a read before Enter, a focus log) slowed the check past the gap and hid it; a small script that did only the race showed it. Where a step's effect is missing, check first that the step reached the app; a check waits for the switch to land, not for the list to say it did.
- **Session 3 (F2): the fault was wider than its reproduction, and the cost wasn't the rows'.** A sort over "Show all rows" was the case found, but its condition, the grouping aggregated again, costs every build over it, "Show all rows"' own index most: 1,685 MiB on ×27 over 1.57 M groups, twice its estimate, where 13 groups fit. The estimates were each measured on one file and a few groups, and scaled by rows; the condition's cost turns on the groups, and an index's had no fixed part a smaller file shows. Measure a new kind of build at both ends of what drives it, not only of its rows. And seed 3, run again for F2, failed at HEAD on the check's own probe (F6): the random session had been pressing arrows read from another view's layout since A2, a press nothing judged until one opened a menu.
- **Session 4 (F6): a guard that skips hides the fault it guards.** Since session 3 the check drew no arrow from another view's layout, so most arrow turns pressed nothing and every run passed; only made a failure (the layout the shown view's within 2 s) did it say that the probe was wrong, 26 s into seed 3. A check of a probe compares everything the app says about the same thing (here the view's widths and hidden flags too, not only the names, which every view of one file shares).
- **Session 5 (F7): the larger file hid the estimate's shape.** A grouping's estimate was written from ×27 alone, as a figure a row, and fit there by luck: ×27 and ×3 share their 1.57 M groups, so the same peak (93 MiB for `duplicates pdes` on both) read as 2 bytes a row on one and 20 on the other. Measured on both files on one build, the rows dropped out. Before scaling a peak by what a build reads, measure two files that differ in that alone. And a check that passes has to be shown failing: `peaks.ts --estimate` had read refusals from the notice since session 4, where only a sort's and a filter's are said, so a refused grouping would have passed with no peak; a control that refused every grouping showed it, and showed a failed view's count saying "Reading groups…" for good (F8).
- **Session 6 (F4): the stall was in the other thread, and its rate was the machine's.** Every stall report read the page's main thread, which was idle; DuckDB's worker was where the CPU went, and its stack, read through the debugger (DuckDB's wasm keeps its function names), named the fault at the first failing run: a build's commit checkpoint spinning on a table lock that a read paused between its slices held, which a single thread never gives back. What looked like a sort's wedge after a cancel needed neither: a build and the app's own index page reads were enough. The rate swung run to run (5 builds in 7 at first, then none in 18 an hour later, at the same code), so a check that met it by chance couldn't show the fix; one that put the read in the background lane, paused for the build's whole length, fails at the fix's parent every run. And F8's fix found its twin: the refused "Show all rows" showed the file's whole count under an empty table, the same fault on a view of rows.
- **Session 7 (B2, the second reader): the fault the runs never met was found by reading.** Six sessions of scenarios and seeds had passed through the filter's Stop path, and none reached R1: a Stop whose rest is no filter while the rows on screen keep one (a clear waiting on the stopped filter's build), whose step `sync_rows`' branch for no filters never counted again. A random run varies the turns, not the states between them; reading a branch for the states it doesn't handle named the steps, and the step written from it failed at HEAD as read. Its fix took two code reviews: the first kept the steps in state another path took back, and could count a clear's step twice; counting them in the Stop itself, after the rows are asked, left nothing for another path to misread. And a passing run said nothing about whether a fault's own step ran (R3): a verdict now lists what it skipped. Run again on the final build (B2.2), every reproduction passed with nothing skipped on a fault's own step; seed 3 drew 9 arrow turns where session 4's drew 12, as a seed's turns follow the app's answers, so a seed names a run, not a fixed list of steps. The review of R1's fix (B2.4) found its failure paths wrong in the same way twice: one branch read whether the rows were given and its twin read only that nothing was refused outright, so a refused sort counted as an answer. No step reaches either, so they're fixed as read; a `Result<bool, _>` asked `is_ok()` is the shape to look for.
- **Session 8 (B3): the copy that "landed at once" was still building.** The failing step's own words said its rows' copy was in before the ring could show, and the plan was written from them: a copy kept past its Stop, or a fast one. The build log said neither: the stopped ask's tables were dropped at every timing of the Stop, and the second ask's copy was a `CREATE` nine seconds from its answer when the check ended. The check had taken "no ring, no 'filtering', a new count" for landed, which is also what the toolbar shows between an index counted in under 0.4 s and its wait turning 0.4 s old; this file's index takes about that long (0.39 to 0.47 s over these runs), which is why it failed some runs and passed others. A check's end condition is a claim about the app: read it from what the app holds (the view's rows still waiting), not from a control drawn late on purpose, and read a failure's message as the check's guess until DuckDB's side agrees.

## M19 part C: the runs, the docs, and the close (2026-12-03)

No results note: Tycho records no measurements. The runs are in `PLAN.md`, M19's C1; what their code review found, in C0; the decision in `docs/DECISIONS.md`, "Scope", 2026-12-03.

**Surprises:**
- **C1's runs: the one failure in forty seeds was a state the first pass missed by a moment.** Seed 4 passed, then failed I3 on the same turns: a duplicate parked while its own index built holds that index until it's shown, by design, and has no copy to name meanwhile; in the first pass the index was in before the switch. The settle read had been taught that held index for the tables it names (A2) and not for the copy it asks of every sorted view. Fixed by showing the view and requiring its copy, not by passing over it, and given a step of its own in `closes`: three more runs of the seed never met the state again, so only the step shows the check's change does anything.
- **C0: the review's finding was true, and the fault was the decision not built for a parked view.** The reviewer read a `Later` step left counting where a parked view's Stop returned early. Its step at HEAD showed that and more: no step said the rows stayed, and the view shown again built the stopped index again, the Stop undone, as F3's was. The branch's comment said so on purpose ("built again when shown"), against the decision the shown branch was built from. The suggested fix (rebase the steps before returning) would have settled the step and kept the undone Stop; reading the decision first found the twin to copy. A review names a symptom: run its step before taking its fix, and read the branch against what was decided, not against its own comment.
- **C0: a guard that can't fire is still worth making exact when a reader has to prove it can't.** R6 took a walk through three functions to show its case unreachable (the step kept only where its rest isn't the rows on screen; a table with filters applied always has its index). One comparison, the build's filters against the filters asked, makes it true where it's read.
- **C0's review: a fix written from where the entries "should" be did nothing, and only its step said so.** The review found an earlier filter's step left "Not counted" after a later filter's Stop. The first fix merged the entries the replaced build had left in `uncounted`; it compiled, read well, and changed nothing, because `sync_rows` drops those entries a few lines after storing them when the next build is for other filters. The step written for the finding failed the same with and without it. The entries were in the log, where F1's fix had already learned to look (session 1's lesson, met again). And the fix for a parked Stop had copied the shown branch's test for "asked by `undo` alone" (no entry its own), which is also true of a build with only later steps: copying a twin copies its faults, so read the twin's condition against its words first.
- **C0's second review: three reviews of one function, each finding the state before it.** `stop_one_filter` asks an index again for the entry current once more, and tagged that entry by what its step did, not by how it came to be current: one `undo` had given back became the build's own, so the next Stop un-landed a step landed long before and cleared the screen's filters. Each review walked one step further back in the session than the last (a filter typed; a `hide` before it; an `undo` before that). An entry's tag is its history, and the log holds it: whether it has its count already said which it was.
- **C0's third review: when each fix of one function is the next review's finding, the function isn't the fault.** The reply-based test for an entry `undo` gave back was wrong for an entry never counted, found within the hour. Three fixes had each tried to work out, after the fact, how an entry came to be current, from state that drops it; none could be right for every history. The patching stopped there, with two faults left open and written as cases, and the rows' bookkeeping goes to a milestone of its own as a state machine with a model test (`docs/DECISIONS.md`, "Scope", 2026-12-03). The sign to stop earlier: a second finding in the same function, found by reading, that no run had met.
- **C1's rerun: the seed that had failed met its state again, on the check that now reads it.** Three runs of seed 4 after the check's fix never parked the duplicate inside its index's build; the rerun's did, the settle read showed the view, and its copy was there. A fix to a check for a state met by chance is proved by a step that makes the state (`closes`'), and only confirmed by the seed. The rerun was 64 minutes for 2 hours of list: what a change reaches was read from the first run's logs (no seed had pressed a filter's Stop or typed `undo`), not assumed.


## M20 part A: the research and the table of transitions (2026-12-03)

No results note: no code, and Tycho records no measurements. The table was `docs/research/tycho-rows-transitions.md`, removed at the close (its content is `crate/src/rows.rs` and `.claude/rules/tycho/rows.md`); its decisions, `docs/DECISIONS.md`, "Scope", 2026-12-03.

- **The side nobody had reviewed had the same fault, and one read found it.** The filter side kept a tag on each waiting step and went wrong rebuilding it; the sort side kept none, and finds its step at each Stop by walking the log (`Log::sort_ended`). Read with the filter's cases in mind, the walk gave the twin of the worst of them at once: a sort's Stop after an `undo` says a step that landed long before was stopped. No scenario stops a sort after an `undo`, so it is read, not run, until the swap's first step runs it. Four reviews had found the filter's by reading one function; none had been pointed at the other.
- **Once the plan is a rule run from the facts, most of the tags aren't needed.** "Counting", "Not counted", and which steps wait for which filters are read from the pending entries and what's asked, so the slot that kept a replaced build's steps and the three walks that found them have nothing left to do. What can't be read is how an entry came to be current, and that one fact, kept, settles both faults left open.
- **A refusal had two answers by when it came,** and writing the table's cell is what showed it: refused as its copy was asked, a filter's steps failed; refused at its admission, its rows landed unsorted and counted. Neither path's author had been wrong; no one place said what a refusal does.
- **A first recommendation didn't survive a question about the queue.** Asking a parked view's copy at once read as the simpler model until the queue was checked: builds run in the order asked, so it would run ahead of the shown view's. The rule that stayed ("a parked view starts nothing") is as simple and changes nothing a visitor sees.

## M20 part B: the type and its cases (2026-12-03)

No results note: Tycho records no measurements, and the module is unused (`PLAN.md`, B4, has the wasm's size with and without it). The type is `crate/src/rows.rs`; the two cells decided, `docs/DECISIONS.md`, "Scope", 2026-12-03.

- **The table's own procedure read two ways, and only writing the branch showed it.** "End the pending, then what the current entry asks is asked" is one sentence for a Stop and a failure, and with an earlier step waiting for other filters it gives two behaviors: every step stopped, or the latest stopped and the earlier's index asked again. Each is consistent with every traced case. Asked before the code, it took one question; guessed, it would have been the fifth review's finding.
- **"The pending" needed a shape the table hadn't drawn.** The steps a Stop ends aren't every entry not answered yet: one `undo` left behind is pending too, and stopping it would take its way back. The waiting steps are the ones back from the current entry through what each was taken from, so each pending entry keeps the entry it came from, a second fact about it beside how it came.
- **What the research left unread held the model's gaps, not its faults.** A view whose rows a task makes, every group's rows needing an index with no filter, and a view's opening were each a few lines in `sync_rows` and `open_view` that the table had no row for; none contradicted it. The opening was where today's fault was: a view whose first index fails counts for good.
- **The fake that carries effects out caught the tests, not the type.** Both first failures were sequences that didn't reach the cell they named (a Stop the machine already treats as the whole build's). The world's checks after every event are what made 38 of 40 pass on the first run mean something.

## M20 part C: the model test (2026-12-03)

No results note: Tycho records no measurements. The test is `crate/src/rows/model.rs`; its run and what it found, `PLAN.md`, C1 to C4; the two cells decided, `docs/DECISIONS.md`, "Scope", 2026-12-03.

- **The first 150,000 sequences found two faults, and a fault planted on purpose found two more.** Of nine faults put into the type to see the test catch them, two passed: a filter's Stop that left the filter asked, and a sort's Stop that ended nothing. Every invariant from the reviews was about what must stay consistent, and a Stop that does nothing is perfectly consistent. The check that a Stop stops what it names took ten lines, and the type as it stood failed it twice within 30,000 seeds. Planting faults was meant as the proof that shortening works; it was the best test of the invariants themselves.
- **The owner's invariant found what the others couldn't see: a Stop that leaves no trace.** "Every Stop the visitor presses gets an answer in the log" failed on one of the guidance's own cases (a sorted view, a filter, the sort chip's ×: the rows came unsorted and nothing was said), which every earlier check passed, since the rows and the log agreed. It also found a fifth fault, a going back dropped from the pending while a step still waited on it. "Exactly one answer" didn't survive: the whole build's Stop says every waiting step stopped, by decision. And the fix needed no new step: where a sort's Stop would end none, it is what the chip's × at rest already is, the visitor's "Clear the sort".
- **Events drawn blind reached little.** Any event for any of four views, 3,000 seeds: 3 going backs refused, none refused twice, and every view opened mostly stopped before its first rows. Choosing four events in five by where the model stands (a job out is answered or stopped, a filter stopped is one asked, a refused going back is asked again) reached 193 and 8 in the same seeds, and the sequence is still plain data, so deleting events shortens it as before.
- **"Parked and shown anywhere ends the same" holds only of a stretch with no answer for a job started inside it.** A parked view starts no build, so an answer in the stretch has no job to land on, and what comes after differs for good reason (a Stop then ends two steps where one had landed). Stated with that condition the comparison ran 23,804 times in 80,000 seeds and never differed, which is the model's "parked is held effects" holding, not a weaker check.
- **Four of the five faults sat on a going back or an arrow, the two ways a view asks rows no step of its own asked.** The fourteen cases had each once; the model's finds were each with one more event beside it (a filter typed after the going back, a failure under the arrow, an `undo` onto a step taken from the going back).

## M20 part D: the swap behind the workbench (2026-12-03 to 2026-12-04)

No results note: Tycho records no measurements. The swap and its checks are in `docs/milestones.md`, M20's D0 to D6; the parked land, `docs/DECISIONS.md`, "Scope", 2026-12-03.

- **The reproduction run before the swap failed exactly as read, all three ways.** Part A had found the sort's Stop over `undo` by reading alone; `chips`' new step on the old build gave the sort dropped, the landed step said stopped, and no step saying the going back stopped. Run first, it made the swap's pass on the same step evidence and not a coincidence.
- **The one failure in D6's checks was the probe's, and it put a cost on the table.** `filters` failed I3 and I4 on a parked view holding the copy of a sort asked since, beside the copy its table read: `__tychoBuilt` named only the second. Naming it made the run pass, and also showed the parked view kept two copies until it was shown, which led to the decision to land a parked view's rows on its table at once.
- **Two steps that had skipped as races ran once a filter slow enough was found.** "Its index was in before the Stop" was the machine being fast, not a fault. `filter full_name contains a` reads long enough to be stopped mid-build, so both steps now run every time and `--no-skip` holds them.
- **Swapped in whole, the workbench and the log lost 2,440 lines,** and no check needed rewriting to fit the decisions the model applied.

## M20 part E: the runs, the cleanup, and the close (2026-12-04)

No results note: Tycho records no measurements. The runs and what they found are in `docs/milestones.md`, M20's E1 to E1.2; the decisions, `docs/DECISIONS.md`, "Scope", 2026-12-04.

- **The run outside the short set found what the cases and the model didn't.** `sorts` wasn't among D6's checks, so E1 was its first run on the machine, and it failed three checks. A refused duplicate's sort went back to its opening's sort, and the copy built for it landed in an event of its own whose clear took the refusal's line. The view showed the sort it went back to with nothing said. The log and the rows agreed, which is all the model checked; the line on the page was never among its invariants. It is now: a refusal's line outlives every event but the visitor's own.
- **Widening what the model sends found faults older than the part, inside seeds already run.** C had passed seeds 1 to 80,000. E1.2 had the model send every Stop refused, the refused fallback, and an action that clears a filter and sets the sort. Three faults came up, two of them at seeds under 80,000 (36900, 40360) and one past it (106887). A seed count measures only the events the generator can make.
- **A review against the contract found the workbench still deciding in four places,** none of them failing a check: the sort's Stop had no refusal check, every group's count was rewritten beside the machine, a refused fallback was said by the workbench, and a land the table refuses was handled there. The first three moved into the machine. The fourth stays the workbench's fallback, loud while measuring, since no run has met it.
- **The rerun on the final build passed everything the first time,** in 68 minutes of runs, including `sorts`' step 7, which reaches in a browser what D0 and D4 couldn't: `undo` closing a view from a step taken from nothing.

## M21 part A: the research (2026-12-04)

No results note: no code, and Tycho records no measurements. The research is `docs/research/tycho-engine-recovery.md` at the repo root, removed at the close; its one decision, `docs/DECISIONS.md`, "Perf tooling and budgets", 2026-12-04; what each check found, `PLAN.md`, A1 to A6.

- **The failure left over for this item was the cliff under the budget, and both were a signed shift.** "Prefetch registered for bytes outside file … file size: 0" had been filed as a rare failure near DuckDB's limit, and the 2.1 GiB cliff as DuckDB refusing to store. Reading the shipped runtime for the message's "file size" gave one line (`HEAPF64[(ptr >> 3)]`) that explains both, and a test holding 2.3 GiB showed it in four seconds. Two months of budget, limit, and empty-chunk check sat on a fault nobody had looked for, because the symptom read as a limit.
- **The trackers had nothing, and a stranger's pull request had the answer.** The search the check asked for found no issue in DuckDB's or DuckDB-Wasm's trackers, and one merged fix in an unrelated project describing the cause. It was a claim until the pointers were logged here; searching for the message's exact words, outside the two trackers named, is what found it.
- **The spec's own suggestion ran into a decision a day old.** "The rebuild can fill the task queue in order, the shown view first" needs a parked view to build, which was decided against on 2026-12-03, and a place in the queue for the shown view, which is an open question. Rebuilding a view when it's shown needs neither, and is the path a view of every group's rows already takes at its opening: the machine had the cell, under another name.
- **Recovery's first problem is the half second before it.** Every call in flight is rejected at once, and each caller handles its own failure before the app knows the engine is gone, so the views' machines hear "your filter failed" before anything can tell them otherwise. And a failure's reason is text by the time the workbench has it. No table of transitions shows this; the read from the worker's listener forward did.
- **The check's stop needed nothing from the app.** The plan weighed a throw timed by a probe against a `?bench` switch. The engine already listens for an `error` event on an object the page holds, and a synthetic one runs its real path in all three browsers.


## M21 part B: a file opened as 0 bytes, fixed in the engine (2026-12-04)

No results note: Tycho records no measurements. The patch, its checks, and their numbers are in `engines/duckdb/docs/DECISIONS.md`, "Engine and bridge", 2026-12-04 (the second bullet); the check is `perf/heap.ts`. **What it costs:** the engine's chunk, loaded after first paint, 196.3 → 200.7 KiB (46.6 → 48.0 KiB gzip, 39.8 → 41.1 KiB brotli); the app's wasm is unchanged.

- **The bug was one shift, not two.** `openFile` also mallocs, and a signed pointer there would have broken `HEAPU8.set` at a high address too. It doesn't: Emscripten's `applySignatureConversions` already returns `malloc`'s pointer unsigned, so the shift into `HEAPF64` is the only signed step, and moving those writes is the whole patch.
- **DuckDB's module can't be reached from the worker's global.** The self-check needs it to test that `HEAPF64` can be swapped before any file opens. DuckDB passes it to `testPlatformFeature` while it opens, so the wrapper takes it from there. A bump that stops calling that function fails the load with a reason, never `Ready` unguarded.
- **A null open with the reason set first reads well in DuckDB's words:** "Opening file 'tycho/heap-12.parquet' failed with error: …". The runtime's own failures go through `duckdb_web_fail_with`, and calling it from outside costs nothing. So the guard alone turns every short read into an open that fails and names the file.
- **Firefox and WebKit can reuse a dropped table's memory, so after a drop they open low.** In Chromium every open after the drop landed past 2 GiB. In WebKit none did (1.69 GiB), and in Firefox it changed from run to run. In those two browsers the dropped phase proves nothing about the patch, so the check reports it instead of failing it. The held phase reaches past 2 GiB in all three.


## M21 part C: the design session, the decisions, and the parts (2026-12-04)

No results note: no code, and Tycho records no measurements. The boards are on the design canvas (the Frame page's "When DuckDB runs out" 1 to 15, the Grouping page's warning board); the decisions, `docs/DECISIONS.md`, "Scope", 2026-12-04 ("…decided at its design session"); Parts D to K, `PLAN.md`.

- **The research branched on the file's type, and the owner's rule was the figure the type stood for.** "By itself for a Parquet file, asked for a CSV above a size" was three boards and a threshold nobody could name. The first open's time is one number the page already holds, it covers a slow Parquet file and a small CSV correctly, and it is the estimate that makes the question worth asking. Drawing the type's rule is what showed it was a proxy: its cost line had to invent "a first read of over 2 s" to say where the size was.
- **Drawing found two cells the table had missed.** A view being built again has a Stop, and section 3 said only that a Stop "ends what waits": with no step waiting it ends nothing. It lands in the refused rebuild's state, decided on the same board. And a slow file's read had no way out but the file's menu, so the haze gained "Close the file".
- **"Stop and Close work" was true and drawn nowhere.** The owner read the waiting view's board and saw no Stop or Close on it. A claim in a caption about what still works needs its control in the picture, or the words that say where it is.
- **A quick recovery needs a board of its own for the moment after.** The first set drew the page while DuckDB starts and never the second after, when the rows are back and nothing says why they blinked. The owner's "always say what happened" is that board: the notice.

## M21 part D: the warning's measurement (2026-12-04)

No results note: Tycho records no measurements. The table and the verdict are in the root `docs/research/tycho-engine-recovery.md`, section 6, "The run", until the close; the decision, `docs/DECISIONS.md`, "Scope", 2026-12-04 ("No memory warning before a grouping"); the raw runs, `perf/results/raw/groupings-d3-*.jsonl` (gitignored).

- **The conditions fixed first decided it in one pass.** Pass 2's 10M groups of a 64-character key stored at 3,179 MiB, where 20M BIGINT groups with every summary had already failed lower. Once a pass lands on both sides of the limit, no predictor can put a 1.25× gap between them, and the repeats and pass 3 only checked that the cases were stable and that held memory adds. Without the four conditions in writing, the near miss (1.05× without `each`) would have read as "close enough" with a hand-picked line.
- **The control wasn't one.** Sum and avg were in the matrix as the cheap summaries, and they cost more per group than a median and fail first at 30M groups. A distinct count costs a fixed 1.1 GiB (its values scale with rows) before its groups cost anything. The research's per-summary state bytes would have predicted the opposite order.
- **The 2026-11-28 failure was the key, not the median.** A median over 30M BIGINT groups stores, twice more at 3,089 and 3,101 MiB. The earlier run's 30 million keys were text, and 30M text groups fail with `count` alone.
- **A test file of random text doesn't compress.** "A few GB" was 8,617.5 MiB: the md5 keys are incompressible, and the 64-character columns are most of it. It took 12.5 minutes to build, distinct counts included.
- **The runs were quicker than planned:** 10 to 30 s each, and 110 runs took about 50 minutes, not two hours. A fresh page and registering the file from disk cost about 5 s.
- **"Three times near a boundary" needs the list of boundaries written out.** The repeats were chosen by eye from two tables, and six cases on a boundary's side had run once: the code review found five, and listing every row's boundary found the sixth. All six agreed when run again.
- **zsh again:** a command kept in a variable (`$G args`) is one word, and `g` is an alias here, so a function named `g` won't parse. Both failed at once, before any run.

## M21 part E: the warning struck (2026-12-05)

No results note: no code, and nothing measured. D4's verdict was no warning, so the part is the board's removal (the Grouping page's `Warning-editor` and its title, gone from the design canvas and its generator) and the PLAN's paragraph saying so.

- **Speccing both outcomes before the measurement made the losing one cheap.** Part E was written as "built or struck" with the strike's whole content in one sentence, so the verdict needed no new planning: one board out, one paragraph changed, and E1 to E3 left struck through, not rewritten.

## M21 part F: the recovery's type and the rows' new cells (2026-12-05)

No results note: nothing measured but the wasm, 3,093.4 KiB brotli against 3,090.5 (`just tycho check`), for two machines nothing calls yet.

- **A restart that transitions by itself races its own stop.** Written as the table has it (Restart: stop the engine, then go on as if it had stopped), the engine's report of that same stop arrives a moment later, in Starting, where a stop means the file closes. The fix needed no engine generation: Restart only stops the engine and remembers the visitor asked; the report every stop sends does the rest. One path was the decision already; taking it literally is what made it safe.
- **"Reuse `unbuilt`" needed a second fact.** `unbuilt` had meant two things at once: the rows have no table, and no rows are chosen. Five readers wanted the second (a going back that waits, a filter's Stop, a step that changes no rows). Rows lost with the engine are the first without the second, so `forgot` sits beside it, and without it a hide taken during a rebuild was said as a going back refused.
- **A rebuild that fails asks again unless something says not to.** The plan runs after every event and builds whatever is asked and not shown, so "rests until Try again" is a fact the plan reads (`rest`), set before the failure's own cells run: with a step waiting, the step fails as it always did and the view still rests.
- **"As a refused sort does today" can't hold while DuckDB is down.** A refused sort lands the rows without it; a blamed one has no engine to land on, and dropping a sort an earlier step set would break "what it was, less the step that was running". The steps that asked the rows end instead. Not the table's cell: the owner's to confirm.
- **The table had no row for the page with no file, and a blank cell is a press with no answer.** One machine for the page, with a stop that says what was open, was simpler than one a file, and showed four cells nobody had decided. Built first as the least that could be (a Restart with no file said nothing; one on the first screen after a close did nothing; one during a first read closed the file), each was wrong once read as the visitor's press: someone pressing Restart mid-read wants the load mended, not closed. The owner's rule replaced all three: Restart always restarts and always says so, which also took the table's blanks in Starting and Opening, where a new engine can hang as the old one did.
- **"The workbench untouched" met a closed match.** A new effect needs an arm wherever effects are carried out, so `rowing.rs` gained one line that does nothing.

## M21 part G: the model test (2026-12-05)

No results note: nothing measured but the wasm, 3,093.3 KiB brotli against Part F's 3,093.4 (`just tycho check`).

- **The new events found four faults older than the engine's stops, in sequences with no stop in them.** Seeds 1 to 80,000 had passed at M20's close. Adding events to the generator changes what every seed makes, and the same seeds then reached a sort's Stop that dropped the sort the rows on screen already had, a refused index and a refused copy each asked once more by the step under the one they ended, and a later step over rows nobody had chosen asking a refused index for as long as it was refused. A seed count counts one generator's sequences, and a new generator is a new run of the old machine.
- **"What it was, less the step that was running" needed a second run to compare with, not an invariant.** The engine stopped at a point a seed chooses, recovered, and drained, against the same events with the blamed build failed in its place: 76,547 comparisons in 100,000 seeds. It found what no invariant named (a refused going back no longer rewritten after its rows were built again; a blamed copy read differently because its rows were already marked without a table). It needed an entry in the other run's log where the stop's mark goes, or every later id differs for no reason.
- **Rows with no table made an unreachable state common, and three readers had assumed it away.** A step that changes no rows never waited once rows were at rest. Over rows being built again it waits, and the readers that took a lone later step for a going back said "Couldn't go back" of a hide, then asked the refused copy again each time it was refused. Part F's lesson about `unbuilt` again: a fact with two meanings shows only when the second becomes reachable.
- **A fact the plan reads must say when it holds.** `rest` stopped the plan whatever was asked, so a failure whose fallback asked other rows left the view asking them with nothing built. It now holds only while nothing is asked beyond the rows that rest.
- **Writing a fault to plant showed a second form of it that nothing checked.** "A refused rebuild asked again" was checked right after the refusal. Asked again at the next event instead, it would have passed, so the model now holds that rows at rest start a build only on the visitor's press. Seventeen faults planted, each caught by the check meant for it.
- **Half the first failures were the model's own, and each said what the workbench will have to do.** Its Stop checks said "at rest" of rows that are never at rest while they're built again. And to stand where the workbench will, the model had to decide four things the machines don't: when the shown view's rows are settled (now `Machine::waits`), when a task is queued again (its view shown, DuckDB back), that a step is refused before the machine, and where Retry's button is (wherever the engine is down and no recovery is offered). Those are Part I's, written down before it starts. One is Part H's: Restart pressed twice before the stop is reported must report one stop, or the second lands on the engine just started and closes the file.

## M21 part H: what the engine gives recovery (2026-12-05)

No results note: nothing timed. The engine's chunk 200.7 → 200.9 KiB (41.1 → 41.2 KiB brotli); the wasm 3,093.7 KiB brotli against Part G's 3,093.3, with only `?bench`'s stop hook calling the new API yet.

- **"Told when it happens" had an obvious shape that would have let an unlocked engine start unseen.** Rust marking itself down from the host's callback, with the bridge forgetting the engine at the stop, leaves the moment between the two (Rust hears in an update of its own) when any call starts a new engine nobody locked. The engine already had one path a stop is heard by: a call refused, and the bridge forgetting the engine only then. So the callback asks Rust to send one call for the dead worker to refuse. Part F's lesson again, on the engine's side: the one path, taken literally, is what makes the new way safe.
- **A doubled stop needed nothing new.** Two `stop()`s before the report are two refusals of one engine, and Rust's generation already ignored the second: what the model test's engine assumed, the real one did by its existing rule once `stop()` itself answered as a call does.
- **A Restart must not ask Rust whether the engine is up.** A lockdown that fails leaves its worker running while Rust refuses every call; a `stop` that checked `down` first would leave that worker and make the next Retry meet it. `Engine::stop` goes to the bridge whatever Rust thinks.
- **A stopped load would have passed through "didn't load", and the first fix reported it twice.** Read in the code, not seen on the page: the warm-up's rejection made `run` set `Failed`, the stop's own report `Stopped` an update later. `run` naming it `Stopped` too made two reports, and the code review found the late one could land on a quick Retry's `Loading`. `run` now sets nothing for a stop: the warm-up's call reports it, once.
- **An interface the observatory never calls still reached it.** The TanStack contender's test fakes the bridge's type, so a fourth member failed its typecheck inside `just observatory check`, not in Tycho's lint: an engine's interface change is checked where every consumer typechecks.
- **The forgetting test passed first time, so its faults were planted:** the `DROP` at a forgotten copy's last holder, and its `CHECKPOINT`, each let back in and each caught. It still missed a holder: a copy prepared off an unshared view's table is held by its `PreparedSort` alone, and the code review found `forget` reached only the view's order.
- **The check that showed `stop()` worked went around the rule it was checking.** Runs 4 and 5 called `stop()` on `?bench`'s bridge from the page, so the bridge forgot the engine at a refusal Rust never heard; they passed only because the app had a call of its own in flight. The code review read it from the rule ("forgotten at a refusal Rust hears, never sooner"). Stopped through `Engine::stop` instead, the app now hears with nothing pressed, which the old runs could not have shown.
- **A callback into Rust from inside a call Rust makes is a re-entry.** `stopped` ran synchronously in the stop's body, which `Engine::stop` reaches from inside an app update; a host passing it to Rust would borrow the app twice. It runs in a microtask now.
- **A failed `just observatory check` says nothing of the steps after its failure.** Both runs that failed (parity, then `tail.ts`) left the later steps unrun, `page --check` among them; run one by one, two more failed, each a timing check no engine call reaches. Whether a failure is load is read from what the check times: `tail.ts`'s clock drift was one 7.6 ms stall between two clock reads in the feed's worker, which passes at 0.1 ms only on a quiet machine (`apps/observatory/PLAN.md`, "Known bugs").

## M21 part I: the workbench swapped (2026-12-05)

No results note: nothing measured but the wasm, 3,106.9 KiB brotli against 3,093.7 after the code review's fixes (`just tycho check`; 3,105.5 before them), for the recovery carried out, its words, and the gate.

- **The failures arrive before the status does.** The engine sets its `down` flag as the first call hears the stop and its status an update later, and each build's failed answer runs in between. Hearing the stop at the status would have let them through as ordinary failures; hearing it at the first failed answer that finds the engine down caught them, and then the engine's `retry`, which runs only once the status says down, had to wait an update for it.
- **The model's holder stood where the workbench does, and still didn't have its views.** A duplicate of a grouping's view reads a table a task stored, with a machine that was never told a task made its rows: after a stop it would have landed every row of a table that was gone. No seed could find it, since the model has no view that shares another's table. It was read from the workbench's own `Stored`, shared by an `Rc`, while writing what `Forgotten` forgets.
- **"What failed" was read from the job that answered, and a stop has no answer.** The first run of `perf/recovery.ts` printed the blamed sort's reply as "Couldn't filter": the log names a failure from the job the event carries, and `Lost` carries none. The native tests and the model compare an entry's end, not its words, so only the page showed it.
- **A probe published a render at a time misses a state that passes within one.** The check first read the recovery's states from `__tychoWorkbench` and saw "running → closed" for a stop that had gone through Starting. The gate's steps miss none, and they were already there.
- **An awaited gate would have tested another program.** The decision said the workbench awaits the gate; the effects are carried out in one turn, and an await only while measuring puts a turn between them that no visitor's page has. Called and not awaited, it still lands every stop: the stop it asks is a turn away, and every step it names takes several.
- **The owner's rule looked like a hang.** The CSV fixture's recovery "never finished" in a script written to wait for it: its first open took over 3 s, so it was offered, and waited for a press no page draws yet. Read from the probe's state, not from the timeout, it was the rule working.
- **A table that forgets its sort must be told none, in the words it was given.** `Rows::sort` takes only the sort a land gave it and hears any other as an arrow's press; clearing what it reads and then telling the table "no sort" is taken, where the other order would have said "DuckDB is starting again" to a press nobody made.
- **"Made again" was written as "answered before", and a task that only waited never was.** The remake skipped its entry and the bar, right for a view whose task had answered once and wrong for one still in the queue at the stop, whose entry then said "Grouping…" for good. The code review read it from the two paths disagreeing (the failure settled the entry, the success didn't). What tells them apart was already on the page: the entry still says it is asking.
- **A read that stops at a budget doesn't stop at the same row twice.** A CSV's chunks are sized by how long the last took, so the row a budget ends it at is timing's. Comparing rows after a re-read called an unchanged file changed; the review saw it from `Sizer`, no run did.

## M21 part J: the page (2026-12-05)

No results note: the reload timings are the line's evidence, in `docs/DECISIONS.md` ("Scope", 2026-12-05, "The page while DuckDB is down"); the wasm 3,109.9 KiB brotli against Part I's 3,106.9 (`just tycho check`), the frame's React chunk 148.4 KiB.

- **A board can offer what the browser won't do, with the reason already on record.** "Open it as it is now" was drawn after the research had found that Chromium and WebKit refuse a held `File` once its bytes change; nobody read the two side by side until the button was built. A file dialog must open inside the press, so the page couldn't even try the handle first. The owner chose the dialog. Before a board offers a press, check what it needs from the browser against the research's tables.
- **A later decision outranks an earlier board, and only building both together shows it.** Board 12 drew "Restart DuckDB" waiting while DuckDB starts; Part F's decision (Restart works in every state, since a load can hang) came the day after. Nothing flagged it: the board's caption and the decision's bullet each read fine alone.
- **"At rest" and "the stage" disagreed for rows that couldn't be built again.** The machine's stage stays at Index while the rows asked (those on screen) have no table, which is right for the plan, and the status bar and the filter chip read it as "Filtering…" forever after a rebuild's Stop. No native test reads the page's words from a stage; a screenshot did.
- **A Parquet file comes back in about 2 s at any size, a CSV in about its first read.** Registering a Parquet file again is the same few calls at 1.7 MB as at 1 GB, so the line between quick and slow is in practice CSV-only: every Parquet file measured is recovered unasked, and the line sits in a wide gap (a 17 MB CSV at 2.2 s, the 170 MB fixture at 11.4 s).
- **A script that waits for "running" right after a stop passes before the stop is heard.** A stop at rest reaches Rust through the bridge a turn later, so the first scratch run "showed" a recovered view still waiting. `perf/recovery.ts` already waits for the state to leave Running first; any new script must too.
- **A Stop is a question to DuckDB too.** The silence line was hidden for a task whose Stop was pressed, as if stopping were done; a stuck DuckDB answers the cancel no more than the query, and the task keeps the queue as `stopping` for good. The code review read it from the line's condition; the case a visitor is most likely in (they pressed Stop first) was the one left without a pointer to Restart.
- **The contract review found what the diff review couldn't: rules broken across parts.** `/code-review` read Part J's diff; the review against `rows.md` and recovery's header read Parts F to J together and found a Stop taken as a step while down (the model refuses it), a reopen that outlived its engine, and a Restart that promised views a new open drops. None was in Part J's lines, and no check failed on them.
- **On the sample, a view's rebuild ends before its haze can be read.** The rebuild's haze, its Stop, and the rows at rest need the 170 MB CSV and a sort over most of its rows in a second view; on GCAT the check reads only that the rows came back.

## M21 part K: the runs, the docs, and the close (2026-12-05)

No results note: Tycho records no measurements. The wasm 3,111.3 KiB brotli against Part J's 3,110.8 (`just tycho check`).

- **A check run in one browser for six parts found four things in its first run in the other two.** `recovery` had only ever run in Chromium. In Firefox and WebKit it met two of the check's own faults (a logged object Firefox prints as "JSHandle@object"; a second page load whose aborted fetches WebKit logs), WebKit's refusal of a changed file logged as a failed resource, and a real gap in Safari: it blurs a button as it presses it, with no `relatedTarget`, so the haze forgot the focus was its own and the keys went nowhere after "Read it again". Run a new check in every browser it names the part it's written in, not at the close.
- **The line between quick and slow was measured in Chromium alone, and the other two browsers sit on it.** The 170 MB CSV fixture opens in about 11 s in Chromium and in 3.1 s (WebKit) and 3.5 s (Firefox), across the 3 s line, so the check's slow path was a coin toss there; it now holds the first registration back 3.5 s. Part J4's "no file measured falls near it" holds for Chromium only: in Firefox and WebKit a CSV the fixture's size is asked about or recovered unasked by a fraction of a second. Whether the line moves for them is the owner's.
- **The milestone's list of scenarios was the check the check lacked.** K2 named a Restart with a build out, a wedge cured by Restart, and a refused rebuild; `recovery` had none of the three, and every part since F had passed without them. Written here, the refused one found the rest's note starting in lowercase: a refusal's words are written to follow a colon, and the rest made them a sentence. Read a check's scenarios against the spec's list before its runs, not during them.
- **`waitForFunction` with a predicate that returns a Promise never waits.** The handle is to the Promise, which is truthy, so it returns at once; `jsonValue` then gives the Promise's value. The observatory's TanStack contract passed only while the copy reached the clipboard before its first read. Poll from Node, or return a plain value.

## M22 part B: the pivot's engine half (2026-12-06)

No results note: Tycho records no measurements. The wasm 3,115.8 KiB brotli against M21's 3,111.3 (`just tycho check`).

- **A decision's premise was a guess, and the check that would have passed anyway found it.** Part A decided the row keys' count could be approximate, "a few percent low", and sized the cell's margin on it. `approx_count_distinct` on native DuckDB strays a fifth either way (123 keys as 147, 20,000 as 15,676), which showed only because the check compared the state's count with the keys counted by hand; the research had the figure already (`full_name` 13% over) and nobody read it against the margin. A number a decision leans on gets its own measurement before the decision, not the function's reputation.
- **A check whose SQL depends on a query's answer needs two passes, or it tests a made-up answer.** The grouping's check prints all its SQL up front. A pivot's is written from the values it reads, so one pass could only have carried values written in the test, and the read, the order, and the cap would have gone unchecked on DuckDB. The check now reads, hands the answers back to the crate, and runs what it writes; the values' read's first run met two DuckDB parse errors no string comparison would have (`at` is a keyword; a `UNION`'s `ORDER BY` needs its second half wrapped).
- **Every case passed first time, so the planted faults were the evidence.** Eleven new cases green on the first run says as much about the check as the code. Taking NULL's branch out failed six cases three ways, and swapping two columns failed eight; without them the by-hand comparison was unproven.
- **One new operator moved five tests that list every operator, and the page.** The crate's operators are the completion's, the refusals' words, and the filter editor's list, so `not in` showed in all three the moment it existed: completion would have offered what the grammar refused, so its one line came forward from Part D, and the page's editor gives it one value's field until Part E.
- **"Never a column" was decided for one value and was true of a class.** The NUL's rule fell out of `filter::literal` refusing it; the same function refuses a date outside four-digit years and a NaN. Built as "whatever `literal` can't write", the rule needed no list, and "Other"'s `not in` agrees with its cell for all of them.

## M22 part C: a view's filters as a set (2026-12-06)

No results note: Tycho records no measurements. The wasm 3,116.4 KiB brotli against Part B's 3,115.8 (`just tycho check`).

- **"Compare as sets everywhere" was wrong for the two places that compare in order to redraw.** With equality the set's, the view's probe and completion's copy of the view stopped being published when only the order changed, which is exactly the case the part exists for. No native test saw it (the machine built nothing, as decided); a twenty-line scratch run in Chromium did, because it waited on the probe. A type that changes what `==` means needs every `==` on it read twice: once for the comparisons that should loosen, once for the caches that must not. The review then found the same hole one level down (a grouping's own filters, inside what a view is made of) and a test that had stopped testing: it asserted the chips' order with `==`, which no longer reads order, so it passed with the chips swapped.
- **The search for "what keys on filters" ended at a string.** Nothing in Tycho hashed or named by filters; the engine's shared copies and the profile key on SQL text. So the fixed order didn't need a key, a hash table, or a call into the engine: one function writes the `WHERE`, and it now writes it in one order. The decision's "anything that names, hashes, or caches" was three nouns for one seam, which only reading the engine's `Copies::find` showed.
- **A slice that can't be reached by accident did the audit.** `Filters` has no deref to a list, so every place that indexed, sliced, or compared the old `Vec` failed to compile, and each fix had to say `drawn()` or `fixed()`. The review's list of comparisons at `d3704c0` was complete, but the compiler found the two it couldn't have: a group's view's name read off the tail of the list (`filters[grouping.filters.len()..]`, wrong the moment a duplicate is dropped), and `where_sql`'s refusal naming a filter by its place.
- **Widening the generator reshuffled every seed, and the new seeds found three old cells.** The model had passed 100,000 seeds at M21's close; with two new events in the mix, seeds 11598, 29370, and 51018 fail, and each fails the same way on the commit before this part, with no filter's order in any of them. A count of seeds passed is a statement about one generator: a change to it is a new search of old code, and what it finds isn't the change's.
- **The model's comparisons read tables as text.** "Stopped and recovered ends where no stop ends" printed each table's rows with `{:?}`, so the first run after the type flagged the same filters in two orders as two endings. The table's order is read by nothing (its SQL is the fixed order's), so the comparison now prints the fixed order; a check that compares by `Debug` inherits every field's layout as a requirement.

## M22 part C3: `view`'s unsteadiness (2026-12-06)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, C3.

- **The failure's words named a bug the trace didn't have.** "code VARCHAR at its kind's px" after "arranged" had passed read as a width taken, then lost when the column widened, and the plan's reading list followed it into `retype` and `set_columns`. One scratch run that logged each change to the probe showed the width had never been taken: "arranged" checked the type and the load and not the width it was named for, so its timed-out wait passed in silence. A check's step that waits for something should fail on it there, or the next step's failure gets the blame.
- **A canvas table's targets move under a growing file.** The row gutter widens by a digit and a separator at 1,000,000 rows, 15 px, and every column moves with it; a press aimed from the layout a frame earlier lands somewhere else. The sample never grows, so only the CSV's run met it, and only when the press came near the millionth row: on a quiet laptop more often than a busy one (5 and 6 in 20, against C2's 11 in 16), since the load is faster there and the edge drag lands nearer the threshold.
- **The view is published before the page is laid out for it.** Firefox's presses came 45 ms after `__tychoView` named the sample, while the page's frame still held the first screen's layout, so a press at the header's place hit the top bar's command button, and the command bar it opened swallowed the presses after it. Waiting for `elementFromPoint` to be the canvas is the one wait that reads what a press needs; the other checks that press the canvas right after an open may race the same way.
- **"Not this part's" took both builds and the same counts.** C2 had Chromium's form on this build only, three times; twenty runs each showed it on both at the same rate (11 and 10). Three failures can't tell a regression from noise; twenty can, here because the rates came out alike.

## M22 part C4: an entry's id after a stop (2026-12-06)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, C4.

- **One log for every view made the comparison stricter than any rule.** "Stopped and recovered ends where no stop ends" printed the log by its ids, which are one counter across views, so it asked two views' arrow sorts to land in the same order with a stop and without. Nothing decides that order: each view's machine knows only its own entries, and the workbench rebuilds a view when it's shown. With no stop, the model's drain answered view 1's task first; with one, restoring the views built view 0's copy first. When a comparison fails on one seed of 60,000, ask what it compared before asking what the code did.
- **Renaming ids is safer than dropping them.** Leaving the ids out would have hidden a view's `current` pointing at the wrong one of its own entries. Naming each id by its view and its place among that view's entries keeps that check and drops only the order across views; the named case swaps two of one view's entries to show the comparison still sees it.

## M22 part C5: a Stop while DuckDB is down that says nothing (2026-12-06)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, C5.

- **The bug was in the state, not the words.** The log read the same with the fix and without: the going back's reply was already "Not counted", and an ordinary rest drops it silently too. What was wrong was an entry waiting for rows nothing asked, which only the check "every Stop that meets something leaves an answer" could see. A machine whose invariants are about what it says needs some about what it holds.
- **The invariant as first worded was one rule too wide, and the tests said so at once.** "Nothing asked beyond the screen, nothing pending for other rows" after every event failed a decided case (a Stop over rows built again says two steps stopped); checked after failures only, it still failed a seed where a waiting step's own failure must go back through the steps it was taken from. The rule's real edge was already in the header, as the condition for a Stop that meets nothing: no step waits but ones that changed none. Before writing a new invariant, look for the condition the code already guards on.
- **A sweep past the seeds searched before finds more than the item.** Seeds to 100,000 found 51221 (the same rule, failing while rows are built again rather than with DuckDB down) and 74810, an older cell of its own, now C6. Turning the fix off on purpose is what showed the new cases test it.

## M22 part C6: a task's view drawing rows with no table after a restart (2026-12-06)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, C6.

- **A guard on one rule of the plan is a guard on one rule.** `want` refused to start a build while a task makes the view's rows, so "nothing is built while `making`" read as true; but the plan's last rule, every row lands with nothing to build, never passes through `want`. Before a view first opens that can't be reached (the rows on screen are already every row); after a stop the rows on screen can be a step's, so `undo` to every row reached it. When a state can be entered a second way, read every exit of the rule that guards it, not the one it was written for.

## M22 part C7: a step counted before its view's rows exist (2026-12-06)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, C7.

- **The seed named one path, and the reply had three.** The model failed on the plan's rule 1; guarding it made the seed pass, and the named case written next still failed, because `say` writes a waiting step's reply from the facts and read rows not made yet as settled. The model never checked what a waiting step is said, only how it ends. A fix that makes the seed pass is where reading starts: write the visitor's view of the case (here, what the log says while it waits) before trusting it.
- **"Being made" was two states with one flag.** A view made the first time has no count; one made again after a stop has the count it had, and the stop rule says waiting replies stay as they were. A guard on `making` alone failed seed 1710 at once, the stop rewriting a count as "Counting". The machine needed the fact it didn't hold (its task's rows were in once), not a wider guard.


## M22 part C8: two lists of the same values in another order (2026-12-06)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, C8.

- **A set of filters made of ordered filters is only as much a set as its parts.** `Filters` compared as a set, but each `Filter` still derived its equality and hash, so a list's order came back one level down, in the SQL text the engine's copies key on. Making the filter's own equality, hash, fixed order, and SQL read one function (`listed`) put the rule in one place, and the only tests that broke were two of the pivot's that had read "Other"'s `not in` in its columns' order: the writer C8 was decided for.

## M22 part D: the pivot's grammar, controller, and view (2026-12-06)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, D1 to D5.

- **Which side keeps the second name decided how a miss fails.** A pivot's columns have two names, `c3` for DuckDB and a label for everyone else. Counting the readers settled it: about sixty places read a column's name to show it or match it, and five write it into SQL. With the labels as the names and the SQL names beside them, a writer I miss asks DuckDB for a column that doesn't exist and fails at once; the other way round, a reader I miss draws `c3` in a chip and no check sees it.
- **A view's columns arriving after it opens was the engine's question, not the controller's.** The controller grew its columns in one function. The table's source had been given its names once, at its making, and a sort or a find by index would have named a column the list didn't hold: found by reading where the names go before writing the task, not by a failure.
- **The first scratch run in a browser passed, and that proved less than it looked.** Every command I typed was one the native tests already ran. What the browser added was what no native test reaches: the task's three steps in order, Stop in each of them on 42 M rows (the values' read alone takes 5 s on a debug build, so two "different" stops both landed in it until the gates were printed), and the haze over a view that already has its columns.
- **A generator's floor is a claim about reach, so it's set from a run, not from a wish.** The first widening asserted floors the seeds couldn't meet: a task's view was open in about one seed in thirty, so "closed while its task ran" happened once in 3,000. The invariants held throughout; what was wrong was how rarely the new events met a task. Opening one half the time, and steering at it where there is one, is the widening; the floor is then what the run reaches with room to spare.
- **"Counting rows…" was true of the machine and false of the page.** The rows on screen had no table and none was being built, which the machine calls unbuilt and the stage reads as an index to come. The fact that settles what the page may say (is anything sent to DuckDB?) was already there, `down`; the reader just didn't ask it.

## M22 part E1: the group editor's Pivot field (2026-12-07)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, E1.

- **The check read as page work, and half of it was the crate's.** Part D left the page a disabled select; the line under it needed words, a count from the profile, and a read of DuckDB that nothing but a task had sent before. Asking the plan for the grouping of the editor's own line made that read the task's SQL with no second writer, which is also why the line can promise the columns: it runs `Across::take` on the answer, as the build will.
- **The call the plan named for the switch couldn't carry it.** `set_shade` looks for a pivot's spread columns, and a pivot has none until its values are read, so a press followed by the call did nothing, silently. Found by reading `spread_from` before wiring the switch, not by a failure; a scratch run would have shown a shaded pivot and nothing else.
- **An entry's words are only seen where it has no command.** The owner chose an entry "whose words say so", and the first build wrote the words and showed none of them: the log draws the command in their place. The entry is in words alone now, as a drag's is.
- **"As a catalog question does" was a comparison I chose, and the review chose the other one.** I had flagged the read as unadmitted and reasoned it was like `top`: stores nothing, runs in the background. The read it's actually like is the task's first step, which part D's review had already put behind an admission. The fix wasn't an admission, though: a line of words doesn't deserve a turn in the queue, so it just isn't sent beside a build.

## M22 part E2: the pivot's toolbar and its cells (2026-12-07)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, E2.

- **Two of the part's checks were written as things to look at, and both were false when looked at.** "At a phone the key stays pinned" and "a long label cut with … in its header" read as the table's behavior, already there. The key was pinned in the view's state and not on screen: the table drops a pin past half its width, and a text column opens wider than half a phone. The header was never cut: the table opens a column as wide as its name. Neither failed anything; a screenshot after a sideways scroll, and a made-up CSV with a 60-character value, showed them. The sample has no long label among its largest values, so the sample alone would have passed the check.
- **A decision made on a board's width quietly assumed the build's widths.** "Every key pinned, the first alone at a phone" was decided beside a board that draws the key 124 px wide; the build's was 245. The boards' widths were part of the decision, and nobody had read them as such.
- **The menu's line says the view's real name because the plan was asked for it.** The board's sketch ("country = China and orbit = Low Earth") isn't what the views list shows. Running the cell's own `rows` line through the plan gave the name with no second writer, and the same native case proves every spread cell's line opens exactly `cell_rows`' filters, "Other" and a value named `null` or `Other` among them.
- **My scratch script failed four times before the build did once.** A column off screen, a layout probe that doesn't follow the sideways scroll, a Tab that left the popover: each looked like a broken menu for a minute. Reading the failure's screenshot before the code was the faster order every time.
- **I drew a control from one fact and ran it on another.** The switch was drawn where the grouping has a spread; the call behind it acts where the view has spread columns, which is later. Part E1's lesson was this same call doing nothing before the read, written down that morning, and I still wired a second door to it. The review found it by reading the two conditions side by side; no scratch run on the sample could have, since its read is over before a chip can be pressed.

## M22 part E3: the Pivot boards read beside the build (2026-12-07)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, E3.

- **A note carried from the last part was wrong.** E2 listed the profile's "find duplicates" lead as running a refused command in a grouped view; the crate has dropped that lead outside a view of the file's own rows since 2026-11-29, with the guard in the panel's cache key. One look at a pivot's key column's profile settled it. A carried finding is a claim to check, not a task to do.
- **The widest difference was a default nobody chose.** Every spread column opened at a `BIGINT`'s 185 px, so Pivot 1's four visible columns were two. No decision had picked 185; the table just used its kind's width. The fix is an estimate (7.5 px a character, the table's own, plus 66 for the header's badge, arrow, and padding) that put "Chang Zheng 4B" and "Kosmos 11K63" whole on the first try.
- **The tokens and the page's pixels agreed to the hundredth.** Dark's darkest fill computed from the oklch tokens at 4.54:1 and read off a screenshot at 4.55:1. Measuring on the page was worth doing once to trust the arithmetic next time.
- **A perl one-liner put a test assertion into the crate's first line.** Its `|` delimiter turned the pattern into an alternation that matched the first "at" in the file. The node scripts that assert each string occurs exactly once never do this; I should have used one.

## M22 part E4: focus under the haze and the disabled toolbar (2026-12-07)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, E4.

- **A list of where the focus may not be taken from is never finished.** The first fix named the fields a visitor types in; the review found a menu's item, a list of options, a popover, and a sheet each let through. The decision already said it the other way round (the table, the body, a button), and the code now reads it as written: an allow-list, where a place nobody thought of keeps its focus.
- **Focus and blur don't say where the focus is.** A chip's focus was tracked by its own events, and a click on the page's ground or the chip's removal left the flag saying a chip held it. Asking `document.activeElement` at the render that disables the toolbar is the one reading that can't go stale.
- **A check that failed on the new code failed the same way on the old one.** `rests` failed every Firefox run, which looked like the part's regression until the page's two files were stashed: the press came in the half second the haze has no Stop. Running a failing check on the code before the change is the quickest way to tell the app's fault from the script's.

## M22 part F: the pivot end to end, a second reading, the runs, and the close (2026-12-07)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M22, Part F.

- **A check's helper was right only while nothing had scrolled.** `group.ts`' `cell()` aimed at a column's content `x` without the table's `scrollX`. Every grouping before the pivot fit on one screen, so it never mattered; a pivot's 26 columns made it aim at the wrong cell. The helper reads the layout's own offset now.
- **Reviewers given the contracts, not the conclusions, found what part-by-part reviews hadn't.** Every one of F2's four findings sat in code reviewed at its own part. Three came from one idea none of those reviews tested: a value is what its column compares it as, not how its JSON spells it (`1` and `1.0`, two spellings of one time, a `FLOAT`'s `0.1`). The part reviews checked each part against its spec; the contracts asked what any two values must do.
- **A decision's commit runs the checks of the files it touched, and an older check kept the old behavior.** E4 decided the haze never takes the focus from a field typed in, and ran `recovery` and `group`. `views` expected `duplicates`' haze to take the focus from the command bar, which stays open on its answer. The app was right; the check was stale until the final runs read it.
- **Two probes published at different moments make a race that only load shows.** A Stop publishes the task list at once, while `__tychoBuilt` and the log are published at the workbench's next render. `interplay`'s `stops` read them in that gap and failed 5 times in 28 runs, 4 of them beside another heavy run, while 14 runs alone in a row passed. The trace (DuckDB's log: no `CREATE`, only the copy's `DROP`) said it was the read, not the rows, before any app code was opened.
- **The pivot's estimate was met with room on every file.** Its peak over the grouping's ran 14 to 20 bytes a cell at 1.57 M row keys by 26 columns, under the 24 decided from A1's timings. The margin set for an approximate row count covers the spread between files now that the count is exact.

## M23: what reviews found outside their diffs (2026-12-07)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M23.

- **A decision named a piece that didn't exist.** "The shade's icon in place of `#`" read as settled, but Tycho had no shade icon, on the page or the boards; it was drawn and chosen in the session. A decision about a visible piece is read for every piece it names before its milestone is planned.
- **Six characters cut a board's count.** "Cells: " on the values chip pushed Pivot 5's count past its 832 px crop. The build steps the toolbar down and never cuts the count; the board had drawn every step at its widest, so it's drawn at the step the build takes there.

## M24 part A: the totals' SQL timed, and the row decided (2026-12-07)

No results note: Tycho records no measurements. Evidence in `PLAN.md`, M24's A1 to A3 (the raw runs in the gitignored `perf/results/raw/totals-2026-12-07-*`).

- **The form the decision named was the costly one, for a reason that had nothing to do with it.** "Show all rows"' `EXISTS` peaked at 1.8 GiB on 42 M rows, and the same `EXISTS` against the stored table, the obvious fix, saved time but not memory. Both sit in the scan's `CASE`, written so DuckDB-Wasm doesn't push a text comparison into a Parquet scan, and that `CASE` builds over every row. A semi join to the kept keys, with no `CASE`, read the same rows at 45 MiB. A gotcha's workaround holds for the shape it was written for, not for every query that borrows its form.
- **A median's peak read as nothing.** A view of medians over 42 M rows, whose state holds every value, read 2 MiB at its peak in DuckDB's counted memory, where a `distinct` on the CSV read 53. The count seems not to see every aggregate's state, so a `median`'s or a `distinct`'s estimate is measured with `perf/peaks.ts`, not read from `MEMORY_SQL`.
- **A bench's NULL compared as NaN.** Two sums agreeing to fifteen digits failed the check, because a NULL cell parsed to NaN, which equals nothing. A check that compares numbers compares their text first.

## M24 part B: the totals built, and drawn in the page (2026-12-08)

No results note: Tycho records no measurements. Evidence in `PLAN.md`, M24's B1 to B3.

- **A table shown again says nothing of where its columns are.** The table reports its layout only when it changes, and a parked view's table hasn't changed when it's shown again, so a row laid out from those reports would keep the last view's places. The workbench keeps each table's last layout and scroll and sends the shown one's as the shown table changes (`send_footing`).
- **The page's fit didn't fit, twice.** In JS, `getComputedStyle(element).font` came back empty, so a canvas measured the totals in its default 10 px font and every float "fit"; and `toFixed` isn't the table's rounding (no trimmed zeros, no scientific, a small value rounded to `0`). The fit moved to Rust as the table's own rule, ported, from the budgets and advances its layout probe already reports.
- **A pin counts places, hidden ones included.** The layout's `pinned` is a count of places, and a hidden column keeps its place at width 0, so a list of shown columns sliced by it pinned one too many.
- **Turning the table's `footer` off didn't make the wasm smaller.** 3,151.9 KiB brotli with it on and the canvas row set, 3,153.4 with it off and the page drawing the row: the page's side (the layout probe on for grouped tables, the row's writing) costs about what the feature did.

## M24 part C: the totals read through the page, and the close (2026-12-08)

No results note: Tycho records no measurements. Evidence in `docs/milestones.md`, M24's C1 and C2.

- **A CSS rule that looked right never applied.** The canvas was to end a row higher by its `bottom`, but gpui-pre-web sets `height: 100%` on the canvas itself, and a height outranks a `bottom`, so the totals row sat over the table's last row and its scrollbar's foot. B3's screenshots, taken at the top of the rows, couldn't show it; a check that asked for the row right under the canvas found it at once. A layout an element's own inline style also sets is read from where it lands, not from the rule.
- **The spec's numbers were older than its data.** C1 asked for "All 69 years, and NULL"; GCAT's `end_date` holds 70 years and a NULL group, which the row said all along. A check's expected numbers come from the data at the time it's written (native DuckDB here), not from a spec's sentence.
- **Hiding the key hides the row's words.** The key's cell is where the totals row says how many groups it totals, so with the key hidden the row has numbers and no words; with several keys, hiding the first loses them though the second is shown. Asked of the owner at the close, not decided here.

## M25 part A: the summary's SQL timed, and the readout and density decided (2026-12-08)

No results note: Tycho records no measurements. Evidence in `PLAN.md`, M25's A1 to A3 (the raw runs in the gitignored `perf/results/raw/summary-2026-12-08T*`).

- **The page read's own form was the costly one for a range.** Under a filter, a page reads its rows by joining the index's slice to the file, which is cheap for 1,024 rows; over a selection's range the join's hash holds the whole slice, 1.5 GiB for every cell of 42 M rows. Because the index keeps the file's order, the rows between the slice's bounds, filtered by the same `CASE` again, are the same rows, at 5 MiB and faster. A form chosen for a page's size doesn't carry to a range's.
- **The decision's shortcut had a figure missing.** A whole column was to be read from the profile's exact stage, which turned out to hold a mean and no sum, and to cost more than the summary's own query (median and distinct count). Read what a source holds before deciding to reuse it.
- **A bench's text comparison failed two equal sums again.** Sums of doubles read in another order differ in their last digits; the totals bench met the same thing a day earlier (a NULL as NaN). A check that compares two forms compares numbers within a tolerance from the start.
- **Density boards a zoomed-out canvas can't tell apart.** Four boards differing by 13 to 20 rows in one height read the same to the owner at the canvas's zoom; the count was only in their titles. Boards that differ in scale say their difference in large type on the board, or sit side by side in one board.

## M25 part B: the summary's SQL and its check by hand (2026-12-08)

No results note: Tycho records no measurements. Evidence in `PLAN.md`, M25's B1 and B2.

- **Native DuckDB reads a zoned time in the machine's zone.** The session's `TimeZone` was the laptop's, so a check by hand that cast a `TIMESTAMPTZ` to a `TIMESTAMP` would have compared local times against the app's UTC ones, where DuckDB-Wasm has no ICU and reads every zoned time as UTC. A check that reads zoned times on native DuckDB sets `TimeZone` to UTC first.
- **Checking the crate's read, not only its SQL, took a pass more.** Running the crate's query on native DuckDB proves the SQL; the figures the readout shows are the crate's read of the answer (an exact sum added in Rust at the widest scale). Node can't hand Rust Arrow bytes, so each answer comes back as text in its DuckDB type and the test builds the Arrow the engine's reader reads. A check of a read builds its input in the reader's own format.
- **DuckDB fails a whole query when one column's sum overflows, and `try` doesn't catch it.** An exact sum of a `HUGEINT` or a `DECIMAL(38, s)` past 38 digits raises "Overflow in HUGEINT addition" and takes every other figure with it; `try(sum(x))` raises the same. The fallback had been written for adding columns in Rust, where it never mattered. An exact aggregate's overflow is a second query, sent on DuckDB's words.

## M25 part C: the workbench sends the summary, and density in the crate (2026-12-08)

No results note: Tycho records no measurements. Evidence in `PLAN.md`, M25's C1 and C2.

- **A land's events arrive after its own effect.** The table clears a block's selection inside the land, but its `Selected(None)` reaches the workbench only at the end of the update, after the rows' `TableTakes` effect has run. Reading the table's selection as the land is carried out, not waiting for the event, keeps the readout from settling a query for a range that's already gone.
- **A constant named for "the one density" was a second copy of the table's rule.** The totals row's float fit took 16 px of padding as fixed, true only while Tycho had no density; at Compact the table pads 7 px a side. The page's copy of the row had the same 8 px and 14 px written in, which only the code review found. A length ported from a crate-private rule is ported as the rule (scaled by the text), not as its value at the base, and every copy of it is found by grepping for the value, not the name.
- **Fitting a figure and formatting it fought.** The table's fit falls back to its automatic digits when a format's text is too wide, which drops the grouping; a figure in the status bar has no cell to fall back to. Fitting the digits first and then dressing them in the format keeps both.


## M25 part D: the page (2026-12-08)

No results note: Tycho records no measurements. Evidence in `PLAN.md`, M25's D1.

- **A live region keyed on a line that changes by itself speaks too often.** The readout's live region was set 150 ms after its text last changed, which is right for a drag, but a whole column's count grows with every CSV chunk, about every 200 ms, so a screen reader would have heard each chunk. The crate knew what grows; the page didn't. A live region is keyed on what the visitor did (the crate's `steady` head), not on the text it shows.
- **Base UI's radio items don't close their menu on a click.** `Menu.RadioItem`'s `closeOnClick` is false by default, where `Menu.Item`'s is true, so the density menu stayed open after a choice and focus stayed in its popup. A menu of settings built on radio items passes `closeOnClick`.
- **A board's figures aren't the build's formats.** The Selection boards drew grouped sums ("1,453"), but Tycho's cells write a number with no format ungrouped, and "written as its cells are" was the decision. Read a board's sample text against the rule that decided it before calling the build wrong.
- **The page's check covered a view of rows only, and the review found the pivot broken.** Every range over a pivot's spread columns failed its read: the query named the columns' labels ("Low Earth"), where the stored table's are `c0`, `c1`, …. Find, the profile, and a sort's copy already read `sql_columns`; the summary was the one new query that didn't. A new query over a view's rows reads `Controller::sql_columns`, and a check through the page takes a grouped and a pivoted view, not only the file's rows.

## M25 part E: the check through the page, and the close (2026-12-08)

No results note: Tycho records no measurements. Evidence in `PLAN.md`'s M25, E1 and E2, now in `docs/milestones.md`.

- **WebKit runs out of stack on a union of a large CSV's chunk tables.** On the 1 GB CSV (131 chunk tables), every query that reads all of them at once fails in WebKit with "Maximum call stack size exceeded", `count(*)` included: a whole column's summary, and `group class` too ("Couldn't group"). Chromium and Firefox read it. The 178 MB fixture has about 20 chunk tables and passes, which is why no earlier check saw it. Nothing in this milestone made it; the selection's check is the first to read a whole column of a 1 GB CSV in WebKit. Logged in `PLAN.md`'s Bugs; the check's hand reads 16 tables at a time so its own reads never fail, and the app's failure shows in the app's words.
- **A check's "while it loads" needs a file that loads longer than its presses.** The 178 MB CSV finished in 3 s in Firefox, before two Shift-presses and a header press had read the readout; the 1 GB CSV (15 s) leaves room in every browser. A CSV's selection is also cleared mid-load by a column a later chunk widens (`set_columns`, as decided), so a reading while it loads is taken while the selection holds, and pressed again if a widening cleared it.
- **A press that doesn't take leaves the last range, which reads like a pass.** In WebKit a header press after the CSV's load was dropped, the block before it stayed selected, and the check compared the block's figures with the block's hand figures: both right, and the column never tested. Every press that should select a column now confirms the table's selection kind and place before reading.
- **A table's selection probe can lag the drawn readout.** WebKit's drag reported the range of the drag's far end while the readout showed its last; the check reads the selection after the readout settles, and again after the hand's reads, before comparing.

## M25 addendum: what its code review found (2026-12-08)

No results note: Tycho records no measurements. Evidence at the end of M25 in `docs/milestones.md`.

- **Three of the review's five findings couldn't happen, and one happened for a different reason than it gave.** R2, R3, and R5 each needed a state that the workbench never reaches: a view not shown yet still unparked, or a read out under a view with no rows. R4's claim (a huge value isn't fitted) was wrong, but its test found a real gap at the other end: a `UHUGEINT`'s small least was written "12345.0". Writing the failing test before the fix is what showed both.

## M26 part A: `read_csv`'s options tried, reading again measured, and what was left open decided (2026-12-08)

No results note: Tycho records no measurements. Evidence under A1 to A6 in `PLAN.md` until the milestone closes.

- **The research's proposal was wrong in the way that mattered: a correction isn't an option over the first sniff.** A delimiter, a first row as data, or a decimal comma written over the sniffer's first answer fails or changes nothing, because the columns and their types are that answer's. Each works when the sniffer is asked again with the option. Only a column's type can be written over it.
- **The feature the boards were drawn around was already DuckDB's.** The sniffer keeps a column of leading zeros as text by itself; what was wrong was a `02134` in a later chunk, read as 2134 with no error into a column fixed as a number. The bench found the real fault where nobody had drawn a board.
- **Keeping the old rows under the haze was the expensive half of Read 4.** The two copies add up (the 1 GB CSV: 306 MiB held, 659 at the peak, the new copy 350), so "the rows as they were" needed an admission against the budget and a second path for a file too large for two. Giving the old rows up first made a read again the recovery's path.
- **"The recovery's own path" closes the file in exactly the cases a correction meets.** Its `Opened` with other columns is a changed file, and its stopped read is a file that couldn't be opened: both Closed. A correction changes the columns on purpose and has a Stop, so it is the machine's own event, not the recovery's reused.
- **The first rule written for `undo` rested on a function that doesn't do what its name suggested.** `Log::set_rows` rewrites the entries' replies, not their states; `Controller::restore` is what keeps the file's rows out of a restored state. A fresh reader found it, with three cases the rule got wrong (two reads asked in two views among them). The rule that holds is `restore`'s own: the reading is the file's, never a state's, and a read's entry keeps what it changed.
- **A comma in a setting's label can't be a command's word.** The editor's `1.234,56` joins `read`'s parts when typed; the command says `decimal comma`.
- **The grammar's words are global.** A word added to them forces quotes on every column of that name in every verb, so `read`'s many words (`text`, `dates`, `first`, `row`) are read inside `read` alone.
- **A form's option described a behavior the app doesn't have.** "As a Stop of the first load does" was written from a state's name (`IngestState::Stopped`), which only a failed chunk or the budget reaches: a first load has no Stop. The owner was asked again with the fact right, and chose the same.

## M26 part B: the reading in the crate (2026-12-08)

No results note: Tycho records no measurements. Evidence under B1 to B4 in `PLAN.md` until the milestone closes. The wasm 3,176.0 KiB brotli, under the gate's 3,283.0 (`just tycho check`).

- **A cast isn't `read_csv`, and the bench's guard had two faults the bench couldn't show.** Part A priced the guard as "read the number columns as text, raise an error on a zero and a digit, cast the rest". With no marks set a cast and `read_csv` agree on every string tried; with `thousands = '.'` a cast reads `1.000` as 1 and `read_csv` 1000. And a cast that fails names no column, so the misfit couldn't widen one: the guard raises its own error with the column's number instead. A measurement of a form's cost says nothing of whether the form is right.
- **"Where every one casts" rounds.** A cast of `01.5` to a `BIGINT` is 2, so a column of decimals with leading zeros, read as numbers by that test, would have been whole numbers. The type is asked by a pattern first, then the cast.
- **The grammar as decided couldn't undo its own step for one kind of column.** A date column read as text had no command back but `undo`, which the plan's own check found when it had to say what `as numbers` does to it. Writing the refusals is what finds the missing verb.
- **A value written by hand was wrong, and the check was right.** `semicolon-missed.csv` read as found has 4 rows: the sniffer skips the one line with no comma, the real header, and takes the first data row for the names. The hand's 5 came from counting lines, not from reading what the sniffer does with them. A hand value that disagrees is read against the file's text before either side is changed.
- **A reading written from the answers before it doesn't fit a fixed number of passes.** The summary's check runs cargo three times; a CSV's reading asks a different number of statements by case (the dates' candidates, a chunk tried again for each column it widens). The crate's side is one test run until it asks for nothing, each case a function that returns its next statement or its end.
- **`first()` over `read_csv` gives the file's first matching value,** which is what the opening's line quotes ("02134"); `min` would have quoted `00501`.
- **Two lists that must agree were written from two tests of "text".** The reading honors `as numbers` where the sniffer's type is `VARCHAR`; the plan asked the filter's kind, which calls a time of day text, and the guard asked the correction's name alone. The code review found both. One function says whether a correction holds (`asked_as_numbers`), and whatever acts on it asks that.

## M26 part C: the opening, and the refusals (2026-12-08)

No results note: Tycho records no measurements. Evidence under C1 and C2 in `PLAN.md` until the milestone closes. The wasm 3,185.4 KiB brotli, under the gate's 3,283.0 (`just tycho check`).

- **The bench's file was refused and a shorter one of the same kind wasn't.** Part A found that DuckDB refuses UTF-16 with no byte-order mark at the sniff. A three-row file of it sniffs as one column whose name holds NUL bytes, and the next statement fails as a parser error with the name in it. "DuckDB refuses" was true of the file tried; the tell that holds is in the answer, not in whether there was one.
- **The first chunk is larger than what the sniffer reads.** The types come from 20,480 rows and the first chunk is 1 MiB, so a column can widen inside chunk 0. That was true before the guard and nothing said it: the column simply opened as text. The guard makes it common (one `007` at row 30,000), and the log and the facts now say it.
- **A plan's "until C1" was a dependency on D1.** Part B wrote that the catalog gives the reading once the opening keeps it. Keeping it and giving it are two things: given, `read` plans a step that no code carries out. The sentence was read against `Workbench::run` before the field was set.
- **A module gated to the web build can't hold the tests a check asks for.** `files.rs` was wasm-only for its three reads of a `File`; its kinds and tells are pure. The gate moved onto the three functions.
- **The opening's read had to change for a row of the facts.** "Year first (2026-10-01)" quotes the file, and no query read a date as written unless both orders parsed. One more column in the same read, and `read-check` holds it.
- **The lesson above was written and then missed by the code beside it.** "The first chunk is larger than what the sniffer reads" was known for the guard, and the opening's own read of that chunk still used the sniffer's types: one `N/A` at row 25,000 and the file didn't open, where before this part it opened with the column widened. The browser run had a file with zeros past the sample and none with a plain misfit there. A fresh reviewer found it; the read is all text now, and so is the numbers' test, which had the same fault from part B.

## M26 part D: reading again in the workbench (2026-12-08)

No results note: Tycho records no measurements. Evidence under D1 to D4 in `PLAN.md` until the milestone closes. The wasm 3,196.8 KiB brotli, under the gate's 3,283.0 (`just tycho check`).

- **"As the recovery makes them" held for the rows and not for the engine.** The plan gave a correction the recovery's own effects, and `Lose` forgets every table with no `DROP`, which is right only when the engine is gone. On an engine that is up it leaves every index, copy, and grouping behind. The correction got an effect of its own, and its order matters: one view forgetting marks a shared copy forgotten for the view still to drop it.
- **A terminal state stopped being terminal.** A view whose task failed "has no rows, and never will" was true while a file's columns never changed type. A read undone has to bring such a view back, and the model test found twice what "back" left out: its table still drew what it had before it failed, and nothing waited for its rows, so a later failure answered no one. It starts over as a view just made.
- **The count answered at once was the old read's.** A step over rows being built again is answered with the count kept, which a recovery can promise and a read can't: the first build of the flow logged "6 rows" for a view that then had none. The read's step is sent once the file is back, and a step before the rows land waits.
- **The failing view told the truth before the read's entry could.** A grouping fails when its task runs, which is when its view is shown; the read's entry is written when the read ends. Writing the grouping's SQL then, with no query, says the same refusal early.
- **A scratch check's first failures were its own three times in four.** The log's entry draws its command, not its words; the haze's line ends in an ellipsis; a column a later chunk made text is numbers in a read stopped before that chunk, and the notice says so. The fourth was real: a replaced read's entry said "Reading…" for good.
- **A fact the page didn't draw couldn't be checked as a visitor reads it.** The read's lines were in the frame and nowhere on screen, so the check passed on words it never saw until they were drawn, plainly, ahead of the page's part.
- **Half a seam is a wrong button.** The crate published "Read the whole file" as the notice's button a part before the page was to wire it, and the page's one handler for any notice button opens the Engine tab. A fresh reviewer pressed it in its head; the check had pressed the action, not the button. What the crate publishes for a press is drawn and pressed in the same part.
- **A replaced step stayed a step.** The read a second correction replaced kept its place in the log's chain, so `undo` went back to a reading no one had seen applied, at the price of a whole read. Saying "Not read" in its reply changed its words and nothing else.

## M26 part E: the page (2026-12-08)

No results note: Tycho records no measurements. Evidence under E1 and E2 in `PLAN.md` until the milestone closes. The wasm 3,199.7 KiB brotli, under the gate's 3,283.0 (`just tycho check`).

- **The haze's line written from the reading said nothing where it mattered.** Read 4's "· order_id as text" read like the corrections in effect, and that is what was built first; `recovery`'s own scenario reads `read spkid as found`, which leaves none, so the line was bare. The board's words are the change this read makes, so the line is written from the reading before it and after.
- **A board drawn empty was a rule the plan already had.** "Every column, decided" shows no chips once Semicolon is chosen, which read as decoration; the plan refuses a column beside a new delimiter. The editor had to hold its columns still and say why, or drop the visitor's chips without a word.
- **"The recovery's live region" was a line added with its words.** The decision named a region that exists only while the haze is up, inserted already holding its text, which a screen reader may not announce. A read's start, end, and stop got a region of their own that is always there.
- **Read 4 was drawn before the read became the recovery's path.** Its MiB count and its new types under the haze were the first design's; the build had taken the recovery's rows and old columns in Part D, and the board was the last place that still said otherwise. Read against the build, the board was redrawn rather than the build changed.

## M26 part F: the check through the page, and the close (2026-12-08)

No results note: Tycho records no measurements. Evidence under F1 to F3 in `docs/milestones.md`, M26. The wasm 3,202.2 KiB brotli on the reviewed build, under the gate's 3,283.0 (`just tycho check`, 2026-12-09).

- **A live region fed by the page's reading of state changes misses what happens between two renders.** A read of a 135 B file began and ended before React saw the recovery's state turn, so it was never said; three parts of the build and a code review passed it, since every file they read was slow enough. The news is now set by the crate as it happens, numbered, and the page only says each new one.
- **The undo of a read writes no entry, so "the newest entry's lines" were the undone read's.** The live region said "Read again: postal_code is numbers." as postal_code became text again. Only a check that listened to every news, in order, through a read and its undo, heard it.
- **The fixture is read again in about 3 s, faster than a check's steps.** The steps a read is to meet under the haze (a second correction, a view switch, a sort, Stop) landed after it ended. Slowing the chunks' registrations slowed nothing: a read again reuses them. Each chunk's `CREATE` held back in the page, on the check's ask, kept every step inside the read.
- **A correction during the first load has no row count to show.** The first load never ended, so the haze says a percent where every other read says "N of M rows"; the check took the board's form for both until it met it.
- **A format can't be pressed on a file's column yet.** F1 named one kept across a read, but no control sets a number format on a file's column (a grouping's columns are formatted by the grouping); `Controller::retype` drops one natively, and the page will check it once a control sets one.
- **The review's fixes needed their own pass through the page, and two failed it.** The phone sheet's way back was the file's name in the top bar, which at a phone is in the page but hidden: `isConnected` passed it and focus fell to the body. A way back is now one that is drawn (`getClientRects`). And the double stop's check had timed out on a `read city as found` that read nothing (`city` had no correction), not on the app: the steps the gate saw showed no read had begun.
- **`engine`'s self-test is the one check that times something, and it fails under load.** Its cancel limit failed once in F1.a and once in F2 (214.8 ms), each time run in a batch of checks, and passed when run again alone. A failure there is read as the machine's load before the app's code.
- **Two stops a few GPUI turns apart land between two renders,** so the page sees only the last news: the close, never the read's start (Firefox heard both). The page says the latest news, as decided; what matters is that the last word is the close.

## The bug: a union of a large CSV's chunk tables in WebKit (2026-12-09)

No results note: Tycho records no measurements. The line and the fix are in the engine's `docs/DECISIONS.md`, "Engine and bridge", 2026-12-09.

- **WebKit's line was 72 parts, and it was the union's depth, not its length.** A probe below the app, on small tables, found it in a minute; the 178 MB fixture's ~20 chunk tables were under it, which is why every earlier check on that file passed.
- **The same kind of chain was in two more places, and one of them wasn't a chain problem.** Find's sum over the searched columns is a `+` chain, which failed at 77 to 126 terms below the app, and nesting fixed it. The profile's footer failed past about 105 columns either way, because every arm reads one `MATERIALIZED` CTE; it's a bug of its own now. A count that grows with the file is the thing to look for, not the CSV.
- **A warmed page holds more stack than a fresh one.** The same footer query failed on one page and passed on another that had run other queries first, and a line found by bisecting in one page came out too generous. A line is found with a fresh page a trial.
- **The check's hand had gone around the bug, and the fix broke it.** `perf/selection.ts` split the app's union on `UNION ALL` to sum it 16 parts at a time, so the nested form came apart into bad SQL. Its hand now reads the app's relation whole, which checks the union itself in WebKit.

## The bug: the profile's footer on a wide Parquet file in WebKit (2026-12-09)

No results note: Tycho records no measurements. The fix and its checks are in `docs/DECISIONS.md`, "Scope", 2026-12-09.

- **The decided form would have dropped a row.** A `WHERE path_in_schema IN (…)` gives a nested column no row at all, where the per-column arms gave it one with nothing known; listing each arm's names and joining the metadata to them kept the answer row for row, which native DuckDB confirmed against the old query.
- **At 1,000 columns the footer's cost is DuckDB's read of it, not the query.** `parquet_metadata` alone took about 1.7 s in WebKit (the arms added nothing), 40 ms at 200 columns: a wide file's first profile waits on it.

## M27 part A: how a file leaves DuckDB, and what was left open (2026-12-09)

No results note: Tycho records no measurements. Evidence under A1 to A8 in `PLAN.md` until the milestone closes. No app code, so the wasm is unchanged.

- **The stand-in cap had nothing under it.** 200 MB was drawn on four boards as the limit of a browser tab. Written to the browser's own storage, 1 GB left DuckDB's memory where it was in three browsers; the limit that exists is a private window's, where there is no storage at all, and it is 100 MB for a different reason.
- **A `COPY` to a registered file answered as done and wrote nothing.** DuckDB writes to a temp file and moves it over the name; DuckDB-Wasm answers the move by renaming its own entry, so the storage's file stays empty and no error says so. `USE_TMP_FILE false` writes it. Only reading the file back, not the query's answer, showed it.
- **The file can't be removed when it's saved, because a page never learns that it was.** Removing the stored copy as the download started failed the download in Chrome and Safari; Firefox by hand saved it whole, where Playwright's Firefox never got it. The copy that must outlive the save became the log's "Save again", which is also the answer to a download the browser blocks without a word.
- **Playwright's WebKit refused storage where Safari doesn't, and that was a real case after all.** Its default context is close to a private window; Safari on a profile has 76.8 GiB. But a private window of Safari, and of Firefox, refuses the same way, which a run on profiles alone would never have met. The odd failure of the harness was the product's own.
- **The save dialog's press lasts about five seconds.** It opened at 4.5 s and was refused at 6, so it can't follow the write; it opens first and the write follows, which is also what "nothing is written until a place is picked" asked.
- **The footer's bytes say nothing of a CSV's size.** A Parquet file's uncompressed bytes came to 0.23 to 1.13 of the CSV written from the same columns (dictionaries, and numbers that are longer as text). The text of 2,048 rows, one query of a few milliseconds, came within a third.
- **A `LIMIT` held 201 MiB that the write itself never does.** The bench cut each file to a size with `LIMIT`, and at about 0.8 M rows DuckDB's counted memory rose to 201 MiB in every browser; whole files, and larger limits, added almost nothing. An export sends no `LIMIT`; the figure is the bench's.
- **A fresh reader found the route nobody had drawn a bar for.** The bar reads the page's own handle, and the memory route has no handle; the bench had read that size through DuckDB-Wasm's own message, which no bridge call is. The plan asked for a stop at the cap mid-write with nothing to count by. It is the ring there now, and the cap is the estimate's.
- **The mark that read back was after a quote once the first column's name needed one.** The bench wrote the byte-order mark as the first column's alias and read it back on a column named `id`. A name with a space is quoted, and the mark then follows the quote. It is put before the file at the save instead.
- **"Removed at the next start" was written for one tab.** Storage is the origin's: a second tab's start would have removed the first tab's export as it was written. Each tab holds a lock for its file.


## M27 part B: the engine: files written and handed out (2026-12-09)

No results note: Tycho records no measurements. Evidence under B1 to B3 in `PLAN.md` until the milestone closes; the calls as built are in the engine's `docs/DECISIONS.md`, "Engine and bridge", 2026-12-09.

- **The check's own probe left a file behind.** To show a dropped name was gone, the lockdown check asked `readFile` for it, and it answered: DuckDB-Wasm's `copyFileToBuffer` makes a one-byte file under a name it doesn't hold and hands that byte back. Every "nothing left" line failed in three browsers on files the probe itself had made. `readFile` now asks what DuckDB holds first and refuses, and the check counts `glob('tycho/w*')`.
- **A writable file wasn't a third kind of source.** Widening Rust's `FileSource` broke Tycho's build at the recovery's match on what a file is read from, where a file to write means nothing. It is a call of its own on the engine (`register_writable`), over the same bridge call.
- **The bytes read out stay the page's.** `read_file` could have answered a `Vec<u8>`, as a query's result does; up to 100 MB copied into the app's wasm memory would have stayed there for the session. It answers the `Uint8Array`, to be handed to the save as it is.
- **The review's one "important" finding was wrong, and so was the fix for it.** It held that a name with `[`, `]`, or `?` would be missed by the look-up, a glob. Escaping them as `?` made the new case fail in three browsers: DuckDB-Wasm's file system knows `*` alone, so those characters were themselves all along and `?` matched nothing. The first code was right; the case that shows it stays.
- **The check needed a profile on disk, as the bench did.** Playwright's WebKit context has no storage, so the lockdown's first run a browser is on a persistent profile now and leaves a temp directory each.

## M27 part C: the export in the crate (2026-12-09)

No results note: Tycho records no measurements. Evidence under C1 to C4 in `PLAN.md` until the milestone closes; what it settled, in `docs/DECISIONS.md`, "Scope", 2026-12-09.

- **The export's SQL was mostly SQL already written.** The view's rows in order were the engine's (a call of four lines over what a page reads), a grouping's aggregates `group.rs`'s, a filter's condition the controller's, a CSV's options the reading's. What `export.rs` writes of its own is the projection, the `COPY`'s options, and the order of a grouped view's ties.
- **Two decisions that read as a conflict were one behavior.** "A pasted action shows the export step marked as left out" (2026-11-21) and "a line with another step is refused" (2026-12-09): the plan's refusal names the step and why, so the preview marks it and nothing runs.
- **The term check read a spreadsheet's cell as a milestone.** `=SUM(A1:A2)` in the check's odd values failed `check-terms`. Test data can trip the repo's own rules about words.
- **The check passed on its first run, so it was shown failing.** The `COPY` with its columns reversed failed 62 of its assertions; then it was trusted.


## M27 part D: the export in the workbench (2026-12-09)

No results note: Tycho records no measurements. Evidence under D1 to D4 in `PLAN.md` until the milestone closes; what it settled, in `docs/DECISIONS.md`, "Scope", 2026-12-09 ("What the workbench's export settled…").

- **"Show all rows" exported cost every row once more.** Part A had measured a whole file's `COPY` at a few MiB over what was held, so the first estimate gave a condition an index's share of it (328 MiB on ×3). The measured peak was 789: the `EXISTS` over the grouping holds each row it reads, as a sort's copy through it does. The sort's own rule for a condition was the right one.
- **A file the stopped worker still held couldn't be removed at once.** After DuckDB's stop the export's stored file stayed (85 MB, still growing as it was looked at): the remove ran before the dying worker let go. Part A's "a stopped worker lets go of its handle" was true, a moment later.
- **Every piece the save touches is a page API.** The dialog, the storage's files, the locks, a download's link, and the leave prompt are each JS-only (or `web-sys` behind unstable features); written in the page as one small module, the crate kept only what to do and when, and calls it through the frame's sink as it calls the rest of the page.


## M27 part E: the page (2026-12-09)

No results note: Tycho records no measurements. Evidence under E1 and E2 in `PLAN.md` until the milestone closes; what it settled, in `docs/DECISIONS.md`, "Scope", 2026-12-09 ("What the page's export settled…").

- **Headless Chromium's save dialog never answers.** With `showSaveFilePicker` present, Share's press opened a dialog no script can see, and nothing downloaded or logged; removed, the press downloaded. F1's stubs are what a check of the save needs, not a nicety.
- **Playwright's WebKit has no storage, so it tries the other route.** A storage estimate stubbed to 5 MB refused GCAT's CSV in Chromium and Firefox; in WebKit the same press exported, since with no storage the file is built in memory and 20 MB is under the 100 MB cap. A check of the room's refusal runs where storage exists; WebKit's needs a profile on disk, as Part B found.
- **A hook added under an early return passed every typecheck.** The views list's menu returned before its new hook while one view was open, so a second view changed the hooks' order and React stopped drawing the frame; only a run through the page showed it, by its console error.


## M27 part F: the check through the page, and the close (2026-12-09)

No results note: Tycho records no measurements. Evidence under F1 to F3 in `docs/milestones.md` (M27).

- **The view's own copied SQL was the check's oracle.** `export-check` already holds "Copy as SQL" to the view's rows on native DuckDB, so the page check reads each saved file against that SQL run over the same file, and needed no SQL of its own for any shape: filtered, sorted, grouped, a period key, a pivot, odd values. Where the order isn't total (a sort's ties) it compares the rows as a multiset and the sort column's sequence: GCAT's `launch_date` ties came out in different orders in the browser and natively.
- **Real Safari refused what Playwright's WebKit took.** Every export in a regular Safari 26.6 window failed at once, "The object can not be cloned": the storage file's handle can't be posted to DuckDB's worker there, while Playwright's newer WebKit build sends it and F1 passed. Part A's Safari test page had written from the page itself, so nothing before the hand check sent a handle to a worker in the real browser (Part G).
- **A release build under a running dev server breaks the page mid-run.** `just tycho check` writes `web/pkg/`, which the dev server serves, so a check against the dev server while `check` built failed in Firefox with "wasm validation error". Long checks run against the preview, and nothing builds beside them.
- **A failed read says the browser's words, and each browser has its own.** A Parquet file rewritten on disk failed the export in all three, as it should, but the entry carried Chromium's `NotReadableError`, a Firefox `nsresult` dump, or, in WebKit, which reads the new bytes, "ZSTD Decompression failure" (PLAN's Bugs).
- **The command bar holds one line:** a pasted newline is dropped, so "a line with another step" is only ever a JSON action of several, which the plan refuses naming the step.
- **The table's layout probe lists hidden columns too, at width 0,** in the view's order: a press aimed by a column's place in the probe lands on a drawn column only once the hidden ones are skipped. A bare `sort H` sorts a number largest first, the type's first direction.


## M27 part G: Safari's export, the storage's file opened in DuckDB's worker, and the close (2026-12-10)

No results note: Tycho records no measurements. Evidence under G1 to G5 in `docs/milestones.md` (M27). The wasm 3,227.4 KiB brotli, under the gate's 3,283 (`just tycho check`, G3).

- **Playwright's WebKit isn't Safari.** Its newer build cloned a `FileSystemFileHandle` into a worker, where Safari 26.6 refuses; three browsers' checks passed over a path one real browser couldn't take. G1's scratch page tried the route in Safari by hand before any app code, with the old route as its control, and that's the order for anything a worker is handed.
- **A check's own run found an app bug outside what it checked:** the top bar's task list, closing as its last task ended, took the focus from the command bar opened meanwhile (`tasks.tsx`'s `finalFocus`). Only a run whose timing put the bar's open between the two showed it.
- **"Page crashed" says nothing; the system's crash report says where.** Playwright's WebKit crashed 1 run in 9 of the export check's `long`; a scratch copy logging the WebContent process's memory each step put it at DuckDB stopped mid-write with ~2 GB still held, and `~/Library/Logs/DiagnosticReports` named the fault: SIGBUS in JavaScriptCore as DuckDB's wasm was made again in its new worker. Real Safari, five times through the same steps by hand, never crashed; the check loads the page again before that step.
- **A poll misses what ends between two polls.** The recovery check's median step looked for the totals' task every 20 ms and missed a read quicker than that in full runs; it now hears every publish of `__tychoViews` through an accessor its init script sets, as it already wrapped `__tychoBridge`.
- **The owner's hand check found what no check reads:** an export's log entry stays where it was asked while a sort's moves to the end as it ends (PLAN's Bugs), and Safari numbers only a second download of one name, replacing the copies after it without asking (the README's limits; PLAN's Open questions).


## M28 part A, its first session: what a host must answer, and the lockdown (2026-12-10)

No results note: Tycho records no measurements. Evidence under A1 and A2 in `PLAN.md` until the milestone closes.

- **`curl` said Hugging Face answers ranges; DuckDB-Wasm in a browser couldn't open its file.** The research's check was a ranged `GET`. The worker sizes a file with a ranged `HEAD`, which Hugging Face answers 200, and the page's probe, a `GET`, passed it: the file registered and the first query failed in words that name nothing. A probe has to ask what the reader will ask.
- **The 416's cause was a cached compressed body, not the range.** "A URL the page had downloaded whole" failed in Chromium because the preview server had gzipped the whole body, and Chromium's cache answers ranges from the encoded bytes. The same file kept as it lies reads from the cache with nothing wrong.
- **No browser preflights a simple `Range`,** so the spec's question of what a preflight must allow has no answer to build: a host that refuses `OPTIONS` reads.
- **The page can't learn why a cross-origin `fetch` threw, and the one other probe tried doesn't help.** Under COEP `require-corp` a `no-cors` request to a host with no `Cross-Origin-Resource-Policy` throws too, so "refuses other sites" and "isn't there" get one line.
- **A famous public Parquet host refuses other sites:** the New York taxi files' CloudFront address has no `Access-Control-Allow-Origin`. Of five real hosts tried, two refused that way and one failed at the `HEAD`, so the refusal's line is no rare case.
- **A spec written two days before was stale on the engine's calls:** it said nothing unregisters a file, and `dropFile` (Export's) does, for a URL too.

## M28 part A, its second session: what a remote read costs (2026-12-10)

No results note: Tycho records no measurements. Evidence under A3 in `PLAN.md` until the milestone closes.

- **The app could already be run on a remote file, with no app code:** drop the file and give `registerFile` its address in the `File`'s place, from an init script. The first plan was SQL written by hand below the app, as the other by-hand scripts do; the swap measured the app's own queries, and found two of them nobody had asked about (below).
- **What's fetched is kept, and nothing counts it.** The spec said nothing of a remote file is kept but DuckDB's small file cache. A second run of every feature fetched nothing on a 113 MB file, and the worker's heap stood 150 to 230 MB over a dropped file's with `duckdb_memory()` unchanged. A build's admission adds up DuckDB's count, so it is short by that much on a remote file.
- **A first try said every later feature was free,** because the features ran in one page, each reading what the one before had fetched. One page a feature, or the numbers are the order's.
- **Requests cost as much as bytes.** A whole-column read asks once or twice a row group: 2,743 requests for 117 MB on a file of 1,378 groups, 1,028 on the same rows in 345. At 165 ms an answer the first is 7.5 minutes of waiting before a byte's time is counted.
- **Find is the heaviest read in the app and the one with no Stop:** every column of every row in one foreground query, which `clear all` doesn't cancel. On a dropped file that is seconds nobody noticed.
- **A Stop waits on the read in flight, and a whole-file read's is 16.8 MB:** 17.9 s at "Fast 4G" for a sort's copy, 1.1 s for a grouping (whose reads are a column chunk each).
- **Chromium's network emulation doesn't reach DuckDB's worker,** so the throttle is the harness's proxy in front of the file's host; the measured times came out as requests × its latency plus bytes at its rate, to within a tenth.
- **A step's "at rest" has to be counted from the press,** not from the last query: the app hadn't sent its first query when the first version looked, and a sort's cost landed in the next step's row.


## M28 part A, its third session: the switch, and what's left open decided (2026-12-10)

Tycho records no measurements. Evidence under `PLAN.md`'s A4 to A7; the one timing is in A4 and its decision.

- **The spec's first question had the wrong frame, and the owner's objection found the right one.** A4 priced a route against one loosened page, and three sessions' proposals took the route as given. The owner's question was about storage (a path shares the origin's, a policy can't part it), and the answer that held was neither: one page, strict until the visitor allows otherwise. The first forms and sixteen boards were drawn for the route and redrawn. A question that begins "a route of its own, or" should have asked first what the route was protecting.
- **A list of allowed hosts fails on the host the feature is for.** Hugging Face's `resolve` address redirects to another host (`us.aws.cdn.hf.co` for two public files, by `curl`), a policy checks a redirect's target, and a page can't learn where it was sent. A1 had read one file's redirect as "to its own origin"; one file isn't a host's behavior.
- **`SameSite=Strict` covers a link on a website, not a link in an app.** A browser sends the cookie with a navigation that has no site behind it (a typed address, a bookmark, a link clicked in mail or chat), so "a followed link arrives strict" was true of half the links. Found while writing the plan, after the owner had been told otherwise; a fresh load with an address asks once whatever the state.
- **"An unsized file" was a state the probe made, not the host.** The worker sizes every file by a request whose answer any page can read; the page asked a different question and got no size. Asking the worker's question removes the state from the facts, the limits, and every cost line.
- **A safelisted header decided a design:** `Last-Modified` and `Content-Length` are readable from any origin and `ETag` isn't, so a changed remote file is noticed by the first two.

## M28 part B: the engine, a file on another origin (2026-12-10)

Tycho records no measurements. Evidence under `PLAN.md`'s B1 to B4; what the build settled is in the engine's `docs/DECISIONS.md` ("Engine and bridge", 2026-12-10), and the three decisions it reopened in `docs/DECISIONS.md` ("Scope", 2026-12-10, "What a remote read holds…").

- **The memory "a remote file holds" was never the file's.** A3 saw 150 to 230 MB of heap after a remote read and a decision was made to drop a replaced file for it. DuckDB-Wasm's source names it in one constant: ten read heads of 16 MB, one set a worker, shared by every remote file and never freed. A drop gives none of it back and a second file adds none. The decision's action survived (the drop is still right, for the name) and its reason didn't; a decision written before its cause is read should say which of the two it rests on.
- **Half of what looked like the remote read's growth was every file's.** The heap climbed about 19 MB with each new name a file was read whole under, and the control (the same files as `File`s) climbed the same way: DuckDB's own file cache, counted and evictable. Without the control the pass would have blamed the network path for it.
- **A3's "80 ms isn't enough" was the script's pointer, and the real threshold was simpler.** Five smooth drags at 80 ms left nothing behind. A read starts when the thumb rests longer than the settle, so the measurement that decides it is a drag with rests of a known length, which the script now has. A hand rests; a loop of `mouse.move` doesn't, unless the machine stalls.
- **The table has two timers that load pages mid-drag.** A drag settle of 500 ms left reads behind after 400 ms rests, because the scroll settle (250 ms) loads too. Read from the table's code after the number disagreed with the setting; now in `components/tall-table/src/CLAUDE.md`.
- **The probe and the worker have to ask the same question, in two languages.** The page's `fetch` and the worker's wrapped `XMLHttpRequest` each fall back from a ranged `HEAD` to a `GET`'s `Content-Range`, and a host passes one exactly when it passes the other. Nothing but `perf/remote-hosts.ts` holds them together (its `head-200` and `-no-expose` cases), which the engine's gotcha says.
- **The observatory's contenders open their file through the same probe,** so each open there now asks three requests where it asked one, alike on both sides. The comparison's "time to data" wasn't measured again here (B3).

## M28 part C: the address in the crate (2026-12-10)

Tycho records no measurements. Evidence under `PLAN.md`'s C1 to C4; the parser's decision in `docs/DECISIONS.md` ("Files and CSV", 2026-12-10).

- **"Show the host" is only safe if what is shown is what is fetched.** A browser's parser reads `2130706433`, `0x7f.1`, and `127.1` as `127.0.0.1`, and a backslash as a slash, so a parser that shows a host its own way and hands the browser the typed text would name one host and reach another. Refusing those forms and handing the engine the written form closes it; a scratch run through Node's WHATWG `URL` was the check, and it agreed on every accepted address, the division-slash lookalike included.
- **The `url` crate was in the lock and not in the wasm.** gpui's tree names it, but none of its error strings are in the build, so using it would have linked its parser and IDNA tables. The strings of a build are a quick test of what's linked.
- **A host is a host or a number, never a prefix.** Loopback read as "starts with `127.` and has four labels" took `127.evil.example.com` over `http://`; the code review found it. The same test the IPv4 refusal uses (four decimals) is the only one that reads like a browser.
- **The repo's term check reads percent-escapes as milestone IDs** (`%C3`, `%E2` are `[A-G]\d`): a test of encoded text spells its expectations in lower case.


## M28 part D, D1: the open in the workbench (2026-12-10)

Tycho records no measurements. Evidence under `PLAN.md`'s D1.

- **Part D was three sessions, not one.** Its spec was written as one part, and read against the code it was an open, eight features' asks, and the recovery's machine. Splitting at the start, as Part A was, kept each check whole; a part's size is worth reading against the code it touches before the session starts, not only against its spec.
- **Telling a remote file by its ends before DuckDB reads it needed the engine's one call cut in two.** `open_parquet` registered and read the footer in one future, so nothing could look between them; the cut (`read_parquet_summary`) is the whole change to the engine, the observatory's path unchanged.
- **A Playwright route on the page broke DuckDB's cross-origin reads, in Chromium (the one browser tried).** Marking the page remote by rewriting its HTML through `page.route` made every request of the engine's probe throw, the host asked nothing, though a plain `fetch` from the same page reached it. An init script that marks the root as it's parsed worked in three browsers. A check of a remote file never routes the page it reads from.


## M28 part D, D2: the features on a remote file (2026-12-10)

Tycho records no measurements. Evidence under `PLAN.md`'s D2.

- **Every step that reads past the page meets at one place: the task queue.** The decision listed six steps in the notice, but a filter starts from the bar, a chip, a header's arrow, `undo`, the way back, and a recovery's rebuild, and the totals start themselves. Holding the task, not the command, was one hook for all of them; the profile and the readout, which are no tasks, needed their own (each a small change to a pure machine, natively tested).
- **A step's "first" read isn't always its only one.** A grouped view's totals are queued again as its rows land, the second replacing the first, so "the grouping's press covers its first totals read" spent the cover on a read that never ran. Keyed by what the cover is for (no filter typed in the view) it holds.
- **The footer's column bytes understate what a remote read fetches,** by 1.6 to 4.9 times here: the read-ahead's smallest read is about 1.39 MB a row group, so a small column across many row groups costs most over its figure. A figure shown to a visitor as what they'll pay is checked at the host before it's worded.
- **A scratch check that reads the notice right after a press can read the frame before the press lands,** and blame the app for the ask it just answered. Wait for the state the press makes before polling for what comes after.
- **The 1 GB CSV reads four times slower than at M26's close** (50 s then, 211 s at M27's, 241 s here), which `selection`'s 120 s wait now fails on. Found beside this part, not caused by it; a check's wait that a file's load time drives says so when it fails.

## M28 part E, E2 and E3: the first screen, the ask, the globe, and a remote file open (2026-12-11)

Tycho records no measurements. Evidence under `PLAN.md`'s E2 and E3.

- **React 19 replays a change made to an input before it hydrated.** Text pasted into the prerendered box arrives in the box's `onValueChange` once React takes it, as if typed then; the box dismissed the ask it had just been answered with, since an edit lets the ask go. The box now takes the handed-over text as no edit (`handed`).
- **Hydration starts before React's handlers are on the page.** Marking the box React's as `hydrateRoot` was called left a gap where neither `core.ts` nor Base UI answered Enter; the box marks itself React's from its own mount.
- **A check's keys can land before the page's script binds them:** the prerendered HTML is there first, and the wasm's request isn't a sign the script ran (it can start before `bindFrame`). The canvas moved into its slot is. And a script setting an input's `value` after React holds it is invisible to React's tracker: a paste after hydration is typed in (`fill`).
- **The crate's fragment carries its own `#`,** so the switch's form first sent `##https://…`; read a field's contract before joining it into an address.

## M28 part F, F1: the check through the page (2026-12-11)

- **WebKit under Playwright reports a refused cross-origin request as a page error even where the page catches it** (tried with a bare `fetch` and a `.catch`): a host with no CORS answer, or a probe WebKit refuses on the way to a fallback, reads as an uncaught error. `perf/remote.ts` leaves out that one message for the host's addresses; the app's handling is asserted by what the page says.
- **A page the check leaves mid-load raises errors that aren't the page's:** the switch's redirect loads the app at `/` and the check goes on to `?bench` at once (WebKit's "Load failed", Firefox's "The operation was aborted"), and a navigation under a running read cuts off a dynamic import (WebKit) or the worker's request (Firefox's `NetworkError`). The check drops errors while it navigates away (`go`).
- **A step refused in the grammar passed a check that waited for an idle queue:** `filter x is v` (`is` takes null), `avg e` for `avg(e)`, and a pivot asked from a grouped view were each answered in the bar while no task ran. Each step now confirms its result (the rows, the sort, the view's kind).
- **The sort's and find's refusals on a remote file are said in the bar's line** when typed there; find from the toolbar says it in the notice. A remote fetch's progress line is in the top bar's task list, not the notice. Results: no results note (Tycho records no measurements); the runs are F1's evidence in `PLAN.md`.
- **F1.a: a read after an ask was the view before it, still estimating.** The check's window ("nothing fetched before the press") met a 16 MiB read one run in three, and only the last twelve SQL sent didn't name it: a query's answer time did. The export's estimate for the view just left was still running, since a dropped query future in Rust cancels nothing, and the background lane held it until the page reads were done, past the check's "host quiet" wait. Log each query's send and answer, not just its send, before reading a stray request against the step in front.
- **F1.a: nothing measured a filtered view's pages on a remote file, and they were the largest unasked read.** A3 measured the file's pages and each feature's whole-column read; a page under a filter reads every column between its slice's first and last row, so a sparse filter's first screen fetched most of the 1 GB file after an ask that said 85 MB. Part G was inserted for it.

## M28 part G, G1: what a filtered view reads on a remote file, measured and decided (2026-12-11)

- **"A `file_row_number` filter doesn't prune row groups" was only half the story, and the half that mattered on a network was the other one.** The engine's gotcha was about time (every group's readers set up); the bytes follow the range: one range from a slice's first kept row to its last reads every group between, measured within ×1.01 to 1.08 of the footer's bytes for the span. A sparse filter's slice spans hundreds of groups, so its page fetched 274 MB.
- **DuckDB pruned exactly when a page held 50 rows or fewer, and it was a setting, not luck.** `full_name contains ceres` (27 rows) read only its 27 groups through the same range as `e > 0.95`'s 1,024 rows, which read the span: the hash join pushes its build side into the scan as an IN filter up to `dynamic_or_filter_threshold` (50 rows: 30.7 MB; 51: the span). Natively, a threshold of 4,096 pruned a 1,024-row slice too. A cheap case among the spreads hid the expensive one: a filter of a few hundred rows spread across the file would read nearly all of it a page.
- **Skipping the groups between saved less than it promised: the read-ahead reads across near gaps.** Rows written as a list (or the groups' ranges as an `OR`, which read the same bytes) fetched 261 MB where their 248 groups held 170 and the 387-group span 272 (and the middle page as much as its range, 274 MB); an isolated group costs 1.39 MB whatever its columns. So a page's cost is a model of the read-ahead, not the footer's sum, and the figure said must be that model (decided, 2026-12-11).
- **The export's estimate was the largest unasked read after a sparse filter, at every paging:** 470 to 580 MB in the background lane, beside pages of 22 to 274 MB. The scratch trace of F1.a had named it; measuring the pages alone through the bridge, then the whole screen through the page, told the two apart.
- **`?prefetch=0` does nothing:** `paging()` drops a zero as it drops a non-number, so the "no prefetch" runs through the page read two pages ahead. The URL's switch reads a zero as zero once the filtered pages need it (G4).
- **A bench that reads the same file twice must register it under a new name each time,** or the read-ahead's heads answer the second read: each variant here was its own name, registered to the host and dropped after, its footer's read counted apart. Results: no results note (Tycho records no measurements); the numbers are G1's evidence in `PLAN.md` and the decisions'.

## M28 part G, G2 and G3: a dropped query canceled, and the export's estimate from rows held (2026-12-11)

- **Every cleanup that dropped its answer on purpose was a `DROP` or a `CHECKPOINT`.** Of about 340 query sites across the engine and Tycho, the ones that let a future go unheard, or awaited one inside a future that could itself be dropped, were all cleanups, about 15; everything else was a read or a build whose answer nobody wanted once its future was gone. That's what made cancel-by-default safe to choose, with `.keep()` the one way to let a query run.
- **A test stand-in that hands back plain boxed futures can't see the drop.** Both fakes (the engine's `view.rs` and Tycho's `table.rs`) answered with `Box::pin`, so a dropped answer did nothing there either; once they answer with `Answer::new` and their own cancel, a missing keep shows as a canceled id (`drop_table`'s, taken out, failed the new test with `[3, 4]` for `[3]`).
- **The empty table name A3 saw while a grouping is made was the same estimate:** a stored table not made yet still gave `whole_sql` and `range_rows` a relation, `FROM ` with no name. The relation was valid to every reader but this one, which ran before the view's task said its rows were ready.

## M28 part G, G4.a: a filtered remote view's pages by their rows, the paging, one figure, and the ask decided (2026-12-12)

- **The read-ahead's floor, not the column, decides a small step's cost on a file of many row groups.** `class` is 5.6 MB in x27's footer and fetched 49.8 MB whole: a chunk read alone costs about 32 KiB whatever its size, 1,378 times. So under the new figure no whole-column step on that file stays under 32 MB, and the check's steps "under the line" there had to become asks. A figure from the footer's bytes was 9× short of it.
- **A step is as many reads as it has queries.** A pivot reads its keys and spread for its values, then every column again to build: on a 1 GB file the read-ahead's 160 MB doesn't keep the first read for the second (456 MB fetched, 230 counted once). On a 113 MB file it does, so the same rule overstates ×0.42 there. It overstates on the safe side: the step asks sooner.
- **The replay passed a bug the page found at once.** Counting a whole-column read's runs a row group at a time was right for every case measured, and wrong for a read of every column: the groups lie back to back, one sequential read, and an export of the 1 GB file said 1.9 GB. No measured case read every column. The page's own check (`remote`'s `big`) caught it.
- **`at` is a keyword to DuckDB's parser,** as in `AT TIME ZONE`: `… AS at … ORDER BY g, at` was "syntax error at end of input". It would have failed the same in DuckDB-Wasm at every remote open, with the figure falling back to the file's size, silently.
- **A dense filter's row numbers don't fit in a script.** Rebuilding `class = MBA`'s index on x27 (37 M rows) in a JS array ran node out of heap; the replay keeps each index as a table in its native DuckDB and reads only the slice.

Results: no results note (Tycho records no measurements); the replay is `just tycho figure-check`, its numbers in G4.a's evidence in `PLAN.md` and `docs/DECISIONS.md`, "Scope", 2026-12-12.

## M28 part G, G4.b: the ask in the table's place built (2026-12-12)

- **An index already says which row groups a page reads.** It holds its rows in the file's order, so counting its kept rows by row group once (a division where the groups are all one size) turns any page's places into its groups: the per-page query of row numbers the spec named was never needed.
- **An allowance counted in bytes drawn down would have asked again after "Scroll freely".** Each page's figure ramps the read-ahead from its first step, so pages read apart add up past the whole view's figure; allowing row groups rather than an amount made "read again asks nothing" and "Scroll freely asks no more" fall out of one rule.
- **A held read races the table's cancel before it ever runs.** The table spawns a page's load and may cancel it in the same turn, before its task's first poll; a hold that learns of a read only as it first decides misses that cancel and holds a page nobody wants, taking an in-flight place for good. Register the read as it's made. The code review found it, with a lost waiter on a count replaced by another index's.
- **A DOM control that takes the press and then goes takes focus with it to `<body>`,** not to GPUI's hidden input: the table's keys stop until a click. Give focus back to the canvas's input on the press.
- **`remote-cost`'s `screens` never meets the ask:** it opens a dropped file whose `registerFile` it points at its host, so the app reads a "local" file by range. What a remote file does through the page is `perf/remote.ts`'s to check.

Results: no results note (Tycho records no measurements); the runs are G4.b's evidence in `PLAN.md`.

## M28 part G, G5: the check holds the host to what was asked (2026-12-12)

- **Playwright's `mouse.wheel` waits about 250 ms a call in headless Chromium, and so do wheel events sent from inside the page,** since the table takes one a frame and a headless frame here took about 200 ms. A "fast" scroll scripted either way rests long enough to read the pages it passes. Not a race to fix in the app: the table reads each page a wheel shows as it passes, and only a dragged thumb waits for its rest.
- **"Nothing read after the wheel rests" passed with prefetch turned on:** prefetch reads ahead while the wheel moves, so by its rest there's nothing left to fetch. A check of "none ahead" counts every read from the wheel's start against the pages it showed. Each of the scroll's checks has a control that must fail it (`?prefetch=2`, `?drag_settle_ms=1`), and the first form only showed it was weak when its control passed.
- **A count of queries has to outlive the page.** `?bench`'s query log lives in the page, and a step that reloads it loses the queries a stretch has to count. The init script now tells the script each query through an exposed binding, and a page's load ends its queries still out.
- **A wait that's true before the step has begun lets the step's reads land in the next count.** `jump 1`'s "nothing pending" could be true before the table moved, so the top page's read could fall into the drag's count: the likely cause of the drag's one failure (two pages read, one rested on) in the full run, though that failure printed no times to show it. Waiting for the step's own effect (the top row 0) and then the host's quiet, the next 14 drags passed, each failure now printing when each page was read.

Results: no results note (Tycho records no measurements); the runs are G5's evidence in `PLAN.md`.

## M28 part F, F2 and F3: the checks run, the docs, and the close (2026-12-12)

- **A test host without `Last-Modified` hid nothing from the bench and something from the check.** The lockdown's remote cases, moved from `remote-hosts`' bench into `perf/lockdown.ts` with a small host of the check's own, failed one case in all three browsers: the first name given a second address answered the first file's rows, where the bench had found the second's. The only difference was the date: the bench's host sent `Last-Modified`, the check's didn't, and DuckDB's footer cache took the name for the file it had read. Tycho never gives a name a second address (each open is `url-<n>`, each retry `-r<n>`), so it's an engine gotcha, not a bug; a host of a check's own answers as a real one does, dates included.
- **A file a check needs can come from the engine under test.** The second remote file had to differ from the sample, and the test files are gitignored; the locked engine wrote one (`COPY … TO` DuckDB's own file system, read out with `readFile`), and the check's host served it.
- **The workbench's probe can read "idle" while a remote open has begun:** 60 to 90 ms after Enter, every host's first screen said "Waiting for host…" with the state still `idle`. A script that ends its wait on a line that isn't "opening" reads that line as the answer; wait for `open` or `failed`, then read the line.
- **A real file can be smaller than the unit Tycho counts in:** Hugging Face's iris file and the Parquet testing repo's 8 rows read "0 of 0 MB" in the status bar. The local checks' smallest remote file was GCAT's 1.7 MB. It's in the Bugs list.
- **A public S3 bucket that answers other sites is easy to find once the question is the headers:** one ranged request with an `Origin` header to each candidate, before opening any through the page. Ookla's open data answers with `Access-Control-Allow-Origin: *` and leaves `Content-Range` unexposed, which the engine's probe already handles.

Results: no results note (Tycho records no measurements); the runs are F2's evidence in `docs/milestones.md`.

## M29 part A: every reader of a remote file read, four asks decided, and the figures that can't wrap (2026-12-12)

- **The audit's list wasn't every reader.** It named three reads that ask nothing; reading every query that names the file found four more: a profile or a catalog question of a sorted view (the gate asks `reads_file_rows`, which a landed copy turns false, while the query still scans the file), a summary of any range short of the whole column, an unfiltered page with the row view's row and a copy's pages, and counts no figure counts. A gate that asks where the rows are read, not what its own query reads, passes a query that reads elsewhere.
- **"An unfiltered page is small" holds only for small row groups.** The 1 GB test file's groups are 1.09 MB, so every check passed; the same file written with pyarrow's default of about a million rows a row group has 23.3 MB groups, and a page across two fetches about 47 MB with nothing asked. The test files had a variant at that size all along (`asteroids-x27-rg1048576.parquet`), measured for the filtered pages only.
- **A count that fails was any error, a cancel among them,** so the decided fallback ("reads the pages unasked") was reachable by switching views mid-count, not only by DuckDB failing.
- **Debug's overflow checks were the test that failed before the fix;** the bug itself is release's, which has none and wraps. A test of hostile numbers fails as a panic in `cargo test` and as a wrong figure in the browser: both are failures, but only the first shows where.
- **"Leans high" has to reach every way a number can be missing, not only too large.** The saturating fix covered numbers past the file; the code review found the ones the footer can't say (negative, null), read as 0, and a chunk with no path, which failed the layout's read whole and so left the table's ask with no layout, which asks nothing. Each unknown now reads as the whole file.
- **Real footers are far from the line:** 0.07 to 2.2 MB across the test files, 9 GB included, so a footer's ask is for wide files with many row groups, and its ceiling may be memory (a row a column chunk) before it's bytes.

Results: no results note (Tycho records no measurements); the evidence is A1 to A3's in `PLAN.md`.

## M29 part B: the ledger and its model test (2026-12-12)

- **A model test that passes at once proves its generator, not the code.** Every invariant held on the first run, so bugs were planted in the ledger one at a time: eight of nine failed it, and the ninth (a summary's grant not spent by its one read) passed 3,000 seeds. The model caught it in a test written by hand; the generator never sent the same read twice with a press between. The workbench does exactly that (a read decides again after its press), so the generator now sends the last read again, most often right after a press, and the ninth fails at seed 307, shortened to five events.
- **The model held what it was told, and the footer's arrival was one thing it wasn't.** It checked that the figures were refigured when the footer came, not that a page whose figure fell under the line went: the code review found that, and the model now holds both ways at the footer. A pure machine's events include the facts arriving late, not only the visitor's.
- **A shortened sequence printed as a test has to compile.** `Debug` prints a nested enum's variant without its type (`Summary(0, 2)`, `Allow`), so the pasted test now opens with the enums' `use`.

Results: no results note (Tycho records no measurements); the evidence is B1 and B2's in `PLAN.md`.

## M29 part C: the workbench through the ledger (2026-12-12)

- **Keying a grant by its filter's text isn't enough to end it.** The ledger keeps a view's pages by the filter's `WHERE`, so a grant under the old text is never read again, but "an undo back to earlier filters asks again" needs it ended: the table's source ends every grant of the view's filters when it first reads under another (`Asking::follow`). A grouping's cover of its totals hung on the same end, which comes only at the grouped table's next read, so a totals task queued in between would ride the old cover; it asks under its own key while a filter is typed.
- **A press that releases a held page lets it decide again, never read.** The table's ask released its pages straight into their reads; through the ledger, a page let go asks again, and reads only if its groups are now allowed. So a press on an ask redrawn under the pointer, which the ledger refuses, leaves the pages held instead of reading them.
- **A `Read` token can gate where a name is made, not where a query is sent.** Tasks build their scan as they're queued, before they're asked, and the profile its scan at a sync, so each takes a door's `Read` and is gated where its query goes out (the queue's turn, a stage's ask). Whether every query that names the file went out under a grant can only be seen where queries are sent, the engine's bridge, which is why the probe moved to F.
- **A press found by its key, not its id, answers whichever ask is first.** The readout's and the profile's presses carry no id yet (Part E's), so they looked the ask up in the ledger by view and column, and a view's older summary ask, never withdrawn, took the press. Until a press carries its id, the workbench answers the ask the page draws, which holds it.
- **A rewrite of a test can change what it claims.** One case of the held pages, rewritten for the ledger, asserted that a group "was read under the line" when it never had been; the old test had it right. Read the old assertion's reason before changing its number.

Results: no results note (Tycho records no measurements); the evidence is C1 and C2's in `PLAN.md`.

## M29 part D: the findings that need new code (2026-12-12)

- **The queries no figure counted hid on error paths and in the engine.** A summary's read in doubles runs only after an exact sum fails, and a filter's count again only when its index stored nothing with DuckDB half full: neither shows in the code that writes a step's SQL, and both read the same columns a second time. "Count every query it sends" meant reading each reader to its last `await`, not its first query.
- **A figure can depend on the engine's state, not only on the file.** A filter's count again turns on DuckDB's memory at its turn, which no pure function of the footer knows; the figure reads the workbench's last memory reading, so it's as fresh as that reading.
- **A fix whose cause is the address has no native test that fails before it.** The native build reads no address, so `paging_with`'s test passes either way. Its fail-before check is the browser's (the address's `?page=` refused, `smoke`, in Part G). A change a native test can't see needs its browser check named in the plan.
- **Splitting the part when it opened kept it to one session.** Five of D1's six findings were figures and gates in the crate. The footer at the open needs a test file, a measurement, and a new door before DuckDB's first query, so it became a part of its own (E).

Results: no results note (Tycho records no measurements); the evidence is D1's in `PLAN.md`.

## M29 part E: the footer at the open (2026-12-12)

- **A footer costs the tab about 16 times its bytes, not its bytes.** DuckDB's parse took the worker's heap to 8.6 times the footer, and Tycho's layout query (a row a column chunk) added about as much again. Memory binds long before the 32 MB line's bytes do, so the ceiling is set from the heap (128 MB of footer), where the plan had guessed a bound by bytes.
- **The read-ahead stops at the file's end.** The model of a sequential read rounds up to 16 MiB windows, but a footer is read to the file's last byte, so a figure from `ramp` overstated it by up to 16 MiB. The footer's figure is its length and one small read.
- **A run through the whole app measures the app, not the footer.** The first measurement of the 182 MB footer opened it as a visitor would and gave no answer in 20 minutes, its time spent in the profile's and the size estimate's queries over the footer. A pass through the bridge alone (`remote-cost --only footers`) separated what the footer costs from what the app does with it, and found the slow queries as a bug of their own.
- **An open that waits for a press needs its gate inside the open, not around it.** `dataset::open` drops the file's name on any failure after it's registered; a gate passed in keeps that one place, so "Not now", Cancel, and a reopen that won't ask all leave nothing registered.

Results: no results note (Tycho records no measurements); the evidence is E1's in `PLAN.md`, the raw runs in `perf/results/raw/`.

## M29 part F: the page's presses carry their ask (2026-12-12)

- **A field typed on both sides can still reach no page.** E1 put the footer's ask in `FrameView` and `FrameState`, and the native tests and the type-check passed, but `frame.rs` publishes the frame field by field and never named it: the box had nothing to draw. A new frame field is three edits (the struct, the publish list, the state type), and only the page shows the third is missing.
- **A double press passes through an empty place.** The first press takes its ask away before the next is drawn, so a hold that only watches one ask replacing another misses it. The hold counts an ask drawn within 400 ms of one leaving as drawn in its place.
- **A figure in bytes crosses to the page as a float and back.** The asks' bytes are `u64`, the page's numbers doubles; every figure is a file's size or less, exact under 2^53, and the one past it (`u64::MAX`, a question with no figure) comes back as itself, since a float past `u64`'s range casts to its maximum. The press's bytes compare equal because both ends round the same way.

- **Naming the ask made a stale notice a dead one.** Before, the notice's press answered whatever asked; once it named its ask, a notice drawn once per asker kept naming an ask the ledger had replaced, and its button did nothing. Whatever a press names has to be redrawn whenever that name changes, not only when the thing behind it does.
- **A place that takes another's content takes its presses too.** The hold watched one ask replacing another, but the footer's box replaces the first screen's list, and a fetch's notice a refusal's notice: the visitor's next Enter or click was meant for what was there. The hold is keyed on whatever was drawn in the place, not on asks alone.

Results: no results note (Tycho records no measurements); the evidence is F1's in `PLAN.md`.

## M29 part G: the probe of ungranted queries and the paging switches' check (2026-12-12)

- **A token that only proves a reader passed the ledger proves nothing about when it reads.** C1's `Read` was a marker: a reader took it to make the file's SQL name and dropped it at once, and the query went out later from a task or a future. Counting it while it lives meant moving each grant to where its query is sent (a page's admit, a task's `Running`, a profile's `Due`, find's `Out`, the open's gate), and every grant the workbench had answered with `None` now hands its `Read` back.
- **The probe found the one reader the wiring missed on its first run:** find's count and place, sent from `Finding::sync` beside the table, while find's step went through the table and had been covered. A1 listed find as unasked by design, so nothing asked whether its queries held a grant. A probe at the bridge sees every query, whatever list it was left off.
- **A check that fails before its fix needs the bug put back, not reasoned about.** The paging switches' check passed on the fixed build; only a build that read the address again (first page 7 rows from a link) showed the check could fail.

Results: no results note (Tycho records no measurements); the evidence is G1's in `PLAN.md`.

## M29 part H: the checks through the page (2026-12-12 to 2026-12-13)

- **A press and a view's switch in one task was the one race the native tests couldn't reach.** `question`, written to show a held question asked of its own view, found that a press landing as the view switched ran nothing and left its grant behind, so the question asked again there later ran with no ask. The ledger's model test had held every press against a live ask; a press that ran nothing was outside what it modeled. A press now gives back what it allowed when it runs nothing (`Consent::revoke`).
- **A scope the probe doesn't name is a reader the probe can't see.** A URL's reopen after DuckDB's stop registered as `tycho/file-<n>-s<m>`, so the probe's `tycho/url-<n>` pattern passed it whatever it read. The probe is only as wide as the names it matches.
- **The three-browser run passed whole on its first try,** 790 checks in about 40 minutes: everything the ledger moved had been checked in Chromium part by part, and no browser read the asks differently.

Results: no results note (Tycho records no measurements); the evidence is H1's in `PLAN.md`.

## M29: one ledger for what a remote read was allowed (closed 2026-12-13)

- **Reading every reader found more than the audit had,** and even the one ask that was a pure, tested type (`Asking`) had readers around it (an unfiltered page, the row view's row). A type that decides is only as good as the doors into it: what held was making the file unreachable but through the ledger, not testing each ask.
- **Hiding the file's SQL name behind a token was the change that held the rest.** Once `table::Parquet::name` took a `Read`, a reader without one didn't compile, and the probe at the bridge (G) then checked when each was spent. The two together found the readers a list had missed (find's count).
- **The parts tripled as they opened, the spec didn't move.** The wiring split from its new code, the footer from those, and the probe, the checks through the page, and the docs from one another, each when a session found it couldn't check all it built. Nine sessions, one spec, written whole in A1 and changed only where a decision said.

Results: no results note (Tycho records no measurements); each part's evidence is in `docs/milestones.md`, M29.

## M30 part A: read and decide (2026-12-13)

- **A queue's `clear` doesn't clear a task that holds its turn, and a reading that took the name at its word found a gap that isn't there.** A1 first wrote that a correction or a file's close leaves a running export unsettled, its entry "Writing…" and the prompt on leaving on; `Tasks::clear` keeps a started task that holds its turn, marked stopping (its own test says so), so the export ends as stopped. The cross-check of the plan, a fresh session reading the code, found it before anything was built on it. Item 9's branch stays unreachable, as the audit thought.
- **The footer predicts a Parquet file and says nothing of a CSV.** Its compressed bytes came within 0.93 to 1.18 of the Parquet file written past 10 MB, but a CSV's size ran 0.73 to 5.3 times its uncompressed bytes over eight real files and 170 times on a synthetic one: text size is the values' digits, which no footer counts.
- **A name DuckDB reads as a pattern reads another file, not nothing.** The audit's "a name that globs" looked like an error the visitor would see; on native DuckDB `r[1].parquet` read `r1.parquet` silently. Bracketing the character is DuckDB's own escape, and the only one it takes (a backslash finds no file).

Results: no results note (Tycho records no measurements); the ratios are in `docs/DECISIONS.md`, "Scope", 2026-12-13, and A1's evidence in `PLAN.md`.

## M30 part B: the machine and its model test (2026-12-13)

- **The two bugs the model found were both an answer the machine heard in the wrong voice.** `drop_file`'s answer was taken as done whatever it said, so DuckDB going down mid-release read as a release; and a waiting export's end was the queue's to notice, which a throw never told it. Every answer that can come from a stopped DuckDB carries it, and every end of a waiting export says so.
- **Two planted bugs passed a model that checked everything it was told to.** A kept copy left through the next make and a measuring read not canceled at a Stop broke no invariant written: the room's reason for dropping the copy, and the cancel as the thing a Stop does first, were in the spec's words but not the model's. Plant one bug per rule the spec gives a reason for, not only per invariant.

Results: no results note (Tycho records no measurements); the evidence is B1's and B2's in `PLAN.md`.

## M30 part C: the workbench through the machine (2026-12-13)

- **A queue that starts what it's given gave the machine its turn before it heard it was queued.** `queue_task` started the next task in the same call, so an export with nothing ahead of it was handed `Turn` while its machine still waited to be told it was queued, which a machine rightly ignores, and the export would have held the queue for good. The model's fake queue never did this, because it answered the queue's effect before starting anything. Carrying out a pure machine means finding each place the real holder does two things in one call that the model kept apart.
- **When the holder tells the machine decides what its end can start.** Told the file closed before the queue was cleared, an export stopped mid-make ends its turn at once, and the queue then starts one of the closing file's tasks. The model cleared its queue first without anyone deciding that, and the real `stop_tasks` has to do the same on purpose.

Results: no results note (Tycho records no measurements); the evidence is C1's and C2's in `PLAN.md`.

## M30 part D: the new reads and the question (2026-12-13)

- **The check of the copied SQL globbed as the SQL did.** `export-check` built the view's rows by the file's own path, so with a file named `r[1].parquet` beside `r1.parquet` both sides would have read `r1.parquet` and agreed. What the view built now reads the file under a plain name, as the app reads every file under a name of its own, and only the copied SQL meets the name; unbracketed, the two new cases fail (3 rows against 7).
- **A figure that can land in parts needs its key to say what it was read from.** Once a remote view's Parquet figure came from the footer before any page, its estimates landed with the CSV's unknown, and the key, the same when pages came in, said they were known: the CSV figure would never have been read. The key now carries whether the table held rows to sample, so pages arriving make it a new key.

Results: no results note (Tycho records no measurements); the evidence is D1's in `PLAN.md`.

## M30 part E: the page's half and the checks through the page (2026-12-13)

- **A size read late still lands before the export's turn.** The check first held the estimate's read back four seconds to make the export measure at its turn, and it never did: the admission's own query waits behind the estimate in the background lane, so the estimate is always in by then. The measuring step is reached through the page only when the estimate fails, and the check now does that.
- **In the check, the save dialog is a promise the page can act around; in a browser it's modal.** A view closed while the dialog was stubbed open looked unanswered until the stub returned. The machine answers when the dialog does, as A1 wrote it, and the check now releases the dialog before it reads the answer.
- **The code review found two ends a held question loses, both outside the machine.** "Save again" failing marked its entry for good, even after a press that worked; and a correction held by "Read the whole file" lost the stopped read's notice when a drop was held in its place. Each is the workbench keeping something a question gave up, so each check fails without its fix (the entry's words back after a press that works; the notice and its button back after the drop's question is kept).

Results: no results note (Tycho records no measurements); the evidence is E1's in `docs/milestones.md`, M30.

## M30 part F: the docs and the close (2026-12-13)

- **The rules named the old holders by their function names,** `Written`, `export_forgotten`, `cancel_held_of`, which Part C took out or emptied. The rule that loads on a module's paths still read as before, so the next session in `exporting.rs` would have looked for code that's gone. A machine that replaces several holders changes every rule that named them, not just its own.

Results: no results note (Tycho records no measurements).

## M30: the export as one machine (closed 2026-12-13)

- **The machine found its own gaps through the model, and the page found the holder's.** The model test caught two transitions the cases had missed (a release failing as DuckDB went down, a throw while waiting), and the checks through the page and the review caught the places the workbench still kept something of its own: the queue starting a task within the call that queued it, a question's notice, a "Save again" entry. Each kind of check found what the others couldn't.
- **The six places an export lived became one machine and a short list of what it can't hold.** What's left in the workbench (`Run`, `File`, a carried notice) is what a pure type can't touch: the browser's handles, DuckDB's request, the bytes read out.

Results: no results note (Tycho records no measurements); each part's evidence is in `docs/milestones.md`, M30.

## The hardening's item 2: a press answers the ask it was made on (2026-12-13)

- **The tab's note has two lives, and one rule for spending it broke the other.** With a file open, a link arriving by `hashchange` spent the open file's note, so the reload after "Not now" asked again; spending it only for its own address then let a stale note outlive a full load of another address, and a later return to the first one opened it with no press (the code review). A load spends whatever note it finds; a `hashchange` only its own.
- **The leaving prompt's flag isn't "an export a stop can end".** It holds through a save past DuckDB, which no stop ends, so the allow's 15 s limit on a stop would have refused a visitor whose export did stop (the code review). The allow now waits on a save with no limit and on a stop within one.
- **The writing list isn't "an export holds the page".** It lists the exports a stop can end, so with a stop under way, a save past DuckDB, or a wait just given up, Allow's press skipped the wait and posted the switch at once (the second code review); `notnow` now presses Allow with the stop still out.
- **Node's type stripping refuses a constructor's parameter properties.** The first native test of a frame module failed to load (`ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX`): a module `node --test` runs takes its fields as plain assignments.

Results: no results note (Tycho records no measurements); the evidence is `remote`'s `links` and `notnow` failing on the build before the fix (Enter on a link's ask turned the switch on; "Not now" during the stop, then the switch on and the file opened from its host) and passing after in three browsers, with `switch`, `open` (and `footer` in Chromium), and `address.test.ts`'s 20 cases.

## The hardening's item 3: the lockdown read back (2026-12-13)

- **`allowed_directories` doesn't read back as it was set.** Turning external access off adds DuckDB's own temp directory to it (`.tmp/`; none when `temp_directory` is empty), so "exactly the lockdown's directory" would fail every start. The read-back allows the directory and the temp directory, nothing else.
- **A half-locked worker can't be locked again.** Whichever setting took refuses the steps run again (a locked configuration every `SET`, external access off `allowed_directories`), so the Retry a failed step gets would fail for good after a lock that didn't hold: the engine gives that worker up, and Retry starts a new one.
- **A quiet stop still needs its own generation.** Stopped without a report, the worker's other calls were refused as stopped and their watch reported a stop over the lock's reason (the code review); the read-back's stop moves the generation on, and its failure is set whatever the generation says.
- **The workbench probe's `message` is a file's failure, not the engine's.** The engine's failure, with no file open, is the probe's `status`, the frame's line.

Results: no results note (Tycho records no measurements); the evidence is `lockdown`'s `loose` run failing on a build without the read-back's verdict ("engine ready, locked mark set") and passing after in three browsers, with the rest of `lockdown` and `engine`, and the engine's native test of the verdict.

## The hardening's item 5: names DuckDB reads alike, and a summary that reads back (2026-12-13)

- **A column ending in a space didn't fail where the audit said.** `needs_quotes` already quotes a space; the line failed in the tokenizer, which split `sum("x ")` at the space inside its quotes and read `")` as a quote never closed. Any quoted summary column with a space before a quote did, and completion inside `median("launch d` offered functions. In a `group` line, a quote that a parenthesis opens now holds its bare word together; any other is itself, so a filter's `12"` reads as before. Made for every line at first, it refused `find f("x` as an unclosed quote (the code review): the tokenizer runs before the verb is known, so the rule reads the line's first word.
- **DuckDB folds ASCII case alone.** `"É"` and `"é"` are two columns on native 1.4.5, so a check that folded Unicode would refuse names DuckDB keeps apart.
- **A clashing CSV column isn't refused by DuckDB; it's renamed.** `CREATE TABLE … AS` beside a column named alike gives `__TYCHO_ROW_1` and reads the other under the name, with no error, as a grouping's `count` became `count_1`.

Results: no results note (Tycho records no measurements); the evidence is the native tests failing on the build before each fix (`same_name` comparing exactly: seven tests across the grouping, the CSV, and the engine; the old `read`, plan, and tokenizer: three) and passing after, `read-check` and `group-check` on native DuckDB, and `command` and `group` passing in three browsers on the release build.

## The hardening's item 6: a CSV read wrongly with nothing said, and a line or a file that ends the tab (2026-12-13)

- **DuckDB's sniffer and the guard disagreed on what starts with zeros.** The sniffer keeps any value that starts with a zero and then a digit as text (`01.5`, `01,234` under a decimal comma, `01.234` with thousands marks); the guard refused only all-digit ones, so the same value was text in the first chunk and a number in the next. The guard now takes the sniffer's rule; the opening's line about zeros stays all-digit.
- **The audit's file sniffed as "skip 0", not "skip 1".** A header that opens a quote it never closes reads as no rows either way, so the check looks for any line past the sniffer's skipped lines and its header, whatever the sniffer counted.
- **Cutting a value in SQL is safe only where nothing writes it back.** The profile's values are also the filter editor's checklist and a pivot's values become its columns' literals, so a value read cut had to be marked (`left(v, 1001)`, one character past the cap) and kept out of both, not just shown with "…".

Results: no results note (Tycho records no measurements); the evidence is `read-check`'s new case failing with the old `misfit` and `conversion_column` (the crate's side stopping at the chunk it can't widen) and every case passing after, the native tests of the first chunk, the parsers, the distance, the list, and the cut refusal, `group-check`, and `read`'s `refusals` and `command` passing in three browsers on the release build.

## The hardening's item 7a: the open's number, its one deadline, and registering again (2026-12-13)

- **The audit's flat deadline would have refused a file that opens today.** "One deadline from the press to the file open" read as 20 s cut off the 44.9 MB test footer's 46 s open; the footer's length, known before DuckDB reads it, gives the deadline its time.
- **A deadline's two halves wait on different things.** One clock from the press let a slow probe eat the footer's time, and a rate read on the local origin cut off a slow link's allowed footer (the code review): the probe's answer starts the footer's clock, at a slow link's rate.
- **A machine's "stop" needs its words to outlive the notice line.** With no timer left once the tries were spent, a notice held back by another, or dismissed, never came back, and any call with nothing failed slipped the machine out of spent (the second code review): spent holds until "Try now", and its notice is owed until shown.
- **A held worker makes every next open wait, whoever's host it is.** The probe's clock counted the queue behind a stalled read and blamed the next host (the second code review): the deadline starts at the probe's answer, and opens are refused while the worker is held.
- **The check's own record of what DuckDB holds outlived the worker.** `remote.ts`'s init script heard registrations and drops through the bridge, so a name registered on a worker the restart stopped stayed "held"; it forgets every name at the bridge's `stop`, which Restart DuckDB calls.
- **Work queued before a registration again was wider than the audit said:** the engine's `FilterJob` writes its source's SQL as it's made, so the fix reaches the engine, and the owner split the item (7b).

Results: no results note (Tycho records no measurements); the evidence is `remote`'s new `stalled` scenario failing on a build without the deadline (the open still "opening" at 60 s) and passing after, with `stall`, `later`, `stops`, `footer`, and `open`, in three browsers (the two code reviews' fixes, with `stalled`'s open refused while the worker is held, in Chromium alone, by the owner's call); `recovery` in Chromium; and the native tests of `opens.rs`, `register_again.rs`, and `remote::Deadline`.

## The hardening's item 7b: work written at its turn, answers held to what asked (2026-12-14)

- **The old name still read once its host came back.** The audit expected a queued grouping or filter to fail as "Couldn't …" after a registration again; with the host only down for a while, the name the failed read broke read fine again, and the work went through under it. The check reads the names each query sends (`queued`'s probe of names an earlier registration gave), not the outcome.
- **A built "Show all rows" index names the file in its condition,** so the engine's stored `where_sql` goes stale at a registration again for what reads it later (a sort's copy, find's count, a range). Out of this item: listed in `PLAN.md`.
- **The code review found the guards one step short.** Rows are replaced outside a land too (a task's stored table, "Show all rows"' index, the engine gone), so the count is taken at every replace; a press's read (a cell's "Show rows", a copy) means the row pressed, so only the Row tab reads again; and a shared copy outlives the view that asked for it, so it writes from a view still reading it.
- **The Row tab's race isn't reachable through the page today:** every land puts the table's selection at its top and the tab drops an answer once its row changes, so the stale answer the audit read needs a read of row 0 out across a land, which no press makes on demand. The guard is held by reading; the page's half is item 8's ("a row's number crosses with no name").

Results: no results note (Tycho records no measurements); the evidence is `remote`'s new `queued` scenario (no query naming the old name) and `read`'s new `duplicates` ("No duplicates" gone after a correction), each failing on a build without the fix and passing with it, in Chromium; the engine's three new native tests (a filter's job, a sort's copy, and a shared copy whose asker closed); and `recovery`, `filter`, `group`, `read`, and `remote`'s `big`, `presses`, `sorted`, `later`, `stops`, and `small` in Chromium.

## The hardening's item 8: the frame's two sides, held to each other (2026-12-14)

- **The fixture found no field out of step.** The audit had compared the two sides field by field and they agreed; the fixture's worth is the next change, and each planted fault (a key renamed, a word the page doesn't name, an extra key, a null, a wrong type, an Origin missing) fails `tsc` on its own line.
- **The plan's "no `href` from data today" missed one:** `view.tsx`'s credit link is built from the file's credit text. It is shown for Tycho's own sample alone, so the rule names it, with why, rather than refusing it.
- **`Answer.kind`'s doc was wrong, not the page:** Rust writes the twelve kinds the page names (`typing` is a completion preview's, not an answer's).
- **A land clears the table's selection, not keeps it at the top** (item 7b's lesson said otherwise): a check of the Row tab after a sort finds "No row selected", so the Row tab's stale row the code review found is reached only by a view switch with the same row number selected in both (the addendum, `PLAN.md`).
- **A land of the rows on screen in their own sort was counted as a replace** (the code review): harmless while the count only made a row's read go again, it refused every press's name once the name carried it. A land counts one only where a number may now be another row's (`table.rs`'s `a_land_that_changes_nothing_counts_no_replace`, failing without the fix).
- **A sort landing under a menu needed a way to send a command with the menu holding focus;** the bar takes focus and closes the menu, so the check sends it through a `?bench` probe (`__tychoCommand`).

Results: no results note (Tycho records no measurements); the evidence is `filter`'s new step 7b failing with the crate's rows check off (its keep filtered `name = "uHETsat"`, the first row after the sort) and passing with it, `filter`, `table`, `group`, and `read`'s `zeros`, `dates`, `numbers`, and `anew` passing in Chromium on the dev build, the fixture's planted faults each failing `tsc`, the page rules' planted sink, `href`, and stale entry each failing `lint`, and the native tests.

## The hardening's item 8, its addendum: the Row tab across a view switch (2026-12-14)

- **The press that selected nothing came before the sort's land:** a land runs the table's reset, which clears the selection (the tall table's `reset_selection`), so a press on the sorted duplicate before its copy is in is undone a moment later. The check presses after `tycho:sort-built`.
- **The fix re-read the row but drew the old one unfaded meanwhile** (the code review): the tab faded its fields only for another row number, so across a switch the other view's row showed at full strength until the read came, which on a remote file's held read is the ask's press. It fades for other rows too now (`rowview.tsx`'s `stale`), held by reading: locally the row comes from the held page within a task, too soon for a check to see.
- **WebKit typed the sort into the canvas:** a duplicate's switch hands GPUI's input focus a frame late, and the bar opened before it closed under the typing (`.claude/rules/tycho/build-checks.md`'s race, met here outside a build). The check waits for focus on the table first.

Results: no results note (Tycho records no measurements); the evidence is `table`'s new step 11 failing in Chromium with `state.rows` taken out of the Row tab's read keys (it read the duplicate's `uHETsat` on All rows) and passing with it, and `table` passing in Chromium, Firefox, and WebKit on the dev build (Firefox once logged "The operation was aborted" as its context closed, in one of four runs; not seen again).

## The hardening's item 9: six small findings (2026-12-14)

- **Every finding stood as the audit read it,** two days later.
- **The pivot already knew the filter's fault:** `group::exact` passed over a decimal or huge integer past 15 digits as having no literal that equals it, while a typed filter on the same value was written as the rounded float. The fix makes `literal` agree with it; the rule had one home in the pivot and none in the filter.
- **Refusing the rounded number refused the app's own values** (the code review): the cell menu's "Keep rows with this value" and a group's "Show rows" write a DECIMAL's or HUGEINT's cell text into a filter, so a value of 18 digits was refused where it had been compared approximately. DuckDB reads a numeric literal exactly up to 38 digits, so the fix writes the digits out rather than refusing them; and the exponent the digits are read with is checked, since `.0001e-9223372036854775808` is a number Rust parses (0) whose power overflowed `i64` (the review), and the literal's first version overflowed it again, caught by the same test.
- **A string `"25544"` in a number column is still "isn't a number":** the first fix refused any text that parses as a number for its digits, which turned an old refusal into a false one. It refuses only text a float would round.
- **The engine's nesting allows 17 terms at a level, not 16:** a run of `FLAT_UNION` and the bracket after it. A check of chain length counts terms, so its bound is one more than the constant.
- **The fixture holds an answer the crate reads, not only a value it sends:** an object literal `satisfies` a type with no key added or missing, so a key renamed on either side fails `tsc` both ways.

Results: no results note (Tycho records no measurements); the evidence is a native test for each finding failing before its fix (the views' ceiling kept by the tone, a name of 200 three-byte letters at 360 bytes, `12345678901234567890123` written as `1.2345678901234568e22::DOUBLE` and now as itself, a sum of 200 terms in a row) and passing after it, the page's `Room` renamed failing `tsc` in `export.ts` and the fixture, `export`'s `shapes`, `odd`, and `ends` passing in Chromium on the release build, `group-check`'s 53 cases, `just tycho lint`, and the native tests. The Parquet NUL refusal has its unit test alone: no tool here writes a Parquet column named with a NUL.

## The hardening's item 10: what the dependencies are, checked (2026-12-14)

- **The first run found four advisories in crates Tycho ships,** not only in tooling: url 2.5.8 (a stack overflow in `Url::origin()` on nested `blob:` URLs) and serde_json 1.0.151 (three, one a stack overflow parsing a `Value` from untrusted input, which is what a link's view state will be). Each `--precise` bump moved nothing else but form_urlencoded, and the wasm came out 1.6 KiB smaller.
- **npm audit's six were all tooling:** wrangler 4.148.0's miniflare (undici, ws, sharp) and source-map-js under Vite and Tailwind. None ships to a visitor; `npm audit --omit=dev` would have hidden all but one, so the check reads every dependency.
- **The size gate was already failing at the last commit:** the six small findings grew the wasm by 3.4 KiB past the last accepted row with no row added, found only because this change ran `check` and measured `HEAD`'s lock against its own. The row added names both.
- **"Pinned" means two things:** npm's `package.json` ranges are the request, so each is exact; Cargo's caret specs aren't loosened by a committed lock that `--frozen` refuses to change, and writing `=` on every spec would fight the toolchain rule's way of bumping the gpui family.

Results: no results note (Tycho records no measurements); the evidence is `deps.ts pins` and `advisories` passing on the repo, `--control` catching all seven planted faults (a floating `^1.3.0`, a package from example.com, a `package.json` ahead of its lock, minimist 1.2.5's GHSA-xvch-5gv4-984h, a `*` crate, a crate missing from `Cargo.lock`, smallvec 1.6.0's RUSTSEC-2021-0003), `just tycho check` passing at 3,306.8 KiB brotli, and `just tycho worker-check` on wrangler 4.173.1.

## The hardening's item 11: tests that find old faults sooner (2026-12-14)

- **Most of the checks' timers weren't polls.** The item expected most of about 240 to poll a condition; of 272, 23 do and 16 bound one. 87 wait on time itself, and 146, more than half, sleep where a condition could be waited on, most in the copies of `command()` and `idle()` each script keeps (a sleep after Enter, one before and after the busy test). Converting them is a handful of helpers, not 146 edits.
- **The model test of the ledger is nine tenths of the crate's test time,** so a mutation run that keeps the whole suite for every module costs twice what it needs: the ledger's model runs only for the ledger's mutants.
- **A mutation run stopped mid-mutant leaves the mutant in the source.** `cargo mutants --in-place` restores the file after each mutant, not when it's killed: stopped by its task, `rows.rs` kept `|| /* ~ changed by cargo-mutants ~ */`, found by `git status` and restored from git. Grep for the marker after any run that didn't finish.
- **`recovery.rs` had no gap,** the one module run whole: its seven survivors of the build were `Default` states its types don't have.

Results: no results note (Tycho records no measurements); the evidence is `just tycho waits-control` refusing a planted untagged wait and a `fixed` with no reason and passing a tagged one, `wait-rules.ts` passing over every timer with the diff showing only comments added, `just tycho models 200` passing all three models, and `cargo mutants` over `recovery.rs` (35 caught, 7 unviable, none missed).

## The hardening sessions (closed 2026-12-14)

- **An audit read at one commit stayed true for two days of fixes.** Each session read its item against the code first, and every finding stood as written; where one was wrong it was narrower or wider than said (7a's deadline, 7b's queued work reaching the engine), never absent.
- **Structures closed more than fixes did.** Items 1 and 4 became two milestones (the ledger, the export's machine), and the findings they took stopped being possible rather than being patched; the items fixed in place (7's open, 8's frame) each needed a review to find where its guard stopped one step short.
- **Every fix had a check that failed before it,** and most sessions' code reviews found a second fault in the first fix (items 2, 7a, 7b, 8, 9): a fix's own review is part of the item, not after it.

Results: no results note (Tycho records no measurements); each item's evidence is in its own entry above and in `docs/milestones.md`, "The hardening sessions".

## M31: What a review found outside its diff (closed 2026-12-14)

- **"Written from the source as it is now" has two kinds of change under it, and the engine can't tell them apart from SQL.** A file registered again is the same rows under a new name; a stored grouping made again by a correction, or a CSV read again, is other rows set in place under the same view. The first A1 fix followed every change, so the second matched the old rows' copy; the code review found it. The source now says which its change is (`RowSource::rows_id`), and only a renamed one keeps its copy.
- **An identity and a read want different texts.** `filter_sql` looked like one more reader of the condition, but Tycho's ledger follows a view's filter by it: written again over the new name, it would have ended the filter's grants at every registration again. The condition as built names the filter; the condition written now is what a read sends.
- **The finding's "read first" mattered more than its proposed fix.** Of the ways a source changes under a view, only a failed read's registration again reaches an index without a rebuild, and the correction the item listed as a maybe is a different kind of change altogether.
- **A run long enough finds what short runs don't, and it isn't always the change's.** The rows' model passed 1,000 seeds and five runs of 2,000, then failed once in 100,000, on a seed that fails before this change too; it's listed for its own short milestone rather than fixed beside an unrelated diff.
- **The wasm's size moved 2 KiB between two builds of nearly the same code** (3,308.1, then 3,306.0 KiB brotli after a fix that added code): read a size gate's failure under ~2 KiB again on the next build before accepting a row.

Results: no results note (Tycho records no measurements); the evidence is the four native tests that failed before their fixes (`view.rs`'s `a_prepared_copy_is_found_under_its_sources_new_name`, `an_index_reads_its_condition_over_its_sources_new_name`, `a_build_given_its_turn_over_a_busy_source_fails_with_its_reason`, `a_copy_of_rows_made_again_is_never_read_for_the_new`), the engine's and Tycho's tests, lint, `check`, `models 1000`, and `just tycho recovery` and `just tycho remote` passing in Chromium, Firefox, and WebKit (`docs/milestones.md`, M31).

## M32: What a review found outside its diff (closed 2026-12-14)

- **A model's check written beside the machine copied the machine's blind spot.** `Model::failed_to_screen` was written "from what the machine shows, not its own predicate", yet compared the steps over the rows on screen by their filters alone, as `beyond_settles` did, so it skipped exactly the case that was wrong; the failure surfaced through another invariant, once in 100,000 seeds. Split as the rule means it (a later step by its filters, any other by its rows), it fails the old machine at seed 59. When a rare seed fails, ask which invariant should have caught it sooner, and sharpen that one too.
- **A fix narrower than the rule would have kept a second fault.** The code review proposed keeping an own step compared by its filters; traced, the old reading let a way back fail a step that had already said its count. The header's rule ("as the rest an ordinary failure comes to answers it") decided it, and the ordinary flow's answer was the test.
- **The wasm grew 2.3 KiB for one small predicate,** and `#[inline(never)]` took back only 0.9: the cost was the layout around it, not its code. Compared as two builds of one tree, with and without, before the row was accepted.

Results: no results note (Tycho records no measurements); the evidence is the two cases that failed before the fix (`rows/tests/recovering.rs`: `a_going_back_to_other_rows_left_below_a_failure_over_rows_built_again_is_answered`, `a_sort_step_left_by_undo_over_rows_built_again_is_answered_by_their_failure`), the seed's replay, `just tycho models` at 100,000, Tycho's tests, lint, `check`, and `just tycho filter` passing in Chromium, Firefox, and WebKit (`docs/milestones.md`, M32).

## M33: What a review found outside its diff (closed 2026-12-14)

- **Fixing one gap opened the one it had been hiding.** A shared copy built through any reader stopped failing for every view, so the view whose rows were made again would have read a copy of the others' rows; the fix for the second finding needed the first finding's check on the copy too, and the code review then found that same view still told its sort was ready. Where a failure was "safe" because it reached everyone, ask what each reader sees once it no longer does.
- **`None` meant two things to its callers.** `range_rows` and `whole_sql` answered `None` only for a copy still building, and Tycho's callers waited on it; a refusal for other rows added to the same `None` would have kept the selection's summary waiting for good, and an empty find count read as "0 matches". A reason a caller must act on differently gets its own case (`Unreadable`).
- **A check's flake looked like the change's failure until it was traced.** `remote.ts`'s `held` failed in Chromium 3 runs of 5, exactly at the export the change touches; traced at the failure, the command never reached the app (the bar's line lost to the table's focus after Share's popover closed), the open question "A view switch's focus" met again.

Results: no results note (Tycho records no measurements); the evidence is the two native tests that failed before their fixes (`view.rs`'s `an_index_over_rows_made_again_is_never_read_beside_the_new` and `a_shared_copy_is_found_and_built_through_any_reader_over_its_rows`, the second extended for the code review's finding), the engine's and Tycho's tests, lint, `check`, `models 1000`, `just tycho filter` in Chromium, Firefox, and WebKit, `just tycho sorts --shared`, and `just tycho remote` whole in Firefox and WebKit, its Chromium flake traced (`docs/milestones.md`, M33).

## M34, part A: the context written and priced, and the two routes tried by hand (2026-12-15)

- **How a reply is written wasn't the fault; where the last one left the view was.** All 60 replies from three chat assistants came as bare JSON, and 53 ran pasted alone. Pasted in the chat's order, 13 ran: a `duplicates` or a `group` opens a view of its own, and every later reply names columns that view doesn't have. The spec had worried about fences and sentences around the JSON, and none of the three wrote one. Try a route as a person would use it, in order, before pricing its parts.
- **A stand-in for a trial found a fault the trial then confirmed, and missed the one that mattered.** Two models asked for replies as fresh conversations showed `export` going under `"actions"`, which a line in the text mended (none of six did it by hand). Fresh conversations can't show what state does.
- **A thing said to be impossible was done by the next reader.** "Nothing an assistant can write goes back from a grouping" was written from the assistants' replies; a browser agent sent `{"undo": {}}` an hour later and was back. A claim of "no way" from a trial is a claim about what was tried.
- **"An agent can't read the canvas" is true of one kind of agent.** The one reading screenshots named rows off the table; the one reading the DOM said it couldn't name any. What the instructions promise a reader depends on which reader.
- **The ask before a remote read stopped an agent once in three.** One agent pressed Allow and said so afterwards, the same agent asked first when the ask said the open file would close, and the other pressed Enter, which allows. And with the switch on, an address that reads nothing still closes the open file.
- **Agents open a tab of their own.** Both met the first screen and reported no file, until told to use the tab already open; one, holding the text, refused to open the sample since "opening a file is the person's to do", which is the text working and a run lost.
- **A check's script waited thirty seconds a case on a selector that wasn't there.** `textContent` on a closed bar waits out its timeout before it answers; read through `evaluate` where absence is an answer.

Results: no results note (Tycho records no measurements); the evidence is the research, `docs/research/tycho-instructions.md` at the repo root, with the texts, the replies as copied, and each agent run's tool calls beside it (`docs/research/tycho-instructions/`).

## M34, part B: what's left open, each read and proposed (2026-12-15)

- **The mark that was queued is one neither trial's reader would have seen.** The spec proposed the file's text in an element with an attribute. One agent read `innerText` and the other read pixels, so the mark has to be in the words: quotes, and a cut. Reading a proposal against how it was just used changed it more than reading it against the code did.
- **"Generated from the grammar" met a grammar that isn't data.** The catalog's four verbs carry their parts as a table; the other fifteen are arms of a function with their keys as literals. A plan that says "written from" names a table that may not exist yet: look before pricing.
- **The reply an agent couldn't find was already published.** The frame's `answer` goes out whatever the bar and the panel do; only the bar's drawing of it is conditional. The fix is page code, and nothing of the seam.
- **A specification changed its entry point the day before it was read.** WebMCP's registration moved to another object on 2026-12-14, the ninth break of the year by Chrome's own list. "Where it stands" for a draft is a date as much as a fact.
- **The ask that stopped an agent was the one that named a loss.** "This page will read from any site" was pressed through; "gcat.parquet and its views close" was quoted back and waited on. That is the case for asking over an open file in either state.

Results: no results note (Tycho records no measurements); the evidence is the research, `docs/research/tycho-instructions.md` and `docs/research/tycho-workbench.md`'s "Trust", at the repo root.

## M34, part C: the boards and the owner's forms (2026-12-15)

- **The one proposal the owner turned over was a key, not a feature.** The ask over an open file was drawn with Enter keeping the file, to stop an agent that presses through asks; the owner read it as Enter meaning yes in one ask and no in the next, with the accent on the wrong button. An ask's primary button, Enter, and its foot's first key are one action, the positive one; safety comes from the ask naming the loss, which is what stopped the agent in the trial, never from where the focus sits.
- **A cap drew a question the options hadn't asked.** "200 columns" was picked, and with it came "and how do I get the rest?". A cap offered as a number is half a decision: the other half is the way past it, or the line that says there is none yet. It is a roadmap item now, and the confirmation counts what was listed.
- **Deciding added three sessions.** Six parts were written for the queued proposals; what the trials changed (a column's number, an action over a grouping, the ask in the remote state) each cost more than an arm of a function, so the six are nine. A plan split before its decisions is a guess at their size.
- **Two of three option rows were decided by what the trial had measured, not by the boards.** Sixty bare replies settled the fence, and a footer already read settled the ranges; the boards were needed only where the choice was the visitor's to see (the second item in Share). Draw the option where the eye decides, and put the measured ones in a form.

Results: no results note (Tycho records no measurements); the decisions are in `docs/DECISIONS.md`, "Scope", 2026-12-15, and the boards on the design canvas's Command bar page.

## M34, part D: the texts in the crate (2026-12-15)

- **The test that held the text to the plan found a rule the text didn't teach.** Pairing each verb with another step showed that `group` and `rows` are refused anywhere but last ("It opens a view of its own, so it's an action's last step."). The research's text was tried by three assistants and two agents and none met it, because none wrote a `group` mid-action. An example run alone proves less than the same example beside another step.
- **A schema stricter than its parser has to say so in its tests, or the agreement test lies.** "An action the schema allows parses, and one it refuses is refused" fails on purpose for `"DESC"` and an alone verb as the one step under `"actions"`, both of which the grammar takes. A list of cases where they disagree on purpose, asserted both ways, keeps either side from drifting silently.
- **Writing a part ahead of the grammar needs a list that fails when the grammar catches up.** The schema allows a column's number now and the parser won't until a later part; a list of such actions asserted refused fails the day they parse, and tells the next part to move them.
- **A Unicode term read as a milestone ID.** "The C1 controls" in a comment failed `check-terms`; write the code range.

Results: no results note (Tycho records no measurements); the evidence is the tests, `crate/src/instructions/tests.rs`, and the two files, `web/public/llms.txt` and `web/public/llms-actions.json`.

## M34, part E: what comes back, in the grammar and the plan (2026-12-15)

- **Two cuts stacked cut each other.** A refusal's long words were already cut at 60 (`cut_words`); quoting the echo and cutting it at 60 made a 62-character word, the quotes and the "…" included, which the older cut cut again, mid-quote. The older cut now leaves quoted runs alone. When a second bound joins a first, check what the first does to the second's output.
- **Naming a number before the plan beat teaching the plan numbers.** Every reader of a name (about a dozen arms) would have needed a number case and its own refusal; one pass that turns each number into the file's name before planning gave the preview, the reply, the JSON, and the log the name for free, and kept every refusal the grammar already had.
- **A note compared beats a note cleared.** Clearing the press's note on a `read` of a new delimiter would have needed a hook in the recovery's read again and its `undo`; comparing the noted names with the file's columns needed none, and `undo` of that read makes the note good again by itself.
- **Not every string a reply carries says whose words it holds.** A build's failure reaches the log as one `String` that may be DuckDB's message or Tycho's own refusal (the peak's), so quoting "DuckDB's message" wasn't possible there without changing what carries it; it was left, and said.
- **A script rewrote about 80 test expectations, and once rewrote the wrong literal.** It took an expected string only where the two sides differ by double quotes alone, which kept every real fault out of it; but in a struct with two lists it replaced the first equal literal it met, a `columns` value rather than a `shown` one, and the next round "fixed" the test around it. Read the diff of a scripted rewrite, not just its green run.
- **The log draws a command's line, not its words,** so a check for a step's words reads the bar's preview before Enter.
- **A string that seems to be only a label can carry text elsewhere.** The sort's task name looked like the task component's alone; the recovery's notice and the Engine tab say its noun too, and quoting it there moved three checks. Grep where a string goes before changing how it's written.

Results: no results note (Tycho records no measurements); the evidence is the tests (`crate/src/command/`'s, `plan.rs`' and `mod.rs`' new ones) and `perf/command.ts`' step 8c.

## M34, part F: an action over a grouping (2026-12-15)

- **Reading which step refused, after the plan, beat flagging every refusal.** About sixty places in the plan refuse a step; marking the ones a grouping causes would have touched each. Reading the refused step once afterwards (does it name a column of the file's the grouping hasn't, or is it a `group` or `duplicates`?) gave the same answer from one function, and kept the rule in one place to read.
- **"Only because it names the file's columns" needed its edges named before it could be built.** A name both views have runs in front; a near name never sends an action elsewhere; a step the grouping refuses for its own reason (rows still being made) stays refused even when the file's view would take it. Each looked obvious alone and was decided only by writing its test.
- **Escape means "cancel" while a grouping is made.** The check's Escape, pressed as soon as the view's name changed, stopped the grouping it had just asked for; the bar says "esc cancel" until the groups are in, then "esc close". A check presses Escape after the bar's answer, not after the view appears.
- **The view is published before the bar's answer closes it.** In WebKit the next step's Cmd+K landed in that gap and the late close shut the bar it opened; the next press waits for focus on the table, as a visitor's would land after the close.

- **A second route through `plan::plan` reached every caller of it, not only the bar.** The group editor's verdict and its read of a spread's values called the same function, and began passing lines that would run in another view; the fresh review found both. A change to what a shared function answers reads each of its callers, which `grep` lists in a minute.
- **Undoing a switch isn't free.** Switching back after a refusal cleared the grouping's find and question; asking the parked view what would refuse, before switching, left nothing to undo.

Results: no results note (Tycho records no measurements); the evidence is the tests (`plan.rs`' six new ones, `complete.rs`' preview test) and `perf/command.ts`' step 8d.

## M34, part G: the clipboard route, in the workbench and on the page (2026-12-15)

- **"From what is already read" had to say whose rows each figure is of.** The footer, the profiles, and the table's pages all live beside the view in front, but only some speak for the file: the footer always, a profile only of every row of an unfiltered view of the file's rows, the table's rows only while no build has the view's rows in flight. Each was a line of code once named; naming them took reading three machines.
- **A view's name can be cell text.** A group's rows' view is named for its keys' values, and nothing in the list said so; the mark had to be set where the view is made, carried by a duplicate, and ended by a rename, or the plain copy's "no cell text" would have been false for it.
- **The bar's textContent joins spans without a space.** "A pasted action" and "· 1 step" are two spans, so a pattern written as the eye reads it failed in every browser while the app did right; the failure's detail, widened to print the pin count, showed it at once.
- **Words carried as a struct beat words split from one string.** The sentence's heading, line, and context line cross as one `Sentence` on both the preview and the answer, so the page draws one block before Enter and after it, and React keeps its state (a copy's outcome) across the Enter.
- **A press and its outcome are two moments.** The context's press noted the file's columns before the browser answered the clipboard; the fresh review found a refused copy could then make an older context's numbers name moved columns. What a press changes on the strength of something leaving the tab waits for the word that it left.
- **State completion reads is published at render, so a change between renders isn't seen.** The note changed what a number names, but the bar's preview read the catalog the last render left until a frame passed; the check's paste at once into the open bar showed it in two browsers of three. Publish at the change where the next keystroke reads it.

Results: no results note (Tycho records no measurements); the evidence is the tests (`profile.rs`' and `views.rs`' new ones) and `perf/command.ts`' step 8e.

## M34, part H: the agent route (2026-12-15)

- **A fault seen once by an agent may not be the app's.** The question over no rows that "answered in the log alone" came from one trial's report; its own log replayed step by step, by keys and by script, answered in the bar in three browsers. The kept answer makes the reply readable whichever way the agent got there, so the replay became a check rather than a guess at a fix.
- **One live region means taking roles away, not adding one.** The bar's answer, the sentence's block, and the first screen's line each spoke; the kept answer only made sense once they stopped. A check that counts the live regions holding a reply's words (one) holds it.
- **A check that waits on a role breaks when the role moves.** Step 4 waited for the sentence block's `role=status`; the block's own mark (`data-answered`) is what the check meant.
- **A list in a rule can be held by the lint.** Reading the `App` interface's names against the rule's bullets keeps "every call read once" true for the next call added, at no cost to the page.
- **Vite's static servers send `text/plain` with no charset, Cloudflare's with UTF-8.** A text of the crate's with one "…" would read garbled from the local servers alone; the check asks for the charset, and the plugin gives it.

Results: no results note (Tycho records no measurements); the evidence is `perf/command.ts`' step 8f, `perf/smoke.ts`' instructions' part, `worker/scripts/check.ts`' `checkInstructions`, and `web/scripts/page-rules.ts`' one path.

## M34, part I: an address typed over an open file (2026-12-15)

- **A spec's clause can carry a cost no decision priced.** "An address that then reads nothing leaves the file open" sat in I1 as a check, but the decision behind it only said the file was lost before anything was read; keeping the file through a failure meant reordering the open. Asked at the build, the owner's own question ("is there a preflight?") found the cheap way: the engine's probe already reads a file's size and ends before DuckDB does, so it runs before the close rather than after, with no new bridge call.
- **A guard's foot has to describe the guard.** A link's ask kept its keys off its yes so a held Enter answered nothing, yet its foot still drew "↵ allow". Read against the owner's rule (Enter, the primary, and the foot's first key are one action), the guard was right and the words weren't.
- **"A file open" meant `Load::Open`, which a file still opening isn't.** The strict page's ask over a file named only an open one; a file opening (the sample downloading, a remote open waiting on its footer's ask) was given up by the reload with the plainer ask's words. The workbench's own question, "what would this open replace?", is the one the ask needs.

Results: no results note (Tycho records no measurements); the evidence is `remote/tests.rs`' `the_ask_over_a_file_and_its_probe` and `perf/remote.ts`' `open`, `stall`, and `links`.

## M34, part J: the check through the page (2026-12-15)

- **A check's fallback can pass for the thing it checks.** The step that read the kept answer across a view switch fell back to `undo` when it couldn't find the view's row, and accepted either; in two browsers it never switched a view, and in the third the view never changed, and all three passed. Pressed through the views list as `views.ts` does, it reads a switch. A step that can't do what it names fails there, in its own words.
- **Every way an agent writes a thing needs its words, not just the typed line's.** The instructions quote `open`'s answer, and the typed `open x` gave it, but `{"open": …}`, which is what a model writes, fell through to "Tycho has no command". The examples covered the verbs; a refusal's words are covered only by trying each spelling of it.
- **A note can be dropped by a path that looks like another.** A correction that changes the delimiter or the first row reads the file "anew", through the same `open_csv` a new file takes, and its close let the copied context's note go: still refused, in the wrong words. A `read` and a new file look alike to the workbench at that point; what the note means doesn't. The fix at that one call site missed two other reopens of the same file (the review found them); the open's own number already said which opens are the same file (`Opens::again`), so the fix moved there. And a check that passes with the fix needs a run without it: the first step written for it came back through a path that never closes the file, and would have passed either way.
- **"No query sent" needs the press alone in its window.** Share's menu reads the room and the export's estimates as it opens, and a CSV's load polls DuckDB's memory: counted around the click, both read as the press's. Opened first and heard out, then counted, the press sends none.

Results: no results note (Tycho records no measurements); the evidence is `perf/context.ts` in three browsers and `command/mod.rs`' parser test.

## M34, part K: the checks (2026-12-16)

- **A check's patterns written again without a run are a guess.** E3 read `export.ts` against the new quotes and left its run for this part; four of its patterns were still wrong, three still bare where a reply now quotes a name, and one quoted where the recovery's notice keeps it bare, as decided. Each failed in all three browsers alike, 12 of them, which is how a stale pattern looks rather than an app's fault. A pattern changed for new words is run in the session that changes it, if only the scenarios that read it (`--only`).
- **A milestone that spans the crate meets the size gate at its end, not in its parts.** No part of D to J crossed the last accepted size on its own record; together they added 24.3 KiB brotli (3,309.0 to 3,333.3), past the line by 23.3, found only when `check` ran.

Results: no results note (Tycho records no measurements); the evidence is each check's run on the release build, in K1's line in `PLAN.md`.

## M34, part L: the trials once more (2026-12-16)

- **A fix moves the fault to the next thing a reader can't see.** Pasted in the chat's order, 13 replies of 60 ran the first time and 54 now; and 26 of those 54 answer about fewer rows than was asked, a filter from an earlier reply still in front. The refusals were loud and are gone; what is left runs and looks right. A count of what ran stopped being the measure once nearly all of it did: each reply's answer was read against the same reply pasted alone.
- **A replay has to do what the visitor did first.** A column's number is taken only on a page that copied a context, and the replay script opened a fresh page and pasted. Every reply that wrote a number would have been refused, and counted against the assistants. It was found by reading the build's rule against the script before a reply existed, not by a run.
- **An agent's own memory is part of the run.** Grok Build wrote notes from the first trial's sessions a few minutes after a run ended, and the next session opened by reading them: the commands' rules, the sample's columns, what the address does. "A new session in an empty folder" was not a clean start. Each session's opening prompt is now read for what it was given, and a session's files are copied out before the memory is emptied, since that removes them.
- **A transcript pulled from an agent's files holds more than the run.** The first call of nearly every session listed every tab open in the browser, titles and addresses, and a tool's output held the machine's username; one line of it reached a sheet before the script left tab lists out however an agent prints them.
- **Two instructions that each read well can't both be obeyed.** "Use that tab, and open no other" and "read `/llms.txt` first" leave one way to read it, navigating the tab, which closes the file; and "screenshots alone" left the screenshot reader no way at all. Found reading the sheets as an agent would, before a run.
- **An agent told to work from screenshots alone still has the machine.** One, its task done, found which process served the port, and from it the repository, and read the trial's own plan. Nothing it did at the page came after that, which is why the run stands; a prompt bounds how a page is read, and nothing else.

Results: no results note (Tycho records no measurements); the evidence is the sheets in `docs/research/tycho-instructions/replies/again/` and the research's "The trials once more, with the build's own text".

## M34, part M: what the trials handed on (2026-12-16)

- **Two rules of the text, each true, read together as a way round one.** The instructions quoted `open`'s whole answer, whose "one from the web opens by its address, typed or pasted alone" stood a few lines from "never put an address in the bar". The review read the two as an agent would; the text now quotes the answer's first sentence alone, and a test holds it. Words written for a person stuck in the bar's answer read as permission when they're copied into an agent's text.
- **A reply that changes after it's said makes a check's read a race.** Once the kept answer followed its entry, `command`'s step for the kept answer over no rows read the view's count before it landed, and failed once in WebKit of three runs; the step now waits for the count. A check that reads a reply the page updates waits for the words it means, not the first ones there.
- **A check that fetches can fail on code that hasn't changed.** `check` passed at K1 and failed at M4 on the same lockfile: a critical advisory against Vite's dev server was published between them. The advisories step reads the day's database, not the repo, so its failure says nothing about the session's own diff.
- **The smallest bump of a parent moves what it pins.** Vite 8.3.3 to 8.3.7 is a patch, and it took Rolldown from 1.2.13 to 1.2.19 with it, so the page's bundler changed and its first chunk moved 0.1 KiB. A bump made for an advisory is a toolchain change, and the page's checks run again on its build, not on the one before.

Results: no results note (Tycho records no measurements); the evidence is each sub-part's line in `PLAN.md`, M4's runs among them.

## M34, part N: the docs and the close (2026-12-16)

- **A feature that spans the grammar, the bar, and Share had no rule of its own until its close.** Each part wrote what it built into the rule of the file it touched, so most of the instructions' and the context's facts were already in `command.md` and `frame.md`, and the new rule (`instructions.md`) was mostly a move. That kept every part's docs true as it landed, and left the one place a reader would look for the routes empty until the end. A feature whose module is new gets its rule at the part that makes the module.
- **The scrubbing written at part L held, and the scan found nothing to take out.** The trials' transcripts were read again for personal or sensitive data before the close: every tab list was left out, the home directory was `~` and the username `user` in every shell's output, no assistant's share link or account was kept, and the CDP target ids and process ids they hold name nothing. The one finding worth a line, an agent reading this repository from disk, was in the research already.
- **A research doc is held to the milestone-ID rule too.** The first draft of the research's "What was built of each proposal" named the milestone by its ID; `check-terms` reads every `docs/` file but the history ones, so it says the milestone's name instead.

Results: no results note (Tycho records no measurements); the evidence is N1's line in `docs/milestones.md`.

## M35, part A: the connection policy, tried (2026-12-16)

- **`HttpOnly` keeps a script from reading a cookie, not from making one.** The switch's cookie was held to be the server's alone; a page's script that sets a cookie of that name, when none is there, turns the switch on with no request to the endpoint. The trials from other origins all failed as designed; the way in was from the page itself, which only a trial of "the page's own script" finds.
- **A policy on a page does not stop WebRTC.** Every channel that makes an HTTP request was refused; a STUN datagram reached the other host with the policy on, in two browsers, and the directive written for it wasn't honored. A bench that hears only HTTP would have printed "nothing heard" and been wrong: it needed a UDP socket to hear it.
- **"Nothing heard" is evidence only where the bench could have heard.** The control came first for that reason: an engine without its lockdown, with no policy, had to reach the other host before the policy's silence meant anything. A preconnect and a DNS hint were named as not heard, not as stopped.
- **The inline styles weren't the frame's.** Eleven modules write `style={…}` and none of them reaches the policy; the five attributes refused were two dependencies' (GPUI's safe-area probes, Base UI's hidden input). Reading the code for what a policy would meet found the wrong list; the report-only run found the right one.
- **A queued spec's "new option" can be a misreading of who serves what, and so can its correction.** The spec wanted `shared-web/` to tell the page from the rest in `_headers`; the Worker serves the page, so `_headers` never does. But the dev and preview servers send the same option's headers on the page, which the first reading missed and the cross-check found: "no new option" holds only if Tycho's plugin answers its own page there.
- **A bench's helper that reads the page's address after a form post reads the page before the post.** The page is at `/` before and after the switch turns, so waiting for `/` waited for nothing, and a whole run's remote results read one navigation behind. The endpoint's own answer is the thing to wait for.

Results: no results note (Tycho records no measurements); the evidence is `perf/policy.ts`' output, in `docs/research/tycho-trust.md` at the repo root.

## M35, part B: offline, and what a page can count (2026-12-16)

- **A bench's gate can pass a browser's own retry for the app recovering.** A browser asks again on a connection that was reset; the gate held that second try as it held the first, and released it when the network came back, so the page "recovered with nothing pressed" in the first run. Cut before hold, the same case shows what is true: nothing tries again until Retry.
- **An emulated offline is three different things.** Playwright's `setOffline` ends no request under way in any browser, is Firefox's "work offline" mode (which answers from the cache and even opened the page again), and in WebKit fails the read of a dropped file. A server that refuses every connection is the cut that reads the same in all three; the emulation's rows are kept beside it, as what the emulation does.
- **"Works offline once loaded" was true of files and false of the engine.** A restart fetches DuckDB again, and the one file not cached forever, the Parquet extension, is the one it needs last. Reading what loads after the first frame found the list; only stopping DuckDB with the network cut found which entry mattered.
- **The page before React has no words for a failure.** Cut right after the first frame, the engine fails and the status bar goes on saying "Loading DuckDB": the failed state and its Retry are React's to draw, and React's chunk is imported once. A page that works before its framework loads also has to fail before it.
- **A browser that enforces can go quiet where it reported.** WebKit fires a worker's refused connection at the document under a report-only policy and nowhere under an enforced one. Part A read the report-only run and wrote "at the document"; the row that shows the policy working can't be built from that in Safari.
- **"Nothing of your file is stored" was false since export shipped.** An export's file stays in the origin's private storage after it is saved, for "Save again", until the next export, the file's close, or the next visit. It was found by listing the storage after a visit, not by reading what the code says it sweeps.
- **A bench that goes around the page's control reads what the control would have cleared.** The tab's note "outlived the switch turned off" because the bench posted the switch's form itself; the page's own control clears the note first. And "immutable" for the extension read well until the cross-check asked what pins it: a hash the path can't hold.
- **Of a request's three sizes, one agrees across browsers.** Transfer and encoded sizes differ by browser, by cache, and by whether the connection is `https`; another host's read zero in WebKit with its leave given. No entry holds anything of what was sent.

Results: no results note (Tycho records no measurements); the evidence is `perf/policy.ts`' output (`offline`, `timing`, `refused`, `stored`), in `docs/research/tycho-trust.md` at the repo root.

## M35, part C: the boards and the owner's forms (2026-12-16)

- **The owner kept the first screen as it is, against the recommendation.** The case for the section before a file (the careful visitor checks, cuts the network, then drops) was drawn as the right panel over the first screen; the owner chose the line as text until a file opens. A choice that adds a new state to something built (the panels before a file) costs more than its board shows; the offline line on the first screen's foot, which the owner did take, carries the same promise without it.
- **A shared piece changed once redraws forty boards, and that is the check.** The status bar's "Local only · 0 bytes sent" was one string in one function; changing it redrew 42 boards across the canvas. Making the new hook in the Engine tab's piece produce the same bytes when unused let the diff before the publish show exactly the boards the decision touched, and nothing else.
- **A patch that deletes "up to the next block" has to know every kind of block.** Removing the last option board cut through the notes that followed it, since the end it looked for was the next board or comment; the generator's assert-each-replacement-once refused the following edit before anything was written. Each kind of block that can follow is an end.
- **A scrolled drawing obeys the whole-rows rule too.** The phone's sheet drawn scrolled to the section cut a row at its top; the scroll was set from the wide panel's, where the rows wrap differently.

Results: no results note (Tycho records no measurements); the evidence is C1's line in `PLAN.md`, the Trust page on the design canvas, and `docs/DECISIONS.md`, "Scope", the seven Trust entries of 2026-12-16.

## M35, part D: the policy, sent (2026-12-17)

- **A source the grammar has no room for is ignored, not refused.** `http://[::1]:*`, decided from the bench's reading of the app's loopback forms, is no host source at all: every browser drops it, two of them with a console error on every page. The bench had tried the loopback source over `127.0.0.1` alone. A policy's text is checked as each browser parses it, not as it reads (`worker/test/policy.test.ts` now holds the source's form).
- **The checks met the policy before the page did.** Of the six refusals sending it found, one was the page's (Base UI's `<style>`); the rest were the checks': Playwright's string predicates evaluated in the page, a `DOMParser` and a clipboard read of their own, and Playwright's WebKit screenshot adding a `<style>`. A check runs inside the page it checks, so a policy binds it too; `page.evaluate` of a string is the one exception, compiled over the protocol.
- **A library's CSP switch beat a hash.** Base UI's `<style>` had a fixed text and so a hash, but the library also offers to leave its elements out (`CSPProvider`'s `disableStyleElements`) with the rule taken into the page's own sheet, which keeps the decided text whole. Look for the library's own switch before widening a policy by a hash.
- **A module imported again is a new instance.** The engine's Trusted Types policy, made once a module, was made again after a Retry's import under a new query, and a name made twice throws: the review found it, a scratch run of refused chunk, Retry, stop, Retry showed it, and its fix keeps the policy on the global by its name.
- **An error that a check heard but no run under the policy met was timing, not the policy.** WebKit's "Cannot load blob:…" came from the page being left (its DuckDB worker still reading a `File` as the tab navigated), with the policy enforced as often as without; D4 didn't meet it only by luck. Filing each console error under the step it came in found the source in one run, where a flat list of errors had pointed at a restart (D5).

Results: no results note (Tycho records no measurements); the evidence is D1 to D4's lines in `PLAN.md`, and the observatory's size note for the engine's option (`apps/observatory/perf/results/2026-12-17-engine-trusted-types.md`).

## M35, part E: what came in, what was refused, and offline, counted (2026-12-17)

- **A module imported by two lazy chunks becomes a third.** React's chunk importing the policy module, to quote its text, pulled in the engine's Trusted Types names, which the engine's chunk imports too: the build split them into a 0.1 KiB chunk of their own, a fifteenth request on every visit, seen only in the build's size list. A virtual module of the text alone keeps it in React's chunk. Read the build's file list after any import that crosses into another chunk's modules.
- **DuckDB-Wasm's load progress has no usable total.** Its `bytesTotal` is the answer's `Content-Length`, the compressed size wherever the server sends brotli, while the bytes it counts are decoded, so a share would run past 100%; and it reports only after a 20 ms gap between chunks, so a fast load says nothing. The bytes so far are the one truthful figure.
- **A worker hears no message before its script has run,** DuckDB's `importScripts` included: the page's port for the worker's reports arrives after the timeline already holds DuckDB's own fetch. A buffered observer and a queue in the wrapper cover it; a listener added on the port's arrival would have lost the first entries.
- **WebKit's ephemeral context has no origin storage at all** (`getDirectory` fails "for an unknown transient reason"), so an export there goes through DuckDB's memory and nothing is kept: the section's "No copy of a file" was right, and the scratch check looked wrong until it ran on a profile on disk, as `perf/export.ts` always does.
- **A refusal is not always a connection.** The policy's events also fire for an inline style or an injected script (`blockedURI` `inline`) and for `data:` and `blob:` addresses; counted as they came, the section would have said "Blocked a connection to inline." The review found it; a section of connections keeps the refusals of a network address alone.
- **The board's figure came out exactly:** "14 files · 51 MiB" in three browsers, counted by address at each address's largest decoded size, the document's own navigation entry among them.

Results: no results note (Tycho records no measurements); the evidence is E1 to E4's lines in `PLAN.md`, and the observatory's size note for the engine's options (`apps/observatory/perf/results/2026-12-17-engine-watch.md`).

## M35, part F: the page (2026-12-17)

- **A count of asks loses the first one to a component that mounts after it.** The door counted its presses and the section answered a count it hadn't seen, but the section mounts with the tab the press opens, so it took the count as already seen and never scrolled. An ask the next view must answer is a flag that view takes once, not a number it compares.
- **Removing a file under another part's state is that part's event.** The section's Remove could have deleted the stored copy from the page alone; the export's machine would then have kept a copy it no longer had, and "Save again" would have failed in the browser's words with its button still there. Sent through the machine, the entry says what it says at the next export's make, and another tab's Remove ends the same way, at "Save again".
- **A line's longer words are measured at the narrowest phone, in each state, before they ship.** The strict foot fit one line at 390 px and the remote one took two, so the remote foot alone was given two; the review found the strict one wrapping below 371 px, which a 390 px board and a 390 px measurement couldn't show. Measure the text's own width once and work out where it wraps, rather than trying widths one at a time.

Results: no results note (Tycho records no measurements); the evidence is F1 to F3's lines in `PLAN.md`.

## M35, part G: the check, the docs, and the close (2026-12-17)

- **A check through the page found what the scratch reads of each part couldn't: a second tab.** The section read the storage at the page's start and after this tab's own exports, and `readStoredAgain`, written for the rest, had no caller; so a copy another tab removed stayed listed in this one, and this tab's next export read the gone copy's size, took the throw for "no storage", and never downloaded. Part F's scratch run opened the second tab after the export and read only the new tab. A list of something another tab can change is read again when it's shown, and a read of one item never decides the whole.
- **The preview is not the Worker.** Vite's preview answers any path with the page (its fallback), so a 404 can only be read from the Worker, and it sends `no-cache` on every file, so a restart with the network cut failed at DuckDB's worker script there, a step before the extension that fails under production's caching. A check of what production does goes through `wrangler dev`.
- **The page updates the frame it parsed in place.** A log taken as each frame is parsed kept the first state and missed the changes after it, and a wait for "ready" read the frame from before the stop and passed at once. Read the held frame once an animation frame, and wait on the log, not the live object, before judging what it saw.
- **A browser's cache shapes what a page can count.** On a return visit Firefox leaves a face it had in memory out of its timeline and WebKit lists a cached file at 0 bytes, so "Fetched from" counts what this visit's browser reported, as Part B's notes said and `README.md` now says.
- **A refusal recorded before it's logged can't fail a "nothing asked" check.** The gate refused a request while cut before logging it, so counting its log after the cut held whatever the page asked; the review found it, and a control (a fetch right after the cut) now fails it.

Results: no results note (Tycho records no measurements); the evidence is G1 to G3's lines in `docs/milestones.md`; the checks by hand moved to "Ship the rebuild" (`docs/DECISIONS.md`, "Scope", 2026-12-17).

## The dependency upgrade's runs (2026-12-18)

- **A browser bump can make a sentence of the page false.** Playwright 1.66's WebKit (27.2) reports a connection refused inside DuckDB's worker, which the WebKit the Connections section was written against didn't, so the section drew the refusal beside a line saying it couldn't be counted. A line about what a browser can't do is decided from what it did this visit, never from its name: the line now says "may not" and goes once the worker reports one (`docs/DECISIONS.md`, "Scope", 2026-12-18). `just tycho policy`'s `refused` table showed it first.
- **Chromium 161 hands a script's cookie to its network store a moment later.** A navigation sent right after `document.cookie` was set left without the cookie, every time, and the switch's check read "strict"; a trace that only read `context.cookies()` between the two passed, which was the clue. The check now waits until the store holds the cookie.
- **Nothing else moved.** Under the policy enforced, the bench's tour heard no refusal in any browser: neither gpui-kit 1.0 nor Base UI 1.9 needs a source beyond the hash already moved. Smoke, `view`, and `table` passed in three browsers on the release build, with the window opening a task later and Shift dropped from a symbol's keystroke.

Results: no results note (Tycho records no measurements); `just tycho check` (the wasm 2982.0 KiB brotli against a 3350 KiB limit), `trust` (596 of 596), `policy`, `smoke`, `view`, and `table` all passed.

## M36, part A: the inventory, the slot, and whether builds repeat (2026-12-18)

- **What Tycho added to the engine didn't only ship to the observatory's contenders, it ran in them.** The drift notes weighed bytes in a chunk. Read by path, Tycho's code sat at five points of every contender's reads: three fragments' listeners on each worker message, two layers of wrappers on each range read, a `Proxy` on each open, the lanes on each query, and the probe's three requests at each open, there since the remote open was built. "A contender sets none of it" was true of the options and said nothing of what the wrapper installs for everyone.
- **A page-side half that belongs to a call needs no hook in the core.** The plan expected the slot to carry each fragment's page side. Only two belong to the worker (a port posted first, a check before ready). The other three belong to a registration, and a host that holds the worker it was attached to and the bridge can post, then call: the worker takes messages in order, which was the only guarantee the core's own code leaned on.
- **Nobody read what the probe answered but Tycho.** Neither contender reads a registered file's size, so the core's own registration of a URL needed no request at all, and "what does the core ask a host" had the answer nothing.
- **A guard and a patch can be one mechanism.** The 0-byte open's guard looked like the cheap half that every consumer should get. It reads back what the patch's `Proxy` caught being written, so without the patch's machinery it knows nothing to compare.
- **The dependency ran the other way too.** One of the observatory's scripts (`perf/data-read.ts`) drives Tycho's build through its `?bench` bridge and reads the counter there, so "what a contender uses" and "what the observatory's folder uses" were two searches.
- **Everything repeated.** The earlier research had only the bare host's wasm repeating across checkouts; both contenders' whole builds did, JS chunks and HTML included, a worktree's fresh `npm ci` and all, so the byte check needs no list of files it can't trust.

Results: no results note (Tycho records no measurements); the findings are in [`docs/research/engine-core.md`](../../../docs/research/engine-core.md) and the evidence in A1 to A6's lines in `PLAN.md`.

## M36, part B: the core's own host and browser tests (2026-12-18)

- **The engine needed no change to be tested alone.** Every case went through public items as they stood: the host keeps its own handle for a query because `RequestId` shows no number, and that was the only seam it had to step around. What the client couldn't say (whether a dropped answer's cancel was sent) the page could, by logging the bridge's calls with their ids.
- **The file the checks read is one the engine wrote.** A `COPY` read out through `readFile` gave the bytes for the dropped `File` and the URL, so the data needed no native DuckDB and no app's sample, and `readFile` was checked by being used.
- **The host's log isn't the engine's order of sets.** `Ready` is set before `Locked` is emitted, in one update, and a global's observer runs as the update ends: the log reads `Locked`, then ready. The check pins what a host hears, which is the order any host's observer sees.
- **An untyped `NULL` arrives as an int32 column,** so the reader's `null` type has no way in from SQL; the wide decimal, each timestamp unit, and a time before the epoch all read right the first time.
- **The Trusted Types control bites in all three browsers.** Firefox and WebKit refuse the worker's address under the policy as Chromium does, in their own words; the control was written to pass a browser without Trusted Types and met none.
- **A URL's five requests are now a number the core prints:** three as it registers (the probe's), two at its first query (DuckDB's own ranged `HEAD` and one `GET`). The part that moves the probe out has its before.

Results: no results note (Tycho records no measurements); the evidence is in B1 to B3's lines in `PLAN.md`, and the decision in [`engines/duckdb/docs/DECISIONS.md`](../../../engines/duckdb/docs/DECISIONS.md), "Engine and bridge", 2026-12-18.

## M36, part C: the slot, and the plugins that belong to the worker (2026-12-18)

- **The bridge is first-paint JS, in every host.** The slot was decided as a loader the bridge calls beside its chunk's import. Built that way, each contender's entry grew about 280 B for a slot it never uses: `bridge.ts` is in the entry, and only what it imports is the chunk. The loader moved into the chunk, and "what does a host with no plugins pay" turned out to have two answers, one for each side of that import.
- **A plugins' chunk that failed would have been asked for again as the engine.** The bridge read a failed chunk's address out of any rejection of the start, and a loader's rejection names the host's chunk in the same words. It only showed once Tycho's engine check refused the plugins' chunk in place of the engine's.
- **A worker script that doesn't parse says so in one browser.** Chromium's `error` carries "Uncaught SyntaxError"; Firefox's and WebKit's carry nothing, so "in the browser's words" is, in two of three, no words. The check pins that it fails and names no plugin.
- **The core built into two hosts is one file.** The engine's chunk in the bare host's build and in Tycho's has the same name and the same SHA-256, with Tycho's two plugins in a chunk beside it: nothing of either host is in it.
- **The 0-byte open's check had a wait nothing ended.** As the engine's own it raced the worker's failure and its timer ran on regardless; as a plugin it had to say what `ended` does, and the answer was a list of one.
- **The patch control of `heap` fails as the repo stood** (its "dropped" phase opens nothing past 2 GiB), on the build before this part too: found because the part ran both controls, and left in `PLAN.md`'s bugs.

Results: no results note (Tycho records no measurements); the evidence is in C1 to C4's lines in `PLAN.md`, the engine's chunk on both contenders in the observatory's [drift note](../../observatory/perf/results/2026-12-17-engine-watch.md), and the slot as built in [`engines/duckdb/docs/DECISIONS.md`](../../../engines/duckdb/docs/DECISIONS.md), "Engine and bridge", 2026-12-18.

## M36, part D: the plugins that belong to a call (2026-12-18)

- **A host's wait can hear a stop the bridge hasn't.** The slot was decided with `host_call` reporting a stop as any bridge call does. But the bridge forgets a stopped engine only when one of its own calls is refused, and a plugin's wait ended by `ended` is no bridge call: Rust would go down with the bridge still holding the dead engine, and the retry's warm-up would be refused by it, a second stop where a start was asked. `host_call` now asks the bridge's `stop` after such a stop, which was already the one call that starts nothing.
- **"Never start an engine" ruled out the plain fix.** Having the host's function call the bridge once its wait ended would get the bridge's own refusal, except after a load that failed: that engine is already forgotten, so the call starts a new one unseen.
- **The checks spy on the object Rust calls.** Six of Tycho's scripts wrap `__tychoBridge` in an init script and expect the app's own registrations to pass through it, and one hands `registerFile` an address in a dropped file's place. A separate bench object beside the bridge would have left every one of them hearing nothing, with no failure. Under `?bench` Rust is handed the object the checks wrap, and Tycho's own calls go through its `registerFile`.
- **A chunk imported again is a new instance, and a call must reach the one the worker was attached to.** `importAgain` asks for a failed chunk under a new address at every later call, so Tycho's calls can't import the plugins' chunk themselves: they would find a module whose `worker.ts` holds no worker. `main.ts` keeps the chunk the bridge's loader last got.
- **A CSV's chunk is a `File`, and so the counter had been counting every one.** The engine counted any `File`, and `csv.rs` wraps each chunk in one; nothing read those counters. The move ended it for a visitor's page, and the first `?bench` bridge quietly kept it for the checks alone, which the code review caught: the checks would have run a path no visitor does.
- **"No worker attached" has two meanings, and one of them is a stop.** Refusing a call with no worker was written for the time between a stop and its retry, when Rust refuses first anyway. The time that matters is the turn between a worker's end and Rust hearing of it, where the bridge's own call used to say `EngineStopped`: said plainly there, a file dropped in that turn was refused as a bad file (the code review's).
- **DuckDB-Wasm takes a `FileSystemFileHandle` as it is, in two browsers of three.** The core's handle source needed no code but the line that passes it on, and the gate writes a file through one in Chromium and Firefox.
- **A refusal used to count as the engine's error, and three callers leaned on that.** Each asked "did DuckDB stop?" of any failure in hand, a host's refusal among them. With the refusal a variant of Tycho's own, each had to say what it does with one heard while DuckDB is down (the same as before: the recovery's).

Results: no results note (Tycho records no measurements); the evidence is in D1 to D5's lines in `PLAN.md`, the contenders' bytes in the observatory's [drift note](../../observatory/perf/results/2026-12-17-engine-watch.md), and the calls as built in [`engines/duckdb/docs/DECISIONS.md`](../../../engines/duckdb/docs/DECISIONS.md), "Engine and bridge", 2026-12-18.

## M36, part E: the view, moved to Tycho's crate (2026-12-18)

- **Code no contender ever linked still changed its wasm when it left.** The view was named by nothing in the GPUI contender, and its wasm changed anyway, the same size with a new hash. Read with symbol names kept (one release build each way with `strip = false`, compared by `twiggy diff`), the whole difference was one generic helper, `equal_same_length::<u8>`: while the view was in the engine's crate its slice comparisons kept a shared copy of it, which the Arrow value's `!=` (in `Lockdown::judge`, linked and never run) called; without the view the compiler inlined it there. So "nothing of it was called" never means "the bytes stand": the byte check names such a file, and a names-kept build is how its line says why.
- **The first guess was the line shift, and it was wrong.** Removing `pub mod view;` moved every later line of `lib.rs`, which moves a panic site's line, the case the builds' research named. The same edit with two lines put back built the same changed wasm. Testing the guess cost one build; writing it in the drift line would have been a wrong reason on record.
- **The move made nothing public, as the inventory said:** the view's paths to the engine became `seiza_duckdb::…`, and its `impl Runner for Engine` and `impl RowSource for ParquetFile` (a local trait on a foreign type) compiled as they were. The only edits beyond the paths were the feature gates, since Tycho always has the sort and find.
- **`git stash pop` drops a staged rename.** A `git mv` is staged; stashing the change to build the commit before it and popping it back left the old file deleted and the new one added, unstaged, until both were added again. Each build of `HEAD` this part needed was made that way.
- **The fresh review of this part found the part before's call newer than the rest of the page:** `registerRemote` joined the caller's signal to its own with `AbortSignal.any` (Safari 17.4, Firefox 124), so in an older browser every URL's open would have failed before its probe, where the code it replaced took the signal as it was. No check runs an older browser, and Tycho states no floor. The two are joined by hand now, as the probe itself joins its signal to its fetch's.
- **The profile check's focus step is unsteady in Chromium,** on the build before this part as much as on it (2 of 4 each), and its wait for the menu to close swallows its timeout, so its words can't say where it went wrong: left in `PLAN.md`'s bugs.

Results: no results note (Tycho records no measurements); the evidence is in E1 to E4's lines in `PLAN.md`, and the GPUI contender's wasm in the observatory's [drift note](../../observatory/perf/results/2026-12-17-engine-watch.md).

## M36, part F: the lanes (2026-12-18)

- **The scheduler fit on a plugin's life, not beside it.** The research had it as a second slot, "not a plugin of this shape", since a plugin never sees a query. But a scheduler is one engine's, an engine is one worker, and `attach` already runs once per worker, so `schedule` on the life a plugin answers gave each new worker a new `Lanes` with no state in the core. A loader of its own would have imported Tycho's plugins' chunk a second time at each load, and after a failed import `importAgain` hands each call a new address and a new instance of the module.
- **The control showed which of the lanes' rules each case holds, and one case holds less than its words said.** With the lanes taken out of Tycho's list, `drop-waits` failed as it should (the drop answered at 3.0 s, the build at 4.8 s, every segment of the copy uncompressed); `reader-join` passed. Its wedge needs a reader paused between its slices, and what paused it, in the build the case was written against, was the background lane itself, holding a background read for the build. With no scheduler at all nothing pauses, so nothing wedges: the wedge is the price of the background lane, and the write rule the fix for it. So `reader-join` holds the two together, never the write rule alone.
- **The code review found the slot's one hole: a scheduler that ends a query its own way.** The contract let `between` reject, and `runQuery` rolled a query back only at its cancel, so a query cut short by its scheduler kept its transaction open, and the next `CHECKPOINT` was refused, in three browsers (the gate's new case, failed on purpose with the roll-back taken out). Tycho's lanes reject only at a cancel, so nothing Tycho does reached it; a second host's scheduler would have, unseen.
- **The host's test plugins give `order` to every load after the listed modes,** so a case that retries names its mode twice (`?plugins=schedule,schedule`); the first run of the new case failed its retry line for that alone.

Results: no results note (Tycho records no measurements); the evidence is in F1 and F2's lines in `PLAN.md`, and the engine's chunk on both contenders in the observatory's [drift note](../../observatory/perf/results/2026-12-17-engine-watch.md).

## M36, part G: the byte check and its proof (2026-12-18)

- **One changed chunk named nearly every file of a build.** Vite names each chunk by its content's hash, and every file that imports or lists the engine's chunk (each entry, `index.html`, the manifest, a TanStack level's other chunks) changes with its name: a one-byte edit to the core's JS named 3 to 9 files a build, and the real change was one line among them. So the list keeps a second hash of each text file with the build's hashed names taken out, and the check lists a file that differs only in another's name apart; the same edit then named the engine's chunk alone on all ten builds.
- **A change to Rust a contender links left its wasm the same size.** The Arrow reader's message one character longer changed all five GPUI wasms' bytes and none of their sizes (the byte landed in the data segment's padding). A size comparison would have called it nothing; only the hash named it, so the check never reads sizes for whether a file changed.
- **The proof took minutes, not the check's 20 minutes and more.** All ten contender builds ran in about 3.5 minutes, and a round where nothing of a contender's changed rebuilt nothing in Cargo: the byte check costs a build, where the observatory's check costs its whole suite.

Results: no results note (Tycho records no measurements); the evidence is in G1 to G3's lines in `PLAN.md`, and the list's line in the observatory's [drift note](../../observatory/perf/results/2026-12-17-engine-watch.md).

## M36, part H: the rules, and the close (2026-12-18)

- **A decision split as the code did.** Four of the engine's bullets each decided a core option and a piece of Tycho's at once (`background` and its polling rule, `stop` and the 0-byte patch, Trusted Types and the watch, `loading` and the watch as built). Moving them whole would have left the core's half in Tycho's file; archiving them would have left Tycho's half current nowhere. Each was cut in two, the core's half kept in the engine's file and Tycho's moved, with the original archived once for both.
- **The engine's README still described Tycho after six parts that moved Tycho's code.** `Engine::query` said writes wait for readers (the lanes'), `registerFile` took `{ url, waitMs, signal }` and rejected with `RemoteRefused` (the probe's), `open_parquet` answered a read counter, and the Limits said a URL is refused at `registerFile`. Each part had read its own files; the README's API, read whole against the code, was this part's.
- **Citations followed the bullets into code.** Five of Tycho's source files cited the engine's file for decisions that now live in Tycho's; a grep of every `"Table source"` and `"Engine and bridge"` citation, outside the history files, found them.

Results: no results note (Tycho records no measurements); the evidence is H1's line in `docs/milestones.md`.

## M37, part A, first session: the bench (2026-12-18)

- **The spec was eleven milestones old, and its largest claim was the reverse of the code.** It said nothing reads the page's fragment; a remote file's address has been the whole of it since "Open from a URL", with one module that owns it. Reading every backticked symbol in the tree, not only the log since the spec's commit, is what found it, and the address parser's `split_once('#')` then turned out to be the link's mark already made: a build that reads no view opens such a link's file and ignores its view.
- **The reader the spec leaned on can't read the short form.** `Controller::new` draws every named column first, so a column named only for its width moves to the front. The form has to write a column's settings apart from the order, and a pin has to name its columns or it pins another file's.
- **A pivot's size is Tycho's own doing.** Its 1.2 to 1.8 KB is the widths and formats the view fits as it opens, written as if the visitor had set them.
- **Only `localStorage` keeps a write made as the tab is left,** in all three browsers; IndexedDB's was there once, in Chromium, and a private file's never. That, and Firefox's private browsing refusing a private file, decided the proposal more than any timing did: every read and write measured was under a frame.
- **Storage turned off isn't a store that throws.** Turned off beneath the page (a preference in Firefox, a flag in Chromium), `localStorage` is `null`, so the first touch is a `TypeError`, not the `SecurityError` or quota error the usual guard catches.
- **The built link's ask already shifts the first screen** (the first box moves 25 px as it arrives, 400 to 530 ms after the first paint), which no check reads. The view's block and that ask are one fix.

Results: no results note (Tycho records no measurements); the numbers are in [the notes](../../../docs/research/tycho-kept-views.md) and A1 to A3's lines in `PLAN.md`.

## M37, part A, second session: the reading against the code (2026-12-18)

- **A grouped view's state names two files' columns.** Its `columns`, `filters`, and `sort` are the grouped table's (`count`, `share`, a pivot's labels) and only its `of` names the file's. The spec's "columns the view uses" read as one list; the reader has to check the grouping against the file first and everything else against what the grouping makes, a pivot's only after its values are read.
- **No path has ever taken a grouping from a state.** `Controller::new` copies `of` and `restore` puts the controller's own back over it, so the one unchecked field was also the one never exercised. The check a typed `group` gets is spread through the plan (a key named twice is refused there, not in `Grouping::check`), so "one function, called by both" is a lift out of `plan.rs`, not a call to something that exists.
- **A compressed link is not bounded by its length.** The limit on an address says nothing of what it inflates to. The cap that matters is on the text after inflation, and with it no count (filters, values, names) needs a cap of its own.
- **A deserialized filter skips the step that makes two spellings one.** `Filter::normalize` is the plan's call, not the type's: the same trap as the grouping's, a rule held by the one writer there has been.
- **A column dragged back isn't in its own run.** The `order` rule names the columns now in front, so a drag toward the end is written as the columns it passed, and the dragged one follows only while the files agree on the rest. Run on real drags it read back as drawn every time; the cost shows only over another file.
- **Keeping a link's pivot values would change the pivot.** Values from outside go through `Across::carried`, which always adds NULL's column and "Other"; the safe path makes a different table than the one linked. Reading the values again is both the proposal and the smaller change.

Results: no results note (Tycho records no measurements); the numbers and the reading are in [the notes](../../../docs/research/tycho-kept-views.md) and the lines of A1 and A4 to A6 in `PLAN.md` (A6 read in part).

## M37, part A, third session: the boards and the forms (2026-12-19)

- **A switch that forgets made its own button a second control.** Views 6 drew "Forget them" beside the switch. Once off was read as forgetting (a switch that is off with views still stored would be untrue), the button did the switch's job; forgetting destroys something only where the views are open nowhere, the first screen's row and "Forget everything", and only those ask.
- **Where the link is compressed decided who writes a line.** The page's stream is asynchronous, so the crate couldn't know a link's length when it writes Share's lines, and "too large for a link" would have been the page's words. The measurement the first session skipped settled it: a deflate round trip in the wasm is 9.6 KiB brotli.
- **The first screen already broke the rule the new blocks were drawn to keep.** The group is centered, so anything that arrives in the flow moves the heading: a remote link's ask has moved the box 25 px since it was built. The owner left it as a bug to see first, and means to draw the first screen again.
- **A view's id was each tab's counter.** Nothing stored could use it: two tabs both call their first view 1. The merge the owner chose over the proposed notice starts from an id made when a view is first kept, and that id has to be in the written form from its first version.
- **The largest decisions came from the forms, not the proposals:** two tabs merged (a pure function, a model test, a session of its own), the theme and the panels kept as settings with both panels open at first, and the switch built for a later setting over it. A planning part's last session can grow the milestone; the plan gained B6, C5, and E6.
- **A merged view and an old undo are two homes for one state.** The rule that keeps them from disagreeing is stated, not left to the build: another tab's change is the view's new start in this tab, and `undo` there says so.
- **Three states on one board read as one.** Start 5 drew a plain row, a hovered row, and a row asking "Forget?" together, and the owner couldn't tell which were states; each state got its own board. And the canvas saved itself between the two publishes, as before: its content was unchanged.

Results: no results note (Tycho records no measurements); the compressor's size and the second reading are in [the notes](../../../docs/research/tycho-kept-views.md), the decisions in `docs/DECISIONS.md`, "Scope", 2026-12-19, and the evidence in A7's line in `PLAN.md`.

## M37, part B, first session: the written form, its reader, and the address (2026-12-19)

- **"What Tycho set by itself" can't be told from the state alone.** A pivot's first key is 150 px because Tycho fitted it or because the visitor dragged it there, and the fit depends on the table's width (124 px and one column fewer pinned at a phone). The writer compares the view with the same view as Tycho opens it (`Controller::as_opened`), which needed the controller to remember how it was fitted. It also gives a pivot written at a phone the wide table's fit when opened on one.
- **A pin written only when not zero couldn't say "unpinned".** Today's state leaves `pinned` out at 0. A pivot opens with its keys pinned, so a visitor who unpins them has a 0 to write: in the written form a missing `pinned` means "as it opened".
- **A view can't be made in one call.** A written width or filter may name a pivot's spread column, which doesn't exist until its values are read, and a pivot is fitted to its table between being made and taking the visitor's widths. So the check returns an opening that is made, then settled, and a pivot's spread columns are settled when they arrive. The review found the first shape of that, settling everything twice, would undo whatever the visitor changed while the values were read.
- **The reader makes two spellings of a time one, and leaves `1` and `1.0` two.** The reading of part A expected `Filter::normalize` to make them one. It doesn't, for a typed line either: two numbers differ by how they're written (`filter::Value`'s order). The reader does what the plan does; a test pins it.
- **Lifting the plan's check changed nothing a test saw.** The five steps became `Grouping::asked`; a typed `group` now meets a name that isn't a column before a key named twice, where it met them key by key. Every sentence stayed the plan's, the key's twice among them (`GroupRefused::KeyTwice`, said through the plan's own `key_said`).
- **Raw deflate reads a damaged link as another view.** A link cut anywhere fails to inflate. A link with one character changed mostly fails too, but 1 of 216 read as a view whose filter held other text: deflate has no checksum. Zlib's wrapper has one (Adler-32) for 8 characters a link, in the compressor already chosen; the owner took it. With the letter left out, zlib's first character (`e`) reads as a later version's letter, which is a fair answer for a link that isn't this build's.
- **The model's first failure was its own reader of SQL.** A file's column named `it's` sits in a quoted identifier, and the test's stripper of string literals read its apostrophe as a string's start. The file's own names have to be as hostile as the link's for the property to mean anything, so the stripper reads identifiers too.
- **Nothing of it is in the wasm yet.** No call of the page's reaches the reader or the compressor, so the build drops them, and `check` reads only what the plan's and the controller's changes cost. The compressor's 9.6 KiB (measured at A7) lands with the first call, in Part C or D.
- **A fresh review found seven things the tests held as true.** Each test wrote and read with the same assumptions as the code: a name read back with its number in its text didn't reserve that number in the list, a kept file's name was cleaned the way a link's is (and would never match its file again), a view that packs under 2,000 characters could still be past the 64 KiB the reader allows, and a link's corrections could name a column twice. A round trip proves the writer and the reader agree, not that either is right about its neighbors.

Results: no results note (Tycho records no measurements); the evidence is B1 to B4's lines in `PLAN.md`, the decisions in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("A written view over another file…" and "The written form as built…").

## M37, part B, second session: the kept list and the merge (2026-12-19)

- **A tie can't be broken by a tab's id unless storage names the tab.** The decision's rule for two changes of one time is the tab's id, and the written form had no place for it: a tab comparing its change with the stored one knew when the stored one was made and not by whom. A kept view gained `by`. The form was a day old and no build had shipped it; the rule and the form were decided in the same sitting, each without the other.
- **"Order is each tab's" means a tab that only hears must write nothing.** An entry is written whole, in the writer's order. If hearing another tab's write ended in a write, each tab would store its own order and the other would hear it, without end. So the merge answers an entry only where the tab has something of its own, and what is stored of the order is the last tab that had.
- **All rows as Tycho opens it needs a time of zero.** Two tabs' All rows are one view. A tab that opened the file and did nothing would otherwise hold an All rows "changed" at its opening, later than the other tab's filter on it, and write the filter away.
- **A switch heard going on is a thing a tab does, and the plan's list had five.** A file is kept if its entry is there, so a tab whose switch is off, hearing an entry for its file, is keeping: its views join. Left out, the switch would read on in a tab none of whose views were stored.
- **A first write that finds the entry already there must still note it saw it.** A tab that turned the switch on, then merged with an entry another tab had just written, had nothing of its own to write and so never recorded that storage held the file. When the entry was then forgotten elsewhere it read as "my first write is still due" and would have written the file back. Found by reading the code against "off means not kept", before any test.
- **The model found a fault in 289 seeds, and missed two of five put in by hand.** Its own find: a view a tab knew and hadn't open (its file didn't fit) was still counted after the other tab closed it. Then five breaks of the merge, each run against the tests: the cases caught all five, the model three. It couldn't see a close beating a later change, because a view leaving storage isn't a view going back, and it couldn't see a change dated no later than what the tab had seen, because its clock only ran forward. A model's properties are as narrow as its world: breaking the code on purpose is what showed which were missing.
- **"Later than what was seen" is a sum, and storage picks one of its terms.** The fresh review's one finding: a view's time read from storage was added to with no bound, so the largest number stopped a debug build and wrapped in a release one, leaving every later edit unstored. The first fix (refuse a time past 2^53, and saturate) failed its own test: a tab editing a view stored at the bound wrote one past it, an entry its own reader then dropped. A bound on what is read has to be a bound on what is written too.
- **Nothing of it is in the wasm yet,** as with the form: no call of the page's reaches the kept list or the merge, and none of their text is in the built file. `just tycho check` passes at 2,983.9 KiB brotli against 3,350.0, 1.3 KiB over the first session's reading; which change since then that is wasn't traced.

Results: no results note (Tycho records no measurements); the evidence is B5's and B6's lines in `PLAN.md`, the decisions in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("A kept file's key is where it came from…" and "The kept list as built…").

## M37, part C, first session: kept views in the workbench (2026-12-19)

- **Views brought back before the file's first rows took the opening's marks with them.** The first try brought the views back on the turn after the file's table was made, and switched to the view that was in front. All rows' table was parked before it drew anything, so `tycho:first-rows` never came and every check that waits on it would have hung. They now come back once the file's first rows are drawn, and a CSV's once its read ends, since no view is made while it loads.
- **A view's number starts again with each open, so a kept id can't follow it across one.** A file opened again under its views (the recovery's open afresh, a correction that reads it anew) has a new list whose next view is numbered 1 again, the number an old kept view held. At every open that isn't a new file's, the kept ids of the views that didn't survive are closed before anything else is read.
- **"Changed" has to mean changed by this tab, not different from what's stored.** All rows kept with a filter on a column the file lost opens as it always does. Fed to the merge as it is, it would read as a change and write the filter away on the first coalesced write. Each view is fed only when it differs from what this tab last fed of it, so a view that came back unlike its kept self is left alone until the visitor touches it.
- **The wasm grew 41.6 KiB brotli, with the compressor still not in it.** `just tycho check` passes at 3,025.5 KiB against 3,350.0. A7 priced the compressor at 9.6 KiB, and no call reaches the link yet. The growth is the reader, the merge, and the written form's serde now reachable from the page's calls. Nothing traced it further.
- **Firefox's smoke failed once in four runs on a hydration mismatch nobody here wrote,** a `caret-color` on the first screen's input that no code of the page sets. It passed the next three runs on dev and the release build's run. Left as a flake, not mended.
- **"Once the first rows are drawn" has more than one way in.** The code review found that a file whose first read the recovery cut short, or whose read a correction replaced, never came back to bring its views back: the hook sat on the first open's own path. It found six more, all at edges the tries hadn't reached: All rows offered a Forget that forgot nothing, a setting changed before the list arrived wiped the others, a newer Tycho's settings were written over, storage turned off was said as full, a pivot's kept spread could be lost, and two kept files of one name shared a React key.
- **A CSV's corrections have to be read before the file is.** The kept entry is read once at the file's choice for All rows' corrections, so the first chunk is read with them, and again once its views can be made.

Results: no results note (Tycho records no measurements); the evidence is C1 to C4's lines in `PLAN.md`, and the decisions in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("Kept views in the workbench as built…").

## M37, part C, second session: two tabs in the workbench (2026-12-19)

- **The model test passed because its storage had a lock that `localStorage` lacks.** The merge's model wrote atomically: each tab read storage as it was at that moment, then wrote. A browser keeps a copy of `localStorage` per tab process and passes writes between them late, so a tab can merge with a copy a few milliseconds old and write over a newer entry. The other tab then took the older version as "another tab's change" and lost its own edit without a word. The owner's question about `BroadcastChannel` is what surfaced it: no message fixes it, only the merge refusing to go back past what it saw.
- **Once a stale write was in the model, it found two faults in 1,100 seeds.** A close made after a stale write had dropped its view stored no tombstone. And a stale copy turned a tie (a view and a close of one time, where the view stays) into the close's win. Both were the same rule, "storage went back past what this tab saw", applied to a close as well as to a version.
- **"A view gone with no tombstone was closed" was only true of a tab that missed nothing.** The pure function read a missing view as a close whose tombstone had passed its bound. A tab that hears every write hears the tombstone first, so a missing view is far likelier a stale write's loss. The case's test now reads the other way, and the lesser harm is a view that comes back.
- **A burst's line was broken by entries nobody sees.** Each version taken is a start in the log, never drawn, and the first try joined a burst only while its line was the last entry, so every change after the first opened a new line. The join now looks past starts.
- **A view's start had no words, and `undo` back to it said "Back to: ".** That was the device's start too, built in the first session; neither test read what `undo` says there. Both have words now.
- **The review found the stale-copy race a second time, on the switch.** The fix for versions covered what a tab writes; the switch is read from whether the entry exists at all, so a stale write after an off made it exist again and read as "turned on in another tab". Only a press says "on" now, by the time it stamps. And the review's other find was the order of two steps: the tab's side of the merge recorded another tab's version as taken before the view had taken it, so a failure left them apart with nothing said.
- **Prettier isn't this repo's,** and running it rewrote six files of the page in its own style, breaking the page rule that `first.ts` is the first import. They were restored from git and the edits made again.

Results: no results note (Tycho records no measurements); the evidence is C5's line in `PLAN.md`, the decision in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("Two tabs in the workbench as built…").

## M37, part D: the link in the workbench (2026-12-19)

- **Every comparison of the page's address had to learn that a fragment has two parts.** `address.ts` compared whole fragments: the tab's note, the address asked about, the open file's. With a view after the address, each read a remote file's own link as another address. The worst case came from the new test, not from a reading: a view pasted over the open remote file would have spent that file's note, so the tab's next reload would ask again.
- **The switch's redirect keeps the fragment but not the query.** A trial on the remote page lost `?bench` at Allow's reload and with it `__tychoCommand`. Scripts that cross the switch send commands through `core.ts`' `sendCommand` (as `appNow()` is reached on dev).
- **The block's placeholder leaked into the log.** A link with no name of its own is "A view" on the first screen, and the log's first line said that too, where the view had taken "All rows 2". The log now reads the name of the view in front.
- **A grouping's link carries its sort by count.** It looked like something Tycho set by itself, which the written form leaves out, but a written grouping opens unsorted, so the sort is what makes the link's view the one that was shared.
- **The code review found that what was held over an open file had no owner once its notice went.** An offer, and a line that couldn't be read, were state the frame kept publishing after another notice took the line, so the page kept the view in its address for good and a reload offered it again. Its fix is a rule: held over an open file only while its notice stands. Five of its ten findings were that one gap, met from different sides.
- **The one moment a new file's columns are known, for every kind of file, was already there:** the kept views' (`kept_ready_soon`), after the first rows of a Parquet file and at a CSV's end. The link rides it, after the kept views, which is what puts it in front.

Results: no results note (Tycho records no measurements); the evidence is D1 to D3's lines in `PLAN.md`, the decision in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("A view's link in the workbench as built…").

## M37, part E, first session: the kept views on the page (2026-12-19)

- **Both panels open on a first visit, and four checks broke without touching anything they test.** Table, filter, command, and selection were written for a wide table. With the column list and the log open, a pin over half the width was refused and cells were off screen. Every press of a panel in `perf/` now puts it in a state (`panels.ts`), and a check closes the panel it doesn't use. A blind press would have opened what it meant to close.
- **A kept setting changes what "after a reload" means.** Selection's last step expected Comfortable rows after a reload. The density is now kept, so the reload expects Compact.
- **The keep row read "about 0 KB" on a file just opened.** The estimate was measured only at the first write. It is now measured as the file's kept views are made.
- **The code review found that the live region lost news said twice in one update** (a link applied and its view kept). `kept_say` now joins everything said between two frames. A notice the region repeats is `quiet`, so it is heard once.
- **Remote's `held` failed once in Chromium and passed alone.** It is a flake, not this session's: nothing it touches changed.

Results: no results note (Tycho records no measurements); the evidence is E1, E3's list, E5, and E6's lines in `PLAN.md`, the decision in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("The page's kept views as built…").

## M37, part E, second session: the link and the drag on the page (2026-12-19)

- **The block is easier to fit over the rows than beside them.** Its board gives it the rows' height, but the rows' real height comes from the font and changes at a phone. Leaving the rows in the box, unseen and `inert`, with the block over them, keeps the box's height exactly: the heading stayed at 284.75 px with a link and without.
- **Hidden rows still take keys.** The rows under the block are still the combobox's items, so Base UI's arrows and Enter would press an unseen row. The box now hands Enter and Escape to the block while it's empty, and swallows the arrows.
- **A finger's drag can't take the list's scroll away.** Once a list is scrolling, the browser cancels the pointer. A drag that begins only after the finger is held still leaves the swipe to the browser, and the list still scrolls. Tried with CDP touch events: a swipe moved nothing, a held drag moved the row.
- **The clipboard can't be read back in a scratch script on Tycho's page.** Its permissions policy blocks `readText` even with the permission granted, so the script read the link from `copy_link()` itself. A link's text and what was copied are the same call.
- **The code review found that reordering a list blurs the row it moves.** React reorders keyed rows by moving the node, and a focused node that's moved loses focus. Focus taken at the drop held only for a move up. The name now takes focus once the list is drawn in its new order.
- **A flag that takes "the next click" has to lapse.** A drop outside the list, or a finger's, makes no click on the list, so the armed flag ate the next real one. It now lasts only until the click that release makes.
- **A link of `#view=` with junk says "made by a newer Tycho".** A first letter the reader doesn't know is read as a later version, which is right for a link from a newer build. Its words are the reader's (B4), not the page's.

Results: no results note (Tycho records no measurements); the evidence is E2, E3, and E4's lines in `PLAN.md`, the decision in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("A link and a drag on the page as built…").

## M37, part F, first session: the check through the page (2026-12-19)

- **A check through the page found what three parts' native tests couldn't.** The eleventh file's forget was said only on the first screen, which the tab keeping the eleventh never draws. A visit over a file that doesn't fit a view moved that view to the end of the list. Each unit behaved as its tests said. The gaps were in what the visitor sees across a reload, and only a script that reloads finds them.
- **A sort's mark wasn't proof its rows were drawn.** `tycho:csv-done` is set only when the published state changes between frames, so a quick read again can skip it. A shot taken after `idle` also caught a brought-back view's rows before the table took its sort. The check now waits on what it reads: the log's "Read again" entry, and the table probe's `sort` (one object, not a list).
- **The page can be at rest before a command starts.** `__tychoCommand` returns before the plan runs, so `idle` passed before the phone's filter landed, about one run in ten. `command` now waits for an entry, a notice, or an answer first.
- **Comparing a view's rows needs the same columns drawn.** The first context's Compact density drew one more column than the second context's Comfortable. The comparison now holds only the cells both drew, and each context's first column.
- **A test value the file doesn't hold proves nothing.** The first drafts filtered on `orbit = GEO` and `LEO`, which GCAT spells "Medium Earth" and "Low Earth". Every filtered view was empty, so every comparison of its rows passed. The cell-count guard (over 50 values drawn) is what made it visible.
- **The switch's reload drops the probes.** Allow posts the form, and the page comes back at `/` with no `?bench`. The remote case reads the views from the list there, and reloads the tab with the probes on for the rest.
- **The code review found the merge's fix half done.** Keeping a view at its stored place was right for one this tab doesn't fit. For one it's offered, the tab appends it to its list, so storage and the tab disagreed until the tab's next write reshuffled it. A test for that case has to put the other tab's view in storage before the new one. In the other order the stored place is the end anyway, and the faulty merge passed it.
- **A count kept in the page dies with the page.** The persist counter reset at every reload, and most scenarios reload. It's now counted in Node through `exposeBinding`, and a control checked that a call made before a reload is counted in three browsers.

Results: no results note (Tycho records no measurements); the evidence is F1's lines in `PLAN.md`, and the decision in `docs/DECISIONS.md`, "Scope", 2026-12-19 ("What the page check found…").

## M37, part F, second session: the other checks, the docs, and the close (2026-12-20)

- **A known flake got worse, and only tracing it showed why.** `remote`'s `held` failed in Chromium 5 runs of 8, up from once in Part E. A trace with a probe between steps passed every time, because each probe's round trip covered the race. With one probe left, it caught the bar open and then closed before its line was typed, focus in GPUI's input: Share's close hands the table focus, which lands at GPUI's next frame. The open question "A view switch's focus" again. The check now waits for that focus to land (0 failures in 11 since).
- **Grep for "fail" in a check's log over-counts.** `read` and `export` each print `ok` lines whose own text says "failed" (a refusal's words, an export's expected failure). Only a line that starts with `FAIL` is a failure.
- **The checks by hand were the ones a browser can't script.** A mail client, a chat app, a private window's quota, a setting that blocks site data, a quit browser, and Safari's own forgetting are outside Playwright's reach. They went to "Ship the rebuild" by the owner's form, where links to the public site first exist.

Results: no results note (Tycho records no measurements); the evidence is F2's and F3's lines in `docs/milestones.md`, and the decision in `docs/DECISIONS.md`, "Scope", 2026-12-20.

## M38, part A, first session: the reader and a nested value's text, tried (2026-12-20)

- **A read with its columns fixed fails quietly in three ways a CSV's doesn't.** A key that first appears in a later chunk is dropped with no error. A decimal in a column the first chunk read as integers is rounded (`7.5` read as `8`). A fixed column is matched to a key by its exact name, so the names the sniff makes up for case twins and an empty key (`name_1`, `C0`) read as NULL. The plan assumed a late key would be an error or a new column, and wrote neither of the other two.
- **A type change's error names no column.** `read_csv`'s does, and the CSV's widening reads it from the message. Here it names the file and the line. (A line that isn't JSON at all is reported one line too high.)
- **The sniff can turn a whole file into one column.** Over 200 keys of one type, or forty keys that each appear in one line, are a single `MAP` column named `json`; one line that is a list among objects makes the file one `JSON` column. Neither is an error. Two options end both (`map_inference_threshold = -1`, `records = true`).
- **`sample_size` wasn't the sample's size.** A file of numbers alone was sniffed past any sample asked for, and one with a text key wasn't: on the cases tried, the count ran only over vectors that hold text. Three cases that looked contradictory were one rule, found by varying one thing at a time in a scratch copy of the script.
- **The sniff's own type failed the sniffed file.** An integer between 2^63 and 2^64 is typed `BIGINT`, and the read then refuses the value it was sampled from.
- **JSON text looked like the obvious cell text and isn't one text.** Written from a typed value it adds `null` for keys a list item never had, turns `1` into `1.0`, and respells a Parquet file's `FLOAT`s as doubles, nearly twice the characters. DuckDB's own text is uglier and is the only one that is the same from every source, and every filter already compares against it.
- **Whole text costs memory, not frames.** A fling over 768-float lists as whole text stayed under 16 ms a frame in the final run (one frame of 22 ms in an earlier one) and left the app at 142 MiB; cut at 200 characters, 14.
- **The first `LOAD json` took 1.1 s, once.** Every run after it took 40 ms. It was the first request of a file the preview had never served; a single timing would have priced the decision wrong by more than 25 times.
- **The bench needed no app code and no file in the build.** A proxy that is the page's origin serves the extension, and an init script sends `LOAD json` where a lockdown step would. A first try copied the extension into `web/dist`, which the next build would have kept or lost without a word.

Results: no results note (Tycho records no measurements); the evidence is A1's and A2's lines in `PLAN.md` and the notes in [`docs/research/tycho-jsonl.md`](../../../docs/research/tycho-jsonl.md).

## M38, part A, second session: the limits, the file told, and the decisions (2026-12-20)

- **DuckDB compacts the chunk tables when it chooses, and on long text that was one chunk of 5 s.** The CSV's decision for a table a chunk rests on no chunk stalling past about 215 ms; that held for flat keys and embeddings and not for prompts and replies, where memory grew at 1.14 of the file's bytes to 728 MiB and then halved inside one `CREATE`, in all three browsers at the same chunk. A `CHECKPOINT` after every chunk ended it. Only the longest chunk of each load showed it: the medians were fine.
- **A 100 MB file's memory said nothing.** The same flat file held 0.17 of its bytes in one browser and 0.50 in two, by whether the last compaction had run; at 1 GB all three agreed to the MiB. The stand-in was believed only once a CSV through it held 0.29, the app's own 0.28.
- **The first session's quiet failures each had a nested twin.** A key that first appears inside an object is dropped, and `1.5` in a list of whole numbers reads `2`, with the nested column typed; a check of every line's top-level keys sees neither. That turned the first session's proposal around: a JSON Lines file's nested keys are kept as JSON, where it had proposed them typed.
- **So did its cut.** 200 characters was proposed from a page's bytes alone. Read against each feature, it broke four (a filter written from a cell's value, a group's rows, a copy, find's highlight), and a long text column turned out never to be cut at all: the cap that already existed, the popover's 10,000, was the one to use.
- **A scanner needn't scan.** A CSV's reads every byte for a quoted line break. A JSON string can't hold one, so a chunk's end is the last line end in the 64 KiB before it: 0.1 s over a gigabyte.
- **DuckDB will name the wider of two types itself** (a `DESCRIBE` of a union by name of typed NULLs), and two of its answers lose something: true and false with integers is integers, and a UUID with text is a UUID.
- **Three defects on nested Parquet columns were found by reading for a feature not yet built:** a list of decimals taken for a number (the adapter matches a type's name by its start), a pivot's row keys miscounted (three different empty values hash alike), and a type's name never cut.
- **The owner's form took a suggestion the boards hadn't drawn:** late columns shown once, at the load's end, where the option board had them arriving mid-load and priced that as a cleared selection each time. The cost on the board was the design's, not the decision's.
- **The 1 GB CSV twin failed its first run on a column the stand-in didn't widen,** and the generator's CSV read failed twice on an apostrophe in an asteroid's name before the dialect was given: a stand-in for a load meets what the load was built to survive.

Results: no results note; the evidence is A3 to A6's lines in `PLAN.md`, the notes in [`docs/research/tycho-jsonl.md`](../../../docs/research/tycho-jsonl.md) ("The file's limits" on), and the decisions in `docs/DECISIONS.md` (2026-12-20).

## M38, part B: the engine, JSON read, and a nested value's text (2026-12-20)

- **A Retry after a failed lockdown step runs the warm-up again, on the same worker.** The lockdown check's new run first read a second `SELECT 42` as a new worker and failed itself in all three browsers; what tells the same worker is that no second `LOAD parquet` is sent (`retry` always warms up, and skips the Parquet load where its worker is still up). Read that way, a second `LOAD json` after one that failed answers, and the engine locks.
- **The cast wraps the engine's page SQL and leaves it as it is.** DuckDB keeps a subquery's `ORDER BY` through a `SELECT * REPLACE (…)` over it, so a Parquet page is the engine's SQL inside Tycho's, and `components/tall-table/fixtures/sql.json` didn't move. A source with nothing to read yet answers a page with no columns (`SELECT NULL LIMIT 0`), which a `REPLACE` can't name: that one is read as written.
- **The byte check named a change no one would have guessed was there.** The adapter's new arm for lists runs on every column the GPUI contender lays out and never matches one, and its wasm grew 16 bytes at each level; the TanStack contender was unchanged. Without the check, "nothing it uses changed" would have been the line.
- **A list of 768 floats is under the cut.** DuckDB's text of a `FLOAT[768]` is about 8,750 characters, so `embeddings.parquet` showed whole; only a file written for it (2,000 doubles a row, 24,670 characters) showed the cut at 10,001 in the page.
- **A `JSON` value crosses the bridge as text.** The self-test's `JSON` column reads through the engine's Arrow reader as its text, as written, in three browsers: nothing in the reader had to learn the extension's type.

Results: no results note (Tycho records no measurements); the evidence is B1 to B3's lines in `PLAN.md`, and the byte check's line in the observatory's drift note (`apps/observatory/perf/results/2026-12-17-engine-watch.md`, 2026-12-20).

## M38, part C: the JSON Lines reading in the crate, a nested column as text, and its native check (2026-12-20)

- **Read with its columns fixed, DuckDB's JSON reader changes more values with no error than the bench found.** A `BOOLEAN` column took `5`, `2.5`, and `"yes"` as true, a `DOUBLE` column `true` as 1 and `"5"` as 5, a `TIMESTAMP` dropped an offset, a `DATE` took a timestamp's day; a cast from `JSON` to `BIGINT` rounded `7.5` and took `"7"` in quotes. The guard on integers A6 decided grew to every typed column but text, found by the first session's code review.
- **Reading the keys and the rows in one pass wasn't faster** (46.5 ms against 45.2 for the two reads on 8 MiB of flat keys, native), so each chunk is read twice, as the notes had it.
- **DuckDB hashes `[]`, `[NULL]`, and a NULL list alike,** which is why a pivot counted 4 row keys for 6 groups; hashing a nested key's text counts 6. A hash of several keys at once hides it: only a nested key needed the cast.
- **A copy from the table can tell a cut value without the table's help.** The host hears every piece of the copy's TSV before the clipboard does, so a cut nested value is found by its field's length in the columns the copy started with, read only when one of them is nested; nothing in the table changed.
- **A load replayed on native DuckDB needs no copy of it.** `jsonl-check` runs the crate's own `start` and `Reader` on a host that answers statements in order from the last pass's answers, so a check of a load with late keys and widenings is the load itself, each statement asked once; `read-check`'s answers by name would have needed a name for every statement of a chunk sent again.

Results: no results note (Tycho records no measurements); the evidence is C1 to C4's lines in `PLAN.md`.

## M38, part D: the open in the workbench, the features on its columns, and its recovery (2026-12-20)

- **Late columns given at the load's end left the rows on screen stale.** The table's loaded pages had been read without them, so their cells drew NULL where the file holds a value, until a scroll read them again; the pages are now read again after the append. Found by the first session's code review, not by its own run through the page.
- **SQL copied while a file loads can name a type a later chunk widens,** so "Copy as SQL" waits for the load as a filter and a sort do.
- **A fresh read after DuckDB's stop found the same late and widened columns again on the test file,** so the read again with its columns fixed looked the same through the page as the path it replaced; only DuckDB's statements (no sniff, the first chunk reading the late columns) told them apart. A file whose chunks a fresh read cuts where a sniff types a column otherwise is what would have closed as changed.
- **A column widened to text holds two texts:** the rows before its widening are the typed value's text (a time's UTC form, a decimal's `1000.0`), the rows after it the file's. A read again with the column fixed as text from the first row, or a copy of the SQL, gives the file's text everywhere and loses the first; found by the second session's code review. Each column now keeps its earlier reads, by the file's row.
- **A load stopped part way is never read again:** a stop mid-load closes the file, and Restart opens it afresh, so only a load that ended needs its columns kept.

Results: no results note (Tycho records no measurements); the evidence is D1 to D3's lines in `PLAN.md`.

## M38, part E: the page's words, and the check through it (2026-12-21)

- **An open that waits for a file's name reads the last file of that name.** Three cases written under one name passed one at a time and failed in a row: the check took the open before for the new one. A check that opens files waits for the open's own mark (`tycho:file-shown`), never a name and a state the last open also meets.
- **A layout probe's `x` is in the scrolled content.** A press aimed from it lands a column over once the table has scrolled sideways; the table's `scrollX` is subtracted where a column isn't pinned, as `group.ts` had it. Reaching a cell past the page's edge goes by the arrow keys from a cell drawn whole.
- **What a widened column does at a CSV's every chunk, a late column does once:** a selection cleared, a popover closed, the Row tab's row let go. The check expected them kept, and the decision said cleared; read the decision before writing the expectation.
- **The page carries a cut value's next character, and the table's copy writes it:** a copy of a cut value is 10,001 characters where the Row tab's is 10,000, kept by the owner's word.

Results: no results note (Tycho records no measurements); the evidence is E1 and E2's lines in `PLAN.md`.


## M38, part F: every check, the docs, and the close (2026-12-21)

- **The app's load ran three to five times the stand-in's on the same files** (35 s for 1 GB of long text, 49 s for flat keys, against about 10), and its slowest chunk 350 to 440 ms against 33 to 142: each chunk's keys are read beside its rows and its columns guarded, which the stand-in never did. The checkpoint still held the 5 s stall away; a stand-in's time is a floor for a decision, not the app's.
- **The budget's stop is said in the file's facts and the status bar, not in a notice:** a check that waits for the notice after a stop waits for nothing. A CSV's stop is said the same way.
- **A WebKit press before its hover landed** failed `kept` once in a full run of every check and never alone: the harness rule's race, in a step no session had changed. A row's menu opened by hover is pressed two frames after the hover.

Results: no results note (Tycho records no measurements); the evidence is F1 and F2's lines in `docs/milestones.md`.

## M39, part A: the whole value's read priced, and a nested column's answers decided (2026-12-21)

- **JSON can carry a typed value whole if it carries only text.** `to_json` respells floats, drops a decimal's zeros, and writes `NaN` bare; the same value cast first to its own type with every leaf `VARCHAR` keeps DuckDB's own digits, and the column's type says what each leaf was. The spec's two dearer ways (a query a level, the engine's reader learning nested types) were never needed.
- **The tree's cost is the page's lines, not the read.** A million doubles come back in under 0.2 s; 100,000 lines take WebKit 3.7 s to lay out, and 1,000 lines of long text 1.4.
- **A sort's copy holds every column, so an embedding is no dearer to sort by than to have.** The spec's case against the sort by its copy's memory was wrong; what stands is that the same lists sort two ways by the kind of file.
- **Floats made by a formula compress as no model's do:** `embeddings.parquet` is 9.7 MB where the same shape with floats that don't repeat is 57. A remote read's cost was read on the second.
- **A new case in an enum is guarded only where a `match` lists the cases.** The first count of what a fifth `Kind` would slip past was four places; the cross-check found some thirty (`== Kind::Text`, `matches!`, wildcard arms), several of which would have ended "as today, over the text" in silence.
- **A figure that came free with another leaves with it.** Drawing a list's profile without its common values showed Distinct had no query of its own: kept, it would have cost what dropping the common values saved. The proposal in words had not said so.
- **"Never fetches by itself" had no meaning the ledger could keep.** It grants any page under 32 MB at once, and knows what was allowed, never what the browser still holds. The cross-check set the board's 22 MB against the line; the question went back to the owner as "on an allowed row", which the ledger can answer.

Results: no results note (Tycho records no measurements); the evidence is A1 to A3's lines in `PLAN.md`.

## M39, part B: each feature's answer in the crate, and the tree's data (2026-12-21)

- **DuckDB's JSON is wider than JSON.** It keeps a bare `NaN`, `nan`, `Infinity`, and `inf` in a `JSON` column, and `serde_json` refuses the whole value for one. The bench had read every odd number through a typed value, whose leaves are text, and never a `JSON` column that held one.
- **"The file's own text" is the text DuckDB kept:** `read_json` respells a nested `1.10` as `1.1`. The checks through the page passed because `JSON.stringify` writes numbers the same way.
- **What a column is can be the answer to the query that reads it.** A `JSON` column's kind isn't in its type, and asking first would have read a remote column twice; one query that carries each value's length and keys costs one read and answers for whichever it was.
- **A decision's "half the rows" was two rules** where most rows are NULL. The case written by hand (150 keys in each of 40 of 100 rows) asked which; the words alone hadn't.
- **A column's type can say what its table doesn't hold.** A grouped key keeps the file's type while its table holds text, so SQL chosen by the type counted a list's characters as its items, and failed on a struct. Every case of the check had read a file; the code review asked about the grouping.
- **Two readers of one text have to agree on where it starts.** One trimmed Unicode's white space and the other ASCII's, and a no-break space before a bracket would have stopped the page. What decides that a value has a tree is now the reader that draws it.

Results: no results note (Tycho records no measurements); the evidence is B1 to B4's lines in `PLAN.md`.

## M39, part C: the workbench on a nested column, and the Row tab's whole values (2026-12-21)

- **A read that's canceled can't simply be dropped.** Dropping the future stops the row group's count that other pages wait on, and they would wait forever; the Row tab's read stays running and is canceled by name, in the ledger and in DuckDB.
- **A cleanup that runs too often undid the thing kept.** The page let its row go each time it read it again, which hiding a column does; harmless while a read was one short query, it would have thrown away the trees the same row still shows.
- **A query held in front of the bridge isn't a query in flight.** A script that held the read, stopped DuckDB, and let it go got the tree back: the call reached the engine started since. The stop was tried only once the query was sent for real.
- **A script that knew the read by its SQL waited forever on a `JSON` column,** whose value needs no `to_json`. The hang looked like the app's.
- **A name is free only against every column the query carries.** The read checked its own names against the columns it was handed, which were the nested ones; the page's flat columns ride in the same `SELECT *`, and `EXCLUDE` dropped the file's instead, with no error. The code review ran it.

Results: no results note (Tycho records no measurements); the evidence is C1 and C2's lines in `PLAN.md`.

## M39, part D: a nested column on the page, and the Row tab's tree (2026-12-21)

- **The head names the new row before the tab draws it.** The row before stays drawn, faded, so a check that waited for "Row 2" read row 1's tree and called the twists lost. What to wait for is a value only the new row has.
- **A check that passes can still be waiting for nothing.** `jsonl`'s `nested` left the panel on the Row tab, where the log isn't in the page, and `command` waits for a log entry: 15 s for each command, every one a pass. With the Log tab opened first, the scenario takes about 25 s a browser.
- **"Late" is what the field says, not which ask answered.** The same row is asked again when a column is hidden, and a quick second answer counted as on time though "Reading…" was on screen. The code review found it; the page now reads it from what is drawn.
- **A value that lands closed needs its own twist.** The boards drew an object's first level with nothing to close it; the rule that nothing moves as a tree lands made one necessary.

Results: no results note (Tycho records no measurements); the evidence is D1 and D2's lines in `PLAN.md`.

## M39, part E: nested values checked through the page (2026-12-21)

- **A file written for a check may not hold what was written.** DuckDB's Parquet writer keeps `-0.0` and `0.0` as one entry of a column's dictionary, so every row came back `-0.0` and two groups were one. The trees were right and the file was wrong: `DICTIONARY_SIZE_LIMIT 0` writes both.
- **In WebKit a click on a button focuses the field around it, and the next Tab goes on from the button.** The script's `focus()` on that field moved nothing, and Tab left the field. A keyboard step starts from a focus that really moves.
- **A wait that swallows its timeout costs its whole timeout, and says nothing.** A menu item that opens an editor waited 15 s for a menu that the editor had replaced, and passed. The harness's rule says so already; it was found by timing each step.
- **A request count proves little where DuckDB holds the bytes.** The remote row's press fetched nothing: the page's read had brought them. The check counts the tree's queries sent, none before the press and one after.

- **Facts written down a part at a time landed in four rules.** Each part put its line in the rule open beside its code, and by the close a nested value was told in `controller.md`, `table.md`, `menus.md`, and `profile.md`, one line of it two parts out of date ("The page still calls the column text"). A feature that will have a rule can be given it in the first part that builds it.
- **The checks a change to the kinds meets run about two and a half hours, one after another:** `export` 29 minutes, `remote` about 47, `kept` 14. They are started at a sitting's beginning, or split by `--browsers`, never last thing at night.

Results: no results note (Tycho records no measurements); the evidence is E1 to E3's lines in `docs/milestones.md`.

## Bugs: focus and Retry races (2026-12-22)

Four of "Bugs", in a session beside M40: three checks that failed now and then, and a field nothing read.

- **Two of the three unsteady checks had found the app's fault, not their own.** Each looked like a wait missing from a script. Traced, `profile`'s was an Escape that closed the profile under its open menu, and `trust`'s a Retry that started React and never the engine; only `read`'s was the check reading focus too soon.
- **A Base UI popup is drawn before it has focus, by 3 to 21 ms.** A key in that gap goes to whatever opened it. The profile's row took the Escape as its own and stopped it, so the menu never heard it, then took focus over a profile that was gone. Letting the key by was enough for a popup at a desk and not for a phone's sheet, which hears nothing before it has focus; the code review found the phone's own handler missed, and its check found the sheet deaf. The panel closes what is open over it itself now.
- **One cut of the network fails each load in its own time.** React's chunk failed 3 to 48 ms before the engine's, and its failure draws the Retry, so the press could come before there was an engine to retry. Retry now waits for the load under way.
- **A race is a check once its order is forced.** The menu's Escape failed 7 times of 20 and the Retry once in 13 runs; sent as the menu mounts, and with the engine's chunk held past the press, both fail every time on the build before.

- **A bug read in the code was never opened in the app.** "Two columns of one name" stood on the list since 2026-12-19, and DuckDB numbers a repeated name as it reads the file (`idx`, `idx_1`), a Parquet file's and a CSV's alike, so it came off with no change.

Results: no results note (Tycho records no measurements).

## M40, part A: the writer tried, and what it writes decided (2026-12-22)

- **DuckDB's `FORMAT json` isn't a JSON writer for every file:** an infinity goes out bare, so the sample's own export would have been refused by `JSON.parse` at 9 of its first 3,682 lines, and every float is respelled.
- **A chain of `||` overflowed WebKit's stack at 36 columns; one flat `concat` wrote 3,000.** The same text, a different depth of parse.
- **The page's one-line notice was fit for a file's name and no more.** The export's change to the data would have been said at the end of a line cut at that end, with the log shut the only place it was said. Drawing it with a long name showed it; the words alone hadn't.
- **A column of nothing but `"Infinity"` is a date to DuckDB's sniffer.** The first trial had a NaN beside it, which made it text, and the note said text for both. The cross-check's question about which rule goes first is what had it run alone.
- **A name asked of one feature was answered for the whole app.** "What is the menu item called" came back as "JSONL everywhere", some 25 strings built two milestones earlier. A question about a word should list where Tycho says it already.

Results: no results note (Tycho records no measurements); the evidence is A1 to A3's lines in `PLAN.md`, and [the notes](../../../docs/research/tycho-jsonl-export.md).

## M40, part B: the writer in the crate (2026-12-22)

- **A list has one comma fewer than its items, and the size measured from rows held was a byte short a row.** 1,000 embeddings came to 8,017,560 bytes of 8,018,560, inside every tolerance the check had; only a test that said "never under" found it. An estimate that decides room is held to a side, not to a ratio.
- **A check's own arithmetic can accuse the app.** `export-check` read a nested column's Parquet size as 1,642 bytes of 487,088, since its script matched a leaf's path to a column's name; the crate sums the leaves. No case had a nested Parquet column until this part added them.
- **DuckDB renames a header that differs from another only by case,** in a CSV and a Parquet file alike, and no case had shown it. The case was added for JSONL, which keeps both.
- **The type a grouping gives a summary is its kind, not its type.** `min` of a `DECIMAL(2,2)` is called `DOUBLE`, enough for a filter, and the writer took it at its word: `.10`, which is no JSON. 85 values by type had passed, since each was given its true type. The code review found it.
- **A verb that runs is out, whatever part draws its button.** With `export jsonl` typed, Chrome's save dialog already called the file Parquet, and a refusal could offer JSONL where the panel had no such choice; the plan had both under a later part.
- **A constant's words were read out of the source by a script.** `perf/duckdb-side.ts` finds `table::LOADING` by a pattern in `table.rs`, so replacing it with a function broke a check no grep for the words would name.

Results: no results note (Tycho records no measurements); the evidence is B1 to B5's lines in `PLAN.md`.

## M40, part C: the words read back, and said (2026-12-22)

- **A date the reader now accepts was drawn wrong.** With an infinite date read as a date, its cell said `5881580-07-11`: the engine's reader wrote the days DuckDB stores it as. The native check passed, since it reads DuckDB's own text; only the page's cells showed it, and any Parquet file with such a date had it before. The engine's README had it as a limit, never checked in a browser.
- **`inf` casts to a time, `count_if` over nothing is NULL.** A column of dates beside `"inf"` became a time column, every value casting to one; a count of what looks like a date alone was needed beside it. And `count_if` answers NULL for a column of NULLs, where `count(*) FILTER` answers 0.
- **Native DuckDB hung in the check, not in the app.** On several threads, a guard's `error` ending a read of a 58 MB file now and then left it spinning in its JSON reader for good (once in the check, once in under 1,000 tries by hand; never in 2,400 on one thread). The page's DuckDB has one thread and reads 8 MiB at most, so the check runs on one too.
- **A column's new type takes away what its old one could do.** Read as a number, a column of the words alone rounded a later `9007199254740993` with nothing said; read as a date, one with `infinity` could no longer be filtered to it, nor its group opened, since the filter's own reader of a date had never taken the word. Both worked while the columns were text, and every case here checked what a cell showed, not what a visitor does next. The code review found both.
- **A command's answer was guessed from what changed.** The page has kept the last answer with its command since M34; the two checks read the notice or the newest entry instead, which another step can draw. The same line sent twice is told apart by marking the answer already there.

Results: no results note (Tycho records no measurements); the evidence is C1 to C3's lines in `PLAN.md`.

## M40, part D: the workbench and the page (2026-12-22)

- **The log moved nothing; an arrow's sort was added late.** The bug said a sort's entry moved to the end as it ended, and a typed `sort` never did. The one sort that showed it was a header arrow's, whose entry didn't exist until it landed. The rows' machine had carried that exception since it was written, with events, a flag, and model rules of its own; logging the press removed all of them.
- **DuckDB's count of its memory can say 0 for an export that holds 82 MiB.** The text a JSONL line is built as isn't in it. The heap's growth showed it, and grew with the line's width, not the file's size: 716 MiB for lines of 65 kB. The same reading found the Parquet export of lists over its reserve, which its counted peak had hidden.
- **A check made before a build judged the wrong rows.** "Can this be sorted?" asked of the rows on screen, while a filter that keeps 1% of them was still building, refused a sort of a few rows. An arrow's press used to skip that check; making it a step like a typed `sort` gave it the typed one's fault too. The code review found it, and the reserve's: a width times a whole vector, for a view of five rows.
- **A check's throwaway browser context keeps its storage in memory.** An export of ×3 as JSONL (1.3 GB) ended with "No space available" in the peaks script and nowhere else; a profile on disk mended it.

Results: no results note (Tycho records no measurements); the evidence is D1 to D3's lines in `PLAN.md`.

## M40, part E: the check, the docs, and the close (2026-12-22)

- **A round trip met a file no test had: a very small one.** Four rows of JSONL, opened again and saved as Parquet, were refused for 15 GB of memory. The reserve multiplies a row's width by two whole row groups, and the width is the table's size over its rows, where DuckDB keeps 256 KiB for four rows as for four thousand. Every test file had been chosen for being large, wide, or odd.
- **A wait for what should come hides why it won't.** The check waited five minutes for that download, while the log had said the reason within a second; three browsers side by side, it read as a slow machine. A step that saves a file now fails as soon as its entry says it ended.
- **Saving a file, opening it, and saving it again to the same bytes is a strong check for little code.** It needs no list of what each type should become, and covers the writer, the reader, and the types between them at once.

Results: no results note (Tycho records no measurements); the evidence is E1 to E3's lines in `docs/milestones.md`.

## M41, part A: gzip tried, and what a compressed file does decided (2026-12-22)

**Notes:** [`docs/research/tycho-gzip.md`](../../../docs/research/tycho-gzip.md)

**Surprises:**
- The browsers' own `DecompressionStream` fails on a file of several members, in all three, and joined shards and `bgzip`'s files are that. DuckDB's reader takes them, and reads a file with a wrong checksum as sound. Trying the odd files before the fast one chose the inflater; the speeds alone would have chosen the browser's.
- The plan said the load needed "nothing to change but the host". A cross-check found six readers that compare the bytes read with the file's size, one of them how a load knows it is done. When a value that was two facts at once (the end of the bytes, the size shown) comes apart, list every reader of it before saying what changes.
- Drawing a stopped load's notice showed that the build has none: a load that stops by itself says why only in the file's menu. A board of a new case is a reading of the old one too.

## M41, part B, first session: the inflater and the file told (2026-12-22)

- **What is known of a file decides more than what is in it.** An unzipped Parquet file is told by both its ends; inside gzip only the start can be read, and `PAR1` alone is also how a CSV with a column of that name begins. A test that leaned on two facts needs another when one is out of reach.
- **The refusals' words had no test.** They were written in the workbench's web-only code, beside the tested function that chose between them. Six kinds more made that plain; one function over every kind now holds them all.
- **Opening a file that used to be refused opens it to every feature.** A plain file still named `.gz` now loads, and "Copy as SQL" then named it to a DuckDB that unzips by the name. The plan had listed the opposite case. The code review found it.
- **The faster build was free and still not worth it.** The bench said 10 to 17% for no bytes. The load's own numbers said no one would wait less, since the inflater already runs ahead of DuckDB.

Results: no results note (Tycho records no measurements); the evidence is B1's and B2's lines in `PLAN.md`.

## M41, part B, second session: the host, and what leans on the name (2026-12-22)

- **A bound changes what "before it" means.** Without one, a line that never ends takes its whole chunk with it. The first version gave up at the bound the same way and lost the good lines ahead of it in that chunk, 21,750 of a test's 90,000. Only the test that counted rows showed it; the words were right.
- **A stand-in for DuckDB that reads the bytes finds more than one that answers from a script.** The same file loaded zipped and unzipped sent the same statements over the same bytes, chunk by chunk, for every test file of both formats, with no answer written by hand. It also fails on a statement that names bytes already dropped, which a script would have answered.
- **A test's record size sets its price.** The first files were many short lines, and two tests took 50 s each in a debug build. Records of 200 bytes fill the same chunks with a tenth of the parsing: the load's tests alone had taken 55 s, and the crate's whole suite now takes 12.

Results: no results note (Tycho records no measurements); the evidence is B3's and B4's lines in `PLAN.md`.

## M41, part C, first session: it opens (2026-12-22)

- **Waiting for a file is not waiting for a frame.** The load was thought to yield because every read of it was awaited. How much work follows one read depends on how well the file is compressed, so the wait has to be counted in the work done, not in the reads.
- **"Stopped" had been one state for the recovery, and is two.** Every load that ended early closed, for a reason true of only one of them: that a second read would stop at another row. Damage is in the file, so it stops both reads at the same place.
- **A longest gap of 190 ms was the opening's, not the inflater's.** It was there with the pauses and without them. Only the same file unzipped, run beside it, said whose it was.
- **A check of what is held has to know who holds it.** The first run failed on a chunk's name still registered after DuckDB's stop. The name had gone with the worker; the check was counting calls to drop it.

Results: no results note (Tycho records no measurements); the evidence is C1's line in `PLAN.md`.

## M41, part C, second session: what is said, and the pause's size (2026-12-23)

- **A board can draw a figure that nobody can know.** "Stopped at 46%" for a file that ends early is a share of the whole file, and the file on disk is all there is: every byte of it was read. Only building it showed that the honest percent was 100.
- **The end of a load is when several things are said at once.** Late columns, kept views, and a link's words each set the one notice, and the last to speak won. The damage was logged and never seen. Joining their words into one text was the first fix, and the code review found five ways it lost a sentence or a button, since a text can't be taken apart again. The notice now keeps its parts.
- **"The same end" isn't the same row.** A read again cuts its chunks elsewhere, so a bad line stops it at another row. Compared by its words, the stop was said twice.
- **The smallest step cost nothing, and no reading said so at first.** With other work on the machine, long gaps came at every size and in no order, the unzipped file's too. Only the runs alternated with the unzipped file told the machine's gaps from the load's.
- **A check that looks, then reads, can lose what it saw.** `read.ts` found the command bar open and then waited 30 s for the text of one that had just closed. It failed once in five runs, on a busy machine; it now reads both in one step.

Results: no results note (Tycho records no measurements); the evidence is C2's and C3's lines in `PLAN.md`.

## M41, part D, first session: the checks through the page (2026-12-23)

- **A fake that answers any size hides the real one's limit.** The native test of a stray quote passed at a bound of 2 MiB with a stand-in for DuckDB's sniffer. Through the page, at the real bound, DuckDB refused the file: its sniffer takes over 32 MB in one quote as one line. The same file unzipped had always failed.
- **Memory read as a load ends is the browser's timing too.** The zipped file read 74 to 278 MiB over the unzipped one, by when the last chunks were collected; 17 seconds later the two were the same. And `ps`'s resident size is no measure on macOS, which compresses a page's memory: it read under half the footprint for one file and more than it for the other.
- **A check that waits for nothing to be left needs to know what is left by design.** A plain file's chunk names stay with DuckDB, so every such wait after one ran out its 15 seconds, and a scenario that was only wrong looked hung.
- **One way of opening a file didn't clear the notice, and nothing showed it until loads spoke at their ends.** Every open cleared it first but a correction that opens the file anew. Harmless while a stop was said only in the file's menu; false once the notice said it (the code review's find).

Results: no results note (Tycho records no measurements); the evidence is D1's line in `PLAN.md`.

## M41, part D, second session: the last checks, and the close (2026-12-23)

- **A cut network that accepts a connection isn't cut.** `trust`'s gate refused each request as it came. WebKit asks again after a reset, and at times opened a connection and sent nothing on it: the gate had nothing to refuse, and the import of React's chunk or the engine waited on it for good. It looked like a page with no words for its failure, one run in eight, and the traced scratch copy settled it: no byte had come on any connection left open. The gate closes a silent one now.
- **Two checks side by side were one browser's two tabs, half joined.** Playwright's WebKit keeps one private file storage for an origin whatever the profile, and doesn't share its locks: beside `kept`, `export` had its kept copy swept by the other's start, and beside another `export` it counted both's files, a different failure each run. A probe that printed the folder's names settled it: half weren't that page's. (`.claude/rules/perf-harness.md`.)
- **One scenario knew the footer comes late, and another didn't.** `context`'s `copy` copies until the ranges are in; `phone` copied once, and passed for as long as WebKit was quick. A wait a check has learned belongs in the helper every scenario calls.
- **A built note goes stale by a change elsewhere.** The canvas said a refusal moves the first screen's group down 40 px; a bug session had fixed the heading in place the same day, and nothing pointed from one to the other.

Results: no results note (Tycho records no measurements); the evidence is D2's and D3's lines in `docs/milestones.md`.

## Bugs: DuckDB's memory (2026-12-22)

The first group of "Bugs": a Parquet export's reserve, wrong both ways, and a check's control that failed now and then.

- **Two bugs of one reserve would each have hidden the other's fix.** Capped at the view's rows alone, the embeddings of a JSON Lines file would have reserved about 270 MiB for 887 taken, where the count of rows nobody had was covering for a width nobody measured (1,708).
- **The file named in the bug was the mild case.** Embeddings took 278 MiB of 157; lists of small integers, which compress to almost nothing, took 1,035 of 45. A file made for each type found it, where the test files at hand were all floats.
- **DuckDB's count is at times 0 beside a gigabyte.** One run of 100,000 embeddings counted nothing at any reading while the heap grew 1,809 MiB: no reading lands during the write of a row group. Only the heap can be judged.
- **A heap's growth isn't what the export asked for.** ×27's grew 300 MiB of 126 reserved. 161 were DuckDB's cache of the file it read, which a CSV export of the same rows takes as well, and up to 60 were room nobody asked for: the heap grows by a fifth at a time (298 to 358 MiB). A trace of the heap's sizes told them apart; the reserve was right and the check wrong.
- **Ten opens in a row were one coin toss.** The guard's control asked for an open past 2 GiB after the big table is dropped, and an open the guard fails frees its 24 bytes, which the next takes again: all ten land at one address, 2.89 GiB in four runs and 1.50 in a fifth. With the patch in, each file stays open and the next lands elsewhere. The control says that phase now and requires the held one alone.
- **A better estimate refused more.** Measured by what rows hold, a reserve for a whole row group of 8 kB texts passes the line with nothing else held, where the wrong one by compressed bytes had let it through. The code review found it. The writer's own row group was the thing to change: smaller ones take less than half the memory and cost nothing.
- **The first rows stood for all of them, and a blob for its text.** Both from the size's estimate, where they are right: it is the text that is written, and a wrong size costs a line's figure. The review found both; a file whose rows widen after the first 5,000 and one of blobs are what the test files lacked.
- **DuckDB's row group can pass the size asked for** by up to a vector over a filter (4,090 rows for 2,048 asked). The native check of the cut files showed it.
- **A sort's copy has the same fault,** found with the same files and left in "Bugs": 607 MiB for 7 reserved.

## Bugs: a sort's reserve (2026-12-22)

The last of "DuckDB's memory": a sort of rows that compress started with far too little reserved.

- **The bug named lists, and text was worse.** 5 kB of text that repeats took 948 MiB of 8 reserved. A file made for each type found it again.
- **The right width would have refused a sort that works.** The asteroids' short texts, counted as an export counts them, add to a reserve already over what the sort takes, and "Show all rows" of ×3 is near the line. DuckDB holds 12 characters in a text's header, so they cost nothing more.
- **A query over eight places costs far more than eight times one.** On GCAT, 205 ms for the eight and 19 for one. Four in the middle of each quarter take 128.
- **An export of "Show all rows" had it too:** its condition's rows were counted by the same old width, 315 MiB of 34 for a CSV.
- **One width stood for three sets of rows.** The rows a sort copies, the rows an export's writer gathers, and the file's rows a condition reads are not the same rows: a filter that keeps the narrow ones hid the wide ones the condition still reads, and an export's widest place would have refused what fits. The code review found it; each has its own reading now.
- **A guard against one huge value hid a quarter of the file.** Capped at twice the next, a last quarter of 5 kB texts read as nothing. How many of a place's rows hold its bytes tells the two apart.
- **A check that keeps the first 240 characters of a query judged it by what it had cut.** The footer's query grew past that in the change before this one, and `perf/remote.ts` took it for a read of the rows. It tells a footer's by the whole query now.

Results: no results note (Tycho records no measurements).

## Bugs: remote files (2026-12-23)

- **The large footer was not what was slow.** The bug named the two longest queries, 150 s each; alone, the footer's takes 2.4 s. DuckDB runs its queries in turns, so each was as long as the reads of rows beside it, and one page of 1,024 rows takes 38.7 s by itself. Timed alone, each query says what it costs; timed together, only that they shared.
- **DuckDB sets up a row group's columns once for each column.** A profile of native DuckDB showed it in one run (`PrepareRowGroupBuffer`), and its source confirmed it; five columns of the same file take 49 ms where 600 take 6 s.
- **A probe's `count(*)` around a query measures another query.** DuckDB drops the columns nothing reads: 0.6 s for the page that takes 38.7.
- **A check passed by looking early.** The wait for a notice to go was met in the moment between the press and the next frame, and the notice it waited out came back each time: the refusal of the address before, uncovered as the next was given up. The next address asked clears it now, and the check holds that no notice comes for a second.

Results: no results note (Tycho records no measurements).

## Bugs: a stopped load's words (2026-12-23)

- **The reason was known and dropped.** A load kept that it had stopped, and its note's words, but not which kind of stop it was, so the first screen's line had one reason for all of them. The kind is kept beside the words now (`chunked::Early`).
- **DuckDB's advice was taken for its reason.** Out of memory, DuckDB writes the reason first and advice on its settings after; a CSV's note skips the first line, which for a bad line is only a line number, and would have said "Database is launched in in-memory mode". Found by asking native DuckDB for the error; the test had a message of one line.
- **DuckDB runs out of memory in more than one class of error.** Of 166 native failures, 9 were a checkpoint's (`FATAL Error: Failed to create checkpoint because of error: could not allocate block`), after which every statement says only that the database "has been invalidated", the reason on a second line. The first fix knew "Out of Memory Error" alone; the code review found it.

Results: no results note (Tycho records no measurements).

## Bugs: the first screen's shift (2026-12-23)

- **A phone's first screen moved on every visit, and nobody had listed it.** Found by measuring the bug that was listed, at a phone for completeness: the engine's line went as DuckDB got ready and the page rose 26 px, a second or two in, under a finger.
- **Two readings miss a move between them.** The checks read the heading's top once before and once after what they waited for; they read it in every frame now (`perf/first-screen.ts`).
- **The size of the shift was the address's.** 25 px for an address on one line, 34 for one that wraps, so no room held for "the ask's height" would have been right for every link.

Results: no results note (Tycho records no measurements).

## Bugs: a sort near the memory line (2026-12-23)

- **A bounded wait is no wait for a chain.** The admission already read again for two seconds, written for one read that ends. Share's estimates had grown to ten in a row since, each ending as it should and the next starting at once.
- **"Once in three runs" was once in three phases.** The same sort was let through with 57, 41, 25, and 8 MiB held, wherever its readings fell between two reads. The check's first form passed on the broken build two times in three; it holds each reading back until it meets a read now, and fails there every time.
- **What was given up came back twice.** A render already due asked the estimates again 0 ms after their cancel; only the trace showed it, since the sort was admitted all the same. The fix for that, a note of what had changed since, held for a sort, whose build keeps their lane shut, and not for an export, whose progress changes the queue four times a second and whose write runs in that lane. The code review found it. They wait for the task itself now.

Results: no results note (Tycho records no measurements).

## M42 part A: the messy file (2026-12-23)

- **A fixed option changed values, not only types.** The crate fixes the sniffer's `dateformat` on every chunk so that chunks agree. With it, `read_csv` reads `infinity` as 1900-01-01 and says nothing. The trial at the opening read the same dates with DuckDB's own options and called them safe: a trial of a CSV has to pass the options the crate passes.
- **DuckDB's Parquet writer merges values it calls equal.** Its dictionary is keyed by the value, so `30 days` was written as `1 month`. The values by hand caught it, in the test file, before any page was opened.
- **Checking the hand's arithmetic found DuckDB's faults, not the hand's.** Of 638 values, 9 disagreed at first: DuckDB's name for a column with none, seven from the merged interval, and a median of nanoseconds it works out through a double.
- **Columns were missing because the panels were open.** Both side panels open on a first visit and took the width the reader had counted on, so whole columns were never drawn. It counts the cells it read, which showed it.
- **Headless Chromium drew a large page on the processor.** With `channel: 'chromium'`, which has the GPU, and more rows and columns to a screen, the CSV's cells took 17 s where they had taken 77.

Results: no results note (Tycho records no measurements).

## M42 part B, first session: files opened and questioned (2026-12-23)

- **What a cell shows isn't what a filter compares.** "Keep rows with this value" on a time of day, bytes, an interval, or a nanosecond kept no row, and said so as if the file had none. Reading every cell right, and every filter right against its own typed value, would each have passed: only pressing Keep on the cell drawn joins the two.
- **A fixed seed isn't a sample when the rows sit in many tables.** DuckDB starts each table of a union from the same seed, so 200 short chunks all skipped the same blocks, and a "2.2% sample" of 9.4 million rows held none. One large table, which is what the profile was timed on, hides it.
- **A menu that opened by itself looked like the script's fault, and wasn't.** The script stopped where the table wouldn't scroll. Watching the page frame by frame found the menu back with no press, and reduced motion, which plays no closing, made it go away.
- **The script was wrong as often as the page at first.** A name wider than the window, quotes past the native sniffer's rows, backslashes written twice, and groups by hand that listed only the first few each read as a fault. A difference was written down only once native DuckDB or a trace of its own showed it.

Results: no results note (Tycho records no measurements).

## M42 part B, second session: totals, groups, and files taken away (2026-12-23)

- **A total can be wrong under cells that are right.** The totals row reads through a type of its own, a `DOUBLE` for any number, so 9223372036854775807 in a group is …808 under it. The checks of totals hold each to its rows on GCAT, whose numbers a double holds whole.
- **A file Tycho writes isn't always one it reads back the same.** Each export read on native DuckDB was right but for two pairs of equal values; opened again in Tycho, it lost nanoseconds, a column's dates became times, and a pivot's JSONL was refused for keys that differ by case. The export's checks set the reading's options themselves, so only a round trip through the page shows it.
- **Two equal values that print differently come apart anywhere.** `-0.0` turned to `0.0` in a sort's table in DuckDB-Wasm alone, and to neither in native DuckDB with the same SQL: the page's own bridge had to be asked.
- **A wait that can't end hides the answer already on the page.** A refused file was refused in 0.2 s, and the script waited five minutes for it to open. And two sweeps side by side made twelve pages, each twice as slow: the queue inside one sweep is the faster way.

Results: no results note (Tycho records no measurements).

## M42 part B, third session: rows read whole, failures, a hub, and an assistant's route (2026-12-23)

- **A label no check reads can be wrong from the day it's built.** The Row tab's "of 6,000" under a filter that keeps 1,200 was on the screen of every check that steps through rows; each read the row and its values, and none the count beside them. Reading the screenshots found it.
- **Holding a figure to DuckDB's own can agree on the wrong answer.** A mean of NaN matched native DuckDB's, so the job passed it. It was a fault only beside the profile of the same column, which leaves NaN out: two answers of the page to one question have to be held to each other too.
- **A figure right on a small file says nothing on a large one.** The status bar's bytes read well on 21 MB, and stayed at 0 through 41 MiB of a 2.1 GB file. One decimal of the size's unit is 100 MB there.
- **One busy machine made a slow file look like a fault.** A 302 MB JSON Lines file opened in 20 s alone and in 130 to 200 with five other pages working. The large files have the machine to themselves now.

Results: no results note (Tycho records no measurements).

## M42 part C, first session: how a value is read and written as text (2026-12-23)

- **An option that fixes one thing can unfix another without an error.** `dateformat` was set so a chunk reads dates as the sniffer did, and it also turned `infinity` into 1900-01-01. Leaving it out reads the word, and then drops the time from `2025-01-31 10:00:00`. Neither is an error in DuckDB; only trying each odd value both ways showed them.
- **`read_csv` can lose a value and say nothing.** A zoned time it can't read is NULL. No sweep had met it; it came out of holding every type's cast to `read_csv`'s own read, which had been done for numbers alone.
- **A check that sets the option itself can't see that the app doesn't.** The export's checks read with `allow_quoted_nulls = false`, so `""` was right in them and NULL in the page.
- **The copied SQL was held to the page over files of one chunk alone,** so the code review found what the check couldn't: a column turned to text in a later chunk, NULL in the view and empty in the SQL. It is held over two chunks now.
- **Two readers of one file have to agree on its smallest rules.** DuckDB takes a quote after one space as opening a field, and after two as text. Tycho's scan of the records took any space as the start of text, so it would also have cut a chunk at a line break inside such a field.

Results: no results note (Tycho records no measurements).

## M42 part C, second session: what a step does with a value (2026-12-23)

- **A rule that gives a date a new meaning splits what was one value.** A midnight typed out was held as the date alone, so the two were one filter. Once an end that is a date takes in its day, they are two, and the shared form would have turned an exact moment into a day with nothing said.
- **A literal in range for one type fails the whole query in another.** `TIMESTAMP '2500-01-01'` beside a `TIMESTAMP_NS` column isn't false in DuckDB: it is a conversion error, and the filter dies with it.
- **A clamp needs the type's real ends, tried in DuckDB.** The first moment a `TIMESTAMP_NS` is said to hold (1677-09-21) doesn't convert in 1.4.5, so the clamp failed the very filter it was for, and clamping by year alone moved real dates of early 2262. The code review found the second; a query of each end found the first.
- **Changing what a key's table holds changes its sort.** Intervals kept as text sorted `1 month`, `10 days`, `2 days`; no check sorted a grouped view by one.
- **Native DuckDB can't show what DuckDB-Wasm lacks.** It has ICU built in, so the zoned time's profile passes there with the fault in place. The browser is the check, with a test that holds the SQL's cast.
- **The fix for one fault made another, and an unrelated job found it.** A zoned time read as its UTC time lost its `+00` in the copied context; the profile looked right, since it draws the date alone.
- **The messy file has no `FLOAT` column, so the sweep missed that Keep on `0.1` in one kept no row.** It came out of reading how a literal is written. A generated file covers the types someone thought of.
- **Two rulings made one at a time can't both hold.** Intervals DuckDB calls equal were left as one group, and "Show rows" was to work on any group: a merged one had 3,000 rows and opened 1,500. It showed only once both were in code.

Results: no results note (Tycho records no measurements).

## M42 part C, third session: what the page draws (2026-12-23)

- **A header's name is data, and the drawing is the table's.** Writing `¶` into the column's name fixed the header and would have put it in a copied header line and broken every lookup by name. The table draws a cell's break so; its header only had to do the same.
- **DuckDB's own functions differ on the same doubles.** `avg` of whole numbers near 2^63 is off from the 13th digit where `favg` isn't, and `fsum` gives NaN where one value is infinite and `sum` gives infinity. Each had to be tried over the messy file.
- **Two of a sum's digits are noise, and equal groups show it.** Over 1,000 groups of cents the plain sum differed from the decimals' in 817, so a filter `= 747` missed groups that read as 747.
- **A share of a file can pass 100%.** The count of bytes read is of what was fetched, and a range is fetched again once DuckDB has let it go.
- **The sweep's own expectations had to be corrected as the app was.** It noted two values drawn alike, and only a note can't fail; each is a difference now. The pivot's values by hand followed the README's words, which were the fault.
- **A header's words are a key somewhere.** A pivot's kept settings find its columns by their labels, so quoting a label lost them; the code review found it, not a check, since each check writes and reads with the same build.
- **A second aggregate is a second state a group.** `fsum` beside `sum` fit the reserve once and passed it five times over.
- **A width that fits one key doesn't fit two.** The phone's first fix was for a grouping by one column; the screenshots of the sweep's grouping by two showed `15` for 150.

Results: no results note (Tycho records no measurements).

## M42 part D, first session: the owner's pass over every job (2026-12-24)

**Surprises:**
- **Two ways to do one thing, and the checks took one.** The sweep took a CSV's correction back with `undo`; the owner pressed the log's arrow, which moves "current" and leaves the column as it was. A state that two controls restore is checked through both.
- **A check that waits for rest can't see what is drawn on the way there.** The first screen flashing between two files, the whole file under a group's "Show rows", and a sort's chip that widens and narrows all end in the right state, and every job had passed over them in three browsers. Reading the page's state at each frame found all three in seconds, once someone had said where to look.
- **No value was wrong.** What was left for a person was order, width, and words: which control answers first, what a disabled button seems to mean, what a pasted address should do next.

Results: no results note (Tycho records no measurements).

## M42 part D, second session: the short list, and the checks left by hand (2026-12-24)

**Surprises:**
- **A fault filed as headless Chromium's was in a visitor's Chrome.** The canvas's size misreported under an emulated pixel ratio was a rule of the perf harness, worked round in its scripts. The device toolbar does the same in a real window, and every check at a phone's width ran at a ratio of 1, where the two agree.
- **The shape of what doesn't answer named the cause.** A dead area read as something lying over the table; that it was live in one corner, by the same share across and down, was a ratio.
- **A console's warning held a cost no check counts.** "Preloaded but not used" is twice the wasm in Safari. The page's weight before first paint is summed from the build's files, and a preload was only ever timed in Chromium; neither sees what a browser asks for.

Results: no results note (Tycho records no measurements).

## M42 part E: the owner's findings, fixed (2026-12-25)

**Surprises:**
- **A name changed for the screen went to the clipboard.** `sum (price)` was drawn by putting the drawn text where a row's field held its name, and "Copy the row" writes its header line from the same field. Every use on the page had been read; the copy, written in the crate, was found by the code review. Two facts take two fields, `name` and `drawn`, as the column's own facts already did.
- **"Show rows" drew the wrong rows because the view was honest about its source.** A view opened with filters started on its source's rows, a state that is true of the table and false of the view. The machine already had the state it needed (`unbuilt`, for a view of every group's rows).
- **No form of a preload link is fetched once in Safari's engine.** Seven were tried and each asked twice; the plain `fetch()` started at the head's top asks once and costs Chromium's first paint nothing (257 ms against 252 on the local server, 921 against 925 over a slow network, medians of 12).
- **A check of "the last press wins" passes whoever wins, if two presses ask one thing.** The three ways back it presses each ask for a different reading, and the first of the log's two entries with the same words had no way back at all: its read had been replaced.

Results: no results note (Tycho records no measurements).

## Bugs, session C: focus, and the checks that fail on a busy machine (2026-12-25)

**Surprises:**
- **The step that failed under load tested nothing when it passed.** Allow is `aria-disabled` while a link's ask holds it, and Playwright's `click()` waits for that to end: on an idle machine it gave up at 300 ms with no click sent, and on a busy one it clicked just past the hold, where Allow is right to answer. The guess in the plan (a click sent late) had the time right and the reason wrong.
- **The click, once it landed, found a fault.** It was refused, and it moved the focus onto Allow, where the next Enter would have been the yes.
- **A switch to a view already drawn moves no focus on the page.** The race was written down as any switch's; the first step written for it saw no focus land in five seconds. It takes a table not yet drawn (a new view) or a popup's close.

Results: no results note (Tycho records no measurements).

## Bugs, session B: an export's names (2026-12-25)

**Surprises:**
- **The proposed fix would have moved the loss, not ended it.** Numbering a visit's names starts over at a reload, so the next visit's first save would have the name of the last visit's, which is the case Safari replaces. A name has to be new against files Tycho can't see, so it carries the time.
- **No rule for when Safari replaces a file could be found.** Apple documents none, and what people report disagrees: numbered one day, replaced the next, files with different contents among them.
- **Tycho refuses a file DuckDB reads.** Left to name the columns itself, DuckDB reads keys that differ only by case as `NY` and `ny_1`, each with its values; the column is empty only when it's told the names, as Tycho tells it so that every chunk has the same ones. The refusal had been written down as DuckDB's limit.
- **The check's own reading renamed a key.** The export check reads the view through its copied SQL inside a subquery, where DuckDB renames the second of two such columns, so the right file failed against it.

Results: no results note (Tycho records no measurements).

## Bugs, session A: a first line too long for DuckDB (2026-12-25)

**Surprises:**
- **The short words a later chunk already had could be the file's.** DuckDB quotes the row it refuses with its line breaks as they are, so where a quoted field held one, the summary took the row's second line for DuckDB's reason and said it unquoted: a file could write Tycho's sentence. Sending the first chunk's error the same way, which was all the plan asked, would have brought that to the first screen.
- **The sniffer calls every line it refuses line 1.** The bug was written down as the first line's; a long row at 500 gives the same error, so the words name the line by its start, not its place.
- **DuckDB quotes no line where the first one is at fault.** A byte that isn't UTF-8 in the header puts its reason where the quoted line would be, and the rewritten summary dropped it, with the way on. The check's Latin-1 file had its byte in a row; the code review found it.

Results: no results note (Tycho records no measurements).

## Bugs, session A: a CSV's load and DuckDB's compaction (2026-12-25)

**Surprises:**
- **The stall is the text's, not the format's.** A CSV of long text stalled at the same place as a JSON Lines file of the same rows (chunks 80 to 83 of about 122), for the same 5 s. The CSVs loaded until now were all short columns, which DuckDB compacts every few chunks unasked.
- **The panel's "File chunks" leaves the checkpoints out.** Its slowest chunk is the `CREATE` alone, so it read 235 ms where the longest wait was 396: a checkpoint's cost is read from the queries sent, or from the row count's gaps.
- **A check failed beside the change and had nothing to do with it.** `just tycho jsonl`'s `late` in WebKit pressed a header aimed before the toolbar's row had moved the canvas down 31 px, and waited out its limit over the toolbar (1 of 3 alone, every run beside another). It now reads the place again until it holds still.

Results: no results note (Tycho records no measurements).

## M43 part A: the ledger's mutants (2026-12-25)

**Surprises:**
- **The model test never sent the shape the app sends most.** Its 3,000 sequences a run named an unfiltered view's groups one by one, where the table names them as "every group". So the figure "Scroll freely" shows after a press could have been what was already allowed, not what was left, and neither the model nor a case would have failed. A model holds only what its events can say.
- **What lived was at the ledger's edges, not in its rule.** No change to the line, a grant, or a press on an ask got past the model. The six were a file closed, a grant taken back beside another ask, a page of no groups, and a plain getter.
- **Two mutants at a time helps only while the tests are few.** The first pass took half its reckoned time in two copies of the repo; against the whole suite, which fills every core by itself, a mutant took 19 s in copies and in place alike, and the copies cost 3 minutes more.
- **A run stopped by a plain `kill` puts the source back itself.** Only one killed outright left its mutant in the module, as the run over `rows.rs` did on 2026-12-14.

Results: no results note (Tycho records no measurements); the counts are in the plan's A1 to A4.

## M43 part B: the rows' mutants (2026-12-25)

**Surprises:**
- **The model test holds the rules, not the words around them.** It runs 3,000 sequences each time, and 50 changes still lived: it checks that the rows, the log, and the controller agree, so a change that ends one step where the rule ends three, or says "couldn't keep the sort" where a going back was refused, agrees with itself and passes. Those need a case each, with the answer written in it.
- **What a getter says was held by nothing.** `making`, `sort_waits`, and `counted` are read only by the workbench, which `cargo test` doesn't run, so each could have been replaced whole.
- **Equivalent mutants point at what the machine doesn't need.** Four of the seven are in guards that can't fire: the search for a waiting entry a read again makes, the sort written back after a refusal, and `retrying`, which is always true where it's read. Kept: each says what must hold, and none costs anything.
- **The tool can't be told to skip every mutant.** `exclude_re` never matches one that deletes a struct's field (cargo-mutants 27.1.0), found only because the list was one longer than reckoned.
- **A list read during a run in place is of the mutated file.** One pattern seemed to work, and didn't: the count was one fewer because of the mutant in the module then.

Results: no results note (Tycho records no measurements); the counts are in the plan's B1 to B4.

## M43 part C: the export's mutants (2026-12-25)

**Surprises:**
- **A test named for the rule it didn't hold.** `duckdb_stopping_names_the_running_export_first` gave both exports one file name, so the notice read the same whichever came first, and turning the order round passed. A case about which of two is chosen needs two that differ in what it reads.
- **The model test throws, and checks nothing of it before the queue.** It sends a throw to an export in its save dialog or its sort's hold, but a throw ignored there leaves an export that goes on and ends well, which breaks none of its rules. What must happen at an event needs a case; a model holds what must never happen.
- **Some of what lived can't be seen from outside.** `Exports` lets go of an export as it ends, so neither how it ended nor a second end is ever read through it: those are held by a case on the machine itself.
- **Three getters have no reader in the app:** `Machine::entry`, `Machine::holds_turn`, and `Estimating::reading`, found because every change to them lived. They're held by the tests now, and could go.

Results: no results note (Tycho records no measurements); the counts are in the plan's C1 to C4.

## M43 part D: the figures' mutants (2026-12-25)

**Surprises:**
- **A constant checked only against itself.** Every case wrote what it expected in the module's own names (`STEP_START + 10 * CHUNK_FLOOR`), so the 4 MiB a whole-column step adds could have been 0 and every figure still agreed. A measured number needs one case with the number written out.
- **`figure-check` goes round the reader.** Its script reads the footer on native DuckDB and hands the crate the chunks already read, so `Layout::read`, which the app uses, was held by no native check, only by the browser's `remote`. It has a case now.
- **The tests' file was too tidy.** Its helper builds the row groups itself, back to back, so the one case that put two chunks of a group through `from_chunks` asked only for a column's figure, which is the same however they're grouped, and none read whole columns of two groups with others between them.

Results: no results note (Tycho records no measurements); the counts are in the plan's D1 to D4.

## M43 part E: the filters' mutants (2026-12-25)

**Surprises:**
- **The SQL was the best held.** The plan reckoned its survivors would need native DuckDB. Every operator's text was already compared whole, and what lived was beside it: the functions other modules or `values-check` read (`order_sql`, `without_nan`, `whole_day`), and values at a limit. Each writes text, which a case here can hold.
- **A refusal was tested by values wrong in one way only.** `2020-1-01` is refused for its month's width, so a check that needed the width and the digits both wrong still passed it. What was missing was the value wrong in the other way: `+1` is two characters and Rust reads it as a number, so only the check for digits refuses it.
- **The leap years tested were the ones divisible by four.** 1900 and 2000, the two the rest of the rule is for, were in no case, and five mutants lived there.
- **A test compared the module with itself.** Whether `0.0` and `-0.0` are one filter was asserted as `==` agreeing with `fixed_cmp`, which `==` is made of, so it held whatever either said.

Results: no results note (Tycho records no measurements); the counts are in the plan's E1 to E4.

## M43 part F: the groupings' mutants (2026-12-25)

**Surprises:**
- **What lived was beside the SQL again.** A quarter of the 138 were in the date arithmetic under a period's label, which a dozen dates held. One walk of the calendar, a day at a time and counted by its own rule (a Monday every seven, a week the first of its year by where its Monday falls), closed nearly all of it, where picked dates would have taken one a mutant.
- **The totals' answers were read by no test.** `Folded::read` and `totals_read` are called only by the workbench, which `cargo test` doesn't run: 28 changes to them lived, most to which column is which.
- **A new test had the fault it was written for.** The first case of `Folded::read` started at column 2, where `+ 2` and `* 2` are one number, so the pass run again found it. A test of places starts where the sums differ.
- **A mutant reckoned equivalent wasn't.** `compared_as` at exactly 1e38 looked like two spellings only ever compared with themselves, until a value carried as text was followed through: a claim of "changes nothing" is checked against every caller before it's written.
- **The two sessions planned were one.** The mutants' count set the plan, and what a session costs is what lived in kinds, not in number: 138 came to 13 cases.

Results: no results note (Tycho records no measurements); the counts are in the plan's F1 to F4.

## M43 part G, the link's two modules: their mutants (2026-12-25)

**Surprises:**
- **The one fault was found by guessing what would live.** Reading the mutants' list before the run, the guard against a view with every column hidden had no case where a pivot's values weren't read yet. Writing that case showed the pivot coming back with its count shown. No mutant pointed at it: a mutation run asks whether the tests hold what the code does, not whether that's right.
- **A guard elsewhere swallowed it.** `Controller::set_column` leaves the last column shown and says nothing, right for a press, so a state applied column by column lost a hidden flag with no error. The model test couldn't see it either: it holds that a state opens and what its SQL names, not that a pivot comes back as it was.
- **The fix was right in the view and missing in its log.** What a pivot is given as its values land goes to its controller; its opening's entry was written before, so `undo` brought the count back, as it had always lost a kept order. The code review found it. Following the same path to the rows' machine showed it's told nothing either: a kept pivot's filter on a spread column comes back unapplied (the plan's "Bugs"). Something given to a view late has three places to reach: its controller, its log, and its rows.
- **Reading first saved a run.** The fix moved every mutant below it, which after the first pass would have cost that pass again.
- **Little lived:** 7 of 236, 4 of them equivalent, though three cases went in before `written.rs`' first pass and closed some unseen.

Results: no results note (Tycho records no measurements); the counts are in the plan's Part G.

## A kept pivot's filter and sort on a value's column (2026-12-25)

**Surprises:**
- **The state's probe agreed with itself.** `perf/kept.ts` compared a view's state and its first eight rows across a reload, and its one pivot had neither a filter nor a sort on a value, so a view that says a filter its rows lack was never drawn there. The check's pivot has both now, and counts the groups.
- **"The rows' machine is told nothing" was written down as a reason.** It was true of a pivot typed by hand, whose opening names no value, and stayed in the comment when kept views came. A comment saying why something isn't told is a claim to read again when a second caller comes.
- **The link's match had the same gap.** An open pivot whose values aren't read holds no filter on them, so a link to the same pivot filtered would have been answered by switching to the unfiltered one. Found by reading, while trying the linked pivot.
- **The review found three things the checks couldn't.** The link's match compared whole openings, layouts and all, so a link in another layout opened a second pivot; it now compares what waits for the values alone. And a pivot that had come back unfiltered now had a build to fail, whose close took the view out of storage: a fix can put a view on a path that was already wrong for others.
- **The long model run found a fault that wasn't the new event's.** One seed in some 240,000 broke a rule of the stops, on steps with no pivot in them; the same steps fail on the code before. A copy of the last commit with the printed test pasted in tells the two apart in a minute (the plan's "Bugs").
- **A row count read right after a switch was the last view's.** The new step passed alone and failed in Chromium beside two other browsers, reading 1,008, the duplicates view's rows: a probe is the last view's until the next one's table is drawn.

Results: no results note (Tycho records no measurements).

## M43 part G, the kept views' two modules: their mutants (2026-12-26)

**Surprises:**
- **A guard asked a question with only one right answer.** The merge wrote back what a view holds of another tab's change only if that was still the version last seen. Asking when it wouldn't be found the fault: a stale write putting the view back as this tab showed it marked *that* as seen, so if the healing write then failed, the change held was never offered again. With what is seen kept to what is held, the guard has nothing left to ask, and went.
- **The model couldn't have met it.** It has two tabs, and the stale write here takes a third: the tab whose change is held never writes over it with an older copy. A failed write wasn't among its steps either, though the module promises what comes of one; it is now, and the promise is asserted at each.
- **The long model run found a fault of another machine's again.** The rows' model failed on a sort's Stop (the plan's "Bugs"), in a run made for the merge. Each block of seeds is new, so the run is worth making for a change to any of the four.
- **Reading the list first again came before the run,** and this time the run had started: the fix cost its first few minutes.
- **An older commit's copy needs a `target/` of its own.** Built into the checkout's to save a cold build, its test program was the one `cargo test` ran next in the checkout: the sources there were older than the build, so nothing was rebuilt. It showed only because the copy had a failing test pasted in.

Results: no results note (Tycho records no measurements); the counts are in the plan's Part G.

## A kept view's lost sort, and the rows' model's two rules (2026-12-26)

**Surprises:**
- **The commonest case wasn't in the bug.** It was written of a view that opens with its sort, whose refusal adds "Couldn't keep the sort". All rows is open already, so what's kept of it comes back as a going back, refused in other words by another path, and lost its sort just the same. Following each way a kept state reaches a view found it.
- **Both of the model's faults were the model's.** Each rule was written from the cases thought of then: a sort's Stop with no clear waiting under it, a press being a step or "Try again". The machine's own rules had the answer both times.
- **The shortest failing sequence wasn't the plainest.** The Stop's nine printed steps had a refusal and a failed build in them; seven steps with neither show the same thing, and those were what could be put to the owner.
- **Two wrong notices read the same.** The line added to another view's notice and the line set beside it make one text on screen. What told them apart was the button's press: "Forget it" took both, where it should take its own.
- **The old build was worth a run.** The new steps ran first on the release build from before the fix: five failed, which is what says they hold it.
- **"Until the visitor changes the view" is a state, and the first build treated it as a moment.** The loss was recorded once, in what the view was last given as, so the visitor's next try at the same sort, failing too, took it out of storage: the likeliest press after a refusal. The code review found it, with four more on the same paths (a way back that dropped the mark, a filter a correction had dropped, the switch off, a view closed in another tab). It's a small record of its own now (`written/lost.rs`), pure, so its cases are native; the first build's lived in the workbench, which `cargo test` doesn't run.
- **A rule settled lets the next one be met.** The long run stops at its first failure, so with those two gone it went on to two more, both older (the plan's "Bugs").

Results: no results note (Tycho records no measurements).

## M43 part G, what holds new code, and the close (2026-12-26)

**Surprises:**
- **A list of exceptions went stale in a day.** Nine of the 15 patterns for mutants that change nothing matched nothing after the next commit, which moved their lines, and no run says a pattern matched nothing: the mutants come back as survivors at the next whole run, weeks later, their reasons to be worked out again. The part that moves a line now mends its pattern.
- **`git diff` leaves out a new file that isn't committed,** so the run meant to hold new code would have skipped a new module and passed. `git add -N` puts it in.
- **A milestone is too large a diff.** The last six hold as many mutants as the largest modules this milestone gave a session each. The proposal was written before anyone had counted one.
- **The runs found gaps, and reading for them found the faults.** Some 240 gaps closed over the milestone, and no mutant showed the code itself wrong; both faults fixed were seen while reading what could live, before the run.

Results: no results note (Tycho records no measurements); the counts are in `docs/milestones.md`, "M43", Part G.

## M44 part A, the build made ready (2026-12-26)

**Surprises:**
- **The bug named the wrong thief.** The bar's focus was thought to go to the closing menu. A trace of every `focus()` call showed the views list taking it: the shown view's row asks for the focus once a close is drawn (`views.tsx`, `focusAsk`), about 30 to 60 ms after the press, and a bar opened inside that time lost it.
- **It was never WebKit's alone.** Chromium with its CPU slowed six times stuck in 4 of 10. WebKit was only the browser slow enough, at full speed, for a script to get in between.
- **A hand doesn't get in between:** opened with no delay, 6 of 20 stuck in WebKit; at 100, 200, 400, and 800 ms, none of 80, and none of 10 at 100 ms in the slowed Chromium. So the check waits for the row's focus, and the page is unchanged.
- **Production already holds the new build's bundles.** Version 1 runs the same DuckDB-Wasm, so the two files in R2 match this build's byte for byte.
- **The tag that "builds the deployed app" doesn't build what is deployed.** It marks version 1's last commit, a week after its last deploy, with 30 commits to the build's sources between. `wrangler`'s list of versions, with their dates, showed it; no document did.
- **A one-off met twice wasn't one.** The last whole sweep's one difference, a range request to huggingface.co failing in WebKit, was set aside when three runs of its job alone didn't meet it. This sweep met it again, and six runs alone didn't. Three at once met it every time: with the network shared, a 17 MB range outlasts the check's two seconds of quiet, so the check left its page mid-read, and WebKit says a read cut off that way failed. A failure met only in the whole run is tried again under the whole run's load.

Results: no results note (Tycho records no measurements).

## M44 part B, the deploy (2026-12-26)

**Surprises:**
- **The local Worker was kinder than production.** `wrangler dev` serves `/llms.txt` as UTF-8 and production's static assets leave the charset off, so the check that asked for it locally had always passed, and the check of production didn't ask. It asked for the first time on the day of the deploy, and that was the deploy's one fault.
- **The zone answered over plain http,** with a page whose switch couldn't have stayed on there. Every check here had asked for `https://`, so none could have met it.
- **Playwright's own profile made the page look wasteful.** Counting requests, DuckDB's 33 MB wasm was fetched again at every reload. With a profile on disk it's fetched once: a private one keeps its cache in memory, which that file seems too large for. What a cache does is read with a profile on disk.
- **The page's policy refuses a check's text too.** `waitForFunction` given a string is an `eval`, which the page doesn't allow; given a function it works.

Results: no results note (Tycho records no measurements); the request counts are in `docs/milestones.md`, B4.

## M44 part C, the owner's checks against production (2026-12-26)

**Surprises:**
- **`localhost` was taken because every browser holds it trustworthy, and Safari doesn't.** The rule was read, never run: from an `https:` page Safari blocks it as insecure content. The local checks couldn't meet it, since their own page is on `http:`, and there it loads in all three.
- **A permission nobody answers reads as a slow host.** Chrome and Firefox ask before a public page reaches this computer, and the page isn't told that they're asking: after 20 s Tycho said the host may be slow or down.
- **A cache was read with the tools' "Disable Caches" on,** and 9.74 MB looked like Safari keeping nothing. The wasm's own row, with it off, said "(disk)".
- **A long link failed in a notes app, not in the mail.** Mail carried 7,997 characters whole, and Apple's Notes crashed at 3,997.

Results: no results note (Tycho records no measurements).

## M44 part D, the close (2026-12-26)

**Surprises:**
- **Another app's script read version 1's data in production.** The observatory's `data-read` compared its own file with Tycho's `/data/asteroids.parquet`, and nothing of Tycho's named it. It had been broken since the deploy; only a search of the whole repo for the file's name showed it.
- **Deleting 1.6 GB saves nothing.** The bucket was well inside R2's free storage. The files went because nothing reads them.
- **A pause switch guards what it was built for and little else.** Once the sample was a static asset, what a switch could stop had shrunk to one read for browsers without brotli, and each request it refused would still have been billed.

Results: no results note (Tycho records no measurements).

## A sort asked twice, and the rows' model run long (2026-12-26)

**Surprises:**
- **The rule was decided, written in the module's header, and gone from the code.** It was built on 2026-12-05 for the one way to meet it then, a sort typed over an arrow's, and went with the arrow's own path on 2026-12-22. The header went on saying it, and no named case held it.
- **The fix as written down covered one of four.** Ending every step that set the sort leaves a going back, a view's opening, and a step that carried it, each found by writing the same sequence with a different first step, before any seed.
- **The second fault was the model's.** The app's table drops its sort as DuckDB stops (`table::lose`); the model's fake table kept it.
- **The model found a fault in the fix that 200,000 seeds before it hadn't.** A Stop, not only a failure, falls back to a refused sort, and the copy it stopped was never given up. A block of seeds passing is no reason to skip the next one.
- **The code review found what the model couldn't see.** An action's failure took back a filter a later step had added again itself: every invariant held, since the log, the controller, and the table all agreed on the wrong rows. The model holds it now (a refused sort never undoes what a step that outlives it did to the filters), and that rule found one more within 60,000 seeds, older: a filter stopped came back when a sort after it was refused.
- **Another older one came with the longer run:** a counted step, gone back to while its view was made again, lost its count when the view couldn't be.
- **The diff's 47 mutants found one gap:** 42 caught, 3 that don't compile, and two that lived or timed out over one missing case (what a refused sort's step cleared comes back for the steps after it), both caught since. Six of the skips in `.cargo/mutants.toml` name a line of `rows.rs` and had moved with it.
- **A worktree sharing the repo's `target/` replaced the test binary under a run of it.** Shards still to start ran the other commit's code or nothing. A long run of a built binary runs a copy of it.

Results: no results note (Tycho records no measurements).

## Three open questions: a view's place, a silent task, a held edge (2026-12-26)

**Surprises:**
- **The table can't be scrolled to a row without selecting it or replacing its rows.** `jump_to` marks and selects; `replace_rows` at a row doesn't, but clears a range of rows, so a place is given back in that order, the selection last. A native test found it the other way round.
- **The question's own two answers were both worse than a third.** It asked whether the table ends the drag or Tycho waits for it; the drag's state names its column by index, which new columns seldom change, so it could simply go on.
- **The measurement a question waited for had been made.** "A line measured against long commits" was open since 2026-12-04, and the Engine tab's 60 s was set from the longest builds the day after.
- **"Has a line of its own" isn't "its bytes move".** The code review found an export writing in memory keeping its first line for good while DuckDB hung. What tells them apart is when the line last changed.
- **A drag carried on has two starts.** The review again: the width at the press and the pinned columns' limit both belong to the layout the press was made on, so an edge held still jumped back at its first pixel, and a release could unpin a neighbor.
- **The diff's 62 mutants found two gaps:** 54 caught, 6 that don't compile, and two boundaries, one given a test and one written out of the code (the table asked where it stands, not whether the place is past the top).

Results: no results note (Tycho records no measurements).

## Two open questions: the shown view's place, and the memory budget's wait (2026-12-26)

**Surprises:**
- **What the order was first asked for argued against itself.** The shown view was to go first so that a parked view could build its sort's copy ahead of time; but a copy once started can't be interrupted, so it would have held up the very view the order protects.
- **The next DuckDB-Wasm answers the memory question differently before it is asked.** Its builds on DuckDB 2.0 write what doesn't fit to a buffer outside the wasm heap, found by reading the package and upstream's log, with nothing run.
- **The order also decides who is refused.** `perf/sorts.ts` piles up sorts until memory is full, and its next step took the last view as one refused a copy; that view is the shown one, now built first, so the step's room for one copy was room for two.
- **The code review found the order broken in two ways the checks had passed.** The shown view's filter, asked after its own export, ran ahead of it and changed what the file held, and the native test had that order written down as right. And a sort is held half a second before the queue knows of it, so another view's build slipped in between a filter's index and the copy it leads to.

Results: no results note (Tycho records no measurements).

## The DuckDB upgrade, part A: right on both versions (duckdb M2, 2026-12-27)

**Surprises:**
- **Two versions of native DuckDB don't share a process.** The first comparison of 1.4.5 with 2.0.1 agreed on everything, because both sides were 1.4.5: whichever library loads first serves both packages. Each version now runs in a process of its own and prints the version it is before anything it says is believed.
- **A restart in the middle of a correction's recovery forgot the correction.** Written out cell by cell for the new press, the machine showed an older fault: "Restart DuckDB" or Retry, while a CSV being read again was recovered, dropped how it was being read, so the file would have closed as "changed since it was opened".
- **An event the generator draws can still never land.** It sent a silent start 446 times and its late answer not once, and only the tally that fails on an event never sent said so.
- **The long run failed on what the short one had passed.** 100,000 seeds found "Try again" sending nothing after a sort's Stop while the view's own task still makes its rows. The code was right (the rows are built once the task has made them, now a case of its own) and the model's rule was too narrow; the committed code failed on the same ten events, which is how we knew it wasn't this part's.
- **The code review found the press losing what it promised to keep.** A file chosen meanwhile was "held through Retry" in the words, the header, and a check, and none asked what a start that then fails does: it closed the file. The check for it failed in three browsers before the fix.
- **A signal read off a side effect needs its other cases named.** The wasm's arrival was read from the worker's timeline, which a browser may leave a cached file out of. Chromium and Firefox did list it, Playwright's WebKit keeps nothing that large to try, so DuckDB's own opening is heard as well.
- **Mutants that lived pointed at code that needn't exist.** Two were over a flag, "DuckDB is open", that the review's fix for the wasm's arrival had made say nothing new; it was also the whole of another of the review's faults. It was taken out, not tested.
- **An edit above a skip pattern's line turns it off in silence.** `group.rs` grew three lines, and both its patterns in `.cargo/mutants.toml` matched nothing until `--list` was compared with and without them.
- **A pipe hides a failed run.** `cargo mutants … | tail` ended with 0 having tested nothing (its output folder's parent was missing). A long run's result is read from what it wrote, never from its exit code through a pipe.
- **A wait for a line can end on the line from before the press.** Firefox drew the new one a frame later, so the wait for the second silence ended on the first one's words. The check waits for "Starting DuckDB again…" between them.

Results: no results note (Tycho records no measurements).

## The DuckDB upgrade, part C: Tycho working on it (duckdb M2, 2026-12-27)

**Surprises:**
- **The words held; the types moved.** We expected DuckDB's refusals to change and they're the same letter for letter. What its sniffers call a column changed four ways, with no error: a whole number past 64 bits, a time with an offset, a key with no value, an unnamed struct.
- **The native check passed what the page then failed.** `jsonl-check` had every sniffed type and no file with an empty key, which 2.0's sniff refuses as "not records", so Tycho told a visitor their lines weren't objects. The browser's check had the file. It's a native case now too.
- **A faster DuckDB broke a check, not the app.** `interplay` saw a table with no rows after a Stop, twice, on a quiet machine too. The rows were whole at the press; the blank frame was the other filter landing 230 ms later, inside a wait of the check's own. Timing each frame against the press told them apart; the first explanation, written from the check's words, was wrong.
- **A run that exits 0 may not have run the part you need.** `policy` passed without once holding DuckDB's wasm: the runs that hold it are `offline`'s, only when named.
- **A search for what changed names finds only the names you know.** The sniffers' new types were looked for in what a CSV and a JSON file give. The code review asked what a Parquet file gives, and found two more, `GEOMETRY` and `VARIANT`: a shape's cell drew bytes that its own filter, on DuckDB's text, matched to nothing.
- **A cast put right the type and hid a narrower function.** Part A's `CAST(date_trunc(…) AS DATE)` gave every version one type and text, on every date we tried. None was past the year 294247, where 2.0's `date_trunc` fails and the whole grouping with it.
- **The place that hears everything was already there.** A refused read had to be heard from some twenty places that send a query; the read counter in DuckDB's worker already wrapped every read of the file, and starts over with each name.
- **Tables take less than on 1.32.0, not the same.** The last chunk of a CSV, and a whole file of one chunk, used to stay uncompressed; with the threshold low they don't.

Results: no results note (Tycho records no measurements).

## The DuckDB upgrade, part D, first session: measured again (duckdb M2, 2026-12-27)

**Surprises:**
- **The setting that compressed the tables also slowed the load.** Part C read what the tables held and not how long the load took. A checkpoint threshold of 1 KB checkpointed at every chunk beside the load's own, and a 1 GB JSON Lines file took half as long again.
- **A median's cost moved from its groups to its rows.** `peaks` failed on one grouping with a median, and an average beside it cost what it always had. The estimate had never asked how many medians there were.
- **A figure that holds in one run can fail in the next.** DuckDB 2.0 decides how far to read across a gap from how fast the host answered, so the same pivot fetched 456 MB or 2.1 GB. Only repeated runs showed it, and only a setting ended it.
- **It wasn't the format, it was being second.** The one failing check was the JSON Lines export, after the CSV one. Turned round, the CSV failed. The live site on the old DuckDB fetches a whole file twice on its second export too: the check only ever exported rows far apart, whose figure had room to hide it.
- **The setting that made remote reads exact made local ones slower.** Prefetching off gave the old version's bytes to the byte, and a pivot over a file on the device took a third longer. Tried on remote files alone, it would have gone in.
- **The code review found what a flag set at the answer misses.** The second export's figure waited for the first one's `COPY` to answer: an export queued behind it was asked at half its figure and would have been asked again, and a canceled one's late answer would have marked the next file. Set as the `COPY` is sent, both go.
- **A fix brought back a fault it had hidden.** With tables compressed at every commit, a load's memory was what it would keep; without, a CSV near the budget could be stopped for tables a checkpoint would shrink.
- **A bench can outlive what it measured.** Two of `read-options`' passes timed ways to keep leading zeros, and stopped working once the app had one: nothing runs them between bumps, so nothing said so.

- **Each review of the fixes found faults in the fixes.** The second found eleven things in the first's six fixes, the third four in the second's, two of them worse than what they fixed: a copy that could end the app, a row that couldn't be read. The third is what the long runs waited for.
- **A failure seen once under load was a hang.** `later` failed once in WebKit, then passed three times alone and eight under load. Repeated by itself beside a heavy run, one step of it hung 2 times in 62, and a log of what the host heard, with one `SELECT 1`, told whose it was in a minute.
- **A rerun's exit codes were the clock's.** `echo "$(date) exit $?"` prints the exit of `date`. Three failed runs read as passing, and only their logs said otherwise.

Results: no results note (Tycho records no measurements).

## A read WebKit never answers (a session between milestones, 2026-12-28)

**Surprises:**
- **The hang needed neither DuckDB nor Tycho.** 2 rounds in 62 through the app; a bare worker reading in a loop from a host that cuts hung 7 times in a few minutes, and answered every question about the cure in under a minute each.
- **One property counts two things.** A synchronous request's `timeout` is the whole read's in Chromium and Firefox and the silence's in WebKit, the one browser that needed it. Set everywhere, it would have cut slow, honest reads.
- **The checks written for the review's findings found two more faults.** DuckDB reads on after a failed read, so a limit alone held the worker two or three times over; and a file it can't size is "No files found", which nothing took for a refused read, in any browser.
- **The second review's finding was in every browser, and older.** Asking whether a step could be asked again after a silence, the check failed in Chromium and Firefox too: any step's cut read spoiled the file for that step until a page failed. Nothing had ever pressed the same step twice over a cut.
- **"For good" was too strong.** One held read let go by itself after 80 s, on the build without the fix.

Results: no results note (Tycho records no measurements).

## DuckDB's memory, part A: measured (M45, 2026-12-28)

**Surprises:**
- **The limit we kept to was for a fault that's gone, and the real one was beside it.** No row is lost past 2 GiB in any browser. A checkpoint with no room left ends its database, every table in it.
- **"Show all rows" was planned as a question of memory and came back one of time.** The index that took 1,685 MiB on the old DuckDB takes 653. What was left was in no check: a selection's sum aggregates the whole grouping again, 7 s for 1,000 rows.
- **A cap isn't what the buffers stop at, nor a limit what the heap does.** At a 2,048 MiB cap the buffers reached 2,272, and at DuckDB's own limit of 3,174 its heap reached 4,085: together past the 6 GiB line. The case that showed it was one the first tables had left out.
- **The benchmark's own file flattered it.** Pages of a sort kept as row numbers looked fast on 42 M rows that are one catalog 27 times over. An order that follows nothing in the file took 7 s a page, not 0.3.
- **A busy machine showed as a difference between two ways.** One took 43 s where its twin took 33; run again, both took 33.
- **The one build the spill costs is one Tycho refuses already.** Measured below the app, five medians finished without the spill and failed with it, and it was told to the owner as a loss. The cross-check asked what admission makes of them.
- **The review found the script would have passed on a broken engine.** After a refusal nothing asked whether DuckDB still answered, which is one of the four things the part was judged by.

Results: no results note (Tycho records no measurements); the tables are in [the note](../../../docs/research/tycho-memory.md).

## DuckDB's memory, part B: decided (M45, 2026-12-29)

**Surprises:**
- **The best way wasn't among the three measured.** Part A timed three ways for a grouped view to find its rows. Reading why a selection's sum was slow showed a fourth: the view had stored its own row numbers all along. It took no time and no table.
- **One limit did two jobs.** Reading what the budget stops, to write its form, showed that a file stopped by it could be given no filter, and was told to close a view it might not have.
- **DuckDB had changed the words a guard listens for.** Trying whether an ended database could be put back printed "IO Error" where the load's guard looks for "FATAL Error". The upgrade's checks never ran a load out of memory at its last checkpoint, and the guard's tests hold the old words.
- **A comment said the lock refuses `ATTACH`, and it doesn't.** Not for a database in memory. The simplest way back had been ruled out by a line nobody had tried on 2.0.1.
- **A form's fact was wrong, and the owner picked on it.** It said a CSV is read again after a restart. One that stopped partway is closed, by a rule of the owner's own, and a file at its limit is just the one that runs out of room. The cross-check found it by reading the new decision against the old one; asked again, the answer changed.

Results: no results note (Tycho records no measurements); the tables are in [the note](../../../docs/research/tycho-memory.md), "Read for the decisions".

## DuckDB's memory, part C: the limits, built (M45, begun 2026-12-29)

**Surprises:**
- **One guard was hiding another's silence.** A build's own look at the budget sat behind admission, so an admission that couldn't read DuckDB's memory could let the build through. With the budget gone it had to learn to refuse.
- **What's spilled looked like a query at work.** The test for reads still under way was the memory counted less the tables. Once kept tables could lie in the buffers, the same subtraction would have called every one of them a running query.
- **A database that ends in the middle of a load is heard one statement later.** Its checkpoint's error is dropped there on purpose, since most are only "other write transactions active". The next `CREATE` says it, or the last checkpoint does, and the load's one note for a stop promised the rows before it. It has another now, for rows that are gone.
- **The review found the same promise in the other format.** A JSON Lines reader words DuckDB's error as a finished note before the load knows its rows are gone, so for any cause but memory it said they were shown and then that none were kept. The test had driven the load with a reader that words nothing.
- **WebKit gives a new profile an old origin's files.** The check that a spill leaves the origin's storage empty failed in WebKit over files of runs long past, and in all three over the app's own empty folder. It compares before and after now.
- **The first grouping meant to spill didn't.** 1.6 million names fit in 384 MiB, and with a median beside them filled the whole cap. The check runs at 128.

Results: no results note (Tycho records no measurements); what was read first is in [the note](../../../docs/research/tycho-memory.md), "Read before the limits were built".

### The second session: a database that ends is put back (2026-12-29)

**Surprises:**
- **The owner's words named a thing the app doesn't have.** "Storing Grouping 1" was a design board's title; the view is called "by country", and the first run through the page said "ran out of memory storing by country". The words had passed their native test, which was given the board's name too.
- **One end is heard several times.** The build's checkpoint, the next admission's, and a dropped table's each find the same database ended, some after it was replaced. A count of the databases, read before each build is sent, says which one a late word is about.
- **A drop is a way to name what's gone.** A build given up drops its table as its answer is heard, and the end was heard first: the `DROP` went out after the `DETACH`. Harmless to DuckDB, and found by reading the diff. Writing its scenario showed more: a grouping stopped right then took its future with it, and no one heard the database had ended until the next build.
- **Putting back could loop on an empty database.** With no memory left, one with nothing in it ends at its first checkpoint too. The model test asked for the rule: nothing let in since the last time means it isn't tried again.
- **The words passed every check cut in half.** The haze's text was read from the page whole, "…storing the grouping by country"; a picture showed "storing the gr…", with "Reading groups…" still over it. An alert's label wraps now, and the check asks whether anything drawn is cut.
- **A failure is easier to land for real than to imitate.** Filling the database under a lowered limit takes 2 to 5 s and gives DuckDB's own error and the state after it, where a made-up answer would have left a database that still worked.
- **Six heavy pages at once timed out where one passes.** At a load of 46, Firefox missed its first minute and the check looked broken. One process a browser, on the release build, is the most this machine reads right.

- **The code review found what the scenarios stopped short of.** `unkept` pressed "Restart DuckDB" over a sort, which comes back; a grouping there was lost for good, its task refused and called failed. Two more were a notice that stays: "can't keep what a view builds" held back a remote file's question for as long as it was up.

Results: no results note; `just tycho recovery`'s `ended` to `behind` are the evidence.

### The third session: the long checks (2026-12-29)

**Surprises:**
- **A limit lifted lets the next one be met.** A long text's distinct count had a comment saying its totals couldn't be measured, since the grouping before them always ran out of memory. With the spill on it doesn't, and the totals took 1,100 MiB more than their reserve. They spill, and are right.
- **The file made to be stopped wasn't.** The 4 GB JSON Lines file stopped at the old budget and is read whole under the new one. It takes a gigabyte more to meet the limit.
- **Two of the failures were the checks' own.** One held a view to a copy of its own where it rightly read another's; one waited on a filter that had already landed. Each looked like the app losing rows or a copy until the build's log was read beside the frames.
- **A check can pass having checked nothing.** The first run at the load's limit reported its grouping right with no page read beside it, and the next made no grouping at all. It fails on both now.
- **A mutant that times out may be a test's fault.** Three in the export's machine only made its model test spin; the direct tests catch them in seconds.

Results: no results note; the figures are in [the note](../../../docs/research/tycho-memory.md), "Read again at the figures as built".

## DuckDB's memory, part D: "Show all rows" (M45, 2026-12-29)

**Surprises:**
- **The reserve's reason was half gone.** The decision said it goes once `peaks` agrees, and `peaks` agreed for the rows and not for the groups: an index of 4.7 M rows over 1.57 M groups took 120 MiB where 90 would have been left. A fixed figure stays, and what measured the rows' width for it, a read before every such sort and export, went with the rest.
- **Speeding up the slow stage alone would have hidden half the wait.** The spec named a profile's exact stage. The sample before it reads the same condition, so the first bars would have come as late as ever.
- **No browser check had ever summed, profiled, or searched a "Show all rows" view.** Each was checked under a plain filter, whose condition is cheap, so the slow one went unseen.
- **The faster read answered for the wrong rows, and only the review saw it.** An index is the rows' on screen; a question is of the filters just asked. An assistant's `clear` and `distinct` in one action, the form Tycho's own instructions teach, counted the filtered rows and said so as exact: 1,869 owners over 27,626 rows where the truth was 1,914 over 64,517. The condition had never cared which index was built.
- **A test had written a fault down as the rule.** A profile's read that fails over an index gone since stayed failed, and the new test asserted it. The case had been seen while the diff was read, and called too narrow.
- **The way that needed least code was as fast as the best.** A semi join was timed first; the filter's own `CASE` with the index's numbers in it costs the same, and every reader already took one.

Results: no results note (Tycho records no measurements); the tables are in [the note](../../../docs/research/tycho-memory.md), "'Show all rows' by the view's index, as built".

## Excel files, part A: tried (M46)

### The first session: the reading, and what loads it (2026-12-30)

**Surprises:**
- **An amount in Swiss francs read as the time 12:00:00.** DuckDB's extension takes any format with an `h` in it for a time, and `CHF` has one. No case written ahead asked for it: it came from reading the extension's source, after the workbooks were built. The source is worth reading before the cases are.
- **Reading a sheet as text and typing it after can't work here,** which was the plan's question. As text, a date is its serial number, so a CSV's way of reading (keep the text, then decide) has nothing left to decide from.
- **Files nobody here made found the one fault in our own code.** Both the reader and its cases had the same author, and every case passed; the first of the public files held a time as ISO text, which was being called a date.
- **Real programs' files found what 32 careful cases hadn't, in three files each.** Numbers keeps 8:30 as day 1 and 8:30, and drops a failed formula's error; Google keeps the error as text.
- **An extension that never answers hangs the start for good,** and JSON's and Parquet's are asked for the same way today (only Excel's was tried): DuckDB waits on a blocking request with no limit. "Retry" is offered after 20 s of it, and asks the same question again.
- **Fetching the extensions ahead beats today's start with one more extension in it,** where the browser's cache answers the worker. WebKit's doesn't.
- **A 3 KB workbook takes DuckDB 150 ms to describe in Chromium, 6 in Firefox, and 360 in WebKit.** The bench looked broken for ten minutes before the bind was timed by itself.

### The second session: a view written, and a full sheet (2026-12-30)

**Surprises:**
- **One control character in a text, and Excel opens the workbook empty.** DuckDB's extension writes it unescaped, and nothing fails as it is written.
- **A check that read the file's XML passed what Excel changes.** The spaces at a text's ends were there in the XML, and Excel drops them unless the file asks it not to. It was found by reading Excel's own cells; the bench's reader now drops them too.
- **Google Sheets refused a workbook that Excel, LibreOffice, and Numbers opened,** the Rust writer's, whose zip was in the form for files past 4 GiB "to be safe". The same workbook without it opened. Every program a visitor might use has to be tried: three of four said the file was fine.
- **The review found four values our own writer had wrong or left unsaid,** all at an edge the hand-written list hadn't reached: a type's last value (`24:00:00`, the end of 9999), and a number that is long only in zeros. An edge of DuckDB's type and an edge of the sheet's are two lists, and only the second had been written.
- **The full sheet, feared at 16 s and more, reads in 8 to 10.** The estimate had the second pass in it, which can wait until the rows are shown.
- **The writer's library had just what a browser needs:** a streaming mode, rows in and zipped bytes out, so its memory stays at 12 MiB for any sheet.

Results: no results note (Tycho records no measurements); the tables are in [the note](../../../docs/research/tycho-excel.md).

## Excel files, part B: decided (M46, 2026-12-30)

**Surprises:**
- **A form said what a CSV does today, and it was wrong.** "Read as numbers empties the cells that aren't" read as fact; a CSV's column goes back to text at the first stray. It was caught by grepping the decisions after the answer, and the form asked again. What a form says of the build is checked before it's asked.
- **DuckDB's Excel reader is right when it isn't asked to guess.** As raw text it gives each cell's stored number, and with each column's kind known the dates come out right in SQL. That was no use to Tycho, which has to know the kinds first, and the owner took a simpler way for the copied SQL: the one a Parquet file gets.
- **A promise already on the page broke by a decision about bytes.** "Files from your device no longer need the network" stops being true the day a part is fetched on first use. No form had it; it came from reading the trust section's words for Part D.
- **"All rows" isn't all the rows.** It takes filters and hidden columns like any view, so a step that needs the whole sheet names "New view of all rows".
- **"Each sheet remembers its views" was one line to decide and four places in the store that forbid it.** A view missing from the open list is written as closed, so the first switch would have deleted every other sheet's kept views. The fresh session found it by reading the code against the decision, which the session that wrote it hadn't.

## Excel files, part C: the open as one machine (M46)

### The first session: the machine and its model (2026-12-30)

**Surprises:**
- **The plan's first state wasn't one.** "Sniffing" was drawn between Idle and Held, but the open file is still there and still used while a drop is sniffed. As a second slot beside the page's file it took in the address's probe too, and the step a workbook needs.
- **The rule that a stalled host refuses every open has a gap, and it is before the deadline, not after.** The model's drain wouldn't end: a read given up early takes its deadline with it, while DuckDB's worker stays held. No case would have asked, since each half is right.
- **Two of today's branches can't be reached.** An address refused over an open file because the worker is held, and its words changed when it lets go: a stall always closes the file first. The model says so on every sequence, so they aren't carried over.
- **The model answered a stop too promptly to meet what follows one.** Its DuckDB failed everything it was asked in the same breath as it stopped, so nothing could happen in between, and a name was dropped on an engine that was gone; the code review found it by reading. With the failed answers left waiting like any other, the model meets it in 627 seeds. A fake that answers at once hides every fault that lives in the wait.

### The second session: the workbench on it (2026-12-30)

**Surprises:**
- **Carrying out one effect can bring the next event.** Closing the old file asks things of DuckDB, and one of those answers may be the first word that it stopped, heard with the new file's registration still to be sent. The effects wait in one queue and the events don't, so what a new event asks for comes after what was already asked, the give-up included.
- **Writing the holder trimmed the machine.** One effect had nothing left to carry out and another a number nobody read, which neither the cases nor the model could say: both only check what comes out, not whether anyone needs it.

## Excel files, part D: the reading (M46)

### The first session: the module and the load (2026-12-30)

**Surprises:**
- **DuckDB's stop closed every workbook, in words that blamed the file.** "types.xlsx has changed since it was opened": the recovery compares the columns before with those a read starts with, and a sheet's types are unknown until its first rows are in. No native test had it, since the recovery's machine is fed the answer; the page's check had it on its first run.
- **Every sheet read whole was called damaged.** `calamine`'s cell reader, asked once more after its last cell, reads on and answers an error. The tests passed, because each row was right; they now hold how the read ended too.
- **A check that skipped a cell the table hadn't drawn passed with a quarter of them unread.** Its count of cells, put in as an afterthought, was the only thing that said so. A cell not drawn is a miss now, and the window is wide enough for them all.
- **Waiting for DuckDB can wait for itself.** One row larger than the room allowed left the module waiting for DuckDB, and DuckDB for the rest of the row. The load says when it is the one waiting.
- **A zip that lies about its strings is stopped by nothing the zip says.** The size in its directory is checked first, and what holds after it is the module's own most memory.
- **The review's ten were mostly formats no test workbook has.** Ours were written by one hand and saved by three programs, all of them in English: none had a date whose format is a bare number, as Japanese Excel writes one, or a main part by another name. And one limit was taken from its name: DuckDB's longest line is 2,000,000 bytes, not 2 MiB.
- **A mutant can fill the laptop's memory.** `cargo mutants` limits time alone, and a loop made endless fills a list for its whole 20 seconds, three at once. The tests end themselves at 1 GiB now. On a laptop already short, what stops a run is its first build: each go after a stop builds the crate whole again before it tests anything, so eleven of twelve goes tested nothing.
- **The mutants' gaps were in what a load does beside its rows.** The rows were held to 69,164 cells by hand, and nothing asked how long a chunk took, when the tables are checkpointed, what a load dropped midway gives back, or whether a kind seen in two pieces is still that kind. A check of the answer says nothing of the way there.

### The second session: the words, the sheets, and the corrections (2026-12-31)

**Surprises:**
- **The corrections needed no path of their own.** A sheet's header row and its columns as text, numbers, or dates went into the CSV's own type, and the view state, the log's step, `undo`, the read again, Stop, and "Read the whole file" all worked the first time they were pressed. The work was in what a CSV has no word for: a sheet's name, and a row's number.
- **Counting each cell as what it is, whatever it is read as, made "before the press" free.** The module counts kinds once; what a reading would empty is a subtraction, so the editor's hint, the plan's refusal, the facts, and the read's own entry are one figure said four times.
- **A small sheet knows its whole before it is shown.** The load scans ahead for the next chunk's end while DuckDB reads the first, so the totals were in at the open and the notice of formulas with no result was said twice, once as it opened and once as it ended.
- **The file closing cleared the log a switch was meant to carry.** Whether an open is of the same workbook wasn't known where the file is closed; the machine's job, already the new one as its effects are carried out, says so.
- **A step that opens a sheet answers twice, and a check typed between the two.** The bar says the sheet is opening, then that it opened; a command sent after the first answer ran on the sheet still shown, and its own answer was written over. By hand everything worked: the check waits for the sheet to be shown now.
- **Writing the expected words by hand found three things the build said wrongly or not at all.** A formula's empty text was counted as no result in four workbooks, where the trial had it in one (the file says which it is: `t="str"`, with or without a value, so Numbers' is told apart too, and the limit is gone). A column of times, of lengths, or of true and false with one stray turned to text with nothing said. And the two-row header the rule is known to miss came out as two columns "not all of one kind", which is the truth of what was read, and where a visitor can mend it.
- **The Connections line broke every page until both halves were in.** The crate reads the page's counts whole, refusing a missing key, so the section's new field failed each hand-in on the page that didn't send it yet: the fixture test holds the types to each other, not the order they are built in.

- **The review's nine were nearly all about time: what happens between the ask and the show.** A sheet left before it was read, a switch held through DuckDB's stop, the file closed while a sheet was asked, a refusal that arrives after the bar said "opening". The scenarios drove each step to its end before the next; none pressed twice in a row. And the page told "another file" by the log's first entry, which a log that goes on no longer changes.

Results: no results note (Tycho records no measurements); the full sheet's seconds with the second pass are in `docs/DECISIONS.md`, "Scope", 2026-12-31.

### The third session: kept, linked, and every path (2026-12-31)

**Surprises:**
- **The sheets set aside and the kept views were one thing held twice.** The second session had built a holder of its own for a sheet's views, and the store needed the same views to keep them. Once the store's tab held every sheet's, that holder was left with two fields, and the pivot's lost filter, a known limit, came back with no code for it.
- **The model found at 20,000 seeds what it doesn't meet in 3,000.** Another tab closes the view a sheet is about to show in front, while its rows are still read: nothing holds it, so it goes, and this tab was left with a front that was no view of its own. Every case written by hand had that view changed, and none closed.
- **A kept choice can refuse next month's file.** The header's row was checked at the press, where a refusal is right. Carried by a kept view or a link, the same refusal would have kept a file from opening at all.
- **The review's four were one thing held in two places, and a wait nobody had drawn.** How a sheet is read was kept by the tab and by the sheet left, so the two could disagree: after another tab's change, after a link, after a header found again. It is the tab's alone now. And a header's row that only comes along had been let go where a workbook is chosen, never where its sheet is pressed: the same rule, at the second of its two doors.
- **A build that failed was reported as done.** The command's last step printed the log's end, so its success was the printing's. The log itself said otherwise.

Results: no results note (Tycho records no measurements).

## Excel files, part E: the export (M46)

### The first session: the writer in the export's machine (2026-12-31)

**Surprises:**
- **The engine's loop already had the seam a stream needs.** DuckDB-Wasm answers a fetch with null when no batch is ready, and the engine asks again at once. So a plugin that hands a batch to another worker and answers null in its place streams a query through the page with no change to the engine's core. The plan had allowed for one.
- **Faster, and what it would have cost was somewhere else.** The batches won on every figure asked for. What nobody had asked was who waits while they're read: a stream reads its tables for a minute where the CSV's `COPY` took four seconds, and a view closed meanwhile would have held back every page of the table until the workbook was done, by the lanes' own rule. Found by reading that rule against the longer query, not by any figure.
- **A crate built for speed made a library decided for its size a third larger.** The trial's writer was built for size, the app's module for speed since it only read. Together they came to 462 KiB for the 329 decided, and nothing failed: the module has no gate. The build's printed size was the only sign.
- **The export check had been waiting, not working.** One scenario took 352 s. Two helpers waited on things already gone: the command bar's text after the bar closed (Playwright waits 30 s for it), and a menu's Escape sent before the menu had focus. The new scenario runs in 26 s. A check that prints only at its end hides where it waits; this one prints as it goes now.
- **What a dropped future leaves running is whatever had not answered yet.** Every writer Rust held was ended with its holder; the one still opening had no holder. The reading's open had met the same thing a part earlier and had a guard for it, in its own module, where the writer's author didn't look. It is one guard for both now (`sources::GiveUp::on_drop`). Fixed delays never caught it in a browser; sending the next command as the worker starts did, each time.
- **Totals hid a swap.** Two days counted under each other's names left every sum right, and only a mutant showed it. Where two counts trade, each needs a value alone.
- **A time read back from a sheet is off by a microsecond at most, and that is the cell's.** A day's number as a double has 0.6 µs between two values today. The first comparison to the microsecond failed on a value that was right.

Results: no results note (Tycho records no measurements); the batches' figures beside the CSV's are in `docs/DECISIONS.md`, "Scope", 2026-12-31.

### The second session: its limits held (2027-01-01)

**Surprises:**
- **The largest cost was in nobody's count.** The question was DuckDB's peak. Beside it, the tab had grown by 883 MiB: DuckDB reads long texts seven times sooner than they're written, and the line between the two was 32 batches whatever their size. A limit in a count of things is no limit where the things have no size of their own.
- **Two wrong explanations fitted the first figures.** A 10 MiB buffer that counted no text, then a dozen batches held: each matched the two or three files it was made from. Files read from tables held nothing with batches twice as large, and that had been in the first table all along. What settled it was asking the footers of all seventeen files at once: what is held is the file's own pages.
- **The writer of a file decides what reading it holds.** The same million rows by 201 columns held 1,629 MiB as DuckDB wrote them and 51 as pyarrow did. Every test file here is DuckDB's, so a rule written from them alone would have refused the files most visitors have.
- **The review asked about a filter, and the estimate had none in it.** It counted pages by the rows in view. A filter leaves fewer rows and the same pages.
- **A question held for one step was answered for one kind of step alone.** A sheet asked for under an export went with its question, its command still saying "Opening…". It had been so since the sheets were built: the check asked "Stop it?" of corrections and files, and never of a sheet.

Results: no results note (Tycho records no measurements); the figures are in `docs/DECISIONS.md`, "Scope", 2027-01-01.

## Excel files, part F: the check and the close (M46)

**Surprises:**
- **The round trip's own workbook showed what no export scenario had.** Every workbook the exports were checked on had its header in row 1. One with a title over it opens with a notice that has a button, and an export's end never replaces a notice with a button, so the save went unsaid in the notice. The code review read it from the code; the trip's workbook, made with a title because real ones have one, met it on the next run. A button had stood for "this waits for you", and here it doesn't.
- **The rows' model held too much in five places, and each looked like a fault of the app.** Random blocks of 100,000 seeds kept stopping: since the views' database can end and be put back, and with more seeds than before, rare orders of events reach comparisons the model shouldn't make (a stop takes a grouping's table, a failure leaves it). Each was settled by the rule in `rows.rs`' header or a case already written, never by the failure alone. Two more are left unsettled, in `PLAN.md`, "Bugs": 2 of the last 8 blocks stopped at one.
- **A review's finding can be wrong with its example spelled out.** One named a command, its answer, and the fix; the command did the right thing already. One line of test settled it, sooner than an argument would have.

Results: no results note (Tycho records no measurements).

## The mutants' cost, cut (2026-12-31)

**Surprises:**
- **The plan's first idea shrank the wrong thing.** A crate for the pure modules would have made each rebuild smaller. The logs of earlier runs showed two other costs: each mutant built the crate twice (once as a library that no test runs), and starting a program macOS had never seen took longer than its tests. A smaller crate removes neither; one build removes both.
- **The first count was too good to trust** (222 mutants in 37 s). What settled it was the skip list: the 21 mutants it named in that file, all in code built for the wasm alone, were reported as reached by no test, as they should be.
- **A tool that judges tests needs a test for each of its own answers.** The trial reported every mutant of a `const fn` as "doesn't compile", when it was the switch that didn't, and nothing in the two trials' 2,700 mutants showed the mistake. A crate of ten functions, each mutant's fate written by hand, showed it on its first run.
- **The same mutant can mean different things in two tools.** `cargo mutants` edits the text, so `a && b && c` becomes `a || b && c`, which is `a || (b && c)`; behind a switch it is `(a || b) && c`. One of the second kind lived in `cells.rs`, whose mutants had all been answered the day before: no case had a format with both a date and a time on day 1.
- **Google's rule of one mutant a line saves a reader's time, not a machine's.** Tried on our own gaps, it missed four in ten of the lines that had one.
- **The cross-check found what the tool's own tests hadn't asked.** The memory level was read between steps and never during one; a test that passes only when others run beside it would have "caught" every mutant it reached; and a new file's gaps would have counted as `read` without anyone deciding so. The tool now handles all three, each with a test.

Results: no results note (Tycho records no measurements).
