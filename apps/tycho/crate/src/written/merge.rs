//! Two tabs on one file: one set of kept views, merged (`docs/DECISIONS.md`,
//! "Scope", 2026-12-19, "Two tabs on one file are one set of views,
//! merged…" and "The kept list as built…").
//!
//! An entry is one key, so a tab can only write its file's whole entry.
//! **Every write is the stored entry read, this tab's own changes merged
//! into it, and the whole written back** ([`merge`], a pure function of
//! the stored entry, the tab, and the time), and a write heard from
//! another tab is the same merge, which then has nothing to write.
//!
//! - **Views are matched by their kept ids,** never their names or the
//!   tab's own numbers.
//! - **A view changed in both: the later change is kept,** by its time,
//!   the tab's id breaking a tie ([`Stamp`]). A tab merges in only what
//!   it changed, so a copy it merely holds never replaces a newer one.
//!   A change made here is always later than what this tab last saw of
//!   the view ([`Tab::changed`]), whatever the clock says.
//! - **A close is a tombstone,** set against a view by their times: the
//!   later wins, and at one time the view stays.
//! - **Order and the view in front are the tab's own.** What is stored of
//!   them is the last writer's, and a tab that changed neither writes
//!   nothing for them, so two tabs never write back and forth.
//! - **What a tab does with each difference is a closed list** ([`Does`]):
//!   a view new to it joins at its list's end, parked; a parked view takes
//!   another tab's change or close at once; the view shown keeps what it
//!   shows and holds the change until it is left or taken ([`Tab::leave`]),
//!   and edited meanwhile, the tab's own is the later change; the switch
//!   goes off, or on, with the file's entry.
//! - **`undo` never goes back past another tab's change** that this tab
//!   took: that version is the view's start here ([`Tab::undo`]).
//! - **A stale write heals** (`localStorage` has no lock across tabs, so
//!   a tab can merge with a copy of storage a few milliseconds old and
//!   write over a newer entry): a tab never takes a version older than
//!   one it has seen stored, and writes what it saw back instead; a view
//!   it has seen stored that is gone with no tombstone is written back,
//!   since a tab that hears every write hears a close's tombstone; and a
//!   view brought back over a tombstone it has stored or seen ([`Tab`]'s
//!   `gone`) is closed again.
//! - **Only a press turns the switch on in another tab:** turning it on
//!   stamps the entry as kept since then (its `opened`), and a tab whose
//!   visitor turned it off takes an entry kept since before that off as a
//!   stale write, and removes it again ([`Does::Remove`]) rather than
//!   turning on.
//!
//! [`Tab`] is this tab's side of it, held by the workbench: what it has
//! seen stored of each view, what it changed since, and what it holds for
//! the view shown. The order of the calls: [`merge`], then [`Tab::take`]
//! with the same entry and what it answered, then, once the page stored the entry,
//! [`Tab::wrote`]. A write that failed calls nothing, and the next merge
//! offers the same changes again.

use super::entry::{ALL_ROWS_ID, ENTRY_VERSION, Entry, Tombstone, bound};
use super::{AT_MOST, Written};
use crate::view::SourceKind;

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;

/// What `undo` says in a view whose start here is another tab's change.
pub const UNDO_THERE: &str = "This view was changed in another tab; undo it there.";

/// A version of a kept view: when it changed, then the tab that changed
/// it. The later is the greater.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub at: u64,
    pub by: Option<String>,
}

impl Stamp {
    pub fn of(view: &Written) -> Self {
        Self {
            at: view.at.unwrap_or_default(),
            by: view.by.clone(),
        }
    }
}

/// The time of something done at `now` to a view last changed at `own`
/// and last seen stored at `seen`: later than both, whatever the clock
/// reads, and never past [`AT_MOST`], which the reader refuses. (At that
/// end itself, which only storage written by hand reaches, a change keeps
/// the time and the tabs' ids settle it.)
fn after(now: u64, own: u64, seen: u64) -> u64 {
    now.max(own.saturating_add(1))
        .max(seen.saturating_add(1))
        .min(AT_MOST)
}

fn id_of(view: &Written) -> &str {
    view.id.as_deref().unwrap_or_default()
}

/// Whether two written views say the same, whenever and by whichever tab.
pub fn same(a: &Written, b: &Written) -> bool {
    let bare = |view: &Written| Written {
        at: None,
        by: None,
        ..view.clone()
    };
    bare(a) == bare(b)
}

/// What this tab last saw stored of a view.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    /// Nothing: made here and not stored yet, or the file isn't kept.
    Never,
    Version(Stamp),
    /// Closed in another tab, at this time.
    Closed(u64),
}

impl Seen {
    fn at(&self) -> u64 {
        match self {
            Self::Never => 0,
            Self::Version(stamp) => stamp.at,
            Self::Closed(at) => *at,
        }
    }
}

/// What a tab holds for the view it shows: another tab's change, not
/// taken yet.
#[derive(Debug, Clone, PartialEq)]
pub enum Held {
    /// Another tab's version of it.
    Changed(Box<Written>),
    /// Another tab closed it, at this time (0 where its tombstone is
    /// gone).
    Closed { at: u64 },
}

/// What a tab does with a difference between what is stored and what it
/// has.
#[derive(Debug, Clone, PartialEq)]
pub enum Does {
    /// A view new to this tab: at its list's end, parked, checked against
    /// this tab's file as a kept view is ([`Tab::unopened`] if it doesn't
    /// fit).
    Add(Box<Written>),
    /// A parked view takes another tab's change.
    Change(Box<Written>),
    /// The view shown keeps what it shows; the change is held, and said.
    Hold { id: String, held: Held },
    /// A parked view closed in another tab closes here.
    Close(String),
    /// The file's entry is gone: the switch goes off here too, the open
    /// views lasting the session.
    SwitchOff,
    /// The file's entry is there and this tab wasn't keeping: the switch
    /// is the file's, so it is on here too.
    SwitchOn,
    /// The file's entry is there, kept since before this tab's visitor
    /// turned the switch off: a stale write, removed again (the other tab
    /// then hears the off).
    Remove,
}

/// What a merge answers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Merged {
    /// The entry to store, if this tab has anything storage doesn't.
    pub entry: Option<Entry>,
    pub does: Vec<Does>,
}

/// Where `undo` stands in a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Undo {
    /// A step of this tab's to go back over.
    Step,
    /// The view's start here, made or brought back by this tab.
    Start,
    /// The view's start here is another tab's change ([`UNDO_THERE`]).
    Foreign,
}

/// One of this tab's kept views.
#[derive(Debug, Clone, PartialEq)]
struct Mine {
    written: Written,
    seen: Seen,
    /// Changed here since `seen`.
    changed: bool,
    /// While something is held, `seen` is what is held.
    held: Option<Held>,
    /// This tab's own changes since the view's start here.
    steps: u32,
    /// The start here is another tab's version.
    foreign: bool,
}

impl Mine {
    fn id(&self) -> &str {
        id_of(&self.written)
    }

    /// Whether the tab has something of it storage doesn't.
    fn own(&self) -> bool {
        self.changed || self.seen == Seen::Never
    }

    fn taken(written: Written) -> Self {
        Self {
            seen: Seen::Version(Stamp::of(&written)),
            written,
            changed: false,
            held: None,
            steps: 0,
            foreign: true,
        }
    }
}

/// This tab's side of a file's kept views.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    id: String,
    kind: SourceKind,
    name: String,
    opened: u64,
    /// The file's switch is on.
    keeping: bool,
    /// This tab has seen the file's entry stored.
    stored: bool,
    /// The open views, All rows first, in the list's order.
    views: Vec<Mine>,
    /// The view shown, by its kept id.
    front: String,
    /// The order or the view in front changed here since the last write.
    moved: bool,
    /// Closes made here and not stored yet.
    closed: Vec<Tombstone>,
    /// Stored views this tab knows and doesn't have open: its file didn't
    /// fit them, or its list was full.
    unopened: Vec<(String, Stamp)>,
    /// The tombstones this tab has stored or seen stored, within their
    /// bound: a stale write that brings one's view back is closed again.
    gone: Vec<Tombstone>,
    /// When this tab's visitor turned the switch off: an entry kept since
    /// before it is a stale write, removed again.
    off_at: Option<u64>,
}

impl Tab {
    /// A tab that opened a file with nothing kept: `all_rows` as Tycho
    /// opened it, which is no change of the visitor's (its time is 0, so
    /// any tab's change to All rows is later).
    pub fn new(id: &str, kind: SourceKind, name: &str, all_rows: Written, now: u64) -> Self {
        Self {
            id: id.to_owned(),
            kind,
            name: name.to_owned(),
            opened: now.min(AT_MOST),
            keeping: false,
            stored: false,
            views: vec![Mine {
                written: Written {
                    id: Some(ALL_ROWS_ID.to_owned()),
                    at: Some(0),
                    by: None,
                    ..all_rows
                },
                seen: Seen::Never,
                changed: false,
                held: None,
                steps: 0,
                foreign: false,
            }],
            front: ALL_ROWS_ID.to_owned(),
            moved: false,
            closed: Vec::new(),
            unopened: Vec::new(),
            gone: Vec::new(),
            off_at: None,
        }
    }

    /// A tab that opened a kept file: its views as `entry` holds them, the
    /// one in front in front, each view's start here its own (`undo` at a
    /// view brought back does nothing, and never says another tab). The
    /// open is this tab's change, so its first merge writes when.
    pub fn back(id: &str, entry: &Entry, now: u64) -> Self {
        let views: Vec<Mine> = entry
            .views
            .iter()
            .map(|view| Mine {
                foreign: false,
                ..Mine::taken(view.clone())
            })
            .collect();
        Self {
            id: id.to_owned(),
            kind: entry.kind,
            name: entry.name.clone(),
            opened: after(now, entry.opened, 0),
            keeping: true,
            stored: true,
            front: entry.in_front().map_or(ALL_ROWS_ID, id_of).to_owned(),
            views,
            moved: false,
            closed: Vec::new(),
            unopened: Vec::new(),
            gone: entry.closed.clone(),
            off_at: None,
        }
    }

    /// Whether the file's switch is on in this tab.
    pub fn keeping(&self) -> bool {
        self.keeping
    }

    /// The open views' kept ids, in the list's order.
    pub fn ids(&self) -> Vec<&str> {
        self.views.iter().map(Mine::id).collect()
    }

    /// The view shown, by its kept id.
    pub fn front(&self) -> &str {
        &self.front
    }

    /// The open view kept under `id`, as this tab has it.
    pub fn view(&self, id: &str) -> Option<&Written> {
        self.mine(id).map(|mine| &mine.written)
    }

    /// What is held for the view under `id`.
    pub fn held(&self, id: &str) -> Option<&Held> {
        self.mine(id).and_then(|mine| mine.held.as_ref())
    }

    fn mine(&self, id: &str) -> Option<&Mine> {
        self.views.iter().find(|mine| mine.id() == id)
    }

    fn mine_mut(&mut self, id: &str) -> Option<&mut Mine> {
        self.views.iter_mut().find(|mine| mine.id() == id)
    }

    /// The switch turned on here at `now`: every open view is this tab's
    /// to write, and the entry is kept since now, which another tab whose
    /// visitor turned it off earlier takes as a press, not a stale write.
    pub fn on(&mut self, now: u64) {
        self.keeping = true;
        self.stored = false;
        self.opened = self.opened.max(now.min(AT_MOST));
    }

    /// The switch turned off here by the visitor at `now` ([`Tab::off`]):
    /// an entry kept since before it, heard later, is a stale write.
    pub fn turned_off(&mut self, now: u64) {
        self.off();
        self.off_at = Some(now);
    }

    /// The switch turned off, here or in another tab: nothing is this
    /// file's in storage any more, and the open views last the session.
    pub fn off(&mut self) {
        self.keeping = false;
        self.stored = false;
        self.moved = false;
        self.closed.clear();
        self.unopened.clear();
        self.gone.clear();
        // A view another tab closed and this one still showed is closed
        // nowhere now: it is a view of this tab's like the others.
        for mine in &mut self.views {
            mine.seen = Seen::Never;
            mine.held = None;
        }
    }

    /// A view made here, under the kept id `written` has, at the list's
    /// end ([`Tab::arrange`] places it).
    pub fn made(&mut self, written: Written, now: u64) {
        self.views.push(Mine {
            written: Written {
                at: Some(after(now, 0, 0)),
                by: Some(self.id.clone()),
                ..written
            },
            seen: Seen::Never,
            changed: true,
            held: None,
            steps: 0,
            foreign: false,
        });
    }

    /// The view under `written`'s id as it is now: whether it says
    /// anything new. A change is later than what this tab last saw of the
    /// view, so it is the one stored; what was held for the view is let
    /// go, this tab's being the later change.
    pub fn changed(&mut self, written: Written, now: u64) -> bool {
        self.change(written, now, true)
    }

    /// [`Tab::changed`], by `undo`: a step of this tab's taken back
    /// ([`Tab::undo`] says whether there is one).
    pub fn undone(&mut self, written: Written, now: u64) -> bool {
        self.change(written, now, false)
    }

    fn change(&mut self, written: Written, now: u64, forward: bool) -> bool {
        let by = self.id.clone();
        let Some(mine) = self.mine_mut(id_of(&written)) else {
            return false;
        };
        if same(&mine.written, &written) {
            return false;
        }
        let at = after(now, mine.written.at.unwrap_or_default(), mine.seen.at());
        mine.written = Written {
            at: Some(at),
            by: Some(by),
            ..written
        };
        mine.changed = true;
        mine.held = None;
        mine.steps = if forward {
            mine.steps.saturating_add(1)
        } else {
            mine.steps.saturating_sub(1)
        };
        true
    }

    /// Where `undo` stands in the view under `id`.
    pub fn undo(&self, id: &str) -> Undo {
        match self.mine(id) {
            Some(mine) if mine.steps > 0 => Undo::Step,
            Some(mine) if mine.foreign => Undo::Foreign,
            _ => Undo::Start,
        }
    }

    /// The view under `id` closed here. One storage has seen leaves a
    /// tombstone, later than what this tab saw of it.
    pub fn closed(&mut self, id: &str, now: u64) {
        let Some(at) = self.views.iter().position(|mine| mine.id() == id) else {
            return;
        };
        if id == ALL_ROWS_ID {
            return;
        }
        let mine = self.views.remove(at);
        if self.keeping && !matches!(mine.seen, Seen::Never | Seen::Closed(_)) {
            self.closed.push(Tombstone {
                id: id.to_owned(),
                at: after(now, mine.written.at.unwrap_or_default(), mine.seen.at()),
            });
        }
        if self.front == id {
            self.front = ALL_ROWS_ID.to_owned();
            self.moved = true;
        }
    }

    /// The list's order and the view shown, as the workbench has them
    /// now: the open views' kept ids, and the shown one's. Called after
    /// anything that makes, closes, moves, or shows a view.
    pub fn arrange(&mut self, order: &[&str], front: &str) {
        let before = (self.ids().join("\n"), self.front.clone());
        let place = |id: &str| order.iter().position(|at| *at == id).unwrap_or(usize::MAX);
        self.views.sort_by_key(|mine| place(mine.id()));
        if self.mine(front).is_some() {
            front.clone_into(&mut self.front);
        }
        if before != (self.ids().join("\n"), self.front.clone()) {
            self.moved = true;
        }
    }

    /// The view under `id`, which [`Does::Add`] or [`Tab::back`] gave,
    /// isn't open here: this tab's file doesn't fit it, its list is full,
    /// or its first rows couldn't be had. It stays kept as it is, and isn't
    /// offered again until it changes. Whether it was the tab's to leave:
    /// one another tab closed isn't kept, nor said to be.
    pub fn unopened(&mut self, id: &str) -> bool {
        let Some(at) = self.views.iter().position(|mine| mine.id() == id) else {
            return false;
        };
        if id == ALL_ROWS_ID {
            return false;
        }
        let mine = self.views.remove(at);
        self.unopened
            .push((id.to_owned(), Stamp::of(&mine.written)));
        if self.front == id {
            self.front = ALL_ROWS_ID.to_owned();
        }
        true
    }

    /// A view that isn't open here forgotten ("Forget it"): a close.
    pub fn forgot(&mut self, id: &str, now: u64) {
        let Some(at) = self.unopened.iter().position(|(known, _)| known == id) else {
            return;
        };
        let (id, stamp) = self.unopened.remove(at);
        self.closed.push(Tombstone {
            id,
            at: after(now, stamp.at, 0),
        });
    }

    /// The view under `id` is left, or "Show that version" pressed: what
    /// was held for it, which the workbench now does. A change is the
    /// view's new start here; a close takes it out of the tab.
    pub fn leave(&mut self, id: &str) -> Option<Held> {
        let held = self.mine_mut(id)?.held.take()?;
        match &held {
            Held::Changed(written) => {
                let mine = self.mine_mut(id)?;
                mine.written = (**written).clone();
                mine.changed = false;
                mine.steps = 0;
                mine.foreign = true;
            }
            Held::Closed { .. } => {
                self.views.retain(|mine| mine.id() != id);
                if self.front == id {
                    self.front = ALL_ROWS_ID.to_owned();
                }
            }
        }
        Some(held)
    }

    /// What a merge of `stored` answered, taken: each difference recorded
    /// as the workbench carries it out, and every view storage has as this
    /// tab has it marked as seen. With nothing to write, what was pending
    /// here is settled too.
    pub fn take(&mut self, stored: Option<&Entry>, merged: &Merged) {
        for does in &merged.does {
            match does {
                Does::Add(written) => {
                    let id = id_of(written).to_owned();
                    self.closed.retain(|tombstone| tombstone.id != id);
                    self.unopened.retain(|(known, _)| *known != id);
                    self.views.push(Mine::taken((**written).clone()));
                }
                Does::Change(written) => {
                    if let Some(mine) = self.mine_mut(id_of(written)) {
                        *mine = Mine::taken((**written).clone());
                    }
                }
                Does::Hold { id, held } => {
                    if let Some(mine) = self.mine_mut(id) {
                        mine.seen = match held {
                            Held::Changed(written) => Seen::Version(Stamp::of(written)),
                            Held::Closed { at } => Seen::Closed(*at),
                        };
                        mine.changed = false;
                        mine.held = Some(held.clone());
                    }
                }
                Does::Close(id) => self.views.retain(|mine| mine.id() != id),
                Does::SwitchOff => self.off(),
                Does::Remove => {}
                Does::SwitchOn => {
                    self.keeping = true;
                }
            }
        }
        if let Some(stored) = stored {
            self.stored = true;
            self.remember(&stored.closed);
            self.see(stored);
            // A view this tab knew and hadn't open, closed since in
            // another: nothing to know of it any more.
            self.unopened.retain(|(id, _)| stored.view(id).is_some());
        }
        if merged.entry.is_none() {
            self.closed.clear();
            self.moved = false;
        }
    }

    /// Each view `entry` holds as this tab has it is seen, and no longer
    /// this tab's to write. One with something held has seen what is held,
    /// which a stale write that put the view back as it is here doesn't
    /// take from it: until that is stored again, it is this tab's to
    /// write back.
    fn see(&mut self, entry: &Entry) {
        for mine in self.views.iter_mut().filter(|mine| mine.held.is_none()) {
            let stamp = Stamp::of(&mine.written);
            if entry.view(mine.id()).map(Stamp::of) == Some(stamp.clone()) {
                mine.seen = Seen::Version(stamp);
                mine.changed = false;
            }
        }
    }

    /// The set of kept views as this tab will have it once nothing is
    /// held: each open view's version (the held one's where one is held,
    /// none for a view held as closed) and each it knows and hasn't open.
    #[cfg(test)]
    fn settled(&self) -> Vec<(String, Stamp)> {
        let mut set: Vec<(String, Stamp)> = self
            .views
            .iter()
            .filter_map(|mine| match &mine.held {
                Some(Held::Closed { .. }) => None,
                Some(Held::Changed(written)) => Some((mine.id().to_owned(), Stamp::of(written))),
                None => Some((mine.id().to_owned(), Stamp::of(&mine.written))),
            })
            .chain(self.unopened.iter().cloned())
            .collect();
        set.sort();
        set
    }

    /// The page stored `entry`, which [`merge`] answered: what this tab
    /// had of its own is in storage now.
    pub fn wrote(&mut self, entry: &Entry) {
        self.stored = true;
        self.moved = false;
        self.closed.clear();
        self.opened = entry.opened;
        self.remember(&entry.closed);
        self.see(entry);
    }

    /// `closed`, stored, remembered: the latest of each id, bound as an
    /// entry's are.
    fn remember(&mut self, closed: &[Tombstone]) {
        for tombstone in closed {
            match self.gone.iter_mut().find(|gone| gone.id == tombstone.id) {
                Some(gone) => gone.at = gone.at.max(tombstone.at),
                None => self.gone.push(tombstone.clone()),
            }
        }
        let now = self
            .gone
            .iter()
            .map(|gone| gone.at)
            .max()
            .unwrap_or_default();
        bound(&mut self.gone, now);
    }
}

/// `stored`, the file's entry as storage holds it now (none: no entry),
/// merged with what `tab` has of its own at `now`: the entry to write, if
/// the tab has anything storage doesn't, and what the tab does with each
/// difference.
pub fn merge(stored: Option<&Entry>, tab: &Tab, now: u64) -> Merged {
    let mut does = Vec::new();
    let first = stored.is_none();
    let empty;
    let stored = match stored {
        Some(stored) => {
            if !tab.keeping {
                if tab.off_at.is_some_and(|off| stored.opened <= off) {
                    return Merged {
                        entry: None,
                        does: vec![Does::Remove],
                    };
                }
                does.push(Does::SwitchOn);
            }
            stored
        }
        // The entry went while this tab kept the file: forgotten in
        // another tab.
        None if tab.keeping && tab.stored => {
            return Merged {
                entry: None,
                does: vec![Does::SwitchOff],
            };
        }
        None if !tab.keeping => return Merged::default(),
        // The switch was turned on here: the first write.
        None => {
            empty = Entry::new(tab.kind, &tab.name, 0);
            &empty
        }
    };
    let tombstone = |list: &[Tombstone], id: &str| {
        list.iter()
            .filter(|tombstone| tombstone.id == id)
            .map(|tombstone| tombstone.at)
            .max()
    };

    // Whether anything of this tab's goes into storage.
    let mut mine = first || tab.moved || tab.opened > stored.opened;
    let mut views: Vec<Written> = Vec::with_capacity(stored.views.len() + 1);
    let mut closed: Vec<Tombstone> = stored.closed.clone();

    // This tab's views, in its order.
    for view in &tab.views {
        let id = view.id();
        let shown = tab.front == id;
        let was_closed = |does: &mut Vec<Does>, at: u64| {
            does.push(if shown {
                Does::Hold {
                    id: id.to_owned(),
                    held: Held::Closed { at },
                }
            } else {
                Does::Close(id.to_owned())
            });
        };
        match (stored.view(id), tombstone(&stored.closed, id)) {
            (Some(theirs), _) => {
                let (stamp, ours) = (Stamp::of(theirs), Stamp::of(&view.written));
                if view.own() && ours > stamp {
                    views.push(view.written.clone());
                    mine = true;
                    continue;
                }
                // Storage went back past what this tab saw stored of it (a
                // stale write): what it saw is written back.
                match &view.seen {
                    Seen::Version(seen) if stamp < *seen => {
                        views.push(match &view.held {
                            Some(Held::Changed(held)) => (**held).clone(),
                            _ => view.written.clone(),
                        });
                        mine = true;
                        continue;
                    }
                    Seen::Closed(at) if *at > stamp.at => {
                        closed.push(Tombstone {
                            id: id.to_owned(),
                            at: *at,
                        });
                        mine = true;
                        continue;
                    }
                    _ => {}
                }
                views.push(theirs.clone());
                if stamp != ours && view.seen != Seen::Version(stamp) {
                    does.push(if shown {
                        Does::Hold {
                            id: id.to_owned(),
                            held: Held::Changed(Box::new(theirs.clone())),
                        }
                    } else {
                        Does::Change(Box::new(theirs.clone()))
                    });
                }
            }
            (None, Some(at)) => {
                // A close no later than the version this tab saw stored
                // beat an older copy (a stale write): the view stays.
                let beaten = match &view.seen {
                    Seen::Version(seen) if seen.at >= at => Some(match &view.held {
                        Some(Held::Changed(held)) => (**held).clone(),
                        _ => view.written.clone(),
                    }),
                    _ => None,
                };
                if let Some(seen) = beaten.filter(|_| !view.own()) {
                    views.push(seen);
                    closed.retain(|tombstone| tombstone.id != id);
                    mine = true;
                } else if view.own() && view.written.at.unwrap_or_default() >= at {
                    // Changed here at or after the close: the view stays.
                    views.push(view.written.clone());
                    closed.retain(|tombstone| tombstone.id != id);
                    mine = true;
                } else if view.seen != Seen::Closed(at) {
                    was_closed(&mut does, at);
                }
            }
            // Storage has nothing of it: new here, or changed here since,
            // or seen stored here and dropped by a stale write, which a
            // close never is (a tab hears its tombstone): written back.
            (None, None) => {
                if first || view.own() || matches!(view.seen, Seen::Version(_)) {
                    views.push(view.written.clone());
                    mine = true;
                }
            }
        }
    }

    // What storage has and this tab doesn't have open: one it doesn't fit
    // kept at its stored place, after the view before it in storage that
    // is in the list (a visit over a file that doesn't fit a view doesn't
    // move it).
    let mut placed: Vec<String> = views.iter().map(|view| id_of(view).to_owned()).collect();
    for (at, theirs) in stored.views.iter().enumerate() {
        let id = id_of(theirs);
        if tab.mine(id).is_some() {
            continue;
        }
        let stamp = Stamp::of(theirs);
        // Closed here, later than its last change, or brought back over a
        // tombstone this tab has stored or seen (a stale write): it goes.
        if let Some(at) = tombstone(&tab.closed, id)
            .into_iter()
            .chain(tombstone(&tab.gone, id))
            .max()
            && at > stamp.at
        {
            closed.push(Tombstone {
                id: id.to_owned(),
                at,
            });
            mine = true;
            continue;
        }
        // One this tab knows and hasn't open, at that version or a later
        // one, isn't offered again, and keeps its stored place; one offered
        // goes at the end, where the tab adds it ([`Tab::take`]), so the
        // tab's order and storage's agree.
        let known = tab
            .unopened
            .iter()
            .any(|(known, at)| known == id && *at >= stamp);
        if known {
            let after = stored.views[..at]
                .iter()
                .rev()
                .find_map(|before| placed.iter().position(|id| id == id_of(before)));
            let place = after.map_or(0, |before| before + 1);
            placed.insert(place, id.to_owned());
            views.insert(place, theirs.clone());
        } else {
            placed.push(id.to_owned());
            views.push(theirs.clone());
            does.push(Does::Add(Box::new(theirs.clone())));
        }
    }

    // A close made here of a view storage no longer has (a stale write
    // dropped it): its tombstone is stored all the same, so a tab that
    // saw the view stored closes it, never writes it back.
    for tombstone in &tab.closed {
        if stored.view(&tombstone.id).is_none()
            && !closed
                .iter()
                .any(|stored| stored.id == tombstone.id && stored.at >= tombstone.at)
        {
            closed.retain(|stored| stored.id != tombstone.id);
            closed.push(tombstone.clone());
            mine = true;
        }
    }

    if !mine {
        return Merged { entry: None, does };
    }
    closed.retain(|tombstone| views.iter().all(|view| id_of(view) != tombstone.id));
    bound(&mut closed, now);
    let open = |id: &str| views.iter().any(|view| id_of(view) == id);
    let front = Some(tab.front.clone())
        .filter(|id| open(id))
        .or_else(|| stored.front.clone().filter(|id| open(id)))
        .filter(|id| id != ALL_ROWS_ID);
    Merged {
        entry: Some(Entry {
            v: ENTRY_VERSION,
            kind: tab.kind,
            name: tab.name.clone(),
            opened: stored.opened.max(tab.opened),
            front,
            views,
            closed,
        }),
        does,
    }
}
