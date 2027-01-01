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
    /// Tycho's own: DuckDB stopped and was started again. No step, and
    /// nothing a visitor did.
    Tycho,
    /// A link: a file from a URL it named, after the visitor's press, or
    /// the view it carried, opened as its file's columns were known.
    Link,
    /// Views kept on this device, brought back as their file opened: no
    /// step, and nothing the visitor did then.
    Device,
    /// Another tab of this file's kept views: a change made there and
    /// taken here, no step (`crate::written::merge`).
    Tab,
}

impl Origin {
    /// The page's word for it (as it serializes); none for a word it
    /// doesn't know, which the page's call refuses.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word {
            "drop" => Self::Drop,
            "pick" => Self::Pick,
            "sample" => Self::Sample,
            "typed" => Self::Typed,
            "pasted" => Self::Pasted,
            "click" => Self::Click,
            "tycho" => Self::Tycho,
            "link" => Self::Link,
            "device" => Self::Device,
            "tab" => Self::Tab,
            _ => return None,
        })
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
    /// the file's. A pivot's `groups`: its rows are groups, and its
    /// columns its spread columns alone, as the views list counts them
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-07).
    Rows {
        rows: u64,
        of: Option<u64>,
        columns: usize,
        groups: bool,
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
            columns: view.spread_columns().unwrap_or(view.columns().len()),
            groups: view.spread_columns().is_some(),
        }
    }

    /// The rows in view, `shown` of `view`'s file (none: every row).
    pub fn shown(view: &Controller, shown: Option<u64>) -> Self {
        match shown {
            Some(rows) => Self::Rows {
                rows,
                of: Some(view.view().source.rows),
                columns: view.spread_columns().unwrap_or(view.columns().len()),
                groups: view.spread_columns().is_some(),
            },
            None => Self::of(view),
        }
    }

    /// Its words in the log.
    pub fn text(&self) -> String {
        match self {
            Self::Rows {
                rows,
                of,
                columns,
                groups,
            } => format!(
                "{}{} {}{} · {} column{}",
                format_count(*rows),
                of.map_or(String::new(), |of| format!(" of {}", format_count(of))),
                if *groups { "group" } else { "row" },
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
    /// A view's start, brought back from the device ([`Log::start`]):
    /// never drawn.
    Start,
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
    /// What a CSV's opening says of how it was read, a line each with its
    /// button (`crate::read::Opening::said`); none for any other entry.
    pub said: Vec<crate::read::Said>,
    /// A step that read the file again (`read`): what it changed of the
    /// reading, and what it says beside its rows.
    pub read: Option<ReadStep>,
    /// An export's lines under its reply: the values its file has written
    /// as text (`crate::export::Said::lines`).
    pub wrote: Vec<String>,
    /// What leads its reply: a sheet's opening says which sheet before its
    /// rows ("Opened the sheet Orders, 1 of 4"). Empty for any other.
    lead: String,
    /// Which of a workbook's sheets it was taken on, by how many were
    /// opened before it ([`Log::sheet`]): 0 for any other file's.
    sheet: u32,
}

/// A `read` step: the corrections before and after it, for `undo` to set
/// back what it changed, and its lines
/// (`crate::read::read_lines`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReadStep {
    pub before: crate::read::Corrections,
    pub after: crate::read::Corrections,
    pub lines: Vec<String>,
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
    /// The current entry read the file again: what it changed of the
    /// reading (from `before` to `after`) is set back, another whole
    /// read, then `target`'s state is given back.
    Read {
        target: Box<Target>,
        before: crate::read::Corrections,
        after: crate::read::Corrections,
    },
    /// The shown view's first step opened it: it closes, and `to`, the
    /// view it came from, is shown. `words` are the step's.
    Close {
        view: ViewId,
        to: ViewId,
        words: String,
    },
    /// The shown view's start here is another tab's version of it: undo
    /// it there (`crate::written::merge::UNDO_THERE`).
    There,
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
    /// Its way back reads the file again: a CSV's, read otherwise then.
    pub rereads: bool,
    /// The view its step was taken in.
    pub view: ViewId,
    /// A CSV's opening's lines, each with its button.
    pub said: Vec<crate::read::Said>,
    /// A read again's lines: what changed, what each view lost, where it
    /// stopped.
    pub read: Vec<String>,
    /// An export's lines: the values its file has written as text.
    pub wrote: Vec<String>,
    /// An export's entry whose stored copy is kept: its "Save again"
    /// saves it from there (`Log::keep`), and this note says for how long
    /// (`crate::export::COPY_KEPT`).
    pub save_again: Option<&'static str>,
}

/// The log as the page draws it, compared by its revision.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct LogView {
    #[serde(skip)]
    pub revision: u64,
    pub entries: Rc<Vec<EntryView>>,
    /// The entry that opened what is shown: the file's, or the sheet's of a
    /// workbook. A new one is another table: what the page had open over the
    /// one before (find's bar, an editor) closes.
    pub opening: Option<u32>,
    pub current: Option<u32>,
    /// What the current entry's Undo takes back, and what it costs, in
    /// words ([`Log::undo_words`]); none where there is nothing to undo.
    pub undo: Option<String>,
}

impl PartialEq for LogView {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
    }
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
    /// The export's entry whose stored copy is kept, for "Save again".
    kept: Option<u32>,
    /// The corrections the open CSV is read with, or being read with
    /// ([`Log::set_reading`]).
    reading: crate::read::Corrections,
    /// How many sheets of the open workbook were opened after its first
    /// ([`Log::open_sheet`]). An entry of an earlier one is a record: every
    /// sheet's views are numbered from "All rows" again, so it has no way
    /// back, and nothing said of a view since is its.
    sheet: u32,
}

impl Log {
    /// Starts again with a file's opening: `open <name>`, as a record.
    pub fn open(&mut self, name: &str, view: &Controller, origin: Origin, at: f64) {
        self.kept = None;
        self.entries.clear();
        self.currents.clear();
        self.closed.clear();
        self.showing = ALL_ROWS;
        self.sheet = 0;
        self.push(
            Some(format!("open {}", quote(name))),
            format!("Opened {}", crate::command::said(name)),
            Reply::of(view),
            origin,
            at,
            Some(view.view()),
        );
    }

    /// Another sheet of the open workbook is shown, or the same one read
    /// anew under another header's row: the log goes on (`docs/DECISIONS.md`,
    /// "Scope", 2026-12-30, "Each sheet remembers its views…"), with the
    /// step that asked for it (`command`, `words`), its reply led by which
    /// sheet opened (`lead`), `view` its "All rows". Every entry before it is
    /// a record from here: no way back, and `undo` stops at this one. Its id.
    pub fn open_sheet(
        &mut self,
        command: Option<String>,
        words: String,
        lead: String,
        view: &Controller,
        origin: Origin,
        at: f64,
    ) -> u32 {
        self.sheet += 1;
        self.currents.clear();
        self.closed.clear();
        self.showing = ALL_ROWS;
        let id = self.next_id;
        self.push(
            command,
            words,
            Reply::of(view),
            origin,
            at,
            Some(view.view()),
        );
        if let Some(pushed) = self.entries.last_mut() {
            pushed.lead = lead;
        }
        self.changed();
        id
    }

    /// The opening's reply is led by `lead`: which sheet of a workbook
    /// opened.
    pub fn lead_opening(&mut self, lead: String) {
        if let Some(opening) = self.entries.first_mut() {
            opening.lead = lead;
            self.changed();
        }
    }

    /// Whether `undo` has nothing to take back only because the sheet shown
    /// was opened by a switch: the shown view's current entry is that
    /// sheet's opening.
    pub fn at_sheet_opening(&self) -> bool {
        self.sheet > 0
            && self.current_index().is_some_and(|index| {
                let current = &self.entries[index];
                current.from.is_none() && current.came_from.is_none()
            })
    }

    /// The open file is read with `reading` from here: an entry of another
    /// reading's way back reads the file again.
    pub fn set_reading(&mut self, reading: crate::read::Corrections) {
        if self.reading != reading {
            self.reading = reading;
            self.changed();
        }
    }

    /// A CSV read on: its rows so far, in every entry's reply that counts
    /// them, since each counts the file's rows (a CSV loading is never
    /// filtered, so every view shows them all) and the opening's was the
    /// first chunk's.
    pub fn set_rows(&mut self, rows: u64) {
        let mut changed = false;
        let sheet = self.sheet;
        for entry in self.entries.iter_mut().filter(|entry| entry.sheet == sheet) {
            if let Reply::Rows {
                rows: counted,
                of: None,
                groups: false,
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
        self.kept = None;
        if !self.entries.is_empty() {
            self.entries.clear();
            self.currents.clear();
            self.closed.clear();
            self.showing = ALL_ROWS;
            self.sheet = 0;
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
        filters: &crate::filter::Filters,
        sort: Option<&crate::filter::SortView>,
        reply: Reply,
    ) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id)
            && let Some(view) = &mut entry.view
        {
            view.filters = filters.clone();
            view.sort = sort.cloned();
            entry.reply = reply;
            self.changed();
        }
    }

    /// A pivot's spread columns, read after its view opened (`landed`, its
    /// controller's state as they landed; `spread`, the same once what was
    /// kept of them was given it): each of `view`'s entries written before
    /// them gains the columns it doesn't name, as they opened (their widths
    /// and formats), so going back to its opening draws them as they opened
    /// rather than at their kinds' widths. Its `of` too, the grouping with
    /// its values, so the entry's state says what the view is; going back
    /// keeps the controller's own (`Controller::restore`).
    ///
    /// **What was kept of the arrangement is given there too,** as it was
    /// to the view (`Opening::settle_spread`), or going back would lose
    /// it: the order and the pin, where they name a spread column, and the
    /// one column shown while there was no other, hidden. **So are the
    /// filters and the sort that name one** (`crate::rows::Rows::take_spread`,
    /// the rule the view's rows take them by), which are the answer: what
    /// the view's rows are told of (`crate::rows::Event::Spread`), none
    /// where nothing kept names one.
    pub fn spread(
        &mut self,
        view: ViewId,
        landed: &crate::view::ViewState,
        spread: &crate::view::ViewState,
    ) -> Option<(crate::filter::Filters, Option<crate::filter::SortView>)> {
        let given: crate::filter::Filters = spread
            .filters
            .iter()
            .filter(|filter| !landed.filters.contains(filter))
            .cloned()
            .collect();
        let sort = spread.sort.clone().filter(|_| spread.sort != landed.sort);
        let arranged = |state: &crate::view::ViewState| -> (Vec<String>, usize) {
            let names = state.columns.iter().map(|column| column.name.clone());
            (names.collect(), state.pinned)
        };
        let rearranged = arranged(landed) != arranged(spread);
        let mut changed = false;
        let sheet = self.sheet;
        for entry in self
            .entries
            .iter_mut()
            .filter(|entry| entry.view_id == view && entry.sheet == sheet)
        {
            let Some(state) = &mut entry.view else {
                continue;
            };
            let named = |name: &str| state.columns.iter().any(|own| own.name == name);
            let missing: Vec<_> = spread
                .columns
                .iter()
                .filter(|column| !named(&column.name))
                .cloned()
                .collect();
            if missing.is_empty() && state.of == spread.of {
                continue;
            }
            let hidden_since = |name: &str| {
                let hidden = |among: &crate::view::ViewState| {
                    among
                        .columns
                        .iter()
                        .find(|c| c.name == name)
                        .map(|c| c.hidden)
                };
                hidden(landed) == Some(false) && hidden(spread) == Some(true)
            };
            let mut shown = state.columns.iter_mut().filter(|column| !column.hidden);
            if let (Some(alone), None) = (shown.next(), shown.next())
                && hidden_since(&alone.name)
            {
                alone.hidden = true;
            }
            state.columns.extend(missing);
            if rearranged {
                let place = |name: &str| spread.columns.iter().position(|c| c.name == name);
                state.columns.sort_by_key(|column| place(&column.name));
                state.pinned = spread.pinned;
            }
            state.of.clone_from(&spread.of);
            let mut rows = crate::rows::Rows::of(state);
            rows.take_spread(&given, sort.as_ref());
            state.filters = rows.filters;
            state.sort = rows.sort;
            changed = true;
        }
        if changed {
            self.changed();
        }
        (!given.is_empty() || sort.is_some()).then_some((given, sort))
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

    /// Entry `id` is an export's, its file's `lines` under its reply.
    pub fn wrote(&mut self, id: u32, lines: Vec<String>) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id)
            && entry.wrote != lines
        {
            entry.wrote = lines;
            self.changed();
        }
    }

    /// Entry `id` is an export's whose stored copy is kept ("Save again"),
    /// or none is: one copy is kept at a time.
    pub fn keep(&mut self, id: Option<u32>) {
        if self.kept != id {
            self.kept = id;
            self.changed();
        }
    }

    /// The export's entry whose stored copy is kept.
    pub fn kept(&self) -> Option<u32> {
        self.kept
    }

    /// View `id`'s start, brought back from the device with `view`, its
    /// state (`docs/DECISIONS.md`, "Scope", 2026-12-19, "Views brought
    /// back…"), or another tab's version of it taken here (`origin`
    /// [`Origin::Tab`]): current there, never drawn, with nothing before
    /// it, so `undo` at it does nothing and says so ([`Undo::There`] for
    /// another tab's), and never closes the view. Entries of the view
    /// before it keep their ways back. The view shown stays the shown
    /// one. Its id, which the view's rows are opened on.
    pub fn start(&mut self, id: ViewId, view: ViewState, origin: Origin) -> u32 {
        let index = self.entries.len();
        // Never drawn: its words are what `undo` back to it says.
        let words = match origin {
            Origin::Tab => "the version from another tab",
            Origin::Link => "the view as the link gave it",
            _ => "the view as kept on this device",
        };
        self.entries.push(Entry {
            id: self.next_id,
            command: None,
            words: words.to_owned(),
            reply: Reply::Counting,
            origin,
            at: now(),
            view: Some(view),
            from: None,
            kind: Kind::Start,
            view_id: id,
            came_from: None,
            said: Vec::new(),
            read: None,
            wrote: Vec::new(),
            lead: String::new(),
            sheet: self.sheet,
        });
        self.set_current(id, index);
        self.next_id += 1;
        self.changed();
        self.next_id - 1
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

    /// Entry `id`, a note, said again as `words` at `at`, where it is still
    /// the log's last drawn entry (a view's start, never drawn, passed
    /// over): whether it was (a burst's line joined), else nothing changes.
    pub fn renote(&mut self, id: u32, words: String, at: f64) -> bool {
        let last = self
            .entries
            .iter_mut()
            .rev()
            .find(|entry| entry.kind != Kind::Start);
        match last {
            Some(entry) if entry.id == id && entry.view.is_none() => {
                entry.words = words;
                entry.at = at;
                self.changed();
                true
            }
            _ => false,
        }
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
            said: Vec::new(),
            read: None,
            wrote: Vec::new(),
            lead: String::new(),
            sheet: self.sheet,
        });
        self.next_id += 1;
        self.changed();
    }

    /// Entry `id` is a step that reads the file again, the reading going
    /// from `before` to `after`.
    pub fn reads(
        &mut self,
        id: u32,
        before: crate::read::Corrections,
        after: crate::read::Corrections,
    ) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.read = Some(ReadStep {
                before,
                after,
                lines: Vec::new(),
            });
            self.changed();
        }
    }

    /// The read of entry `id` never ended: another correction took its
    /// place. It is no step any more, with no way back and nothing for
    /// `undo` to set back: the entry it was taken from is its view's
    /// current again, so the read that replaced it is taken from there.
    /// The corrections before it, which that read starts from.
    pub fn replaced(&mut self, id: u32) -> Option<crate::read::Corrections> {
        let index = self.entries.iter().position(|entry| entry.id == id)?;
        let entry = &mut self.entries[index];
        let read = entry.read.take()?;
        entry.view = None;
        let (view, from) = (entry.view_id, entry.from.take());
        if let Some(from) = from
            && self.currents.contains(&(view, index))
        {
            self.set_current(view, from);
        }
        self.changed();
        Some(read.before)
    }

    /// The read of entry `id` ended: its lines, and the view as the read
    /// left it (what its columns can no longer hold dropped), which is
    /// what the way back to it gives.
    pub fn reread(&mut self, id: u32, lines: Vec<String>, view: Option<ViewState>) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            if let Some(read) = &mut entry.read {
                read.lines = lines;
            }
            if let Some(view) = view {
                entry.view = Some(view);
            }
            self.changed();
        }
    }

    /// What the file's opening says of how it was read: its entry's lines.
    pub fn opening_says(&mut self, said: Vec<crate::read::Said>) {
        // A workbook's sheet's: the first entry taken on it.
        let sheet = self.sheet;
        let opening = self.entries.iter_mut().find(|entry| entry.sheet == sheet);
        if let Some(opening) = opening
            && opening.said != said
        {
            opening.said = said;
            self.changed();
        }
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
                let name = after.typed(index);
                self.step(
                    Some(format!("pin {name}")),
                    format!("Pin {}", after.said(index)),
                    reply,
                    Origin::Click,
                    at,
                    view,
                );
            }
            Some(Moved::Unpin(index)) => {
                let name = after.typed(index);
                self.step(
                    Some(format!("unpin {name}")),
                    format!("Unpin {}", after.said(index)),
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

    /// A pivot's shade switched, its view now `after`: an entry in words,
    /// as a drag's is.
    pub fn shaded(&mut self, after: &Controller, at: f64) {
        let words = match after.shade() {
            crate::view::Shade::Size => "Shade the cells by their size",
            crate::view::Shade::None => "Stop shading the cells",
        };
        self.step(
            None,
            words.into(),
            Reply::of(after),
            Origin::Click,
            at,
            after.view(),
        );
    }

    /// Where `undo` goes in the shown view: the entry its current one was
    /// taken from. None if there's none (the opening is current, or a
    /// view's first step, which [`Log::undo`] closes).
    pub fn undo_target(&self) -> Option<Target> {
        match self.undo()? {
            Undo::To(target) | Undo::Read { target, .. } => Some(*target),
            Undo::Close { .. } | Undo::There => None,
        }
    }

    /// What `undo` does in the shown view: the state its current entry
    /// was taken from, or, for the step that opened it, the view closed.
    /// None at the file's opening.
    pub fn undo(&self) -> Option<Undo> {
        let current = &self.entries[self.current_index()?];
        match (current.from, current.came_from) {
            (Some(from), _) => {
                let target = Box::new(self.target(from)?);
                Some(match &current.read {
                    Some(read) => Undo::Read {
                        target,
                        before: read.before.clone(),
                        after: read.after.clone(),
                    },
                    None => Undo::To(target),
                })
            }
            (None, Some(to)) => Some(Undo::Close {
                view: current.view_id,
                to,
                words: current.words.clone(),
            }),
            (None, None) if current.kind == Kind::Start && current.origin == Origin::Tab => {
                Some(Undo::There)
            }
            (None, None) => None,
        }
    }

    /// What `undo` takes back in the shown view, for the current entry's
    /// button: its step's words, and what it costs where that's more than
    /// the view's rows (the file read again, the view closed). None where
    /// it would do nothing here.
    fn undo_words(&self) -> Option<String> {
        let undo = self.undo()?;
        let words = self.entries[self.current_index()?]
            .words
            .replace('\n', ", ");
        Some(match undo {
            Undo::To(_) => format!("Undo: {words}"),
            Undo::Read { before, after, .. } => {
                if self.reading.set_back(&before, &after) == self.reading {
                    format!("Undo: {words}")
                } else {
                    format!("Undo: {words}. The file is read again.")
                }
            }
            Undo::Close { .. } => format!("Undo: {words}. Its view closes."),
            Undo::There => return None,
        })
    }

    /// Whether `view`'s state is of another reading of the file than the
    /// one it has: its way back reads the file again.
    fn rereads(&self, view: &ViewState) -> bool {
        let then = view.source.read.clone().unwrap_or_default();
        !then.said_since(&self.reading).is_empty()
    }

    /// Where the way back on entry `id` goes. None if it has no state, its
    /// view is closed, or it isn't this file's.
    pub fn back_target(&self, id: u32) -> Option<Target> {
        self.target(self.entries.iter().position(|entry| entry.id == id)?)
    }

    fn target(&self, index: usize) -> Option<Target> {
        let entry = &self.entries[index];
        if self.closed.contains(&entry.view_id) || entry.sheet != self.sheet {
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

    /// A sort's step taken in view `view`, shown or not, whose controller
    /// has it already (a header arrow's press, or a sort's Stop that is
    /// the visitor's own step, `crate::rows::Machine::sort_step`): "Clear
    /// the sort", or "Sort by *column*". Its id.
    pub fn sorted(&mut self, view: ViewId, controller: &Controller, at: f64) -> u32 {
        let (command, words) = sort_words(controller, controller.sort());
        let showing = std::mem::replace(&mut self.showing, view);
        let id = self.step(
            Some(command),
            words,
            Reply::Counting,
            Origin::Click,
            at,
            controller.view(),
        );
        self.showing = showing;
        id
    }

    /// A header arrow's press refused whole, before any build: its words
    /// and `why`, from view `view`, no way back. `next` holds its sort.
    pub fn sort_refused(&mut self, view: ViewId, next: &Controller, why: String, at: f64) {
        let (command, words) = sort_words(next, next.sort());
        let showing = std::mem::replace(&mut self.showing, view);
        self.note(Some(command), words, Reply::Error(why), Origin::Click, at);
        self.showing = showing;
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
                    Said::GoingBackStopped => Reply::Answer(BACK_STOPPED.into()),
                    Said::GoingBackFailed => Reply::Answer(BACK_FAILED.into()),
                    Said::Unmade => Reply::Answer(UNMADE.into()),
                };
                self.settle(*entry, reply);
            }
            Effect::Ended { entry, how } => match how {
                End::Stopped => self.stopped(&[*entry]),
                End::Failed(why) => self.failed(&[*entry], &with.failed.words(why)),
                End::Unsorted(why) => self.failed(&[*entry], &Building::Copy.words(why)),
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
                let words = self.added_words(step);
                let mut state = with.controller.view();
                state.filters.clone_from(&rows.filters);
                state.sort.clone_from(&rows.sort);
                let reply = Reply::shown(with.controller, *count);
                self.add(*id, *again, *from, words, reply, state, with);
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
        self.push(None, words, reply, Origin::Click, with.at, Some(state));
        if let (Some((from, came_from)), Some(last)) = (taken, self.entries.last_mut()) {
            last.from = from;
            last.came_from = came_from;
        }
        self.showing = showing;
    }

    /// The words of a step a view's rows added, which no command writes.
    fn added_words(&self, step: &crate::rows::Added) -> String {
        use crate::rows::Added;

        match step {
            Added::StoppedBack => STOPPED_BACK.to_owned(),
            Added::CouldntGoBack { to, why } => {
                let named = self
                    .entries
                    .iter()
                    .find(|entry| entry.id == *to)
                    .map(|entry| lowercase_first(&entry.words.replace('\n', ", ")))
                    .unwrap_or_default();
                format!("Couldn't go back to {named}: {why}. The rows stayed as they were")
            }
            Added::CouldntKeepSort { sort, why } => format!(
                "Couldn't keep the sort by {}: {why}. The rows are unsorted",
                crate::command::said(&sort.column)
            ),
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
        let kept = self.kept;
        let undo = self.undo_words();
        self.shown
            .borrow_mut()
            .get_or_insert_with(|| LogView {
                revision,
                opening: entries
                    .iter()
                    .find(|entry| entry.sheet == self.sheet)
                    .map(|entry| entry.id),
                entries: Rc::new(
                    entries
                        .iter()
                        .filter(|entry| entry.kind != Kind::Start)
                        .map(|entry| EntryView {
                            id: entry.id,
                            command: entry.command.clone(),
                            words: entry.words.clone(),
                            reply: match &*entry.lead {
                                "" => entry.reply.text(),
                                lead => format!("{lead} · {}", entry.reply.text()),
                            },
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
                            back: entry.view.is_some()
                                && entry.sheet == self.sheet
                                && !closed.contains(&entry.view_id),
                            rereads: entry.view.as_ref().is_some_and(|view| self.rereads(view)),
                            view: entry.view_id,
                            // A line of another sheet's opening is a
                            // record: its press would act on this one.
                            said: match entry.sheet == self.sheet {
                                true => entry.said.clone(),
                                false => entry
                                    .said
                                    .iter()
                                    .map(|said| crate::read::Said {
                                        button: "",
                                        action: "",
                                        ..said.clone()
                                    })
                                    .collect(),
                            },
                            read: entry
                                .read
                                .as_ref()
                                .map(|read| read.lines.clone())
                                .unwrap_or_default(),
                            wrote: entry.wrote.clone(),
                            save_again: (kept == Some(entry.id))
                                .then_some(crate::export::COPY_KEPT),
                        })
                        .collect(),
                ),
                current,
                undo,
            })
            .clone()
    }
}

/// A hide or a show the table made, as the commands write it (`hide a, b`,
/// "Hide a and b"); both at once in words alone. None if no flag changed.
fn hid(before: &Controller, after: &Controller) -> Option<(Option<String>, String)> {
    let names = |hidden: bool, write: &dyn Fn(usize) -> String| -> Vec<String> {
        after
            .order()
            .iter()
            .filter(|&&index| {
                before.is_hidden(index) != after.is_hidden(index)
                    && after.is_hidden(index) == hidden
            })
            .map(|&index| write(index))
            .collect()
    };
    let typed = |index| after.typed(index);
    let said = |index| after.said(index);
    let (hidden, shown) = (names(true, &typed), names(false, &typed));
    let spoken = |hidden: bool| {
        let names = names(hidden, &said);
        list(names.iter().map(String::as_str), "and")
    };
    match (hidden.is_empty(), shown.is_empty()) {
        (true, true) => None,
        (false, true) => Some((
            Some(format!("hide {}", hidden.join(", "))),
            format!("Hide {}", spoken(true)),
        )),
        (true, false) => Some((
            Some(format!("show {}", shown.join(", "))),
            format!("Show {}", spoken(false)),
        )),
        (false, false) => Some((
            None,
            format!("Hid {}; showed {}", spoken(true), spoken(false)),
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
    let name = view.said(index);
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
    let name = |index: usize| after.said(index);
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
/// A step's reply on a view whose task couldn't make its rows: nothing was
/// counted, so no number is said.
pub const UNMADE: &str = "Not counted: this view's rows couldn't be made.";
/// The reply of a step the way back went to, counting, when that going
/// back's build was stopped: left as it was, its way back tries again.
pub const BACK_STOPPED: &str = "Not counted: going back to it stopped.";
/// The same, when that going back's build failed or was refused.
pub const BACK_FAILED: &str = "Not counted: couldn't go back to it.";

/// A sort's command and its words, as a click's step says them; none
/// clears it.
fn sort_words(
    view: &Controller,
    sort: Option<(usize, crate::filter::Direction)>,
) -> (String, String) {
    match sort {
        Some((index, direction)) => {
            let column = &view.columns()[index];
            let name = view.typed(index);
            (
                format!("sort {name} {}", direction.as_str()),
                format!(
                    "Sort by {}, {}",
                    view.said(index),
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
/// was built, as its entry says it.
pub const NOT_COUNTED: &str = "Not counted: a later step changed the filters first.";

/// A step whose build was stopped before it was in, as its entry says it.
pub const STOPPED: &str = "Stopped before it was built: the rows stayed as they were";

#[cfg(test)]
mod tests {
    use seiza_duckdb::sql::ColumnInfo;

    use super::*;

    #[test]
    fn only_the_bars_commands_cancel_a_question() {
        assert!(Origin::named("typed").unwrap().from_the_bar());
        assert!(Origin::named("pasted").unwrap().from_the_bar());
        for word in ["click", "drop", "pick", "sample"] {
            assert!(!Origin::named(word).unwrap().from_the_bar(), "{word}");
        }
    }

    /// Every origin reads back from the word it's written as, and a word
    /// it doesn't know is none, never a default.
    #[test]
    fn an_origin_is_named_as_it_serializes() {
        use Origin::*;
        for origin in [Drop, Pick, Sample, Typed, Pasted, Click, Tycho, Link] {
            let word = serde_json::to_value(origin).unwrap();
            assert_eq!(Origin::named(word.as_str().unwrap()), Some(origin));
        }
        assert_eq!(Origin::named("Typed"), None);
        assert_eq!(Origin::named(""), None);
    }
    use crate::view::{SourceKind, SourceView};

    fn file() -> Controller {
        Controller::of_file(
            SourceView {
                kind: SourceKind::Csv,
                name: "quakes.csv".into(),
                rows: 1_204,
                read: None,
                sheet: None,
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
        assert_eq!(entry.words, r#"Opened "quakes.csv""#);
        assert_eq!(entry.reply, "1,204 rows · 4 columns");
        assert_eq!(entry.origin, Origin::Drop);
        assert!(entry.back);
        assert_eq!(view.current, Some(entry.id));
        // A CSV's opening says how it was read, in its entry; the same
        // lines said again change nothing.
        assert!(entry.said.is_empty());
        let said = vec![crate::read::Said {
            column: "postal_code".into(),
            text: "is read as text: its values start with zeros (02134).".into(),
            button: "Read it as numbers…",
            action: "numbers",
        }];
        log.opening_says(said.clone());
        let revision = log.view().revision;
        assert_eq!(log.view().entries[0].said, said);
        log.opening_says(said);
        assert_eq!(log.view().revision, revision);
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

    /// A workbook's log goes on as another sheet opens: what came before is
    /// a record, with no way back and none of the new sheet's rows, and
    /// `undo` stops at the sheet's own opening.
    #[test]
    fn a_sheet_opened_goes_on_with_the_log_and_ends_what_came_before() {
        let mut log = Log::default();
        log.open("b.xlsx", &file(), Origin::Drop, 1.0);
        log.lead_opening("Opened the sheet \"Orders\", 1 of 2".into());
        let pinned = arranged(&[1, 0, 2, 3], 1);
        log.step(
            Some("pin mag".into()),
            "Pin mag".into(),
            Reply::of(&pinned),
            Origin::Typed,
            2.0,
            pinned.view(),
        );
        assert!(log.undo().is_some() && !log.at_sheet_opening());
        let first = log.entries()[0].id;
        let before = log.view().entries[0].reply.clone();
        assert!(
            before.starts_with("Opened the sheet \"Orders\", 1 of 2 · "),
            "{before}"
        );
        // The first sheet's line has its press while it is the one shown.
        let pressed = vec![crate::read::Said {
            column: "amount".into(),
            text: "is text.".into(),
            button: "Read it as numbers…",
            action: "numbers",
        }];
        log.opening_says(pressed.clone());
        assert_eq!(log.view().entries[0].said, pressed);
        assert_eq!(log.view().opening, Some(first));
        let id = log.open_sheet(
            Some("read sheet \"March\"".into()),
            "Open the sheet \"March\"".into(),
            "Opened the sheet \"March\", 2 of 2".into(),
            &file(),
            Origin::Typed,
            3.0,
        );
        let view = log.view();
        assert_eq!(view.entries.len(), 3);
        assert_eq!(view.entries[2].id, id);
        assert_eq!(
            view.entries[2].command.as_deref(),
            Some("read sheet \"March\"")
        );
        assert!(
            view.entries[2]
                .reply
                .starts_with("Opened the sheet \"March\", 2 of 2 · ")
        );
        let back: Vec<bool> = view.entries.iter().map(|entry| entry.back).collect();
        assert_eq!(back, [false, false, true]);
        assert_eq!(log.back_target(first), None);
        assert_eq!(log.undo(), None);
        assert!(log.at_sheet_opening());
        // What the sheet's opening says, and its rows as they are read, are
        // its own entry's.
        let said = vec![crate::read::Said {
            column: String::new(),
            text: "4 blank rows are left out.".into(),
            button: "",
            action: "",
        }];
        log.opening_says(said.clone());
        log.set_rows(99);
        let view = log.view();
        // The earlier sheet's line is a record: its words, and no press.
        let record = &view.entries[0].said[0];
        assert_eq!(
            (&*record.column, &*record.text, record.button, record.action),
            ("amount", "is text.", "", "")
        );
        assert_eq!(view.entries[2].said, said);
        assert_eq!(view.entries[0].reply, before);
        assert!(
            view.entries[2].reply.contains("99 rows"),
            "{}",
            view.entries[2].reply
        );
        assert_eq!(view.opening, Some(id));
        // A step on it is taken back to its opening, and no further.
        log.step(
            Some("pin mag".into()),
            "Pin mag".into(),
            Reply::of(&pinned),
            Origin::Typed,
            4.0,
            pinned.view(),
        );
        assert!(!log.at_sheet_opening());
        let Some(Undo::To(target)) = log.undo() else {
            panic!("a step to take back");
        };
        log.go(&target);
        assert_eq!(log.undo(), None);
        assert!(log.at_sheet_opening());
        // No file, no log, and no sheet's.
        log.clear();
        assert!(log.view().entries.is_empty() && log.view().opening.is_none());
        log.note(
            None,
            "x".into(),
            Reply::Error("no".into()),
            Origin::Typed,
            4.5,
        );
        assert_eq!(log.view().opening, Some(log.entries()[0].id));
        // Another file starts it over.
        log.open("c.csv", &file(), Origin::Drop, 5.0);
        assert!(!log.at_sheet_opening());
        assert!(log.view().entries[0].back);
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
                r#"Moved "place" after "time""#,
                r#"Moved "place" and "depth" to the start"#,
                r#"Pin "depth""#,
                r#"Unpin "depth""#,
                r#"Moved "time" after "mag", none pinned"#,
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
        assert_eq!(entry.words, r#"Hide "time" and "place""#);
        assert_eq!(entry.origin, Origin::Click);
        assert_eq!(entry.view, Some(after.view()));
        // Its way back is the opening's state.
        assert_eq!(log.undo_target().unwrap().view, before.view());
        let mut both = after.clone();
        both.show(0).unwrap();
        both.hide(1).unwrap();
        log.table_changed(&after, &both, &[], 2.0);
        assert_eq!(log.current().unwrap().command, None);
        assert_eq!(log.current().unwrap().words, r#"Hid "mag"; showed "time""#);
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
        assert_eq!(entry.words, r#"Sort by "time", newest first"#);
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
            let state = self.log.current().unwrap().view.clone().unwrap();
            assert_eq!(crate::rows::Rows::of(&state), self.rows());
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
            filters: crate::filter::Filters::new(),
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
        world.send(crate::rows::Event::StopSort { refused: None });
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
            Some(r#"Opened "quakes.csv""#.into())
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

    /// A filter's failure falls back to a step whose sort was refused
    /// already: that step is answered of its sort, not of the filter.
    #[test]
    fn a_sort_refused_before_is_said_of_the_sort_when_a_filter_fails() {
        let filtered = |column: &str, sort: &str| crate::rows::Rows {
            filters: vec![crate::filter::Filter {
                column: column.into(),
                period: None,
                op: crate::filter::Op::NotNull,
                value: crate::filter::Values::None,
            }]
            .into(),
            ..sorted(sort)
        };
        let mut world = Carried::file();
        let both = world.step("Filter mag, sort by place", &filtered("mag", "place"));
        let clear = world.step("Clear the filter", &sorted("place"));
        let other = world.step("Filter place, sort by mag", &filtered("place", "mag"));
        let again = world.step("Sort by place", &sorted("place"));
        world.failed("it needs about 2,040 MiB");
        assert_eq!(
            world.reply(again),
            "Couldn't sort: it needs about 2,040 MiB."
        );
        world.failed("DuckDB's memory is full");
        assert_eq!(
            world.reply(other),
            "Couldn't filter: DuckDB's memory is full."
        );
        assert_eq!(
            world.reply(both),
            "Couldn't sort: it needs about 2,040 MiB."
        );
        assert_eq!(world.log.current_id(), Some(clear));
        assert_eq!(world.rows(), crate::rows::Rows::default());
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
            }]
            .into(),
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
        }]
        .into();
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
            r#"Couldn't keep the sort by "place": it needs about 2,040 MiB. The rows are unsorted"#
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
        world.send(crate::rows::Event::StopSort { refused: None });
        assert_eq!(world.log.shown(), 1);
        assert_eq!(world.log.current_id(), Some(other));
        let added = world.log.current_of(ALL_ROWS).unwrap();
        assert_eq!(added.words, STOPPED_BACK);
        assert_eq!(added.view_id, ALL_ROWS);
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
        log.rebase(pin, &crate::filter::Filters::new(), None, Reply::of(&kept));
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
        assert_eq!(words(&log)[1..], [r#"Widened "place" to 240 px"#]);
        assert_eq!(log.current().unwrap().view, Some(second.view()));
        // Another column starts another entry; back to the first, the same.
        let other = widened(&second, 1, 60.0);
        log.table_changed(&second, &other, &drawn, 3.0);
        let again = widened(&other, 2, 100.0);
        log.table_changed(&other, &again, &[120.0, 60.0, 240.0, 80.0], 4.0);
        assert_eq!(
            words(&log)[1..],
            [
                r#"Widened "place" to 240 px"#,
                r#"Narrowed "mag" to 60 px"#,
                r#"Narrowed "place" to 100 px"#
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

    #[test]
    fn a_view_brought_back_starts_where_it_was_kept_and_undo_never_closes_it() {
        use crate::filter::{Filter, Op, Value, Values};

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let opening = log.current_id().unwrap();
        let mut kept = open.clone();
        kept.add_filter(Filter {
            period: None,
            column: "mag".into(),
            op: Op::Gt,
            value: Values::One(Value::Number(5.into())),
        })
        .unwrap();
        // All rows brought back filtered, and a view of its own: each a
        // start, never drawn, the shown view still All rows.
        let all = log.start(ALL_ROWS, kept.view(), Origin::Device);
        let other = log.start(3, kept.view(), Origin::Device);
        log.note(
            None,
            "2 views brought back from this device".into(),
            Reply::Answer(String::new()),
            Origin::Device,
            1.0,
        );
        assert_eq!(log.shown(), ALL_ROWS);
        assert_eq!(log.current_id(), Some(all));
        let drawn: Vec<u32> = log.view().entries.iter().map(|entry| entry.id).collect();
        assert!(drawn.contains(&opening) && !drawn.contains(&all) && !drawn.contains(&other));
        // `undo` at a start does nothing, in All rows and in the other.
        assert_eq!(log.undo(), None);
        log.show(3);
        assert_eq!(log.current_id(), Some(other));
        assert_eq!(log.undo(), None);
        // A step after it goes back to it, as to any entry.
        log.step(
            Some("clear".into()),
            "Cleared".into(),
            Reply::of(&open),
            Origin::Typed,
            2.0,
            open.view(),
        );
        let Some(Undo::To(target)) = log.undo() else {
            panic!("undo goes back to the start");
        };
        assert_eq!(target.view, kept.view());
        assert_eq!(target.words, "the view as kept on this device");
        assert_eq!(target.view_id, 3);
    }

    #[test]
    fn another_tabs_version_is_a_start_undo_stops_at_and_its_line_joins_a_burst() {
        use crate::filter::{Filter, Op, Value, Values};

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        // A step of this tab's in All rows, then another tab's version.
        let mut mine = open.clone();
        mine.add_filter(Filter {
            period: None,
            column: "mag".into(),
            op: Op::Gt,
            value: Values::One(Value::Number(5.into())),
        })
        .unwrap();
        log.step(
            Some("filter mag > 5".into()),
            "Filtered".into(),
            Reply::of(&mine),
            Origin::Typed,
            1.0,
            mine.view(),
        );
        let step = log.current_id().unwrap();
        let start = log.start(ALL_ROWS, open.view(), Origin::Tab);
        let line = log.note(
            None,
            "Changed in another tab: \"All rows\"".into(),
            Reply::Answer(String::new()),
            Origin::Tab,
            2.0,
        );
        assert_eq!(log.current_id(), Some(start));
        // `undo` stops there and says so; the step before keeps its way
        // back, which is this tab's own change.
        assert_eq!(log.undo(), Some(Undo::There));
        assert_eq!(
            log.back_target(step).map(|target| target.view),
            Some(mine.view())
        );
        // The start is never drawn; the line is, and a burst joins it.
        let drawn: Vec<u32> = log.view().entries.iter().map(|entry| entry.id).collect();
        assert!(!drawn.contains(&start) && drawn.contains(&line));
        assert!(log.renote(line, "Changed in another tab: two".into(), 3.0));
        assert_eq!(
            log.entries().last().unwrap().words,
            "Changed in another tab: two"
        );
        // Another view's start, never drawn, doesn't end the burst.
        log.start(3, open.view(), Origin::Tab);
        assert!(log.renote(line, "Changed in another tab: two, three".into(), 3.5));
        // Anything after the line ends the burst.
        log.note(
            None,
            "asked".into(),
            Reply::Answer(String::new()),
            Origin::Typed,
            4.0,
        );
        assert!(!log.renote(line, "Changed in another tab: three".into(), 5.0));
        // A step after the start goes back to it, then stops again.
        log.step(
            Some("filter mag > 5".into()),
            "Filtered".into(),
            Reply::of(&mine),
            Origin::Typed,
            6.0,
            mine.view(),
        );
        let Some(Undo::To(target)) = log.undo() else {
            panic!("undo goes back to another tab's version");
        };
        assert_eq!(target.view, open.view());
        assert_eq!(target.words, "the version from another tab");
        log.go(&target);
        assert_eq!(log.undo(), Some(Undo::There));
    }

    #[test]
    fn undo_reaches_a_read_in_the_view_it_was_asked_in_and_sets_back_what_it_changed() {
        use crate::filter::{Filter, Op, Value, Values};
        use crate::read::{Corrections, DateOrder};

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let opening = log.current_id().unwrap();
        let mut filtered = open.clone();
        filtered
            .add_filter(Filter {
                period: None,
                column: "mag".into(),
                op: Op::Gt,
                value: Values::One(Value::Number(5.into())),
            })
            .unwrap();
        let filter = log.step(
            Some("filter mag > 5".into()),
            "Keep rows where mag is over 5".into(),
            Reply::Counting,
            Origin::Typed,
            1.0,
            filtered.view(),
        );

        // `read mag as text`, asked in All rows: a step there.
        let none = Corrections::default();
        let mut text = none.clone();
        text.read_as_text("mag");
        let mut read = filtered.clone();
        read.set_read(text.clone());
        let first = log.step(
            Some("read mag as text".into()),
            "Read mag as text".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            read.view(),
        );
        log.reads(first, none.clone(), text.clone());
        // The read ended: the view is retyped, its filter dropped, and
        // the entry is written with what the view kept.
        let numbers = open.columns().to_vec();
        let mut as_text = numbers.clone();
        as_text[1] = ColumnInfo::new("mag", "VARCHAR");
        let dropped = read.retype(&as_text);
        assert_eq!(dropped.filters.len(), 1);
        let lines = vec![
            "Read again: mag is text.".to_owned(),
            "Dropped: the filter mag > 5, which compared numbers.".to_owned(),
        ];
        log.reread(first, lines.clone(), Some(read.view()));
        assert_eq!(log.current().unwrap().view, Some(read.view()));
        let drawn = log.view();
        assert_eq!(drawn.entries.last().unwrap().read, lines);
        assert!(drawn.entries[0].read.is_empty());

        // Another view, and a read asked there.
        let mut other = Controller::of_file(read.source().clone(), &as_text);
        let opened = log.opened(
            1,
            ALL_ROWS,
            None,
            "New view of all rows".into(),
            Reply::of(&other),
            Origin::Click,
            3.0,
            other.view(),
        );
        let both = Corrections {
            dates: Some(DateOrder::Month),
            ..text.clone()
        };
        other.set_read(both.clone());
        let second = log.step(
            Some("read dates month first".into()),
            "Read dates month first".into(),
            Reply::Counting,
            Origin::Typed,
            4.0,
            other.view(),
        );
        log.reads(second, text.clone(), both.clone());

        // `undo` there reaches its own read, and never the first.
        let Some(Undo::Read {
            target,
            before,
            after,
        }) = log.undo()
        else {
            panic!("undo of a read");
        };
        assert_eq!((&before, &after), (&text, &both));
        assert_eq!(target.view_id, 1);
        assert_eq!(log.entries()[target.index].id, opened);
        // What it changed is set back, the first read's correction kept.
        assert_eq!(both.set_back(&before, &after), text);

        // A way back across a read: a state the columns can't hold as
        // they are now is refused; one they can takes nothing of how the
        // file is read from the state.
        let mut now = read.clone();
        now.set_read(both.clone());
        let across = log.back_target(filter).unwrap();
        assert!(now.restore(&across.view).is_err());
        let to_opening = log.back_target(opening).unwrap();
        assert_eq!(to_opening.view.source.read, None);
        now.restore(&to_opening.view).unwrap();
        assert_eq!(now.source().read, Some(both.clone()));

        // In All rows, `undo` reaches the first read: its corrections set
        // back with the second's kept, then the state it came from, the
        // filter it dropped with it once the column holds numbers again.
        log.show(ALL_ROWS);
        let Some(Undo::Read {
            target,
            before,
            after,
        }) = log.undo()
        else {
            panic!("undo of the first read");
        };
        assert_eq!((&before, &after), (&none, &text));
        let back = both.set_back(&before, &after);
        assert_eq!(
            back,
            Corrections {
                dates: Some(DateOrder::Month),
                ..none.clone()
            }
        );
        assert_eq!(target.view, filtered.view());
        // Over the columns as the first read left them: refused.
        assert!(now.restore(&target.view).is_err());
        // Read back: given back whole.
        now.retype(&numbers);
        now.set_read(back.clone());
        now.restore(&target.view).unwrap();
        assert_eq!(now.filters().len(), 1);
        assert_eq!(now.source().read, Some(back));
        log.go(&target);
        // From there `undo` is any other: back to the opening.
        assert!(matches!(log.undo(), Some(Undo::To(target)) if target.index == 0));
    }

    #[test]
    fn an_entry_of_another_reading_says_its_way_back_reads_the_file_again() {
        use crate::read::Corrections;

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        assert_eq!(log.view().undo, None);
        let none = Corrections::default();
        let mut text = none.clone();
        text.read_as_text("mag");
        let mut read = open.clone();
        read.set_read(text.clone());
        let entry = log.step(
            Some("read mag as text".into()),
            "Read mag as text".into(),
            Reply::Counting,
            Origin::Typed,
            1.0,
            read.view(),
        );
        log.reads(entry, none.clone(), text.clone());
        log.set_reading(text);
        let shown = log.view();
        let rereads = |shown: &LogView| {
            shown
                .entries
                .iter()
                .map(|entry| entry.rereads)
                .collect::<Vec<_>>()
        };
        assert_eq!(rereads(&shown), [true, false]);
        assert_eq!(
            shown.undo.as_deref(),
            Some("Undo: Read mag as text. The file is read again.")
        );
        // Read back as it was opened: the correction's is the other one.
        log.go(&log.back_target(log.entries()[0].id).unwrap());
        log.set_reading(none);
        assert_eq!(rereads(&log.view()), [false, true]);
        assert_eq!(log.view().undo, None);
    }

    #[test]
    fn a_read_another_replaced_is_no_step_and_undo_goes_past_it() {
        use crate::read::Corrections;

        let mut log = Log::default();
        let open = file();
        log.open("quakes.csv", &open, Origin::Drop, 0.0);
        let none = Corrections::default();
        let mut a = none.clone();
        a.read_as_text("mag");
        let mut b = a.clone();
        b.read_as_text("depth");
        let mut asked = open.clone();
        asked.set_read(a.clone());
        let first = log.step(
            Some("read mag as text".into()),
            "Read mag as text".into(),
            Reply::Asking("Reading quakes.csv again…".into()),
            Origin::Typed,
            1.0,
            asked.view(),
        );
        log.reads(first, none.clone(), a.clone());
        // A second correction while it reads: the first is no step.
        assert_eq!(log.replaced(first), Some(none.clone()));
        assert_eq!(log.current_id(), Some(log.entries()[0].id));
        assert!(log.back_target(first).is_none());
        asked.set_read(b.clone());
        let second = log.step(
            Some("read depth as text".into()),
            "Read depth as text".into(),
            Reply::Counting,
            Origin::Typed,
            2.0,
            asked.view(),
        );
        log.reads(second, none.clone(), b.clone());
        // One `undo` sets back both, to the opening.
        let Some(Undo::Read {
            target,
            before,
            after,
        }) = log.undo()
        else {
            panic!("undo of the read");
        };
        assert_eq!(target.index, 0);
        assert_eq!(b.set_back(&before, &after), none);
        // Replaced twice changes nothing more.
        assert_eq!(log.replaced(first), None);
    }
}
