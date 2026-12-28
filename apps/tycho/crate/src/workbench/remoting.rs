//! A remote file's steps (`docs/DECISIONS.md`, "Scope", 2026-12-10, "A
//! step that would read more than 32 MB…"), every ask the ledger's
//! (`crate::consent`; 2026-12-12, "What a remote read was allowed is one
//! ledger…"): what each task would fetch, from the footer's column bytes,
//! asked of the ledger as it's queued and again at its turn; a task the
//! ledger holds waits in the queue until the visitor's press, asked in the
//! notice (`About::Fetch`), its × the task's own Stop; a catalog question,
//! a profile's stage, and the selection's summary asked the same way; the
//! table's held pages answered from the ledger; and a running task's line
//! counting the bytes fetched, a bar of its figure. The words are
//! `crate::remote`'s; the queue's hold is `crate::task`'s.

use gpui_kit::*;

use super::tasks::Work;
use super::{About, Load, Notice, Workbench};
use crate::consent::{self, Answer, AskId, Key, Press, Scope};
use crate::log::Origin;
use crate::remote::Step;
use crate::task::{Asks, Kind, Progress, TaskId};
use crate::view::Of;
use crate::views::ViewId;

/// How often a running task's fetched bytes are read.
const FETCH_POLL: std::time::Duration = std::time::Duration::from_millis(250);

/// What the notice asks about, and the tasks' keys in the ledger.
#[derive(Default)]
pub(super) struct Fetching {
    /// What the notice asks for now.
    asked: Option<Asked>,
    /// A catalog question held for the press.
    question: Option<HeldQuestion>,
    /// Each task asked of the ledger, and the key it was asked under: its
    /// own, or its view's totals'. Its grant or ask ends as it leaves the
    /// queue ([`Workbench::sweep_consent`]).
    keyed: Vec<(TaskId, consent::Step)>,
    /// An export's `COPY` that reads the file's rows was sent since it was
    /// opened, to its end or not: the next one's figure counts it
    /// (`crate::remote::export_queries`).
    pub(super) exported: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Question,
    Task(TaskId),
}

/// A catalog question that would fetch past the line, as it was run,
/// and the view and filters it was asked of: it goes when either changes.
pub(super) struct HeldQuestion {
    view: ViewId,
    filters: crate::filter::Filters,
    ask: crate::command::plan::Ask,
    line: String,
    words: String,
    origin: Origin,
    at: f64,
    asks: Asks,
    /// Its step in the ledger.
    step: consent::Step,
}

impl Workbench {
    /// What a step whose `queries` each read those columns of every row
    /// (the whole file: `None`) of the remote file open would fetch: its
    /// figure, and its words past the line. None with no remote file open.
    fn remote_figure(
        &self,
        step: Step,
        queries: Option<&[&[&str]]>,
    ) -> Option<(u64, Option<Asks>)> {
        let remote = self.remote.as_ref()?;
        let (size, _) = remote.facts.as_ref()?;
        let host = remote.address.host();
        let layout = remote.footer.as_ref();
        let bytes = crate::remote::figure(step, queries, layout, *size);
        let asks = crate::remote::ask(step, queries, layout, *size, &host);
        Some((bytes, asks))
    }

    /// What one query reading `columns` of every row of the remote file
    /// open fetches: none with no remote file open (or its size unknown:
    /// the most a figure can be).
    pub(super) fn figure_of(&self, step: Step, columns: &[&str]) -> u64 {
        match self.remote_figure(step, Some(&[columns])) {
            Some((bytes, _)) => bytes,
            None if self.remote.is_some() => u64::MAX,
            None => 0,
        }
    }

    /// Asks the ledger whether `step` reads `bytes` now, `asks` its words
    /// past the line: what reads it where it's granted, else its words
    /// under the ledger's ask.
    fn request(
        &self,
        step: consent::Step,
        bytes: u64,
        asks: Option<Asks>,
    ) -> Result<consent::Read, Asks> {
        match self.consent.borrow_mut().request(step, bytes) {
            Answer::Granted(read) => Ok(read),
            Answer::Ask(id) => Err(Asks {
                ask: id.0,
                ..asks.unwrap_or_else(|| Asks {
                    ask: 0,
                    bytes,
                    line: String::new(),
                    button: String::new(),
                })
            }),
        }
    }

    /// Whether view `view`'s rows are read from the file, not a
    /// grouping's stored table: what a question or a profile, which read
    /// the view's source whatever its sort, reads.
    pub(super) fn reads_file(&self, view: ViewId, cx: &App) -> bool {
        self.view_parts(view).is_some_and(|(table, _)| {
            matches!(
                table.read(cx).delegate().view().query(),
                crate::table::Source::Parquet(_)
            )
        })
    }

    /// Whether what reads view `view`'s rows in view reads the file: a
    /// sorted view's are its copy's, in DuckDB's memory, once the copy has
    /// landed in the table's own view. The controller holds a sort from
    /// its step, while it waits on its ask or its copy builds, and the
    /// table reads the file meanwhile: never ask the controller.
    pub(super) fn reads_file_rows(&self, view: ViewId, cx: &App) -> bool {
        self.reads_file(view, cx)
            && self
                .view_parts(view)
                .is_some_and(|(table, _)| table.read(cx).delegate().view().built().copy.is_none())
    }

    /// Task `kind` of view `view`, sending `work`, on a remote file: its
    /// words' step and what it fetches now. None for a file from the
    /// device, and for a task that reads no file (a grouped view's sort,
    /// filter, or export reads its stored table; a sorted view's export,
    /// its copy, once it has landed).
    pub(super) fn task_fetches(
        &self,
        kind: Kind,
        view: ViewId,
        work: &Work,
        cx: &App,
    ) -> Option<(u64, Option<Asks>)> {
        self.remote.as_ref()?;
        let (_, controller) = self.view_parts(view)?;
        let owned = |columns: Vec<&str>| -> Vec<String> {
            columns.into_iter().map(str::to_owned).collect()
        };
        // Every group's rows read through their grouping's condition.
        let condition = |reads: &mut Vec<String>| reads.extend(condition_reads(controller));
        // A filter's index that stores no rows with DuckDB past half its
        // budget is counted again, its columns read a second time
        // (`FilterJob`): counted where the last reading is past half.
        let recount = |reads: Vec<String>| {
            if self.memory_past_half() {
                vec![reads.clone(), reads]
            } else {
                vec![reads]
            }
        };
        // Each query's columns: a pivot reads its keys and spread for
        // its values first (`Grouping::across_values_sql`), then every
        // column again as it builds.
        let (step, reads): (Step, Option<Vec<Vec<String>>>) = match (kind, work) {
            (Kind::Sort, _) if self.reads_file(view, cx) => (Step::Sort, None),
            (Kind::Filter, _) if self.reads_file(view, cx) => {
                let mut reads = owned(controller.filters().columns());
                condition(&mut reads);
                (Step::Filter, Some(recount(reads)))
            }
            (Kind::AllRows, _) => {
                let mut reads = Vec::new();
                condition(&mut reads);
                (Step::Filter, Some(recount(reads)))
            }
            (
                Kind::Group,
                Work::Group {
                    grouping, expected, ..
                },
            )
            | (
                Kind::Duplicates,
                Work::Duplicates {
                    grouping, expected, ..
                },
            ) => {
                let mut reads = owned(grouping.reads());
                reads.extend(owned(grouping.filters.columns()));
                let mut queries = match &grouping.across {
                    Some(across) => vec![spread_reads(grouping, across), reads],
                    None => vec![reads],
                };
                // Where the rows in view weren't counted as it was queued,
                // it counts them first (`Grouping::rows_sql`): its filters'
                // columns, and the condition's.
                if expected.is_none() {
                    let mut count = owned(grouping.filters.columns());
                    condition(&mut count);
                    queries.insert(0, count);
                }
                let step = if grouping.across.is_some() {
                    Step::Pivot
                } else {
                    Step::Grouping
                };
                (step, Some(queries))
            }
            (Kind::Totals, _) => {
                let Some(Of::Grouping(grouping)) = controller.of() else {
                    return None;
                };
                let mut reads = owned(grouping.reads());
                reads.extend(owned(grouping.filters.columns()));
                (Step::Totals, Some(vec![reads]))
            }
            // The view's rows as they stand at its turn: a sorted view's
            // copy, once landed, is in DuckDB's memory. One that measures
            // its size first by reading its first rows counts that read
            // too, as one more of its columns and its filters'
            // (`Workbench::export_reads_first`): a figure that leans high.
            (Kind::Export, work) if self.reads_file_rows(view, cx) => {
                let reads: Vec<String> = controller
                    .sql_columns()
                    .iter()
                    .map(|column| column.name.clone())
                    .collect();
                let (measures, behind) = match work {
                    Work::Export(export) => (
                        self.export_reads_first(*export, cx),
                        self.export_behind(*export, cx),
                    ),
                    _ => (false, false),
                };
                let first = measures.then(|| {
                    let mut first = reads.clone();
                    first.extend(owned(controller.filters().columns()));
                    condition(&mut first);
                    first
                });
                let columns: Vec<&str> = reads.iter().map(String::as_str).collect();
                let fetched = self.figure_of(Step::Export, &columns);
                let earlier = self.fetching.exported || behind;
                let queries = crate::remote::export_queries(reads, first, earlier, fetched);
                (Step::Export, Some(queries))
            }
            _ => return None,
        };
        let reads: Option<Vec<Vec<&str>>> = reads.as_ref().map(|queries| {
            queries
                .iter()
                .map(|query| query.iter().map(String::as_str).collect())
                .collect()
        });
        let queries: Option<Vec<&[&str]>> = reads
            .as_ref()
            .map(|queries| queries.iter().map(Vec::as_slice).collect());
        self.remote_figure(step, queries.as_deref())
    }

    /// Task `id` of kind `kind`, of view `view`, fetching `bytes` (`asks`
    /// its words past the line), asked of the ledger: its words under the
    /// ledger's ask where it holds it, what reads it where granted. A grouped
    /// view's totals ask under their view's key while no filter is typed
    /// in it, which its grouping's press covers.
    pub(super) fn ask_task(
        &mut self,
        id: TaskId,
        kind: Kind,
        view: ViewId,
        (bytes, asks): (u64, Option<Asks>),
    ) -> Result<consent::Read, Asks> {
        // Covered by its grouping's press only while no filter is typed
        // in the view: with one, the totals ask on their own.
        let unfiltered = self
            .view_parts(view)
            .is_some_and(|(_, controller)| controller.filters().is_empty());
        let step = match kind {
            Kind::Totals if unfiltered => consent::Step::Totals(view),
            _ => consent::Step::Task(id),
        };
        if !self.fetching.keyed.iter().any(|(task, _)| *task == id) {
            self.fetching.keyed.push((id, step.clone()));
        }
        self.request(step, bytes, asks)
    }

    /// The tasks that left the queue: their grants and asks end, a
    /// view's totals' ask with its task (its grant stays its view's).
    pub(super) fn sweep_consent(&mut self) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.fetching.keyed)
            .into_iter()
            .partition(|(task, _)| self.tasks.get(*task).is_none());
        self.fetching.keyed = kept;
        let mut consent = self.consent.borrow_mut();
        for (task, step) in gone {
            match step {
                consent::Step::Task(_) => consent.end(Scope::Task(task)),
                step => consent.withdraw(step),
            }
        }
    }

    /// A catalog question of the rows in view, asked of the ledger on a
    /// remote file: its column whole and the filters' it reads them under
    /// (of the file, whatever the view's sort: its scan is the source's).
    /// What reads it where granted; none where held for the press, said in
    /// the notice. A question of a grouped view reads its stored table.
    pub(super) fn question_read(
        &mut self,
        ask: &crate::command::plan::Ask,
        (line, words, origin, at): (&str, &str, Origin, f64),
        cx: &mut Context<Self>,
    ) -> Option<consent::Read> {
        // Its scan names no remote file: nothing to ask.
        let unasked = || self.consent.borrow().small(0);
        let Some(current) = self.views().map(crate::views::Views::current) else {
            return unasked();
        };
        if self.remote.is_none() || !self.reads_file(current, cx) {
            return unasked();
        }
        let Load::Open { view, .. } = &self.load else {
            return unasked();
        };
        let filters = view.filters().clone();
        let Some(column) = view.sql_columns().get(ask.column).map(|c| c.name.clone()) else {
            return unasked();
        };
        let condition = condition_reads(view);
        let mut reads = vec![column.as_str()];
        reads.extend(view.filters().columns());
        reads.extend(condition.iter().map(String::as_str));
        // With no figure (the file's size unknown), the file's size.
        let (bytes, asks) = self
            .remote_figure(Step::Summary, Some(&[&reads]))
            .unwrap_or((u64::MAX, None));
        let step = consent::Step::Question {
            view: current,
            filters: Some(format!("{filters:?}")),
            column,
        };
        let asks = match self.consent.borrow_mut().request(step.clone(), bytes) {
            Answer::Granted(read) => return Some(read),
            Answer::Ask(id) => Asks {
                ask: id.0,
                ..asks.unwrap_or_else(|| Asks {
                    ask: 0,
                    bytes,
                    line: String::new(),
                    button: String::new(),
                })
            },
        };
        // "This summary" is the readout's: a question is "This question".
        let asks = Asks {
            line: asks.line.replacen("This summary", "This question", 1),
            ..asks
        };
        self.say("ask", asks.line.clone(), Vec::new(), false, cx);
        self.fetching.question = Some(HeldQuestion {
            view: current,
            filters,
            ask: ask.clone(),
            line: line.to_owned(),
            words: words.to_owned(),
            origin,
            at,
            asks,
            step,
        });
        // Said at once, over what the notice said.
        self.fetching.asked = None;
        self.sync_fetch(cx);
        None
    }

    /// Whether `held` was asked of the view shown, under the filters it
    /// has now.
    fn question_stands(&self, held: &HeldQuestion) -> bool {
        let current = self.views().map(crate::views::Views::current);
        let filters = match &self.load {
            Load::Open { view, .. } => Some(view.filters()),
            _ => None,
        };
        current == Some(held.view) && filters == Some(&held.filters)
    }

    /// The notice asks for what asks now: a held question first (dropped
    /// once its view or its filters change), else the first task asking;
    /// it goes once nothing asks. Each ask is said once, as it comes: a
    /// notice said after it keeps its place (the task's row in the list
    /// keeps the press), and the export's question and the recovery's line
    /// are waited for.
    pub(super) fn sync_fetch(&mut self, cx: &mut Context<Self>) {
        self.sweep_consent();
        let outlived = self
            .fetching
            .question
            .as_ref()
            .is_some_and(|held| !self.question_stands(held));
        if outlived {
            self.drop_held_question();
        }
        let now = match (&self.fetching.question, self.tasks.asking()) {
            (Some(held), _) => Some((Asked::Question, held.asks.clone())),
            (None, Some(task)) => task.asks.clone().map(|asks| (Asked::Task(task.id), asks)),
            (None, None) => None,
        };
        let shown = self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.about == About::Fetch);
        let held_by = self.notice.as_ref().is_some_and(|notice| {
            matches!(
                notice.about,
                About::StopExport | About::Down | About::Recovered
            )
        });
        // What the notice draws now, if it's a fetch's: an ask of the same
        // asker under a new id (asked again at its turn, or after DuckDB's
        // stop) is said again, or its press would name the old one.
        let said = self
            .notice
            .as_ref()
            .filter(|notice| notice.about == About::Fetch)
            .and_then(|notice| notice.fetch.as_ref());
        match now {
            Some((asked, asks))
                if !held_by
                    && crate::task::notice_says(
                        said,
                        &asks,
                        self.fetching.asked != Some(asked),
                    ) =>
            {
                self.fetching.asked = Some(asked);
                self.notice = Some(Notice::fetch(&asks));
                cx.notify();
            }
            None => {
                self.fetching.asked = None;
                if shown {
                    self.notice = None;
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// The notice's answer (`App.fetch_answer`) to the ask `pressed`
    /// names: its press answers the ledger's ask and runs what it asked
    /// for, its × stops it (a task as its own Stop does) or lets the
    /// question go. A press on an ask the notice no longer draws (a double
    /// press, a notice that changed under the pointer) changes nothing.
    pub(crate) fn fetch_answer(
        &mut self,
        pressed: crate::task::AskRef,
        read: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let drawn = match self.fetching.asked {
            Some(Asked::Question) => self.fetching.question.as_ref().map(|held| &held.asks),
            Some(Asked::Task(id)) => self.tasks.get(id).and_then(|task| task.asks.as_ref()),
            None => None,
        };
        if !drawn.is_some_and(|asks| asks.answered_by(pressed)) {
            return;
        }
        let asked = self.fetching.asked.take();
        self.notice.take_if(|notice| notice.about == About::Fetch);
        match asked {
            Some(Asked::Question) => {
                if let Some(held) = self.fetching.question.take() {
                    let press = if read { Press::Allow } else { Press::NotNow };
                    let answered = self.consent.borrow_mut().answer(
                        AskId(held.asks.ask),
                        held.asks.bytes,
                        press,
                    );
                    if !read && answered.is_none() {
                        self.consent.borrow_mut().withdraw(question_step(&held));
                    }
                    // Asked again of the view it was held for, under its
                    // filters (never of another view's column), and the
                    // ledger decides: its ask gone since (DuckDB's stop
                    // ends every ask), it asks anew.
                    // Pressed as its view switched (the press reached the
                    // app before the switch's sync), it runs nothing, and
                    // leaves nothing allowed: asked again there, it asks.
                    if read && self.question_stands(&held) {
                        self.ask(held.ask, held.line, held.words, held.origin, held.at, cx);
                    } else if read {
                        self.consent.borrow_mut().revoke(question_step(&held));
                    }
                }
            }
            Some(Asked::Task(id)) if read => self.allow_task(id, cx),
            Some(Asked::Task(id)) => self.stop_task(id, window, cx),
            None => {}
        }
        // The next that asks, if any, is asked at once.
        self.sync_fetch(cx);
        cx.notify();
    }

    /// Task `id`, asking before it fetches, allowed: the notice's press, or
    /// its own row's in the task list (`App.task_allow`), answering the
    /// ledger's ask. A grouping's covers its view's totals while no filter
    /// is typed in it.
    pub(crate) fn allow_task(&mut self, id: TaskId, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(id).cloned() else {
            return;
        };
        let Some(asks) = &task.asks else {
            return;
        };
        let answered = self
            .consent
            .borrow_mut()
            .answer(AskId(asks.ask), asks.bytes, Press::Allow);
        if answered.is_some_and(|answered| answered.allowed) && self.tasks.allow(id) {
            if matches!(task.kind, Kind::Group | Kind::Duplicates) {
                self.consent
                    .borrow_mut()
                    .cover(&consent::Step::Task(id), consent::Step::Totals(task.view));
            }
        } else if let Some(figure) = self.pending_figure(id, cx) {
            // Its ask is gone from the ledger (it changed meanwhile): asked
            // again as it stands now.
            match self.ask_task(id, task.kind, task.view, figure) {
                Err(asks) => self.tasks.ask(id, asks),
                Ok(_) => {
                    self.tasks.allow(id);
                }
            }
        }
        self.start_tasks(cx);
        self.publish_views();
        self.sync_fetch(cx);
        cx.notify();
    }

    /// Task `id`'s own press in the task list (`App.task_allow`), naming
    /// the ask its row drew: a press on an ask the task no longer has
    /// changes nothing.
    pub(crate) fn task_pressed(
        &mut self,
        id: TaskId,
        pressed: crate::task::AskRef,
        cx: &mut Context<Self>,
    ) {
        let drawn = self.tasks.get(id).and_then(|task| task.asks.as_ref());
        if drawn.is_some_and(|asks| asks.answered_by(pressed)) {
            self.allow_task(id, cx);
        }
    }

    /// A held question is dropped: the next command was run.
    pub(super) fn drop_held_question(&mut self) {
        if let Some(held) = self.fetching.question.take() {
            self.consent.borrow_mut().withdraw(question_step(&held));
        }
    }

    /// What a profile's stage would fetch of the remote file the view in
    /// front reads, asked of the ledger: its column whole, and the
    /// filters' it's read under (`crate::profile::Fetch`), of the file
    /// whatever the view's sort (a profile's scan is the source's). None
    /// for any other source.
    pub(super) fn profile_fetch(&self, cx: &App) -> Option<crate::profile::Fetch> {
        let remote = self.remote.as_ref()?;
        let (size, _) = remote.facts.as_ref()?;
        let current = self.views()?.current();
        if !self.reads_file(current, cx) {
            return None;
        }
        let Load::Open { view, .. } = &self.load else {
            return None;
        };
        // The filters' columns, and "Show all rows"' condition's.
        let mut filters: Vec<String> = view
            .filters()
            .columns()
            .into_iter()
            .map(str::to_owned)
            .collect();
        filters.extend(condition_reads(view));
        // The columns whose every row's stage reads them twice, its bins
        // after its figures.
        let binned: Vec<String> = view
            .sql_columns()
            .iter()
            .filter(|column| crate::profile::reads_bins(column))
            .map(|column| column.name.clone())
            .collect();
        let (footer, size, host) = (remote.footer.clone(), *size, remote.address.host());
        let consent = self.consent.clone();
        let footer_consent = consent.clone();
        let stage = std::rc::Rc::new(move |reading, column: &str, rows: &str| {
            use crate::profile::Reading;
            let (step, stage) = match reading {
                Reading::Sample => (Step::Sample, consent::Stage::Sample),
                Reading::Rows | Reading::Shape => (Step::Exact, consent::Stage::Exact),
            };
            let mut reads = vec![column];
            reads.extend(filters.iter().map(String::as_str));
            // Every row's figures, then its bins: two queries, one
            // allowance (the bins' own query asks under it, covered).
            let twice = reading == Reading::Rows && binned.iter().any(|name| name == column);
            let queries: &[&[&str]] = if twice { &[&reads, &reads] } else { &[&reads] };
            let bytes = crate::remote::figure(step, Some(queries), footer.as_ref(), size);
            let asks = crate::remote::ask(step, Some(queries), footer.as_ref(), size, &host);
            let step = consent::Step::Profile {
                view: current,
                rows: rows.to_owned(),
                column: column.to_owned(),
                stage,
            };
            match consent.borrow_mut().request(step, bytes) {
                Answer::Granted(read) => Ok(Some(std::rc::Rc::new(read))),
                Answer::Ask(id) => match asks {
                    Some(asks) => Err(Asks { ask: id.0, ..asks }),
                    None => Ok(None),
                },
            }
        });
        Some(crate::profile::Fetch {
            stage,
            footer: std::rc::Rc::new(move || footer_consent.borrow().door(consent::Door::Footer)),
        })
    }

    /// A profile's stage asked before it fetched, allowed (the panel's
    /// press, `App.profile_fetch`, naming the ask it drew): the ledger's
    /// ask the column's entry draws answered, and the stage asked again,
    /// and read where granted, at the next sync. A press on an ask the
    /// entry no longer draws changes nothing.
    pub(crate) fn profile_allow(
        &mut self,
        column: &str,
        pressed: crate::task::AskRef,
        cx: &mut Context<Self>,
    ) {
        // The ask the panel draws: its id and its bytes. Its stage asks
        // again at the next sync, and the ledger decides: an ask gone
        // since (DuckDB's stop) asks anew.
        let Some(asks) = self
            .profiling
            .asks_of(column)
            .filter(|asks| asks.answered_by(pressed))
            .cloned()
        else {
            return;
        };
        self.consent
            .borrow_mut()
            .answer(AskId(asks.ask), asks.bytes, Press::Allow);
        self.profiling.allow(column);
        cx.notify();
    }

    /// What a read of `selected`'s figures of view `view` fetches of the
    /// remote file: its columns, the filters' it's read under, and "Show
    /// all rows"' condition's, over the row groups its range's rows lie in
    /// (`Rows::range_groups`: a filter's by its counted groups); its words
    /// past the line. None where it reads no remote file (one from the
    /// device, a sort's copy, a stored table).
    pub(super) fn summary_figure(
        &self,
        view: ViewId,
        selected: &crate::summary::Selected,
        cx: &App,
    ) -> Option<(u64, Option<Asks>)> {
        let remote = self.remote.as_ref()?;
        if !self.reads_file_rows(view, cx) {
            return None;
        }
        let (table, controller) = self.view_parts(view)?;
        let groups = table
            .read(cx)
            .delegate()
            .range_groups(selected.rows.clone())?;
        let columns = controller.sql_columns();
        let condition = condition_reads(controller);
        let mut reads: Vec<&str> = selected
            .columns
            .iter()
            .filter_map(|&index| columns.get(index).map(|column| column.name.as_str()))
            .collect();
        reads.extend(controller.filters().columns());
        reads.extend(condition.iter().map(String::as_str));
        let (size, _) = remote.facts.as_ref()?;
        let bytes = match (&remote.footer, groups) {
            (Some(layout), consent::Groups::Of(groups)) => layout
                .columns_in(&reads, &groups.into_iter().collect::<Vec<_>>())
                .min(*size),
            (Some(layout), consent::Groups::Every) => layout.columns(&reads).min(*size),
            (None, _) => *size,
        };
        let asks = crate::remote::asks_for(Step::Summary, &reads, bytes, &remote.address.host());
        Some((bytes, asks))
    }

    /// A selection's figures of view `view` on a remote file, read `ask`
    /// of its readout, fetching `bytes` (`asks` its words past the line,
    /// [`Workbench::summary_figure`]), asked of the ledger at any range:
    /// what reads it where granted (a press's grant is spent by the one
    /// read).
    pub(super) fn summary_asks(
        &self,
        view: ViewId,
        ask: u32,
        (bytes, asks): (u64, Option<Asks>),
    ) -> Result<consent::Read, Asks> {
        let step = consent::Step::Summary {
            view,
            ask: u64::from(ask),
        };
        // One summary asks a view: an older read's ask goes.
        let older: Vec<consent::Step> = self
            .consent
            .borrow()
            .asking()
            .iter()
            .filter_map(|asked| match &asked.key {
                Key::Step(older @ consent::Step::Summary { view: of, .. })
                    if *of == view && *older != step =>
                {
                    Some(older.clone())
                }
                _ => None,
            })
            .collect();
        for older in older {
            self.consent.borrow_mut().withdraw(older);
        }
        self.request(step, bytes, asks)
    }

    /// The readout's press on the shown view's summary, asked before it
    /// fetched (`App.summary_fetch`, naming the ask it drew): the ledger's
    /// ask the readout draws answered, and its read asked again, sent
    /// where granted. A press on an ask the readout no longer draws (a new
    /// selection's) changes nothing.
    pub(crate) fn summary_allow(&mut self, pressed: crate::task::AskRef, cx: &mut Context<Self>) {
        let Some(current) = self.views().map(crate::views::Views::current) else {
            return;
        };
        // The ask the readout draws: its id and its bytes. Its read asks
        // again, and the ledger decides: an ask gone since asks anew.
        let asks = self.view_readout_asks(current);
        let Some(asks) = asks.filter(|asks| asks.answered_by(pressed)) else {
            return;
        };
        self.consent
            .borrow_mut()
            .answer(AskId(asks.ask), asks.bytes, Press::Allow);
        self.readout_event(current, crate::summary::readout::Event::Allow, cx);
    }

    /// The file closed: nothing it asked is held, nor allowed.
    pub(super) fn forget_fetching(&mut self) {
        self.fetching = Fetching::default();
        self.consent.borrow_mut().end(Scope::File);
    }

    /// A remote file of `size` bytes is open, its footer `layout` if read:
    /// the ledger's from now on.
    pub(super) fn consent_to(
        &mut self,
        size: u64,
        layout: Option<std::rc::Rc<crate::fetch::Layout>>,
    ) {
        let mut consent = self.consent.borrow_mut();
        consent.file(Some(size));
        if let Some(layout) = layout {
            // No table is open yet: nothing it lets go is held.
            let _ = consent.footer(layout);
        }
    }

    /// The open of `address`, a file of `size` bytes whose tail claims a
    /// footer of `length`, asks the ledger before DuckDB reads the footer
    /// (URL 20): what reads it where it's granted (under the line, or no
    /// larger than the footer allowed this address in this tab), else what
    /// the open awaits, sent at the box's press
    /// ([`Workbench::answer_footer`]; then [`Workbench::footer_read`]).
    #[cfg(target_family = "wasm")]
    pub(super) fn ask_footer(
        &mut self,
        address: String,
        size: u64,
        length: u64,
        cx: &mut Context<Self>,
    ) -> Result<consent::Read, futures::channel::oneshot::Receiver<()>> {
        let bytes = crate::fetch::footer(length);
        let mut consent = self.consent.borrow_mut();
        // The file it opens is the ledger's from here: what was open
        // closed before the open began.
        consent.file(Some(size));
        match consent.request(consent::Step::Open { address }, bytes) {
            Answer::Granted(read) => Ok(read),
            Answer::Ask(id) => {
                let (send, press) = futures::channel::oneshot::channel();
                self.footer_wait = Some((id, send));
                cx.notify();
                Err(press)
            }
        }
    }

    /// The open of `address` after its footer's box was pressed: what
    /// reads it, the press's grant covering its footer of `length`.
    #[cfg(target_family = "wasm")]
    pub(super) fn footer_read(&mut self, address: String, length: u64) -> Option<consent::Read> {
        let step = consent::Step::Open { address };
        match self
            .consent
            .borrow_mut()
            .request(step, crate::fetch::footer(length))
        {
            Answer::Granted(read) => Some(read),
            Answer::Ask(_) => None,
        }
    }

    /// DuckDB's reopen of `address` after a stop, its tail claiming a
    /// footer of `length`: it goes on where the footer is no larger than
    /// the one allowed (what reads it handed back), and is never asked (no box is drawn in the
    /// recovery's place), so a larger one closes the file as changed, with
    /// "Open it as it is now", which asks.
    #[cfg(target_family = "wasm")]
    pub(super) fn reopen_footer(
        &mut self,
        address: String,
        size: u64,
        length: u64,
    ) -> Option<consent::Read> {
        let mut consent = self.consent.borrow_mut();
        if !consent.remote() {
            consent.file(Some(size));
        }
        let step = consent::Step::Open { address };
        match consent.request(step.clone(), crate::fetch::footer(length)) {
            Answer::Granted(read) => Some(read),
            Answer::Ask(_) => {
                consent.withdraw(step);
                None
            }
        }
    }

    /// The footer's box pressed (URL 20): "Read about N MB" (`allow`) or
    /// "Not now", on ask `id` drawn with `shown` bytes. A press on an ask
    /// that's gone, or isn't the open's, changes nothing; "Not now" takes
    /// the open back, as Cancel does.
    #[cfg(target_family = "wasm")]
    pub(crate) fn answer_footer(
        &mut self,
        id: u64,
        shown: u64,
        allow: bool,
        cx: &mut Context<Self>,
    ) {
        let id = AskId(id);
        let opens =
            self.consent.borrow().asking().iter().any(|ask| {
                ask.id == id && matches!(ask.key, Key::Step(consent::Step::Open { .. }))
            });
        let press = if allow { Press::Allow } else { Press::NotNow };
        if !opens || self.consent.borrow_mut().answer(id, shown, press).is_none() {
            return;
        }
        match self.footer_wait.take() {
            Some((waiting, send)) if waiting == id && allow => {
                let _ = send.send(());
                cx.notify();
            }
            _ => self.cancel_open(cx),
        }
    }

    /// The footer's ask, as the first screen's box draws it (URL 20).
    #[cfg(target_family = "wasm")]
    pub(super) fn footer_view(&self) -> Option<crate::frame::FooterAskView> {
        let consent = self.consent.borrow();
        let ask = consent
            .asking()
            .iter()
            .find(|ask| matches!(ask.key, Key::Step(consent::Step::Open { .. })))?;
        let consent::Figure::Bytes(bytes) = ask.figure else {
            return None;
        };
        let address = &self.remote.as_ref()?.address;
        let words = crate::remote::footer_ask(&address.name(), bytes, &address.host());
        Some(crate::frame::FooterAskView {
            ask: ask.id.0,
            bytes,
            title: words.title,
            detail: words.detail,
            allow: words.allow,
            not_now: crate::remote::NOT_NOW,
            foot: words.foot,
        })
    }

    /// `scope` ended (a view closed, DuckDB stopped): its grants and asks
    /// go, and every table's held pages the ledger let go decide again.
    pub(super) fn end_consent(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.consent.borrow_mut().end(scope);
        self.consent_changed(cx);
    }

    /// `?bench`'s hook (`crate::frame`'s `__tychoEndGrants`): what the shown
    /// view was allowed ends, as its filters' change ends it, with its pages
    /// still loaded.
    #[cfg(target_family = "wasm")]
    pub(crate) fn end_grants_for_bench(&mut self, cx: &mut Context<Self>) {
        if let Some(current) = self.views().map(crate::views::Views::current) {
            self.end_consent(Scope::Filters(current), cx);
        }
    }

    /// The ledger changed: every table's held pages it let go decide
    /// again, and the frame's ask is drawn anew.
    pub(super) fn consent_changed(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<ViewId> = self
            .views()
            .map(|views| views.list().iter().map(|view| view.id).collect())
            .unwrap_or_default();
        for id in ids {
            if let Some((table, _)) = self.view_parts(id) {
                table.read(cx).delegate().resync();
            }
        }
        cx.notify();
    }

    /// Task `id`, just started, fetches about `whole` bytes of the remote
    /// file: its line counts them as they come ("38 of 318 MB from
    /// huggingface.co"), a bar of its figure, read every [`FETCH_POLL`]
    /// while it runs. An export's line is its own (its bytes written). The
    /// count is the file's one read counter's, so the table's own page reads
    /// meanwhile are in it too: no read can be told apart by who asked. The
    /// workbench's counter is read at each poll: a file registered again
    /// meanwhile counts on from the last one's (`ReadCounter::continuing`).
    pub(super) fn watch_fetch(&mut self, id: TaskId, whole: u64, cx: &mut Context<Self>) {
        let (Some(counter), Some(remote)) = (&self.read_counter, &self.remote) else {
            return;
        };
        let host = remote.address.host();
        let step = match self.tasks.get(id).map(|task| task.kind) {
            Some(Kind::Sort) => Step::Sort,
            _ => Step::Filter,
        };
        let start = counter.get();
        let say = move |this: &mut Self| {
            let Some(counter) = &this.read_counter else {
                return;
            };
            let done = counter.get().saturating_sub(start);
            this.tasks.set_progress(
                id,
                Some(Progress {
                    done: done.min(whole),
                    whole,
                }),
                crate::remote::fetched(step, done, whole, &host),
                seiza::marks::now(),
            );
        };
        say(self);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FETCH_POLL).await;
                let going = this.update(cx, |this, cx| {
                    let running = this
                        .tasks
                        .running()
                        .is_some_and(|task| task.id == id && !task.stopping);
                    if running {
                        say(this);
                        this.publish_views();
                        cx.notify();
                    }
                    running
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }
}

impl Workbench {
    /// The ask in the shown table's place while one of its pages is held
    /// for the press (`crate::table::ask`): under the rows on screen that
    /// were read, in the place of those that weren't.
    pub(super) fn rows_ask_view(&self, cx: &App) -> Option<crate::frame::RowsAskView> {
        let Load::Open { table, .. } = &self.load else {
            return None;
        };
        let host = self.remote.as_ref()?.address.host();
        let table = table.read(cx);
        let asked = table.delegate().asked()?;
        let words = crate::remote::rows_ask(&asked, table.rows(), &host);
        let visible = table.visible_rows();
        let above = asked
            .first_row
            .clamp(visible.start, visible.end)
            .saturating_sub(visible.start);
        let row = cx
            .try_global::<crate::table::Density>()
            .copied()
            .unwrap_or_default()
            .row_px();
        // As URL 16 and 19 draw it: 40 px under the header, or 16 under
        // the last row read.
        let gap = if above > 0 { 16.0 } else { 40.0 };
        let top = row * (1 + above) as f32;
        Some(crate::frame::RowsAskView {
            ask: asked.id.0,
            line: words.line,
            screen: words.screen,
            screen_bytes: asked.screen,
            view_bytes: asked.rest,
            view: words.view,
            top,
            at: top + gap,
        })
    }

    /// A press in the ask in the table's place, naming the ask it drew
    /// and the figure on its button: the ledger's ask of the shown table's
    /// pages answered ("This screen": the held pages' groups; "Scroll
    /// freely": every group of the view), and the held pages it allows
    /// read. A press on an ask that's gone, or another table's, or whose
    /// figure changed under the pointer, changes nothing.
    pub fn allow_rows(&mut self, pressed: crate::task::AskRef, view: bool, cx: &mut Context<Self>) {
        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let Some(asked) = table.read(cx).delegate().asked() else {
            return;
        };
        if asked.id != AskId(pressed.ask) {
            return;
        }
        let press = if view { Press::View } else { Press::Screen };
        let answered = self
            .consent
            .borrow_mut()
            .answer(asked.id, pressed.bytes, press);
        if answered.is_some() {
            self.consent_changed(cx);
        }
    }
}

/// A held question's step in the ledger.
fn question_step(held: &HeldQuestion) -> consent::Step {
    held.step.clone()
}

/// What a pivot's values read reads: its keys, its spread, and its
/// grouping's filters (`Grouping::across_values_sql`).
pub(super) fn spread_reads(
    grouping: &crate::group::Grouping,
    across: &crate::group::Across,
) -> Vec<String> {
    let mut values: Vec<String> = grouping.keys.iter().map(|key| key.column.clone()).collect();
    values.push(across.column.clone());
    values.extend(grouping.filters.columns().into_iter().map(str::to_owned));
    values
}

/// The columns "Show all rows"' condition reads of every row, where view
/// `controller`'s rows are every group's (`Of::AllRows`): its grouping's
/// keys and summaries, its filters', and the view's filters' under it.
/// None for any other view. Every query over its rows reads them.
pub(super) fn condition_reads(controller: &crate::view::Controller) -> Vec<String> {
    let Some(Of::AllRows { grouping, filters }) = controller.of() else {
        return Vec::new();
    };
    grouping
        .reads()
        .into_iter()
        .chain(grouping.filters.columns())
        .chain(filters.columns())
        .map(str::to_owned)
        .collect()
}
