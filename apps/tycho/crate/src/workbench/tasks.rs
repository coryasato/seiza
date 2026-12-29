//! The workbench's slow tasks (`crate::task`), one running across views:
//! a grouping, "Show all rows", and `duplicates`, each a query of every row
//! in view sent in the engine's background lane, and a sort's copy and a
//! filter's index, which the engine builds once the queue gives their
//! [`Turn`]. The queue is `crate::task::Tasks`; here is what each sends,
//! holds, and does with its answer, and how a stop cancels it in DuckDB.

use std::cell::Cell;
use std::rc::Rc;

use crate::view_rows::{SortAsked, Turn};
use gpui_kit::*;

use super::totaling::Totaled;
use super::viewing::{Making, Stored};
use super::{Load, Workbench};
use crate::command::plan::Opening;
use crate::group::Grouping;
use crate::log::{Origin, Reply};
use crate::task::{Kind, TaskId};
use crate::view::{Controller, Of};
use crate::views::ViewId;

/// The task that makes a view's rows, as the view keeps it to have them
/// made again after the engine stops (`recovering`): its kind, its words,
/// and its opening's entry.
#[derive(Clone)]
pub(super) struct Remake {
    kind: Kind,
    /// Its opening's entry, whose reply is the task's, and the command
    /// it answers; none for a copy of the view, whose opening has its own.
    entry: Option<(u32, u32)>,
    label: String,
    noun: String,
    /// "Couldn't group", as its failure starts.
    what: &'static str,
    /// `duplicates`' columns as typed.
    shown: Vec<String>,
}

impl Remake {
    /// A view brought back from the device (`super::keeping`): made by
    /// its task once it's shown, as one is again after DuckDB stopped, its
    /// start told nothing. `duplicates` comes back as the grouping it is,
    /// its own filter built as a view's filter is.
    pub(super) fn kept(kind: Kind, base: &str) -> Self {
        let (label, noun, what) = match kind {
            Kind::AllRows => (
                format!("Reading the {base}"),
                format!("the {base}"),
                "Couldn't read the rows",
            ),
            _ => (
                format!("Grouping {base}"),
                format!("the grouping {base}"),
                "Couldn't group",
            ),
        };
        Self {
            kind,
            entry: None,
            label,
            noun,
            what,
            shown: Vec::new(),
        }
    }

    /// For a duplicate of its view, which reads the same table.
    pub(super) fn of_a_copy(self) -> Self {
        Self {
            entry: None,
            ..self
        }
    }
}

/// What a task waiting its turn will send. `again`: its view's rows are
/// made again after the engine stopped, so its opening's entry and the
/// bar, answered the first time, are told nothing.
pub(super) enum Work {
    /// A grouping's table, for view `view`, whose opening is log entry
    /// `entry`.
    Group {
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        grouping: Grouping,
        /// The file's columns. Its rows as a relation are written as each
        /// query is sent ([`Workbench::scan_now`]): a file registered again
        /// meanwhile is read under its new name.
        columns: Vec<seiza_duckdb::sql::ColumnInfo>,
        /// The rows in view it groups, where they're known, else counted at
        /// its turn: its peak follows them, and its stored count is checked
        /// against them.
        expected: Option<u64>,
    },
    /// "Show all rows": the index of every group's rows, for view `view`.
    AllRows {
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        job: crate::view_rows::FilterJob<crate::view_rows::EngineRunner>,
    },
    /// `duplicates`, for view `view`, opened at once as a grouping's is:
    /// the grouping of its columns stored, then read for how many keys
    /// repeat.
    Duplicates {
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        grouping: Grouping,
        shown: Vec<String>,
        columns: Vec<seiza_duckdb::sql::ColumnInfo>,
        expected: Option<u64>,
    },
    /// A filter's index, which the engine builds once its turn is given,
    /// and which ends its turn itself.
    Turn(Turn),
    /// A sort's copy, as [`Work::Turn`], its rows measured before it's
    /// admitted ([`Workbench::measure_sort`]).
    Sort(SortAsked),
    /// A grouped view's totals read from the rows (`crate::totals`),
    /// answering its read `asked`: `grouping`'s totals of the groups
    /// `kept` keeps (none: every group), written at its turn.
    Totals {
        view: ViewId,
        asked: crate::totals::Asked,
        grouping: Grouping,
        kept: crate::filter::Filters,
    },
    /// The view written as a file: its machine's (`super::exporting`).
    Export(crate::export::machine::ExportId),
}

/// The task running: what cancels it in DuckDB, and its future.
pub(super) struct Running {
    pub(super) id: TaskId,
    /// Its log entry, and the command whose answer it is (a turn's has
    /// none: its view's own steps settle theirs).
    asked: Option<(u32, u32)>,
    cancel: Cancel,
    task: Option<Task<()>>,
    /// What the ledger handed out at its turn, held until it ends: its
    /// queries name the file under it (the probe of ungranted queries,
    /// `crate::consent::Read`).
    _granted: Option<crate::consent::Read>,
}

enum Cancel {
    /// A query in flight (its id set as each is sent), and the table it
    /// may have stored before the cancel lands, dropped after it.
    Query {
        engine: seiza_duckdb::Engine,
        flight: Flight,
        table: String,
    },
    Filter(crate::view_rows::FilterHandle<crate::view_rows::EngineRunner>),
    /// A build the engine runs: its view's own sort or filter cancels it,
    /// and it ends its turn once DuckDB answers.
    Turn,
    /// The totals' read: canceled in DuckDB, it keeps its place until
    /// DuckDB answers (it stores nothing to drop).
    Totals {
        engine: seiza_duckdb::Engine,
        request: Rc<Cell<Option<seiza_duckdb::RequestId>>>,
    },
    /// An export: its machine holds its turn to its end, a Stop told to
    /// it (`super::exporting`).
    Export {
        export: crate::export::machine::ExportId,
    },
}

impl Cancel {
    /// Whether the task keeps its place, running, until DuckDB answers
    /// its cancel: its answer ends it (`Workbench::task_ended`).
    fn holds_turn(&self) -> bool {
        matches!(
            self,
            Cancel::Turn | Cancel::Totals { .. } | Cancel::Export { .. }
        )
    }

    /// Cancels a totals' read in DuckDB; nothing for any other here.
    fn cancel_totals(&self) {
        if let Cancel::Totals { engine, request } = self
            && let Some(id) = request.take()
        {
            engine.cancel(id);
        }
    }
}

impl Work {
    /// Its log entry, and the command whose answer it is.
    fn asked(&self) -> Option<(u32, u32)> {
        match self {
            Work::Group { entry, ask, .. }
            | Work::AllRows { entry, ask, .. }
            | Work::Duplicates { entry, ask, .. } => Some((*entry, *ask)),
            // Its entry says its own end (its machine's).
            Work::Turn(_) | Work::Sort(_) | Work::Totals { .. } | Work::Export(_) => None,
        }
    }

    /// The turn the engine's build of it waits for.
    fn turn(&self) -> Option<&Turn> {
        match self {
            Work::Turn(turn) => Some(turn),
            Work::Sort(asked) => Some(&asked.turn),
            _ => None,
        }
    }

    /// Dropped before it started: a turn still waiting ends, so its build
    /// sends nothing.
    fn drop_waiting(self) {
        if let Some(turn) = self.turn()
            && turn.is_waiting()
        {
            turn.end();
        }
    }
}

/// Where a build this module sends itself ([`store`]) is.
#[derive(Clone, Default)]
struct Flight {
    /// Its query in flight, its id set as each is sent.
    request: Rc<Cell<Option<seiza_duckdb::RequestId>>>,
    /// Its checkpoint is out, which nothing cancels.
    settling: Rc<Cell<bool>>,
}

impl Running {
    /// The engine it ran on is gone: nothing is sent for it, and its
    /// answer is never heard. A build the engine ran is left to end its
    /// own turn, as the stop fails it.
    fn forget(self) {
        if let (Cancel::Turn, Some(task)) = (&self.cancel, self.task) {
            task.detach();
        }
    }

    /// The database it was to store in is gone, the engine up. Sent nothing,
    /// it sends nothing (its turn, or its handle, ends it); sent, it is
    /// stopped as any.
    fn empty(self) {
        match &self.cancel {
            Cancel::Query { flight, .. } if flight.request.get().is_none() => {}
            Cancel::Turn => self.forget(),
            _ => self.stop(),
        }
    }

    /// Whether it is view `view`'s totals' read, which keeps its place
    /// once canceled.
    fn held_of(&self, view: ViewId, tasks: &crate::task::Tasks) -> bool {
        matches!(self.cancel, Cancel::Totals { .. })
            && tasks.get(self.id).is_some_and(|task| task.view == view)
    }

    /// Cancels it in DuckDB: what it stored is dropped once DuckDB is done
    /// with it.
    fn stop(self) {
        match self.cancel {
            Cancel::Query {
                engine,
                flight,
                table,
            } => {
                if let Some(id) = flight.request.take() {
                    engine.cancel(id);
                }
                // Its checkpoint may end the views' database, which only its
                // answer says; its task gone, that says nothing else.
                if flight.settling.get()
                    && let Some(task) = self.task
                {
                    task.detach();
                }
                drop(
                    engine
                        .query(&format!("DROP TABLE IF EXISTS {table}"))
                        .1
                        .keep(),
                );
            }
            Cancel::Filter(handle) => {
                handle.cancel();
                // Left to run to its end, as a view's own index is
                // (`Filtering::stop`): a cancel that lands after DuckDB
                // finished the `CREATE` still builds the index, and only
                // the job, once it answers, drops it. Its answer finds its
                // task gone (`task_ended`).
                if let Some(task) = self.task {
                    task.detach();
                }
            }
            // Its view's sort cleared, its filter replaced, or its table
            // closed has cancelled it in DuckDB already.
            // Its machine's: it holds its turn, so it never comes here.
            Cancel::Turn | Cancel::Export { .. } => {}
            Cancel::Totals { .. } => {
                self.cancel.cancel_totals();
                if let Some(task) = self.task {
                    task.detach();
                }
            }
        }
    }
}

/// What the width of a view's rows is measured by
/// ([`Workbench::read_width`]).
struct WidthReads {
    engine: seiza_duckdb::Engine,
    /// The columns whose values each hold their own bytes.
    columns: Vec<crate::export::Column>,
    /// A Parquet file's footer: its SQL, every column of the file, and what
    /// reads it, held until it's answered.
    footer: Option<(String, Vec<String>, crate::consent::Read)>,
    /// A file from a URL, whose rows are read by the build alone.
    remote: bool,
    /// Sent in the background lane, as an export's reads are.
    background: bool,
}

/// Which rows were measured: the open file's number and what they are
/// (`SortAsked::of`, `RowSource::rows_id`), which two files can share.
type Measured = (u64, String);

/// What a task came back with.
enum Outcome {
    Stored {
        table: String,
        stored: crate::group::Stored,
        /// Its totals folded from the stored read, with no filter.
        folded: crate::group::Folded,
    },
    Filtered(crate::view_rows::Filtered),
}

impl Outcome {
    /// An answer of a kind its task's work never gives: not expected, and
    /// loud while measuring (`targets::unexpected`), what it built dropped,
    /// since no view reads it. Its view is said failed by the caller.
    fn unexpected(self, cx: &App) {
        crate::targets::unexpected("a task's answer of the wrong kind");
        let table = match &self {
            Outcome::Stored { table, .. } => table.as_str(),
            Outcome::Filtered(filtered) => filtered.table(),
        };
        let engine = cx.global::<seiza_duckdb::Engine>();
        drop(
            engine
                .query(&format!("DROP TABLE IF EXISTS {table}"))
                .1
                .keep(),
        );
    }
}

/// What a pivot's opening says after its words where the group editor's
/// switch was off.
pub(crate) const UNSHADED: &str = ", cells not shaded";

/// The waiting tasks' work, and the one running.
#[derive(Default)]
pub(super) struct Works {
    pending: Vec<(TaskId, Work)>,
    /// The sorts asked and not queued yet (`Workbench::sort_asked`'s hold):
    /// no other view's build starts ahead of the shown view's.
    pub(super) held: Vec<SortAsked>,
    pub(super) running: Option<Running>,
    /// What each task queued on a remote file fetches, in bytes: its
    /// line's bar once it runs (`Workbench::watch_fetch`).
    fetches: Vec<(TaskId, u64)>,
    /// The rows last measured for a sort, and what one's texts and nested
    /// values hold: sorted again by another column, they aren't read again.
    sorted: Option<(Measured, u64)>,
    /// The file's rows last measured for a build that reads them through a
    /// grouping's condition ([`Workbench::through`]), what one's hold, and
    /// whether every read of them answered.
    through: Option<(Measured, u64, bool)>,
}

impl Workbench {
    /// Opens the view a plan's last step asks for (`crate::command::plan::Opening`),
    /// from the shown view, `step` its line and words: a grouping's and
    /// "Show all rows"' view at once, its rows a task; a group's rows' a
    /// view of the file's rows with its filters, or the one open already;
    /// `duplicates` a task whose view opens if any repeat.
    pub(super) fn open_view(
        &mut self,
        opening: Opening,
        step: crate::command::Checked,
        origin: Origin,
        at: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.views().map(crate::views::Views::current) else {
            return;
        };
        let refuse = |this: &mut Self, why: String, cx: &mut Context<Self>| {
            this.log.note(
                Some(step.line.clone()),
                step.words.clone(),
                Reply::Answer(why.clone()),
                origin,
                at,
            );
            this.say("refused", why, Vec::new(), false, cx);
        };
        if let Some(views) = self.views()
            && let Err(why) = views.room()
            && !matches!(opening, Opening::Rows { .. })
        {
            refuse(self, why.to_string(), cx);
            return;
        }
        let Some((source, file)) = self.file_parts(cx) else {
            return;
        };
        let file_columns = file.columns().to_vec();
        let file_rows = file.view().source.rows;
        // Its work is asked of the ledger as it's queued, and again at its
        // turn; its SQL is written as each query is sent
        // (`Workbench::scan_now`), over the file as it is then.
        // The rows the shown view keeps, once its filters' index is built,
        // whatever its sort waits for. Unknown while an action's filter is
        // still being built: counted by the task then.
        let expected = match &self.load {
            Load::Open { table, .. } => self
                .shown_machine()
                .is_some_and(crate::rows::Machine::count_known)
                .then(|| table.read(cx).rows()),
            _ => None,
        };
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        match opening {
            Opening::Group(grouping) => {
                let Ok(columns) = grouping.columns(&file_columns) else {
                    return;
                };
                let keys: Vec<String> = columns[..grouping.keys.len()]
                    .iter()
                    .map(|column| column.name.clone())
                    .collect();
                let base =
                    crate::views::group_name(&keys, grouping.across_name(&file_columns).as_deref());
                // A pivot opens with its keys and its count, and takes
                // its columns once its values are read
                // (`Workbench::spread_read`); one whose command carried
                // them has them from here.
                let labels = grouping.labels(&file_columns).unwrap_or_default();
                let view = Controller::made_of(
                    crate::view::SourceView {
                        rows: 0,
                        ..file.view().source
                    },
                    &columns,
                    Of::Grouping(grouping.clone()),
                )
                .labeled(labels);
                // The group editor's switch, off at its press: the view
                // opens unshaded, said in its entry's words
                // (`docs/DECISIONS.md`, "Scope", 2026-12-07).
                // Its entry is in words, as a drag's is: the log draws a
                // command in its words' place, and no command says the
                // shade.
                let mut view = view;
                // The table's width says which of the boards' widths a
                // pivot's first key opens at, and whether its count is
                // pinned; the page, whether a grouping is a phone's.
                view.fit_to_table(crate::view::Room::of(window));
                let mut words = step.words.clone();
                let mut line = Some(step.line.clone());
                if self.unshaded && grouping.across.is_some() {
                    view.set_shade(crate::view::Shade::None);
                    words.push_str(UNSHADED);
                    line = None;
                }
                let state = view.view();
                let making = Making {
                    base: base.clone(),
                    kind: crate::views::Kind::Group,
                    view,
                    source: crate::table::Source::Stored(crate::table::Stored {
                        table: String::new(),
                        rows: 0,
                        paint: None,
                        repeated: 0,
                        count: grouping.keys.len(),
                    }),
                    rows: 0,
                    stored: None,
                    made_by_task: true,
                };
                let id = match self.add_view(making, from, cx) {
                    Ok(id) => id,
                    Err(why) => return refuse(self, why, cx),
                };
                let entry =
                    self.opened_view(id, from, line, words.clone(), origin, state, window, cx);
                let label = format!("Grouping {base}");
                self.log.settle(entry, Reply::Asking(format!("{label}…")));
                self.say("asking", format!("{label}…"), vec![words], false, cx);
                self.set_remake(
                    id,
                    Remake {
                        kind: Kind::Group,
                        entry: Some((entry, self.asking)),
                        label: label.clone(),
                        noun: format!("the grouping {base}"),
                        what: "Couldn't group",
                        shown: Vec::new(),
                    },
                );
                self.queue_task(
                    Kind::Group,
                    id,
                    label,
                    format!("the grouping {base}"),
                    expected,
                    group_build(&grouping, &file_columns, expected.unwrap_or(file_rows)),
                    Work::Group {
                        view: id,
                        entry,
                        ask: self.asking,
                        again: false,
                        grouping,
                        columns: file_columns,
                        expected,
                    },
                    cx,
                );
            }
            Opening::Rows { filters, keys } => {
                // One open already for the same rows is shown instead.
                if let Some(id) = self.rows_view_of(&filters) {
                    let name = self
                        .views()
                        .and_then(|views| views.get(id))
                        .map(|view| view.name.text())
                        .unwrap_or_default();
                    self.switch_view(id, window, cx);
                    let text = format!("Switched to {name}: the group's rows are open there.");
                    self.log.note(
                        Some(step.line),
                        step.words,
                        Reply::Answer(text.clone()),
                        origin,
                        at,
                    );
                    self.publish_views();
                    self.say("done", text, Vec::new(), false, cx);
                    return;
                }
                let mut view = file;
                view.set_filters(filters);
                let state = view.view();
                let rows = state.source.rows;
                let making = Making {
                    base: crate::views::rows_name(&keys),
                    kind: crate::views::Kind::Rows,
                    view,
                    source,
                    rows,
                    stored: None,
                    made_by_task: false,
                };
                let id = match self.add_view(making, from, cx) {
                    Ok(id) => id,
                    Err(why) => return refuse(self, why, cx),
                };
                // Named by its keys' values: cell text.
                if let Load::Open { views, .. } = &mut self.load {
                    views.mark_of_values(id);
                }
                let entry = self.opened_view(
                    id,
                    from,
                    Some(step.line),
                    step.words.clone(),
                    origin,
                    state,
                    window,
                    cx,
                );
                self.say_done_of(entry, vec![step.words], cx);
            }
            Opening::AllRows => {
                let (grouping, grouped) = match &self.load {
                    Load::Open { view, .. } => match view.of() {
                        Some(Of::Grouping(grouping)) => (grouping.clone(), view.filters().clone()),
                        _ => return,
                    },
                    _ => return,
                };
                // Refused now if it can't be written now; written again at
                // its turn, over the file as it is then.
                let condition = all_rows_over(
                    self.consent.clone(),
                    grouping.clone(),
                    grouped.clone(),
                    file_columns.clone(),
                    None,
                );
                if let Err(why) = condition(&source) {
                    return refuse(self, why, cx);
                }
                let name = self
                    .views()
                    .map(|views| views.shown().name.text())
                    .unwrap_or_default();
                let base = crate::views::all_rows_name(&name);
                let view = Controller::made_of(
                    file.view().source,
                    &file_columns,
                    Of::AllRows {
                        grouping,
                        filters: grouped,
                    },
                );
                let state = view.view();
                let making = Making {
                    base: base.clone(),
                    kind: crate::views::Kind::Rows,
                    view,
                    source,
                    // None until every group's rows are counted.
                    rows: 0,
                    stored: None,
                    made_by_task: true,
                };
                let id = match self.add_view(making, from, cx) {
                    Ok(id) => id,
                    Err(why) => return refuse(self, why, cx),
                };
                let job = match self
                    .view_parts(id)
                    .map(|(table, _)| table.read(cx).delegate().view().filter_job_over(condition))
                {
                    Some(Ok(job)) => job.in_background(),
                    Some(Err(why)) => {
                        self.close_view(id, window, cx);
                        return refuse(self, why, cx);
                    }
                    None => return,
                };
                // Its index is its task's: shown before the task is
                // queued, the view would build the same index itself.
                self.set_making(id, true);
                let entry = self.opened_view(
                    id,
                    from,
                    Some(step.line),
                    step.words.clone(),
                    origin,
                    state,
                    window,
                    cx,
                );
                let label = format!("Reading the {base}");
                self.log.settle(entry, Reply::Asking(format!("{label}…")));
                self.say("asking", format!("{label}…"), vec![step.words], false, cx);
                self.set_remake(
                    id,
                    Remake {
                        kind: Kind::AllRows,
                        entry: Some((entry, self.asking)),
                        label: label.clone(),
                        noun: format!("the {base}"),
                        what: "Couldn't read the rows",
                        shown: Vec::new(),
                    },
                );
                let rows = Some(file_rows);
                self.queue_task(
                    Kind::AllRows,
                    id,
                    label,
                    format!("the {base}"),
                    rows,
                    crate::peak::Build::Index {
                        rows: file_rows,
                        condition: Some(crate::peak::Condition { rows: file_rows }),
                    },
                    Work::AllRows {
                        view: id,
                        entry,
                        ask: self.asking,
                        again: false,
                        job,
                    },
                    cx,
                );
                self.set_making(id, false);
            }
            Opening::Duplicates { columns, shown } => {
                let filters = match &self.load {
                    Load::Open { view, .. } => view.filters().clone(),
                    _ => return,
                };
                let Ok((grouping, repeated)) =
                    crate::group::duplicates(&columns, filters, &file_columns)
                else {
                    return;
                };
                let Ok(grouped_columns) = grouping.columns(&file_columns) else {
                    return;
                };
                // Its view opens at once, as a grouping's does, with the
                // count's filter it's read through (Review 8).
                let base = crate::views::duplicates_name(&columns);
                let mut view = Controller::made_of(
                    crate::view::SourceView {
                        rows: 0,
                        ..file.view().source
                    },
                    &grouped_columns,
                    Of::Grouping(grouping.clone()),
                );
                view.set_filters(vec![repeated]);
                let state = view.view();
                let making = Making {
                    base: base.clone(),
                    kind: crate::views::Kind::Group,
                    view,
                    source: crate::table::Source::Stored(crate::table::Stored {
                        table: String::new(),
                        rows: 0,
                        paint: None,
                        repeated: 0,
                        count: grouping.keys.len(),
                    }),
                    rows: 0,
                    stored: None,
                    made_by_task: true,
                };
                let id = match self.add_view(making, from, cx) {
                    Ok(id) => id,
                    Err(why) => return refuse(self, why, cx),
                };
                // Its count's filter waits for its groups: shown before
                // its task is queued, it would be refused for having none.
                self.set_making(id, true);
                let entry = self.opened_view(
                    id,
                    from,
                    Some(step.line),
                    step.words.clone(),
                    origin,
                    state,
                    window,
                    cx,
                );
                let asking = format!("{}…", crate::group::DUPLICATES.asking(&shown.join(", ")));
                self.log.settle(entry, Reply::Asking(asking.clone()));
                self.say("asking", asking, vec![step.words], false, cx);
                let _ = engine;
                self.set_remake(
                    id,
                    Remake {
                        kind: Kind::Duplicates,
                        entry: Some((entry, self.asking)),
                        label: format!("Finding {base}"),
                        noun: format!("the {base}"),
                        what: "Couldn't find them",
                        shown: shown.clone(),
                    },
                );
                self.queue_task(
                    Kind::Duplicates,
                    id,
                    format!("Finding {base}"),
                    format!("the {base}"),
                    expected,
                    group_build(&grouping, &file_columns, expected.unwrap_or(file_rows)),
                    Work::Duplicates {
                        view: id,
                        entry,
                        ask: self.asking,
                        again: false,
                        grouping,
                        shown,
                        columns: file_columns,
                        expected,
                    },
                    cx,
                );
                self.set_making(id, false);
            }
        }
    }

    /// Says under a cell's menu what its "Show rows" does, as Enter will:
    /// shows the view already open on those rows, by its own name, or
    /// opens one named as the plan names it. Nothing for a line the plan
    /// refuses now.
    #[cfg(target_family = "wasm")]
    pub(super) fn say_opens(&self, rows: &mut crate::group::CellRows, cx: &App) {
        let opened = rows
            .line
            .as_deref()
            .and_then(|line| crate::command::rows_opened(line, self.catalog(cx).as_ref()?));
        let Some((filters, name)) = opened else {
            return;
        };
        let open = self
            .rows_view_of(&filters)
            .and_then(|id| Some(self.views()?.get(id)?.name.text()));
        match open {
            Some(open) => rows.opens(&open, true),
            None => rows.opens(&name, false),
        }
    }

    /// A view of the file's rows that keeps the same rows as `filters`,
    /// if one is open (its sort and columns its own).
    fn rows_view_of(&self, filters: &crate::filter::Filters) -> Option<ViewId> {
        let views = self.views()?;
        views
            .list()
            .iter()
            .filter(|view| view.kind == crate::views::Kind::Rows)
            .find(|view| {
                self.view_parts(view.id).is_some_and(|(_, controller)| {
                    controller.of().is_none() && controller.filters() == filters
                })
            })
            .map(|view| view.id)
    }

    /// Asks for a task: it waits its turn, the one of its kind for its
    /// view stopped (the latest step wins).
    #[expect(clippy::too_many_arguments, reason = "a task's every part")]
    pub(super) fn queue_task(
        &mut self,
        kind: Kind,
        view: ViewId,
        label: String,
        noun: String,
        rows: Option<u64>,
        build: crate::peak::Build,
        work: Work,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_task(kind, view, label, noun, rows, build, work, cx);
        self.start_tasks(cx);
        self.publish_views();
    }

    /// A task queued, and not started: its id. An export's machine hears
    /// it's queued before its turn can come.
    #[expect(clippy::too_many_arguments, reason = "a task's every part")]
    pub(super) fn enqueue_task(
        &mut self,
        kind: Kind,
        view: ViewId,
        label: String,
        noun: String,
        rows: Option<u64>,
        build: crate::peak::Build,
        work: Work,
        cx: &mut Context<Self>,
    ) -> TaskId {
        let (id, replaced) = self
            .tasks
            .add(kind, view, label, noun, rows, build.estimate());
        if let Some(replaced) = replaced {
            self.drop_work(replaced, cx);
        }
        self.fetches(id, kind, view, &work, cx);
        self.works.pending.push((id, work));
        id
    }

    /// Task `task`, an export's, ended or left the queue: whether it was
    /// the one running, whose turn ended.
    pub(super) fn task_gone(&mut self, task: TaskId) -> bool {
        self.tasks.remove(task);
        self.works.pending.retain(|(id, _)| *id != task);
        self.works
            .running
            .take_if(|running| running.id == task)
            .is_some()
    }

    /// Asks for a build the engine runs once `work`'s turn is given (a
    /// sort's copy, a filter's index): it waits its turn, and leaves the queue
    /// when the engine ends its turn, built, failed, refused, or given up.
    /// Its task, unless its turn has ended already.
    #[expect(clippy::too_many_arguments, reason = "a task's every part")]
    pub(super) fn queue_turn(
        &mut self,
        kind: Kind,
        view: ViewId,
        label: String,
        noun: String,
        rows: Option<u64>,
        build: crate::peak::Build,
        work: Work,
        cx: &mut Context<Self>,
    ) -> Option<TaskId> {
        let watched = work.turn().filter(|turn| !turn.is_ended())?.clone();
        let (id, replaced) = self
            .tasks
            .add(kind, view, label, noun, rows, build.estimate());
        if let Some(replaced) = replaced {
            self.drop_work(replaced, cx);
        }
        self.fetches(id, kind, view, &work, cx);
        self.works.pending.push((id, work));
        cx.spawn(async move |this, cx| {
            // The database it's built in, read as its turn is given: a
            // build before it may have had that put back.
            watched.given().await;
            let base = Self::base_at(&this, cx);
            watched.ended().await;
            let _ = this.update(cx, |this, cx| match watched.ended_it() {
                Some(ended) => this.turn_ran_out(id, base, &ended, cx),
                None => this.task_ended(id, cx),
            });
        })
        .detach();
        self.start_tasks(cx);
        self.publish_views();
        cx.notify();
        Some(id)
    }

    /// Task `id`, just queued, on a remote file: what it fetches kept for
    /// its line, and asked of the ledger (`remoting`).
    fn fetches(&mut self, id: TaskId, kind: Kind, view: ViewId, work: &Work, cx: &App) {
        if let Some(figure) = self.task_fetches(kind, view, work, cx) {
            self.works.fetches.push((id, figure.0));
            if let Err(asks) = self.ask_task(id, kind, view, figure) {
                self.tasks.ask(id, asks);
            }
        }
    }

    /// Whether another export that reads the file is ahead of export
    /// `export`: running, or waiting before it. Its figure counts that one
    /// from its first ask, so it isn't asked again at its turn.
    pub(super) fn export_behind(&self, export: crate::export::machine::ExportId, cx: &App) -> bool {
        let running = match self.works.running.as_ref().map(|running| &running.cancel) {
            Some(Cancel::Export { export }) => Some(*export),
            _ => None,
        };
        let waiting = (self.works.pending.iter()).filter_map(|(_, work)| match work {
            Work::Export(id) => Some(*id),
            _ => None,
        });
        (running.into_iter().chain(waiting))
            .take_while(|&other| other != export)
            .any(|other| self.export_reads_file(other, cx))
    }

    /// What waiting task `id` fetches as it stands now, where it reads a
    /// remote file.
    pub(super) fn pending_figure(
        &self,
        id: TaskId,
        cx: &App,
    ) -> Option<(u64, Option<crate::task::Asks>)> {
        let task = self.tasks.get(id)?;
        let (_, work) = self.works.pending.iter().find(|(task, _)| *task == id)?;
        self.task_fetches(task.kind, task.view, work, cx)
    }

    /// Task `id`'s work dropped, waiting or running (canceled in DuckDB):
    /// its entry says it stopped, and so does the bar if it's still on its
    /// command.
    pub(super) fn drop_work(&mut self, id: TaskId, cx: &mut Context<Self>) {
        let asked = if let Some(running) = self
            .works
            .running
            .take_if(|running| running.id == id && !running.cancel.holds_turn())
        {
            let asked = running.asked;
            running.stop();
            asked
        } else if self
            .works
            .running
            .as_ref()
            .is_some_and(|running| running.id == id)
        {
            // A build the engine runs holds its turn until DuckDB has
            // answered its cancel: the next waits, so it never meets the
            // canceled one's memory or its open transaction. Its turn's
            // end (`queue_turn`'s watcher) starts the next; a totals'
            // read's answer ends it; an export's machine ends it.
            let export = match self.works.running.as_ref().map(|running| &running.cancel) {
                Some(Cancel::Export { export }) => Some(*export),
                Some(cancel) => {
                    cancel.cancel_totals();
                    None
                }
                None => None,
            };
            if let Some(export) = export {
                self.export_event(export, crate::export::machine::Event::Stop, cx);
            }
            None
        } else if let Some(at) = self.works.pending.iter().position(|(task, _)| *task == id) {
            let (_, work) = self.works.pending.remove(at);
            if let Work::Export(export) = &work {
                self.export_event(*export, crate::export::machine::Event::Stop, cx);
            }
            let asked = work.asked();
            work.drop_waiting();
            asked
        } else {
            None
        };
        if let Some((entry, ask)) = asked {
            const STOPPED: &str = "Stopped before it answered.";
            self.log.settle(entry, Reply::Answer(STOPPED.into()));
            // Only a bar still waiting on it is answered.
            if self
                .answer
                .as_ref()
                .is_some_and(|answer| answer.ask == ask && answer.kind == "asking")
            {
                self.say_for(ask, "answer", STOPPED.into(), false, cx);
            }
        }
    }

    /// The file's rows as the grouping reads them, written now: a task's
    /// queries are written as each is sent, so a file registered again
    /// while one waited is read under its new name. None with no file.
    fn scan_now(&self, cx: &App) -> Option<crate::profile::Scan> {
        let (source, _) = self.file_parts(cx)?;
        Some(scan_of(&source, &self.door(crate::consent::Door::Turn)))
    }

    /// [`Workbench::scan_now`] from a task's future: a closed file is its
    /// failure, a workbench gone its cancel.
    fn scan_at(
        this: &WeakEntity<Self>,
        cx: &mut AsyncApp,
    ) -> Result<crate::profile::Scan, Option<String>> {
        this.update(cx, |this, cx| this.scan_now(cx))
            .map_err(|_| None)?
            .ok_or_else(|| Some("the file is closed".to_owned()))
    }

    /// The waiting tasks the shown view waits for: its own, and a sort's
    /// copy it reads whose task is another view's (`sync_sort_tasks`).
    fn shown_tasks(&self, cx: &App) -> Vec<TaskId> {
        let Some(shown) = self.views().map(crate::views::Views::current) else {
            return Vec::new();
        };
        self.tasks
            .list()
            .iter()
            .filter(|task| {
                task.view == shown
                    || task
                        .table
                        .as_deref()
                        .is_some_and(|table| self.copy_readers(table, None, cx).contains(&shown))
            })
            .map(|task| task.id)
            .collect()
    }

    /// Whether the shown view reads a copy whose sort is held before it's
    /// queued.
    fn shown_sort_held(&self, cx: &App) -> bool {
        let Some(shown) = self.views().map(crate::views::Views::current) else {
            return false;
        };
        self.works.held.iter().any(|asked| {
            !asked.turn.is_ended() && self.copy_readers(&asked.table, None, cx).contains(&shown)
        })
    }

    /// Starts the next task if none is running, the shown view's builds
    /// first, one it is about to queue included.
    pub(super) fn start_tasks(&mut self, cx: &mut Context<Self>) {
        // Nor while the views' database is put back, which starts the next.
        if self.works.running.is_some() || self.putting_back() {
            return;
        }
        let shown = self.shown_tasks(cx);
        // Its hold's end starts the next (`Workbench::sort_asked`).
        if self.shown_sort_held(cx) && self.tasks.waits_for_shown(&shown) {
            return;
        }
        let Some(id) = self.tasks.start_next(seiza::marks::now(), &shown) else {
            return;
        };
        // Its figure reckoned again at its turn (an export's rows are the
        // view's as they stand now): past what was allowed, it asks again
        // and the next goes ahead. Granted, what reads it is held until it
        // ends (`Running::granted`); none where it has no figure (a file
        // from the device, or work that reads no file).
        let mut granted = None;
        if let Some(figure) = self.pending_figure(id, cx)
            && let Some(task) = self.tasks.get(id)
        {
            let (kind, view, bytes) = (task.kind, task.view, figure.0);
            match self.ask_task(id, kind, view, figure) {
                Err(asks) => {
                    self.tasks.ask_again(id, asks);
                    if let Some(fetch) = self.works.fetches.iter_mut().find(|(task, _)| *task == id)
                    {
                        fetch.1 = bytes;
                    }
                    self.sync_fetch(cx);
                    return self.start_tasks(cx);
                }
                Ok(read) => granted = Some(read),
            }
            if let Some(fetch) = self.works.fetches.iter_mut().find(|(task, _)| *task == id) {
                fetch.1 = bytes;
            }
        }
        // The group editor's read of a spread's values is counted in no
        // build's admission: canceled as one starts, its line held, so the
        // editor asks again as the builds end.
        #[cfg(target_family = "wasm")]
        if let Some(out) = self.spread_ask.take() {
            let _ = out
                .answer
                .send(Some(crate::group_editor::spread_held(&out.name)));
        }
        #[cfg(target_family = "wasm")]
        self.watch_unanswered(id, cx);
        let Some(at) = self.works.pending.iter().position(|(task, _)| *task == id) else {
            self.tasks.remove(id);
            return self.start_tasks(cx);
        };
        let (_, work) = self.works.pending.remove(at);
        let asked = work.asked();
        // Its fetched bytes counted on its line; an export's line is its
        // bytes written.
        let fetches = self.works.fetches.iter().position(|(task, _)| *task == id);
        if let Some(at) = fetches {
            let (_, whole) = self.works.fetches.remove(at);
            if !matches!(work, Work::Export(_)) {
                self.watch_fetch(id, whole, cx);
            }
        }
        self.works
            .fetches
            .retain(|(task, _)| self.tasks.get(*task).is_some());
        if let Work::Export(export) = work {
            return self.start_export(id, export, granted, cx);
        }
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let flight = Flight::default();
        let request = flight.request.clone();
        // Each starts only once its peak fits beside what's held
        // (`crate::peak`); refused, it fails as a build that couldn't be
        // made does.
        let estimate = self.tasks.get(id).map_or(0, |task| task.estimate);
        let admitting = engine.clone();
        let (cancel, task) = match work {
            Work::Group {
                view,
                entry,
                ask,
                again,
                grouping,
                columns,
                expected,
            } => {
                let table = self.next_stored();
                let (sending, sent_by, stored_as) = (engine.clone(), flight.clone(), table.clone());
                let task = cx.spawn(async move |this, cx| {
                    let mut ended = None;
                    let outcome = async {
                        let (expected, estimate) = match expected {
                            Some(rows) => (rows, estimate),
                            None => {
                                let scan = Workbench::scan_at(&this, cx)?;
                                let rows = count_rows(
                                    &sending,
                                    &sent_by.request,
                                    &grouping,
                                    scan,
                                    &columns,
                                );
                                let rows = rows.await?;
                                let build = group_build(&grouping, &columns, rows);
                                (rows, Workbench::estimate_again(&this, id, build, cx)?)
                            }
                        };
                        // A pivot's values first, and its view's columns
                        // with them: its peak counts its cells.
                        // The read is admitted too, by the grouping's
                        // reserve (its estimate until its cells are
                        // known): it groups every row in view.
                        if reads_spread(&grouping) {
                            Workbench::admit(this.clone(), admitting.clone(), id, estimate, cx)
                                .await
                                .map_err(Some)?;
                        }
                        let scan = Workbench::scan_at(&this, cx)?;
                        let read =
                            read_spread(&sending, &sent_by.request, grouping, &scan, &columns);
                        let (grouping, estimate) = match read.await? {
                            (grouping, false) => (grouping, estimate),
                            (grouping, true) => {
                                let estimate = this
                                    .update(cx, |this, cx| {
                                        this.spread_read(
                                            id, view, &grouping, &columns, expected, cx,
                                        )
                                    })
                                    .map_err(|_| None)??;
                                (grouping, estimate)
                            }
                        };
                        Workbench::admit(this.clone(), admitting, id, estimate, cx)
                            .await
                            .map_err(Some)?;
                        crate::targets::gate("build");
                        let scan = Workbench::scan_at(&this, cx)?;
                        let base = Self::base_at(&this, cx);
                        let (stored, why) = store(
                            &sending, &sent_by, &grouping, scan, &columns, &stored_as, expected,
                        )
                        .await;
                        ended = why.map(|why| (base, why));
                        stored
                    }
                    .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(outcome) = this.stored_or_ended(id, view, outcome, &ended, cx) {
                            this.grouped(id, view, entry, ask, again, outcome, cx);
                            this.ended_beside(ended, cx);
                        }
                        this.start_tasks_after(cx);
                    });
                });
                (
                    Cancel::Query {
                        engine,
                        flight,
                        table: table.clone(),
                    },
                    Some(task),
                )
            }
            Work::AllRows {
                view,
                entry,
                ask,
                again,
                job,
            } => {
                let handle = job.handle();
                let task = cx.spawn(async move |this, cx| {
                    // Its checkpoint before its answer: the queue starts
                    // the next build as this one answers.
                    let admitted =
                        Workbench::admit(this.clone(), admitting, id, estimate, cx).await;
                    let (outcome, ended) = match admitted {
                        Ok(()) => {
                            crate::targets::gate("build");
                            let base = Self::base_at(&this, cx);
                            let (built, ended) = job.run().await;
                            (built, ended.map(|ended| (base, ended.why)))
                        }
                        Err(why) => (Err(why), None),
                    };
                    let _ = this.update(cx, |this, cx| {
                        let outcome = match outcome {
                            Ok(Some(filtered)) => Ok(Outcome::Filtered(filtered)),
                            Ok(None) => Err(None),
                            Err(why) => Err(Some(why)),
                        };
                        if let Some(outcome) = this.stored_or_ended(id, view, outcome, &ended, cx) {
                            this.all_rows_read(id, view, entry, ask, again, outcome, cx);
                            this.ended_beside(ended, cx);
                        }
                        this.start_tasks_after(cx);
                    });
                });
                (Cancel::Filter(handle), Some(task))
            }
            Work::Duplicates {
                view,
                entry,
                ask,
                again,
                grouping,
                shown,
                columns,
                expected,
            } => {
                let table = self.next_stored();
                let (sending, sent_by, stored_as) = (engine.clone(), flight.clone(), table.clone());
                let task = cx.spawn(async move |this, cx| {
                    let mut ended = None;
                    let outcome = async {
                        let (expected, estimate) = match expected {
                            Some(rows) => (rows, estimate),
                            None => {
                                let scan = Workbench::scan_at(&this, cx)?;
                                let rows = count_rows(
                                    &sending,
                                    &sent_by.request,
                                    &grouping,
                                    scan,
                                    &columns,
                                );
                                let rows = rows.await?;
                                let build = group_build(&grouping, &columns, rows);
                                (rows, Workbench::estimate_again(&this, id, build, cx)?)
                            }
                        };
                        Workbench::admit(this.clone(), admitting, id, estimate, cx)
                            .await
                            .map_err(Some)?;
                        crate::targets::gate("build");
                        let scan = Workbench::scan_at(&this, cx)?;
                        let base = Self::base_at(&this, cx);
                        let (stored, why) = store(
                            &sending, &sent_by, &grouping, scan, &columns, &stored_as, expected,
                        )
                        .await;
                        ended = why.map(|why| (base, why));
                        stored
                    }
                    .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(outcome) = this.stored_or_ended(id, view, outcome, &ended, cx) {
                            this.duplicates_found(id, view, entry, ask, again, shown, outcome, cx);
                            this.ended_beside(ended, cx);
                        }
                        this.start_tasks_after(cx);
                    });
                });
                (
                    Cancel::Query {
                        engine,
                        flight,
                        table: table.clone(),
                    },
                    Some(task),
                )
            }
            Work::Totals {
                view,
                asked,
                grouping,
                kept,
            } => {
                let (sending, sent_by) = (engine.clone(), request.clone());
                let task = cx.spawn(async move |this, cx| {
                    let outcome = async {
                        Workbench::admit(this.clone(), admitting, id, estimate, cx)
                            .await
                            .map_err(Totaled::Refused)?;
                        // Stopped or replaced while it was admitted.
                        let going = this
                            .update(cx, |this, _| {
                                this.tasks.get(id).is_some_and(|task| !task.stopping)
                            })
                            .unwrap_or(false);
                        if !going {
                            return Err(Totaled::Stopped);
                        }
                        crate::targets::gate("build");
                        // Written now, over the file as it is now.
                        let sql = this
                            .update(cx, |this, cx| this.totals_sql(&asked, &grouping, &kept, cx))
                            .map_err(|_| Totaled::Stopped)?
                            .map_err(Totaled::Failed)?;
                        let (request, read) = sending.query_background(&sql);
                        sent_by.set(Some(request));
                        let read = read.await.map_err(|error| match error {
                            seiza_duckdb::EngineError::Cancelled => Totaled::Stopped,
                            error => Totaled::Failed(error.to_string()),
                        })?;
                        sent_by.set(None);
                        Ok(crate::group::totals_read(&read))
                    }
                    .await;
                    let _ = this.update(cx, |this, cx| {
                        this.totals_answered(id, view, asked, outcome, cx);
                        this.start_tasks_after(cx);
                    });
                });
                (Cancel::Totals { engine, request }, Some(task))
            }
            Work::Export(_) => unreachable!("an export starts above"),
            work @ (Work::Turn(_) | Work::Sort(_)) => {
                let (turn, sort) = match work {
                    Work::Sort(asked) => (asked.turn.clone(), Some(asked)),
                    Work::Turn(turn) => (turn, None),
                    _ => unreachable!("matched above"),
                };
                // Ended while it waited (its watcher's update still to
                // come): the next goes instead.
                if turn.is_ended() {
                    self.tasks.remove(id);
                    return self.start_tasks(cx);
                }
                // Refused, the engine fails it with the reason and ends its
                // turn, which removes it (`queue_turn`'s watcher).
                let task = cx.spawn(async move |this, cx| {
                    let measured = match &sort {
                        Some(asked) => Workbench::measure_sort(&this, id, asked, cx).await,
                        None => None,
                    };
                    let estimate = measured.unwrap_or(estimate);
                    match Workbench::admit(this, admitting, id, estimate, cx).await {
                        Ok(()) => {
                            turn.give();
                            crate::targets::gate("build");
                        }
                        Err(why) => turn.refuse(why),
                    }
                });
                (Cancel::Turn, Some(task))
            }
        };
        self.works.running = Some(Running {
            id,
            asked,
            cancel,
            task,
            _granted: granted,
        });
        self.publish_views();
        cx.notify();
    }

    /// The build of a sort's copy of `rows` rows that view `view` reads:
    /// every column of them, a row's texts and nested values holding
    /// `varying` bytes where they were measured, the source's own a row
    /// until then; read through every group's rows' condition where the
    /// view has one, which DuckDB evaluates over the file's rows.
    pub(super) fn sort_build(
        &self,
        view: ViewId,
        rows: u64,
        varying: Option<u64>,
        cx: &App,
    ) -> Option<crate::peak::Build> {
        let (table, controller) = self.view_parts(view)?;
        let query = table.read(cx).delegate().view().query();
        let (columns, text) = (controller.columns(), query.bytes_per_row());
        Some(crate::peak::Build::Sort {
            rows,
            row_bytes: match varying {
                Some(varying) => crate::peak::copied_row(columns, text, varying),
                None => crate::peak::row_bytes(columns, text),
            },
            condition: self.through(view, cx),
        })
    }

    /// The grouping's condition view `view`'s whole rows are read through
    /// ("Show all rows"), which DuckDB evaluates over the file's rows, as
    /// wide as the file has them: measured ([`Workbench::measure_through`]),
    /// or the source's own bytes until then. None where it has none.
    pub(super) fn through(&self, view: ViewId, cx: &App) -> Option<crate::peak::Through> {
        use crate::view_rows::RowSource as _;

        let (table, controller) = self.view_parts(view)?;
        if !matches!(controller.of(), Some(Of::AllRows { .. })) {
            return None;
        }
        let query = table.read(cx).delegate().view().query();
        let (columns, text) = (controller.columns(), query.bytes_per_row());
        let rows = (self.file_open, query.rows_id());
        let known = self.works.through.as_ref().filter(|(of, ..)| *of == rows);
        Some(crate::peak::Through {
            rows: query.rows(),
            row_bytes: known.map_or_else(
                || crate::peak::row_bytes(columns, text),
                |(_, varying, _)| crate::peak::copied_row(columns, text, *varying),
            ),
        })
    }

    /// Reads how wide the file's rows are for [`Workbench::through`], where
    /// view `view` has such a condition and they aren't known: at places
    /// across the file, never the view's rows, which a filter keeps some of
    /// and the condition doesn't.
    pub(super) async fn measure_through(
        this: &WeakEntity<Self>,
        view: ViewId,
        background: bool,
        cx: &mut AsyncApp,
    ) {
        use crate::view_rows::RowSource as _;

        let asked = this.update(cx, |this, cx| {
            this.through(view, cx)?;
            let (table, _) = this.view_parts(view)?;
            let query = table.read(cx).delegate().view().query();
            let rows = (this.file_open, query.rows_id());
            let known = this.works.through.as_ref();
            if known.is_some_and(|(of, _, whole)| *whole && *of == rows) {
                return None;
            }
            let places = crate::export::width::quarters(query.rows())
                .into_iter()
                .map(|place| query.numbered_sql(Some(place)))
                .collect();
            Some((rows, this.width_reads(view, background, cx)?, places))
        });
        let Ok(Some((rows, reads, places))) = asked else {
            return;
        };
        if let Some((varying, whole)) = Workbench::read_width(reads, async || (places, true)).await
        {
            let _ = this.update(cx, |this, _| {
                this.works.through = Some((rows, varying, whole));
            });
        }
    }

    /// The peak of task `id`, the sort's copy `asked`, by what its rows
    /// hold in memory, kept as its task's estimate: neither their types nor
    /// the file's size says it of lists, or of texts that repeat
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-22, "A sort's reserve…").
    /// Read of its texts and nested columns alone, at places across the
    /// rows it copies, and of a Parquet file's footer, the wider of the
    /// two; a remote file's of its footer alone, since its rows would be
    /// fetched for it. None where every column's width is known by its
    /// type, or nothing could be read: its estimate stands. The file's
    /// rows are measured too where a condition reads them
    /// ([`Workbench::measure_through`]).
    async fn measure_sort(
        this: &WeakEntity<Self>,
        id: TaskId,
        asked: &SortAsked,
        cx: &mut AsyncApp,
    ) -> Option<u64> {
        let view = this.update(cx, |this, _| Some(this.tasks.get(id)?.view));
        let view = view.ok()??;
        Workbench::measure_through(this, view, false, cx).await;
        let (rows, known) = this
            .update(cx, |this, _| {
                let rows = (this.file_open, asked.of.clone());
                let measured = this.works.sorted.as_ref();
                let known = measured.and_then(|(of, varying)| (*of == rows).then_some(*varying));
                (rows, known)
            })
            .ok()?;
        let (varying, whole) = match known {
            Some(varying) => (varying, true),
            None => {
                let reads = this.update(cx, |this, cx| this.width_reads(view, false, cx));
                // The rows it copies, at places across them.
                let places = async || {
                    let (mut places, mut whole) = (Vec::new(), true);
                    for place in crate::export::width::quarters(asked.rows) {
                        let rows = asked.uncopied.rows(place).await;
                        whole &= rows.is_some();
                        places.extend(rows);
                    }
                    (places, whole)
                };
                Workbench::read_width(reads.ok()??, places).await?
            }
        };
        let estimate = this.update(cx, |this, cx| {
            if whole {
                this.works.sorted = Some((rows, varying));
            }
            let build = this.sort_build(view, asked.rows, Some(varying), cx)?;
            let estimate = build.estimate();
            this.tasks.set_estimate(id, estimate);
            Some(estimate)
        });
        estimate.ok()?
    }

    /// What a row's texts and nested values hold, by its file's footer and
    /// the rows at `places` (relations, and whether all of them could be
    /// written; never asked of a remote file), the wider of the two, and
    /// whether every read answered: one that didn't is read again next time.
    async fn read_width(
        reads: WidthReads,
        places: impl AsyncFnOnce() -> (Vec<String>, bool),
    ) -> Option<(u64, bool)> {
        use crate::export::{Footer, width};

        let WidthReads {
            engine,
            columns,
            footer,
            remote,
            background,
        } = reads;
        let ask = async |sql: String| {
            let (_, answer) = if background {
                engine.query_background(&sql)
            } else {
                engine.query(&sql)
            };
            answer.await.ok()
        };
        let (mut varying, mut whole) = (None, true);
        if let Some((sql, names, _granted)) = footer {
            whole = false;
            if let Some(read) = ask(sql).await
                && let Ok(footer) = Footer::read(&read)
            {
                let kept: Vec<&str> = columns.iter().map(|column| column.sql.as_str()).collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                varying = Some(footer.mean(&kept, &names));
                whole = true;
            }
        }
        if !remote {
            let (places, written) = places().await;
            whole &= written;
            let sampled = if places.is_empty() {
                None
            } else {
                let sql = width::copied_sql(&places, &columns);
                ask(sql).await.and_then(|read| width::copied(&read))
            };
            whole &= sampled.is_some();
            varying = varying.max(sampled);
        }
        Some((varying?, whole))
    }

    /// What measures the rows view `view` reads, or none where no column of
    /// them varies in width.
    fn width_reads(&self, view: ViewId, background: bool, cx: &App) -> Option<WidthReads> {
        let (table, controller) = self.view_parts(view)?;
        let all = controller.sql_columns();
        let columns: Vec<crate::export::Column> = all
            .iter()
            .map(|column| crate::export::Column {
                sql: column.name.clone(),
                label: column.name.clone(),
                data_type: column.data_type.clone(),
            })
            .filter(crate::export::width::varies)
            .collect();
        if columns.is_empty() {
            return None;
        }
        let (footer, remote) = match table.read(cx).delegate().view().query() {
            crate::table::Source::Parquet(parquet) => {
                let read = self.door(crate::consent::Door::Footer);
                let sql = crate::export::footer_sql(parquet.name(&read));
                let names = all.iter().map(|column| column.name.clone()).collect();
                (Some((sql, names, read)), parquet.remote)
            }
            _ => (None, false),
        };
        Some(WidthReads {
            engine: cx.global::<seiza_duckdb::Engine>().clone(),
            columns,
            footer,
            remote,
            background,
        })
    }

    /// Export `export`'s turn, task `task`: held, its machine told.
    fn start_export(
        &mut self,
        task: TaskId,
        export: crate::export::machine::ExportId,
        granted: Option<crate::consent::Read>,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.export_view_of(export) else {
            // Its machine ended while it waited: the next goes instead.
            self.tasks.remove(task);
            return self.start_tasks(cx);
        };
        // Its view's rows not ready (a sort asked after it, its copy
        // behind it in the queue): it waits behind that build.
        if self.export_rows(view, cx).is_err()
            && self
                .tasks
                .list()
                .iter()
                .any(|other| other.view == view && other.id != task && other.kind != Kind::Export)
        {
            self.tasks.to_back(task);
            self.works.pending.push((task, Work::Export(export)));
            return self.start_tasks(cx);
        }
        self.works.running = Some(Running {
            id: task,
            asked: None,
            cancel: Cancel::Export { export },
            task: None,
            _granted: granted,
        });
        self.export_event(export, crate::export::machine::Event::Turn, cx);
        self.publish_views();
        cx.notify();
    }

    /// View `view`'s rows are about to be made by a task still to queue
    /// (`Slot::making`), or its task is queued.
    fn set_making(&mut self, view: ViewId, making: bool) {
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            slot.payload.making = making;
        }
    }

    /// The next grouping's table's name.
    fn next_stored(&mut self) -> String {
        self.stored_count += 1;
        crate::table::stored_name(self.file_open, self.stored_count)
    }

    /// Task `id` answered: it leaves the queue, the next starts.
    pub(super) fn task_ended(&mut self, id: TaskId, cx: &mut Context<Self>) {
        self.task_left(id);
        self.start_tasks(cx);
        self.publish_views();
        cx.notify();
    }

    /// The views' database as a build in it is about to be sent
    /// ([`Workbench::views_base`]).
    fn base_at(this: &WeakEntity<Self>, cx: &mut AsyncApp) -> u64 {
        this.update(cx, |this, _| this.views_base()).unwrap_or(0)
    }

    /// Task `id`'s turn is over, a sort's or a filter's, and its checkpoint
    /// `ended` the views' database, `base`: its table's readers were given it
    /// already, and rest. One given up meanwhile has none, and isn't named.
    fn turn_ran_out(
        &mut self,
        id: TaskId,
        base: u64,
        ended: &crate::view_rows::Ended,
        cx: &mut Context<Self>,
    ) {
        let task = self.tasks.get(id).filter(|task| !task.stopping).cloned();
        self.task_left(id);
        let ran_out = task.map(|task| {
            let mut views = self.copy_readers(&ended.table, None, cx);
            for view in self.views().into_iter().flat_map(crate::views::Views::list) {
                if self
                    .view_parts(view.id)
                    .is_some_and(|(table, _)| table.read(cx).delegate().reads_index(&ended.table))
                {
                    views.push(view.id);
                }
            }
            super::recovering::RanOut {
                task: id,
                views,
                storing: task.noun,
            }
        });
        self.views_ended(base, ran_out, &ended.why, cx);
        self.task_ended(id, cx);
    }

    /// `outcome` of task `id`, which makes view `view`'s rows, for its view
    /// to read, unless its checkpoint `ended` the views' database (which one,
    /// and DuckDB's words) with its table in it: then the recovery hears it,
    /// and its view rests ([`Workbench::task_unstored`]). One that had failed
    /// or was stopped is answered as ever, dropping what it stored, and only
    /// then is the end heard ([`Workbench::ended_beside`]).
    fn stored_or_ended(
        &mut self,
        id: TaskId,
        view: ViewId,
        outcome: Result<Outcome, Option<String>>,
        ended: &Option<(u64, String)>,
        cx: &mut Context<Self>,
    ) -> Option<Result<Outcome, Option<String>>> {
        let Some((base, why)) = ended else {
            return Some(outcome);
        };
        let asked = self.tasks.get(id).filter(|task| !task.stopping);
        let noun = asked.map(|task| task.noun.clone());
        // Its `CREATE` can be what ended it, as it commits.
        let stored = match &outcome {
            Ok(_) => true,
            Err(why) => why.as_deref().is_some_and(crate::chunked::ended_database),
        };
        let storing = noun.filter(|_| stored && !self.engine_went_down(cx));
        let Some(storing) = storing else {
            return Some(outcome);
        };
        let mut views = vec![view];
        views.extend(self.sharers(view));
        let ran_out = super::recovering::RanOut {
            task: id,
            views,
            storing,
        };
        self.task_left(id);
        if self.views_ended(*base, Some(ran_out), why, cx) {
            return None;
        }
        // Not heard (another database is attached since, which no build
        // spans): its table is gone all the same.
        crate::targets::unexpected("a table's end wasn't heard");
        self.task_view_failed(view, crate::recovery::words::UNSTORED, cx);
        self.rows_event(view, crate::rows::Event::Unmade, cx);
        None
    }

    /// The views' database ended beside a build's answer, which names no one
    /// ([`Workbench::stored_or_ended`]).
    fn ended_beside(&mut self, ended: Option<(u64, String)>, cx: &mut Context<Self>) {
        if let Some((base, why)) = ended {
            self.views_ended(base, None, &why, cx);
        }
    }

    /// View `view`'s task's table couldn't be stored, `line` saying so: its
    /// opening's entry says it, and the bar, where neither had an answer;
    /// "Try again" has the entry ask again ([`Workbench::remake`]).
    pub(super) fn task_unstored(&mut self, view: ViewId, line: &str, cx: &mut Context<Self>) {
        let Some(remake) = self.remake_of(view) else {
            return;
        };
        if let Some((entry, ask)) = remake.entry.filter(|(entry, _)| self.entry_asks(*entry)) {
            let why = format!("{}: {line}.", remake.what);
            self.log.settle(entry, Reply::Error(why.clone()));
            self.say_for(ask, "refused", why, true, cx);
            if let Load::Open { views, .. } = &mut self.load
                && let Some(slot) = views.get_mut(view)
            {
                slot.payload.unstored = true;
            }
        }
    }

    /// The next task starts once this update is done, and with it whatever
    /// its answer asked: the shown view's own filter or sort, asked as its
    /// rows came in, is then known, and goes ahead of another view's.
    fn start_tasks_after(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| {
                this.start_tasks(cx);
                this.publish_views();
                cx.notify();
            });
        })
        .detach();
    }

    /// Task `id` leaves the queue, answered, and nothing starts yet
    /// ([`Workbench::start_tasks_after`]). Whether it was still asked for (a
    /// task stopped since answers into nothing).
    pub(super) fn task_left(&mut self, id: TaskId) -> bool {
        let asked = self.tasks.remove(id).is_some();
        // A build whose turn the engine ended while it waited (re-sorted,
        // its sort stopped, its filter replaced) leaves no work behind.
        self.works.pending.retain(|(task, _)| *task != id);
        if self
            .works
            .running
            .as_ref()
            .is_some_and(|running| running.id == id)
        {
            // Answered: nothing to cancel.
            self.works.running = None;
        }
        asked
    }

    /// A grouping's table, stored or not: its view reads it, or says why
    /// it has no rows.
    #[expect(clippy::too_many_arguments, reason = "a task's answer and who asked")]
    fn grouped(
        &mut self,
        id: TaskId,
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        outcome: Result<Outcome, Option<String>>,
        cx: &mut Context<Self>,
    ) {
        // The engine stopped under it: its view's rows hear of the stop.
        if outcome.is_err() && self.engine_went_down(cx) {
            return;
        }
        if !self.task_left(id) {
            return;
        }
        match outcome {
            Ok(Outcome::Stored {
                table,
                stored,
                folded,
            }) => {
                let spread = self
                    .view_parts(view)
                    .and_then(|(_, controller)| controller.spread_columns());
                let reply = Reply::Answer(groups_words(stored.groups, spread, stored.rows));
                let made = super::totaling::Made {
                    base: folded,
                    own_base: None,
                    own: crate::filter::Filters::new(),
                    rows: stored.rows,
                };
                let readers = self.read_stored(view, table, &stored, made, cx);
                self.task_answered(view, entry, ask, again, reply, cx);
                // Its rows are in, every group of its table: its own
                // filters and sort, if it has some, are built from here.
                for view in readers {
                    let made = crate::rows::Event::Made { count: None };
                    self.rows_event(view, made, cx);
                }
            }
            // A grouping's task answers with what it stored, never an
            // index: said all the same, so its view's rows never wait on.
            Ok(wrong @ Outcome::Filtered(_)) => {
                wrong.unexpected(cx);
                let why = Some("its answer wasn't a grouping".to_owned());
                self.view_failed(view, entry, ask, again, "Couldn't group", why, cx);
            }
            Err(why) => self.view_failed(view, entry, ask, again, "Couldn't group", why, cx),
        }
        self.publish_view();
    }

    /// A pivot's values are read, task `id`'s first step done: its view
    /// takes its columns before anything is stored (the keys and the
    /// count it opened with, then a column a value), its state the values
    /// chosen and the row keys' count, so a pivot made again reads
    /// nothing; and the task its peak, which counts the cells. The rows'
    /// machine is told the filters and the sort a kept or linked pivot was
    /// written with that name a spread column (`rows::Event::Spread`), and
    /// builds them once the task has made its rows. `Err(None)` for a task no
    /// longer the one running (a stop's answer); `Err(Some(why))` where the
    /// columns can't be made.
    fn spread_read(
        &mut self,
        id: TaskId,
        view: ViewId,
        grouping: &Grouping,
        file: &[seiza_duckdb::sql::ColumnInfo],
        rows: u64,
        cx: &mut Context<Self>,
    ) -> Result<u64, Option<String>> {
        if !self
            .works
            .running
            .as_ref()
            .is_some_and(|running| running.id == id)
        {
            return Err(None);
        }
        let columns = grouping
            .columns(file)
            .map_err(|why| Some(why.to_string()))?;
        let labels = grouping.labels(file).map_err(|why| Some(why.to_string()))?;
        // A pivot brought back from the device: what was written of its
        // spread columns, given once they're there.
        let kept = self.kept_spread(view);
        let (_, controller) = self.view_parts_mut(view).ok_or(None)?;
        // Its entries, the opening among them, written before the columns
        // were known: given them as they open, or going back draws them at
        // their kinds' widths (`Controller::restore`).
        let spread = controller.spread(&columns, labels, grouping.clone());
        let landed = spread.then(|| controller.view());
        // A filter or the sort on a label that's gone refuses it, as a
        // column the file lacks does: its rows aren't made, its kept
        // version left as it was until it's closed.
        let refused = match &kept {
            Some(kept) if spread => kept.settle_spread(controller).err(),
            _ => None,
        };
        if let Some(why) = refused {
            self.kept_frozen(view);
            return Err(Some(why.to_string()));
        }
        // Its spread not taken: what was kept of it is never settled, so
        // it stays as it was kept.
        if kept.is_some() && !spread {
            self.kept_frozen(view);
        }
        let (table, controller) = self.view_parts_mut(view).ok_or(None)?;
        let state = spread.then(|| controller.view());
        let calls = controller.calls();
        let names: Vec<String> = controller
            .sql_columns()
            .iter()
            .map(|column| column.name.clone())
            .collect();
        let table = table.clone();
        table.update(cx, |table, cx| {
            table.delegate_mut().view_mut().set_columns(names);
            calls.apply(table, cx);
        });
        if let (Some(landed), Some(state)) = (landed, state) {
            // Its entries first, then its rows, which name them.
            if let Some((filters, sort)) = self.log.spread(view, &landed, &state) {
                let given = crate::rows::Event::Spread { filters, sort };
                self.rows_event(view, given, cx);
            }
        }
        // Another tab's version of it, waiting for its values: taken now.
        self.kept_retry_soon(cx);
        let estimate = group_build(grouping, file, rows).estimate();
        self.tasks.set_estimate(id, estimate);
        self.publish_view();
        self.publish_views();
        cx.notify();
        Ok(estimate)
    }

    /// Task `id`'s estimated peak from here: `build`'s, over its rows as
    /// [`count_rows`] counted them, where the file's stood for them.
    fn estimate_again(
        this: &WeakEntity<Self>,
        id: TaskId,
        build: crate::peak::Build,
        cx: &mut AsyncApp,
    ) -> Result<u64, Option<String>> {
        let estimate = build.estimate();
        this.update(cx, |this, _| this.tasks.set_estimate(id, estimate))
            .map_err(|_| None)?;
        Ok(estimate)
    }

    /// The group editor's read of its Pivot field's values, `line` the
    /// command its fields make (`docs/DECISIONS.md`, "Scope", 2026-12-06):
    /// the plan's own grouping of it, so the read is the one the press's
    /// task would send ([`Grouping::across_values_sql`]), in the engine's
    /// background as a catalog question's is, and nothing of it is kept:
    /// the press reads them itself. Answers with the field's line
    /// (`crate::group_editor::spread_read`); with none for a line that
    /// makes no pivot, with DuckDB down, or once another is asked or it's
    /// canceled ([`Workbench::cancel_spread_values`]). **Never sent beside
    /// a build:** while a task runs or waits it answers that the press
    /// reads them (`spread_held`), and a task starting cancels one out
    /// (`Workbench::start_tasks`), since it's admitted by no peak.
    #[cfg(target_family = "wasm")]
    pub(crate) fn spread_values(
        &mut self,
        line: &str,
        answer: futures::channel::oneshot::Sender<Option<crate::group_editor::SpreadLine>>,
        cx: &mut Context<Self>,
    ) {
        use crate::command::{Parsed, plan};

        // One at a time: the last asked is the one the editor shows.
        self.spread_ask = None;
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        // Its column and the read, or past the line of a remote file the
        // field's name alone: nothing read.
        let asked = (|| {
            if engine.is_down() {
                return None;
            }
            let catalog = self.catalog(cx)?;
            let Parsed::Action { steps, .. } = crate::command::parse(line) else {
                return None;
            };
            // The editor's view in front alone: never one a grouping came
            // from (`plan::plan_here`).
            let Some(Opening::Group(grouping)) = plan::plan_here(&steps, &catalog).ok()?.opens
            else {
                return None;
            };
            let across = grouping.across.clone()?;
            let (source, file) = self.file_parts(cx)?;
            let column = file
                .columns()
                .iter()
                .find(|column| column.name == across.column)?
                .clone();
            // Asked of nothing: under the line it reads, past it the
            // press's task asks (`crate::consent::Consent::small`).
            let bytes = match &source {
                crate::table::Source::Parquet(_) => {
                    let reads = super::remoting::spread_reads(&grouping, &across);
                    let reads: Vec<&str> = reads.iter().map(String::as_str).collect();
                    self.figure_of(crate::remote::Step::Pivot, &reads)
                }
                _ => 0,
            };
            let Some(read) = self.consent.borrow().small(bytes) else {
                return Some(Err(crate::group::spread_name(&column, across.period)));
            };
            let sql = grouping
                .across_values_sql(scan_of(&source, &read), file.columns())
                .ok()?;
            Some(Ok((sql, across, column, read)))
        })();
        // What reads the file is held until its query is sent.
        let (sql, mut across, column, _granted) = match asked {
            Some(Ok(asked)) => asked,
            Some(Err(name)) => {
                let _ = answer.send(Some(crate::group_editor::spread_asked(&name)));
                return;
            }
            None => {
                let _ = answer.send(None);
                return;
            }
        };
        // It groups every row in view, and no admission counts it: never
        // beside a build, whose peak was admitted without it. The press
        // reads the values in its own task, at its turn.
        if !self.tasks.list().is_empty() {
            let name = crate::group::spread_name(&column, across.period);
            let _ = answer.send(Some(crate::group_editor::spread_held(&name)));
            return;
        }
        self.spread_asks += 1;
        let ask = self.spread_asks;
        let (request, result) = engine.query_background(&sql);
        let name = crate::group::spread_name(&column, across.period);
        let task = cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = result.await;
            let name = crate::group::spread_name(&column, across.period);
            let failed = result.is_err();
            let line = match result
                .ok()
                .and_then(|result| crate::group::ValuesRead::read(&result).ok())
            {
                Some(read) => {
                    across.take(&read, &column);
                    crate::group_editor::spread_read(&name, &across, &read)
                }
                None => crate::group_editor::spread_unread(&name),
            };
            let _ = this.update(cx, |this, cx| {
                // Answered: nothing to cancel, and this task is the one
                // running. One canceled since answers nothing.
                let Some(mut out) = this.spread_ask.take_if(|out| out.ask == ask) else {
                    return;
                };
                if let Some(task) = out.out.task.take() {
                    task.detach();
                }
                let answer = out.answer;
                // A stop's failure is the recovery's to say, never a
                // read that failed: the line says nothing of it.
                if failed && this.engine_went_down(cx) {
                    return;
                }
                let _ = answer.send(Some(line));
            });
        });
        self.spread_ask = Some(crate::workbench::SpreadAsk {
            ask,
            out: crate::profile::Out {
                engine,
                id: request,
                task: Some(task),
            },
            answer,
            name,
        });
    }

    /// The editor's read is no longer wanted (its Pivot field cleared, the
    /// editor closed, its button pressed): canceled in DuckDB.
    #[cfg(target_family = "wasm")]
    pub(crate) fn cancel_spread_values(&mut self) {
        self.spread_ask = None;
    }

    /// View `view` reads the grouping stored as `table` from now on: its
    /// rows, its bars' range, and the table kept until the last view
    /// reading it goes. So does every view that read the table this one
    /// is made again in place of (a duplicate, the engine stopped since):
    /// the views that read it now, `view` first.
    fn read_stored(
        &mut self,
        view: ViewId,
        table: String,
        stored: &crate::group::Stored,
        made: super::totaling::Made,
        cx: &mut Context<Self>,
    ) -> Vec<ViewId> {
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let mut readers = vec![view];
        readers.extend(self.sharers(view));
        let kept = Rc::new(Stored {
            name: table.clone(),
            engine,
            gone: Default::default(),
        });
        for view in &readers {
            self.read_stored_in(*view, &table, stored, kept.clone(), cx);
            self.totals_made(*view, &table, made.clone(), cx);
        }
        readers
    }

    /// The views whose rows were read from the same grouping's table as
    /// view `view`'s before the engine stopped, and aren't made again
    /// yet.
    pub(super) fn sharers(&self, view: ViewId) -> Vec<ViewId> {
        let Some(views) = self.views() else {
            return Vec::new();
        };
        let Some(gone) = views
            .get(view)
            .and_then(|slot| slot.payload.stored.as_ref())
            .filter(|stored| stored.gone.get())
        else {
            return Vec::new();
        };
        views
            .list()
            .iter()
            .filter(|other| other.id != view)
            .filter(|other| {
                other
                    .payload
                    .stored
                    .as_ref()
                    .is_some_and(|stored| Rc::ptr_eq(stored, gone))
            })
            .map(|other| other.id)
            .collect()
    }

    fn read_stored_in(
        &mut self,
        view: ViewId,
        table: &str,
        stored: &crate::group::Stored,
        kept: Rc<Stored>,
        cx: &mut Context<Self>,
    ) {
        let table = table.to_owned();
        if let Some((shown, controller)) = self.view_parts_mut(view) {
            controller.set_rows(stored.groups);
            let paint = controller.paint(stored.most, stored.cell);
            let count = match controller.of() {
                Some(Of::Grouping(grouping)) => grouping.keys.len(),
                _ => 0,
            };
            shown.update(cx, |shown, cx| {
                *shown.delegate_mut().query_mut() =
                    crate::table::Source::Stored(crate::table::Stored {
                        table: table.clone(),
                        rows: stored.groups,
                        paint,
                        repeated: stored.repeated.rows,
                        count,
                    });
                crate::table::replace(shown, stored.groups, None, cx);
            });
        }
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            slot.payload.stored = Some(kept);
            slot.payload.remaking = false;
        }
    }

    /// "Show all rows"' index, built or not: its view's rows, or why it has
    /// none.
    #[expect(clippy::too_many_arguments, reason = "a task's answer and who asked")]
    fn all_rows_read(
        &mut self,
        id: TaskId,
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        outcome: Result<Outcome, Option<String>>,
        cx: &mut Context<Self>,
    ) {
        // The engine stopped under it: its view's rows hear of the stop.
        if outcome.is_err() && self.engine_went_down(cx) {
            return;
        }
        if !self.task_left(id) {
            return;
        }
        match outcome {
            Ok(Outcome::Filtered(filtered)) => {
                let rows = filtered.rows();
                if let Some((table, controller)) = self.view_parts(view) {
                    let reply = Reply::shown(controller, Some(rows));
                    let table = table.clone();
                    table.update(cx, |table, cx| {
                        table.delegate_mut().view_mut().set_filter(Some(filtered));
                        // A remote file's filtered rows page as any filter's
                        // (`table::view_paging`).
                        let paging = crate::table::view_paging(table);
                        crate::table::replace(table, rows, Some(paging), cx);
                    });
                    self.task_answered(view, entry, ask, again, reply, cx);
                    let made = crate::rows::Event::Made { count: Some(rows) };
                    self.rows_event(view, made, cx);
                }
            }
            // Its task answers with an index, never a stored table: said
            // all the same, so its view's rows never wait on.
            Ok(wrong @ Outcome::Stored { .. }) => {
                wrong.unexpected(cx);
                let why = Some("its answer wasn't an index".to_owned());
                self.view_failed(view, entry, ask, again, "Couldn't read the rows", why, cx);
            }
            Err(why) => {
                self.view_failed(view, entry, ask, again, "Couldn't read the rows", why, cx);
            }
        }
        self.publish_view();
    }

    /// `duplicates`' grouping, stored or not: its view reads it through
    /// its count's filter, and its entry says how many values repeat. With
    /// none repeating the view stays and says so in its rows' place
    /// (`Slot::answer`, Review 9), as its entry does.
    #[expect(clippy::too_many_arguments, reason = "a task's answer and who asked")]
    fn duplicates_found(
        &mut self,
        id: TaskId,
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        shown: Vec<String>,
        outcome: Result<Outcome, Option<String>>,
        cx: &mut Context<Self>,
    ) {
        // The engine stopped under it: its view's rows hear of the stop.
        if outcome.is_err() && self.engine_went_down(cx) {
            return;
        }
        if !self.task_left(id) {
            return;
        }
        let (table, stored, folded) = match outcome {
            Ok(Outcome::Stored {
                table,
                stored,
                folded,
            }) => (table, stored, folded),
            // A grouping's task answers with what it stored, never an
            // index: said all the same, so the entry never waits on.
            Ok(wrong @ Outcome::Filtered(_)) => {
                wrong.unexpected(cx);
                let why = Some("its answer wasn't a grouping".to_owned());
                return self.view_failed(view, entry, ask, again, "Couldn't find them", why, cx);
            }
            Err(why) => {
                return self.view_failed(view, entry, ask, again, "Couldn't find them", why, cx);
            }
        };
        let made = super::totaling::Made {
            base: folded,
            own_base: Some(crate::group::Folded::repeated(stored.repeated)),
            own: self.repeated_filter(view),
            rows: stored.rows,
        };
        let readers = self.read_stored(view, table, &stored, made, cx);
        let shown_refs: Vec<&str> = shown.iter().map(String::as_str).collect();
        let mut words = stored.repeated.words(&shown_refs);
        // What each reader says in its rows' place: "No duplicates" where
        // none repeat, else nothing, so one said before (its rows made
        // again after a correction) never stays over rows found now.
        let mut said = None;
        if stored.repeated.keys == 0 {
            let rows = format!(
                " in the {} row{} in view",
                crate::dataset::format_count(stored.rows),
                if stored.rows == 1 { "" } else { "s" }
            );
            words.push_str(&rows);
            // One column's line starts with its name as typed.
            let code = match shown.as_slice() {
                [one] => one.clone(),
                _ => String::new(),
            };
            let text = format!("{}.", &words[code.len()..]);
            said = Some(crate::views::ViewAnswer {
                head: "No duplicates".into(),
                code,
                text,
            });
        }
        for view in &readers {
            if let Load::Open { views, .. } = &mut self.load
                && let Some(slot) = views.get_mut(*view)
            {
                slot.payload.answer = said.clone();
            }
        }
        self.task_answered(view, entry, ask, again, Reply::Answer(words), cx);
        // The count's filter it's read through, built from here.
        for view in readers {
            let made = crate::rows::Event::Made { count: None };
            self.rows_event(view, made, cx);
        }
        self.publish_view();
        self.publish_views();
    }

    /// View `view`'s rows couldn't be made: it stays, with none, and says
    /// why, as its entry and the bar do; its rows hear it, so nothing of
    /// theirs waits for the task. Every way a task's answer fails ends
    /// here.
    #[expect(clippy::too_many_arguments, reason = "a task's answer and who asked")]
    fn view_failed(
        &mut self,
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        what: &str,
        why: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // Nowhere to keep it, which DuckDB started again has: the view rests
        // until then, or "Try again".
        if let Some(line) = why
            .as_deref()
            .filter(|why| why.contains(crate::recovery::words::UNKEPT))
        {
            if let Load::Open { views, .. } = &mut self.load
                && let Some(slot) = views.get_mut(view)
            {
                slot.payload.remaking = slot.payload.remake.is_some();
            }
            self.task_unstored(view, line, cx);
            let why = line.to_owned();
            self.rows_event(view, crate::rows::Event::Unstored { why }, cx);
            self.publish_views();
            return;
        }
        let why = format!(
            "{what}: {}.",
            why.unwrap_or_else(|| "it stopped".into())
                .trim_end_matches('.')
        );
        // Made again and failed: its opening's entry, if it is the
        // task's, says so, and the bar if it still waits on it.
        let asked = if again {
            self.remake_of(view).and_then(|remake| remake.entry)
        } else {
            Some((entry, ask))
        };
        let waited = asked.is_some_and(|(entry, _)| self.entry_asks(entry));
        self.say_view_failed(view, asked.map(|(entry, _)| entry), why.clone(), cx);
        if let Some((_, ask)) = asked
            && (!again || waited)
        {
            self.say_for(ask, "refused", why, true, cx);
        }
        self.rows_event(view, crate::rows::Event::Unmade, cx);
        self.publish_views();
    }

    /// View `view`'s rows weren't made, `why`: said on the view and, if
    /// it is the task's, in its opening's entry; no header draws an arrow.
    fn say_view_failed(
        &mut self,
        view: ViewId,
        entry: Option<u32>,
        why: String,
        cx: &mut Context<Self>,
    ) {
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            slot.payload.failed = Some(why.clone());
            slot.payload.remaking = false;
        }
        // No header draws an arrow: there are no rows to sort, and a press
        // that did nothing would look broken.
        if let Some((table, controller)) = self.view_parts_mut(view) {
            controller.set_unsortable(crate::table::UNMADE.to_owned());
            let calls = controller.calls();
            let pinned = table.update(cx, |table, cx| {
                calls.arrange(true, table, cx);
                table.pinned()
            });
            controller.set_pinned(pinned);
        }
        if let Some(entry) = entry {
            self.log.settle(entry, Reply::Error(why));
        }
    }

    /// View `view`'s task was the one running when the engine stopped
    /// (`why`): its rows heard it with the stop, and it says so as where
    /// its task fails.
    pub(super) fn task_view_failed(&mut self, view: ViewId, why: &str, cx: &mut Context<Self>) {
        let Some(remake) = self.remake_of(view) else {
            return;
        };
        let why = format!("{}: {why}.", remake.what);
        // Its first run, never answered: the bar waits on it still.
        let waited = remake.entry.filter(|(entry, _)| self.entry_asks(*entry));
        self.say_view_failed(view, remake.entry.map(|(entry, _)| entry), why.clone(), cx);
        if let Some((_, ask)) = waited {
            self.say_for(ask, "refused", why, true, cx);
        }
        self.publish_views();
    }

    /// Log entry `entry` still says its task is asking: no answer of the
    /// task's reached it (it waited in the queue, or ran, when the engine
    /// stopped).
    fn entry_asks(&self, entry: u32) -> bool {
        matches!(self.reply_of(entry), Reply::Asking(_))
    }

    /// A task made view `view`'s rows, its answer `reply`: said in its
    /// opening's entry and the bar. Made `again` after the engine stopped,
    /// only where its first run never answered (it was waiting, or
    /// running, at the stop): an entry answered once is told nothing more.
    fn task_answered(
        &mut self,
        view: ViewId,
        entry: u32,
        ask: u32,
        again: bool,
        reply: Reply,
        cx: &mut Context<Self>,
    ) {
        let asked = if again {
            self.remake_of(view)
                .and_then(|remake| remake.entry)
                .filter(|(entry, _)| self.entry_asks(*entry))
        } else {
            Some((entry, ask))
        };
        if let Some((entry, ask)) = asked {
            self.log.settle(entry, reply.clone());
            self.say_for(ask, "answer", reply.text(), false, cx);
        }
    }

    /// The file was read again: view `view`, if its rows couldn't be
    /// made, has them made again once it is shown, since the new reading
    /// may write what the old couldn't. Its headers draw their arrows
    /// again, and its opening's entry asks again, for the task to answer.
    pub(super) fn made_again_by_read(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        let Some(slot) = views.get_mut(view) else {
            return;
        };
        if slot.payload.failed.take().is_none() {
            return;
        }
        let remake = slot.payload.remake.clone();
        if let Some((table, controller)) = self.view_parts_mut(view) {
            controller.set_sortable();
            let calls = controller.calls();
            let pinned = table.update(cx, |table, cx| {
                calls.arrange(true, table, cx);
                table.pinned()
            });
            controller.set_pinned(pinned);
        }
        if let Some(remake) = remake
            && let Some((entry, _)) = remake.entry
        {
            self.log
                .settle(entry, Reply::Asking(format!("{}…", remake.label)));
        }
    }

    /// Why view `view`'s rows can't be written over the file's columns as
    /// they are now, if so: a grouping's, a pivot's, or a group's rows'.
    /// None for a view of the file's rows.
    pub(super) fn unwritable(&self, view: ViewId, cx: &App) -> Option<String> {
        let (source, file) = self.file_parts(cx)?;
        let scan = scan_of(&source, &self.door(crate::consent::Door::Turn));
        let (_, controller) = self.view_parts(view)?;
        match controller.of()? {
            Of::Grouping(grouping) => grouping.sql(scan, file.columns()).err(),
            Of::AllRows { grouping, filters } => {
                grouping.all_rows_sql(scan, file.columns(), filters).err()
            }
        }
        .map(|refused| refused.to_string())
    }

    fn remake_of(&self, view: ViewId) -> Option<Remake> {
        self.views()?.get(view)?.payload.remake.clone()
    }

    pub(super) fn set_remake(&mut self, view: ViewId, remake: Remake) {
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            slot.payload.remake = Some(remake);
        }
    }

    /// The engine is gone, and with it everything view `view`'s table
    /// held (`rows::Effect::Forgotten`): forgotten with no word to DuckDB,
    /// the table drawing no rows until its next land. A view whose rows a
    /// task made has them made again once it is shown.
    pub(super) fn forget_tables(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let place = self.view_parts(view).and_then(|(table, _)| {
            let table = table.clone();
            table.update(cx, crate::table::lose)
        });
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            if let Some(stored) = &slot.payload.stored {
                stored.gone.set(true);
            }
            if let Some(totals) = &mut slot.payload.totals {
                totals.event(crate::totals::Event::Forgotten);
            }
            slot.payload.remaking = slot.payload.remake.is_some() && slot.payload.failed.is_none();
            // Lost again before its rows were back, the first place stands.
            if let Some(place) = place {
                slot.payload.place = Some((slot.payload.machine.shown().clone(), place));
            }
        }
        self.readout_down(view, cx);
    }

    /// Queues the task that makes view `view`'s rows again, the engine
    /// and the file back and the view shown (`Workbench::holds`): from
    /// its state, as its first was, but answering no entry and no bar.
    /// Nothing while a view that read the same table has its task out:
    /// that one's answer is this view's too.
    pub(super) fn remake(&mut self, view: ViewId, cx: &mut Context<Self>) {
        if self
            .sharers(view)
            .iter()
            .any(|other| self.tasks.making(*other).is_some())
        {
            return;
        }
        let Some(remake) = self.remake_of(view) else {
            return;
        };
        let Some((source, file)) = self.file_parts(cx) else {
            return;
        };
        let file_columns = file.columns().to_vec();
        let file_rows = file.view().source.rows;
        let Some((table, controller)) = self.view_parts(view) else {
            return;
        };
        let (work, build) = match (remake.kind, controller.of()) {
            (Kind::Group, Some(Of::Grouping(grouping))) => (
                Work::Group {
                    view,
                    entry: 0,
                    ask: 0,
                    again: true,
                    grouping: grouping.clone(),
                    columns: file_columns.clone(),
                    expected: None,
                },
                group_build(grouping, &file_columns, file_rows),
            ),
            (Kind::Duplicates, Some(Of::Grouping(grouping))) => (
                Work::Duplicates {
                    view,
                    entry: 0,
                    ask: 0,
                    again: true,
                    grouping: grouping.clone(),
                    shown: remake.shown.clone(),
                    columns: file_columns.clone(),
                    expected: None,
                },
                group_build(grouping, &file_columns, file_rows),
            ),
            (Kind::AllRows, Some(Of::AllRows { grouping, filters })) => {
                // Written at its turn, over the file as it is then.
                let condition = all_rows_over(
                    self.consent.clone(),
                    grouping.clone(),
                    filters.clone(),
                    file_columns,
                    None,
                );
                let job = condition(&source)
                    .and_then(|_| table.read(cx).delegate().view().filter_job_over(condition));
                match job {
                    Ok(job) => (
                        Work::AllRows {
                            view,
                            entry: 0,
                            ask: 0,
                            again: true,
                            job: job.in_background(),
                        },
                        crate::peak::Build::Index {
                            rows: file_rows,
                            condition: Some(crate::peak::Condition { rows: file_rows }),
                        },
                    ),
                    Err(why) => {
                        return self.view_failed(view, 0, 0, true, remake.what, Some(why), cx);
                    }
                }
            }
            _ => return,
        };
        let mut again = false;
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            slot.payload.remaking = false;
            again = std::mem::take(&mut slot.payload.unstored);
            // What it said of its last rows ("No duplicates") isn't said
            // of the rows it makes now.
            slot.payload.answer = None;
        }
        // Its table couldn't be stored, and its entry said so: it asks
        // again, for this one to answer.
        if again && let Some((entry, _)) = remake.entry {
            self.log
                .settle(entry, Reply::Asking(format!("{}…", remake.label)));
        }
        self.queue_task(
            remake.kind,
            view,
            remake.label,
            remake.noun,
            None,
            build,
            work,
            cx,
        );
    }

    /// The engine stopped: every task goes, waiting or running, with no
    /// word to DuckDB, and none of their answers is heard
    /// (`Workbench::task_ended` finds none); every export fails, but one
    /// past DuckDB, its machine's. Read what the queue ran first
    /// (`recovering`).
    pub(super) fn forget_tasks(&mut self, cx: &mut Context<Self>) {
        let tasks: Vec<TaskId> = self.tasks.list().iter().map(|task| task.id).collect();
        for task in tasks {
            self.tasks.remove(task);
        }
        if let Some(running) = self.works.running.take() {
            running.forget();
        }
        for (_, work) in self.works.pending.drain(..) {
            work.drop_waiting();
        }
        self.exports_down(cx);
    }

    /// The views' database ended, DuckDB up: every task but an export goes,
    /// waiting or running, and none of their answers is heard. One not sent
    /// yet never is; one sent is canceled, and drops what it may still store.
    pub(super) fn empty_tasks(&mut self) {
        let tasks: Vec<TaskId> = self
            .tasks
            .list()
            .iter()
            .filter(|task| task.kind != Kind::Export)
            .map(|task| task.id)
            .collect();
        for task in tasks {
            self.tasks.remove(task);
        }
        if let Some(running) = self
            .works
            .running
            .take_if(|running| !matches!(running.cancel, Cancel::Export { .. }))
        {
            running.empty();
        }
        for (id, work) in std::mem::take(&mut self.works.pending) {
            if matches!(work, Work::Export(_)) {
                self.works.pending.push((id, work));
            } else {
                work.drop_waiting();
            }
        }
    }

    /// The bar's answer under command `ask`'s number, as a question's
    /// answer comes after its command.
    pub(super) fn say_for(
        &mut self,
        ask: u32,
        kind: &'static str,
        text: String,
        error: bool,
        cx: &mut Context<Self>,
    ) {
        let asking = std::mem::replace(&mut self.asking, ask);
        self.say(kind, text, Vec::new(), error, cx);
        self.asking = asking;
    }

    /// Stops task `id` (its Stop): canceled in DuckDB, and the view it was
    /// making closes with it; a sort's or a filter's Stop gives its view
    /// back what its rows show, as its chip's × does
    /// (`Workbench::stop_sort`, `stop_build`), which its view's rows decide.
    pub(crate) fn stop_task(&mut self, id: TaskId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(id).cloned() else {
            return;
        };
        match task.kind {
            Kind::Sort => {
                // Listed, stopping, until DuckDB answers its cancel. Its
                // copy is cancelled once no view reads it: every view that
                // does has its sort cleared.
                self.tasks.stop(id);
                let readers = match &task.table {
                    Some(table) => self.copy_readers(table, None, cx),
                    None => vec![task.view],
                };
                for view in readers {
                    self.stop_sort(view, cx);
                }
                self.publish_views();
            }
            Kind::Filter => self.stop_build(task.view, cx),
            // Its read alone: the folded totals stay, and the rest say it
            // stopped. Listed, stopping, until DuckDB answers its cancel.
            Kind::Totals => {
                self.drop_work(id, cx);
                if task.started.is_some() {
                    self.tasks.stop(id);
                } else {
                    self.tasks.remove(id);
                }
                self.totals_stopped(task.view, cx);
                self.start_tasks(cx);
                self.publish_views();
                cx.notify();
            }
            Kind::Group | Kind::AllRows | Kind::Duplicates => {
                self.close_view(task.view, window, cx);
            }
            // Its write alone: the view stays.
            Kind::Export => self.stop_export(id, cx),
        }
    }

    /// Every task for view `view`, which is closing: stopped, but a sort's
    /// copy another view reads, whose task is that view's from now on.
    pub(super) fn stop_view_tasks(&mut self, view: ViewId, cx: &mut Context<Self>) {
        self.sync_sort_tasks(Some(view), cx);
        // Its totals' read, running, stays until DuckDB answers its
        // cancel; its exports are their machines'.
        self.cancel_held_of(view);
        for task in self.tasks.remove_view(view) {
            self.drop_work(task.id, cx);
        }
        self.exports_view_closed(view, cx);
        self.start_tasks(cx);
    }

    /// View `view`'s totals' read, if it's the one running, canceled in
    /// DuckDB: it keeps its place, stopping, until DuckDB answers.
    pub(super) fn cancel_totals_of(&mut self, view: ViewId) {
        if let Some(running) = &self.works.running
            && running.held_of(view, &self.tasks)
        {
            running.cancel.cancel_totals();
        }
    }

    /// View `view`'s totals' read, if it's the one running, canceled in
    /// DuckDB: its view is closing.
    fn cancel_held_of(&mut self, view: ViewId) {
        self.cancel_totals_of(view);
    }

    /// Every task: the file is closing, or a correction reads it again.
    /// The exports hear it once the queue is cleared, so an export's turn
    /// ending starts none of the file's tasks.
    pub(super) fn stop_tasks(
        &mut self,
        closing: super::exporting::Closing,
        cx: &mut Context<Self>,
    ) {
        self.tasks.clear();
        for (_, work) in self.works.pending.drain(..) {
            work.drop_waiting();
        }
        self.exports_closing(closing, cx);
        // A build the engine runs stays running until DuckDB answers its
        // cancel (`drop_work`): the next file's first build waits for it.
        if let Some(running) = &self.works.running {
            running.cancel.cancel_totals();
        }
        if let Some(running) = self
            .works
            .running
            .take_if(|running| !running.cancel.holds_turn())
        {
            running.stop();
        }
    }
}

/// A grouping's groups in words: "10 groups of the 29,118 rows in view";
/// a pivot's with its `spread` columns, "122 groups · 10 columns of the
/// 29,118 rows in view" (`docs/DECISIONS.md`, "Scope", 2026-12-07).
fn groups_words(groups: u64, spread: Option<usize>, rows: u64) -> String {
    use crate::dataset::format_count;
    format!(
        "{} group{}{} of the {} row{} in view",
        format_count(groups),
        if groups == 1 { "" } else { "s" },
        spread.map_or(String::new(), |columns| format!(
            " · {} column{}",
            format_count(columns as u64),
            if columns == 1 { "" } else { "s" }
        )),
        format_count(rows),
        if rows == 1 { "" } else { "s" }
    )
}

/// A condition written over the file's source as it is when it's written.
pub(super) type WriteOver = dyn Fn(&crate::table::Source) -> Result<String, String>;

/// "Show all rows"' condition, with `own` (a view's own filters') before
/// it, written over the source it's given, its name asked of `ledger`
/// then: the groups `grouped` keeps of `grouping`, read again inside an
/// `EXISTS` that names the file (`Grouping::all_rows_sql`). A build writes
/// it at its turn, so a file registered again meanwhile is read under its
/// new name.
pub(super) fn all_rows_over(
    ledger: crate::consent::Ledger,
    grouping: Grouping,
    grouped: crate::filter::Filters,
    columns: Vec<seiza_duckdb::sql::ColumnInfo>,
    own: Option<String>,
) -> impl Fn(&crate::table::Source) -> Result<String, String> + 'static {
    move |source| {
        let read = ledger.borrow().door(crate::consent::Door::Turn);
        let groups = grouping
            .all_rows_sql(scan_of(source, &read), &columns, &grouped)
            .map_err(|why| why.to_string())?;
        Ok(match &own {
            Some(own) => format!("({own}) AND {groups}"),
            None => groups,
        })
    }
}

/// The source's rows as the profile and the grouping read them: a Parquet
/// file by its SQL name, which `read` names (`crate::consent`), a CSV's
/// tables, a stored table.
pub(super) fn scan_of(
    source: &crate::table::Source,
    read: &crate::consent::Read,
) -> crate::profile::Scan {
    use crate::view_rows::RowSource as _;

    use crate::profile::Scan;
    use crate::table::Source;

    match source {
        Source::Parquet(parquet) => Scan::parquet(parquet.name(read), parquet.rows),
        Source::Chunks(chunks) => {
            let scan = Scan::relation(&chunks.numbered_sql(None), chunks.rows());
            // A small source is never sampled.
            if chunks.rows() <= crate::profile::SMALL_ROWS {
                return scan;
            }
            let windows = crate::profile::sample_windows(chunks.rows());
            let rows = windows.iter().map(|window| window.end - window.start).sum();
            scan.sampled(&chunks.windows_sql(windows), rows)
        }
        Source::Stored(stored) => Scan::grouped(&source.numbered_sql(None), stored.rows),
    }
}

/// The build of `grouping`'s table over `rows` rows of the file's `columns`.
fn group_build(
    grouping: &Grouping,
    columns: &[seiza_duckdb::sql::ColumnInfo],
    rows: u64,
) -> crate::peak::Build {
    crate::peak::Build::Group {
        rows,
        columns: grouping.columns_held(columns),
        medians: grouping.medians(),
        cells: grouping.cells(),
    }
}

/// The rows in view that `grouping` groups, counted in the background lane:
/// where they aren't known as its task is asked (an action's filter still
/// being built, a view made again or brought back). A cancel's answer is
/// `Err(None)`.
fn count_rows(
    engine: &seiza_duckdb::Engine,
    request: &Rc<Cell<Option<seiza_duckdb::RequestId>>>,
    grouping: &Grouping,
    scan: crate::profile::Scan,
    columns: &[seiza_duckdb::sql::ColumnInfo],
) -> impl std::future::Future<Output = Result<u64, Option<String>>> + 'static {
    let count = grouping.rows_sql(scan, columns);
    let (engine, request) = (engine.clone(), request.clone());
    async move {
        let count = count.map_err(|why| Some(why.to_string()))?;
        let (id, counted) = engine.query_background(&count);
        request.set(Some(id));
        let counted = counted.await.map_err(|error| match error {
            seiza_duckdb::EngineError::Cancelled => None,
            error => Some(error.to_string()),
        })?;
        request.set(None);
        crate::profile::count(&counted, 0, 0).map_err(|why| Some(why.0))
    }
}

/// Whether `grouping` is a pivot with something still to read
/// ([`read_spread`]): its values, or its row keys' count.
fn reads_spread(grouping: &Grouping) -> bool {
    grouping
        .across
        .as_ref()
        .is_some_and(|across| across.values.is_none() || across.groups.is_none())
}

/// A pivot's first step, in the background lane: its values read where
/// none are chosen yet ([`Grouping::across_values_sql`]; the row keys'
/// count with them), or the row keys' count alone where a command carried
/// the values. The grouping with what was read, and whether anything
/// was: nothing for a grouping, or a pivot that has both (one made again
/// after DuckDB stopped). A cancel's answer is `Err(None)`.
fn read_spread(
    engine: &seiza_duckdb::Engine,
    request: &Rc<Cell<Option<seiza_duckdb::RequestId>>>,
    mut grouping: Grouping,
    scan: &crate::profile::Scan,
    columns: &[seiza_duckdb::sql::ColumnInfo],
) -> impl std::future::Future<Output = Result<(Grouping, bool), Option<String>>> + 'static {
    let sql = grouping
        .across
        .as_ref()
        .and_then(|across| match (&across.values, across.groups) {
            (None, _) => Some(grouping.across_values_sql(scan.clone(), columns)),
            (Some(_), None) => Some(grouping.row_keys_sql(scan.clone(), columns)),
            (Some(_), Some(_)) => None,
        });
    let column = grouping.across.as_ref().and_then(|across| {
        columns
            .iter()
            .find(|column| column.name == across.column)
            .cloned()
    });
    let (engine, request) = (engine.clone(), request.clone());
    async move {
        let Some(sql) = sql else {
            return Ok((grouping, false));
        };
        let sql = sql.map_err(|why| Some(why.to_string()))?;
        crate::targets::gate("values");
        let (id, answer) = engine.query_background(&sql);
        request.set(Some(id));
        let answer = answer.await.map_err(|error| match error {
            seiza_duckdb::EngineError::Cancelled => None,
            error => Some(error.to_string()),
        })?;
        request.set(None);
        let (Some(across), Some(column)) = (grouping.across.as_mut(), column) else {
            return Err(Some("the pivot's column is gone".to_owned()));
        };
        if across.values.is_none() {
            let read = crate::group::ValuesRead::read(&answer).map_err(|why| Some(why.0))?;
            across.take(&read, &column);
        } else {
            across.groups = Some(crate::profile::count(&answer, 0, 0).map_err(|why| Some(why.0))?);
        }
        Ok((grouping, true))
    }
}

/// Stores `grouping` of `scan` as `table` in the background lane, then
/// reads what it holds: the rows it grouped checked against `expected`, the
/// rows in view ([`count_rows`] where they weren't known). A cancel's
/// answer is `Err(None)`; a failure after the table was made drops it.
/// Once its `CREATE` has answered, `tycho_view` is checkpointed in the
/// background lane before the task ends (`crate::view_rows::checkpoint`),
/// as the engine's builds do, after any drop of its own has answered: DuckDB's
/// words beside the answer where that ended `tycho_view`, the table with it.
fn store(
    engine: &seiza_duckdb::Engine,
    flight: &Flight,
    grouping: &Grouping,
    scan: crate::profile::Scan,
    columns: &[seiza_duckdb::sql::ColumnInfo],
    table: &str,
    expected: u64,
) -> impl std::future::Future<Output = (Result<Outcome, Option<String>>, Option<String>)> + 'static
{
    let sql = grouping
        .sql(scan, columns)
        .map(|select| format!("CREATE TABLE {table} AS {select}"));
    let counts = grouping.stored_rows_sql(table, columns);
    let folding = grouping.folding();
    let (engine, flight, table) = (engine.clone(), flight.clone(), table.to_owned());
    async move {
        let Flight { request, settling } = flight;
        let sent = Cell::new(false);
        let stored = async {
            let sql = sql.map_err(|why| Some(why.to_string()))?;
            let counts = counts.map_err(|why| Some(why.to_string()))?;
            let failed = |error: seiza_duckdb::EngineError| match error {
                seiza_duckdb::EngineError::Cancelled => None,
                error => Some(error.to_string()),
            };
            let (id, created) = engine.query_background(&sql);
            sent.set(true);
            request.set(Some(id));
            created.await.map_err(failed)?;
            // Waited for, so the checkpoint after doesn't meet it in flight.
            let drop_table = || {
                let (_, done) = engine.query(&format!("DROP TABLE IF EXISTS {table}"));
                async move {
                    let _ = done.keep().await;
                }
            };
            let (id, read) = engine.query_background(&counts);
            request.set(Some(id));
            let read = match read.await {
                Ok(read) => read,
                Err(error) => {
                    drop_table().await;
                    return Err(failed(error));
                }
            };
            request.set(None);
            let stored = match crate::group::Stored::read(&read) {
                Ok(stored) => stored,
                Err(why) => {
                    drop_table().await;
                    return Err(Some(why.0));
                }
            };
            let folded =
                match crate::group::Folded::read(&read, crate::group::STORED_TOTALS, &folding) {
                    Ok(folded) => folded,
                    Err(why) => {
                        drop_table().await;
                        return Err(Some(why.0));
                    }
                };
            if stored.rows != expected {
                drop_table().await;
                return Err(Some(format!(
                    "DuckDB stored {} of the {} rows: it's out of memory",
                    crate::dataset::format_count(stored.rows),
                    crate::dataset::format_count(expected)
                )));
            }
            Ok(Outcome::Stored {
                table,
                stored,
                folded,
            })
        }
        .await;
        let ended = if sent.get() {
            settling.set(true);
            crate::view_rows::checkpoint(&engine, crate::table::VIEW_DATABASE, true).await
        } else {
            None
        };
        (stored, ended)
    }
}
