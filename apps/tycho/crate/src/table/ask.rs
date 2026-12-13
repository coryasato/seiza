//! A remote file's pages, asked of the ledger (`crate::consent`) before
//! each is read, and held for the visitor's press in the table's place
//! where it asks (`docs/DECISIONS.md`, "Scope", 2026-12-11, "A filtered
//! page past 32 MB asks in the table's place…", 2026-12-12, "The ask in
//! the table's place, decided at its boards…", and "An unfiltered page
//! past 32 MB asks in the table's place…"). Pure: no GPUI, no engine;
//! [`super::Rows`] asks it before each page read and carries out what it
//! answers. What was allowed, and every figure, is the ledger's.
//!
//! - **What a page reads** is known before it's read: a filtered view's
//!   kept rows are counted by row group once an index lands
//!   ([`kept_sql`], [`Kept`]), and since an index holds its rows in the
//!   file's order, a page's places say which row groups hold its rows
//!   ([`Kept::groups_of`]); an unfiltered page's are the footer's
//!   (`Layout::range_groups`). With no footer, or rows it can't place, a
//!   page reads every group: the file's size.
//! - **The ledger decides** (`Consent::request_page`): a page reads where
//!   its groups were allowed or it fetches the line or less; any other is
//!   held under its key's one ask ([`Asking::decide`]) until a press (the
//!   workbench answers the ledger, then [`Asking::resync`]) or the table's
//!   cancel ([`Asking::cancel`]).
//! - **The view's filter changing ends its grants** ([`Asking::follow`]):
//!   by the filter's `WHERE` (the same text for an index built again
//!   after a stop), so a sort and its clear keep them. A sort reads its
//!   copy, held in DuckDB's memory, and asks nothing.

use std::cell::RefCell;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::column;
use seiza_duckdb::view::ROW;

use crate::consent::{Answer, AskId, Figure, Groups, Key, Ledger, Page, Scope};
use crate::fetch::Layout;
use crate::views::ViewId;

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
    /// Cancelled: a page read answers cancelled (the engine's read does,
    /// before it's sent); a row view's read isn't made.
    Cancelled,
    /// Count the view's kept rows by row group with this SQL first, then
    /// decide again ([`Asking::counted`]).
    Count(String),
    /// Another read counts them: wait, then decide again.
    Wait(Slot),
    /// Held for the press: wait, then decide again (a cancel reads
    /// nothing: the engine's read answers cancelled before it's sent).
    Held(Slot),
}

/// What a page read reads of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading<'a> {
    /// A filter's rows, through its index table: their row groups are
    /// counted once ([`kept_sql`]).
    Index(&'a str),
    /// The file's own rows, by number: their row groups are the footer's.
    File,
}

/// The ask, as the frame says it ([`Asking::asked`]): the ledger's, with
/// where it sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The ledger's ask: what a press answers.
    pub id: AskId,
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
    /// The ledger's name for it.
    page: u64,
    rows: Range<u64>,
    slot: Slot,
}

/// A table's page reads of a remote file, asked of the ledger
/// (`crate::consent`), for one view's table. `K` names a page read
/// ([`super::Rows`]'s request).
pub struct Asking<K> {
    ledger: Ledger,
    view: ViewId,
    /// Whether the source is a remote file: none other asks.
    remote: bool,
    /// The remote file's footer; none where it wasn't read: a page then
    /// costs the file's size (`Groups::Every`).
    layout: Option<Rc<Layout>>,
    /// The source's rows: an unfiltered view's.
    rows: u64,
    /// The filter's `WHERE` the view reads under now: a change ends every
    /// grant of the view's filters (`crate::consent::Scope::Filters`).
    filter: Option<String>,
    /// The index the view reads now: a read of another is stale.
    index: Option<String>,
    counting: Counting,
    held: Vec<Held<K>>,
    /// Requests deciding (across their awaits), and those of them the
    /// table cancelled meanwhile.
    deciding: Vec<K>,
    cancelled: Vec<K>,
    /// The ledger's name for the next page held.
    next_page: u64,
}

impl<K: Copy + PartialEq> Asking<K> {
    /// The pages of view `view`'s table, asked of `ledger`: a remote
    /// file's (`remote`) of `rows` rows, its footer `layout` if read, read
    /// under `filter` at first.
    pub fn new(
        ledger: Ledger,
        view: ViewId,
        remote: bool,
        layout: Option<Rc<Layout>>,
        rows: u64,
        filter: Option<&str>,
    ) -> Self {
        Self {
            ledger,
            view,
            remote,
            layout,
            rows,
            filter: filter.map(str::to_owned),
            index: None,
            counting: Counting::None,
            held: Vec::new(),
            deciding: Vec::new(),
            cancelled: Vec::new(),
            next_page: 0,
        }
    }

    /// Whether pages of this table may be held at all.
    pub fn asks(&self) -> bool {
        self.remote
    }

    /// The view's filter is `filter` (its `WHERE`) now, read through index
    /// table `index`: another filter than before ends every grant of the
    /// view's filters, and the pages held under the old one let go.
    pub fn follow(&mut self, filter: Option<&str>, index: Option<&str>) {
        self.index = index.map(str::to_owned);
        if self.filter.as_deref() != filter {
            self.filter = filter.map(str::to_owned);
            self.ledger.borrow_mut().end(Scope::Filters(self.view));
            self.resync();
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

    /// Whether page read `request` of the view's places `rows`, reading
    /// `reading`, reads now: the ledger asked with its row groups. Each
    /// read [`Asking::enter`]s first, decides until it's `Read`, and calls
    /// [`Asking::done`] after. A read cancelled is `Cancelled`; one of an
    /// index the view no longer reads reads at once (what it was asked
    /// of, unheld).
    pub fn decide(&mut self, request: K, reading: Reading<'_>, rows: Range<u64>) -> Decision {
        self.enter(request);
        if let Some(at) = self.cancelled.iter().position(|k| *k == request) {
            self.cancelled.swap_remove(at);
            return Decision::Cancelled;
        }
        if !self.remote {
            return Decision::Read;
        }
        let (groups, view) = match reading {
            Reading::Index(index) => {
                if self.index.as_deref() != Some(index) {
                    return Decision::Read;
                }
                let Some(layout) = self.layout.clone() else {
                    // No footer: no row is placed, a page costs the file.
                    return self.request(request, rows, Groups::Every, Groups::Every);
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
                        // Another index's count, read or reading: the reads
                        // that wait on it decide again (and read, being
                        // stale).
                        let old = std::mem::replace(
                            counting,
                            Counting::Reading(index.to_owned(), Vec::new()),
                        );
                        if let Counting::Reading(_, waiting) = old {
                            for slot in waiting {
                                slot.release();
                            }
                        }
                        return Decision::Count(kept_sql(index, &layout));
                    }
                };
                (
                    Groups::of(kept.groups_of(rows.clone())),
                    Groups::of(kept.all().iter().copied()),
                )
            }
            Reading::File => (self.file_groups(rows.clone()), Groups::Every),
        };
        self.request(request, rows, groups, view)
    }

    /// The row groups holding the file's rows `rows`: every one between
    /// its first row's and its last's; every group of the file where the
    /// footer wasn't read, can't place a row, or ends before them.
    fn file_groups(&self, rows: Range<u64>) -> Groups {
        match self
            .layout
            .as_ref()
            .and_then(|layout| layout.range_groups(rows))
        {
            Some(groups) => Groups::of(groups),
            None => Groups::Every,
        }
    }

    /// Asks the ledger for page read `request` of `groups`, its view's
    /// `view`: read, or held under its key's ask.
    fn request(&mut self, request: K, rows: Range<u64>, groups: Groups, view: Groups) -> Decision {
        self.next_page += 1;
        let page = self.next_page;
        let answer = self.ledger.borrow_mut().request_page(
            self.view,
            self.filter.as_deref(),
            Page { page, groups, view },
        );
        match answer {
            Answer::Granted(_) => Decision::Read,
            Answer::Ask(_) => {
                let slot = Slot::default();
                self.held.push(Held {
                    request,
                    page,
                    rows,
                    slot: slot.clone(),
                });
                Decision::Held(slot)
            }
        }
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
    /// nothing) and leaves the ledger's ask, one deciding is read as
    /// cancelled when it decides next. Whether a held page went (the ask
    /// changed).
    pub fn cancel(&mut self, request: K) -> bool {
        if let Some(at) = self.held.iter().position(|held| held.request == request) {
            let held = self.held.remove(at);
            self.ledger
                .borrow_mut()
                .withdraw_page(self.view, self.filter.as_deref(), held.page);
            if !self.deciding.contains(&request) {
                self.deciding.push(request);
            }
            self.cancelled.push(request);
            held.slot.release();
            return true;
        }
        if self.deciding.contains(&request) && !self.cancelled.contains(&request) {
            self.cancelled.push(request);
        }
        false
    }

    /// The ledger changed (a press answered, a scope ended): each held
    /// page its key's ask no longer holds decides again. Whether any did.
    pub fn resync(&mut self) -> bool {
        let key = self.key();
        let ledger = self.ledger.borrow();
        let holding: Vec<u64> = ledger
            .ask_of(&key)
            .map(|ask| ask.pages().collect())
            .unwrap_or_default();
        drop(ledger);
        let (staying, going): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|held| holding.contains(&held.page));
        self.held = staying;
        let changed = !going.is_empty();
        for held in going {
            held.slot.release();
        }
        changed
    }

    /// The ledger's key of this view's pages now.
    pub fn key(&self) -> Key {
        Key::Pages {
            view: self.view,
            filter: self.filter.clone(),
        }
    }

    /// The ask while a page is held: none otherwise.
    pub fn asked(&self) -> Option<Asked> {
        let ledger = self.ledger.borrow();
        let key = self.key();
        let ask = ledger.ask_of(&key)?;
        let Figure::Pages {
            screen,
            rest,
            again,
        } = ask.figure
        else {
            return None;
        };
        let pages: Vec<u64> = ask.pages().collect();
        let first_row = self
            .held
            .iter()
            .filter(|held| pages.contains(&held.page))
            .map(|held| held.rows.start)
            .min()?;
        let allowed = ledger.allowed(&key);
        let not_allowed = |group: usize| match allowed {
            Some((every, groups)) => !every && !groups.contains(&group),
            None => true,
        };
        let rest_rows = match (&self.counting, self.index.is_some()) {
            (Counting::Read(_, kept), true) => kept
                .all()
                .iter()
                .enumerate()
                .filter(|(_, group)| !again || not_allowed(**group))
                .map(|(at, _)| kept.rows_at(at))
                .sum(),
            (_, false) => match &self.layout {
                Some(layout) if again => {
                    let firsts = layout.firsts();
                    (0..firsts.len())
                        .filter(|&group| not_allowed(group))
                        .map(|group| {
                            let end = firsts.get(group + 1).copied().unwrap_or(self.rows);
                            end.min(self.rows).saturating_sub(firsts[group])
                        })
                        .sum()
                }
                _ => self.rows,
            },
            _ => 0,
        };
        Some(Asked {
            id: ask.id,
            again,
            screen,
            rest,
            rest_rows,
            first_row,
        })
    }
}

#[cfg(test)]
mod tests;
