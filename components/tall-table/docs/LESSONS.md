# Lessons learned

One entry per milestone part, written before starting the next one: what surprised us, and what it taught us. The milestone's numbers are in its results note (linked from each entry; an app's own measurements of the feature are in that app), and the decisions it made are in [`DECISIONS.md`](DECISIONS.md).

<!-- Template:
## M<n>: <title> (YYYY-MM-DD)

**Results:** [`perf/results/<date>-m<n>.md`](../perf/results/<date>-m<n>.md)

**Surprises:**
- What didn't go as expected, and what it taught us. Numbers only where the surprise needs them; the rest are in the results note.
-->

## M1: the bare host and the base's baseline (2026-10-23)

**Results:** [`perf/results/2026-10-23-m1.md`](../perf/results/2026-10-23-m1.md)

**Surprises:**
- The observatory's GPUI contender is only 20 KiB brotli bigger than the bare host: DuckDB's client and the Arrow reader are small next to gpui-kit's 2.6 MiB. A feature's bytes read clearly against the base, but no feature will move a host's total much.
- A shared helper isn't free until it inlines. The bridge's `Publish::event` grew the contender 0.9 KiB brotli until it was `#[inline]`: a host's `None` arms only fold away once the call is inlined into it.
- The base draws ~310–340 cells a frame at 1440×900, not the 1–2 k the wide sheet's plan assumed: at 120 px columns and 30 px rows, 500 columns put only 11–12 on screen. Width alone doesn't make a frame dense.
- In the wide fling, making the host's in-memory pages (500 floats × 1,024 rows each) took 831 ms of main-thread time outside the frames, more than the frames' own work. That cost is the stand-in source's, not the table's. It sits outside the frame columns, so it doesn't touch a feature's frame work, but it does touch a host's total CPU.
- A stand-in source has to cancel like a real one. The host's `cancel` began as a no-op, so a read the table dropped still made its page; throttled, that was half the wide fling's outside-frame time (1,290 → 702 ms once fixed). At the reference run reads resolve before the table cancels them, so it hid there.

## M2: `custom-cells` (part A, 2026-10-24)

**Results:** [`perf/results/2026-10-24-m2-spike.md`](../perf/results/2026-10-24-m2-spike.md)

**Surprises:**
- The open point "a background or quads" mixed up two things. A `div`'s background is already one quad, so a fill costs the same either way. What separates the two drawings is the layout node: a bar needs a child element per cell, and that, not the paint, is what costs (+1.14 ms against +0.74 a frame).
- The ramp's per-cell math was expected to be the heat map's cost, and looked a small share of it (a hint only: that run failed the spread gate): most of the ~0.6 ms seemed to be the 300-odd extra quads themselves.
- The first write-up read the A/B's spread as an interquartile range (1–2%) instead of the gate's (max − min) / median, and called the fill for the element on a comparison that fails the gate (11.9%). The code review caught it, and that the bar quads, painted before the cells, would have sat under any fill on the cell's element. A spike that measures two paints apart doesn't test them together.


## M2: `custom-cells` (part B, 2026-10-24)

**Results:** [`perf/results/2026-10-24-m2.md`](../perf/results/2026-10-24-m2.md)

**Surprises:**
- Brotli can't tell whether a build changed. The spec's "the base within 0.1 KiB brotli" failed for the parent commit against itself: two builds of one commit at two paths read 0.5 KiB apart, and the unchanged base against its parent up to 2.2 KiB, with both the same size before brotli. A few shifted bytes (a panic site's line number) move brotli by kilobytes; the size after wasm-opt and a symbol check say more.
- The build embeds the builder's home directory: 974 absolute paths, the registry's and the toolchain's panic locations, in every release wasm. Found only because a worktree's build came out a different size. Planned as a repo-wide change (root `docs/research/build-paths.md`).
- A probe can bias a measurement it was built for. With `?perf`, the painted styles also published every drawn cell each frame and the control didn't; the code review caught it before the frame runs.
- The jump's highlight tint, drawn over a fill, vanished on a blue ramp: the same hue at 20% alpha. It needed an edge, not more tint.
- The table's Oklab mix matched Chromium's `color-mix` within one 8-bit step on every case, exactly on 34 of 36, from Björn Ottosson's published matrices alone: no gamut mapping was needed between in-gamut stops.

## M3: `live` (part A, 2026-10-24)

**Results:** none measured; the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`live`".

**Surprises:**
- The table's habit of cancelling what it no longer wants would starve a live page: cancelled and restarted on every update, a re-read under updates faster than its round trip never lands. A stale read is still newer than what's drawn, so it's kept, and the one-read-per-page limit is the coalescing.
- A row range can't time an update on screen: a read already out when an update arrives may predate it. Each invalidation needs a number the drawn page can be checked against.
- gpui-pre's `App::reduce_motion` exists, but its web platform never reads `prefers-reduced-motion`: a host has to set it.

## M3: `live` (part B, 2026-10-24)

**Results:** [`perf/results/2026-10-24-m3-b.md`](../perf/results/2026-10-24-m3-b.md)

**Surprises:**
- A source that answers at once still takes more than a frame to show an update: 18.7 ms at 10 updates/s with nothing in flight. The research assumed a read from memory costs "a spawn's round trip", which sounded like nothing; on the web each spawn is a `setTimeout(0)`, and the page lands after the frame it could have been in.
- The drag's settle couldn't be reused as it was: an invalidation calling it would restart the 80 ms on every batch, and a feed at 60 batches a second would hold a resting drag's loads off for good. It needed to know whether the pointer had already rested.
- A field behind a feature in a struct a host builds by literal breaks that host the day Cargo unifies the feature in, and `..Default::default()` can't guard it, since clippy rejects the update when every field is named. The bridge's new fields exist in every build.
- Every hand-derived `expect` in the six new paging scenarios matched the table on the first run; the one wrong expectation was in a unit test, where the cache was right to start prefetch beside a re-read.

## M3: `live` (part C, 2026-10-25)

**Results:** [`perf/results/2026-10-25-m3-c.md`](../perf/results/2026-10-25-m3-c.md)

**Surprises:**
- The push path wasn't needed. Polling a re-read once as it's sent read the same as handing the table a page (7.38 ms each), so a host with the page in hand already had the push: a ready future.
- The first A/B flattered both fixes. The batch's mark was set after the update, and once the page was built inside it, its cost fell outside the number (5.36 ms, not 7.2). A mark has to be set where the work starts, not where the call that did it returns.
- Landing reads at once turned a feed's row-by-row invalidations into a page read per row (~16 a batch), invisible while every read waited for a task. Coalescing to the update's end was needed only once reads became synchronous.
- The p95 stays over a frame (23 ms) whatever the table does: a batch that arrives just after a frame waits for the next. "Within a frame" holds at p50, not for every update.
- Landing a read in the turn that asked turns retries into loops. A failure landed at once would let a host retrying on `ReadFailed` spin inside one update, and a refused read marked stale again spun a turn at a time (a test that never parked found it). Only a page lands at once; a refusal waits for the next invalidation.

## M3: `live` (part D, 2026-10-25)

**Results:** [`perf/results/2026-10-25-m3-d.md`](../perf/results/2026-10-25-m3-d.md)

**Surprises:**
- A measurement's own rAF loop tripled the number it was there to sit beside. With `frameRecorder` on the page, invalidate → refreshed frame read ~20 ms against ~7 without: latency and frame work need separate windows.
- GPUI's `Instant` isn't public (its scheduler re-exports `web_time`'s, which the crate can't name without a dependency of its own), so the flash keeps time through a closure over the executor and an epoch.
- In GPUI's test app a frame callback, once delivered, notifies the view, and the redraw that follows asks again: "did the last frame ask for another?" can't be read from one count. The test delivers the frame asked for and checks whether the redraw asks again.
- The flash made updates slower to show, not only costlier: ~12 ms p50 against ~8. While it animates, a re-read landing between frames waits for the next one; without it, the table drew a landed page at once. Its p95 is lower, though (18 against 24 ms).
- The update rate hardly mattered: from 1k to 50k updates a second the bare host's feed changes every visible row in each ~29 ms batch, one page re-read a batch, so the cost is the redraws, not the rate. At 4× CPU the flash is what tips it over: every frame redraws every cell, and the main thread is busy ~995 ms of every second.

## M2 follow-up: `custom-cells`' follow-ups (2026-10-25)

**Results:** [`perf/results/2026-10-25-m2-follow-up.md`](../perf/results/2026-10-25-m2-follow-up.md)

**Surprises:**
- A fixture's `why` claimed more than its case showed: the fully translucent fill picks the same text color whether composited or not. Only a half-translucent one tells them apart. A claim in a fixture needs a control that fails without it, or it's prose.
- "The color under the fill" wasn't the color on screen: the jumped-to row draws its tint over a fill too, which the first build left out and the review caught. A pick made from the drawing has to follow the drawing's layers, not the row's.
- The contrast pick was free where it was feared to cost: an opaque fill's lightness falls out of the mix the fill already did, so 308 picks a frame read within the spread.
- The bare host's narrow shape never draws a bar below zero (its float ranges start at or above zero), so a smoke check that wanted both bar colors everywhere failed for want of data, not of code.

## M4: `follow` (part A, 2026-10-25)

**Results:** none measured; the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`follow`".

**Surprises:**
- Following the tail was never the hard part: the base drops a short last page whenever `set_rows` grows it, and at a tail that page is always short and always on screen. Under appends faster than a read, each append cancelled the read the last one started, so the rows in view would never have landed.
- The fix was already built: a grown page is a page whose rows changed, so `live`'s re-read path keeps it drawn and reads it again. `follow` depends on `live` rather than copying it.
- "Following means being at the end" can't start off: a table opened empty or small is at the end, so a loading CSV would have pulled its reader down with every chunk. Following had to be a flag the reader's actions set.
- Pinning to `rows()` would have put placeholders at the tail by design at high rates; pinning to the rows read so far keeps them off and moves the cost into a number (append → pixel), which then needed an event of its own (`TailDrawn`): `Refreshed` and `Filled` don't name a new page's rows.
- `set_rows` had no step in `paging.json`, so a DOM contender's behavior on a growing source was never pinned, even in the base.

## M4: `follow` (part B, 2026-10-25)

**Results:** [`perf/results/2026-10-25-m4-b.md`](../perf/results/2026-10-25-m4-b.md).

**Surprises:**
- Keeping a grown page meant a "loaded" page could have rows it never read, and every rule that asked "is this page loaded?" had to ask about rows instead: `row` (placeholders past what was read), the flash (a new row compared with the old page's `None` past its end flashed as a change from NULL), prefetch's hold (a grown visible page counted as present, so prefetch raced its re-read), and `Refreshed` (it named the page's rows, placeholders included). The first two showed up while building; the last two only in the code review.
- A shrink from a whole-page count returned before touching any page, because that early return existed for the base's drop. With `live`, the page the shrink ended in needed its row end clamped first, or a re-read in flight landed rows from before the shrink.
- The base had never pinned a shrink, and it keeps whole pages past a shrunk end, drawing them as they were if the rows grow back. It predates `live`, and fixing it would change the base, so it's a follow-up.
- Holding prefetch for a grown visible page made `live` match the base: the base drops the page, so it's missing and holds prefetch anyway.
- The probe's `last_cell` is the last visible row's, so a test of "the old rows still draw" can't read it while the last row is a placeholder: the pending count (exactly the new rows) is the evidence.

## M4: `follow` (part C, 2026-10-25)

**Results:** [`perf/results/2026-10-25-m4-c.md`](../perf/results/2026-10-25-m4-c.md).

**Surprises:**
- The pinned view sits short of the end by the rows not yet read, so "at the end" can't decide a wheel down while following: a nudge down would have let go. Down keeps following on; only a landing (End, a jump, a release) asks whether it reached the end.
- Following decided after a move plans that move's reads the old way, top first. The `follow()` scenario caught it in `follow()` on its first run; End, `jump_to`, and a wheel reaching the end had the same order and no scenario over two visible pages, so only the code review found them. Every move now decides following first, from where it will land.
- The smoke check first read the probe and the tail global whenever the script got to them, some frames after each tail mark, so "no placeholder at the mark" was checked against later, fuller frames. It now records both in the microtask that sets the mark (wrapping `performance.mark`), before another frame can draw.
- A frame can draw between two reads landing, so one growth can bring more than one `TailDrawn` (a page's first read, then its re-read). The event is right to say so; a host takes the first at or past its count, and the native test checks they only rise.
- Firefox and WebKit deliver one scripted wheel in several events. The first lets go of the tail, and the rest go on scrolling, which read at first as the view drifting while not following.


## M4: `follow` (part D, 2026-10-25)

**Results:** [`perf/results/2026-10-25-m4-d.md`](../perf/results/2026-10-25-m4-d.md).

**Surprises:**
- A frame's probe, read at its GPU calls, is the frame before's: GPUI delivers the events emitted in render after the draw and present, in the same task. The first scroll-back readings were a frame off until the frame log read the probe in the presenting task's microtask checkpoint (now `shared-web/perf/`'s `presentedRecorder`).
- A wheel up while following can land below the last frame drawn: a batch can land and the pin move the view down between that frame and the wheel, so "the first frame above where it was" never came. The wheel's frame is the first one no longer following.
- Wrapping the GPU calls cost more than expected: a trial with the wrapper on through the traced window read ~520 ms/s busy at 100k rows a second against ~320 without. It now runs only in the window that reads presented frames.
- At 100k rows a second on a 4× slowed CPU, the drawn frames cost what they do at 10k (~26 ms, ~30 a second); what saturates the main thread is the reads, three times as many, each a page the bare host's source builds on the main thread.
- The `follow` build's throttled wide fling had more late frames than the base's in both orders (median ~8% against ~3.5% over 20 runs each), with the same work per frame and busy time, and nothing in `follow`'s idle path to explain it. Left open.

## M5: `resize` (part A, 2026-10-26)

**Results:** none measured; the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`resize`".

**Surprises:**
- None of gpui-kit's resizing could be reused as code, not even gpui-base's public `resize_handle`: its drag is GPUI's typed drag, which has no release of its own. `DataTable` reads its release from `on_mouse_up_out`, which misses a release over the band the pointer drags. The table's own drag (built for its scrollbars, its handlers registered every frame) already solved that.
- The pin moved under the inventory: gpui-component 0.8.0 added a double-click fit (`fit_col`) that the 0.7.3 reading never saw. Each feature's research re-reads `DataTable` at the current pin.
- `DataTable`'s width rule (pointer minus the column's left) assumes the scroll never moves under a drag. On a table scrolled to its right end, a narrowing shrinks the content and the scroll clamps, so the columns would slide under the pointer. Anchoring at the press and holding the scroll until the release avoids it.
- Resizing reaches cell text, not just layout: a float's rounding is a function of its width, so a DOM contender at a resized width needs GPUI's glyph advance, which `cells.json` never had to carry while widths were fixed.

## M5: `resize` (part B, 2026-10-26)

**Results:** none measured beyond B1's size check (its numbers in `PLAN.md`); the cost is part D's.

**Surprises:**
- GPUI's test text system gives every character 0.6 em, 8.4 px at the cells' 14 px, which is exactly IBM Plex Sans's digit advance (600 of 1000 units). The native fit and budget tests read the same numbers a browser does.
- Fitting a numeric column to `chars × number_px + 17` can floor a character off its own budget: the product and the division back in f32 don't round-trip. The fit rounds up to a whole pixel.
- A drag that moved out and back would have set a width equal to the kind's and emitted a change nobody could see. Comparing widths to catch it failed in f32 (`width + dx − dx` drifts for a fractional integer column's width, which the code review caught); comparing the pointer's x with the press's works.
- A kind's width is never clamped, but a drag's is, so the first version jumped a 31.5 px integer column to the 40 px min on a *narrowing* move. A column outside its bounds now holds until the pointer brings it in.
- The table's own drag starts at the press, so the double-click's second press needs no "ignored until the next press" flag, as `DataTable`'s typed drag does: it fits and starts nothing.
- The test build with every feature off had carried an unfulfilled `expect(unused_variables)` in the paging fixture since `follow`: lint never compiles the tests without features.


## M5: `resize` (part C, 2026-10-26)

**Results:** none measured; trial runs only checked the scripts work (the cost is part D's).

**Surprises:**
- The smoke check's first narrowing at the right end passed with the held scroll broken (`held_content` returning the content as is): a drag's own moves never clamp the sideways scroll, so nothing moved it. It fails now that a vertical wheel arrives mid-drag, the input that clamps, as the native test does.
- That wheel first scrolled nothing: the pointer sat on the band, in the header, and the table's wheel is the body's. During a drag the width follows the pointer's x alone, so the script moves straight down into the body before it wheels.
- A drag paced at a move a frame read 0.9 ms of work per frame (p50) in the throttled wide trial, against `workRecorder`'s 19.2: half the traced frames had no move in them, because each move's delivery waited on a ~19 ms frame. The sideways fling never showed this because it sends a wheel every 8 ms; the drag does now too.

## M5: `resize` (part D, 2026-10-26)

**Results:** [`perf/results/2026-10-26-m5-d.md`](../perf/results/2026-10-26-m5-d.md).

**Surprises:**
- The drag is cheaper than the sideways fling it was feared to rival (5.5 ms a frame against 6.6, wide, reference): re-laying out 500 columns a move is less work than shaping a new set of columns' text.
- The bands aren't free when nobody drags: two styled divs per visible column, each with a hitbox, cost 0.05–0.15 ms a frame, small but past the spread in either order of the builds. "Compiled in, unused" wasn't the case to measure: the host's columns are resizable, so the bands draw.
- Pacing the drag every 8 ms (part C) wasn't the end of empty traced frames: throttled, a wide drag frame is ~18 ms, just over a frame, so Chromium draws every other one, and in 4 of 10 runs the trace's p50 landed on an idle frame (~1 ms). Part C's one trial happened to land in the other mode. `workRecorder` reads it steadily.
- The wide throttled fling's extra late frames, M4's open question for `follow`, showed up in `resize`'s build too (5.1% against the base's 2.0%), the same split of runs between a ~15 ms and a ~30 ms p95. All a fling does with `resize` is draw the bands (~0.1 ms a frame), so it's likely not either feature's code.
- brotli moved ~1 KiB between builds the same size after wasm-opt (part B read `resize` at +3.4 KiB brotli, this part +2.8): the after-wasm-opt figure is the one to compare across runs.

## M6: `select` (part A, 2026-10-26)

**Results:** none measured; the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`select`".

**Surprises:**
- `DataTable` selects one row, one column, or one cell, never a range: no Shift-extend, no drag, no select-all. The ranges in the feature's row were the table's own need (the wide sheet copies a block), not something to carry over.
- GPUI carries AccessKit roles (`DataTable` sets `aria_selected` on its rows), but gpui-pre-web has no AccessKit adapter, so on the web none of it reaches a screen reader.
- The code review found the first spec's anchor and head named only a row for `Rows` and a column for `Columns`, which left an arrow across a range's direction undefined; a cell in every kind settles every case.

## M6: `select` (part B, 2026-10-26)

**Results:** none measured; the cost is part D's. B1's `size --against` waits on the code review.

**Surprises:**
- The keys' context can't sit on a child of the element: GPUI walks contexts from the focused element up, and the element is what tracks focus. It's the element's own context, the base's and the selection's together, and which binding wins at that depth is the order `init` binds them in.
- A drag that moved the whole head would have emitted `Selected` at every column a `Rows` drag crossed, and a header drag into the body would have moved a `Columns` range's row; the spec's "a `Rows` drag across a row: none" needed the head to move only along what the press picked and the range spans, which Shift+press then shares.

## M6: `select` (part C, 2026-10-26)

**Results:** none measured; trial runs only checked the scripts work (the cost is part D's).

**Surprises:**
- Home in `perf`'s first trial did nothing with the select-all standing: Home moves the active cell to the first row, the select-all's active cell was on it already, and a key that lands where it started does nothing (the spec's "at an end"), so the view stayed at the fling's end. A reader scrolled away from the active cell meets the same: Home doesn't bring the view back while the cell is on row 0.
- A drag-select paced as the resize drag (a move every 8 ms) still left most traced frames idle: a selection changes only when the head crosses into another cell, and a diagonal of 62 moves each way stayed in one for two or three moves at a time. The resize drag never showed this, since every pixel of it moves an edge.
- Firefox's screenshot read the tint after Escape in every run, with the probe already reporting no selection: it shows the frame before the one the probe reports, about 100 ms behind. A shorter sequence in a script of its own (a press, a header, Cmd+A, a 300 ms wait, Escape) never showed it; only the smoke check's full one did. Polling the pixel up to 1 s settles it, and a redraw that never came still fails.

## M6: `select` (part D, 2026-10-26)

**Results:** [`perf/results/2026-10-26-m6-d.md`](../perf/results/2026-10-26-m6-d.md).

**Surprises:**
- A select-all standing under the scroll read up to 1.5% *faster* than the base, in both orders, inside the spread: a range costs a tint and a test per visible row and column, less than `resize`'s bands, which draw per column and showed +1–2%. Nothing to chase, but a feature's "cost" can read below zero at this resolution.
- The wide throttled drag-select's trace p50 split 6/4 between ~19 ms and ~0.9 ms, as the resize drag's did: pacing a row a move fixed the idle moves (part C), not the drawing rate, which drops to every other frame once a frame costs just over 16.7 ms. `workRecorder` stays the number for a throttled drag.

## M7: `copy` (part A, 2026-10-26)

**Results:** [`perf/results/2026-10-26-m7-a-spike.md`](../perf/results/2026-10-26-m7-a-spike.md); the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`copy`".

**Surprises:**
- The feature's row said "through the browser's clipboard event", which can't work: GPUI `preventDefault`s a key it handles, so no `copy` event follows, and the event's data must be set before its handler returns, before any read could land.
- A clipboard write is the reader's for only ~5 s after the key, in every engine, and GPUI's write drops the refusal. A `ClipboardItem` holding a promise has no such limit, which moves the write out of the table and into the host.
- Headless Chromium refuses every async clipboard write until the context is granted `clipboard-write`, which a real Chrome gives a focused page silently. Tycho's Input copy (Cmd+C through `writeText`) can't be checked headless without it.
- WebKit refuses a clipboard write from 100 MiB, where Chromium and Firefox took 256 MiB: the cap is the browsers', not the table's memory.
- The code review found the spec's copy limit had no floor (a `max_in_flight` of 1 would never read; `live`'s re-reads have one) and that `close` takes `&mut App`, so it can't emit the cancel the spec gave it: a spec that names an existing setter's behavior has to be read against its signature.
- A second review, after the spec grew a key limit and size bounds in discussion, found the bounds weren't bounds: a column's kind is a display hint, and the value is the source's text (a 128-bit integer, DuckDB's BC dates). A size promised before reading has to come from what the values can't be shorter than, never from what they're expected to be.

## M7: `copy` (part B, 2026-10-27)

**Results:** none measured beyond B1's and B3's `size` run (`PLAN.md`); the cost is part D's.

**Surprises:**
- Found writing it, not by a test: a copy waiting on a page could stall: a page it skipped because the cache had it, evicted, then loaded again by the cache for the reader, landed in the cache's slot and woke nothing. Every plan now checks the copy's turn page, which a cache landing always runs.
- The first-page projection, written after a turn, read more than the first page: a turn crosses pages (16 k cells is 4,096 rows of the narrow shape's few columns), so it's taken inside the turn at the first page's end.
- With two places, a page landing out of order starts nothing until the one before it lands: it keeps its place in the copy's window. The window bounds what the copy holds, at the cost of a source that answers out of order waiting on its slowest read.
- The code review found a copy's places leaking: the cache counted a copy's reads apart from their requests, and a copy that finished on a page the cache had loaded meanwhile never gave its own read's place back. Three such copies at `max_in_flight` 3 would stop every read. The cache now holds them by request, and every answer frees one, so no end path has to remember to.
- The sweep for races that followed found the copy and prefetch reading one page at once (each blind to the other's read), and one stall in `live`'s own planning: a visible grown page whose re-read failed held prefetch back for good, so it held a copy back too.
- A second review found more of the same kind: a copy's end that freed a place without planning it (at `max_in_flight` 1 a page scrolled into view stayed a placeholder), a drag at rest that the cache read through and the copy didn't, a read the copy waited for that the same plan cancelled. And a cap checked only after a turn: cells bound a turn's work, not its bytes. Each was a timing between the copy and the paging that a scenario has to think of; the hardening session (`PLAN.md`) is for those no one thinks of.
- An eviction can't be staged through the budget in a native test: the copy's turns run in the same park as the reads that would evict, and finish from the cache first. A test-only `evict_page` stands in for the budget.

## M7: `copy` (part C, 2026-10-27)

**Results:** [`perf/results/2026-10-27-m7-c.md`](../perf/results/2026-10-27-m7-c.md).

**Surprises:**
- The spike's open question settled the easy way: a `ClipboardItem` resolved 60 s after the key, or with another tab in front, landed in all three engines, so the "press Cmd+C again" fallback isn't needed.
- The insecure-context check caught a read the spec said wouldn't happen: the copy's first turn planned its reads inside the key's update, before the host heard `Started` and cancelled. Deferring the plan to the update's end fixed it. A native test only catches this with a subscriber that cancels, which no part B test had.
- The bare host loads fine over `http` at a LAN address. Its wasm needs no `SharedArrayBuffer`, so losing COOP/COEP costs nothing, and the insecure context is a real one rather than a shim. Chromium refuses even to grant clipboard permissions there.
- A scripted paste into a textarea takes GPUI's focus, and focusing the canvas doesn't give it back: keys go to another element of gpui-pre-web's. Copies after a press still worked, which hid it until the first copy started from the select hook.
- With reads held, a copy started at the filled mark loses a round to prefetch, whose reads only go out once the visible page lands. Correct paging, but a timed check has to wait it out.
- A scroll during a copy costs late frames, not per-frame work: the copy's turns run as tasks between frames (~0.8 s of them in a 2 s scroll), and throttled, 53% of frames were late against 42% alone. The first trial's window waited for the copy's end and read the copy's tail as the scroll's (a "doubled" rest time, and a 0.6 ms p50 from idle frames). The code review caught it; a window has to end where the act it measures ends.

## M7: `copy` (part D, 2026-10-27)

**Results:** [`perf/results/2026-10-27-m7-d.md`](../perf/results/2026-10-27-m7-d.md).

**Surprises:**
- Part C added more bytes than part B: the bridge's writer and the host's hooks took the `copy` build from +4.5 to +8.8 KiB brotli over `select` (+12.9 to +33.3 after wasm-opt). The table's copy is the smaller half of the feature's cost; a host that writes the clipboard its own way pays less.
- The scripts read a build's features as `just tall-table build` was given them, not as Cargo resolved them: the `copy` build turns on `select` but ran `perf`'s base segments, with no select-all standing. That's the comparison D1 asked for (built, nothing copied), but a build that turns another feature on doesn't run that feature's segments.
- The wide heap's growth came out at the reads in flight almost exactly (7.0 MiB against 7.8 for two 500-column pages), and the narrow shape's not at all: wasm memory grown once stays, so a copy's heap cost shows only where its pages are larger than anything the view had held.
- Throttled, a scroll during a copy lost more frames in the narrow shape (27 → 43% late) than in the wide (54 → 55%): the wide scroll alone already misses most frames, probably leaving the copy's turns little more to take.
- The manual check couldn't select a range past the loaded pages by hand: a Shift+press far away has to get there first, and scrolling there reads the pages between. It took `?perf`'s `__tallTableSelect` in the console. The bare host's Cmd+Shift+C (the host's copy) showed no refusal in the manual check either; raising the key's limit (`?copy-key-cells=`) refused a plain Cmd+C at the cap instead.

## Hardening (part A, 2026-10-28)

**Results:** none measured (a spike's timings are in the root's `docs/research/tall-table-features.md`, "Hardening").

**Surprises:**
- GPUI's `#[property_test]` is exported at the pin and doesn't compile: it passes `proptest_path`, which the locked `proptest-macro` 0.5.0 doesn't know, and the panic ("expected `;`") reads like a mistake in the test, not the macro. Proptest's own attribute fails the same way. What the macro does is a few lines by hand on what gpui-kit exports.
- Proptest can't shrink a fixed-length `vec`: a forced failure at step 23 of 200 came back with all 200, and the default shrink stopped at 32 iterations.
- Drawing isn't a step's cost: drawing only on a frame step saved ~20% of ~10 ms. The table's own work in a debug build is.
- Reading the cache for the test's invariants found a gap in the contract before any test ran: `finished` drops every draining entry equal to an answer's request, where `copy_answered` frees one and its comment names a source whose ids repeat (a page's first row). Two cancelled reads under one id would free two places with one answer. The trait never says whether ids may repeat while their reads are open, and no source the repo has repeats them.
- The code review found the spec's invariants checked a rule at the wrong moment: places after `close` (a closed table never frees them), a page read twice judged by where the view is now rather than when the read went out, the budget between landings (the cache evicts only at one). An invariant read off the cache's state has to hold whenever it's checked, and the table's own rules hold at events. It also found `seed_strategy()` gives every case one task order once `SEED` is set, so a soak by `SEED` would have tried four.

## Hardening (part B, 2026-10-28)

**Results:** [`perf/results/2026-10-28-hardening-b.md`](../perf/results/2026-10-28-hardening-b.md).

**Surprises:**
- The test found the shrink on its first run and shrank it to six steps in ~20 s. Its second run found a bug nobody had named (a closed table cancelling a read again on `set_rows`), and a later seed one of `copy`'s review family by a route the reviews hadn't taken (a prefetch re-read beside a copy's read, where a prefetch first read skips the page).
- Seven of the nine controls passed every case at first, with the invariants right: the cases never reached the states the faults live in. Counting what each case did showed why. `close` came every few dozen steps and took the rest of its case; reads answered when sent kept most cases at one read open; copies had reads out in ~4% of steps; a full last page (what a shrink within it keeps) came up only when a row count happened to be a multiple of `page_rows`; and "small" tables of four pages were up to 256 rows, their end out of view.
- The drain hid what it was there to find. Moving the clock past the settles fired the scroll's settle timer, which planned the read the end-without-a-plan control had skipped. Checking for a stall whenever no read is open caught it at once.
- A control is caught by what it causes, which isn't always what it names: a failed read that kept its place in the copy was found when `close` cancelled that answered read (invariant 1), and an end without a plan by the next copy left waiting (6) as often as by the rows (8).
- A step cost ~2.5 ms, not the spike's 8 (it drew every step), and ~0.07 s a case in the soak's release build, so the budget the research counted in steps had room for three times the cases, and a soak is minutes, not a run to plan around. The first soak found a fourth bug the 48 cases hadn't: cheap cases are worth running by the thousand.
- The code review found the invariants judged a read when the step's checks ran, not when it went out: a read answered when sent was already delivered then, so a duplicate or one past the limit, sent with reads answered at once, passed. The source now records what was open at each send. And the first exclusion for the grown-page findings was wide enough to excuse copy and prefetch on one page in most seeds once growths came more often: an exclusion needs the finding's shape, not its neighbourhood.
- Changing what a step means re-means every recorded case: making a third of `Grow`s fill the last page turned the shrink's six recorded steps into another symptom of the same bug (a shrink to a page's start, its page never read again). A scenario test is written from the bug, not copied from the shrunk steps.

## Hardening (part C, 2026-10-28)

**Results:** [`perf/results/2026-10-28-hardening-c.md`](../perf/results/2026-10-28-hardening-c.md).

**Surprises:**
- The four bugs took three small changes: the shrink one rule in `PageCache::set_rows` (every page past the end, not the old last one), a closed table one flag checked twice, and both grown-page bugs one rule (a copy waits for any read the cache has out of a page, and the cache's prefetch re-read gives way to the copy's read as its first read did). Part B's third and fourth findings were one gap, as their one exclusion said: the copy had been told to wait only for a read that held its rows.
- Generating the shrink step again cost a control its catches: copy and prefetch on one page fell from 5 of 7 `SEED`s to 3, at a step weight of 8 in 427. A shrink cuts the copy the control needs, so a step that finds one bug starves another's fault of its state. Halving the weight brought it back; a new step's weight is checked against every control, not only the bug it was added for. A second mix without the shrink, for half the cases, didn't help: it moved which `SEED`s missed (65 of 70 caught against 68), so at 48 cases a control's catch rate across seven seeds is partly the draw, and a few points either way is noise.
- The shrink's old rule, run as a control, was caught at "nothing stalls" before "rows of their era" in the first case that hit it: with `live`, a page shrunk to its start kept and never read again shows first as a placeholder that no read will fill. A control names the fault; the invariant is whichever symptom a case reaches first.
- The closed table's first fix was half a fix: it stopped `set_rows`' second cancel but still let the cache forget the pages `close` had cancelled, counting their reads draining twice, for good. The random test couldn't see it (after `close` it checks only that nothing is read); the code review did. A guard on a closed object belongs before the bookkeeping, not just before the call out.
- The fixes cost the base nothing after wasm-opt and Tycho 1 KiB, but `just tycho check` failed TTFP by 3% under a browser's load; only an interleaved A/B against the parent's build could say it was the load (196 against 198 ms). And `just` runs a module's recipe from its directory: the A/B's relative `--ab` path served a 404 until it was absolute.

## M8: `sort` (part A, 2026-10-29)

**Results:** [`perf/results/2026-10-29-m8-a-spike.md`](../perf/results/2026-10-29-m8-a-spike.md); the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`sort`".

**Surprises:**
- A sorted page's cost isn't the sort, it's the scatter. An index of 1.57 M row numbers built in ~0.15 s natively, but each page's 1,024 rows lie in every row group, so joined to a Parquet file a page reads the whole file: tolerable from a warm disk, the whole file a page over HTTP. Only rows already in DuckDB's memory (Tycho's CSV) page cheaply by index; a remote file needs a sorted copy, and Gaia's doesn't fit. Sorting turned out to be a question of where the rows live, which is why the source must be able to refuse.
- `DataTable`'s header click doesn't sort either: its sort is an icon button of its own, the header being the column's selection and drag. The conflict between `select`'s header press and a click to sort was already settled upstream, the same way.
- The race a sort seemed to bring, an old order's read landing after the swap and stored as the new order's page, was already closed: the cache stores an answer only for the read its slot is waiting on, so forgetting every page is enough. What a sort does to the paging is a `set_rows` to nothing and back, plus the view and the selection.
- `ORDER BY … LIMIT … OFFSET` pages are only correct with a tie-break: without one, two reads of neighbouring pages may split a run of equal values differently, repeating or skipping rows. The contract names the tie-break (the source's own order, both ways), so descending isn't ascending reversed.
- The bundled face has `↑`, `↓`, and `↕` but not `▲` or `▼`, so the arrows could be text: no icon assets for a host to bring, which gpui-kit's sort icons would have needed.
- The code review found what a default can cost. Columns sortable unless a host said not, as they're resizable, would have drawn an arrow on every header of a delegate that can't sort (each click refused) and widened every long-named column, which moves the cells and pointer positions the fixtures pinned without the feature. A resize needs nothing of the source; a sort needs the source's consent, so `DataTable`'s opt-in is the right default here. It also found that a `Sort` naming its column by index can't survive `set_columns` unless something says the column is the same one (its name), and that a kept `Columns` selection still carried rows of the old order.

## M8: `sort` (part B, 2026-10-29)

**Results:** [`perf/results/2026-10-29-m8-b.md`](../perf/results/2026-10-29-m8-b.md) (the tests, the soak, and the sizes; the feature's frame work is parts C and D's).

**Surprises:**
- The swap needed no new bookkeeping in the cache. `forget_all` is the shrink's `forget` over every page, and the race part A feared was already closed by `loaded` ignoring an answer its slot isn't waiting on: the paging fixture's sort scenario and the random test's era bump (every row of the old order a gone era) show it, and two controls (a sort that keeps the pages, one that keeps the reads in their slots) are caught at "rows drawn of their era".
- Adding a step re-dealt every control's cases. With the `sort` step at weight 8, `copy`'s holding-without-end control passed all 48 cases; at 3, two other controls did; at 4, all eighteen were caught. The hardening's lesson again: a new step's weight is checked against every control, and at 48 cases which ones a weight starves is partly the draw.
- The spec's debug assertions on the table's own refusals (a column not sortable, an icon that doesn't load) would fire in the very tests that check those paths, and in the random test's refused sorts under the soak's debug assertions. They're compiled out of the test builds; the paths are tested by their results instead.
- My first paging scenario was wrong, not the table: after a sort's three cancelled reads, the top page's landing had two places free, not one, since only one read was still draining. A scenario's `why` is worth writing before its `expect`, as the arithmetic.
- A source's in-memory order over text can't hold 1.57 M strings for a sort (~80 MB, in a wasm heap that never shrinks). The bare host sorts text by an 8-byte prefix key, reading a value again only for a tie there; its names are unique within their first 8 bytes, so none is read twice.
- The code review found the arrow's room never reached the header: the extra right padding was set before the cell's `px_2`, which sets both sides, so a long name ran under the arrow. The narrow-column test checked the room the table computed, not the style the cell ended with. The test now reads the built cell's padding (`header_padding`), and it read 0.5 rem where the test expected 8 px: what a test compares with should come from the same place as what's drawn.
- The review also found a host bug that only the all-on build has: the `live` feed bumps the row at a table index, which under a sort is a position in the order, so a re-read changed nothing and an unrelated cached row went stale. Two features that each pass alone can disagree about what a row index means.
- The base grew 0.6 KiB after wasm-opt with the feature off, from one refactor on the base's path: `Glyphs::read` shared a closure over a `&mut dyn Iterator` between the number advance and the arrows, and the dynamic dispatch cost the base what the inlined iterator didn't. Reading the arrows in a `cfg`'d copy of the old expression put the base back within 54 bytes of M8's parent. A refactor that "only" shares code on the base's path is a base change; a small script building just the base at `size.ts`'s fixed worktree path found it in two builds, not a full size run.

## M8: `sort` (part C, 2026-10-29)

**Results:** none of its own: the scripts were run once each to try them; their medians on the final build are part D's.

**Surprises:**
- An arrow stayed hovered after its cycle in every browser, while the native test of the same states passed. The table was fine: the smoke check moved the pointer "away" to (1, 1), where gpui-pre-web's key textarea sits over the canvas, so GPUI never heard the move. The native test moves into the body. An `elementFromPoint` found it in one probe script; a pointer parked off a canvas is a spot to check, not to assume.
- The first order check passed with every NULL treated as a value. The exact-value hook answers `None` as `undefined`, not `null` (wasm-bindgen), so the NULL tests never matched, and a NaN comparison is never out of order. The note it printed (`undefined…undefined`) gave it away, not a failure. And the code review found the fixed check still couldn't fail for a NULLs-first source (its NULLs at the top read as ties, its values at the end in order): "NULLs last" needed its own assertions, a value at the top and a NULL at the end, as did "back at off", which compared the source's rows with themselves until it compared the top with what it held before any sort. Each claim a check prints needs a case that would make it fail.
- A sort made with three reads out waited 45 ms of a 200 ms read, not a read: by the time the script's three wheels had each drawn, the oldest read was most of the way back. What a sort pays for reads out is what's left of the oldest, which the README's limit should say.

## M8: `sort` (part D, 2026-10-29)

**Results:** [`perf/results/2026-10-29-m8-d.md`](../perf/results/2026-10-29-m8-d.md) (the bytes, frame work built and sorted, a click's latency, and the close).

**Surprises:**
- The feature's frame cost came from what's drawn while nothing is sorted. Part A's research had no frame-work risk to spike, since a sort is one cache clear and a jump's reads; the cost the check found (+0.15–0.24 ms at the reference run, outside the base's spread, the same to 0.02 ms on a re-run) is the arrows, a dozen glyphs drawn every frame. A build with the host's columns not sortable read within 0.04–0.09 ms of the base on the scroll: one line changed, built, measured, reverted, and the cost had an owner.
- The sorted segments read *faster* than the unsorted ones in the same build (wide scroll 6.92 against 7.23 ms), below the base in the flings. Sorting can't make a frame cheaper; those segments run second in each session. A segment's place in the session is a variable of its own, so a feature's segments are compared with the base's at the same place, never with the ones run after them.
- The bare host's raw wasm has no name section, so `twiggy diff` can't split the `sort` build's 83 KiB between the table and the host's own sort: part B's note expected part D to measure the table's share, and the bytes can't say it. The frame cost could be split by building the host without the thing to measure; the bytes would need a build with names.
- A click's own work is under a millisecond at the reference run; what a reader waits for is the next frame, then the source. With three reads out, the top page waited 25–45 ms of a 200 ms read: part C's lesson held at the median of 10, so the README's limit says "what's left of the oldest", not "a read".

## M9: `pin` (part A, 2026-10-29)

**Results:** none (no spike); the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`pin`".

**Surprises:**
- `DataTable`'s fixed columns are a flag per column but pin the first *k* columns for *k* flags, so a flag on a column that isn't first pins the wrong one, and its reorder refuses a move across the boundary to avoid the same mismatch. TanStack moves a pinned column to the left, so its drawn order leaves the index order. Every range this table has (`select`, `copy`, the keys, `sort`) is in index order, so the model that changed nothing else was neither flag: a count of leading columns.
- Pinning leaves the sideways scroll's range as it is. The pinned columns are laid out first, so the scrolled ones reach the view's right edge at the same `scroll_x` as unpinned: no scroll math changes, pinning never moves the view, and at `scroll_x = 0` nothing moves at all. The table already had one pinned column, the row-number gutter.
- A pinned cell needs no background of its own here. A DOM grid's sticky cells overlap the scrolled ones and must be opaque, so a stripe is drawn twice; the table clips its scrolled layer at the run's edge instead, and the row backgrounds stay one layer under both.
- Neither `DataTable` nor TanStack says what happens when the pinned columns are wider than the view. Here a window narrowed or a pinned column widened would leave nothing that scrolls, so the run in effect is capped at half the cells' width, and the cap can't be applied on a resize drag's moves without moving the edge out from under the pointer.
- The code review found the spec's "computed at a layout" missed the one change the cap exists for: a new view width goes through `set_body`, which never calls `lay_out`, so the run would never have followed the window, and before the first frame (a cells' width of 0) nothing would have pinned. It also found that holding the run through a drag lets it outgrow the view, and that the scrollbar's press and drag measure from the gutter, a site the grep for `scroll_x` didn't list because it counts from `cells_width` instead.

## M9: `pin` (part B, 2026-10-29)

**Results:** [`perf/results/2026-10-29-m9-b.md`](../perf/results/2026-10-29-m9-b.md) (the bytes; part D measures the frame work).

**Surprises:**
- A stand-in that does the unpinned math still cost the base bytes. Written once through `Place`, every site should have compiled to what it was, and four didn't: `gutter + 0.0` (LLVM can't drop an add of zero, since −0 + 0 is +0; a subtraction of zero it does drop), `.children(None)`, a filter that recomputed the view's right edge per column, and a helper's new parameter. 224 bytes after wasm-opt, twice the gate, from code that does nothing.
- The random test's controls are counted over one fixed draw, so a feature's new step broke two of them without touching the paging: a weighted step moved every later case, and so did a step drawn after the others. Steps placed from a value already drawn left every draw alone, and every control failed again.
- `add_window_view` draws the first frame before a test can subscribe to the table, so a test of "`Pinned` once, at the first frame" heard nothing; the table has to be made by a view that subscribes as it makes it.

## M9: `pin` (part C, 2026-10-29)

**Results:** none (the scripts' trials; part D measures).

**Surprises:**
- The scripts placed every press by `x − scrollX`, in five helpers and two of the smoke check's own samples, so on a `pin` build every feature's run would press a pinned column's neighbour once scrolled sideways. The scripts needed the same one mapping the table did (each column's screen left), and with it the other features' runs could stay pinned at the host's default, which exercises `pin` beside each of them in the browsers for free.
- The edge's place can't be read off the screen by itself: the table draws no column lines, so the scripts' only way to see where a column is drawn is to compare. A view against itself unpinned at the same scroll is the same pixels right of the edge if every scrolled column is at its `x − scrollX`, and the same everywhere but the line at a scroll of 0, so the check matches no shifted image, and no text is compared drawn at another subpixel offset.
- The wide shape's horizontal thumb is a 24 px thumb over 58,700 px of content: a CSS px of pointer is 51 px of scroll, and Chromium's drag landed 13–19 px off. A thumb check's tolerance is a pixel of its travel, not a pixel of scroll.
- The bare host's cells start at a half pixel (`left` 108.5), so a screenshot clip on a column boundary would split a device pixel at DPR 1; the regions are clipped to whole CSS px inside each one, and the line sampled at both CSS px it can round to.

## M9: `pin` (part D, 2026-10-29)

**Results:** [`perf/results/2026-10-29-m9-d.md`](../perf/results/2026-10-29-m9-d.md) (the bytes, frame work pinned and built with nothing pinned, and the close).

**Surprises:**
- Pinning came in under every built feature's frame cost: +0.03–0.06 ms in the wide shape, nothing in the narrow. The control said where it was. With `--pin 0`, every segment read the base to 0.04 ms, so the code each site now runs through the mappings is too small to see, and what's left is the second clipped region's drawing. A control that builds the feature but switches it off splits a code cost from a drawing cost in one extra run. `sort` needed a hand-edited build to do the same.
- The narrow shape read 0.04–0.07 ms *under* the base when pinned, with ranges apart in the first run. Pinning can't save work in a shape that never scrolls sideways (its two regions draw the same cells). The re-run after the base closed half the gap, so a gap that small is the session's, not the feature's. A difference outside the ranges is a cost only if it points the way the code could.
- The open question's late frames in the throttled wide fling didn't show: 1.96% pinned against the base's 2.99%, after four features' builds read higher. It's more evidence that the gap belongs to builds or sessions, not to any one feature's code.

## M10: `density` (part A, 2026-11-01)

**Results:** [`perf/results/2026-11-01-m10-a-spike.md`](../perf/results/2026-11-01-m10-a-spike.md) (the spike: a dense table's frame work in the wide shape).

**Surprises:**
- The perf script said a dense table kept up when it didn't. GPUI drew on every other rAF while Chromium kept firing rAF on time, and the late share is counted from rAF intervals, so a frame GPUI skipped never shows as late; the trace's frame work read near zero for the same reason (the rAFs that drew nothing), and only the recorder's gave it away. Counting presented frames alone wouldn't have caught it either: the base presents on only some rAFs while keeping up, since not every rAF has something new. The count means something only against the base's, in the same segment.
- Work per frame doesn't say where a dense table loses the display's rate: one segment fell behind with its work under a frame. The spec's first draft divided the frame by a cost per cell (one that already held the frame's fixed part) and put the limit too high; the review of the spec caught it. Two points make a fit, not a finding.
- Scaling the widths with the text took two tries, both caught in review. Over 14 px, merely building the feature widened every column at any rem but 16, since the base's widths don't follow the rem but its text does. Over the default resolved at the rem, a `px` density laid out differently at each rem with its text the same. The scale has to be over the default in the text size's own unit.
- `set_body` returns early when the body's bounds haven't moved, so routing a new row height through it worked only because the header follows the row: a coincidence the spec leaned on without seeing it.
- `DataTable`'s `Size::Size(px)` sets only the row height: its padding falls to Medium's and its text to whatever the parent has. That's why it isn't the model to copy. Its named sizes tie a row to a padding and a text size, so a density outside them can't be stated in its terms.

## M10: `density` (part B, 2026-11-01)

**Results:** [`perf/results/2026-11-01-m10-b-size.json`](../perf/results/2026-11-01-m10-b-size.json) (the builds' sizes, for B3) and [`perf/results/2026-11-01-m10-b-against.json`](../perf/results/2026-11-01-m10-b-against.json) (the base against M10's parent, for B1); the cost's measurement is part D's.

**Surprises:**
- The base's cells' padding is `px_2`, which is 0.5 rem, while its layout counts a fixed 16 px for both sides (`CELL_PADDING`). At the web's 16 px rem they agree, so nothing had shown it. `density` draws its padding in px, the number its layout and its tooltip's cut test count, so at another rem the default draws 2 px narrower a side than the base. One `sort` test read the base's `0.5rem` from the header cell's style and failed in the all-on run.
- The spec said every scaled length is rounded to whole px, and the base's own estimates aren't whole (7.5 px a character: a 1,000-row gutter is 61.5 px). Rounding at the default would have moved every column and fixture pinned without the feature. A scale of exactly 1 has to leave the base's numbers alone.
- Twenty 4.8 px advances shaped at 8 px sum to a hair over 96, so `resize`'s fit, which adds the pixel's slack and rounds up, gave 108, not the 107 the arithmetic said. A test of a shaped width takes its expectation from the shaping, not from the advances multiplied out.
- Putting a new text size in effect at once laid the columns out by the old font's advances, and render laid them out again by the new one: with `pin`, the run could move and move back between the two. The code review caught it; a new text now leaves the glyphs stale and lays out once, in render.
- The text size has to be set on the state's root, not the element's, so it's resolved in the same render that reads the font; the tooltip under it keeps the theme's size only because gpui-kit's `Tooltip` sets `text_sm` itself.

## M10: `density` (part C, 2026-11-01)

**Results:** [`perf/results/2026-11-01-m10-c.md`](../perf/results/2026-11-01-m10-c.md) (the browsers' checks, `number_px` from Chromium, and one run of `perf.ts` at the dense default and the control).

**Surprises:**
- The spike's throttled timeout wasn't the fling. Playwright resolves a wheel before the page handles it, so when the last of the scroll's wheels resolved, the dense table still had seconds of them queued; the rest's test passed on a filled frame mid-scroll, Home went to the top, and the queued wheels took it back down. A rest has to be the view filled *and* quiet.
- A one-millisecond `waitForFunction` can time out before it ever evaluates: a recheck written that way failed every rest. The recheck reads the probe directly.
- At the dense default the narrow shape's 11 columns all fit in 1,440 px, so `pin`'s smoke check had no sideways scroll to test; and the host's dense default sets a width on every float, so `resize`'s check read them as widths set by the drag. Each feature's checks had assumed the base's layout without saying so.
- Chromium's advance is exactly 0.6 em at every size tried, 6 to 24 px, so the provisional `number_px` stood; only the f32 layout's noise (185.00001525878906 px for 185) needed rounding off.
- Waiting for quiet fixed the rests and broke the readings: the 300 ms spell sat inside every traced window, and the code review saw its idle rAFs diluting the late share (the dense narrow throttled scroll read 56% late, 74% once the window ended at the last frame). A wait added to a measured window is part of the measurement.
- The wide shape's right-aligned floats didn't catch a padding 2 px too wide: their ink ends inside the check's 1.5 px slack. The narrow shape's left-aligned text did.

## M10: `density` (part D, 2026-11-01)

**Results:** [`perf/results/2026-11-01-m10-d.md`](../perf/results/2026-11-01-m10-d.md) (the bytes, the control against the base, and five settings of the wide shape).

**Surprises:**
- The sideways fling the spike saw fall behind at 1,128 cells keeps the display's rate there (58.7 frames a second, 99% of rAFs). The spike counted its frames over a window that ran past the last frame presented; counted to the last, it never fell behind. Only the vertical moves lose the rate.
- At the same 1,128 cells a vertical scroll's frame costs a third more than a sideways fling's (20.96 against 15.64 ms). Cells on screen alone don't set the cost; what a move brings in does. The dial's curve is the vertical one.
- The edge is sharp and noisy: at 663 cells one run of the fling presented 58.8 frames a second and another 43.6. Its median is a mix of runs that held and runs that didn't, decided by the p95 frame touching 16.7 ms, not the p50 (11.77).
- Once the table falls behind, per-frame work stops being a cost per cell: a frame drawn every other rAF takes two steps of input, so 840 cells read 17.99 ms where the line through the settings that kept up says ~14.3.

## M11: the flash's frames (part A, 2026-11-04)

**Results:** [`perf/results/2026-11-04-m11-a-spike.md`](../perf/results/2026-11-04-m11-a-spike.md) (a profile of a flashing frame, and the cells' text drawn four ways).

**Surprises:**
- The flash wasn't the cost. A flashing frame with no cell text drawn is 5.8 ms throttled; with the text, 20.2. The milestone asked how to make a flash-only frame cheap, and the answer is making every frame cheap.
- A shaped line paints inside a layer of its own, and every layer is a search of the scene's `BoundsTree`, whose short cut only works when the new bounds meet the last ones inserted. A table's cells never meet the cell before them, so ~300 searches a frame took a fifth of the main thread throttled.
- GPUI's view cache wouldn't have saved it: a cached view's replay inserts every primitive and layer into the tree again.
- The release profile strips the name section (`strip = true`), so a profile of a release build reads `wasm-function[9392]`. A spike that profiles builds with `CARGO_PROFILE_RELEASE_STRIP=none` and `wasm-opt -O2 -g`, and compares its variants only with each other.

## M11: the flash's frames (part B, 2026-11-04)

**Results:** [`perf/results/2026-11-04-m11-b-screens.md`](../perf/results/2026-11-04-m11-b-screens.md) (174 screens against M11's parent, and the control).

**Surprises:**
- GPUI's "post-layout absolute edge rounding" never moved a cell here: every length is rounded to device pixels before layout (`to_taffy`), and the region's origin sits on a device pixel, so rounding each cell's left, top, width, row, and padding on its own was the whole of it. The element matched the `div`s to the pixel at its first build, fractional scrolls included.
- WebKit's wheel moves whole pixels, so a wheel can't put its row top or `scrollX` off the pixel; a 5 px thumb drag lands the top at a fraction of the rows (`scrollX` stays whole there).
- The narrow shape's columns at their kinds' widths cut nothing: neither cut was on any first screen. The reference screens narrow two columns with `resize` to put both on screen.
- GPUI's middle cut of an 8-digit integer in a 4-character column leaves "2…", the front alone: a test that expected both ends was asking more of GPUI than the `div`s got.
- A test that renders the state without the `TallTable` element draws its cells at the inherited 16 px, not `text_sm`: the element reads the text style as the `div`s did, so the test's shell sets the size `TallTable` sets.

## M11: the flash's frames (part C, 2026-11-04)

**Results:** [`perf/results/2026-11-04-m11-c.md`](../perf/results/2026-11-04-m11-c.md) (the flash's feed at three rates, the base against M11's parent, `custom-cells`, `pin`, and `density` re-read, the bytes).

**Surprises:**
- The cheaper text moved `density` most. At 1,128 cells the wide scroll presented ~30 frames a second on the earlier base and now holds the display's rate (58.7), ~3.8 µs a cell scrolling where it was ~14 (a fling's cells cost ~7–9): most of a cell's cost was its `div`, not its glyphs. The Limits line about ~460 cells was the old drawing's.
- With the flash on, the main thread is still ~70% busier than without it, yet no frame is late at any rate. The extra time is the flash drawing every frame, not the feed: the flash lands fewer batches than the same feed without it (30 refreshed frames a second against 37), though twice the parent's 15. A frame that fits doesn't make a fading flash free.
- The size script's `--against` gate failed by design: it guards a feature milestone's base, and this milestone's job was to change the base (+3.4 KiB after wasm-opt). A check written for one kind of milestone reads as a failure in another.
- The close was planned at 4–5 hours of quiet machine and ran in about an hour by re-reading only the features that draw through the changed path. The first write-up borrowed the parent's throttled frames from M10 (another gpui-kit) and its reference flash from the spike (another optimization level); the code review caught both, and the same-session runs took 12 minutes. A borrowed baseline saves less than it costs in caveats.
- The reference flash's latency spread stayed at 13–15% on a re-run, from one low run each time, while the medians agreed within 1%: a spread over the gate isn't always noise to re-run away; read the runs.

## M12: `format` (part A, 2026-11-04)

No results note: the research measured nothing but the font's advances and two formatters' rounding, both in the research section.

**Surprises:**
- The canvas's decimals are per instrument, not per column (`toFixed(px < 10 ? 3 : 2)`), so one price column holds `9.420` and `84.21`. The ask read as a column's setting; reading the canvas's code, not its picture, found the page hook it needs.
- `Intl.NumberFormat` can't be the DOM side's formatter even with `roundingMode: 'halfEven'`: V8 rounds the shortest decimal, so `0.005` at 2 is `0.00` where Rust's exact rounding writes `0.01`. And `toFixed` rounds an exact tie up (`1.125` → `1.13`, Rust `1.12`). The contender's `BigInt` rounding, written for `fit_float`, is the one that matches.
- A count of characters, which `fit_float`'s budget is, can't say whether a formatted text fits: `%` is half again a digit's width and `,` under half.

## M12: `format` (part B, 2026-11-04)

No results note: part B builds and tests natively, and its one measurement is B1's size run (`perf/results/2026-11-04-m12-b-size.json`); part C measures the cost.

**Surprises:**
- The research's "the font shapes a format's characters at their advances' sum" was nearly true: IBM Plex Sans kerns `e-` 0.01 em wider (a negative exponent), and `.e`, `,e`, `e.`, `e,`, which no format writes. The rule's pixel, put there for `fit_float`'s rounding, absorbs it; the check had to be run with the web's own shaper (cosmic-text), since the test app gives every character 0.6 em.
- The test app's 0.6 em advance reads as 8.400001 px, not 8.4, so a fit's `ceil` lands a pixel wider than the hand sum (144, not 143). Tests take expected widths from the table's own advances, not a typed 8.4.
- A refactor that only moves code changes the base's bytes: `text_width`'s body moved into a shared function cost the base 168 bytes after wasm-opt (smaller), and a `let cut = …; if cut` in place of the base's `if …` another 8. Each was found by bisecting base builds in a worktree (a build each, two minutes); the base's own lines are now kept as they were, the feature's beside them.

## M12: `format` (part C, 2026-11-05)

Results: [`perf/results/2026-11-05-m12-c.md`](../perf/results/2026-11-05-m12-c.md).

**Surprises:**
- Formatting made the wide shape's frames cheaper, not dearer: 0.4–0.8 ms at the reference run, a quarter throttled, where the wide scroll stopped dropping frames. The base writes a float in as many characters as its column holds (12 at 120 px) and the format in 5 or 6. A frame's cost goes with the glyphs drawn, and the format's arithmetic a cell is cheaper than the glyphs it saves.
- The advances part B estimated from the font natively were GPUI's on the web to every digit printed: the pin changed nothing. The step was still worth it: the fixture now rests on what Chromium draws, not on an estimate.
- The first version had the host read the advances itself, a copy of the table's calls. It passed every browser and would have kept passing after the table's reading changed; the code review caught it. A probe should report the component's own numbers, not a host's copy of how it gets them.
- A smoke check that judged its cells after a fixed wait passed everywhere and could still read a frame at the old width on a slow machine; waiting for the layout at the new width costs nothing, since the table publishes the layout and the cells in the same render.

## M13: `follow`'s `let_go` (part A, 2026-11-09)

Results: [`perf/results/2026-11-09-m13-a.md`](../perf/results/2026-11-09-m13-a.md).

**Surprises:**
- A size comparison that shared one cargo target directory between a worktree at the parent and the working tree read the two `follow` builds as identical, and then failed to build the working tree at all (`let_go` not found). The worktree's files, checked out after this tree's edits, were newer, so cargo's mtime check took the parent's build of the table as fresh for both. A tree measured against another needs a target directory of its own (as `size --against` does), or every source touched before its build.
- Most of the build's 2 KiB brotli is the bare host's script hook, not the call (the call +320 B after wasm-opt, the hook +2,725): the `follow` build had no hook before, so its first one brings the machinery (a `Closure`, a global, the entry into GPUI). A feature's added bytes in the bare host can be mostly the host's.

## M14: `copy`'s fixture (part A, 2026-11-12)

No results note: nothing measured. The build's check was a byte comparison of the `copy` build's wasm before and after.

**Surprises:**
- A tests-only control can still move the release build's code: its stand-in outside the tests (`Writer`, a zero-sized type whose methods are the rules, inlined) emitted nothing, but its `impl` block, placed mid-file, renumbered the file's later `impl`s in their mangled names, which reordered functions in the wasm: 1,673 bytes of the code section moved at the same size. At the file's end it renumbers nothing, and the shipped wasm differs from before only in 13 bytes, the panic locations' line numbers below the lines the turn gained.
- A table in a test window reads at the window's default size first: `add_window_view` draws before a test resizes it, so the fixture's 10-row source was read whole before a copy could find a page unloaded. The fixture's table opens at 0 rows and is given its rows once the window has its size.
- A rule written two ways isn't always the same code: the header's length passed to `least_bytes` as `|line| writer.bytes(line)` (a zero-sized `Writer` whose `bytes` is `len`) in place of `String::len` made `start_copy` 29 bytes smaller before wasm-opt and the shipped wasm 13. The review's fix for the `utf16-bytes` control there was dropped: the control is half-applied in a case no fixture has.

## M14 follow-up: `copy`'s fixture's known bugs (2026-11-12)

No results note: nothing measured. The build's check was a byte comparison against HEAD's.

**Surprises:**
- The rule the review dropped for its bytes went in for none: the header's length through a `Writer` method taking the `Option` (`header.as_ref().map(String::len)` inside, inlined) built byte-identical, where a closure at the call had changed `start_copy`. And two doc comments a line longer, on the tests-only `Control`, moved the shipped wasm by shifting the panic locations below them; kept to one line each, nothing moved.

## M15: `reorder` (part A, 2026-11-13)

**Results:** none (no spike); the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "`reorder`".

**Surprises:**
- `DataTable` moves its columns through the delegate, so a source that reads by column index reorders its own data. Here that would read every loaded page again for a gesture that changes no value. Keeping the order in the table splits a column's number in two, its place and its index, and the work was sorting the table's numbers into which follows the screen (selection, the pin count, copy's order) and which follows the column (page reads, flashes, the sort, the widths event). The sort needs no remapping at all, since it already names the column a source sorts.
- `DataTable` leaves its selection's index where it was after a move, so a selected column's selection lands on its neighbor. Its header drag and a selection drag can't share a header either; Google Sheets' rule (drag a selected range to move it) settles both and gives block moves for free.
- `pin`'s count, chosen so the drawn order stays the index order, turned out to fit a move across the edge better than `DataTable`'s flags: its refusal exists only because flags would go stale, and with a count the crossing is the pin gesture itself.

## M15: `reorder` (part B, 2026-11-13)

**Results:** [`perf/results/2026-11-13-m15-b.md`](../perf/results/2026-11-13-m15-b.md).

**Surprises:**
- The places-and-indices split stayed small: with the laid-out columns already in drawn order and each holding its index (`LaidOutColumn::index(place)`, the place itself without the feature), every hit test, `select`, and `pin` read as before, and the change was the dozen sites that read a page or a column's settings. Two the research didn't list: `resize`'s drag and `sort`'s pressed and hovered arrow, which a host's move mid-gesture would have moved onto the neighbor, held by index now.
- A control that only a few cases catch is at the mercy of steps placed later. The random test's moves, placed after every other stream so no draw changed, still made the default seed's one case that catches `HoldingWithoutEnd` pass: a placed `set_order` cleared the `Cells` selection its copy needed. The control was caught at 200 cases and under seeds 1 to 3 with the moves in; another constant for the moves' stream kept the default seed's catch. A control caught by one case in 48 is a thin net; the random test's controls don't count their catching cases.
- Invariant 5 could check the drawn cells' columns only because the cells' text element already records what it drew in the tests (`drawn_text`); its recorded column had to stay the column's index under the control that reads by place, or the check would have compared the control with itself.
- M14's lesson came back in another form: a new `impl` block for a method the base also builds (`LaidOutColumn::index`, the stand-in), placed above `column.rs`'s other `impl`s, left the base the same length after wasm-opt but 1.1 KiB more brotli, its functions reordered by the renumbered mangled names. A stand-in that builds in the base goes at its file's end from the start; a size run that reads "0 after wasm-opt" with brotli moved is worth a byte comparison before calling it noise.


## M15: `reorder` (part C, 2026-11-13)

**Results:** none (nothing measured; part E measures the drag).

**Surprises:**
- The gap and the move had two pictures of the run: the gap goes by the run drawn (the pointer's side of the edge), the move by the host's count. They agree until the half-width cap cuts the run; there the pointer's side made `move_columns_pinned` refuse a move whose line was drawn. The gap now passes the pointer's side only at the count's end, and shows only where its move changes something.
- Escape needed no key context switched on for the drag: GPUI hands a propagated action's key to the next binding that matches, so a binding that wants the key only sometimes propagates the rest of the time.
- The fixture's controls name cases, and four gap cases first had the move cases' names (`into-the-run`, `pin-in-place`, …): in a build without `pin` the `no-edge-gap` control "passed" the move case of the same name. The controls' test now refuses a name used twice.
- Every new window test passed at its first run, so each was checked against a mutation of what it covers (Escape never cancelling, the threshold inclusive, no selection at a release that didn't drag, a frame at every pointer move, the wheel not finding the gap again, the pointer's side ignored, the side always the pointer's): each mutation failed its test, after two first tries that mutated nothing (a no-op edit, and the wrong file).
- The code review found what the window tests couldn't have asked: a release whose own x picked another gap than the line drawn, a line left stale by a host's `set_pinned`, a right button's release dropping the block, and Escape's clear undone by the release of a press that hadn't dragged. Each now has a test that fails without its fix. And the test helper draws every frame whatever was asked, so "a frame asked for" is read from the table's notifications, not from what was drawn.

## M15: `reorder` (part D, 2026-11-13)

**Results:** none yet (the smoke check isn't a measurement; part E measures).

**Surprises:**
- A build's features list names what was asked for, not what it turns on: a `copy` build has `select` on, but the smoke check's `select` flag reads `build.json` and was false, so the reorder run pressed a header without selecting it first, and the table did as it should with `select` on: drag-selected. It looked like a drag that failed to start. The reorder check counts `copy` as `select`; the other features' checks still skip their `select` steps on a `copy` build.
- gpui-pre-web counts clicks with `Date.now()` when it handles each press, not the event's time, so the 400 ms double-click window can't be waited out for sure by a script on a busy machine. A press that selects a header and the drag's press that follows land 8 px apart instead, past its 5 px.
- The drawn cells' check needed the source's exact values in a `reorder` build (the host's `__tallTableExact`, built only with `copy` or `sort` before) and its drawn cells (`?probe-cells`, likewise): both now build with `reorder` too, in the host only.
- The code review found what the browsers couldn't: `set_columns` reset the order without an event, so the bridge's published order would go stale in a host that loads a new list after a move (Tycho, once it adopts). The bare host never calls `set_columns`, so no smoke run could show it; it's now an event, with a window test that fails without it.

## M15: `reorder` (part E, 2026-11-13)

**Results:** [`perf/results/2026-11-13-m15-e.md`](../perf/results/2026-11-13-m15-e.md)

**Surprises:**
- A reversed order isn't the same screen: the narrow shape's columns differ in width, and reversed one more fits at the left (308 cells against 280), so its segments read 3–6% over the base for the drawing alone. The wide shape, every column alike, is the clean read of the order's own cost: none. An order's cost has to be read where the order changes nothing else on screen.
- The bump's cursor write on every mouse and scroll event, flagged as a risk to the drags, costs nothing a frame shows, at 0.9.1 against 0.9.0, in either profile. The throttled wide resize drag's late frames, which looked like the bump at first (3.9% against 0%), are a per-run coin toss in both versions (clean, or 6–44% late, at the same work): ten runs can't separate them, and the work can.
- `perf.ts` records gpui-kit from the tree's lock, not from the build it serves, so a build from another commit served in its place is labelled with this tree's version. The 0.9.0 files were corrected by hand; a script that serves another tree's build would read its own `build.json`'s version, as the observatory's metric scripts do (`wasmCrateVersion`).
- The narrow reference scroll moves with its place in the session: 4.01 ms for the base at 0.9.1 and 4.38 for the base at 0.9.0 three runs later, the same table code, a spread of ~0.4 ms across places, wider than within one run of ten. Reading a feature against that spread, not against one base run, is what kept `reorder`'s +0.31 there from reading as a cost.

## M16: `clicks` (part A, 2026-11-16)

**Results:** none (research only, no spike).

**Surprises:**
- The feature drafted as `context-menu` and Kirkwood's "press reported" turned out to be one event in three kinds, so the draft's name went: a plain press isn't a menu. A request filed as a draft beside a planned feature is worth reading against that feature's spec when it opens.
- The browser was never in the way: gpui-pre-web swallows the canvas's `contextmenu` and passes the right button through, and gpui-pre's portable gesture recognizer already makes a touch's 500 ms hold a `LongPressEvent`, which gpui-kit's `ContextMenuExt` opens on. What the web adds is a Mac browser's Ctrl+click arriving as a left press, which `ContextMenuExt` doesn't treat as a right-click.
- `DataTable`'s `SelectRow` fires on every click, the same row or not, so Kirkwood's ask is `DataTable`'s behavior that `select`'s change-only `Selected` dropped. The fix is a separate event, not a change to `Selected`, whose hosts mirror the selection and shouldn't hear a no-op.
- `ContextMenuExt` works round the table only because the table's right-press listener is the inner one in the bubble phase and never stops propagation: the menu's builder is deferred and reads the target the table set. The rule "never stop a right press" is load-bearing and gets a window test.
- The code review of the spec found what reading `DataTable` and gpui-pre-web hadn't settled: `click_count` counts every button's presses, so a double press has to be the table's own count; a Mac browser's right-click (Ctrl+click) is another system's add-to-selection gesture, so it became a host's setting; the scrollbars stop only their left presses and don't occlude, so a right press there would have hit the cell beneath; and a second button pressed during a drag is a `pointermove` in a browser, never a press. A spec for input reads the platform's event path to the end, not only the library's handlers.

## M16: `clicks` (part B, 2026-11-16)

**Results:** the size check, [`perf/results/2026-11-16-m16-b-size.json`](../perf/results/2026-11-16-m16-b-size.json) (a check, not the cost: part D measures).

**Surprises:**
- gpui has no element listener for a long press: `ContextMenuExt` registers a window listener and checks a hitbox of its own, so the table does the same, on a canvas that is the root's first child. Its hitbox's place decides who gets the press: first, it sits under the bands and arrows, which occlude it, so they keep their long presses without a check of their own beyond the stop a host's menu needs.
- `select`'s hit test reads a header's cell, not its column, so with no rows a header press found nothing and would have been reported as a blank. Nothing in the spec's checks caught it; a mutation of the fallback (`header_place_at`) did, and it got a test.
- Every window test passed on its first run, so the evidence that they test anything is the mutations: fifteen, one a rule, each failing at least one test. Two failures on the way were the tests' own: a band pressed after its fit had moved it, and an arrow's "sorted" control over a source that refuses every sort.
- The code review found a long press's other half: gpui-pre's recognizer turns a long press nobody claims into a tap when the finger lifts, so a host with its own menu would have had its selection replaced by a press the reader never made. Claiming is preventing the default, which would also stop a host's `ContextMenuExt`; the table drops the tap instead. The tests had sent long presses but never lifted one.
- GPUI focuses a `track_focus` element on any button's press by itself, so the table's own focus on a right press was redundant and can't be held off during a drag; only a long press, which isn't a press, needs the table to focus.

## M16: `clicks` (part C, 2026-11-16)

**Results:** none measured (the smoke check, in `PLAN.md`'s C1).

**Surprises:**
- The open question had a one-line answer in source: gpui-pre-macos turns a Ctrl+left press into a right press, and gpui-pre-web doesn't, so the same GPUI app opens a `ContextMenuExt` on Ctrl+click on the desktop and not in a Mac browser. The browsers agreed on the press (button 0 with Ctrl in all three) and differed only in the `contextmenu` they fire for it (Chromium and WebKit one, Firefox none), which gpui-pre-web swallows anyway.
- The narrow shape's 11 columns run past the 1440 px view, so the blank past the last column, which every window test had room for, didn't exist in the browsers until the run widened the view: a target the native tests sized for themselves has to be found again on the real page.
- A long press needed no touch emulation in Chromium: CDP's touch events alone reach gpui-pre-web as touch pointers, and the tap that follows was dropped as part B's fix says. Firefox and WebKit can't be driven to one, so a touch device stays a manual check.
- Every check passed on its first run in all three browsers, so the evidence is a mutation (the bridge's double press published as a press), which fails every double press.

## M16: `clicks` (part D, 2026-11-16)

**Results:** [`perf/results/2026-11-16-m16-d.md`](../perf/results/2026-11-16-m16-d.md)

**Surprises:**
- The cost part B worried about, a canvas, a hitbox, and a window listener on every band and arrow, doesn't show: at ~10 headers a view, `clicks,resize,sort` reads within `resize,sort`'s spread in every segment and the drag. A per-element listener is cheap at a header's count; it would be worth re-reading only for something drawn a cell.
- The base moved 0.22 ms between the session's first and last runs (the sideways fling 4.54 → 4.32), more than any difference the feature shows. Running the base at both ends of the session is what makes a "no cost" reading honest; one base run would have put `clicks`' sideways fling at +0.04 or +0.26, depending on which.
- The size the PLAN expects for a feature isn't settled at its own part: `clicks`' build grew from +7.4 KiB after wasm-opt (part B) to +11.4 once part C's bridge arm and the host's published click were in, and brotli read +1.2 against part B's −0.1, both under its swing. The cost on the final build is the one to quote.

## M17: `group-headers` (part A, 2026-11-16)

**Results:** none (research only, no spike).

**Surprises:**
- `DataTable`'s groups are spans by place, and `move_column` moves the column but not the spans, so moving a column changes its group under it. A model that `reorder` (places and indices) settled for every other setting settled this one too: the group goes on the column.
- The hit tests needed no change for the bottom row: each already finds the header as "the row above the body", so a taller header leaves them right. The layers drawn at the header's full height (the arrows, the bands) are what move.
- Nothing waits on it. Its first real use is Tycho's `STRUCT` columns, which draw as `<struct>` today and would need the engine to flatten them first. Being last in the order, it was planned from `DataTable`'s inventory, not from an ask.
- The code review found the spec had put `pin`'s edge in the wrong layer: cutting the runs at the edge made them stale whenever `repin` moved it (three paths skip `lay_out`), and let the table's own drag lift half a group. A group is the columns' fact, and the edge only the frame's. A spec reads each input's every writer, not only the one it names.

## M17: `group-headers` (part B, 2026-11-16)

**Results:** the size check, [`perf/results/2026-11-16-m17-b-size.json`](../perf/results/2026-11-16-m17-b-size.json) (a check, not the cost: part D measures).

**Surprises:**
- The spec put the group cells on the layout probe, and the layout is reported only when it changes. But a cell's cut and its label follow the sideways scroll, so every frame of a sideways scroll would have re-sent the whole layout, 500 columns in the wide shape, to JS. The code review caught it. A probe field that follows the scroll goes in its own event, not beside fields that stay still.
- Two of the `pin` window tests' hand-written expectations were wrong, and the code was right: a group's scrolled half is cut at the run's edge, not at its first scrolled column; and a pinned band's drag stops at half the view, so it can never unpin a column. The release that moves the cut had to come from a narrowed pinned column letting one more pin.
- The milestone-term check reads `G1` as a milestone ID, so the host's group labels are `g1`, `g1.2`. A label scheme for test data has to clear the repo's own lints.
- A `group-headers` symbol check run by hand found no markers, and that suggested the size script's control would fail. Built as the script builds it (`CARGO_PROFILE_RELEASE_STRIP=false`), both modules were there. A symbol check is only as good as the build it reads.
- Mutation testing found one equivalent mutation and one blind spot. The equivalent one: cutting the pinned cell at the edge or at the cells' width is the same, since the edge is clamped only to the cells' width. The blind spot: a group cell's right border is drawn, not recorded, so no native test sees it. The smoke check's screens (C3) are its check.


## M17: `group-headers` (part C, 2026-11-16)

**Results:** none (no measurement: the presses' checks, the soak, and the smoke check in three browsers).

**Surprises:**
- The group rule is literally `reorder`'s rule one level up. `reorder::gap` was rewritten to run over a list of siblings instead of the columns, and `reorder.json` passed unchanged with every column its own sibling. Twelve hand-computed gap cases passed the first time.
- One feature constrained another's checks: the bare host groups its columns by default, so the smoke check's `reorder` runs began failing in a `group-headers` build. The narrow shape's columns 3–4 are now held inside `g1.2`, which is correct. A feature that limits an interaction changes the setup of that interaction's existing checks, not only its own.
- The random test's setters lay out at once but draw only at the next `Frame` step. A check that the drawn group cells match the runs is only true after a draw, so it runs at frames and drags.
- The mutation run found a check that couldn't matter: `header_place_at` skipped group cells, but each of its callers had already found the group. It also found a test that the all-on run never built: a `cfg(not(feature = "reorder"))` test is skipped by the very run mutation testing uses. Unmovable columns let the test run in every build.
- Neither fixture had pinned `reorder`'s answer with every column pinned and the pointer right of the edge (none). The siblings' fallback ("right of the parent, its last gap") would have changed it silently.

## M17: `group-headers` (part D, 2026-11-16)

**Results:** [`perf/results/2026-11-16-m17-d.md`](../perf/results/2026-11-16-m17-d.md)

**Surprises:**
- Against the base, a grouped table reads cheaper per frame (the wide fling 4.26 ms against 4.39). The two group rows take two body rows, so the frame draws 7% fewer cells. Only the same build at `--groups 0` and the cells drawn show what the header costs: about what those cells would have, ≤ ~0.07 ms. A feature that changes the viewport's shape needs a control at the same shape, not just the base.
- Part C's code never reached the `group-headers` build alone: the presses, parent rule, and gaps compile only with `select`, `reorder`, or `clicks`, so a host that only labels its columns pays part B's +7.6 KiB to the byte. Part C's rewrite of `reorder`'s gap over siblings did grow `reorder` alone, by 1.1 KiB after wasm-opt. B1's size check compares only the base, so a feature's milestone can change another feature's build without any check noticing; the size run's per-feature list against the last one does catch it.
- A group dragged costs what a column does. A 10-column preview over three header rows reads 3.98 ms against the column's 3.91–3.97: the preview's work is in moving it, not in how much it carries.

## Hardening 2: the features since the first, together (part A, 2026-11-16)

**Results:** none: an audit and a spec, nothing measured. The findings are in [`milestones.md`](milestones.md), "Hardening 2".

**Surprises:**
- The two kinds of bug the audit was sent after (an index where a place was meant, a press reading the last frame) turned up once between them: a band's press. The other findings were a third kind nobody had named, state kept by row. A sort clears all of it, since a sort is where "every row index changed meaning" was thought through; `set_rows` cutting rows is the same event for the rows it cuts, and clears only some (the selection's rows and cells, the copy), not the mark, a flash, a `Columns` range's rows, or the tooltip.
- A tooltip is state too. Decided once and kept until the pointer moves, it showed the old value over a cell `live` had redrawn. It predates `live` and no feature since looked at it, because nothing about it is in a feature's module.
- GPUI's test app can't dispatch a press against a stale frame: in test mode it draws every dirty window when an update's effects flush. A spike that moved the columns and pressed a band with no draw between passed for that reason, not because the press was right. This kind of bug is found by reading and tested by calling the press inside the update, and the random test can't reach it however it grows.
- Features are gated in pairs far more than `all(feature = …)` shows: 10 pairs by that, 30 once a feature's `cfg` inside another feature's module counts. `just tall-table test` runs three pairs.

## Hardening 2: the features since the first, together (part B, 2026-11-16)

**Results:** [`perf/results/2026-11-16-hardening-2-b.md`](../perf/results/2026-11-16-hardening-2-b.md)

**Surprises:**
- It found the three it had to in its first two runs, and then three the audit hadn't: a second press on a band during a resize loses the first drag's widths event, a move with no button ends one drag of two, and the hover outlives a row `set_rows` cut. The first two need a release that went unseen, which no window test ever sent: every test that presses also releases. The third is finding 1's `set_rows` half, which the research said the test couldn't reach: it needs no tooltip, only a pointer left over a row.
- Placing steps instead of drawing them, the rule that keeps every old case's draw, broke proptest's shrink. A placed step's place comes from the draw's length, so every step proptest dropped moved every gesture, and a shrink ran 20 minutes to leave 216 steps. Shrinking the case as run (steps left out while the same invariant fails) gave three to six steps in seconds. The rule had been paid for since `pin`; nobody saw it until a case needed its placed steps to fail.
- Six gestures a case replace nothing that needed volume. `DragColumns` gave ~190 whole header drags a run; the gestures gave one that moved a column, and `group-headers`' gap control passed every case. A free draw is for reaching timings nobody thought of, not for the drags a control counts on.
- The invariant as specced couldn't see the finding it was written for: "every drag ends" holds when a drag ends too soon. It needed its other half (and at no other button's release).
- A layout clamps a set width as it reads it, so an unclamped drag never shows in a laid-out width. The control for "the widths are within their least and most" passed until the check moved to where the width is written.
- A pair's clippy run takes a second: 89 builds in under two minutes. The pairs had gone unchecked since `follow` for the cost of a run nobody had timed.

## Hardening 2: the features since the first, together (part C, 2026-11-17)

**Results:** [`perf/results/2026-11-17-hardening-2-c.md`](../perf/results/2026-11-17-hardening-2-c.md)

**Surprises:**
- Half of a decided fix looked like it had nothing to do, and was left out, wrongly. `set_rows` was to undo the tooltip's decision; with the hover cleared when its row is cut, a hovered row that's left seemed to keep its page. Without `live` it doesn't: a short last page that grows is forgotten and read anew, and the tooltip stood over a placeholder. The code review found it; the all-on run and the flash fixture, both `live` builds, couldn't. A fix in base code needs its test in the base build.
- With every exclusion gone the random test passed at its first run: the seven scenario tests and the cases agreed on each fix. The finding the test couldn't reach (a band's press by its drawn place) was also the one whose fix changed a function's meaning, from a place to an index, so its test is the same call with the same number, failing before and passing after.
- A promise read closely was narrower than the test first written for it. "A context press does nothing" during a drag is about what the table reports and selects; the press still reaches a host's `ContextMenuExt` hung round the table, which opens its menu over a resize (a native host's only: a browser sends no second press during a drag). Left as it is and listed in `PLAN.md`'s open questions.
- `Sheet::open` helpers assert their own geometry (a viewport of 20 rows), so a feature that changes it (group rows) can't be given at open: the grouped columns go in through `set_columns` once the window is sized.

## API review: the public API, with `sort`'s keys (part A, 2026-11-17)

Results: [`perf/results/2026-11-17-api-review-a.md`](../perf/results/2026-11-17-api-review-a.md).

**Surprises:**
- The source didn't say what was public. 65 items were `pub` inside private modules (`PageCache`'s whole API), so listing the surface by `grep pub` gave twice the real one; `unreachable_pub` is what makes the list readable, and it isn't in clippy's default set.
- The types the review was asked about (`Sort`, the probes) already followed the guides. The gaps were in the ones nobody named: `TallTableEvent` isn't `#[non_exhaustive]`, though every feature adds a variant to it and Cargo unifies features across a build, the case `ClickTarget`'s own doc argues.
- The docs' links are checked per build too: a doc that links another feature's item is a broken link with that feature off, and no recipe built rustdoc. Fixed by hand from the no-feature and all-features builds, six were left in single-feature builds, two of them in sets the apps build; the code review found them, and `pairs` builds rustdoc at every set now.
- The break's costs were listed from a grep of each name's callers, and the code review found three it missed: a private method already named `set_selection`, the bridge's match on `ClickKind`, and a fourth `set_sort` caller. A cost table is checked by compiling the change, which part B does.
- `sort`'s break is cheaper than the note under "Candidates" assumed: two sources implement `TallTableDelegate::sort`, and the DuckDB engine isn't one of them.

## API review: the public API, with `sort`'s keys (part B, 2026-11-17)

Results: [`perf/results/2026-11-17-api-review-b.md`](../perf/results/2026-11-17-api-review-b.md).

**Surprises:**
- A list in a signature is a promise every implementer has to keep at once. The two real sources took the first key and dropped the rest, which compiled, passed every test (the table sends one key), and would have sorted by one column under a `Sorted` naming two the day the table sent two. The code review found it; a source refuses what it can't sort by whole.
- The table's own refusal of two keys had a debug assertion, copied from the refusals beside it. Those are a host's mistakes (a column that isn't there); two keys is the API's own shape, and a host that tries it and falls back would have panicked in a debug build.
- The behavior fix feared to reach the base didn't: the context press lives only in `clicks`, so stopping it during a drag is `clicks`' code alone (+0.1 KiB there). The four window tests that already said "a context press during a drag does nothing" were each one assertion short of saying it reaches no host.
- Brotli isn't a measure of a change this small: builds whose wasm-opt size didn't move a byte moved by up to 2 KiB either way in brotli, and `sort`'s, which grew 0.7 KiB after wasm-opt, shrank 1.2 KiB. The size after wasm-opt is the reading.
- A lint that fails at its first stale file hides the steps after it. The observatory's stopped at a theme header left by the gpui-kit bump, so its clippy and tsc had to be run by hand to know this change passed them.

## The late frames in the throttled wide fling (2026-11-17)

Results: [`perf/results/2026-11-17-late-frames.md`](../perf/results/2026-11-17-late-frames.md).

**Surprises:**
- The open question asked what was slow in the slow frames, and most late frames had no slow frame. Three in four were a frame that fit the refresh (~14 ms throttled) with a page read's task beside it; the question had been read from work per frame, which can't see a task outside a frame.
- The work was the measuring host's. 95% of those tasks' time is the bare host's source building a page on the main thread, the table's landing 3%. A host made to keep the table's numbers its own (pages from memory, no worker) put its own cost in the one metric that reads the main thread between frames.
- `follow`'s build did differ, in every run, and not in the table: the host's source with `live` built keys each row by its version, ~1.3 ms more a page. Four milestones had compared the table's code on that path and found nothing, rightly.
- A run's late share isn't one distribution. About one run in six, in every build, draws on half its frames and reads 0% late; the rest read 2–11%. A median of 10 moves by points with how many of those it holds, which is the difference the earlier notes recorded.
- The release build's wasm has no names, and a named build's bindings differ from the stripped one's (the closures' names), so swapping a named wasm under the shipped page fails; the named build is bundled whole.


## M18: `replace_rows` (part A, 2026-11-18)

**Results:** [`perf/results/2026-11-18-m18-a-spike.md`](../perf/results/2026-11-18-m18-a-spike.md) (a filter's count against its first page, native DuckDB).

**Surprises:**
- The count the PLAN feared would arrive late never does in memory against the first page in the source's order, which scans the same rows; only a page read with no `ORDER BY` beats it, and by much only for a costly predicate (the global search's, by 309 ms). On a Parquet file paged by row-group range it does arrive late for a common filter (10–30×), but every page after the first needs the matches' row numbers, and writing them gives the count. An estimate would buy only the first page.
- A rare filter turns it round: its first page is the slow one (the whole file scanned for fewer than a page of matches), and a page read as a range of row numbers spans the whole file. How a filtered Parquet file pages is the engine's own research, not settled by the table's call.
- The race `sort` rejected leaving to a host is smaller than it looked: the cache already drops every answer to a read sent before a reset, so a late swap can't store a stale page. What's left is a mixed frame between the swap and the call, which one update rules out.
- Keeping the sort through a reset needs the table to tell the new source, and telling it when the update ends rather than at the call is what makes `set_columns` and `replace_rows` agree in either order. The review of the decisions (Claude Web's) caught the arrow over unsorted rows that leaving it to the host allowed; the code review then found "either order" broken by `set_columns`' own reset when the sort's column is gone, and a refusal that would have reset the view a second time. A spec's promise across two calls is read through each call's existing paths, not only the new one.

## M18: `replace_rows` (part B, 2026-11-18)

**Results:** [`perf/results/2026-11-18-m18-b.md`](../perf/results/2026-11-18-m18-b.md) (the base's size split by build, the random test's controls over seven seeds).

**Surprises:**
- Deferring `set_columns`' whole reset to the update's end, part A's way to make both orders with `replace_rows` agree, undid whatever a host did after it in the same update (a jump, a selection, a copy). Only following needed the wait; the rest of the reset runs at once. A rule for an order of two calls is also a rule for every call after them.
- Moving the reset's plan into the reset quietly broke a rule its old caller kept: `sort` planned the reads after emitting `Sorted`, and the shared reset planned them before. GPUI runs effects in order, so where `cx.defer` sits beside `cx.emit` is the order a host's subscriber sees, and the code review read it there.
- The replaces, placed after every other stream so no case's draw changed, still cost four control catches across seven seeds, and three SHA-512 words cost the default seed one: a step that forgets every page forgets the copy or the stale page a control waits on. The precedent held (another word for the stream); the counts across seeds say what a constant can't.
- The base build "unchanged without a caller" held to 0.1 KiB, but the bare host's base grew 11.7 KiB: 2 for the call, the rest the host's hook glue and its source's strided path. Reading the call's cost took three builds of the base, not `size`'s one number.
- A mutation that passes isn't always a missing test: one test checked a grown tail, which a reset that forgets nothing also reports; the other mutation didn't build. Each pass gets read before it's counted.

## M18: `replace_rows` (part C, 2026-11-18)

**Results:** [`perf/results/2026-11-18-m18-c.md`](../perf/results/2026-11-18-m18-c.md) (each build's bytes against the parent, each app's, `sort`'s click against the parent's build, the smoke check's replace run).

**Surprises:**
- The first build of the apps at M18's `src/` came out byte-identical to the parent's, Kirkwood's `sort` included. `rsync -a` had copied the files with their older modification times, so Cargo took the worktree's fresh build as current and never compiled them. Touched, the table compiled three times and Kirkwood came out 452 bytes larger. An A/B that copies files into a built worktree checks that the crate it changed recompiled before it reads "no change".
- The base build publishes no drawn cells: the cells probe is built only with `custom-cells`, `sort`, `format`, or `reorder`. The smoke check's replace run reads the frame probe's last row's first cell in every build, comparing the strided view with the whole source's view of the same source row, and compares every overlapping cell only where the cells are published. Turning the probe on in the base would have grown the base's bytes after they were measured.
- The control (the hook calling `replace_rows` without swapping its source) failed at the first target, as it should, but every target after it failed too: the host takes the whole count while the source is unstrided, so an unswapped source halved the count at each call. A control's first failure is the one to read.

## M19: `hide` (part A, 2026-11-18)

**Results:** none (no measurement: the research found no frame-work risk to spike; part C measures the frames).

**Surprises:**
- gpui-component 0.10.0's `DataTable` has no column visibility at all; its `visible_columns_changed` is the sideways scroll's range. The only model to compare with was TanStack's, which drops a hidden column from its leaf list and so renumbers what the table keeps by place.
- "Laid out at no width" is half a rule. The hit tests (`x < column.x + column.width`) skip a zero-width column for free, but the drawing tests are overlap tests, and a zero-width column strictly inside the view passes them: `Pin::visible`, `reorder`'s `shown`, and the base's `visible_columns` would draw its border, arrow, and band on its neighbor's edge, and count it as a unit for a drag's gap.
- The candidate's draft kept the flag across `set_columns` by name (`sort`'s rule) and also asked for a setter to give it back after `set_columns`, two sources of truth. Widths were the closer precedent: the host keeps them by name and hands them back on the builder.
- The code review found the hit tests' "for free" was half true too: `cell_clamped` falls back to the last place past every column, hidden or not. It also found that cancelling only a resize drag on the hidden column wasn't enough, since `repin` waits while any resize is held. Each site a spec claims needs no change gets read for its fallback path, not only its main test.

## M19: `hide` (part B, 2026-11-18)

**Results:** [`perf/results/2026-11-18-m19-b.md`](../perf/results/2026-11-18-m19-b.md) (the controls, the soak, every rule mutated, the host's hooks; part C measures the bytes and the frames).

**Surprises:**
- The random test found the spec's `resize` rule wrong within its first sweep. A hide cancelled a held resize drag by putting the column's width back to the press's, with no event; `SEED`s 3 and 6 failed invariant 12, because a `set_density` mid-drag had already told the host the drag's width. The drag now ends as its release would, as a second band press ends one (`docs/DECISIONS.md`, "Features"). A rule that undoes something silently has to ask who has already heard the undone state.
- `group-headers` needed no code. A group's cell spans its run's places' widths, and a hidden place's width is 0, so a partly hidden group spans its shown columns and a wholly hidden one has no visible part and draws no cell. `reorder`'s gap rule fell out the same way once `shown` took the width: a drop between shown A and B over a hidden H lands A, X, H, B.
- A negative control as a global static (a hidden column laid out at its width) would have raced the window tests that run in parallel. The control that broke the rule part A found (a zero-width column strictly inside the view passes the overlap tests) is `pin`'s `DrawnHidden`, dropping the width check from `Pin::visible`, a state field as every other control is.
- A mutation survived where the frame covers for the setter: `sort` forgets an arrow it no longer draws, so a test that draws before it reads can't tell whether the setter forgot it. A rule about the window between a setter and the next frame is read inside the setter's update.
- Part A's "a hide changes no selection" held for a range and broke for a cell: one selected cell whose column is then hidden is a selection no one can see, which the keys moved unseen and the copy wrote nothing of. The owner's rule, a selection with nothing shown is no longer one, had to hold at every path that makes a selection (the hide, `set_selection`, a key, `jump_to`), and each review found one more path: the first the hide, the second the keys and the jump with every column hidden, where "the nearest shown column" has none to give. A rule about what a selection may be belongs in the random test's invariant (15) before the paths are listed, not after.
- With every column hidden, which kinds were on decided what a key did (rows on: it moved a range; cells on: it did nothing, scrolling included), while a press already selected nothing. "Nothing is selectable" made the table answer one way whatever the kinds, and the keys scroll as with nothing selected.
- `pairs` belongs before the code review when a change adds a `cfg` naming two features (the table's `CLAUDE.md`): the root's "ask before a long run" read as "after the review" for it, and the third review caught that the pair builds hadn't run.

## M19: `hide` (part C, 2026-11-18)

**Results:** [`perf/results/2026-11-18-m19-c.md`](../perf/results/2026-11-18-m19-c.md) (the bytes alone and with every feature, each app's, the wide shape's frames with half its columns hidden, the smoke check's hide run).

**Surprises:**
- Hiding half the wide shape's columns changes nothing a frame shows: the shown columns are as wide as before, so the view draws the same 308 cells, and the 250 places at width 0 cost only a width test each among the visible ones. What a hide does change is the content's width, so the sideways fling covered half the distance in the same time.
- The scripts' count of visible cells (`visibleColumns`) is an overlap test too, and counted a zero-width column inside the view as drawn: part A's finding about the table's drawing tests held for the harness that measures it.
- `hide` costs less with every other feature built (+4.6 KiB after wasm-opt) than alone (+5.4), though its rules in `select`, `copy`, `pin`, and `reorder` compile only beside them. Alone, its brotli (+0.2) sits inside the ~2 KiB swing, so the all-on pair (+4.8) says more about what it carries.
- No app builds `hide`, yet every app's wasm changed: the same size to the byte, with 33–42 bytes differing in place, each a panic location's line number in the table's grown source files. "Unchanged" for an app reads as the same size after wasm-opt, and the bytes that differ are read before calling them noise.

## M20: `find` (part A, 2026-11-18)

**Results:** [`perf/results/2026-11-18-m20-a-spike.md`](../perf/results/2026-11-18-m20-a-spike.md); the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "Find (`find`)".

**Surprises:**
- A single "next match" query costs the whole scan however near the match: DuckDB's `min` (and `ORDER BY … LIMIT 1`) reads every row in range, so a match 252 rows down took 2.6 s on the asteroids and one 273 k rows down 51 s on Gaia. Windows doubling from 65,536 rows found the same matches in 0.1 s and 1 s. A term with no match still scans the whole file (47 s on Gaia), so a source's find must stop between windows on a cancel.
- Finding numbers is what costs: casting every column to text was 10–14× a single column's scan. Searching only text columns would have been the cheap answer, and would have missed what a reader sees.
- The table's exact text and DuckDB's `CAST(… AS VARCHAR)` agree on ordinary floats (both shortest round-trip, f32's own for a `FLOAT`) but not on exponents (`1e300` against `1e+300`), so "which cell is next" and "which drawn cell is highlighted" need a rule for who decides each.
- gpui-pre-web lets the browser have any key no action handles, so "a second Ctrl+F falls through" needs no work in the table: a host's handler that propagates is enough.
- The code review found the spec leaning on `jump_to` where it doesn't fit: `jump_select` picks the active cell's column, not the match's, and sets the jump's `marked` row. The step's start had the same blind spot: the current match outranked a reader's later key, and with rows only, a start from the landing's own row would find the same match again. "Reuse the jump" needed each of its side effects read, as `hide`'s "for free" did.

## M20: `find` (part B, 2026-11-19)

**Results:** [`perf/results/2026-11-19-m20-b.md`](../perf/results/2026-11-19-m20-b.md).

**Surprises:**
- A fold control can't fail on lowercase data. The random test's texts are all lowercase (`r12c3v0e1`), so "the test without the fold" (lowering neither side) changed nothing there; the control keeps the term as typed instead, and the `Find` step draws a third of its terms in capitals. The fixture's own control caught it from the start, on `Ceres`.
- `str::to_lowercase` writes a final sigma `ς`, a character-wise fold `σ`: the match rule (whole strings) and the drawn ranges (a character at a time, to keep each byte's source) would disagree on `ΟΔΟΣ`, so the ranges' fold maps `ς` to `σ` on both sides; `find.json`'s `final-sigma` cases pin it.
- A `#[non_exhaustive]` query a source can't build is a query a source can't test: the bare host's own test needed `FindQuery::new`, which the spec hadn't named.
- On the web, GPUI's zero-length timer resolves without yielding, so the bare host's windowed find, waiting `Duration::ZERO` between windows, ran all 785 M cells of the wide shape in one task: 295 s with no frame drawn and no cancel taken. Only the browser showed it; the native tests' executor yields at every timer. A window now waits at least a millisecond, and holds 16,384 cells (~6 ms).
- GPUI's test executor fires every zero-length timer in one park, so a windowed scan with no delay ran to its end before a test could cancel it; the host's test gives its windows a delay to land a cancel between two.
- `close` takes `&mut App` and can't emit, so "every cancel emits `Cancelled`" needed a weak handle and a deferred emit; `copy`'s close had settled for no event.
- The random test's source can't share one id space for reads and finds by index: its books are a vector of reads, which every paging invariant walks. Its finds take ids past any read's, the delegate's `cancel` telling them apart.
- `pairs` found what the all-on runs and the soak didn't: in the `follow` + `find` build alone, a find landing inside a `Wait` step moved the view between two page landings, and invariant 4, which compares the cache with the pages wanted before and after a step, saw a page wanted only in between. Not the table's: a jump to the same row in a step of its own passes. The oracle skips such a step, as it skips following's pin.
- A mutation survived that every cancel test missed: a cancelled find's late answer was dropped because no find was out, never by its request id. Only a new step out when the old answer arrives tells the two apart (`a_late_answer_isnt_the_next_steps`).
- `KeepFindOnSort` is caught at 3 of 7 `SEED`s: a sort must land within a find's 20 ms on the test clock, and placed `Find` steps rarely meet one. `SEED` 0, which `test` runs, catches it; the window test `a_sort_cancels_and_forgets` holds the rule every run.


## M20: `find` (part C, 2026-11-19)

**Results:** [`perf/results/2026-11-19-m20-c.md`](../perf/results/2026-11-19-m20-c.md) (the bytes alone and with every feature, each app's, the wide shape's frames at four terms, a step's time to its frame, the smoke check's find run).

**Surprises:**
- The check named its own remedy before the cost was split: "the tests cached per page" assumed a term's frame cost is the match tests. A term matching no drawn cell (every cell tested, nothing drawn) read within the spread, and the cost grew with the tints drawn instead (+0.1 ms at 1 in 7 cells, +0.25 at nearly all), so the remedy was revised before it was built. A control that runs the work without its drawing is the reading to take before naming a fix.
- A step's own time is mostly the wait for the next frame: the table draws the match in the frame after the answer or the one after, so its medians (12–18 ms) spread 23–64% with where in the refresh the answer lands, and say nothing finer than "a frame or two".
- A far landing's first frame was already filled: the bare host's pages answer at once and the jump's reads go out with it, so → drawn and → filled read the same. A source that reads slower shows the gap.
- Kirkwood's wasm differed in its code, not only its line numbers, though it builds no `find`: part B moved `select`'s sideways bring-into-view into the state, and Kirkwood builds `select`. The same size to the byte, with wasm-bindgen's shims' function indices one apart. "No app builds the feature" isn't "no app's code changed" when a part moves shared code.

## M21: the cell popover (part C, 2026-11-20)

**Results:** [`perf/results/2026-11-20-m21-c.md`](../perf/results/2026-11-20-m21-c.md) (the bytes alone and with every feature, each app's, the frames with one open over the cap's text against none and built unused, the smoke check's popover run).

**Surprises:**
- The cap's cost read a third of what part B's spike predicted: 5.13 ms a frame with 10,000 characters open, where the spike read 10.4. The spike's machine was at load 6–23 and timed only the rAF callback, with no frame of the table's beside it; this run was quiet and read the same wheels with none open. A spike's numbers are for a decision's direction (the cap came down), not for the cost a host will see.
- The long text's own column cost more than the popover over it: the protocol's scroll +1.1 ms a frame and the fling's frames doubled, because the cells' text copies and shapes each cell's whole value before cutting it. The bare host had no long values until the popover's cap needed one, so this base path was never measured with one. A host whose values are long finds it; it's a follow-up in `PLAN.md`.
- The probe's bounds are the popover's box inside its 1 px border: its measuring canvas is an absolute child, placed in the padding box, so the smoke check's alignment read 1.5 px off (the border, and `Positioner`'s rounding to a whole px). A probe measured by a child element reports the child's box; the check says so rather than the table moving it.
- The `popover` alone and with every feature differ in brotli by 2.7 KiB (14.7 against 17.4) while their sizes after wasm-opt agree within 1.2: brotli's share of a feature depends on what else is in the build, so the after-wasm-opt number is the one to compare across builds.

## M21: the cell popover (part B, 2026-11-20)

**Results:** [`perf/results/2026-11-20-m21-b-spike.md`](../perf/results/2026-11-20-m21-b-spike.md) (the spike in three browsers, `SelectableText`'s bytes, the frames that set the cap).

**Surprises:**
- The research's copy path would have failed in every Mac browser: gpui-kit's `Root` binds its copy to Cmd+C only under `cfg(target_os = "macos")`, never true on wasm, so `copy`'s key stepping aside would have handed Cmd+C to nothing. The native test passed either way (the test app is macOS). A binding read in gpui-kit's source is read for the wasm target, not the host's.
- The starting cap was far past a frame: a 100,000-character popover drew every frame in 18.1 ms, its text laid out whole each time. The cost grew with the text, not the lines in view, so the cap came down to 10,000, read off the measured slope rather than guessed.
- A popover's measuring canvas sat under the button it was measuring: an absolute child with no insets lands at its block static position, after its in-flow sibling, so the probe put the button 24 px low and a press there was "outside". `top_0().left_0()` on every measuring canvas.
- A negative control that needs three steps to meet (a popover open, its row re-read, a frame) passed every one of 48 cases, and 200 caught it. The popover's step now also changes its row and frames, so the control fails where its feature's steps are, not by chance among the others'.
- The code review found the popover copying a selection that wasn't its own, and the first test of it passed on the buggy code: it closed the popover before opening another, which drops the text element for a frame and its selection with it. The bug was a move, the element drawn throughout under the same id, its retained selection carried over. A test of a stale-state bug runs the path that keeps the state, and is checked against the code before the fix.
- The first host column for the cap was out of view at open (the narrow shape runs past 1,440 px), so every open was refused and the probe showed nothing: a refusal that's silent by design needs the script to check the probe, which it did.

## M21: the cell popover (part A, 2026-11-19)

**Results:** no measurement; the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "Cell popover (`popover`)".

**Surprises:**
- The canvas gap the candidate assumed would stay open may not: gpui-base 0.10.0 has `SelectableText`, and gpui-kit's `Root`, which every seiza host opens, already draws the window's `TextSelectionLayer` and copies its selection on Cmd/Ctrl+C. The drafted row said "no partial selection inside it"; a bump's new parts are worth reading against the README's tradeoffs, not only against `DataTable`.
- gpui-kit's `Popover` doesn't fit a painted cell (it wants a trigger element and owns its open state and focus), but the piece under it does: `Positioner::side` and `POPUP_PRIORITY` are public, so the table places its own popover the way the tooltip already does, with gpui-base's flip and clamp.
- EUI's docs page for cell popovers was gone (404), and its source answered every question the docs would have (what opens it, its `downLeft` anchor, its `min(75vw, max(cell, 400px))` × `50vh` caps). For prior art, read the source first.

## M20 follow-up: `find`'s review bugs (2026-11-19)

**Results:** [`perf/results/2026-11-19-m20-scan.md`](../perf/results/2026-11-19-m20-scan.md).

**Surprises:**
- The first fix for "a new term forgets the selection on screen" made the step start *after* the landing's cell, so a narrowed term that still matched it skipped it, a regression the review caught and the tests didn't: they planted no match that survives a narrowing. Where a step starts after a new term is its own case, not the general rule's.
- Two window tests (`a_lone_match_and_no_match`, `from_the_views_top`) passed only because of the bug: they meant "from the view's top" with a landing's cell still selected. A fix that changes where a step starts reads each test's intent, not only its result.
- Telling the landing's selection from the reader's by value was the flaw under three findings; recording which was set last fixed them together. The design had turned down a record because it counts the table's own selection changes as the reader's, but each of those leaves the selection on the match's cell or clears it.
- The smoke check's empty term, set before any term, passed with or without the harness fix: the probe was already null. A check of a "clear" has to clear something.
- The scan's windows wait ~10 ms each, not `FIND_YIELD`'s 1 ms: ~60% of a scan's wall time in the bare host is waiting, in both builds.

## M22: the header icon (part A, 2026-11-21)

**Results:** no measurement; the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "Header icon (`header-icon`)".

**Surprises:**
- The draft put the press through `clicks`, and the code said otherwise: `clicks` reports at press-down, while `sort`'s arrow acts on release, and both of the table's buttons (the arrow, the popover's cue) report through events of their own. A draft's "reported through `clicks`" was a guess at the shape; reading how the nearest built thing reports settled it before the owner was asked.
- Letting a long press through to the header isn't only "don't stop it": the long press is found by a hitbox under everything, which an occluding child hides. The arrow occludes, so an icon copied from it would have swallowed the long press with no listener of its own. And the code review found the other half: gpui turns the lifted long press into a left tap, which `clicks` drops in the root's listener, behind the icon's, so the icon would have reported a second time. Passing an event through means following it to its last listener.
- The canvas and the decision written from it disagreed (a border drawn, "not outlined" written), and the text type's "icon" was the letters "Aa". Both showed only in the board's generator, not in the decision's text: for a look, read what the board draws.

## M22: the header icon (part B, 2026-11-21)

**Results:** [`perf/results/2026-11-21-m22-b.md`](../perf/results/2026-11-21-m22-b.md) (the base unchanged, the native runs, the bare host's hooks in Chromium).

**Surprises:**
- The spec's "a move between the press and the release" was written as if the release came up where the press went down. It can't report there: once a frame draws the move, that spot is another column's icon, whose listener hears the release and holds no press. Held by index means the release on the icon where it is now reports, and the first test, which released at the old spot inside the update, was testing the dispatch's redraw, not the rule.
- The random test's first run failed at an invariant of `resize`'s, not the icon's: a press's point carried "a column" only for a band until the icon's zone gave it one too, and the band's check read any column as its own. A value an old check reads by its presence, not its zone, breaks when a second zone fills it.
- A new zone couldn't join `zones()`: the gestures draw their zone from that list, so adding one would have changed every existing case's draw. The icon's presses are placed from a stream instead, and no column has an icon until a placed step sets one, so a case with none placed runs exactly as before.
- The test app's asset source loads nothing, so an icon given at `new` is checked, fails to load, and is never drawn, silently (the assertion that names it is off in the table's own tests). The window tests open with no columns, hand the state their source, then set the columns: "a path that doesn't load draws none" only means something beside paths that do.
- `seiza::Bootstrap` takes one asset source, and the bare host already gave it `sort`'s. A second feature with icons meant one source listing what the features built need, by `cfg`, rather than a source a feature.

## M22: the header icon (part C, 2026-11-21)

**Results:** [`perf/results/2026-11-21-m22-c.md`](../perf/results/2026-11-21-m22-c.md) (the bytes, the apps', frame work, the smoke check in three browsers, the fix).

**Surprises:**
- The press's bounds were a pixel off the badge under group rows, and the window test under groups agreed with them: its expected box was worked out by the same arithmetic as the bounds, so both were wrong together. The smoke check found it because it read the badge off the screen (the header against itself with the icon cleared) instead of off the layout. A test of where something is drawn needs one side that comes from the paint (`debug_bounds` natively, pixels in a browser).
- It nearly didn't: the check's tolerance was the spec's "within a pixel", and the error was exactly a pixel, so the run passed. The numbers in the passing line (83 drawn, 84 reported, the same in three browsers) gave it away. A tolerance sized to rounding (half a device pixel) would have failed; a round one hides the bug it was written for.
- With the feature built, every other feature's smoke run draws icons too, and the start of a header stopped being the header's: `sort`'s "press beside the arrow" and the reorder grip pressed 8 and 12 px in, on the icon. A feature that takes over part of a target changes the other features' scripts, not only its own.
- Alone the feature reads +62 KiB, and with every other feature on +12.7: it's the first feature to draw an SVG, and most of its bytes alone are GPUI's SVG path, which `sort`'s icons link as well. A feature's cost alone can be mostly a dependency the next feature shares; the size with everything else on says what its own code is.

## M23: the popover for cut text, its cue a fade (part A, 2026-11-21)

**Results:** [`perf/results/2026-11-21-m23-a.md`](../perf/results/2026-11-21-m23-a.md) (the fade's spike); the research is in the root's [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "The popover for cut text, its cue a fade".

**Surprises:**
- The draft asked what a fade costs, and the cheapest way cost nothing: the cells' text element already paints a glyph at a time with a color each, so a fade is the same sprites at other alphas. The spike was worth its hour for the look, not the number: the smoother ways (strips under content masks) couldn't be told from it in a screenshot, which no reasoning about seven steps over 48 px would have settled with the owner.
- The spike's first screenshots showed the wrong cells and its second run hung: a script written beside the harness, without its DPR shim and its `open`, met both traps `.claude/rules/perf-harness.md` names. A throwaway script still goes through the harness's helpers.
- "The mark turned up" hid a rule the draft didn't have: a cue is drawn on the hovered and the active cell only, so a popover opened by the host, or left by the pointer, had no cell to draw an open mark on. The canvas drew one state; the code had three ways into it.
- A fade "on a text that is cut" was too narrow a rule: a fitting text with a line break gets a cue too, and under the built cue it's cut short to make room. Fading by place, whatever the text's length, covers both and is one rule; the numbers are what it must leave alone.

## M23: a long value's cell (part B, 2026-11-21)

**Results:** [`perf/results/2026-11-21-m23-b.md`](../perf/results/2026-11-21-m23-b.md) (the frames before and after, the bytes, the apps', the screens).

**Surprises:**
- "At the narrowest advance" isn't a number a font gives: a combining mark advances nothing, so no count of characters is sure to pass the box. The spec's bound became an estimate with a proof beside it (the start shaped wider than the box, GPUI's own cut found inside it), and a text that fails the proof is drawn the old way. Reading `truncate_line` first is what made the proof short: its end cut walks from the start and stops, so a start that is cut is cut where the whole value is.
- The first native test passed and couldn't have failed on the proof: the test font gives every character 0.6 em, so every start overflows its box. The code review caught it. The fallback is reached by widening the test's advance until the start fits, not by a text the test font can't draw narrow.
- The reference screens passed without drawing one long value: the base build's host has none. "The same pixels" needed a second set, the long column's own screens from the build before and the build after, kept before the first edit; a check named in the spec can pass while never meeting the change.
- The fling's cost wasn't in the number first looked at: the trace's work p50 read 4.28 ms with the long column, under the base's, while its p95 read 14.6 and the recorder's p50 10.2. Placeholder frames draw no text and held the median down. One metric a segment, named, or the before and after don't describe the same thing.
- `render_body` had no `Window` in the base (only `find` passed one), so the base had never shaped anything while building its cells; the bound's proof is the first thing there that does, for a long text alone.

## M22 follow-up: the header icon's review findings (2026-11-21)

**Results:** no measurement; the checks are in [`milestones.md`](milestones.md), "M22 follow-up".

**Surprises:**
- The pixel the icon's bounds were corrected by was the layer's mistake, not the bounds': the names' cells and the hit tests already agreed on the row, and only the layers hung over it sat a pixel high. Correcting the one reading that showed it left the arrows' and bands' layers off, added a site gated on two features, and needed a rule in a `CLAUDE.md` to warn the next reader. When a position needs a correction in one place, look for who else reads it before adding the term.
- The smoke check passed at exactly its tolerance in both builds it was run on, and failed by half a pixel in a third. A check that passes at the limit hasn't passed; the numbers in its passing line are worth one more build with different sizes.

## M23: the popover's three settings, built (part C, 2026-11-22)

**Results:** no measurement (part D's); the checks and their evidence are in [`PLAN.md`](../PLAN.md), "Active milestone", C1 to C4.

**Surprises:**
- "A text column" had two meanings in the code. The layout's kind (`CellKind::Text`) is "left-aligned, cut at the end", which a date, a timestamp, and a boolean are too; the rule the owner chose is the column's public kind. Reading the cut test off the layout would have given a narrow timestamp a popover, the one case Tycho's decision names as having none. The fade wants the other meaning (every left-aligned kind), so the two settings read two different kinds on purpose.
- The fade's clear point and the cue's box scale with different things: the spec's 16 px follows the text size, the box follows the row height. At the default sizes the mark's room past the padding is exactly 16 px, so the canvas showed one number for both; at 30 px rows with 7 px text the room is 12.5 px against a scaled 8, and the text would have run under the mark. A density test written from the spec's sentence failed, and the rule became the further of the two.
- A hover on a row under the open popover is the popover's. The open mark's test hovered the row below its open cell to show two cues at once and saw one; the popover covers what it's placed over, so a second cue is only ever drawn above it or beside it.
- The host's icon assets were one macro call a combination of features, three for two features. A third feature made it seven, so the host now asks each feature's set in turn; a `cfg` ladder that enumerates combinations is worth replacing at the second rung, not the third.
- The code review's "Enter before the next frame measures at no font size" couldn't be made to fail: GPUI draws a dirty window before it dispatches a key, so a key always follows a frame. The fix was written, its test passed with the fix commented out, and the fix was removed; the test stayed, pinning what GPUI does. A fix whose test doesn't fail without it isn't one.
- The size run's answer for the base was the expected zero, and its line for `popover` alone had doubled (+103 KiB after wasm-opt against +49.7). The table's code didn't do that: a switch in the bare host that draws two bundled icons made the popover's build the kind that links GPUI's SVG path. A host switch added to reach a setting changes what the feature's own cost reads; part D has to say which bytes are whose.
- The first stream constant picked for the random test's new steps was already another feature's. Nothing fails when two features share a stream: their steps land at the same places in every case and the test just explores less. Only a grep says so.

## M23: the popover's settings, their cost and the close (part D, 2026-11-22)

**Results:** [`perf/results/2026-11-22-m23-d.md`](../perf/results/2026-11-22-m23-d.md) (the bytes, the cue's frames, the smoke check's settings runs).

**Surprises:**
- The check as specced couldn't be measured: "the protocol's scroll with the pointer over a cut cell and an active cell, both faded" names a scroll, and a scroll keeps neither. The table drops its hovered cell at the first wheel (the cells move under a still pointer) and the active cell is out of view ten rows later, so the scroll's frames fade nothing. The segment that fades two cells every frame is a pointer moved a row a move; the scroll was kept beside it as what a setting costs with nothing cued. A check that names an input should be read against what the input does to the state it wants held.
- The other half of the browser check wasn't reachable either: "over a `custom-cells` fill" had no cell to stand on, since the bare host fills floats and a fade is left-aligned text's. Giving the long text a fill found that a page's paint had never moved its columns one place on past the long text as its values do: with both switches set, each float was painted by its neighbor's value. No run had set the two together. A host switch that shifts indices shifts them for every reader of the page, not only the one it was added for.
- "The settings' bytes" took two builds a commit to say. Alone, `popover` reads +103.0 KiB where it read +49.6 before the settings; over `sort` it reads +53.0 against +47.1. The difference between those two differences is the bare host's two chevrons and GPUI's SVG path, the header icon's lesson again from the other side: here the feature didn't start drawing an SVG, its measuring host did.
- "Enter goes on to the host" has a reading on the web that needs no host: gpui-pre-web cancels a keydown only when something handled it, so `defaultPrevented` on the page's own listener says whether the table took the key. It read true on a cut text and false on a number's cell in the three browsers.
- The as-built popover run's copy pasted nothing three times in Chromium while eighteen release builds ran beside it, its selection drawn each time, and passed in every browser once they finished. The smoke check was being debugged on a machine the same session had loaded; a failure in a check the change didn't touch is read against the load first.

## M24: touch presses, researched and specced (part A, 2026-11-22)

**Results:** [`perf/results/2026-11-22-m24-a-spike.md`](../perf/results/2026-11-22-m24-a-spike.md) (what each browser delivers, by three ways of sending a touch).

**Surprises:**
- Most of the draft was already built. A tap, a pan that reports nothing, and a long press with its position all worked in the three browsers before a line was written; the draft's five questions came down to one branch in the arrow's and the band's listeners. The draft was written from what a phone would need, not from what the table did under a finger; ten minutes of sending touches first would have drafted a smaller milestone.
- The draft asked whether the setting is "the host's for the whole table, or each press judged by its pointer's kind" as if the second might not be possible. GPUI's window keeps the last input's kind and a tap's press is handled while it still says touch, so the table can judge each press and the host detects nothing. The question to ask first of a setting a host would switch by device is whether GPUI already knows.
- "Only Chromium can be driven to a long press" was the harness's rule since `clicks`, and true of real touches. A `PointerEvent` the page's own script makes with type `touch` is enough for gpui-pre-web in every browser: it reads the type and the position and ignores a failed pointer capture. The rule was about what Playwright sends, and had been read as what the table can be tested with.
- The spike's last step failed in three browsers for a reason that had nothing to do with it: the step before was a pan whose momentum was still running, and a touch that lands on a fling catches it and can never be a long press. Three browsers agreeing made it look like a finding.
- A finger can't resize, move a column, or drag a selection, with or without this milestone: a moving finger is a pan unless something claims the touch at its landing. Nobody had written that down because nobody had held a finger on a band.

## M23 follow-up: the popover's settings' review findings (2026-11-22)

**Results:** no measurement; the checks are in [`milestones.md`](milestones.md), "M23 follow-up".

**Surprises:**
- Every host in the repo embeds its icons, so "load the path once, at the setter" had only ever met sources that answer at once. gpui-kit's own default on the web answers a first load with an error and fetches the icon behind it, with no signal when it lands: the one source a new user of the crate is most likely to have was the one no test here stood in for. The fix was a return value and a sentence, but the gap was in whose asset source the tests imagined.
- The stale cue at a new scale factor wasn't where the review put it. A scale change resizes the viewport by a fraction of a pixel, which already forgets the hover, so the hovered cell's cue was decided again by accident. The active cell's and the open popover's cell's weren't: the first test, written on the hovered cell, passed its first half for the wrong reason and failed its second.
- The fill check that couldn't fail did fail, in the narrow shape, where the column beside the long text is a text with no fill; the wide shape's neighbor is a filled float. One shape's control passing hid that the other's compared two fills. A control is run in every shape the check runs in.
- A `--cue` run's file also recorded a fling and the popover's wheels it never ran, not only the selection's two keys the review named: the protocol was written from what was built, not from what ran. The first correction then removed `scroll` too, which the run's `cue-scroll` does use: "skipped `scrollAndFlings`" was read as "sent no scroll", and the second review caught it.
- "cancelled" in the smoke check's copy run is a value, not prose: the bridge publishes it as a copy's reason, and the observatory's contract and page read it. A spelling rule stops at a published string.

## M24: a header's tap as one press, built (part B, 2026-11-22)

**Results:** [`perf/results/2026-11-22-m24-b.md`](../perf/results/2026-11-22-m24-b.md) (the setting's bytes, the base against HEAD, the smoke check's touch runs).

**Surprises:**
- GPUI's test window takes a raw `TouchEvent` and runs the web's recognizer on it, so the native tests send a finger, not a mouse press with a flag: seven of eight passed at the first run, and the eighth was the test's own mistake (two taps 6 px apart are a double tap, as they should be).
- The recognizer counts a double tap by wall time, not by the test clock: everything else in the fixtures moves only when `advance_clock` says, and a draw between two taps would have let a loaded machine split them. The review caught it; nothing had failed.
- "The base byte for byte the same" isn't what a change to a host's file gives: the base was the same size and the same code, 7 bytes apart, each a panic location's line number moved by lines added above it in `host.rs` and `state.rs`. `size --against` reads KiB to a decimal and passed; `cmp` is what found them, and the panic locations are what explained them. A byte-for-byte check reads the differing bytes before it fails or passes a change.
- An edit that replaced a line by its text matched two places: `--only` filtered the reference screens' loop too, which the review found. A text replacement in a long script is checked for how many places it matched.

## M25: the fit as a call (part A, 2026-11-24)

**Results:** [`perf/results/2026-11-24-m25-a.md`](../perf/results/2026-11-24-m25-a.md) (the call's bytes, the base against HEAD, `pairs`' time).

**Surprises:**
- "No new behavior" wasn't quite true. Making the double-click's fit a call let a host reach columns the double-click never could (`resizable(false)`, hidden, an index past the last, a column named while a drag is held), and each needed a decision. Before turning a gesture's code into a call, list what a host can name that the gesture can't reach.
- The first fix for those columns still ended a held drag, and so sent the event the docs said wouldn't come. The guard went first, but the cleanup ran before it. "Does nothing" means nothing changes at all.
- The review found the same gap in the single press on a band, older than this milestone: a setter between a frame and the press could leave the column with no band, and the press started a drag anyway. The rule that a press finds its column by index was followed; nothing checked that the column still had a band.
- The order test passed with some features on and failed with all of them on: the column it built by hand lacked the fill every other column of that sheet gets under `custom-cells`, and the paint's debug assertion caught it. A column added to a test's sheet comes from the sheet's own helper.
- `pairs` takes 47 minutes now, twice its header's estimate, and was run whole before the code review, so the review's fixes sent it round again. The script's header said to ask; the table's `CLAUDE.md` said to run it before the review, and that's the file a session reads. It now says to run the short parts first.

## M26: the selection in view, as a call (part A, 2026-11-24)

**Results:** [`perf/results/2026-11-24-m26-a.md`](../perf/results/2026-11-24-m26-a.md) (the call's bytes, the base against HEAD, `pairs`' time).

**Surprises:**
- **One guard can't be tested in a test build:** a selection of a kind that's off is refused by `set_selection`'s debug assertion before the new call's own guard is reached, so the guard against scrolling to the old selection runs only in a release build. A guard that sits behind another call's debug assertion needs its reason written beside it, since no test will.
- **The popover had to be told:** a key's move closes the popover in the keys' path, not in `set_selection`, so a host's move left it open on a cell the reader had left. A call made from a gesture's path takes the gesture's side effects with it, or names why not.
- **The bare host reads the call as free because it never calls it:** the optimizer strips an unused public function, so `size` measures what turning the feature on costs, not what a new call costs a host that uses it. A call no host in the repo but an app makes is read in that app's size, or the bare host gets a hook that calls it.

## M27: column summaries in the header, and the footer row (part A, 2026-11-27)

**Results:** no `perf/results/` note: the timings are research's, in root [`docs/research/tycho-workbench.md`](../../../docs/research/tycho-workbench.md), "The column profile's cost" (the header strip's case), and the verdict is in [`docs/DECISIONS.md`](DECISIONS.md), "Features", 2026-11-27.

**Surprises:**
- **The strip's cost was its columns, not its rows.** The condition was set from the panel's profile of one column (a sample in ~2 s), but a row of strips holds every kind at once, and a sample of a text column with many values still decodes every string: 5–6 s each on 42 M rows, two of them in a 1440 px view. A condition set on one column's cost is timed on the mix of columns a screen holds.
- **One pass over every column barely helped** (17 s against 20 s one at a time): what a query pays is decoding, not each query's row-group setup. It paid off only once the costly columns left it (5.8 s).
- **"The columns in view" depends on the host's panels:** at 1440 px with Tycho's panels open the table is 603 px wide and shows 4 columns; closed, 10. A timing of what's on screen names the layout it was taken at.
- **A query's Arrow bytes carry its column's name, which is its expression unless aliased,** so a marker read from the bytes (`<<…>>`) found the SQL's own text first. Alias the value (`AS v`), as `perf/`'s checks of Tycho do.

## M27: the footer row, built (part C, 2026-11-27)

**Results:** [`perf/results/2026-11-28-m27-c.md`](../perf/results/2026-11-28-m27-c.md) (the base against part A's commit, `footer`'s bytes alone, `pairs`' time, the soak, the controls).

**Surprises:**
- **The first soak with a feature's steps in it can be the first soak of an older one's.** `header-icon`'s milestone changed no paging, so its random steps were never soaked; this part's soak failed its invariant 27 on the first seed, with no footer in the case. The table was right (a band is drawn over an icon slid under `pin`'s edge, and takes its press) and the zone was wrong. A feature whose build skips the soak still has its steps soaked by the next one that doesn't, so a soak's failure is read for whose it is before it's taken as the new code's.
- **One hover reused for a cell that isn't a row's needs every by-row reader told.** Three places read a hover's row as a row (a page landing deciding the tooltip again, `popover`'s cue cells, `set_rows`' cut), and `popover`'s would have put a cue on row 0's cell. A flag on the one hover was less code than a second hover, but the list of readers came from a grep, not from the type.
- **An element placed from a cell's bounds isn't clipped by the cells layer.** Every row layer was ended at the footer's top, but `popover`'s cue target is a child of the body, so on a row the footer half covers it reached under the footer and would take its press. A layer added over the body is checked against every element the body draws, not only the ones in the cells layer.
- **Weight 500 was one line, and draws nothing in this repo.** `cells_text` draws in the inherited style, so asking for the design's weight cost a `font_weight`; the code review asked which face that finds, and the repo ships Regular alone, so every app here draws the footer Regular. A weight in a design is a font to load, and the font budget (rule 1) decides it before the code does; the native tests can't tell, since the test font gives every weight one advance.
- **The review's important finding was the first fix, half done.** Leaving the half-covered row's cue out of its press target left it in the placed list that three other readers use (the closer, the paint, the probe). A filter belongs where the list is made, not at one of its readers.


## M27: the footer row's cost and the close (part D, 2026-11-28)

**Results:** [`perf/results/2026-11-28-m27-d.md`](../perf/results/2026-11-28-m27-d.md) (the bytes alone and with every feature, each app's, the frame work set and built with none set, the smoke check in three browsers, the weight read off the screens).

**Surprises:**
- **A probe field written by the bridge reached no page.** Part C's bridge writes each cell's `footer` flag and its doc said the cells carry the values, but the bare host publishes the drawn cells only for the features whose smoke checks read them, and `footer` wasn't one: a build of the feature alone published nothing, and no native test can see that gate. A feature that adds a probe field adds itself to the host's gate in the same part, and its first browser check reads the field before it builds on it.
- **Firefox drops a scripted drag's moves outside the window.** A thumb dragged "well past" its track's foot, 200 px below the footer, ended at 1,037 px of a 900 px window: Chromium and WebKit followed it and clamped, Firefox stopped short and never reached the end. A drag past an edge ends just past it, inside the window.
- **The layout's `kind` isn't the column's kind:** a boolean, a date, and a text all read `text` (the kind's drawing class), so a check that wants the source's text columns names them.
- **A footer costs a row of the body, not a row more.** The rows fit what's above it, so a frame draws about the same number of cells (297 and 11 or 12 values against 308), and its frame work reads inside the base's spread with nothing cached. A row kept in view over a fixed viewport is read against the cells it displaces, not added to them.

## M27 follow-up: the footer row's review findings (2026-11-28)

**Results:** [`perf/results/2026-11-28-m27-follow-up.md`](../perf/results/2026-11-28-m27-follow-up.md) (the base against part C's commit, the footer's bytes, the native runs, the smoke check).

**Surprises:**
- **A cell drawn in its own weight is measured in it too.** The footer asked for a weight the tooltip's "is it cut" never heard of, so the two disagreed exactly where a medium face is loaded, which no app here does and the native tests' font can't show. A style set on a row's text goes to every reader that shapes that text, not only to its paint.
- **Stand-ins cost the base nothing, and read 19 bytes smaller.** The fear behind the `cfg` pairs was bytes; `#[inline(always)]` constants folded into the sites, and writing one pair back read 4 bytes more. Under the rule's exception, a stand-in is weighed by a `size --against`, not assumed.
- **A text in a numbers column is the label's case, not an edge case.** The label sits in the first column's place whatever its kind, so the first host with a number first right-aligned it. A value's kind decides its drawing in a row that holds mixed kinds, not its column's.

## M28: a date's format (part A, 2026-12-01)

**Results:** no `perf/results/` note: nothing measured. The research is in root [`docs/research/tall-table-features.md`](../../../docs/research/tall-table-features.md), "A date's format"; the decisions in [`docs/DECISIONS.md`](DECISIONS.md), "Features", 2026-12-01.

**Surprises:**
- **A date reaches the table as text, not a value.** The ask read as `format`'s sibling, but a number's format works on an `f64` the table holds, and a date is a `CellValue::Text` the source wrote. Which of a value or a text the table holds decides what a format can be: here, a reading of the source's text, with ISO 8601's order as the contract.
- **The ask's list wasn't Tycho's list.** It named year, quarter, month, and a day; Tycho groups by week too. Read the asking app's code for what it makes, not only its ask.
- **Infinity may already read as a date.** DuckDB stores `DATE 'infinity'` as `i32::MAX` days, which the DuckDB source would write as a date in the year 5881580: a strict reading accepts it. To be checked in part B against DuckDB itself; if so, it's the engine's to write.

## M28: a date's format (part B, 2026-12-01)

**Results:** [`perf/results/2026-12-01-m28-b.md`](../perf/results/2026-12-01-m28-b.md) (the base's bytes against M28's parent, its symbols, the native runs).

**Surprises:**
- **A form's width cuts every text drawn as written.** The column is as wide as `2025-03`, so `2025-02-30` drawn as written is cut to `2025-0…`, and its tooltip opens by the base's rule, with the exact text. That's the right outcome (the cut says something's off, the tooltip says what), but it means a column of mostly unreadable texts reads as a column of cut ones: `DatesAsWritten` is how a host tells the difference.
- **The layout probe is published only when the layout changes.** A per-frame count on it (`as_written`) would have gone stale on the first scroll; the probe is now published again when a count changes. A count a frame belongs on whatever is published each frame, or makes its carrier republish.
- **DuckDB writes a BC timestamp's ` (BC)` after its date, not its time** (`0044-03-15 (BC) 09:30:00.5`, native DuckDB 1.4.5). Part A's research put it at the end, from DuckDB's text for a date alone; the code review doubted it and one query settled it. A source's text format is read from the source, for each type it writes.
- **Infinity is a date in the DuckDB source.** Native DuckDB 1.4.5 stores `DATE 'infinity'` as `i32::MAX` days, and the source writes dates from their days, so it reaches the table as `5881580-07-11` and reads. The table can't tell; it's the engine's to write (its README, "Limits").

## M28: a date's format (part C, 2026-12-01)

**Results:** [`perf/results/2026-12-01-m28-c.md`](../perf/results/2026-12-01-m28-c.md) (the date forms' bytes in the bare host and every app that builds `format`, frame work at Month, the smoke check in three browsers).

**Surprises:**
- **The spec's measurement would have read nothing.** The narrow shape's one date is its last column, and at 1440 px it's past the view's right edge: a scroll from the left never draws it. A frame reading of a column checks that the column is on screen (the results' `cells` per frame against the rows × the columns it should draw) before it's specced; `perf --at-end` now reads the narrow shape at its sideways end.
- **A feature's code reaches every app that builds its Cargo feature, set or not.** The date forms are ~7.2 KiB after wasm-opt in Tycho, Kirkwood, and three observatory levels, none of which sets a form: a column's form is read at run time, so the optimizer can't strip it. A feature folded into another (here, into `format`) costs every build of that one; part A chose it knowing the hosts (Tycho turns `format` on), but the bytes in the observatory's levels and Kirkwood were read only here.

## M29: the sort arrow's color (2026-12-01)

**Results:** [`perf/results/2026-12-01-m29.md`](../perf/results/2026-12-01-m29.md) (the base's and `sort`'s bytes against M28's commit, Tycho's and Kirkwood's, the smoke check and its screens in three browsers).

**Surprises:**
- **The ask's two colors were three.** "The sorted arrow's, and at rest" left out the arrow at rest under the pointer, which today draws whole: two stops would have made it borrow the sorted one's (Tycho's accent on hover reads as sorted) or lose its hover. Read each state the drawing code already tells apart before counting a setting's values.
- **A shared type alias defined per feature clashes in a pair.** `Stop` was `paint`'s, and `header_icon`'s own without `custom-cells`; a third for `sort` would have been two `pub` items of one name in a `header-icon` and `sort` build. One definition at the root, under `cfg(any(...))`, costs nothing (an alias compiles to no bytes) and `pairs` proves it.
- **A build's reference screens exist only where a session saved them.** No `sort` screens were kept at M28's commit, so comparing this tree's needed that commit's saved first, from a worktree (its `node_modules` linked to the main tree's). A part that will compare screens saves its parent's before it changes code, in place of a worktree after.

## M30: paging given with `replace_rows` (part A, 2026-12-11)

**Results:** none measured: the research (root `docs/research/tall-table-features.md`, "Paging given with `replace_rows`") and the decisions (`docs/DECISIONS.md`, "Features", 2026-12-11).

**Surprises:**
- **The call's shape decided how many questions there were.** Riding `replace_rows`' reset, a copy, a find, and what's kept by row are already gone when the paging changes; a setter usable alone would have had to carry each of them across a new page size (a copy's reads are held by page index). Weigh where a change lands among the existing resets before listing what it must handle.
- **A reset doesn't forget everything on a closed table, and that was a bug.** `forget_all(true)` keeps every slot with a read out, and with `live` that includes a loaded page still drawn: on a closed table, whose re-reads never land, `replace_rows` left its rows drawn under indices that meant other rows. "Every page forgotten" was true only of an open table. Found while asking what a new page size does to a closed table; confirmed by the cross-check's reading, and fixed with the call. Read what a reset keeps, not only what its doc says it forgets.
- **A claim about a timer needs the path that replaces it.** The research said a drag's settle running at the call keeps its old length once; the reset's own plan spawns a new one at the new length. The cross-check found it by following `reset_load` to `load_or_settle`.
- **A draining read is safe at any page size because of the delegate's contract, not the cache.** Its answer carries its old page index, which under a new size names another page; it's dropped only because the slot there is loading under another request, and requests are never reused (`TallTableDelegate::Request`). A rule that leans on a host's contract is worth a test that would fail if the contract were broken (B2's late answer).

## M30: paging given with `replace_rows` (part B, 2026-12-11)

**Results:** [`perf/results/2026-12-11-m30-b.md`](../perf/results/2026-12-11-m30-b.md) (the base's bytes against M30's parent, Tycho's, Kirkwood's, and the observatory's five levels, the smoke check in three browsers, the native runs).

**Surprises:**
- **A placed step's stream constant is chosen against the controls, and most fail.** Placed last, `ReplaceWith` leaves every case's draw as it was, but a replace resets what a fragile control needs to be caught, and six of the seven constants tried each lost one at the default `SEED` (`HoldingWithoutEnd`, `KeepFindOnSort`, `KeepOnReread`, `ResetKeepsReads`, `KeepPastShrink`, `KeepPopoverOnSort`, `IgnoreLoading`). A step that resets is the costliest kind to place: budget a search over constants (an env override for the search, a release build once, ~25 s a constant), not one try.
- **The bare host's measured base grew by its own hook more than by the table.** Of 2.9 KiB after wasm-opt, the table's is one symbol (`replace_rows_with`, the rest inlined); the hook's closures and its recorded reads are the rest, and Tycho, the one app that calls `replace_rows`, grew 319 bytes. A base change read in the bare host is read again in an app before its cost is quoted; the unstripped builds at both commits name which is which.
- **A test's fixture source has to know the page size it's read at.** `replace.rs`' source logged pages as `start / 1024` and its answers built rows from the page index, so a read at a new size logged the wrong page and answered the wrong rows: the tests' source keeps the size in effect and each read's first row, and the paging fixture's scripted source is given the new size in the call's update. A test source that names a read by page reads its page size from what the table was given.

## The dependency upgrade: gpui-kit 1.0.0 (2026-12-18)

**Results:** [`perf/results/2026-12-18-gpui-kit-1.0.0.md`](../perf/results/2026-12-18-gpui-kit-1.0.0.md) (the base's and each feature's bytes, the base's frame work in both profiles, the reference screens and the fixtures, each against `a57aaa5`).

**Surprises:**
- **The bump shrank the base by 13%** (−366 KiB brotli), where every gpui-kit bump since 0.8.0 had added bytes. Moving from gpui-pre to Zed's own crates was the cause, not anything in the table.
- **A comparison with a commit from before a wasm-bindgen bump can't build that commit with today's CLI:** `wasm-bindgen-cli` must match the lock exactly. `size --against` builds both commits in one run, so it needed a wrapper that picks the CLI by the nearest `Cargo.lock`. A commit from before such a bump is built with its own version of the CLI.
- **The changes the plan expected to see on screen drew nothing new.** The new end cut's trimming and the glyph offsets need text the screens don't have (a cut right after a space or punctuation; a script that shapes with offsets). Every screen matching proves only that the cases on screen are unchanged. A check of a behavior change needs a case that hits it, written before the run.
