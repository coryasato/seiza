//! A filtered view's pages on a remote file, held for the visitor's press
//! where a page would fetch past the line (`docs/DECISIONS.md`, "Scope",
//! 2026-12-11, "A filtered page past 32 MB asks in the table's place…",
//! and 2026-12-12, "The ask in the table's place, decided at its boards…").
//! Pure: no GPUI, no engine; [`super::Rows`] asks it before each page read
//! and carries out what it answers.
//!
//! - **What a page fetches** is known before it's read: the view's kept
//!   rows are counted by row group once an index lands ([`kept_sql`],
//!   [`Kept`]), and since an index holds its rows in the file's order, a
//!   page's places say which row groups hold its rows
//!   ([`Kept::groups_of`]); `crate::fetch`'s one function costs them
//!   ([`Layout::groups`]). The view's figure is every group that holds any
//!   of its rows.
//! - **A page reads unasked** where every group it reads was allowed or
//!   read already, or where it fetches [`crate::remote::ASK_ABOVE`] or
//!   less (its groups are read then, and count as allowed). Any other is
//!   held ([`Asking::decide`]) until a press allows it or the table
//!   cancels it.
//! - **The allowance is the row groups allowed,** not an amount drawn
//!   down: "This screen" allows the held pages' groups, "Scroll freely"
//!   every group of the view ([`Allow`]). So a page read again (evicted, a
//!   parked view's shown again, a recovery's rebuild, a retry under a new
//!   name) asks nothing once allowed, and a page past what was allowed
//!   asks again.
//! - **It's kept while the view's filters stand,** by the filter's `WHERE`
//!   (the same text for an index built again after a stop): any other,
//!   none included, ends it ([`Asking::follow`]). A sort reads its copy,
//!   held in DuckDB's memory, and asks nothing; its clear reads the file
//!   again under the same allowance.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::column;
use seiza_duckdb::view::ROW;

use crate::fetch::Layout;
use crate::remote::ASK_ABOVE;

/// The kept rows of index table `index` (a filter's, its row numbers in
/// [`ROW`]) by the row group of `layout` that holds them: a row group's
/// place and its rows kept, in order, groups that keep none left out.
pub fn kept_sql(index: &str, layout: &Layout) -> String {
    let group = match layout.uniform_rows() {
        Some(rows) => format!("{ROW} // {rows}"),
        None => {
            // A row's group is the last whose first row is at or before it.
            let firsts: Vec<String> = layout
                .firsts()
                .iter()
                .enumerate()
                .map(|(at, first)| format!("({at}, {first})"))
                .collect();
            return format!(
                "SELECT b.g AS g, count(*) AS n FROM {index} AS i \
                 ASOF JOIN (VALUES {}) AS b(g, first) ON i.{ROW} >= b.first \
                 GROUP BY b.g ORDER BY b.g",
                firsts.join(", ")
            );
        }
    };
    format!("SELECT {group} AS g, count(*) AS n FROM {index} GROUP BY g ORDER BY g")
}

/// A view's kept rows by row group ([`kept_sql`]'s answer).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kept {
    /// Each row group holding any, by place, ascending.
    groups: Vec<usize>,
    /// The kept rows through each of them.
    through: Vec<u64>,
}

impl Kept {
    /// The kept rows of the group at `at` in [`Kept::all`].
    fn rows_at(&self, at: usize) -> u64 {
        self.through[at] - at.checked_sub(1).map_or(0, |before| self.through[before])
    }
}

impl Kept {
    /// [`kept_sql`]'s answer.
    pub fn read(result: &QueryResult) -> Result<Self, String> {
        let (g, n) = (column(result, "g")?, column(result, "n")?);
        let number = |row: usize, at: usize| match result.value(row, at) {
            Some(Value::Int(n)) => u64::try_from(n).ok(),
            Some(Value::UInt(n)) => Some(n),
            _ => None,
        };
        let counts = (0..result.num_rows())
            .map(|row| match (number(row, g), number(row, n)) {
                (Some(g), Some(n)) => Ok((usize::try_from(g).unwrap_or(usize::MAX), n)),
                _ => Err("a row group's count with no number".to_owned()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::of(&counts))
    }

    /// From each row group's place and its kept rows, ascending.
    pub fn of(counts: &[(usize, u64)]) -> Self {
        let mut through = 0;
        let (mut groups, mut ends) = (Vec::new(), Vec::new());
        for &(group, rows) in counts.iter().filter(|(_, rows)| *rows > 0) {
            through += rows;
            groups.push(group);
            ends.push(through);
        }
        Self {
            groups,
            through: ends,
        }
    }

    /// The row groups holding the view's rows at places `rows`, ascending.
    pub fn groups_of(&self, rows: Range<u64>) -> Vec<usize> {
        if rows.is_empty() {
            return Vec::new();
        }
        let first = self.through.partition_point(|&end| end <= rows.start);
        let last = self.through.partition_point(|&end| end < rows.end);
        let last = last.min(self.groups.len().saturating_sub(1));
        self.groups.get(first..=last).unwrap_or_default().to_vec()
    }

    /// Every row group holding any of the view's rows.
    pub fn all(&self) -> &[usize] {
        &self.groups
    }
}

/// What a page read waits on: released once, by a press, its counts in,
/// or the table's cancel. Every clone is the same.
#[derive(Clone, Default)]
pub struct Slot(Rc<RefCell<SlotState>>);

#[derive(Default)]
struct SlotState {
    released: bool,
    waker: Option<Waker>,
}

impl Slot {
    fn release(&self) {
        let waker = {
            let mut state = self.0.borrow_mut();
            state.released = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub fn released(&self) -> bool {
        self.0.borrow().released
    }

    /// Resolves once released.
    pub fn wait(&self) -> SlotWait {
        SlotWait(self.clone())
    }
}

pub struct SlotWait(Slot);

impl Future for SlotWait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut state = self.0.0.borrow_mut();
        if state.released {
            Poll::Ready(())
        } else {
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

/// What a page read does next ([`Asking::decide`]).
pub enum Decision {
    /// Read it.
    Read,
    /// Count the view's kept rows by row group with this SQL first, then
    /// decide again ([`Asking::counted`]).
    Count(String),
    /// Another read counts them: wait, then decide again.
    Wait(Slot),
    /// Held for the press: wait, then read (a cancel reads nothing: the
    /// engine's read answers cancelled before it's sent).
    Held(Slot),
}

/// A press in the ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allow {
    /// "This screen": the held pages' row groups.
    Screen,
    /// "Scroll freely": every row group of the view.
    View,
}

/// The ask, as the frame says it ([`Asking::asked`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// Asked past an allowance (URL 19's words), not the first time.
    pub again: bool,
    /// What the held pages fetch.
    pub screen: u64,
    /// What the view's rows not yet allowed fetch: all of them the first
    /// time.
    pub rest: u64,
    /// The view's rows in those groups: all of them the first time.
    pub rest_rows: u64,
    /// The first held row, by its place in the view.
    pub first_row: u64,
}

enum Counting {
    /// Of no index yet.
    None,
    /// Being read for `index`; these wait for it.
    Reading(String, Vec<Slot>),
    Read(String, Kept),
    /// Its read failed: pages of `index` read unasked, as before the ask.
    Failed(String),
}

struct Held<K> {
    request: K,
    rows: Range<u64>,
    groups: Vec<usize>,
    slot: Slot,
}

/// A table's pages held for the press, and what was allowed, for one
/// view's table. `K` names a page read ([`super::Rows`]'s request).
pub struct Asking<K> {
    /// The remote file's footer; none for any other source: nothing asks.
    layout: Option<Rc<Layout>>,
    /// The filter's `WHERE` the allowance is of.
    filter: Option<String>,
    /// The index the view reads now: a read of another is stale.
    index: Option<String>,
    allowed: BTreeSet<usize>,
    /// A press was made under this filter: asked again.
    pressed: bool,
    counting: Counting,
    held: Vec<Held<K>>,
    /// Requests deciding (across their awaits), and those of them the
    /// table cancelled meanwhile.
    deciding: Vec<K>,
    cancelled: Vec<K>,
}

impl<K: Copy + PartialEq> Asking<K> {
    pub fn new(layout: Option<Rc<Layout>>) -> Self {
        Self {
            layout,
            filter: None,
            index: None,
            allowed: BTreeSet::new(),
            pressed: false,
            counting: Counting::None,
            held: Vec::new(),
            deciding: Vec::new(),
            cancelled: Vec::new(),
        }
    }

    /// Whether pages of this table may be held at all.
    pub fn asks(&self) -> bool {
        self.layout.is_some()
    }

    /// The view's filter is `filter` (its `WHERE`) now, read through index
    /// table `index`: another filter than the allowance's ends it.
    pub fn follow(&mut self, filter: Option<&str>, index: Option<&str>) {
        self.index = index.map(str::to_owned);
        if self.filter.as_deref() != filter {
            self.filter = filter.map(str::to_owned);
            self.allowed.clear();
            self.pressed = false;
        }
    }

    /// Page read `request` is asked for: a cancel from now on is heard,
    /// even one before it first decides. Called as the read is made, in
    /// the same turn.
    pub fn enter(&mut self, request: K) {
        if !self.deciding.contains(&request) {
            self.deciding.push(request);
        }
    }

    /// Whether page read `request` of the view's places `rows`, its index
    /// table `index`, reads now. Each read [`Asking::enter`]s first,
    /// decides until it's `Read` or `Held`, and calls [`Asking::done`]
    /// after. A read cancelled, or of an index the view no longer reads,
    /// reads at once (its engine read answers cancelled, or reads what it
    /// was asked of, unheld).
    pub fn decide(&mut self, request: K, index: &str, rows: Range<u64>) -> Decision {
        self.enter(request);
        if let Some(at) = self.cancelled.iter().position(|k| *k == request) {
            self.cancelled.swap_remove(at);
            return Decision::Read;
        }
        if self.index.as_deref() != Some(index) {
            return Decision::Read;
        }
        let Some(layout) = self.layout.clone() else {
            return Decision::Read;
        };
        let kept = match &mut self.counting {
            Counting::Read(of, kept) if of == index => kept,
            Counting::Failed(of) if of == index => return Decision::Read,
            Counting::Reading(of, waiting) if of == index => {
                let slot = Slot::default();
                waiting.push(slot.clone());
                return Decision::Wait(slot);
            }
            counting => {
                // Another index's count, read or reading: the reads that
                // wait on it decide again (and read, being stale).
                let old =
                    std::mem::replace(counting, Counting::Reading(index.to_owned(), Vec::new()));
                if let Counting::Reading(_, waiting) = old {
                    for slot in waiting {
                        slot.release();
                    }
                }
                return Decision::Count(kept_sql(index, &layout));
            }
        };
        let groups = kept.groups_of(rows.clone());
        if groups.iter().all(|group| self.allowed.contains(group)) {
            return Decision::Read;
        }
        if layout.groups(&groups) <= ASK_ABOVE {
            self.allowed.extend(groups);
            return Decision::Read;
        }
        let slot = Slot::default();
        self.held.push(Held {
            request,
            rows,
            groups,
            slot: slot.clone(),
        });
        Decision::Held(slot)
    }

    /// Request `request` decided: forgotten here.
    pub fn done(&mut self, request: K) {
        self.deciding.retain(|k| *k != request);
        self.cancelled.retain(|k| *k != request);
    }

    /// The kept rows of index `index`, read (none: the read failed); the
    /// reads waiting on them decide again.
    pub fn counted(&mut self, index: &str, kept: Option<Kept>) {
        let waiting = match &mut self.counting {
            Counting::Reading(of, waiting) if of == index => std::mem::take(waiting),
            // Another index's since: this one's answer is nobody's.
            _ => return,
        };
        self.counting = match kept {
            Some(kept) => Counting::Read(index.to_owned(), kept),
            None => Counting::Failed(index.to_owned()),
        };
        for slot in waiting {
            slot.release();
        }
    }

    /// The table cancelled `request`: a held page lets go (and reads
    /// nothing), one deciding is read as cancelled when it decides next.
    /// Whether a held page went (the ask changed).
    pub fn cancel(&mut self, request: K) -> bool {
        if let Some(at) = self.held.iter().position(|held| held.request == request) {
            self.held.remove(at).slot.release();
            return true;
        }
        if self.deciding.contains(&request) && !self.cancelled.contains(&request) {
            self.cancelled.push(request);
        }
        false
    }

    /// A press: what it allows is allowed from now on while the filter
    /// stands, and every held page whose groups it covers reads. Whether
    /// anything changed.
    pub fn allow(&mut self, allow: Allow) -> bool {
        if self.held.is_empty() {
            return false;
        }
        match allow {
            Allow::Screen => {
                let groups: Vec<usize> = self
                    .held
                    .iter()
                    .flat_map(|held| held.groups.iter().copied())
                    .collect();
                self.allowed.extend(groups);
            }
            Allow::View => {
                if let Counting::Read(_, kept) = &self.counting {
                    self.allowed.extend(kept.all().iter().copied());
                }
            }
        }
        self.pressed = true;
        let allowed = &self.allowed;
        let (going, staying): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|held| held.groups.iter().all(|group| allowed.contains(group)));
        self.held = staying;
        for held in going {
            held.slot.release();
        }
        true
    }

    /// The ask while a page is held: none otherwise.
    pub fn asked(&self) -> Option<Asked> {
        let layout = self.layout.as_ref()?;
        let first_row = self.held.iter().map(|held| held.rows.start).min()?;
        let held: BTreeSet<usize> = self
            .held
            .iter()
            .flat_map(|held| held.groups.iter().copied())
            .collect();
        let screen = layout.groups(&held.into_iter().collect::<Vec<_>>());
        let (mut rest, mut rest_rows) = (Vec::new(), 0);
        if let Counting::Read(_, kept) = &self.counting {
            for (at, &group) in kept.all().iter().enumerate() {
                if !self.pressed || !self.allowed.contains(&group) {
                    rest.push(group);
                    rest_rows += kept.rows_at(at);
                }
            }
        }
        Some(Asked {
            again: self.pressed,
            screen,
            rest: layout.groups(&rest).max(screen),
            rest_rows,
            first_row,
        })
    }
}

#[cfg(test)]
mod tests;
