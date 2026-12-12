//! The table's page cache: which fixed-size pages of rows are loaded, which
//! are in flight, and which to fetch, cancel, or evict next.
//!
//! Pure bookkeeping, so it's tested natively: the view sends the queries and
//! reports back. `T` is a loaded page, `R` identifies an in-flight request.
//!
//! With `live`, a loaded page can be stale (its rows were invalidated): it
//! keeps drawing while its page is read again, one read per page in flight,
//! and the read that lands replaces it (`docs/DECISIONS.md`, "Features").
//! A short last page that grows is stale the same way: it draws the rows it
//! was read with, placeholders past them, until its re-read lands.

use std::collections::HashMap;
use std::ops::Range;

/// Which way the viewport last moved. Prefetch reaches further that way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Direction {
    #[default]
    Still,
    Down,
    Up,
}

#[derive(Debug)]
enum Slot<T, R> {
    Loading {
        request: R,
        /// Rows were invalidated during the read: read again once it lands.
        #[cfg(feature = "live")]
        stale: bool,
        /// The end of the rows the read asks for (`live`): what the page
        /// holds once it lands, if the rows grew meanwhile.
        #[cfg(feature = "live")]
        end: u64,
        /// Those rows, compared by the read after this one (the flash).
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        changed: RowSet,
    },
    Loaded {
        page: T,
        bytes: usize,
        used: u64,
        #[cfg(feature = "live")]
        live: Live<R>,
    },
    Failed(String),
}

impl<T, R> Slot<T, R> {
    /// A read of it is out: its first, or with `live` a re-read.
    fn holds_read(&self) -> bool {
        match self {
            Slot::Loading { .. } => true,
            #[cfg(feature = "live")]
            Slot::Loaded { live, .. } => live.reading.is_some(),
            _ => false,
        }
    }
}

/// A loaded page's re-reads (`live`).
#[cfg(feature = "live")]
#[derive(Debug)]
struct Live<R> {
    /// Rows were invalidated since the last read of the page started: it
    /// needs another.
    stale: bool,
    /// The re-read in flight, and the generation it started at.
    reading: Option<(R, u64)>,
    /// The end of the rows the drawn page holds: past it (the rows grew
    /// since it was read) the rows are placeholders.
    end: u64,
    /// The end of the rows the re-read in flight asks for.
    reading_end: u64,
    /// The last re-read failed: not read again until the next invalidation
    /// or [`PageCache::forget_failed`].
    failed: bool,
    /// A re-read landed and hasn't been drawn yet: its generation.
    landed: Option<u64>,
    /// Rows invalidated since the drawn page's read started, and before
    /// the re-read in flight did (or with none out), for the flash.
    #[cfg(feature = "custom-cells")]
    changed: RowSet,
    /// Rows invalidated while the re-read in flight is out. Its answer may
    /// or may not hold their change (a source that reads when it answers
    /// does), so the landing read compares them too and keeps them for the
    /// next read: an unchanged row compares equal and flashes nothing.
    #[cfg(feature = "custom-cells")]
    changed_during: RowSet,
}

/// Rows of one page, as sorted ranges that never overlap or touch.
#[cfg(all(feature = "live", feature = "custom-cells"))]
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct RowSet(Vec<Range<u64>>);

#[cfg(all(feature = "live", feature = "custom-cells"))]
impl RowSet {
    pub(crate) fn add(&mut self, rows: Range<u64>) {
        if rows.start >= rows.end {
            return;
        }
        let (mut start, mut end) = (rows.start, rows.end);
        // Every range touching `rows` merges into it.
        self.0.retain(|have| {
            let touches = have.start <= end && start <= have.end;
            if touches {
                start = start.min(have.start);
                end = end.max(have.end);
            }
            !touches
        });
        let at = self.0.partition_point(|have| have.start < start);
        self.0.insert(at, start..end);
    }

    pub(crate) fn extend(&mut self, other: RowSet) {
        for rows in other.0 {
            self.add(rows);
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Drops the rows at or past `end`.
    pub(crate) fn truncate(&mut self, end: u64) {
        self.0.retain_mut(|rows| {
            rows.end = rows.end.min(end);
            rows.start < rows.end
        });
    }

    pub(crate) fn ranges(&self) -> &[Range<u64>] {
        &self.0
    }
}

#[cfg(feature = "live")]
impl<R: Copy> Live<R> {
    fn new(stale: bool, end: u64) -> Self {
        Self {
            stale,
            reading: None,
            end,
            reading_end: end,
            failed: false,
            landed: None,
            #[cfg(feature = "custom-cells")]
            changed: RowSet::default(),
            #[cfg(feature = "custom-cells")]
            changed_during: RowSet::default(),
        }
    }

    /// What's drawn is older than the source: invalidated, or being read again.
    fn outdated(&self) -> bool {
        self.stale || self.reading.is_some()
    }

    /// Wants a re-read started now.
    fn wants_read(&self) -> bool {
        self.stale && self.reading.is_none() && !self.failed
    }

    /// `rows` changed: before the re-read in flight started, or during it.
    #[cfg(feature = "custom-cells")]
    fn note_change(&mut self, rows: Range<u64>) {
        if self.reading.is_some() {
            self.changed_during.add(rows);
        } else {
            self.changed.add(rows);
        }
    }

    /// The re-read in flight ended without landing (failed or refused):
    /// what changed during it waits for the next read.
    #[cfg(feature = "custom-cells")]
    fn read_ended(&mut self) {
        let during = std::mem::take(&mut self.changed_during);
        self.changed.extend(during);
    }
}

/// A paging fixture's negative controls (`fixtures/paging.json`), each a
/// way to get the cache wrong that the fixture must catch.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Control {
    #[default]
    None,
    /// A shrink keeps the pages wholly past the new end, forgetting only a
    /// short last page (the rule a shrink once had).
    KeepPastShrink,
    /// `live`'s: stale pages outside `wanted` are kept and read again.
    #[cfg(feature = "live")]
    RereadUnwanted,
    /// A page invalidated during its re-read cancels it and reads anew.
    #[cfg(feature = "live")]
    RestartStale,
    /// A short last page that grows is dropped, as without `live`.
    #[cfg(feature = "live")]
    DropGrown,
    /// The random test's (`state/random.rs`), each a fault it must catch:
    /// `plan` counts the draining reads out of `max_in_flight`.
    #[cfg(feature = "live")]
    LimitWithoutDraining,
    /// `holding` takes a page by rows it doesn't hold (a grown page's).
    #[cfg(all(feature = "live", feature = "copy"))]
    HoldingWithoutEnd,
    /// A re-read landing evicts nothing.
    #[cfg(feature = "live")]
    KeepOnReread,
    /// A shrink into a page that stays leaves its end as it was.
    #[cfg(feature = "live")]
    ShrinkUnclamped,
    /// The reset's (`replace_rows`, a sort): it keeps every page (the
    /// paging fixture's `replace` and `sort` controls, and the random
    /// test's).
    ResetKeepsPages,
    /// The reset forgets the loaded pages but leaves the reads out in
    /// their slots (the random test's).
    ResetKeepsReads,
    /// `replace_rows_with`'s (the random test's): the cache keeps its old
    /// page size.
    RepageKeepsSize,
    /// `replace_rows_with`'s (the random test's): the cache keeps its old
    /// read limit.
    RepageKeepsLimit,
}

/// Outside the tests, no control.
#[cfg(not(test))]
#[derive(Debug, Clone, Copy)]
struct Control;

impl Control {
    fn keep_past_shrink(self) -> bool {
        #[cfg(test)]
        return self == Self::KeepPastShrink;
        #[cfg(not(test))]
        false
    }

    #[cfg(feature = "live")]
    fn reread_unwanted(self) -> bool {
        #[cfg(test)]
        return self == Self::RereadUnwanted;
        #[cfg(not(test))]
        false
    }

    #[cfg(feature = "live")]
    fn drop_grown(self) -> bool {
        #[cfg(test)]
        return self == Self::DropGrown;
        #[cfg(not(test))]
        false
    }

    #[cfg(feature = "live")]
    fn shrink_unclamped(self) -> bool {
        #[cfg(test)]
        return self == Self::ShrinkUnclamped;
        #[cfg(not(test))]
        false
    }
}

/// A plan's reads beside the cache's own (`live`'s re-reads, `copy`'s
/// reads): in flight, at most `limit` together.
#[cfg(any(feature = "live", feature = "copy"))]
struct Rereads {
    in_flight: usize,
    limit: usize,
    /// The visible pages' re-reads, and the copy's reads, were planned.
    visible_done: bool,
    /// A visible page has nothing to show yet: no copy read starts.
    #[cfg(feature = "copy")]
    visible_missing: bool,
    /// The copy's reads granted, and where in `fetch` they go.
    #[cfg(feature = "copy")]
    copy: usize,
    #[cfg(feature = "copy")]
    copy_at: usize,
}

/// What a row looks like to the renderer.
#[derive(Debug, PartialEq)]
pub(crate) enum RowState<'a, T> {
    /// Loaded: the page and the row's index in it.
    Loaded(&'a T, usize),
    /// Not loaded yet (in flight, queued, or never asked for): a placeholder.
    Pending,
    Failed(&'a str),
}

/// What the view should do after [`PageCache::plan`].
#[derive(Debug, PartialEq)]
pub(crate) struct Plan<R> {
    /// Pages to query now, most urgent first. Report each with
    /// [`PageCache::started`].
    pub(crate) fetch: Vec<u64>,
    /// In-flight requests nobody needs any more. Report each one's answer
    /// with [`PageCache::finished`] (or `loaded`/`failed` if it wins the race).
    pub(crate) cancel: Vec<R>,
    /// How many of the copy's reads may start now (`copy`), of the
    /// [`PageCache::set_copy_wants`] it asked for: sent before `fetch[copy_at..]`
    /// (after the visible pages' re-reads, before prefetch); 0 with none.
    #[cfg(feature = "copy")]
    pub(crate) copy: usize,
    #[cfg(feature = "copy")]
    pub(crate) copy_at: usize,
}

#[derive(Debug)]
pub(crate) struct PageCache<T, R> {
    page_rows: u64,
    rows: u64,
    /// Loaded pages beyond this many bytes are evicted, least recently used
    /// first, unless they're wanted right now.
    budget_bytes: usize,
    /// Queries in flight at once, cancelled ones included. DuckDB-Wasm runs
    /// one query slice at a time, so more in flight only makes each one
    /// slower, and a cancelled query still holds the worker: a page read it
    /// has started can't be stopped (sync XHRs; cancel lands between slices).
    max_in_flight: usize,
    slots: HashMap<u64, Slot<T, R>>,
    /// Cancelled requests that haven't answered yet. They count against
    /// `max_in_flight` until they do.
    draining: Vec<R>,
    used_bytes: usize,
    tick: u64,
    /// Bumped by each [`PageCache::invalidate`] (`live`).
    #[cfg(feature = "live")]
    generation: u64,
    /// Some loaded page has a re-read [`PageCache::take_refreshed`] hasn't
    /// taken yet.
    #[cfg(feature = "live")]
    landed: bool,
    #[cfg(test)]
    pub(crate) control: Control,
    /// Keep each page's changed rows: a column flashes.
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    track_changes: bool,
    /// A copy's reads in flight (`copy`), never cached: they count against
    /// `max_in_flight`, and with `live`'s re-reads against its limit.
    /// Cancelled, they join `draining`. Held by request, so an answer
    /// always frees its place, whatever became of the copy.
    #[cfg(feature = "copy")]
    copy_reads: Vec<(u64, R)>,
    /// The pages the copy would read now, in order, for the next plan.
    #[cfg(feature = "copy")]
    copy_wants: Vec<u64>,
    /// Every read started, and what for (the random test's: a read
    /// answered when sent has left the cache's books by the time it looks).
    #[cfg(test)]
    sent: Vec<(R, Sent)>,
}

/// What a read was started for (the random test's).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sent {
    /// The cache's: a first read or a re-read.
    Cache,
    Copy,
}

impl<T, R: Copy + PartialEq> PageCache<T, R> {
    pub(crate) fn new(
        rows: u64,
        page_rows: u64,
        budget_bytes: usize,
        max_in_flight: usize,
    ) -> Self {
        Self {
            page_rows: page_rows.max(1),
            rows,
            budget_bytes,
            max_in_flight: max_in_flight.max(1),
            slots: HashMap::new(),
            draining: Vec::new(),
            used_bytes: 0,
            tick: 0,
            #[cfg(feature = "live")]
            generation: 0,
            #[cfg(feature = "live")]
            landed: false,
            #[cfg(test)]
            control: Control::None,
            #[cfg(all(feature = "live", feature = "custom-cells"))]
            track_changes: false,
            #[cfg(feature = "copy")]
            copy_reads: Vec::new(),
            #[cfg(feature = "copy")]
            copy_wants: Vec::new(),
            #[cfg(test)]
            sent: Vec::new(),
        }
    }

    pub(crate) fn pages(&self) -> u64 {
        self.rows.div_ceil(self.page_rows)
    }

    /// The rows page `page` holds.
    pub(crate) fn rows_of(&self, page: u64) -> Range<u64> {
        let start = page * self.page_rows;
        start.min(self.rows)..(start + self.page_rows).min(self.rows)
    }

    /// Changes the row count (a CSV grows while it loads). A shrink forgets
    /// every page wholly past the new end, loaded or being read; and if the
    /// old last page was short, it no longer holds every row it covers: it's
    /// forgotten too. The requests out for what's forgotten are returned, in
    /// page order, for the caller to cancel (each counts as in flight until
    /// it answers).
    ///
    /// With `live`, a short last page that grows is kept instead, stale: it
    /// draws the rows it holds, placeholders past them, and [`PageCache::plan`]
    /// reads it again; a read of it in flight isn't cancelled, and the page
    /// is read once more after it lands. Shrinking still forgets it.
    pub(crate) fn set_rows(&mut self, rows: u64) -> Vec<R> {
        let old = std::mem::replace(&mut self.rows, rows);
        let mut cancel = Vec::new();
        if rows < old && !self.control().keep_past_shrink() {
            // Grown back, a page past the cut must be read anew, never drawn
            // from a read before it.
            let first = rows.div_ceil(self.page_rows);
            let mut past: Vec<u64> = self
                .slots
                .keys()
                .copied()
                .filter(|&page| page >= first)
                .collect();
            past.sort_unstable();
            for page in past {
                cancel.extend(self.forget(page));
            }
        }
        // Shrunk into a page that stays: it holds rows only up to the new
        // end, so rows that come back later aren't drawn from its reads.
        #[cfg(feature = "live")]
        if rows < old && !self.control().shrink_unclamped() {
            match self.slots.get_mut(&(rows / self.page_rows)) {
                Some(Slot::Loaded { live, .. }) => {
                    live.end = live.end.min(rows);
                    live.reading_end = live.reading_end.min(rows);
                }
                Some(Slot::Loading { end, .. }) => *end = (*end).min(rows),
                _ => {}
            }
        }
        if old.is_multiple_of(self.page_rows) || rows == old {
            return cancel;
        }
        let page = old / self.page_rows;
        #[cfg(feature = "live")]
        if rows > old && !self.control().drop_grown() {
            match self.slots.get_mut(&page) {
                Some(Slot::Loaded { live, .. }) => {
                    live.stale = true;
                    live.failed = false;
                    return cancel;
                }
                Some(Slot::Loading { stale, .. }) => {
                    *stale = true;
                    return cancel;
                }
                // A failure is forgotten, as without `live`: read anew.
                _ => {}
            }
        }
        cancel.extend(self.forget(page));
        cancel
    }

    /// Forgets `page`: a loaded one's bytes freed, a read of it out (or with
    /// `live` a re-read) moved to `draining` and returned to cancel.
    fn forget(&mut self, page: u64) -> Option<R> {
        match self.slots.remove(&page)? {
            Slot::Loaded {
                bytes,
                #[cfg(feature = "live")]
                live,
                ..
            } => {
                self.used_bytes -= bytes;
                #[cfg(feature = "live")]
                if let Some((request, _)) = live.reading {
                    self.draining.push(request);
                    return Some(request);
                }
                None
            }
            Slot::Loading { request, .. } => {
                self.draining.push(request);
                Some(request)
            }
            Slot::Failed(_) => None,
        }
    }

    /// Forgets every page (the reset: each index means another row now), as
    /// a shrink forgets the pages past its end: a loaded one's bytes freed,
    /// every read out for one moved to `draining` and returned to cancel,
    /// in page order. An answer to one is dropped, whatever it holds. With
    /// `keep_reads` (a closed table, whose reads `close` cancelled and whose
    /// places it never frees), a page with a read out is left as it is.
    pub(crate) fn forget_all(&mut self, keep_reads: bool) -> Vec<R> {
        // A closed table's loaded page being read again (`live`) keeps its
        // place, its rows dropped: they'd be drawn under indices that mean
        // other rows now. It holds the read as an unanswered first read.
        #[cfg(feature = "live")]
        if keep_reads {
            self.unload_rereads();
        }
        #[cfg(test)]
        let keep_reads = match self.control {
            Control::ResetKeepsPages => return Vec::new(),
            control => keep_reads || control == Control::ResetKeepsReads,
        };
        let mut pages: Vec<u64> = self
            .slots
            .iter()
            .filter(|(_, slot)| !(keep_reads && slot.holds_read()))
            .map(|(page, _)| *page)
            .collect();
        pages.sort_unstable();
        pages
            .into_iter()
            .filter_map(|page| self.forget(page))
            .collect()
    }

    /// Each loaded page being read again made a placeholder holding its
    /// read, its bytes freed (a closed table's reset).
    #[cfg(feature = "live")]
    fn unload_rereads(&mut self) {
        for slot in self.slots.values_mut() {
            if let Slot::Loaded { bytes, live, .. } = slot
                && let Some((request, _)) = live.reading
            {
                self.used_bytes -= *bytes;
                *slot = Slot::Loading {
                    request,
                    stale: false,
                    end: live.reading_end,
                    #[cfg(feature = "custom-cells")]
                    changed: RowSet::default(),
                };
            }
        }
    }

    /// Takes new paging in place (`replace_rows_with`), after the reset's
    /// [`PageCache::forget_all`]: no page is loaded, so none is read or
    /// drawn at the old size. What outlives a reset stays: the draining
    /// reads (still counted against the new `max_in_flight` until they
    /// answer), `live`'s generation and change tracking, the controls. A
    /// page size or read limit of 0 is read as 1, as [`PageCache::new`]
    /// reads it.
    pub(crate) fn repage(&mut self, page_rows: u64, budget_bytes: usize, max_in_flight: usize) {
        #[cfg(test)]
        let page_rows = if self.control == Control::RepageKeepsSize {
            self.page_rows
        } else {
            page_rows
        };
        #[cfg(test)]
        let max_in_flight = if self.control == Control::RepageKeepsLimit {
            self.max_in_flight
        } else {
            max_in_flight
        };
        self.page_rows = page_rows.max(1);
        self.budget_bytes = budget_bytes;
        self.max_in_flight = max_in_flight.max(1);
    }

    /// Whether `page` is loaded: a read of it now is a re-read (`live`).
    #[cfg(feature = "live")]
    pub(crate) fn is_loaded(&self, page: u64) -> bool {
        matches!(self.slots.get(&page), Some(Slot::Loaded { .. }))
    }

    /// Bytes held by loaded pages.
    pub(crate) fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub(crate) fn loaded_pages(&self) -> usize {
        self.slots
            .values()
            .filter(|slot| matches!(slot, Slot::Loaded { .. }))
            .count()
    }

    /// Requests for pages still wanted (with `live`, re-reads too).
    pub(crate) fn in_flight(&self) -> usize {
        self.slots
            .values()
            .filter(|slot| match slot {
                Slot::Loading { .. } => true,
                #[cfg(feature = "live")]
                Slot::Loaded { live, .. } => live.reading.is_some(),
                _ => false,
            })
            .count()
    }

    /// Every request still wanted, to cancel when the table goes away.
    pub(crate) fn requests(&self) -> impl Iterator<Item = R> + '_ {
        self.slots.values().filter_map(|slot| match slot {
            Slot::Loading { request, .. } => Some(*request),
            #[cfg(feature = "live")]
            Slot::Loaded { live, .. } => live.reading.map(|(request, _)| request),
            _ => None,
        })
    }

    /// Cancelled requests DuckDB hasn't answered yet.
    pub(crate) fn draining(&self) -> usize {
        self.draining.len()
    }

    pub(crate) fn row(&self, row: u64) -> RowState<'_, T> {
        let page = row / self.page_rows;
        match self.slots.get(&page) {
            // Past what a grown page was read with (`live`): not loaded yet.
            #[cfg(feature = "live")]
            Some(Slot::Loaded { live, .. }) if row >= live.end => RowState::Pending,
            Some(Slot::Loaded { page: data, .. }) => {
                RowState::Loaded(data, (row - page * self.page_rows) as usize)
            }
            Some(Slot::Failed(message)) => RowState::Failed(message),
            _ => RowState::Pending,
        }
    }

    /// Where the run of rows [`PageCache::row`] draws with their values,
    /// starting at `row`, ends (`follow`): `row` itself if it isn't loaded,
    /// at most the rows' end. A page grown past its read ends the run at
    /// the rows it was read with.
    #[cfg(feature = "follow")]
    pub(crate) fn loaded_through(&self, row: u64) -> u64 {
        let mut end = row.min(self.rows);
        while end < self.rows {
            let page = end / self.page_rows;
            let Some(Slot::Loaded { live, .. }) = self.slots.get(&page) else {
                break;
            };
            let page_end = self.rows_of(page).end.min(live.end);
            if page_end <= end {
                break;
            }
            end = page_end;
        }
        end
    }

    /// The pages worth having for the `visible` rows, most urgent first: the
    /// visible pages (from the edge the viewport is moving toward), then
    /// `prefetch` pages behind and `prefetch` ahead, doubled ahead while
    /// moving, nearest first.
    pub(crate) fn wanted(
        &self,
        visible: Range<u64>,
        direction: Direction,
        prefetch: u64,
    ) -> Vec<u64> {
        let pages = self.pages();
        if pages == 0 {
            return Vec::new();
        }
        let (first, last) = self.visible_span(&visible);
        let mut wanted: Vec<u64> = (first..=last).collect();
        if direction == Direction::Up {
            wanted.reverse();
        }
        let (ahead, behind) = match direction {
            Direction::Still => (prefetch, prefetch),
            Direction::Down | Direction::Up => (prefetch * 2, prefetch),
        };
        // The page `step` pages beyond the visible ones, below or above.
        let beyond = |down: bool, step: u64| {
            if down {
                last.checked_add(step).filter(|page| *page < pages)
            } else {
                first.checked_sub(step)
            }
        };
        let forward_is_down = direction != Direction::Up;
        for step in 1..=ahead.max(behind) {
            if step <= ahead {
                wanted.extend(beyond(forward_is_down, step));
            }
            if step <= behind {
                wanted.extend(beyond(!forward_is_down, step));
            }
        }
        wanted
    }

    /// How many pages the `visible` rows touch: the head of
    /// [`PageCache::wanted`]'s list, for [`PageCache::plan`].
    pub(crate) fn visible_pages(&self, visible: Range<u64>) -> usize {
        if self.pages() == 0 {
            return 0;
        }
        let (first, last) = self.visible_span(&visible);
        (last - first + 1) as usize
    }

    /// The first and last page the `visible` rows touch. Needs a page.
    fn visible_span(&self, visible: &Range<u64>) -> (u64, u64) {
        let pages = self.pages();
        let first = (visible.start / self.page_rows).min(pages - 1);
        let last = (visible.end.saturating_sub(1).max(visible.start) / self.page_rows)
            .clamp(first, pages - 1);
        (first, last)
    }

    /// Reconciles the cache with `wanted` (from [`PageCache::wanted`]):
    /// cancels in-flight pages that aren't wanted, forgets failures that
    /// aren't (so coming back retries them), marks wanted loaded pages as
    /// used, and picks what to fetch, up to the in-flight limit.
    ///
    /// The first `visible` pages of `wanted` are on screen. While any of them
    /// isn't loaded, no prefetch page starts: DuckDB-Wasm runs one query
    /// slice at a time, round-robin, so a prefetch in flight next to a
    /// visible page makes it finish as late as both. At 50 ms a page (the
    /// asteroids' sample) that never showed; at ~540 ms (a 1 GB file with
    /// 1,378 row groups) first rows took 2.7 s instead of one page's time.
    ///
    /// With `live`, a stale page that isn't wanted is dropped (its re-read
    /// cancelled), and stale pages are read again: the visible ones after
    /// the visible pages with nothing to show, the rest as prefetch, in
    /// `wanted`'s order, never more than `max_in_flight − 1` re-reads at
    /// once (so re-reads alone never fill every place).
    pub(crate) fn plan(&mut self, wanted: &[u64], visible: usize) -> Plan<R> {
        let mut cancel = Vec::new();
        #[cfg(feature = "live")]
        let control = self.control();
        #[cfg(feature = "live")]
        let used_bytes = &mut self.used_bytes;
        self.slots.retain(|page, slot| match slot {
            Slot::Loading { request, .. } if !wanted.contains(page) => {
                cancel.push(*request);
                false
            }
            Slot::Failed(_) => wanted.contains(page),
            // Rows known to be old aren't kept for later: scrolled back
            // to, the page loads as any other does.
            #[cfg(feature = "live")]
            Slot::Loaded { bytes, live, .. }
                if live.outdated() && !wanted.contains(page) && !control.reread_unwanted() =>
            {
                cancel.extend(live.reading.map(|(request, _)| request));
                *used_bytes -= *bytes;
                false
            }
            #[cfg(all(test, feature = "live"))]
            Slot::Loaded { live, .. } if control == Control::RestartStale && live.stale => {
                cancel.extend(live.reading.take().map(|(request, _)| request));
                true
            }
            _ => true,
        });
        self.draining.extend(cancel.iter().copied());
        self.tick += 1;
        let tick = self.tick;
        let mut in_flight = self.in_flight() + self.draining.len();
        #[cfg(feature = "copy")]
        {
            in_flight += self.copy_reads.len();
        }
        #[cfg(all(test, feature = "live"))]
        if self.control == Control::LimitWithoutDraining {
            in_flight -= self.draining.len();
        }
        let mut fetch = Vec::new();
        let visible = visible.min(wanted.len());
        // Loading or not asked for yet. A failed page isn't retried while it
        // stays in view, so it mustn't hold prefetch back.
        // With `live`, a grown page whose new rows are in view hasn't them
        // to show either, unless its re-read failed (it isn't read again
        // until its rows change, as a failed page isn't).
        let visible_missing = wanted[..visible]
            .iter()
            .any(|page| match self.slots.get(page) {
                None | Some(Slot::Loading { .. }) => true,
                #[cfg(feature = "live")]
                Some(Slot::Loaded { live, .. }) => {
                    live.end < self.rows_of(*page).end && !live.failed
                }
                _ => false,
            });
        let reach = if visible_missing {
            visible
        } else {
            wanted.len()
        };
        #[cfg(any(feature = "live", feature = "copy"))]
        let mut rereads = Rereads {
            in_flight: self.background_reads(),
            limit: self.background_limit(),
            visible_done: false,
            #[cfg(feature = "copy")]
            visible_missing,
            #[cfg(feature = "copy")]
            copy: 0,
            #[cfg(feature = "copy")]
            copy_at: 0,
        };
        for (index, page) in wanted.iter().enumerate() {
            // Past the visible pages: their re-reads and the copy's reads go
            // before prefetch.
            #[cfg(any(feature = "live", feature = "copy"))]
            if index == visible {
                self.after_visible(&wanted[..visible], &mut rereads, &mut in_flight, &mut fetch);
            }
            if index >= reach {
                // Still mark loaded prefetch pages as used, so they aren't
                // evicted while the visible ones load.
                if let Some(Slot::Loaded { used, .. }) = self.slots.get_mut(page) {
                    *used = tick;
                }
                continue;
            }
            // A prefetch page the copy is reading, or was just granted, isn't
            // read twice at once, first read or re-read (a grown last page,
            // whose new rows the copy reads itself): the copy's isn't cached,
            // and the cache reads it once the copy's lands, if it's still
            // wanted.
            #[cfg(feature = "copy")]
            let copy_reads_it = index >= visible && self.copy_has(*page, rereads.copy);
            #[cfg(all(feature = "live", not(feature = "copy")))]
            let copy_reads_it = false;
            match self.slots.get_mut(page) {
                Some(Slot::Loaded { used, .. }) => {
                    *used = tick;
                    #[cfg(feature = "live")]
                    if index >= visible && !copy_reads_it {
                        self.reread(&[*page], &mut rereads, &mut in_flight, &mut fetch);
                    }
                }
                Some(_) => {}
                #[cfg(feature = "copy")]
                None if copy_reads_it => {}
                None if in_flight < self.max_in_flight => {
                    fetch.push(*page);
                    in_flight += 1;
                }
                None => {}
            }
        }
        #[cfg(any(feature = "live", feature = "copy"))]
        self.after_visible(&wanted[..visible], &mut rereads, &mut in_flight, &mut fetch);
        #[cfg(all(test, feature = "live"))]
        if self.control.reread_unwanted() {
            let unwanted: Vec<u64> = self
                .slots
                .keys()
                .copied()
                .filter(|page| !wanted.contains(page))
                .collect();
            self.reread(&unwanted, &mut rereads, &mut in_flight, &mut fetch);
        }
        Plan {
            fetch,
            cancel,
            #[cfg(feature = "copy")]
            copy: rereads.copy,
            #[cfg(feature = "copy")]
            copy_at: rereads.copy_at,
        }
    }

    /// Once a plan, after the visible pages with nothing to show and before
    /// prefetch: the visible pages' re-reads (`live`) into `fetch`, then the
    /// copy's reads (`copy`), none while a visible page has nothing to show.
    #[cfg(any(feature = "live", feature = "copy"))]
    #[cfg_attr(not(feature = "live"), expect(clippy::ptr_arg))]
    fn after_visible(
        &self,
        visible: &[u64],
        rereads: &mut Rereads,
        in_flight: &mut usize,
        fetch: &mut Vec<u64>,
    ) {
        if std::mem::replace(&mut rereads.visible_done, true) {
            return;
        }
        #[cfg(feature = "live")]
        self.reread(visible, rereads, in_flight, fetch);
        #[cfg(not(feature = "live"))]
        let _ = visible;
        #[cfg(feature = "copy")]
        if !rereads.visible_missing {
            let places = (rereads.limit.saturating_sub(rereads.in_flight))
                .min(self.max_in_flight.saturating_sub(*in_flight));
            let copy = self.copy_wants.len().min(places);
            *in_flight += copy;
            rereads.in_flight += copy;
            rereads.copy = copy;
            if copy > 0 {
                rereads.copy_at = fetch.len();
            }
        }
        #[cfg(not(feature = "copy"))]
        let _ = (in_flight, fetch);
    }

    /// The reads beside the cache's own in flight: `live`'s re-reads and
    /// `copy`'s reads.
    #[cfg(any(feature = "live", feature = "copy"))]
    fn background_reads(&self) -> usize {
        #[cfg(feature = "live")]
        let rereads = self.rereading();
        #[cfg(not(feature = "live"))]
        let rereads = 0;
        #[cfg(feature = "copy")]
        let copying = self.copy_reads.len();
        #[cfg(not(feature = "copy"))]
        let copying = 0;
        rereads + copying
    }

    /// The most reads beside the cache's own at once: one fewer than
    /// `max_in_flight`, so a visible page always finds a place, and at
    /// least one, so they go on at a `max_in_flight` of 1.
    #[cfg(any(feature = "live", feature = "copy"))]
    pub(crate) fn background_limit(&self) -> usize {
        (self.max_in_flight - 1).max(1)
    }

    /// Drops `page` as the budget's eviction would (tests).
    #[cfg(all(test, feature = "copy"))]
    pub(crate) fn evict_page(&mut self, page: u64) {
        if let Some(Slot::Loaded { bytes, .. }) = self.slots.remove(&page) {
            self.used_bytes -= bytes;
        }
    }

    /// Rows a page holds (`copy`, and the tests).
    #[cfg(any(test, feature = "copy"))]
    pub(crate) fn page_rows(&self) -> u64 {
        self.page_rows
    }

    /// The copy would read `pages` now, in order (`copy`): the next
    /// [`PageCache::plan`] grants the first it can ([`Plan::copy`]).
    #[cfg(feature = "copy")]
    pub(crate) fn set_copy_wants(&mut self, pages: Vec<u64>) {
        self.copy_wants = pages;
    }

    /// The pages the last plan granted the copy ([`Plan::copy`] of them),
    /// to read now.
    #[cfg(feature = "copy")]
    pub(crate) fn take_copy_grant(&mut self, granted: usize) -> Vec<u64> {
        let mut pages = std::mem::take(&mut self.copy_wants);
        pages.truncate(granted);
        pages
    }

    /// Whether the copy is reading `page`, or is granted it among the first
    /// `granted` of its wants (`copy`).
    #[cfg(feature = "copy")]
    fn copy_has(&self, page: u64, granted: usize) -> bool {
        self.copy_reads.iter().any(|(read, _)| *read == page)
            || self.copy_wants[..granted.min(self.copy_wants.len())].contains(&page)
    }

    /// The copy's read of `page` was sent as `request` (`copy`).
    #[cfg(feature = "copy")]
    pub(crate) fn copy_started(&mut self, page: u64, request: R) {
        self.copy_reads.push((page, request));
        #[cfg(test)]
        self.sent.push((request, Sent::Copy));
    }

    /// A copy's read was cancelled (`copy`): it drains as the cache's do,
    /// counted in flight until it answers ([`PageCache::copy_answered`]).
    #[cfg(feature = "copy")]
    pub(crate) fn copy_cancelled(&mut self, request: R) {
        if let Some(index) = self
            .copy_reads
            .iter()
            .position(|(_, read)| *read == request)
        {
            self.copy_reads.remove(index);
            self.draining.push(request);
        }
    }

    /// A copy's read answered (`copy`), whether the copy still wants it or
    /// not: its place frees.
    #[cfg(feature = "copy")]
    pub(crate) fn copy_answered(&mut self, request: R) {
        if let Some(index) = self
            .copy_reads
            .iter()
            .position(|(_, read)| *read == request)
        {
            self.copy_reads.remove(index);
        } else if let Some(index) = self.draining.iter().position(|read| *read == request) {
            self.draining.remove(index);
        }
    }

    /// The copy's reads in flight, cancelled ones still answering not
    /// included (`copy`).
    #[cfg(feature = "copy")]
    pub(crate) fn copy_reads(&self) -> usize {
        self.copy_reads.len()
    }

    /// Whether the cache is reading `page` (`copy`): a first read, or with
    /// `live` a re-read. A copy waits for it rather than reading the page a
    /// second time, even a read sent before the rows grew, short of the
    /// rows the copy wants: once it lands, the copy reads the rest itself
    /// (or takes the cache's next re-read).
    #[cfg(feature = "copy")]
    pub(crate) fn loading(&self, page: u64) -> bool {
        match self.slots.get(&page) {
            Some(Slot::Loading { .. }) => true,
            #[cfg(feature = "live")]
            Some(Slot::Loaded { live, .. }) => live.reading.is_some(),
            _ => false,
        }
    }

    /// `page`, if it's loaded and holds its rows up to `end` (`copy`): with
    /// `live`, as drawn, a stale page's drawn rows; a last page grown since
    /// it was read doesn't hold the rows past its read.
    #[cfg(feature = "copy")]
    pub(crate) fn holding(&self, page: u64, end: u64) -> Option<&T> {
        #[cfg(not(feature = "live"))]
        let _ = end;
        #[cfg(all(test, feature = "live"))]
        let end = if self.control == Control::HoldingWithoutEnd {
            0
        } else {
            end
        };
        match self.slots.get(&page) {
            #[cfg(feature = "live")]
            Some(Slot::Loaded { live, .. }) if live.end < end => None,
            Some(Slot::Loaded { page, .. }) => Some(page),
            _ => None,
        }
    }

    /// Adds `pages`' wanted re-reads to `fetch`, under the in-flight limit
    /// and the re-reads' own.
    #[cfg(feature = "live")]
    fn reread(
        &self,
        pages: &[u64],
        rereads: &mut Rereads,
        in_flight: &mut usize,
        fetch: &mut Vec<u64>,
    ) {
        for page in pages {
            let wants = matches!(self.slots.get(page), Some(Slot::Loaded { live, .. }) if live.wants_read());
            if wants
                && *in_flight < self.max_in_flight
                && rereads.in_flight < rereads.limit
                && !fetch.contains(page)
            {
                fetch.push(*page);
                *in_flight += 1;
                rereads.in_flight += 1;
            }
        }
    }

    /// `page`'s query was sent as `request`. With `live`, a loaded page's
    /// is a re-read: it keeps drawing until the read lands.
    pub(crate) fn started(&mut self, page: u64, request: R) {
        #[cfg(test)]
        self.sent.push((request, Sent::Cache));
        #[cfg(feature = "live")]
        let end = self.rows_of(page).end;
        #[cfg(feature = "live")]
        if let Some(Slot::Loaded { live, .. }) = self.slots.get_mut(&page) {
            live.reading = Some((request, self.generation));
            live.reading_end = end;
            live.stale = false;
            return;
        }
        self.slots.insert(
            page,
            Slot::Loading {
                request,
                #[cfg(feature = "live")]
                stale: false,
                #[cfg(feature = "live")]
                end,
                #[cfg(all(feature = "live", feature = "custom-cells"))]
                changed: RowSet::default(),
            },
        );
    }

    /// `request` for `page` returned. Kept only if that request is still the
    /// page's (not cancelled or superseded); then pages outside `wanted` are
    /// evicted, least recently used first, until the cache fits its budget.
    /// Returns whether the page was kept.
    ///
    /// With `live`, a re-read's page replaces the one drawn (its bytes
    /// swapped for the old page's), and waits for
    /// [`PageCache::take_refreshed`]; a page invalidated during its read is
    /// kept, and read again.
    pub(crate) fn loaded(
        &mut self,
        page: u64,
        request: R,
        data: T,
        bytes: usize,
        wanted: &[u64],
    ) -> bool {
        self.finished(request);
        #[cfg(feature = "live")]
        if let Some(Slot::Loaded {
            page: drawn,
            bytes: held,
            used,
            live,
        }) = self.slots.get_mut(&page)
        {
            let Some((_, generation)) = live.reading.filter(|(read, _)| *read == request) else {
                return false;
            };
            self.tick += 1;
            *drawn = data;
            self.used_bytes = self.used_bytes - *held + bytes;
            *held = bytes;
            *used = self.tick;
            live.reading = None;
            live.end = live.reading_end;
            live.landed = Some(generation);
            // Compared (`changes`); those invalidated during the read are
            // compared again by the next one.
            #[cfg(feature = "custom-cells")]
            {
                live.changed = std::mem::take(&mut live.changed_during);
            }
            self.landed = true;
            #[cfg(test)]
            if self.control == Control::KeepOnReread {
                return true;
            }
            self.evict(wanted);
            return true;
        }
        let Some(Slot::Loading {
            request: read,
            #[cfg(feature = "live")]
            stale,
            #[cfg(feature = "live")]
            end,
            #[cfg(all(feature = "live", feature = "custom-cells"))]
            changed,
        }) = self.slots.get_mut(&page)
        else {
            return false;
        };
        if *read != request {
            return false;
        }
        #[cfg(feature = "live")]
        let (stale, end) = (*stale, *end);
        // Invalidated during its first read: compared by the next read.
        #[cfg(all(feature = "live", feature = "custom-cells"))]
        let changed = std::mem::take(changed);
        self.tick += 1;
        self.slots.insert(
            page,
            Slot::Loaded {
                page: data,
                bytes,
                used: self.tick,
                #[cfg(feature = "live")]
                live: Live {
                    #[cfg(feature = "custom-cells")]
                    changed,
                    ..Live::new(stale, end)
                },
            },
        );
        self.used_bytes += bytes;
        self.evict(wanted);
        true
    }

    /// `request` for `page` failed. The rows show the error while they're
    /// in view; once they aren't, [`PageCache::plan`] forgets the failure, so
    /// coming back retries the page.
    ///
    /// With `live`, a failed re-read keeps the old page drawn, still stale,
    /// and isn't read again until its rows are invalidated again or
    /// [`PageCache::forget_failed`].
    pub(crate) fn failed(&mut self, page: u64, request: R, message: String) {
        self.finished(request);
        #[cfg(feature = "live")]
        if let Some(Slot::Loaded { live, .. }) = self.slots.get_mut(&page) {
            if live.reading.is_some_and(|(read, _)| read == request) {
                live.reading = None;
                live.stale = true;
                live.failed = true;
                #[cfg(feature = "custom-cells")]
                live.read_ended();
            }
            return;
        }
        if matches!(self.slots.get(&page), Some(Slot::Loading { request: r, .. }) if *r == request)
        {
            self.slots.insert(page, Slot::Failed(message));
        }
    }

    /// Whether any page's read failed (and the failure isn't forgotten).
    pub(crate) fn has_failed(&self) -> bool {
        self.slots.values().any(|slot| match slot {
            Slot::Failed(_) => true,
            #[cfg(feature = "live")]
            Slot::Loaded { live, .. } => live.failed,
            _ => false,
        })
    }

    /// Forgets every failure, so the next [`PageCache::plan`] fetches those
    /// pages again if they're wanted. Returns whether there were any.
    pub(crate) fn forget_failed(&mut self) -> bool {
        let before = self.slots.len();
        #[cfg(feature = "live")]
        let mut rereads = false;
        #[cfg(feature = "live")]
        for slot in self.slots.values_mut() {
            if let Slot::Loaded { live, .. } = slot {
                rereads |= std::mem::take(&mut live.failed);
            }
        }
        self.slots
            .retain(|_, slot| !matches!(slot, Slot::Failed(_)));
        #[cfg(feature = "live")]
        if rereads {
            return true;
        }
        self.slots.len() != before
    }

    /// `rows` changed in the source (`live`): their pages that are loaded
    /// or loading go stale, and [`PageCache::plan`] reads the wanted ones
    /// again. Returns this invalidation's generation, which grows with each.
    #[cfg(feature = "live")]
    pub(crate) fn invalidate(&mut self, rows: Range<u64>) -> u64 {
        self.generation += 1;
        if rows.start < rows.end {
            let pages = rows.start / self.page_rows..=(rows.end - 1) / self.page_rows;
            #[cfg(feature = "custom-cells")]
            let (page_rows, track) = (self.page_rows, self.track_changes);
            for (page, slot) in &mut self.slots {
                if !pages.contains(page) {
                    continue;
                }
                // The rows of this page that changed.
                #[cfg(feature = "custom-cells")]
                let mine = rows.start.max(page * page_rows)..rows.end.min((page + 1) * page_rows);
                match slot {
                    #[cfg(not(feature = "custom-cells"))]
                    Slot::Loading { stale, .. } => *stale = true,
                    #[cfg(feature = "custom-cells")]
                    Slot::Loading { stale, changed, .. } => {
                        *stale = true;
                        if track {
                            changed.add(mine);
                        }
                    }
                    Slot::Loaded { live, .. } => {
                        live.stale = true;
                        live.failed = false;
                        #[cfg(feature = "custom-cells")]
                        if track {
                            live.note_change(mine);
                        }
                    }
                    Slot::Failed(_) => {}
                }
            }
        }
        self.generation
    }

    /// Keep each page's changed rows from now on: a column flashes (`live`
    /// with `custom-cells`). Off, pages keep none and nothing is compared.
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    pub(crate) fn track_changes(&mut self, track: bool) {
        self.track_changes = track;
        if !track {
            for slot in self.slots.values_mut() {
                match slot {
                    Slot::Loading { changed, .. } => *changed = RowSet::default(),
                    Slot::Loaded { live, .. } => {
                        live.changed = RowSet::default();
                        live.changed_during = RowSet::default();
                    }
                    Slot::Failed(_) => {}
                }
            }
        }
    }

    /// When `request`, `page`'s re-read, lands: the page it replaces and
    /// the rows invalidated since that page's read started, during this
    /// read included, to compare (`live` with `custom-cells`). `None` for
    /// any other answer, or nothing to compare.
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    pub(crate) fn changes(&self, page: u64, request: R) -> Option<(&T, RowSet)> {
        let Some(Slot::Loaded {
            page: drawn, live, ..
        }) = self.slots.get(&page)
        else {
            return None;
        };
        live.reading.filter(|(read, _)| *read == request)?;
        let mut rows = live.changed.clone();
        rows.extend(live.changed_during.clone());
        // A grown page's rows past what it was read with weren't drawn:
        // nothing to compare them with.
        rows.truncate(live.end.min(live.reading_end));
        (!rows.is_empty()).then_some((drawn, rows))
    }

    /// The re-reads that landed since the last call, each once: those whose
    /// pages touch the `visible` rows, as (the rows the read holds: a grown
    /// page's up to where it was read, the generation its read started at),
    /// in page order. The others are dropped: a page
    /// re-read off screen reports nothing, then or later.
    #[cfg(feature = "live")]
    pub(crate) fn take_refreshed(&mut self, visible: Range<u64>) -> Vec<(Range<u64>, u64)> {
        if !std::mem::take(&mut self.landed) {
            return Vec::new();
        }
        let mut refreshed: Vec<(u64, u64, u64)> = Vec::new();
        for (page, slot) in &mut self.slots {
            if let Slot::Loaded { live, .. } = slot
                && let Some(generation) = live.landed.take()
            {
                refreshed.push((*page, live.end, generation));
            }
        }
        refreshed.sort_unstable();
        refreshed
            .into_iter()
            .map(|(page, end, generation)| {
                let rows = self.rows_of(page);
                (rows.start..rows.end.min(end), generation)
            })
            .filter(|(rows, _)| rows.start < visible.end && visible.start < rows.end)
            .collect()
    }

    /// Re-reads in flight (`live`).
    #[cfg(feature = "live")]
    fn rereading(&self) -> usize {
        self.slots
            .values()
            .filter(|slot| matches!(slot, Slot::Loaded { live, .. } if live.reading.is_some()))
            .count()
    }

    fn control(&self) -> Control {
        #[cfg(test)]
        return self.control;
        #[cfg(not(test))]
        Control
    }

    /// `request` for `page` answered [`PageError::Cancelled`](crate::PageError).
    /// With `live`, a re-read the table didn't cancel (its source refused it)
    /// frees its place and leaves the page drawn, read again at its rows'
    /// next invalidation (not at once: a source that keeps refusing would be
    /// asked every turn).
    pub(crate) fn cancelled(&mut self, page: u64, request: R) {
        self.finished(request);
        #[cfg(feature = "live")]
        if let Some(Slot::Loaded { live, .. }) = self.slots.get_mut(&page)
            && live.reading.is_some_and(|(read, _)| read == request)
        {
            live.reading = None;
            #[cfg(feature = "custom-cells")]
            live.read_ended();
        }
        #[cfg(not(feature = "live"))]
        let _ = page;
    }

    /// `request` answered (a cancelled request, or any other): it no longer
    /// holds a place in flight. `loaded` and `failed` call this themselves.
    pub(crate) fn finished(&mut self, request: R) {
        self.draining.retain(|draining| *draining != request);
    }

    /// The loaded pages, and whether each is being read again (the random
    /// test's: `state/random.rs`).
    #[cfg(test)]
    pub(crate) fn loaded_slots(&self) -> impl Iterator<Item = (u64, &T, bool)> + '_ {
        self.slots.iter().filter_map(|(page, slot)| match slot {
            #[cfg(feature = "live")]
            Slot::Loaded {
                page: data, live, ..
            } => Some((*page, data, live.reading.is_some())),
            #[cfg(not(feature = "live"))]
            Slot::Loaded { page: data, .. } => Some((*page, data, false)),
            _ => None,
        })
    }

    /// Whether `page` is loaded and its last re-read failed (the random
    /// test's): a grown page's rows past its read stay placeholders.
    #[cfg(test)]
    pub(crate) fn reread_failed(&self, page: u64) -> bool {
        #[cfg(feature = "live")]
        return matches!(self.slots.get(&page), Some(Slot::Loaded { live, .. }) if live.failed);
        #[cfg(not(feature = "live"))]
        {
            let _ = page;
            false
        }
    }

    /// What `request` was started for (the random test's).
    #[cfg(test)]
    pub(crate) fn sent_as(&self, request: R) -> Option<Sent> {
        let at = self.sent.iter().rposition(|(sent, _)| *sent == request)?;
        Some(self.sent[at].1)
    }

    #[cfg(test)]
    pub(crate) fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    fn evict(&mut self, wanted: &[u64]) {
        while self.used_bytes > self.budget_bytes {
            let oldest = self
                .slots
                .iter()
                .filter_map(|(page, slot)| match slot {
                    // A page being read again stays until its read lands or
                    // `plan` cancels it: its read counts in flight.
                    #[cfg(feature = "live")]
                    Slot::Loaded { live, .. } if live.reading.is_some() => None,
                    Slot::Loaded { used, bytes, .. } if !wanted.contains(page) => {
                        Some((*used, *page, *bytes))
                    }
                    _ => None,
                })
                .min();
            let Some((_, page, bytes)) = oldest else {
                return;
            };
            self.slots.remove(&page);
            self.used_bytes -= bytes;
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(all(feature = "live", feature = "custom-cells"))]
    #[test]
    fn row_sets_merge() {
        let mut set = super::RowSet::default();
        for rows in [5..7, 0..2, 6..9, 2..3, 20..21, 12..12] {
            set.add(rows);
        }
        assert_eq!(set.ranges(), [0..3, 5..9, 20..21]);
        set.add(3..20);
        assert_eq!(set.ranges(), std::slice::from_ref(&(0..21)));
    }

    use super::*;

    type Cache = PageCache<&'static str, u32>;

    /// A plan with no copy's reads granted.
    fn plan_of(fetch: Vec<u64>, cancel: Vec<u32>) -> Plan<u32> {
        Plan {
            fetch,
            cancel,
            #[cfg(feature = "copy")]
            copy: 0,
            #[cfg(feature = "copy")]
            copy_at: 0,
        }
    }

    #[test]
    fn wanted_orders_visible_then_nearest_prefetch() {
        let cache = Cache::new(10_000, 100, 1 << 20, 4);
        assert_eq!(
            cache.wanted(250..380, Direction::Still, 2),
            vec![2, 3, 4, 1, 5, 0]
        );
        // Moving: twice as far ahead; moving up, the visible pages bottom-up.
        assert_eq!(
            cache.wanted(250..380, Direction::Down, 1),
            vec![2, 3, 4, 1, 5]
        );
        assert_eq!(
            cache.wanted(250..380, Direction::Up, 1),
            vec![3, 2, 1, 4, 0]
        );
    }

    #[test]
    fn wanted_stays_inside_the_table() {
        let cache = Cache::new(250, 100, 1 << 20, 4);
        assert_eq!(cache.wanted(0..30, Direction::Still, 3), vec![0, 1, 2]);
        assert_eq!(cache.wanted(230..250, Direction::Down, 3), vec![2, 1, 0]);
        assert_eq!(cache.rows_of(2), 200..250);
        assert!(
            Cache::new(0, 100, 0, 1)
                .wanted(0..0, Direction::Still, 2)
                .is_empty()
        );
    }

    #[test]
    fn plan_limits_in_flight_and_cancels_stale() {
        let mut cache = Cache::new(10_000, 100, 1 << 20, 2);
        let plan = cache.plan(&[5, 6, 7], 0);
        assert_eq!(plan, plan_of(vec![5, 6], vec![]));
        cache.started(5, 50);
        cache.started(6, 60);
        // The viewport jumped: both in-flight pages are stale. They're
        // cancelled, but DuckDB keeps reading them, so nothing new starts
        // until they answer.
        let plan = cache.plan(&[90, 91], 0);
        assert!(plan.fetch.is_empty());
        let mut cancelled = plan.cancel;
        cancelled.sort();
        assert_eq!(cancelled, vec![50, 60]);
        assert_eq!((cache.in_flight(), cache.draining()), (0, 2));
        cache.finished(50);
        assert_eq!(cache.plan(&[90, 91], 0).fetch, vec![90]);
        cache.started(90, 90);
        // A cancelled request that won the race still frees its place.
        assert!(!cache.loaded(6, 60, "late", 5, &[90, 91]));
        assert_eq!(cache.draining(), 0);
        assert_eq!(cache.plan(&[90, 91], 0).fetch, vec![91]);
    }

    #[test]
    fn a_cancelled_or_superseded_answer_is_dropped() {
        let mut cache = Cache::new(10_000, 100, 1 << 20, 4);
        cache.plan(&[1], 0);
        cache.started(1, 10);
        cache.plan(&[2], 0);
        assert!(!cache.loaded(1, 10, "late", 5, &[2]));
        assert_eq!(cache.row(150), RowState::Pending);
        cache.started(1, 11);
        assert!(!cache.loaded(1, 10, "stale", 5, &[1]));
        assert!(cache.loaded(1, 11, "fresh", 5, &[1]));
        assert_eq!(cache.row(150), RowState::Loaded(&"fresh", 50));
    }

    #[test]
    fn prefetch_waits_for_the_visible_pages() {
        let mut cache: PageCache<&str, u32> = PageCache::new(10_000, 100, 1_000, 3);
        let wanted = cache.wanted(250..380, Direction::Still, 1);
        let visible = cache.visible_pages(250..380);
        assert_eq!((wanted.clone(), visible), (vec![2, 3, 4, 1], 2));
        // Only the visible pages start, though the limit allows a third.
        let plan = cache.plan(&wanted, visible);
        assert_eq!(plan.fetch, vec![2, 3]);
        cache.started(2, 20);
        cache.started(3, 30);
        assert!(cache.loaded(2, 20, "p", 5, &wanted));
        assert_eq!(cache.plan(&wanted, visible).fetch, Vec::<u64>::new());
        // Every visible page in: prefetch goes out.
        assert!(cache.loaded(3, 30, "p", 5, &wanted));
        assert_eq!(cache.plan(&wanted, visible).fetch, vec![4, 1]);
    }

    #[test]
    fn a_failed_visible_page_doesnt_hold_prefetch() {
        let mut cache: PageCache<&str, u32> = PageCache::new(10_000, 100, 1_000, 3);
        let wanted = cache.wanted(250..380, Direction::Still, 1);
        let visible = cache.visible_pages(250..380);
        cache.plan(&wanted, visible);
        cache.started(2, 20);
        cache.started(3, 30);
        cache.failed(2, 20, "network".into());
        assert!(cache.loaded(3, 30, "p", 5, &wanted));
        assert_eq!(cache.plan(&wanted, visible).fetch, vec![4, 1]);
    }

    #[test]
    fn evicts_least_recently_used_but_never_wanted() {
        let mut cache = Cache::new(10_000, 100, 25, 8);
        for page in 0..3 {
            cache.started(page, page as u32);
            assert!(cache.loaded(page, page as u32, "p", 10, &[]));
        }
        // 30 bytes > 25: page 0, the oldest, went.
        assert_eq!(cache.loaded_pages(), 2);
        assert_eq!(cache.used_bytes(), 20);
        assert_eq!(cache.row(0), RowState::Pending);
        // Touch page 1, then load page 3: page 2 is now the oldest.
        cache.plan(&[1], 0);
        cache.started(3, 3);
        cache.loaded(3, 3, "p", 10, &[1, 3]);
        assert!(matches!(cache.row(100), RowState::Loaded(..)));
        assert_eq!(cache.row(200), RowState::Pending);
        // Everything wanted: over budget, but nothing visible is dropped.
        cache.started(4, 4);
        cache.loaded(4, 4, "p", 10, &[1, 3, 4]);
        assert_eq!(cache.loaded_pages(), 3);
        assert_eq!(cache.used_bytes(), 30);
    }

    /// Without `live` (with it, the page is kept: `a_grown_page_is_kept`).
    #[cfg(not(feature = "live"))]
    #[test]
    fn growing_forgets_the_short_last_page() {
        let mut cache = Cache::new(250, 100, 1 << 20, 4);
        for page in 0..3 {
            cache.started(page, page as u32);
        }
        assert!(cache.loaded(0, 0, "full", 10, &[]));
        assert!(cache.loaded(2, 2, "short", 10, &[]));
        // Page 2 held rows 200..250 of 200..300: gone once there are more.
        assert_eq!(cache.set_rows(400), Vec::<u32>::new());
        assert_eq!(cache.row(210), RowState::Pending);
        assert_eq!(cache.used_bytes(), 10);
        assert!(matches!(cache.row(10), RowState::Loaded(..)));
        assert_eq!(cache.pages(), 4);
        // A short page still loading: cancelled, and draining until it answers.
        cache.started(3, 3);
        assert_eq!(cache.set_rows(450), Vec::<u32>::new());
        assert_eq!(cache.set_rows(450), Vec::<u32>::new());
        let mut cache = Cache::new(250, 100, 1 << 20, 4);
        cache.started(2, 2);
        assert_eq!(cache.set_rows(300), vec![2]);
        assert_eq!(cache.draining(), 1);
        assert!(!cache.loaded(2, 2, "late", 10, &[]));
        assert_eq!(cache.draining(), 0);
        // Whole pages stay.
        let mut cache = Cache::new(200, 100, 1 << 20, 4);
        cache.started(1, 1);
        assert!(cache.loaded(1, 1, "full", 10, &[]));
        assert_eq!(cache.set_rows(300), Vec::<u32>::new());
        assert!(matches!(cache.row(150), RowState::Loaded(..)));
    }

    #[test]
    fn shrinking_forgets_every_page_past_the_new_end() {
        let mut cache = Cache::new(500, 100, 1 << 20, 4);
        for page in 0..4 {
            cache.started(page, page as u32);
        }
        for page in [0, 1, 3] {
            assert!(cache.loaded(page, page as u32, "page", 10, &[]));
        }
        cache.started(4, 4);
        cache.failed(2, 2, "broken".into());
        // Rows 150.. are cut: page 1 is kept (short now), pages 2 to 4 are
        // forgotten, the failure and the loaded page with it, and page 4's
        // read cancelled, draining until it answers.
        assert_eq!(cache.set_rows(150), vec![4]);
        assert_eq!((cache.used_bytes(), cache.draining()), (20, 1));
        assert!(matches!(cache.row(120), RowState::Loaded(..)));
        // Grown back, nothing past the cut is drawn from before it.
        cache.set_rows(500);
        for row in [210, 350, 450] {
            assert_eq!(cache.row(row), RowState::Pending, "row {row}");
        }
        // To a page's start: that page is past the end too.
        let mut cache = Cache::new(300, 100, 1 << 20, 4);
        cache.started(1, 1);
        assert!(cache.loaded(1, 1, "page", 10, &[]));
        assert_eq!(cache.set_rows(100), Vec::<u32>::new());
        assert_eq!(cache.used_bytes(), 0);
    }

    #[test]
    fn forgotten_failures_load_again_in_view() {
        let mut cache: Cache = PageCache::new(10_000, 1000, 1 << 20, 3);
        let plan = cache.plan(&[0], 1);
        assert_eq!(plan.fetch, vec![0]);
        cache.started(0, 1);
        cache.failed(0, 1, "network".into());
        assert!(cache.plan(&[0], 1).fetch.is_empty());
        assert!(cache.has_failed());
        assert!(cache.forget_failed());
        assert!(!cache.has_failed());
        assert!(!cache.forget_failed());
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
    }

    #[test]
    fn failures_stay_while_in_view_then_retry() {
        let mut cache = Cache::new(1_000, 100, 1 << 20, 4);
        cache.plan(&[0], 0);
        cache.started(0, 1);
        cache.failed(0, 1, "network".into());
        assert_eq!(cache.row(5), RowState::Failed("network"));
        // Still in view: shown, not hammered.
        assert!(cache.plan(&[0], 0).fetch.is_empty());
        // Scrolled away, then back: asked for again.
        cache.plan(&[5], 0);
        assert_eq!(cache.row(5), RowState::Pending);
        assert_eq!(cache.plan(&[0], 0).fetch, vec![0]);
    }

    /// A cache with pages 0..`pages` loaded, nothing in flight.
    #[cfg(feature = "live")]
    fn loaded_cache(pages: u64, max_in_flight: usize) -> Cache {
        let mut cache = Cache::new(100_000, 100, 1 << 20, max_in_flight);
        for page in 0..pages {
            cache.started(page, 1000 + page as u32);
            assert!(cache.loaded(page, 1000 + page as u32, "old", 10, &[]));
        }
        cache
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_stale_page_draws_until_its_read_lands() {
        let mut cache = loaded_cache(1, 3);
        let generation = cache.invalidate(10..11);
        assert_eq!(generation, 1);
        assert_eq!(cache.invalidate(10..11), 2, "each call a new generation");
        // Still drawn, stale: re-read now.
        assert_eq!(cache.row(10), RowState::Loaded(&"old", 10));
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        cache.started(0, 1);
        assert_eq!(cache.row(10), RowState::Loaded(&"old", 10));
        assert_eq!((cache.in_flight(), cache.used_bytes()), (1, 10));
        assert!(cache.plan(&[0], 1).fetch.is_empty(), "one read per page");
        assert!(cache.loaded(0, 1, "new", 12, &[0]));
        assert_eq!(cache.row(10), RowState::Loaded(&"new", 10));
        // The bytes swapped, not added.
        assert_eq!((cache.in_flight(), cache.used_bytes()), (0, 12));
        assert_eq!(cache.take_refreshed(0..30), vec![(0..100, 2)]);
        assert!(cache.take_refreshed(0..30).is_empty(), "taken once");
    }

    #[cfg(feature = "live")]
    #[test]
    fn invalidated_during_a_read_reads_once_more() {
        // During a re-read: ten invalidations, one more read, none cancelled.
        let mut cache = loaded_cache(1, 3);
        cache.invalidate(0..1);
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        cache.started(0, 1);
        for _ in 0..10 {
            cache.invalidate(0..100);
            let plan = cache.plan(&[0], 1);
            assert_eq!(plan, plan_of(vec![], vec![]));
        }
        assert!(cache.loaded(0, 1, "newer", 10, &[0]));
        assert_eq!(
            cache.row(0),
            RowState::Loaded(&"newer", 0),
            "drawn meanwhile"
        );
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        cache.started(0, 2);
        assert!(cache.loaded(0, 2, "newest", 10, &[0]));
        assert!(cache.plan(&[0], 1).fetch.is_empty());
        // Its two reads started at generations 1 and 11; only the last is
        // left to report.
        assert_eq!(cache.take_refreshed(0..30), vec![(0..100, 11)]);

        // During a first read: stale when it lands, so read again.
        let mut cache = Cache::new(100_000, 100, 1 << 20, 3);
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        cache.started(0, 1);
        cache.invalidate(50..60);
        assert!(cache.plan(&[0], 1).fetch.is_empty(), "not cancelled");
        assert!(cache.loaded(0, 1, "first", 10, &[0]));
        assert_eq!(cache.row(50), RowState::Loaded(&"first", 50));
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        // A first read reports no refresh.
        assert!(cache.take_refreshed(0..30).is_empty());
    }

    #[cfg(feature = "live")]
    #[test]
    fn rereads_leave_a_place_for_a_page_with_nothing_to_show() {
        let mut cache = loaded_cache(3, 3);
        cache.invalidate(0..300);
        // Three visible pages changed: two re-reads, the third waits.
        let plan = cache.plan(&[0, 1, 2], 3);
        assert_eq!(plan.fetch, vec![0, 1]);
        cache.started(0, 10);
        cache.started(1, 11);
        assert_eq!(cache.in_flight(), 2);
        assert!(cache.plan(&[0, 1, 2], 3).fetch.is_empty());
        // Scrolled: page 3 comes into view and starts at once.
        assert_eq!(cache.plan(&[1, 2, 3, 0], 3).fetch, vec![3]);
        cache.started(3, 13);
        assert_eq!(cache.in_flight(), 3, "never past max_in_flight");
        assert!(cache.plan(&[1, 2, 3, 0], 3).fetch.is_empty());
        // One limit even at a single read in flight: one re-read.
        let mut cache = loaded_cache(1, 1);
        cache.invalidate(0..1);
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_missing_visible_page_goes_first_then_rereads_then_prefetch() {
        let mut cache = loaded_cache(3, 3);
        cache.invalidate(0..100);
        cache.invalidate(200..300);
        // Visible 5 (missing) and 0 (stale); prefetch 1, 2 (stale), 6.
        let plan = cache.plan(&[0, 5, 1, 2, 6], 2);
        assert_eq!(
            plan.fetch,
            vec![5, 0],
            "nothing to show first, then the stale visible page"
        );
        cache.started(5, 15);
        cache.started(0, 10);
        // While page 5 loads, no prefetch: page 2's re-read waits too.
        assert!(cache.plan(&[0, 5, 1, 2, 6], 2).fetch.is_empty());
        assert!(cache.loaded(5, 15, "p", 10, &[0, 5, 1, 2, 6]));
        // A stale page doesn't hold prefetch back, and is read in `wanted`'s
        // order with it: page 2 before page 6.
        assert_eq!(cache.plan(&[0, 5, 1, 2, 6], 2).fetch, vec![2, 6]);
        // Visible stale before a prefetch page.
        let mut cache = loaded_cache(2, 3);
        cache.invalidate(100..200);
        assert_eq!(cache.plan(&[1, 0, 2], 1).fetch, vec![1, 2]);
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_failed_reread_keeps_the_old_rows() {
        let mut cache = loaded_cache(1, 3);
        cache.invalidate(0..1);
        cache.plan(&[0], 1);
        cache.started(0, 1);
        cache.failed(0, 1, "network".into());
        assert_eq!(cache.row(0), RowState::Loaded(&"old", 0));
        assert!(cache.has_failed());
        assert!(cache.plan(&[0], 1).fetch.is_empty(), "not hammered");
        assert_eq!(cache.in_flight(), 0);
        // The next invalidation reads it again.
        cache.invalidate(0..1);
        assert!(!cache.has_failed());
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        cache.started(0, 2);
        cache.failed(0, 2, "network".into());
        // And so does `retry_failed`'s forgetting.
        assert!(cache.forget_failed());
        assert!(!cache.forget_failed());
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        assert_eq!(cache.used_bytes(), 10);
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_stale_page_nobody_wants_is_dropped() {
        let mut cache = loaded_cache(3, 3);
        cache.invalidate(0..300);
        // Page 0 is wanted, so it's read again; 1 and 2 aren't: dropped.
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        assert_eq!((cache.loaded_pages(), cache.used_bytes()), (1, 10));
        assert_eq!(cache.row(150), RowState::Pending);
        // A re-read in flight for a page that leaves `wanted` is cancelled,
        // and its page dropped; it drains until it answers.
        cache.started(0, 1);
        let plan = cache.plan(&[9], 1);
        assert_eq!(plan, plan_of(vec![9], vec![1]));
        assert_eq!(
            (cache.loaded_pages(), cache.used_bytes(), cache.draining()),
            (0, 0, 1)
        );
        assert!(!cache.loaded(0, 1, "late", 10, &[9]));
        assert_eq!(cache.draining(), 0);
        // Back to page 0: a first read, placeholders until it lands.
        cache.started(9, 9);
        assert_eq!(cache.plan(&[0], 1), plan_of(vec![0], vec![9]));
        // A page that isn't stale stays cached for later, as without `live`.
        let mut cache = loaded_cache(2, 3);
        cache.plan(&[5], 1);
        assert_eq!(cache.loaded_pages(), 2);
    }

    #[cfg(feature = "live")]
    #[test]
    fn rereads_count_in_flight_and_close_cancels_them() {
        let mut cache = loaded_cache(2, 3);
        cache.invalidate(0..200);
        assert_eq!(cache.plan(&[0, 1], 2).fetch, vec![0, 1]);
        cache.started(0, 10);
        cache.started(1, 11);
        let mut requests: Vec<u32> = cache.requests().collect();
        requests.sort();
        assert_eq!(requests, vec![10, 11]);
        assert_eq!(
            (cache.in_flight(), cache.loaded_pages(), cache.used_bytes()),
            (2, 2, 20)
        );
        // Not evicted while read again, over budget or not.
        let mut cache = Cache::new(100_000, 100, 15, 3);
        cache.started(0, 0);
        cache.loaded(0, 0, "a", 10, &[]);
        cache.invalidate(0..1);
        cache.plan(&[0], 1);
        cache.started(0, 1);
        cache.started(5, 5);
        assert!(cache.loaded(5, 5, "b", 10, &[]));
        assert_eq!(cache.row(0), RowState::Loaded(&"a", 0));
        // A short last page being read again goes with a shrink.
        let mut cache = Cache::new(150, 100, 1 << 20, 3);
        cache.started(1, 1);
        cache.loaded(1, 1, "short", 10, &[]);
        cache.invalidate(100..150);
        cache.plan(&[1], 1);
        cache.started(1, 2);
        assert_eq!(cache.set_rows(120), vec![2]);
        assert_eq!(
            (cache.in_flight(), cache.draining(), cache.used_bytes()),
            (0, 1, 0)
        );
    }

    #[cfg(feature = "follow")]
    #[test]
    fn the_loaded_run_ends_at_a_gap_or_a_grown_pages_read() {
        let mut cache = Cache::new(250, 100, 1 << 20, 3);
        for page in [0, 1, 2] {
            cache.started(page, page as u32);
            assert!(cache.loaded(page, page as u32, "old", 10, &[]));
        }
        assert_eq!(cache.loaded_through(30), 250, "to the end of the rows");
        assert_eq!(cache.loaded_through(250), 250);
        // Grown: page 2 draws only what it was read with.
        cache.set_rows(280);
        assert_eq!(cache.loaded_through(30), 250);
        assert_eq!(cache.loaded_through(260), 260, "not loaded: no run");
        // A gap: page 1 evicted (not wanted, past the budget) or never read.
        let mut gap = Cache::new(300, 100, 1 << 20, 3);
        for page in [0, 2] {
            gap.started(page, page as u32);
            assert!(gap.loaded(page, page as u32, "old", 10, &[]));
        }
        assert_eq!(gap.loaded_through(50), 100);
        assert_eq!(gap.loaded_through(150), 150);
        assert_eq!(gap.loaded_through(210), 300);
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_grown_page_is_kept() {
        // Page 2 holds rows 200..250 of 200..300.
        let mut cache = Cache::new(250, 100, 1 << 20, 3);
        for page in 0..3 {
            cache.started(page, page as u32);
            assert!(cache.loaded(page, page as u32, "old", 10, &[]));
        }
        assert_eq!(cache.set_rows(280), Vec::<u32>::new(), "nothing to cancel");
        // The rows it was read with draw; the new ones are placeholders.
        assert_eq!(cache.row(249), RowState::Loaded(&"old", 49));
        assert_eq!(cache.row(250), RowState::Pending);
        assert_eq!((cache.loaded_pages(), cache.used_bytes()), (3, 30));
        // Read again, as a stale page is; growing during the read cancels
        // nothing and starts nothing.
        assert_eq!(cache.plan(&[2], 1).fetch, vec![2]);
        cache.started(2, 10);
        assert_eq!(cache.set_rows(290), Vec::<u32>::new());
        assert_eq!(cache.plan(&[2], 1), plan_of(vec![], vec![]));
        assert_eq!(cache.row(260), RowState::Pending, "drawn as read meanwhile");
        // It lands with the rows it asked for (200..280), the bytes swapped:
        // still stale for 280..290, so read once more.
        assert!(cache.loaded(2, 10, "new", 12, &[2]));
        assert_eq!(cache.row(279), RowState::Loaded(&"new", 79));
        assert_eq!(cache.row(280), RowState::Pending);
        assert_eq!(cache.used_bytes(), 32);
        // `Refreshed` names the rows it holds, not the page's new rows.
        assert_eq!(cache.take_refreshed(250..290), vec![(200..280, 0)]);
        assert_eq!(cache.plan(&[2], 1).fetch, vec![2]);
        cache.started(2, 11);
        assert!(cache.loaded(2, 11, "newest", 12, &[2]));
        assert_eq!(cache.row(289), RowState::Loaded(&"newest", 89));
        assert!(cache.plan(&[2], 1).fetch.is_empty());
        // Grown past it: the page is whole now, and read again once. Its
        // new rows are a visible page's with nothing to show: no prefetch
        // until they land, as when a visible page is missing.
        assert_eq!(cache.set_rows(450), Vec::<u32>::new());
        assert_eq!(cache.row(290), RowState::Pending);
        assert_eq!(cache.plan(&[2, 3], 1).fetch, vec![2]);
        cache.started(2, 12);
        assert!(cache.plan(&[2, 3], 1).fetch.is_empty());
        assert!(cache.loaded(2, 12, "whole", 12, &[2, 3]));
        assert_eq!(cache.plan(&[2, 3], 1).fetch, vec![3]);
        // Whole pages stay as they are.
        cache.started(3, 13);
        assert!(cache.loaded(3, 13, "short", 12, &[2, 3]));
        assert!(cache.plan(&[2, 3], 1).fetch.is_empty());
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_shrink_clamps_the_page_it_ends_in() {
        // 200 rows (whole pages), page 1 being read again for 100..200.
        let mut cache = Cache::new(150, 100, 1 << 20, 3);
        cache.started(1, 1);
        assert!(cache.loaded(1, 1, "short", 10, &[]));
        cache.set_rows(200);
        assert_eq!(cache.plan(&[1], 1).fetch, vec![1]);
        cache.started(1, 2);
        // Shrunk to 180 and grown back while that read is out: it lands
        // holding rows up to 180 only, and 180..200 are read again.
        assert_eq!(cache.set_rows(180), Vec::<u32>::new());
        assert_eq!(cache.set_rows(200), Vec::<u32>::new());
        assert!(cache.loaded(1, 2, "read", 10, &[1]));
        assert_eq!(cache.row(179), RowState::Loaded(&"read", 79));
        assert_eq!(cache.row(180), RowState::Pending);
        assert_eq!(cache.plan(&[1], 1).fetch, vec![1]);
        // A first read in flight is clamped the same way.
        let mut cache = Cache::new(200, 100, 1 << 20, 3);
        cache.started(1, 1);
        cache.set_rows(180);
        assert!(cache.loaded(1, 1, "first", 10, &[1]));
        cache.set_rows(200);
        assert_eq!(cache.row(180), RowState::Pending);
    }

    #[cfg(all(feature = "live", feature = "custom-cells"))]
    #[test]
    fn a_grown_pages_new_rows_are_never_compared() {
        let mut cache = Cache::new(150, 100, 1 << 20, 3);
        cache.track_changes(true);
        cache.started(1, 1);
        assert!(cache.loaded(1, 1, "short", 10, &[1]));
        // Grown, and the new rows invalidated with one it drew.
        cache.set_rows(180);
        cache.invalidate(140..180);
        cache.plan(&[1], 1);
        cache.started(1, 2);
        let (_, rows) = cache.changes(1, 2).expect("row 140..150 changed");
        assert_eq!(rows.ranges(), std::slice::from_ref(&(140..150)));
        // Only new rows: nothing to compare.
        assert!(cache.loaded(1, 2, "grown", 10, &[1]));
        cache.set_rows(200);
        cache.invalidate(180..200);
        cache.plan(&[1], 1);
        cache.started(1, 3);
        assert_eq!(cache.changes(1, 3), None);
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_page_grown_during_its_first_read_reads_again() {
        let mut cache = Cache::new(150, 100, 1 << 20, 3);
        assert_eq!(cache.plan(&[1], 1).fetch, vec![1]);
        cache.started(1, 1);
        assert_eq!(cache.set_rows(180), Vec::<u32>::new(), "not cancelled");
        assert!(cache.plan(&[1], 1).fetch.is_empty(), "nothing more started");
        // It holds the rows it asked for: 100..150.
        assert!(cache.loaded(1, 1, "first", 10, &[1]));
        assert_eq!(cache.row(149), RowState::Loaded(&"first", 49));
        assert_eq!(cache.row(150), RowState::Pending);
        assert_eq!(cache.plan(&[1], 1).fetch, vec![1]);
        // A first read reports no refresh.
        assert!(cache.take_refreshed(100..180).is_empty());
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_grown_page_shrinks_or_fails_as_without_live() {
        // Grown, then shrunk: forgotten, its re-read cancelled.
        let mut cache = Cache::new(150, 100, 1 << 20, 3);
        cache.started(1, 1);
        assert!(cache.loaded(1, 1, "short", 10, &[]));
        cache.set_rows(180);
        cache.plan(&[1], 1);
        cache.started(1, 2);
        assert_eq!(cache.set_rows(140), vec![2]);
        assert_eq!(cache.row(120), RowState::Pending);
        assert_eq!((cache.used_bytes(), cache.draining()), (0, 1));
        // Shrunk inside a page it keeps (300 rows were whole pages, so
        // nothing is forgotten): grown again, it doesn't draw rows that went.
        let mut cache = Cache::new(300, 100, 1 << 20, 3);
        cache.started(1, 1);
        assert!(cache.loaded(1, 1, "whole", 10, &[]));
        cache.set_rows(150);
        assert_eq!(cache.row(149), RowState::Loaded(&"whole", 49));
        cache.set_rows(200);
        assert_eq!(
            cache.row(150),
            RowState::Pending,
            "row 150 went and came back"
        );
        // A failed short page is forgotten, as without `live`: read anew.
        let mut cache = Cache::new(150, 100, 1 << 20, 3);
        cache.started(1, 1);
        cache.failed(1, 1, "network".into());
        assert_eq!(cache.set_rows(180), Vec::<u32>::new());
        assert_eq!(cache.row(160), RowState::Pending);
        assert_eq!(cache.plan(&[1], 1).fetch, vec![1]);
        // The control drops it, as the base does.
        let mut cache = Cache::new(150, 100, 1 << 20, 3);
        cache.control = Control::DropGrown;
        cache.started(1, 1);
        assert_eq!(cache.set_rows(180), vec![1]);
    }

    #[cfg(feature = "live")]
    #[test]
    fn refreshes_are_reported_only_on_screen() {
        let mut cache = loaded_cache(3, 3);
        cache.invalidate(0..300);
        cache.plan(&[0, 1, 2], 1);
        cache.started(0, 10);
        cache.started(1, 11);
        assert!(cache.loaded(0, 10, "p", 10, &[0, 1, 2]));
        assert!(cache.loaded(1, 11, "p", 10, &[0, 1, 2]));
        // Rows 50..80 show page 0 only: page 1's refresh is dropped.
        assert_eq!(cache.take_refreshed(50..80), vec![(0..100, 1)]);
        assert!(
            cache.take_refreshed(100..130).is_empty(),
            "nor reported later"
        );
        // Invalidating rows nobody has loaded changes nothing.
        let mut cache = Cache::new(1000, 100, 1 << 20, 3);
        cache.invalidate(0..1000);
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        cache.invalidate(5..5);
        assert_eq!(cache.invalidate(5..5), 3, "an empty range still counts");
    }
}

#[cfg(all(test, feature = "copy"))]
mod copy_tests {
    use super::{Direction, PageCache};

    type Cache = PageCache<&'static str, u32>;

    /// A cache over 10 pages of 100 rows, page 0 loaded and visible.
    fn loaded(max_in_flight: usize) -> Cache {
        let mut cache = Cache::new(1000, 100, 1 << 20, max_in_flight);
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
        cache.started(0, 100);
        assert!(cache.loaded(0, 100, "page 0", 10, &[0]));
        cache
    }

    #[test]
    fn a_copy_reads_after_the_visible_pages_and_before_prefetch() {
        let mut cache = loaded(3);
        let wanted = cache.wanted(0..20, Direction::Still, 2);
        assert_eq!(wanted, vec![0, 1, 2]);
        cache.set_copy_wants(vec![3, 4, 5, 6, 7]);
        let plan = cache.plan(&wanted, 1);
        // One fewer than `max_in_flight`, ahead of prefetch, which gets
        // what's left.
        assert_eq!((plan.copy, plan.copy_at), (2, 0));
        assert_eq!(plan.fetch, vec![1]);
    }

    #[test]
    fn prefetch_leaves_a_page_the_copy_reads() {
        let mut cache = loaded(3);
        // Granted pages 1 and 2: prefetch reads neither in the same plan.
        cache.set_copy_wants(vec![1, 2]);
        let plan = cache.plan(&[0, 1, 2], 1);
        assert_eq!((plan.copy, plan.fetch), (2, vec![]));
        // The copy reading page 1 only: prefetch reads page 2.
        cache.copy_started(1, 7);
        cache.set_copy_wants(vec![]);
        let plan = cache.plan(&[0, 1, 2], 1);
        assert_eq!((plan.copy, plan.fetch), (0, vec![2]));
        // A visible page is read whatever the copy reads.
        let mut cache = Cache::new(1000, 100, 1 << 20, 3);
        cache.copy_started(0, 7);
        assert_eq!(cache.plan(&[0], 1).fetch, vec![0]);
    }

    #[test]
    fn no_copy_read_while_a_visible_page_loads() {
        let mut cache = Cache::new(1000, 100, 1 << 20, 3);
        cache.set_copy_wants(vec![3, 4]);
        let plan = cache.plan(&[0, 1], 1);
        assert_eq!((plan.fetch, plan.copy), (vec![0], 0));
        cache.started(0, 100);
        assert_eq!(cache.plan(&[0, 1], 1).copy, 0, "still loading");
        assert!(cache.loaded(0, 100, "page 0", 10, &[0, 1]));
        assert_eq!(cache.plan(&[0, 1], 1).copy, 2);
    }

    #[test]
    fn a_copys_reads_count_in_flight_until_they_answer() {
        let mut cache = loaded(3);
        cache.copy_started(5, 7);
        cache.copy_started(6, 8);
        cache.set_copy_wants(vec![3, 4, 5]);
        let plan = cache.plan(&[0, 1, 2], 1);
        assert_eq!((plan.copy, plan.fetch), (0, vec![1]), "two out, one place");
        // Cancelled, a read drains: still in flight until it answers.
        cache.copy_cancelled(7);
        assert_eq!(cache.draining(), 1);
        cache.started(1, 101);
        assert_eq!(cache.plan(&[0, 1, 2], 1).copy, 0, "max_in_flight reached");
        cache.copy_answered(7);
        assert_eq!(cache.draining(), 0);
        assert_eq!(
            cache.plan(&[0, 1, 2], 1).copy,
            1,
            "the drained read's place"
        );
        cache.copy_answered(8);
        assert_eq!(cache.copy_reads(), 0);
        assert_eq!(cache.plan(&[0, 1, 2], 1).copy, 2);
    }

    #[test]
    fn at_one_in_flight_a_copy_still_reads() {
        let mut cache = loaded(1);
        cache.set_copy_wants(vec![3, 4]);
        let plan = cache.plan(&[0, 1], 1);
        assert_eq!((plan.copy, plan.fetch), (1, vec![]));
        cache.copy_started(5, 7);
        // A page scrolled into view waits behind the copy's one read.
        let plan = cache.plan(&[5], 1);
        assert_eq!((plan.copy, plan.fetch), (0, vec![]));
        cache.copy_answered(7);
        let plan = cache.plan(&[5], 1);
        assert_eq!((plan.copy, plan.fetch), (0, vec![5]));
    }

    #[test]
    fn a_page_holds_the_rows_a_copy_wants() {
        let mut cache = loaded(3);
        assert_eq!(cache.holding(0, 100), Some(&"page 0"));
        assert_eq!(cache.holding(1, 200), None);
        assert!(!cache.loading(1));
        cache.started(1, 101);
        assert!(cache.loading(1), "a copy waits for the cache's read");
        assert_eq!(cache.holding(1, 200), None);
    }

    #[test]
    fn an_answer_frees_a_copys_place_whatever_became_of_it() {
        let mut cache = loaded(3);
        cache.copy_started(5, 7);
        cache.copy_started(6, 8);
        cache.copy_cancelled(7);
        assert_eq!((cache.copy_reads(), cache.draining()), (1, 1));
        // A read the copy no longer wants (it ended without cancelling it,
        // or it was cancelled): either way, answered, its place frees.
        cache.copy_answered(8);
        cache.copy_answered(7);
        assert_eq!((cache.copy_reads(), cache.draining()), (0, 0));
        // An answer twice frees nothing more.
        cache.copy_answered(7);
        assert_eq!((cache.copy_reads(), cache.draining()), (0, 0));
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_copys_reads_and_rereads_share_one_limit() {
        let mut cache = loaded(3);
        cache.invalidate(0..1);
        cache.set_copy_wants(vec![3, 4]);
        let plan = cache.plan(&[0, 1, 2], 1);
        // The visible page's re-read first, then the copy's one place,
        // then prefetch.
        assert_eq!(
            (plan.fetch.as_slice(), plan.copy, plan.copy_at),
            (&[0, 1][..], 1, 1)
        );
    }

    #[cfg(feature = "live")]
    #[test]
    fn a_grown_last_page_doesnt_hold_its_new_rows() {
        let mut cache = Cache::new(50, 100, 1 << 20, 3);
        cache.plan(&[0], 1);
        cache.started(0, 100);
        assert!(cache.loaded(0, 100, "page 0", 10, &[0]));
        cache.set_rows(80);
        assert_eq!(cache.holding(0, 50), Some(&"page 0"));
        assert_eq!(cache.holding(0, 80), None);
    }
}
