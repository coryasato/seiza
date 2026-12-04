//! The log: the open file's history, every step a person or an agent took
//! and Tycho's reply (the research, "The thread"). Each entry that changed
//! the view holds the view state after it, so the way back and `undo`
//! restore a state; neither adds an entry, and a step taken after going
//! back is added at the end (`docs/DECISIONS.md`, "Scope", 2026-11-24).
//!
//! `undo` goes back to the entry the current one was taken from, which
//! after a way back isn't the one before it in the list: each entry keeps
//! where it started.
//!
//! A drag in the table is an entry in words with no command line ("Moved
//! mag after time"), a run of resizes of one column one entry; a pin the
//! table made is the entry `pin x`, from a click.
//!
//! The log is one list across the file's views (`crate::views`), each
//! entry in the view its step was taken in, and each view with a current
//! entry of its own: `undo` goes back through the shown view's steps, and
//! `undo` of the step that opened a view closes it, back to the view it
//! came from (`docs/DECISIONS.md`, "Scope", 2026-11-27). An entry of a view
//! closed since has no way back.

use std::cell::RefCell;
use std::rc::Rc;

use serde::Serialize;

use crate::command::{list, quote};
use crate::dataset::format_count;
use crate::view::{Controller, ViewState};
use crate::views::{ALL_ROWS, ViewId};

/// Wall-clock ms since the epoch, an entry's time; 0 natively.
pub fn now() -> f64 {
    #[cfg(target_family = "wasm")]
    return js_sys::Date::now();
    #[cfg(not(target_family = "wasm"))]
    0.0
}

/// Where a step came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// A file dropped on the page.
    Drop,
    /// A file chosen in the dialog.
    Pick,
    /// The sample's row.
    Sample,
    /// Typed in the bar.
    Typed,
    /// Pasted in the bar: an assistant's action.
    Pasted,
    /// A press in the table or the page.
    Click,
}

impl Origin {
    /// The page's word for it; a word it doesn't know is typed.
    pub fn named(word: &str) -> Self {
        match word {
            "drop" => Self::Drop,
            "pick" => Self::Pick,
            "sample" => Self::Sample,
            "pasted" => Self::Pasted,
            "click" => Self::Click,
            _ => Self::Typed,
        }
    }

    /// Whether it came from the command bar, whose next command cancels a
    /// question still out. A click (a menu, the profile's foot, the filter
    /// editor's Apply) doesn't: one that changes the filters cancels it as
    /// the rows change (`Workbench::question_outlived`).
    pub fn from_the_bar(self) -> bool {
        matches!(self, Self::Typed | Self::Pasted)
    }
}

/// Tycho's reply.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// The view's rows and columns: with a filter, the rows in view `of`
    /// the file's.
    Rows {
        rows: u64,
        of: Option<u64>,
        columns: usize,
    },
    /// A filter's index still being built: its rows come with it
    /// ([`Log::settle`]).
    Counting,
    /// A small answer.
    Answer(String),
    /// A catalog entry's question still out, in words ("Counting the
    /// nulls in end_date…"): its answer comes with it ([`Log::settle`]).
    Asking(String),
    /// A catalog entry's answer: its line, and `top`'s values.
    Found(crate::catalog::Answer),
    Error(String),
}

impl Reply {
    /// The rows and columns of `view`, with no filter.
    pub fn of(view: &Controller) -> Self {
        Self::Rows {
            rows: view.view().source.rows,
            of: None,
            columns: view.columns().len(),
        }
    }

    /// The rows in view, `shown` of `view`'s file (none: every row).
    pub fn shown(view: &Controller, shown: Option<u64>) -> Self {
        match shown {
            Some(rows) => Self::Rows {
                rows,
                of: Some(view.view().source.rows),
                columns: view.columns().len(),
            },
            None => Self::of(view),
        }
    }

    /// Its words in the log.
    pub fn text(&self) -> String {
        match self {
            Self::Rows { rows, of, columns } => format!(
                "{}{} row{} · {} column{}",
                format_count(*rows),
                of.map_or(String::new(), |of| format!(" of {}", format_count(of))),
                if of.unwrap_or(*rows) == 1 { "" } else { "s" },
                format_count(*columns as u64),
                if *columns == 1 { "" } else { "s" },
            ),
            Self::Counting => "Counting the rows…".into(),
            Self::Answer(text) | Self::Asking(text) | Self::Error(text) => text.clone(),
            Self::Found(answer) => answer.text.clone(),
        }
    }
}

/// What a drag's entry was, so a run of resizes of one column is one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Step,
    /// A resize of column `index`, from `from` px (its width drawn before
    /// the run; none if unknown).
    Width {
        index: usize,
        from: Option<f32>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Counts across files, so a way back the page asks for after another
    /// file opened finds nothing.
    pub id: u32,
    /// Its command lines (several for an action of several); none for a
    /// drag.
    pub command: Option<String>,
    /// Its plain words, a line a step.
    pub words: String,
    pub reply: Reply,
    pub origin: Origin,
    /// Wall-clock ms since the epoch.
    pub at: f64,
    /// The view after it; none for an entry whose state can't be given
    /// back (a refusal, an answer).
    pub view: Option<ViewState>,
    /// The entry current when it was taken, whose state it started from:
    /// where `undo` goes from it. None for the opening, for a view's first
    /// entry, and for an entry with no state.
    from: Option<usize>,
    kind: Kind,
    /// The view its step was taken in (or opened).
    pub view_id: ViewId,
    /// For the step that opened its view, the view it came from: `undo`
    /// of it closes its view and goes back there.
    pub came_from: Option<ViewId>,
}

/// Where `undo` or the way back would go: an entry with a state. Nothing
/// changes until [`Log::go`], once the state is given back.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub index: usize,
    pub view: ViewState,
    pub words: String,
    /// The view whose state it is: shown before it's given back.
    pub view_id: ViewId,
}

/// What `undo` does in the shown view.
#[derive(Debug, Clone, PartialEq)]
pub enum Undo {
    /// Gives an entry's state back.
    To(Box<Target>),
    /// The shown view's first step opened it: it closes, and `to`, the
    /// view it came from, is shown. `words` are the step's.
    Close {
        view: ViewId,
        to: ViewId,
        words: String,
    },
}

/// An entry as the page draws it (`web/src/frame/state.ts`, `LogEntry`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    pub id: u32,
    pub command: Option<String>,
    pub words: String,
    pub reply: String,
    /// `rows`, `answer`, `asking` (a question still out), or `error`.
    pub reply_kind: &'static str,
    /// `top`'s values, most first: none for any other reply.
    pub values: Vec<crate::catalog::TopValue>,
    pub origin: Origin,
    pub at: f64,
    /// It has a way back.
    pub back: bool,
    /// The view its step was taken in.
    pub view: ViewId,
}

/// The log as the page draws it, compared by its revision.
#[derive(Debug, Clone, Default)]
pub struct LogView {
    pub revision: u64,
    pub entries: Rc<Vec<EntryView>>,
    pub current: Option<u32>,
}

impl PartialEq for LogView {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
    }
}

/// A filter's step, found to stop that filter alone
/// ([`Log::filter_step`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FilterStep {
    /// Its entry.
    pub id: u32,
    /// The filters it added: they go with it.
    pub removed: Vec<crate::filter::Filter>,
    /// The filters asked once it's stopped: those of the build without
    /// them.
    pub wanted: Vec<crate::filter::Filter>,
    /// It only added filters: none cleared, the sort as it was. A step
    /// that did more can't be taken out of the steps after it, so the
    /// whole build stops instead.
    pub only_adds: bool,
    /// The entries after it on the walk, by index.
    after: Vec<usize>,
}

/// What [`Log::carry`] writes a view's rows' effect with.
pub struct Carrying<'a> {
    /// The view whose rows they are, shown or not.
    pub view: ViewId,
    /// Its controller, as the effects before this one left it.
    pub controller: &'a Controller,
    /// What the job that failed was building, for a step that failed
    /// with it.
    pub failed: Building,
    /// Wall-clock ms since the epoch ([`now`]).
    pub at: f64,
}

/// What a view's rows were building when it couldn't be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Building {
    /// A filter's index.
    Index,
    /// A sort's copy.
    Copy,
}

impl Building {
    /// A failed step's reply, as the frame's notice says it.
    pub fn words(self, why: &str) -> String {
        match self {
            Self::Index => format!("Couldn't filter: {why}."),
            Self::Copy => format!("Couldn't sort: {why}."),
        }
    }
}

#[derive(Debug, Default)]
pub struct Log {
    entries: Vec<Entry>,
    /// Each open view's entry whose state it shows.
    currents: Vec<(ViewId, usize)>,
    /// The view shown: whose current entry [`Log::current`] is, and where
    /// a step is taken.
    showing: ViewId,
    /// The views closed since the file opened: their entries have no way
    /// back.
    closed: Vec<ViewId>,
    next_id: u32,
    revision: u64,
    shown: RefCell<Option<LogView>>,
}

impl Log {
    /// Starts again with a file's opening: `open <name>`, as a record.
    pub fn open(&mut self, name: &str, view: &Controller, origin: Origin, at: f64) {
        self.entries.clear();
        self.currents.clear();
        self.closed.clear();
        self.showing = ALL_ROWS;
        self.push(
            Some(format!("open {}", quote(name))),
            format!("Opened {name}"),
            Reply::of(view),
            origin,
            at,
            Some(view.view()),
        );
    }

    /// A CSV read on: its rows so far, in every entry's reply that counts
    /// them, since each counts the file's rows (a CSV loading is never
    /// filtered, so every view shows them all) and the opening's was the
    /// first chunk's.
    pub fn set_rows(&mut self, rows: u64) {
        let mut changed = false;
        for entry in &mut self.entries {
            if let Reply::Rows {
                rows: counted,
                of: None,
                ..
            } = &mut entry.reply
                && *counted != rows
            {
                *counted = rows;
                changed = true;
            }
        }
        if changed {
            self.changed();
        }
    }

    /// No file: no log.
    pub fn clear(&mut self) {
        if !self.entries.is_empty() {
            self.entries.clear();
            self.currents.clear();
            self.closed.clear();
            self.showing = ALL_ROWS;
            self.changed();
        }
    }

    /// View `id` is shown: its entries are current from now on.
    pub fn show(&mut self, id: ViewId) {
        if self.showing != id {
            self.showing = id;
            self.changed();
        }
    }

    /// The view shown.
    pub fn shown(&self) -> ViewId {
        self.showing
    }

    /// The step that opened view `id`, made from view `came_from`, whose
    /// state is `view`: the view's first entry, current there, and shown.
    /// Its id.
    #[expect(clippy::too_many_arguments, reason = "an entry's every field")]
    pub fn opened(
        &mut self,
        id: ViewId,
        came_from: ViewId,
        command: Option<String>,
        words: String,
        reply: Reply,
        origin: Origin,
        at: f64,
        view: ViewState,
    ) -> u32 {
        self.showing = id;
        self.push(command, words, reply, origin, at, Some(view));
        if let Some(last) = self.entries.last_mut() {
            last.came_from = Some(came_from);
            last.from = None;
        }
        self.next_id - 1
    }

    /// Entry `id`, a note asked in view `came_from` (`duplicates`'), opened
    /// view `view` once its answer came: it moves into that view with
    /// `state` and `reply`, its first entry and current there, where it
    /// is in the list.
    pub fn adopt(
        &mut self,
        id: u32,
        view: ViewId,
        came_from: ViewId,
        state: ViewState,
        reply: Reply,
    ) {
        let Some(index) = self.entries.iter().position(|entry| entry.id == id) else {
            return;
        };
        let entry = &mut self.entries[index];
        entry.view_id = view;
        entry.came_from = Some(came_from);
        entry.from = None;
        entry.view = Some(state);
        entry.reply = reply;
        self.set_current(view, index);
        self.changed();
    }

    /// View `id` closed: its entries keep their words, with no way back.
    pub fn close_view(&mut self, id: ViewId) {
        self.currents.retain(|&(view, _)| view != id);
        if !self.closed.contains(&id) {
            self.closed.push(id);
        }
        self.changed();
    }

    /// The shown view's current entry's index.
    fn current_index(&self) -> Option<usize> {
        self.currents
            .iter()
            .find(|&&(view, _)| view == self.showing)
            .map(|&(_, index)| index)
    }

    fn set_current(&mut self, view: ViewId, index: usize) {
        match self.currents.iter_mut().find(|(id, _)| *id == view) {
            Some(current) => current.1 = index,
            None => self.currents.push((view, index)),
        }
    }

    /// A step that changed the view to `view`: it's current. Its id.
    pub fn step(
        &mut self,
        command: Option<String>,
        words: String,
        reply: Reply,
        origin: Origin,
        at: f64,
        view: ViewState,
    ) -> u32 {
        self.push(command, words, reply, origin, at, Some(view));
        self.next_id - 1
    }

    /// Whether one of entries `ids` opened a view and still counts its
    /// first rows: its filters are what the view's rows are (a group's
    /// "Show rows"), not yet made. One gone back to (`undo`, the way back)
    /// has its rows' count already.
    pub fn opening(&self, ids: &[u32]) -> bool {
        self.entries.iter().any(|entry| {
            ids.contains(&entry.id) && entry.came_from.is_some() && entry.reply == Reply::Counting
        })
    }

    /// The current entry's id.
    pub fn current_id(&self) -> Option<u32> {
        self.current().map(|entry| entry.id)
    }

    /// Entry `id`'s reply is `reply` now: a filter's rows, counted once its
    /// index is built.
    pub fn settle(&mut self, id: u32, reply: Reply) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id)
            && entry.reply != reply
        {
            entry.reply = reply;
            self.changed();
        }
    }

    /// Entry `id` keeps its step over `filters` and `sort`, those in effect
    /// once a filter an earlier step asked for couldn't be had: its view's
    /// own and its reply.
    pub fn rebase(
        &mut self,
        id: u32,
        filters: &[crate::filter::Filter],
        sort: Option<&crate::filter::SortView>,
        reply: Reply,
    ) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id)
            && let Some(view) = &mut entry.view
        {
            view.filters = filters.to_vec();
            view.sort = sort.cloned();
            entry.reply = reply;
            self.changed();
        }
    }

    /// The entries `ids` asked for a filter that couldn't be built: each
    /// is a refusal now, with no way back, and the current entry goes
    /// back to the one they were taken from.
    pub fn failed(&mut self, ids: &[u32], why: &str) {
        self.ended(ids, &Reply::Error(why.to_owned()));
    }

    /// The entries `ids` asked for a build stopped before it was in (a
    /// chip's ×, a task's Stop): each is kept, said stopped ([`STOPPED`]),
    /// with no way back, and the current entry goes back to the one they
    /// were taken from, as [`Log::failed`]'s do.
    pub fn stopped(&mut self, ids: &[u32]) {
        self.ended(ids, &Reply::Answer(STOPPED.into()));
    }

    /// The step that added `filter`, one of `filters` whose index builds,
    /// to stop that filter alone (its row's Stop in the filters' list;
    /// `docs/DECISIONS.md`, "Scope", 2026-12-02): found walking back from
    /// the current entry while each has it (a filter typed while another's
    /// index builds replaces that build, so the first's step no longer
    /// waits for it). None if no step added it, or a view's opening did.
    /// Nothing changes until [`Log::stop_filter_step`].
    pub fn filter_step(
        &self,
        filters: &[crate::filter::Filter],
        filter: &crate::filter::Filter,
    ) -> Option<FilterStep> {
        let has = |index: usize| {
            self.entries[index]
                .view
                .as_ref()
                .is_some_and(|view| view.filters.contains(filter))
        };
        let mut walk = Vec::new();
        let mut at = self.current_index();
        while let Some(index) = at
            && has(index)
        {
            walk.push(index);
            at = self.entries[index].from;
        }
        let adder = walk.pop()?;
        let entry = &self.entries[adder];
        let state = entry.view.as_ref()?;
        if entry.came_from.is_some() {
            return None;
        }
        let before = at.and_then(|index| self.entries[index].view.as_ref());
        let (before_filters, before_sort) = before.map_or((&[][..], None), |view| {
            (view.filters.as_slice(), view.sort.as_ref())
        });
        let removed: Vec<crate::filter::Filter> = state
            .filters
            .iter()
            .filter(|added| !before_filters.contains(added))
            .cloned()
            .collect();
        Some(FilterStep {
            id: entry.id,
            wanted: filters
                .iter()
                .filter(|kept| !removed.contains(kept))
                .cloned()
                .collect(),
            only_adds: before_filters
                .iter()
                .all(|kept| state.filters.contains(kept))
                && state.sort.as_ref() == before_sort,
            removed,
            after: walk,
        })
    }

    /// The entries back from the current one, while each one's state has
    /// exactly `filters`, whose reply is `reply`: steps that waited for
    /// those filters' index and were said not counted when a later filter
    /// replaced its build. Their index asked again (that later filter's
    /// Stop), they wait for it again: the build's own entries no longer
    /// hold them, so they're found here, as [`Log::filter_step`] finds its
    /// step.
    pub fn waited_for(&self, filters: &[crate::filter::Filter], reply: &Reply) -> Vec<u32> {
        let mut found = Vec::new();
        let mut at = self.current_index();
        while let Some(index) = at
            && self.entries[index]
                .view
                .as_ref()
                .is_some_and(|view| view.filters == filters)
        {
            if self.entries[index].reply == *reply {
                found.push(self.entries[index].id);
            }
            at = self.entries[index].from;
        }
        found
    }

    /// `step` stopped, as [`Log::stopped`]'s are: the filters it added go
    /// with it, and the entries after it on the walk keep their steps,
    /// their states without them.
    pub fn stop_filter_step(&mut self, step: &FilterStep) {
        for &index in &step.after {
            if let Some(view) = &mut self.entries[index].view {
                view.filters.retain(|kept| !step.removed.contains(kept));
            }
        }
        self.stopped(&[step.id]);
    }

    /// Whether entry `id`'s step changed the filters of the state it was
    /// taken from.
    pub fn changes_filters(&self, id: u32) -> bool {
        let Some(entry) = self.entries.iter().find(|entry| entry.id == id) else {
            return false;
        };
        let before = entry
            .from
            .and_then(|index| self.entries[index].view.as_ref())
            .map_or(&[][..], |view| view.filters.as_slice());
        entry
            .view
            .as_ref()
            .is_some_and(|view| view.filters != before)
    }

    /// The sort `sort`, which the current entry has, was stopped while its
    /// copy built: the entry that asked for it (the first back from the
    /// current one with it) is stopped ([`Log::stopped`]), and those after
    /// it keep their steps over `before`, the sort the rows still show.
    /// The entry stopped, if one asked for it (an arrow's press is no
    /// entry until its sort is in). A view's opening step is never stopped
    /// (its view would have no entry): one opened with the sort (a
    /// duplicate of a view sorting) keeps its step over `before`.
    pub fn sort_stopped(
        &mut self,
        sort: &crate::filter::SortView,
        before: Option<&crate::filter::SortView>,
    ) -> Option<u32> {
        self.sort_ended(sort, before, &Reply::Answer(STOPPED.into()))
    }

    /// The sort `sort`, which the current entry has, couldn't be built
    /// (its copy failed, or was refused at its admission): the entry that
    /// asked for it is a refusal, `why`, as [`Log::failed`]'s are, the
    /// rest as [`Log::sort_stopped`] keeps them.
    pub fn sort_failed(
        &mut self,
        sort: &crate::filter::SortView,
        before: Option<&crate::filter::SortView>,
        why: &str,
    ) -> Option<u32> {
        self.sort_ended(sort, before, &Reply::Error(why.to_owned()))
    }

    /// [`Log::sort_stopped`] and [`Log::sort_failed`]: the entry that
    /// asked for `sort` ends with `reply`.
    fn sort_ended(
        &mut self,
        sort: &crate::filter::SortView,
        before: Option<&crate::filter::SortView>,
        reply: &Reply,
    ) -> Option<u32> {
        let mut at = self.current_index();
        let mut chain = Vec::new();
        while let Some(index) = at
            && self.entries[index]
                .view
                .as_ref()
                .is_some_and(|view| view.sort.as_ref() == Some(sort))
        {
            chain.push(index);
            at = self.entries[index].from;
        }
        let asked = chain.pop()?;
        if self.entries[asked].came_from.is_some() {
            chain.push(asked);
        }
        for &index in &chain {
            if let Some(view) = &mut self.entries[index].view {
                view.sort = before.cloned();
            }
        }
        if chain.contains(&asked) {
            self.changed();
            return None;
        }
        let id = self.entries[asked].id;
        self.ended(&[id], reply);
        Some(id)
    }

    /// The entries `ids` end with `reply`, with no way back.
    fn ended(&mut self, ids: &[u32], reply: &Reply) {
        let mut changed = false;
        for entry in &mut self.entries {
            if ids.contains(&entry.id) {
                entry.reply = reply.clone();
                entry.view = None;
                changed = true;
            }
        }
        // Where `undo` and the current entries go: past the refused ones.
        let past = |entries: &[Entry], mut at: Option<usize>| {
            while let Some(index) = at
                && entries[index].view.is_none()
            {
                at = entries[index].from;
            }
            at
        };
        for index in 0..self.entries.len() {
            let from = past(&self.entries, self.entries[index].from);
            self.entries[index].from = from;
        }
        let currents = std::mem::take(&mut self.currents);
        self.currents = currents
            .into_iter()
            .filter_map(|(view, index)| Some((view, past(&self.entries, Some(index))?)))
            .collect();
        if changed {
            self.changed();
        }
    }

    /// An entry with no way back (a refusal, an answer): the current entry
    /// stays. Its id, for an answer still to come ([`Log::settle`]).
    pub fn note(
        &mut self,
        command: Option<String>,
        words: String,
        reply: Reply,
        origin: Origin,
        at: f64,
    ) -> u32 {
        self.push(command, words, reply, origin, at, None);
        self.next_id - 1
    }

    fn push(
        &mut self,
        command: Option<String>,
        words: String,
        reply: Reply,
        origin: Origin,
        at: f64,
        view: Option<ViewState>,
    ) {
        let from = view.as_ref().and(self.current_index());
        if view.is_some() {
            let index = self.entries.len();
            self.set_current(self.showing, index);
        }
        self.entries.push(Entry {
            id: self.next_id,
            command,
            words,
            reply,
            origin,
            at,
            view,
            from,
            kind: Kind::Step,
            view_id: self.showing,
            came_from: None,
        });
        self.next_id += 1;
        self.changed();
    }

    /// The table changed the view from `before` to `after` by itself (a
    /// drag, a pin made in the table): an entry in words, or `pin x` for a
    /// pin. `drawn` is each column's width as drawn before it, by index.
    pub fn table_changed(
        &mut self,
        before: &Controller,
        after: &Controller,
        drawn: &[f32],
        at: f64,
    ) {
        let view = after.view();
        let reply = Reply::of(after);
        if let Some((command, words)) = hid(before, after) {
            self.step(command, words, reply, Origin::Click, at, view);
            return;
        }
        // A header's arrow, or a sort the source refused cleared.
        if before.sort() != after.sort() {
            let (command, words) = sort_words(after, after.sort());
            self.step(Some(command), words, reply, Origin::Click, at, view);
            return;
        }
        if let Some(index) = resized(before, after) {
            // A run of resizes of one column, nothing after it: one entry.
            let last_is_current = self
                .current_index()
                .is_some_and(|at| at + 1 == self.entries.len());
            if let Some(last) = self.entries.last_mut()
                && let Kind::Width { index: run, from } = last.kind
                && run == index
                && last_is_current
            {
                last.words = width_words(after, index, from);
                last.at = at;
                last.view = Some(view);
                self.changed();
                return;
            }
            let from = drawn.get(index).copied();
            let words = width_words(after, index, from);
            self.push(None, words, reply, Origin::Click, at, Some(view));
            if let Some(last) = self.entries.last_mut() {
                last.kind = Kind::Width { index, from };
            }
            return;
        }
        match moved(before, after) {
            Some(Moved::Pin(index)) => {
                let name = quote(&after.columns()[index].name);
                self.step(
                    Some(format!("pin {name}")),
                    format!("Pin {name}"),
                    reply,
                    Origin::Click,
                    at,
                    view,
                );
            }
            Some(Moved::Unpin(index)) => {
                let name = quote(&after.columns()[index].name);
                self.step(
                    Some(format!("unpin {name}")),
                    format!("Unpin {name}"),
                    reply,
                    Origin::Click,
                    at,
                    view,
                );
            }
            Some(Moved::Block(words)) => {
                self.step(None, words, reply, Origin::Click, at, view);
            }
            None => {}
        }
    }

    /// Where `undo` goes in the shown view: the entry its current one was
    /// taken from. None if there's none (the opening is current, or a
    /// view's first step, which [`Log::undo`] closes).
    pub fn undo_target(&self) -> Option<Target> {
        match self.undo()? {
            Undo::To(target) => Some(*target),
            Undo::Close { .. } => None,
        }
    }

    /// What `undo` does in the shown view: the state its current entry
    /// was taken from, or, for the step that opened it, the view closed.
    /// None at the file's opening.
    pub fn undo(&self) -> Option<Undo> {
        let current = &self.entries[self.current_index()?];
        match (current.from, current.came_from) {
            (Some(from), _) => self.target(from).map(|target| Undo::To(Box::new(target))),
            (None, Some(to)) => Some(Undo::Close {
                view: current.view_id,
                to,
                words: current.words.clone(),
            }),
            (None, None) => None,
        }
    }

    /// Where the way back on entry `id` goes. None if it has no state, its
    /// view is closed, or it isn't this file's.
    pub fn back_target(&self, id: u32) -> Option<Target> {
        self.target(self.entries.iter().position(|entry| entry.id == id)?)
    }

    fn target(&self, index: usize) -> Option<Target> {
        let entry = &self.entries[index];
        if self.closed.contains(&entry.view_id) {
            return None;
        }
        Some(Target {
            index,
            view: entry.view.clone()?,
            words: entry.words.clone(),
            view_id: entry.view_id,
        })
    }

    /// `target`'s entry is current in its view, and its view shown: its
    /// state was given back. Adds no entry.
    pub fn go(&mut self, target: &Target) {
        self.showing = target.view_id;
        self.set_current(target.view_id, target.index);
        self.changed();
    }

    /// The id the next entry gets: a view's rows are told it with each
    /// event, so a step they add names itself ([`crate::rows::Ids`]).
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    /// Carries out one of a view's rows' effects (`crate::rows`), if it is
    /// the log's: an entry's reply, an entry ended, an entry kept over
    /// other rows, a step added. Whether it was. The words are written
    /// here, as every word of the log is; nothing is decided here.
    pub fn carry(&mut self, effect: &crate::rows::Effect, with: &Carrying<'_>) -> bool {
        use crate::rows::{Effect, End, Said};

        match effect {
            Effect::Says { entry, said } => {
                let reply = match said {
                    Said::Rows(count) => Reply::shown(with.controller, *count),
                    Said::Counting => Reply::Counting,
                    Said::NotCounted => Reply::Answer(NOT_COUNTED.into()),
                    Said::Closed => Reply::Answer(VIEW_CLOSED.into()),
                };
                self.settle(*entry, reply);
            }
            Effect::Ended { entry, how } => match how {
                End::Stopped => self.stopped(&[*entry]),
                End::Failed(why) => self.failed(&[*entry], &with.failed.words(why)),
            },
            Effect::Rebased { entry, rows } => {
                if let Some(entry) = self.entries.iter_mut().find(|found| found.id == *entry)
                    && let Some(view) = &mut entry.view
                {
                    view.filters.clone_from(&rows.filters);
                    view.sort.clone_from(&rows.sort);
                    self.changed();
                }
            }
            Effect::StepAdded {
                id,
                again,
                from,
                step,
                rows,
                count,
            } => {
                let (command, words) = self.added_words(step, with.controller);
                let mut state = with.controller.view();
                state.filters.clone_from(&rows.filters);
                state.sort.clone_from(&rows.sort);
                let reply = Reply::shown(with.controller, *count);
                self.add(*id, *again, *from, command, words, reply, state, with);
            }
            _ => return false,
        }
        true
    }

    /// A step a view's rows added ([`Log::carry`]): entry `id`, current in
    /// its view, shown or not. Taken from the view's current entry, or
    /// from the entry the named one was taken from, so `undo` from it
    /// passes the one that couldn't be had; where that one was its view's
    /// first, from none, and `undo` closes the view, as from its opening.
    /// `again`: entry `id` is there, and is written again.
    #[expect(clippy::too_many_arguments, reason = "an entry's every field")]
    fn add(
        &mut self,
        id: u32,
        again: bool,
        from: crate::rows::From,
        command: Option<String>,
        words: String,
        reply: Reply,
        state: ViewState,
        with: &Carrying<'_>,
    ) {
        use crate::rows::From;

        if again {
            if let Some(index) = self.entries.iter().position(|entry| entry.id == id) {
                let entry = &mut self.entries[index];
                entry.words = words;
                entry.reply = reply;
                entry.view = Some(state);
                entry.at = with.at;
                self.set_current(with.view, index);
                self.changed();
            }
            return;
        }
        debug_assert_eq!(id, self.next_id, "the step's id is the log's next");
        let named = match from {
            From::Current => None,
            From::Before(entry) => self.entries.iter().find(|found| found.id == entry),
        };
        let taken =
            named.map(|entry| (entry.from, entry.came_from.filter(|_| entry.from.is_none())));
        let showing = std::mem::replace(&mut self.showing, with.view);
        self.push(command, words, reply, Origin::Click, with.at, Some(state));
        if let (Some((from, came_from)), Some(last)) = (taken, self.entries.last_mut()) {
            last.from = from;
            last.came_from = came_from;
        }
        self.showing = showing;
    }

    /// The command and the words of a step a view's rows added.
    fn added_words(
        &self,
        step: &crate::rows::Added,
        controller: &Controller,
    ) -> (Option<String>, String) {
        use crate::rows::Added;

        match step {
            Added::StoppedBack => (None, STOPPED_BACK.to_owned()),
            Added::CouldntGoBack { to, why } => {
                let named = self
                    .entries
                    .iter()
                    .find(|entry| entry.id == *to)
                    .map(|entry| lowercase_first(&entry.words.replace('\n', ", ")))
                    .unwrap_or_default();
                (
                    None,
                    format!("Couldn't go back to {named}: {why}. The rows stayed as they were"),
                )
            }
            Added::CouldntKeepSort { sort, why } => (
                None,
                format!(
                    "Couldn't keep the sort by {}: {why}. The rows are unsorted",
                    quote(&sort.column)
                ),
            ),
            Added::Sorted { sort } => {
                let sort = sort.as_ref().and_then(|sort| {
                    let index = controller
                        .columns()
                        .iter()
                        .position(|column| column.name == sort.column)?;
                    Some((index, sort.direction))
                });
                let (command, words) = sort_words(controller, sort);
                (Some(command), words)
            }
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The shown view's current entry.
    pub fn current(&self) -> Option<&Entry> {
        self.current_index().map(|index| &self.entries[index])
    }

    /// View `id`'s current entry.
    pub fn current_of(&self, id: ViewId) -> Option<&Entry> {
        self.currents
            .iter()
            .find(|&&(view, _)| view == id)
            .map(|&(_, index)| &self.entries[index])
    }

    fn changed(&mut self) {
        self.revision += 1;
        self.shown.take();
    }

    /// The log as the page draws it: built again only when it changed.
    pub fn view(&self) -> LogView {
        let revision = self.revision;
        let current = self.current_index().map(|index| self.entries[index].id);
        let entries = &self.entries;
        let closed = &self.closed;
        self.shown
            .borrow_mut()
            .get_or_insert_with(|| LogView {
                revision,
                entries: Rc::new(
                    entries
                        .iter()
                        .map(|entry| EntryView {
                            id: entry.id,
                            command: entry.command.clone(),
                            words: entry.words.clone(),
                            reply: entry.reply.text(),
                            reply_kind: match entry.reply {
                                Reply::Rows { .. } | Reply::Counting => "rows",
                                Reply::Answer(_) | Reply::Found(_) => "answer",
                                Reply::Asking(_) => "asking",
                                Reply::Error(_) => "error",
                            },
                            values: match &entry.reply {
                                Reply::Found(answer) => answer.values.clone(),
                                _ => Vec::new(),
                            },
                            origin: entry.origin,
                            at: entry.at,
                            back: entry.view.is_some() && !closed.contains(&entry.view_id),
                            view: entry.view_id,
                        })
                        .collect(),
                ),
                current,
            })
            .clone()
    }
}

/// A hide or a show the table made, as the commands write it (`hide a, b`,
/// "Hide a and b"); both at once in words alone. None if no flag changed.
fn hid(before: &Controller, after: &Controller) -> Option<(Option<String>, String)> {
    let names = |hidden: bool| -> Vec<String> {
        after
            .order()
            .iter()
            .filter(|&&index| {
                before.is_hidden(index) != after.is_hidden(index)
                    && after.is_hidden(index) == hidden
            })
            .map(|&index| quote(&after.columns()[index].name))
            .collect()
    };
    let (hidden, shown) = (names(true), names(false));
    let spoken = |names: &[String]| list(names.iter().map(String::as_str), "and");
    match (hidden.is_empty(), shown.is_empty()) {
        (true, true) => None,
        (false, true) => Some((
            Some(format!("hide {}", hidden.join(", "))),
            format!("Hide {}", spoken(&hidden)),
        )),
        (true, false) => Some((
            Some(format!("show {}", shown.join(", "))),
            format!("Show {}", spoken(&shown)),
        )),
        (false, false) => Some((
            None,
            format!("Hid {}; showed {}", spoken(&hidden), spoken(&shown)),
        )),
    }
}

/// The one column whose width changed, if only widths did.
fn resized(before: &Controller, after: &Controller) -> Option<usize> {
    if before.order() != after.order() || before.pinned() != after.pinned() {
        return None;
    }
    let mut changed =
        (0..after.columns().len()).filter(|&index| before.width(index) != after.width(index));
    match (changed.next(), changed.next()) {
        (Some(index), None) => Some(index),
        _ => None,
    }
}

/// "Widened place to 240 px", from the width drawn before the run.
fn width_words(view: &Controller, index: usize, from: Option<f32>) -> String {
    let name = quote(&view.columns()[index].name);
    match view.width(index) {
        None => format!("Reset {name}'s width"),
        Some(to) => {
            let verb = match from {
                Some(from) if to < from => "Narrowed",
                Some(from) if to > from => "Widened",
                _ => "Sized",
            };
            format!("{verb} {name} to {} px", to.round())
        }
    }
}

enum Moved {
    Pin(usize),
    Unpin(usize),
    /// A move in words.
    Block(String),
}

/// What a move in the table did: a pin or an unpin as `pin` and `unpin`
/// make them, else a block of columns moved.
fn moved(before: &Controller, after: &Controller) -> Option<Moved> {
    let (old, new) = (before.order(), after.order());
    let (was, now) = (before.pinned(), after.pinned());
    if old == new && was == now {
        return None;
    }
    // As `pin` and `unpin` make them: the column at the run's new end, or
    // just past it.
    let made = |index: usize, pin: bool| {
        let mut made = before.clone();
        let result = if pin {
            made.pin(index)
        } else {
            made.unpin(index)
        };
        result.is_ok() && made.order() == new && made.pinned() == now
    };
    if now == was + 1
        && let Some(&index) = new.get(was)
        && made(index, true)
    {
        return Some(Moved::Pin(index));
    }
    if now + 1 == was
        && let Some(&index) = new.get(now)
        && made(index, false)
    {
        return Some(Moved::Unpin(index));
    }
    // Only the count, more than one column across: no column moved.
    if old == new {
        return Some(Moved::Block(match now {
            0 => "Unpinned every column".to_owned(),
            1 => "Pinned the first column".to_owned(),
            now => format!("Pinned the first {now} columns"),
        }));
    }
    let name = |index: usize| quote(&after.columns()[index].name);
    // Of two blocks that tell the move alike (two columns swapped), the
    // one whose column crossed the run's edge was dragged.
    let crossed = |&(place, length): &(usize, usize)| {
        new[place..place + length]
            .iter()
            .any(|&index| before.is_pinned(index) != after.is_pinned(index))
    };
    let blocks = blocks(old, new);
    let block = blocks
        .iter()
        .find(|block| crossed(block))
        .or(blocks.first())
        .copied();
    let mut words = match block {
        Some((place, length)) => {
            let names: Vec<String> = new[place..place + length]
                .iter()
                .map(|&index| name(index))
                .collect();
            let names = list(names.iter().map(String::as_str), "and");
            match place.checked_sub(1) {
                Some(before) => format!("Moved {names} after {}", name(new[before])),
                None => format!("Moved {names} to the start"),
            }
        }
        None => "Moved columns".to_owned(),
    };
    if was != now {
        words.push_str(&format!(
            ", {} pinned",
            if now == 0 {
                "none".to_owned()
            } else {
                now.to_string()
            }
        ));
    }
    Some(Moved::Block(words))
}

/// The blocks of columns a move from `old` to `new` could be, each as its
/// place in `new` and its length: the shortest that tell it, one moved
/// left and one moved right where both do. None if it's no one block's
/// move.
fn blocks(old: &[usize], new: &[usize]) -> Vec<(usize, usize)> {
    let Some(first) = (0..old.len()).find(|&place| old[place] != new[place]) else {
        return Vec::new();
    };
    let last = (0..old.len())
        .rev()
        .find(|&place| old[place] != new[place])
        .unwrap_or(first);
    let (old, new) = (&old[first..=last], &new[first..=last]);
    let span = old.len();
    (1..span)
        .map(|length| {
            let mut found = Vec::new();
            // Moved left: the block was at the end, now at the start.
            if new[..length] == old[span - length..] && new[length..] == old[..span - length] {
                found.push((first, length));
            }
            // Moved right: the block was at the start, now at the end.
            if new[span - length..] == old[..length] && new[..span - length] == old[length..] {
                found.push((first + span - length, length));
            }
            found
        })
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

/// The step a Stop of a build `undo` or the way back asked adds.
pub const STOPPED_BACK: &str = "Stopped going back: the rows stayed as they were";
/// The reply of a step still counting when its view closed.
pub const VIEW_CLOSED: &str = "Not counted: its view closed first.";

/// A sort's command and its words, as a click's step says them; none
/// clears it.
fn sort_words(
    view: &Controller,
    sort: Option<(usize, crate::filter::Direction)>,
) -> (String, String) {
    match sort {
        Some((index, direction)) => {
            let column = &view.columns()[index];
            let name = quote(&column.name);
            (
                format!("sort {name} {}", direction.as_str()),
                format!(
                    "Sort by {name}, {}",
                    crate::filter::Kind::of(column).order_words(direction)
                ),
            )
        }
        None => ("clear sort".to_owned(), "Clear the sort".to_owned()),
    }
}

/// `text` with its first letter small, to name a step inside a sentence.
pub fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
        None => String::new(),
    }
}

/// A step whose filters' index was replaced by a later filter's before it
/// was built, as its entry says it; [`Log::waited_for`] finds such steps by
/// it.
pub const NOT_COUNTED: &str = "Not counted: a later step changed the filters first.";

/// A step whose build was stopped before it was in, as its entry says it.
pub const STOPPED: &str = "Stopped before it was built: the rows stayed as they were";

#[cfg(test)]
mod tests {
    use seiza_duckdb::sql::ColumnInfo;

    use super::*;

    #[test]
    fn only_the_bars_commands_cancel_a_question() {
        assert!(Origin::named("typed").from_the_bar());
        assert!(Origin::named("pasted").from_the_bar());
        for word in ["click", "drop", "pick", "sample"] {
            assert!(!Origin::named(word).from_the_bar(), "{word}");
        }
    }
    use crate::view::{SourceKind, SourceView};

    fn file() -> Controller {
        Controller::of_file(
            SourceView {
                kind: SourceKind::Csv,
                name: "quakes.csv".into(),
                rows: 1_204,
            },
            &[
                ColumnInfo::new("time", "TIMESTAMP"),
                ColumnInfo::new("mag", "DOUBLE"),
                ColumnInfo::new("place", "VARCHAR"),
                ColumnInfo::new("depth", "DOUBLE"),
            ],
        )
    }

    /// The view with `order` and `pinned`.
    fn arranged(order: &[usize], pinned: usize) -> Controller {
        let view = file();
        let mut state = view.view();
        state.columns = order
            .iter()
            .map(|&index| state.columns[index].clone())
            .collect();
        state.pinned = pinned;
        Controller::new(&state, view.columns()).unwrap()
    }

    fn widened(view: &Controller, index: usize, width: f32) -> Controller {
        let mut state = view.view();
        let place = view.place(index);
        state.columns[place].width = Some(width);
        Controller::new(&state, view.columns()).unwrap()
    }

    fn words(log: &Log) -> Vec<&str> {
        log.entries()
            .iter()
            .map(|entry| entry.words.as_str())
            .collect()
    }

    #[test]
    fn opening_starts_the_log() {
        let mut log = Log::default();
        log.open("quakes.csv", &file(), Origin::Drop, 1.0);
        let view = log.view();
        assert_eq!(view.entries.len(), 1);
        let entry = &view.entries[0];
        assert_eq!(entry.command.as_deref(), Some("open quakes.csv"));
        assert_eq!(entry.words, "Opened quakes.csv");
        assert_eq!(entry.reply, "1,204 rows · 4 columns");
        assert_eq!(entry.origin, Origin::Drop);
        assert!(entry.back);
        assert_eq!(view.current, Some(entry.id));
        // Another file starts it again; ids go on.
        log.note(
            None,
            "x".into(),
            Reply::Error("no".into()),
            Origin::Typed,
            2.0,
        );
        log.open("other file.parquet", &file(), Origin::Pick, 3.0);
        assert_eq!(log.entries().len(), 1);
        assert_eq!(log.entries()[0].id, 2);
        assert_eq!(
            log.entries()[0].command.as_deref(),
            Some("open \"other file.parquet\"")
        );
    }

    #[test]
    fn a_csv_read_on_counts_its_rows_in_every_entry() {
        let mut log = Log::default();
        log.open("quakes.csv", &file(), Origin::Drop, 1.0);
        log.step(
            Some("pin mag".into()),
            "Pin mag".into(),
            Reply::of(&arranged(&[1, 0, 2, 3], 1)),
            Origin::Typed,
            2.0,
            arranged(&[1, 0, 2, 3], 1).view(),
        );
        log.note(
            Some("pin nope".into()),
            "Pin nope".into(),
            Reply::Error("No column nope.".into()),
            Origin::Typed,
            3.0,
        );
        let revision = log.view().revision;
        log.set_rows(71_431);
        let view = log.view();
        assert!(view.revision > revision);
        let replies: Vec<&str> = view
            .entries
            .iter()
            .map(|entry| entry.reply.as_str())
            .collect();
        assert_eq!(
            replies,
            [
                "71,431 rows · 4 columns",
                "71,431 rows · 4 columns",
                "No column nope."
            ]
        );
        // The same count again changes nothing the page would draw.
        log.set_rows(71_431);
        assert_eq!(log.view().revision, view.revision);
    }

    #[test]
    fn current_undo_and_the_way_back() {
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Sample, 0.0);
        let one = arranged(&[1, 0, 2, 3], 1);
        log.step(
            Some("pin mag".into()),
            "Pin mag".into(),
            Reply::of(&one),
            Origin::Typed,
            1.0,
            one.view(),
        );
        log.note(
            Some("pin zzz".into()),
            "pin zzz".into(),
            Reply::Error("No column zzz.".into()),
            Origin::Typed,
            2.0,
        );
        let two = arranged(&[1, 2, 0, 3], 2);
        log.step(
            Some("pin place".into()),
            "Pin place".into(),
            Reply::of(&two),
            Origin::Typed,
            3.0,
            two.view(),
        );
        assert_eq!(log.current().unwrap().words, "Pin place");
        // A refusal has no way back, and undo skips it.
        assert!(log.back_target(2).is_none());
        let undo = |log: &mut Log| {
            let target = log.undo_target()?;
            log.go(&target);
            Some(target)
        };
        let target = undo(&mut log).unwrap();
        assert_eq!(
            (target.view, target.words.as_str()),
            (one.view(), "Pin mag")
        );
        assert_eq!(log.current().unwrap().id, 1);
        assert_eq!(undo(&mut log).unwrap().view, open.view());
        // Nothing before the opening.
        assert!(undo(&mut log).is_none());
        // Neither added an entry.
        assert_eq!(log.entries().len(), 4);
        // Nothing moves until the state is given back.
        let target = log.back_target(3).unwrap();
        assert_eq!(target.view, two.view());
        assert_eq!(log.view().current, Some(0));
        log.go(&target);
        assert_eq!(log.view().current, Some(3));
        undo(&mut log);
        // A step after going back is added at the end, current.
        let three = arranged(&[1, 0, 2, 3], 0);
        log.step(
            Some("unpin mag".into()),
            "Unpin mag".into(),
            Reply::of(&three),
            Origin::Typed,
            4.0,
            three.view(),
        );
        assert_eq!(log.entries().len(), 5);
        assert_eq!(log.current().unwrap().id, 4);
        // Its undo goes to the state it was taken from, `pin mag`, not to
        // `pin place`, the entry before it in the list.
        let target = undo(&mut log).unwrap();
        assert_eq!(
            (target.view, target.words.as_str()),
            (one.view(), "Pin mag")
        );
        // An id from no entry.
        assert!(log.back_target(99).is_none());
    }

    #[test]
    fn drags_are_entries_in_words() {
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let drawn = [120.0, 80.0, 160.0, 80.0];
        // `place` dragged after `time`.
        let moved = arranged(&[0, 2, 1, 3], 0);
        log.table_changed(&open, &moved, &drawn, 1.0);
        // `place` and `depth` together to the start.
        let both = arranged(&[2, 3, 0, 1], 0);
        log.table_changed(&open, &both, &drawn, 2.0);
        // `depth` dragged into the pinned run's end: `pin depth`.
        let pinned_before = arranged(&[1, 0, 2, 3], 1);
        let pinned_after = arranged(&[1, 3, 0, 2], 2);
        log.table_changed(&pinned_before, &pinned_after, &drawn, 3.0);
        // And out of it, just past the run: `unpin depth`.
        log.table_changed(&pinned_after, &arranged(&[1, 3, 0, 2], 1), &drawn, 4.0);
        // Out of the run and further: a move, the count said.
        let far = arranged(&[1, 0, 2, 3], 0);
        log.table_changed(&arranged(&[0, 1, 2, 3], 1), &far, &drawn, 5.0);
        assert_eq!(
            words(&log)[1..],
            [
                "Moved place after time",
                "Moved place and depth to the start",
                "Pin depth",
                "Unpin depth",
                "Moved time after mag, none pinned",
            ]
        );
        assert_eq!(log.entries()[3].command.as_deref(), Some("pin depth"));
        // Only the count, by more than one: no column moved.
        log.table_changed(&open, &arranged(&[0, 1, 2, 3], 3), &drawn, 6.0);
        assert_eq!(words(&log).last(), Some(&"Pinned the first 3 columns"));
        assert_eq!(log.entries()[3].origin, Origin::Click);
        assert_eq!(log.entries()[1].command, None);
    }

    #[test]
    fn a_hide_the_table_made_is_an_entry() {
        let mut log = Log::default();
        let before = file();
        log.open("quakes.csv", &before, Origin::Drop, 0.0);
        let mut after = before.clone();
        after.hide(2).unwrap();
        after.hide(0).unwrap();
        log.table_changed(&before, &after, &[], 1.0);
        let entry = log.current().unwrap();
        assert_eq!(entry.command.as_deref(), Some("hide time, place"));
        assert_eq!(entry.words, "Hide time and place");
        assert_eq!(entry.origin, Origin::Click);
        assert_eq!(entry.view, Some(after.view()));
        // Its way back is the opening's state.
        assert_eq!(log.undo_target().unwrap().view, before.view());
        let mut both = after.clone();
        both.show(0).unwrap();
        both.hide(1).unwrap();
        log.table_changed(&after, &both, &[], 2.0);
        assert_eq!(log.current().unwrap().command, None);
        assert_eq!(log.current().unwrap().words, "Hid mag; showed time");
    }

    #[test]
    fn a_sort_the_table_made_is_an_entry() {
        use crate::filter::Direction;

        let mut log = Log::default();
        let before = file();
        log.open("quakes.csv", &before, Origin::Drop, 0.0);
        let mut sorted = before.clone();
        sorted.set_sort(Some((0, Direction::Desc)));
        log.table_changed(&before, &sorted, &[], 1.0);
        let entry = log.current().unwrap();
        assert_eq!(entry.command.as_deref(), Some("sort time desc"));
        assert_eq!(entry.words, "Sort by time, newest first");
        assert_eq!(entry.view, Some(sorted.view()));
        let mut cleared = sorted.clone();
        cleared.set_sort(None);
        log.table_changed(&sorted, &cleared, &[], 2.0);
        assert_eq!(
            log.current().unwrap().command.as_deref(),
            Some("clear sort")
        );
        assert_eq!(log.current().unwrap().words, "Clear the sort");
        // Undo goes back to the sort.
        assert_eq!(log.undo_target().unwrap().view, sorted.view());
    }

    #[test]
    fn a_filters_rows_are_counted_once_built() {
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let id = log.step(
            Some("filter mag >= 4".into()),
            "Keep rows where mag is at least 4".into(),
            Reply::Counting,
            Origin::Typed,
            1.0,
            open.view(),
        );
        assert_eq!(log.current_id(), Some(id));
        assert_eq!(log.view().entries[1].reply, "Counting the rows…");
        log.settle(id, Reply::shown(&open, Some(120)));
        let entry = &log.view().entries[1];
        assert_eq!(entry.reply, "120 of 1,204 rows · 4 columns");
        assert_eq!(entry.reply_kind, "rows");
        // A CSV's growth leaves a filtered count as it is.
        log.set_rows(30_000);
        assert_eq!(log.view().entries[1].reply, "120 of 1,204 rows · 4 columns");
        assert_eq!(log.view().entries[0].reply, "30,000 rows · 4 columns");
        assert_eq!(
            Reply::shown(&open, Some(1)).text(),
            "1 of 1,204 rows · 4 columns"
        );
        assert_eq!(Reply::shown(&open, None).text(), "1,204 rows · 4 columns");
        // A filter that couldn't be built: a refusal, the current entry
        // the one it was taken from.
        let pin = log.step(
            Some("pin mag".into()),
            "Pin mag".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            open.view(),
        );
        log.failed(&[id, pin], "Couldn't filter: DuckDB is full.");
        assert_eq!(log.current_id(), Some(0));
        let entries = log.view().entries;
        assert_eq!(entries[1].reply_kind, "error");
        assert!(!entries[1].back && !entries[2].back);
        assert_eq!(entries[2].reply, "Couldn't filter: DuckDB is full.");
    }

    #[test]
    fn a_sort_stopped_while_its_copy_built_is_said_stopped() {
        use crate::filter::{Direction, SortView};

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let mut by_place = open.clone();
        by_place.set_sort(Some((2, Direction::Asc)));
        let place = log.step(
            Some("sort place".into()),
            "Sort by place".into(),
            Reply::of(&by_place),
            Origin::Typed,
            1.0,
            by_place.view(),
        );
        let mut by_mag = by_place.clone();
        by_mag.set_sort(Some((1, Direction::Desc)));
        let mag = log.step(
            Some("sort mag desc".into()),
            "Sort by mag, largest first".into(),
            Reply::of(&by_mag),
            Origin::Typed,
            2.0,
            by_mag.view(),
        );
        let mut pinned = by_mag.clone();
        pinned.pin(2).unwrap();
        let pin = log.step(
            Some("pin place".into()),
            "Pin place".into(),
            Reply::of(&pinned),
            Origin::Typed,
            3.0,
            pinned.view(),
        );
        // Stopped while its copy built: the rows still show the sort by
        // place, which the pin after it keeps.
        let stopped = by_mag.view().sort.unwrap();
        let before = by_place.view().sort.unwrap();
        assert_eq!(log.sort_stopped(&stopped, Some(&before)), Some(mag));
        let entries = log.view().entries;
        assert_eq!(entries[2].reply, STOPPED);
        assert_eq!(entries[2].reply_kind, "answer");
        assert!(!entries[2].back);
        assert_eq!(log.current_id(), Some(pin));
        let kept = log.current().unwrap().view.clone().unwrap();
        assert_eq!(kept.sort, Some(before.clone()));
        assert_eq!(kept.pinned, 1);
        // `undo` from the pin goes past the stopped step, to the sort by
        // place.
        assert_eq!(
            log.entries()
                .iter()
                .find(|entry| entry.id == pin)
                .unwrap()
                .from,
            log.entries().iter().position(|entry| entry.id == place)
        );
        // No entry there opened a view; a view's opening step does, until
        // its rows are counted.
        assert!(!log.opening(&[place, mag, pin]));
        let opened = log.opened(
            1,
            0,
            Some("rows place = Kazakhstan".into()),
            "Show rows".into(),
            Reply::Counting,
            Origin::Click,
            4.0,
            by_place.view(),
        );
        assert!(log.opening(&[opened]));
        log.settle(opened, Reply::of(&by_place));
        assert!(!log.opening(&[opened]));
        // A sort stopped there is never its opening's: the view keeps its
        // entry, over the sort on screen.
        assert_eq!(log.sort_stopped(&before, None), None);
        assert_eq!(log.current_id(), Some(opened));
        assert_eq!(log.current().unwrap().view.as_ref().unwrap().sort, None);
        log.show(0);
        // A sort no entry asked for (an arrow's press) stops none.
        let other = SortView {
            column: "depth".into(),
            direction: Direction::Asc,
        };
        assert_eq!(log.sort_stopped(&other, Some(&before)), None);
    }

    #[test]
    fn a_sort_whose_copy_failed_is_a_refusal() {
        use crate::filter::Direction;

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let mut by_place = open.clone();
        by_place.set_sort(Some((2, Direction::Asc)));
        let place = log.step(
            Some("sort place".into()),
            "Sort by place".into(),
            Reply::of(&by_place),
            Origin::Typed,
            1.0,
            by_place.view(),
        );
        let mut by_mag = by_place.clone();
        by_mag.set_sort(Some((1, Direction::Desc)));
        let mag = log.step(
            Some("sort mag desc".into()),
            "Sort by mag, largest first".into(),
            Reply::of(&by_mag),
            Origin::Typed,
            2.0,
            by_mag.view(),
        );
        let failed = by_mag.view().sort.unwrap();
        let before = by_place.view().sort.unwrap();
        assert_eq!(
            log.sort_failed(&failed, Some(&before), "no room"),
            Some(mag)
        );
        let entries = log.view().entries;
        assert_eq!(entries[2].reply, "no room");
        assert_eq!(entries[2].reply_kind, "error");
        assert!(!entries[2].back);
        // The current entry is the sort the rows show, so `undo` never asks
        // for the failed copy again.
        assert_eq!(log.current_id(), Some(place));
    }

    /// A filter, a pin, then a second filter typed while the first's index
    /// builds (its step and the pin's said not counted), and the second's
    /// Stop: the pin is current again, and both wait for the first's index
    /// again, found back from the current entry.
    /// A view's rows' machine over the log and a controller, as the
    /// workbench holds them: events in, the log's effects carried out by
    /// [`Log::carry`], the controller's by hand.
    struct Carried {
        machine: crate::rows::Machine,
        log: Log,
        view: ViewId,
        controller: Controller,
        ids: crate::rows::Ids,
        /// The job started last.
        job: Option<crate::rows::JobId>,
        building: Building,
    }

    impl Carried {
        fn file() -> Self {
            let mut log = Log::default();
            let controller = file();
            log.open("quakes.csv", &controller, Origin::Drop, 0.0);
            let opening = log.current_id().unwrap();
            Self {
                machine: crate::rows::Machine::file(opening),
                log,
                view: ALL_ROWS,
                controller,
                ids: crate::rows::Ids::default(),
                job: None,
                building: Building::Index,
            }
        }

        fn send(&mut self, event: crate::rows::Event) {
            use crate::rows::Effect;

            self.ids.entry = self.log.next_id();
            for effect in self.machine.handle(event, &mut self.ids) {
                let with = Carrying {
                    view: self.view,
                    controller: &self.controller,
                    failed: self.building,
                    at: 9.0,
                };
                if self.log.carry(&effect, &with) {
                    continue;
                }
                match effect {
                    Effect::StartIndex { job, .. } => {
                        self.job = Some(job);
                        self.building = Building::Index;
                    }
                    Effect::StartCopy { job, .. } => {
                        self.job = Some(job);
                        self.building = Building::Copy;
                    }
                    Effect::Controller { rows, .. } => self.take(&rows),
                    _ => {}
                }
            }
            // What the workbench must keep: the log's current entry is the
            // machine's, and says what the controller asks.
            let showing = self.log.shown();
            self.log.show(self.view);
            assert_eq!(self.log.current_id(), self.machine.current());
            if !self.machine.arrow() {
                let state = self.log.current().unwrap().view.clone().unwrap();
                assert_eq!(crate::rows::Rows::of(&state), self.rows());
            }
            self.log.show(showing);
        }

        fn take(&mut self, rows: &crate::rows::Rows) {
            self.controller.set_filters(rows.filters.clone());
            let sort = rows.sort.as_ref().map(|sort| {
                let index = self
                    .controller
                    .columns()
                    .iter()
                    .position(|column| column.name == sort.column)
                    .unwrap();
                (index, sort.direction)
            });
            self.controller.set_sort(sort);
        }

        fn rows(&self) -> crate::rows::Rows {
            crate::rows::Rows::of(&self.controller.view())
        }

        /// A typed step that leaves the controller on `rows`: its entry.
        fn step(&mut self, words: &str, rows: &crate::rows::Rows) -> u32 {
            self.take(rows);
            let entry = self.log.step(
                Some(words.to_lowercase()),
                words.into(),
                Reply::Counting,
                Origin::Typed,
                1.0,
                self.controller.view(),
            );
            self.send(crate::rows::Event::Step {
                entry,
                rows: self.rows(),
            });
            entry
        }

        /// `undo`, or the way back to `id`.
        fn back(&mut self, target: &Target) {
            self.controller.restore(&target.view).unwrap();
            self.log.go(target);
            let entry = self.log.current_id().unwrap();
            self.send(crate::rows::Event::Back {
                entry,
                rows: self.rows(),
            });
        }

        fn copy_in(&mut self) {
            let job = self.job.take().unwrap();
            self.send(crate::rows::Event::CopyIn { job });
        }

        fn failed(&mut self, why: &str) {
            let job = self.job.take().unwrap();
            self.send(crate::rows::Event::Failed {
                job,
                why: why.into(),
            });
        }

        fn reply(&self, id: u32) -> String {
            let entry = self.log.entries().iter().find(|entry| entry.id == id);
            entry.unwrap().reply.text()
        }
    }

    fn sorted(column: &str) -> crate::rows::Rows {
        crate::rows::Rows {
            filters: Vec::new(),
            sort: Some(crate::filter::SortView {
                column: column.into(),
                direction: crate::filter::Direction::Asc,
            }),
        }
    }

    /// Two sorts landed and `undo`, the first's copy asked again.
    fn two_sorts_and_undo() -> (Carried, u32, u32) {
        let mut world = Carried::file();
        let place = world.step("Sort by place", &sorted("place"));
        world.copy_in();
        let mag = world.step("Sort by mag", &sorted("mag"));
        world.copy_in();
        assert_eq!(world.reply(place), "1,204 rows · 4 columns");
        let Some(Undo::To(target)) = world.log.undo() else {
            panic!("undo goes to the first sort");
        };
        world.back(&target);
        assert_eq!(world.log.current_id(), Some(place));
        (world, place, mag)
    }

    #[test]
    fn a_sorts_stop_over_undos_build_adds_the_step_and_keeps_the_rows() {
        let (mut world, place, _) = two_sorts_and_undo();
        assert_eq!(world.machine.sort_step(), None);
        world.send(crate::rows::Event::StopSort);
        let current = world.log.current().unwrap().clone();
        assert_eq!(current.words, STOPPED_BACK);
        assert_eq!(current.reply.text(), "1,204 rows · 4 columns");
        assert_eq!(current.view.unwrap().sort, sorted("mag").sort);
        assert_eq!(world.rows(), sorted("mag"));
        // The first sort's step, landed long before, is as it was, and
        // `undo` from the Stop's step asks it again.
        assert_eq!(world.reply(place), "1,204 rows · 4 columns");
        assert_eq!(
            world.log.undo_target().map(|to| to.words),
            Some("Sort by place".into())
        );
    }

    #[test]
    fn a_going_back_refused_is_a_step_undo_passes_and_is_rewritten() {
        let (mut world, place, mag) = two_sorts_and_undo();
        world.failed("it needs about 2,040 MiB");
        let refusal = world.log.current().unwrap().clone();
        assert_eq!(
            refusal.words,
            "Couldn't go back to sort by place: it needs about 2,040 MiB. \
             The rows stayed as they were"
        );
        assert_eq!(refusal.command, None);
        assert_eq!(refusal.view.unwrap().sort, sorted("mag").sort);
        assert_eq!(world.rows(), sorted("mag"));
        assert_eq!(world.reply(place), "1,204 rows · 4 columns");
        // Taken from the entry before the one that couldn't be had.
        assert_eq!(
            world.log.undo_target().map(|to| to.words),
            Some("Opened quakes.csv".into())
        );
        // The same going back, refused again: the step is written again.
        let entries = world.log.entries().len();
        let target = world.log.back_target(place).unwrap();
        world.back(&target);
        world.failed("it needs about 2,050 MiB");
        assert_eq!(world.log.entries().len(), entries);
        assert_eq!(world.log.current_id(), Some(refusal.id));
        assert!(world.log.current().unwrap().words.contains("2,050 MiB"));
        assert!(world.log.back_target(mag).is_some());
    }

    #[test]
    fn a_step_whose_index_failed_is_a_refusal_in_the_notices_words() {
        let mut world = Carried::file();
        let opening = world.log.current_id().unwrap();
        let filtered = crate::rows::Rows {
            filters: vec![crate::filter::Filter {
                column: "mag".into(),
                period: None,
                op: crate::filter::Op::NotNull,
                value: crate::filter::Values::None,
            }],
            sort: None,
        };
        let step = world.step("Filter mag is not null", &filtered);
        assert_eq!(world.reply(step), "Counting the rows…");
        world.failed("DuckDB's memory is full");
        assert_eq!(
            world.reply(step),
            "Couldn't filter: DuckDB's memory is full."
        );
        assert_eq!(world.log.current_id(), Some(opening));
        assert!(world.log.back_target(step).is_none());
        assert_eq!(world.rows(), crate::rows::Rows::default());
    }

    #[test]
    fn a_views_opening_whose_sort_cant_be_kept_adds_a_step_undo_closes_from() {
        // Its rows are to come (a filter's), their sort's copy with them:
        // over the rows on screen the opening would only lose its sort.
        let mut world = Carried::file();
        let mut asked = sorted("place");
        asked.filters = vec![crate::filter::Filter {
            column: "mag".into(),
            period: None,
            op: crate::filter::Op::NotNull,
            value: crate::filter::Values::None,
        }];
        world.take(&asked);
        let opening = world.log.opened(
            1,
            ALL_ROWS,
            None,
            "Duplicated All rows".into(),
            Reply::Counting,
            Origin::Click,
            1.0,
            world.controller.view(),
        );
        world.view = 1;
        world.machine = crate::rows::Machine::view(false, false);
        world.send(crate::rows::Event::Opened {
            entry: opening,
            rows: asked.clone(),
        });
        world.send(crate::rows::Event::Shown);
        let job = world.job.take().unwrap();
        world.send(crate::rows::Event::IndexIn { job, count: 900 });
        world.failed("it needs about 2,040 MiB");
        let current = world.log.current().unwrap().clone();
        assert_eq!(
            current.words,
            "Couldn't keep the sort by place: it needs about 2,040 MiB. The rows are unsorted"
        );
        assert_eq!(current.view_id, 1);
        assert_eq!(current.view.unwrap().sort, None);
        assert_eq!(current.reply.text(), "900 of 1,204 rows · 4 columns");
        assert_eq!(world.rows().sort, None);
        assert_eq!(world.rows().filters, asked.filters);
        assert_eq!(world.reply(opening), "900 of 1,204 rows · 4 columns");
        // Taken from nothing: `undo` closes the view, as from its opening.
        assert!(matches!(
            world.log.undo(),
            Some(Undo::Close {
                view: 1,
                to: ALL_ROWS,
                ..
            })
        ));
    }

    #[test]
    fn a_parked_views_step_is_added_in_its_view_and_the_shown_ones_kept() {
        let (mut world, ..) = two_sorts_and_undo();
        // Another view is shown: the log's shown view isn't this one.
        world.send(crate::rows::Event::Parked);
        let other = world.log.opened(
            1,
            ALL_ROWS,
            None,
            "New view of all rows".into(),
            Reply::of(&file()),
            Origin::Click,
            2.0,
            file().view(),
        );
        world.send(crate::rows::Event::StopSort);
        assert_eq!(world.log.shown(), 1);
        assert_eq!(world.log.current_id(), Some(other));
        let added = world.log.current_of(ALL_ROWS).unwrap();
        assert_eq!(added.words, STOPPED_BACK);
        assert_eq!(added.view_id, ALL_ROWS);
    }

    #[test]
    fn steps_said_not_counted_wait_again_once_the_later_filter_is_stopped() {
        use crate::filter::{Filter, Op, Values};

        let filter = |column: &str| Filter {
            period: None,
            column: column.into(),
            op: Op::IsNull,
            value: Values::None,
        };
        let (mag, place) = (filter("mag"), filter("place"));
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let mut by_mag = open.clone();
        by_mag.add_filter(mag.clone()).unwrap();
        let first = log.step(
            Some("filter mag is null".into()),
            "Keep rows where mag has no value".into(),
            Reply::Counting,
            Origin::Typed,
            1.0,
            by_mag.view(),
        );
        let mut pinned = by_mag.clone();
        pinned.pin(2).unwrap();
        let pin = log.step(
            Some("pin place".into()),
            "Pin place".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            pinned.view(),
        );
        let mut both = pinned.clone();
        both.add_filter(place.clone()).unwrap();
        let second = log.step(
            Some("filter place is null".into()),
            "Keep rows where place has no value".into(),
            Reply::Counting,
            Origin::Typed,
            3.0,
            both.view(),
        );
        let not_counted = Reply::Answer(NOT_COUNTED.into());
        log.settle(first, not_counted.clone());
        log.settle(pin, not_counted.clone());
        // While the second is current, nothing back from it has mag alone.
        assert_eq!(
            log.waited_for(std::slice::from_ref(&mag), &not_counted),
            Vec::<u32>::new()
        );
        let step = log.filter_step(&both.view().filters, &place).unwrap();
        assert_eq!((step.id, step.only_adds), (second, true));
        log.stop_filter_step(&step);
        assert_eq!(log.current_id(), Some(pin));
        assert_eq!(
            log.waited_for(std::slice::from_ref(&mag), &not_counted),
            vec![pin, first]
        );
        assert!(log.changes_filters(first) && !log.changes_filters(pin));
        // One counted since isn't waiting; the walk ends where the filters
        // differ (the opening's none).
        log.settle(pin, Reply::of(&pinned));
        assert_eq!(
            log.waited_for(std::slice::from_ref(&mag), &not_counted),
            vec![first]
        );
        assert_eq!(log.waited_for(&[], &not_counted), Vec::<u32>::new());
    }

    #[test]
    fn one_filter_stopped_of_a_shared_build_takes_its_step_alone() {
        use crate::filter::{Filter, Op, Values};

        let filter = |column: &str| Filter {
            period: None,
            column: column.into(),
            op: Op::IsNull,
            value: Values::None,
        };
        let (mag, place) = (filter("mag"), filter("place"));
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let mut by_mag = open.clone();
        by_mag.add_filter(mag.clone()).unwrap();
        let first = log.step(
            Some("filter mag is null".into()),
            "Keep rows where mag has no value".into(),
            Reply::Counting,
            Origin::Typed,
            1.0,
            by_mag.view(),
        );
        // Typed while mag's index builds: one index of both, mag's step
        // no longer waiting for it.
        let mut both = by_mag.clone();
        both.add_filter(place.clone()).unwrap();
        let second = log.step(
            Some("filter place is null".into()),
            "Keep rows where place has no value".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            both.view(),
        );
        let mut pinned = both.clone();
        pinned.pin(2).unwrap();
        let pin = log.step(
            Some("pin place".into()),
            "Pin place".into(),
            Reply::Counting,
            Origin::Typed,
            3.0,
            pinned.view(),
        );
        let filters = both.view().filters;
        // Found, then stopped: the step's id, the filters asked after it,
        // and whether it only added filters.
        let stop = |log: &mut Log, filters: &[Filter], filter: &Filter| {
            let step = log.filter_step(filters, filter)?;
            log.stop_filter_step(&step);
            Some((step.id, step.wanted, step.only_adds))
        };
        assert!(log.changes_filters(first) && log.changes_filters(second));
        assert!(!log.changes_filters(pin));
        // A filter no step asked: nothing changes.
        assert_eq!(stop(&mut log, &filters, &filter("time")), None);
        // mag's row's Stop: its step stopped, place's kept, and the pin
        // after it, each over place alone.
        assert_eq!(
            stop(&mut log, &filters, &mag),
            Some((first, vec![place.clone()], true))
        );
        let entries = log.view().entries;
        assert_eq!(entries[1].reply, STOPPED);
        assert!(!entries[1].back);
        assert_eq!(entries[2].reply, "Counting the rows…");
        assert!(entries[2].back && entries[3].back);
        assert_eq!(log.current_id(), Some(pin));
        let state = |id: u32| {
            log.entries()
                .iter()
                .find(|entry| entry.id == id)
                .and_then(|entry| entry.view.clone())
                .unwrap()
        };
        assert_eq!(state(second).filters, vec![place.clone()]);
        assert_eq!(state(pin).filters, vec![place.clone()]);
        assert_eq!(state(pin).pinned, 1);
        // `undo` from place's step goes past the stopped one, to the
        // opening.
        let from = |id: u32| {
            log.entries()
                .iter()
                .find(|entry| entry.id == id)
                .unwrap()
                .from
        };
        assert_eq!(from(second), Some(0));

        // An action that asked both: either's Stop stops the action, and
        // both go.
        let mut log = Log::default();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let action = log.step(
            Some("filter mag is null\nfilter place is null".into()),
            "Keep rows where mag has no value\nKeep rows where place has no value".into(),
            Reply::Counting,
            Origin::Typed,
            1.0,
            both.view(),
        );
        assert_eq!(
            stop(&mut log, &filters, &place),
            Some((action, Vec::new(), true))
        );
        assert_eq!(log.view().entries[1].reply, STOPPED);
        assert_eq!(
            log.current_id(),
            log.view().entries.first().map(|entry| entry.id)
        );
        // A view whose rows the filter is (a group's "Show rows") keeps its
        // opening: the workbench closes that view instead.
        let mut by_place = open.clone();
        by_place.add_filter(place.clone()).unwrap();
        log.opened(
            1,
            0,
            Some("rows place is null".into()),
            "Show rows".into(),
            Reply::Counting,
            Origin::Click,
            2.0,
            by_place.view(),
        );
        assert_eq!(log.filter_step(std::slice::from_ref(&place), &place), None);

        // A step that did more than add filters (one cleared, a sort set)
        // can't be taken out of the steps after it: the workbench stops
        // the whole build.
        let mut log = Log::default();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        log.step(
            Some("filter mag is null".into()),
            "Keep rows where mag has no value".into(),
            Reply::of(&by_mag),
            Origin::Typed,
            1.0,
            by_mag.view(),
        );
        let mut swapped = by_place.clone();
        log.step(
            Some("clear filter mag\nfilter place is null".into()),
            "Clear the filter on mag\nKeep rows where place has no value".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            swapped.view(),
        );
        let step = log
            .filter_step(std::slice::from_ref(&place), &place)
            .unwrap();
        assert!(!step.only_adds);
        swapped.add_filter(mag.clone()).unwrap();
        swapped.set_sort(Some((2, crate::filter::Direction::Asc)));
        log.step(
            Some("filter mag is null\nsort place".into()),
            "Keep rows where mag has no value\nSort by place".into(),
            Reply::Counting,
            Origin::Typed,
            3.0,
            swapped.view(),
        );
        let step = log.filter_step(&swapped.view().filters, &mag).unwrap();
        assert!(!step.only_adds);
        // Nothing changed until it's stopped.
        assert!(
            log.view()
                .entries
                .iter()
                .all(|entry| entry.reply != STOPPED)
        );
    }

    #[test]
    fn a_step_after_a_failed_filter_keeps_its_own() {
        use crate::filter::{Filter, Op, Values};

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let mut filtered = open.clone();
        filtered
            .add_filter(Filter {
                period: None,
                column: "mag".into(),
                op: Op::IsNull,
                value: Values::None,
            })
            .unwrap();
        let filter = log.step(
            Some("filter mag is null".into()),
            "Keep rows where mag has no value".into(),
            Reply::Counting,
            Origin::Typed,
            1.0,
            filtered.view(),
        );
        let mut pinned = filtered.clone();
        pinned.pin(2).unwrap();
        let pin = log.step(
            Some("pin place".into()),
            "Pin place".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            pinned.view(),
        );
        // The filter fails; the pin keeps its step over the file's rows.
        log.failed(&[filter], "Couldn't filter: DuckDB is full.");
        let mut kept = open.clone();
        kept.pin(2).unwrap();
        log.rebase(pin, &[], None, Reply::of(&kept));
        assert_eq!(log.current_id(), Some(pin));
        assert_eq!(log.current().unwrap().view, Some(kept.view()));
        assert_eq!(log.current().unwrap().reply, Reply::of(&kept));
        // Undo from the pin goes past the refused filter, to the opening.
        assert_eq!(log.undo_target().unwrap().index, 0);
    }

    #[test]
    fn a_run_of_resizes_is_one_entry() {
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let drawn = [120.0, 80.0, 160.0, 80.0];
        let first = widened(&open, 2, 200.0);
        log.table_changed(&open, &first, &drawn, 1.0);
        let second = widened(&first, 2, 240.0);
        log.table_changed(&first, &second, &[120.0, 80.0, 200.0, 80.0], 2.0);
        assert_eq!(words(&log)[1..], ["Widened place to 240 px"]);
        assert_eq!(log.current().unwrap().view, Some(second.view()));
        // Another column starts another entry; back to the first, the same.
        let other = widened(&second, 1, 60.0);
        log.table_changed(&second, &other, &drawn, 3.0);
        let again = widened(&other, 2, 100.0);
        log.table_changed(&other, &again, &[120.0, 60.0, 240.0, 80.0], 4.0);
        assert_eq!(
            words(&log)[1..],
            [
                "Widened place to 240 px",
                "Narrowed mag to 60 px",
                "Narrowed place to 100 px"
            ]
        );
        // After going back, a resize of the last entry's column is new.
        let target = log.undo_target().unwrap();
        log.go(&target);
        log.table_changed(&other, &widened(&other, 2, 300.0), &drawn, 5.0);
        assert_eq!(log.entries().len(), 5);
    }

    #[test]
    fn a_question_is_answered_in_its_entry_and_undo_passes_over_it() {
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let mut pinned = open.clone();
        pinned.pin(2).unwrap();
        let pin = log.step(
            Some("pin place".into()),
            "Pin place".into(),
            Reply::of(&pinned),
            Origin::Typed,
            1.0,
            pinned.view(),
        );
        let asked = log.note(
            Some("top place".into()),
            "The 5 most common values of place".into(),
            Reply::Asking("Reading the most common values of place…".into()),
            Origin::Typed,
            2.0,
        );
        let entry = &log.view().entries[2];
        assert_eq!(entry.reply_kind, "asking");
        assert!(!entry.back);
        log.settle(
            asked,
            Reply::Found(crate::catalog::Answer {
                text: "All 2 values · 3 rows in view".into(),
                values: vec![crate::catalog::TopValue {
                    value: "Alaska".into(),
                    count: "2".into(),
                    share: "66.7%".into(),
                }],
            }),
        );
        let entry = &log.view().entries[2];
        assert_eq!(
            (entry.reply.as_str(), entry.reply_kind),
            ("All 2 values · 3 rows in view", "answer")
        );
        assert_eq!(entry.values[0].value, "Alaska");
        // The answer changed no view: the pin is current, and undo goes
        // from it to the opening.
        assert_eq!(log.current_id(), Some(pin));
        assert_eq!(log.undo_target().unwrap().index, 0);
    }

    /// A parked view's Stop of a build `undo` asked says its step for that
    /// view while another is shown (`Workbench::stop_filter`): the step is
    /// that view's, current there and taken from its own current entry,
    /// and the shown view's current entry stays.
    #[test]
    fn a_step_for_a_view_not_shown_is_that_views() {
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let other = file();
        let opened = log.opened(
            1,
            ALL_ROWS,
            None,
            "New view of all rows".into(),
            Reply::of(&other),
            Origin::Click,
            1.0,
            other.view(),
        );
        log.show(ALL_ROWS);
        let first = log.current_id();
        // The step, for view 1, with All rows shown.
        let shown = log.shown();
        log.show(1);
        let stopped = log.step(
            None,
            "Stopped going back: the rows stayed as they were".into(),
            Reply::of(&other),
            Origin::Click,
            2.0,
            other.view(),
        );
        log.show(shown);
        assert_eq!(log.shown(), ALL_ROWS);
        assert_eq!(log.current_id(), first);
        assert_eq!(log.current_of(1).map(|entry| entry.id), Some(stopped));
        let entry = log.entries().last().unwrap();
        assert_eq!(entry.view_id, 1);
        // Taken from view 1's opening, so `undo` there goes back to it.
        log.show(1);
        assert_eq!(log.entries()[1].id, opened);
        assert_eq!(log.undo_target().map(|target| target.index), Some(1));
    }

    #[test]
    fn one_list_across_views_and_undo_in_each() {
        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let pinned = arranged(&[1, 0, 2, 3], 1);
        let pin = log.step(
            Some("pin mag".into()),
            "Pin mag".into(),
            Reply::of(&pinned),
            Origin::Typed,
            1.0,
            pinned.view(),
        );
        // `group place` opens view 1, from All rows.
        let grouped = file();
        let group = log.opened(
            1,
            ALL_ROWS,
            Some("group place".into()),
            "Group by place".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            grouped.view(),
        );
        assert_eq!(log.shown(), 1);
        assert_eq!(log.current_id(), Some(group));
        let sorted = arranged(&[0, 1, 2, 3], 0);
        let sort = log.step(
            Some("sort mag".into()),
            "Sort by mag".into(),
            Reply::of(&sorted),
            Origin::Typed,
            3.0,
            sorted.view(),
        );
        assert_eq!(log.entries()[3].view_id, 1);
        // Back in All rows, its own current entry is the pin.
        log.show(ALL_ROWS);
        assert_eq!(log.current_id(), Some(pin));
        assert_eq!(log.view().current, Some(pin));
        assert_eq!(log.current_of(1).map(|entry| entry.id), Some(sort));
        // A step in All rows goes from the pin, not from the grouped view.
        assert_eq!(log.undo_target().unwrap().index, 0);
        // In the grouped view, undo goes back through its own steps, then
        // closes it.
        log.show(1);
        let target = log.undo_target().unwrap();
        assert_eq!(target.view_id, 1);
        log.go(&target);
        assert_eq!(log.current_id(), Some(group));
        assert_eq!(
            log.undo(),
            Some(Undo::Close {
                view: 1,
                to: ALL_ROWS,
                words: "Group by place".into()
            })
        );
        log.close_view(1);
        log.show(ALL_ROWS);
        assert_eq!(log.current_id(), Some(pin));
        // Its entries stay, with no way back.
        let entries = log.view().entries;
        assert_eq!(entries.len(), 4);
        assert!(!entries[2].back && !entries[3].back);
        assert_eq!(entries[3].view, 1);
        assert!(log.back_target(sort).is_none());
        // The way back on another view's entry shows that view.
        let other = log.opened(
            2,
            ALL_ROWS,
            None,
            "Duplicate All rows".into(),
            Reply::of(&open),
            Origin::Click,
            4.0,
            open.view(),
        );
        log.show(ALL_ROWS);
        let target = log.back_target(other).unwrap();
        log.go(&target);
        assert_eq!(log.shown(), 2);
        assert_eq!(log.current_id(), Some(other));
        // A note that opened a view once answered (`duplicates`) is that
        // view's first entry, where it is in the list.
        log.show(ALL_ROWS);
        let asked = log.note(
            Some("duplicates place".into()),
            "Find the repeated values of place".into(),
            Reply::Asking("Finding…".into()),
            Origin::Typed,
            5.0,
        );
        log.adopt(
            asked,
            3,
            ALL_ROWS,
            open.view(),
            Reply::Answer("2 values repeat".into()),
        );
        log.show(3);
        assert_eq!(log.current_id(), Some(asked));
        assert!(matches!(
            log.undo(),
            Some(Undo::Close {
                view: 3,
                to: ALL_ROWS,
                ..
            })
        ));
        assert!(
            log.view()
                .entries
                .iter()
                .any(|entry| entry.id == asked && entry.back && entry.view == 3)
        );
        // At the file's opening there's nothing to undo.
        log.show(ALL_ROWS);
        let target = log.undo_target().unwrap();
        log.go(&target);
        assert_eq!(log.undo(), None);
    }
}
