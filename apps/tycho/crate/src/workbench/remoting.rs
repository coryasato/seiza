//! A remote file's steps (`docs/DECISIONS.md`, "Scope", 2026-12-10, "A
//! step that would read more than 32 MB…"): what each task would fetch,
//! from the footer's column bytes; a task past the line held in the queue
//! until the visitor's press, asked in the notice (`About::Fetch`), its ×
//! the task's own Stop; a catalog question held the same way; and a
//! running task's line counting the bytes fetched, a bar of its figure.
//! The words are `crate::remote`'s; the queue's hold is `crate::task`'s.

use gpui_kit::*;

use super::tasks::Work;
use super::{About, Load, Notice, Workbench};
use crate::log::Origin;
use crate::remote::Step;
use crate::task::{Asks, Kind, Progress, TaskId};
use crate::view::Of;
use crate::views::ViewId;

/// How often a running task's fetched bytes are read.
const FETCH_POLL: std::time::Duration = std::time::Duration::from_millis(250);

/// What the notice asks about, and what the asks remember.
#[derive(Default)]
pub(super) struct Fetching {
    /// What the notice asks for now.
    asked: Option<Asked>,
    /// Grouped views whose grouping the visitor allowed: their totals
    /// read asks nothing while no filter is typed in them (the owner's,
    /// 2026-12-10: a grouping's press covers its totals, and a filter
    /// typed after asks on its own). A view's totals are queued again as
    /// its rows land, so this is kept by the view's filters, not used up.
    totals_allowed: Vec<ViewId>,
    /// A catalog question held for the press.
    question: Option<HeldQuestion>,
    /// A held question being run on its press: it asks nothing.
    pass: bool,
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
}

impl Workbench {
    /// What a step whose `queries` each read those columns of every row
    /// (the whole file: `None`) of the remote file open would fetch: its
    /// ask past the line, and its figure either way. None with no remote
    /// file open.
    fn remote_figure(
        &self,
        step: Step,
        queries: Option<&[&[&str]]>,
    ) -> Option<(u64, Option<Asks>)> {
        let remote = self.remote.as_ref()?;
        let (size, _) = remote.facts.as_ref()?;
        let host = remote.address.host();
        let layout = remote.footer.as_ref();
        let bytes = crate::remote::figure(queries, layout, *size);
        let asks = crate::remote::ask(step, queries, layout, *size, &host);
        Some((bytes, asks))
    }

    /// Whether view `view`'s rows are read from the file, not a
    /// grouping's stored table.
    fn reads_file(&self, view: ViewId, cx: &App) -> bool {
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

    /// Task `kind` of view `view`, sending `work`, on a remote file: what
    /// it fetches, and its ask past the line. None for a file from the
    /// device, and for a task that reads no file (a grouped view's sort,
    /// filter, or export reads its stored table). A grouped view's totals
    /// read asks nothing while its grouping was allowed and no filter is
    /// typed in it.
    pub(super) fn task_fetches(
        &self,
        kind: Kind,
        view: ViewId,
        work: &Work,
        cx: &App,
    ) -> Option<(u64, Option<Asks>)> {
        self.remote.as_ref()?;
        let (_, controller) = self.view_parts(view)?;
        let covered = kind == Kind::Totals
            && controller.filters().is_empty()
            && self.fetching.totals_allowed.contains(&view);
        let owned = |columns: Vec<&str>| -> Vec<String> {
            columns.into_iter().map(str::to_owned).collect()
        };
        // Every group's rows read through their grouping's condition.
        let condition = |reads: &mut Vec<String>| {
            if let Some(Of::AllRows { grouping, filters }) = controller.of() {
                reads.extend(owned(grouping.reads()));
                reads.extend(owned(grouping.filters.columns()));
                reads.extend(owned(filters.columns()));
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
                (Step::Filter, Some(vec![reads]))
            }
            (Kind::AllRows, _) => {
                let mut reads = Vec::new();
                condition(&mut reads);
                (Step::Filter, Some(vec![reads]))
            }
            (Kind::Group, Work::Group { grouping, .. })
            | (Kind::Duplicates, Work::Duplicates { grouping, .. }) => {
                let mut reads = owned(grouping.reads());
                reads.extend(owned(grouping.filters.columns()));
                match &grouping.across {
                    Some(across) => {
                        let mut values: Vec<String> =
                            grouping.keys.iter().map(|key| key.column.clone()).collect();
                        values.push(across.column.clone());
                        values.extend(owned(grouping.filters.columns()));
                        (Step::Pivot, Some(vec![values, reads]))
                    }
                    None => (Step::Grouping, Some(vec![reads])),
                }
            }
            (Kind::Totals, _) => {
                let Some(Of::Grouping(grouping)) = controller.of() else {
                    return None;
                };
                let mut reads = owned(grouping.reads());
                reads.extend(owned(grouping.filters.columns()));
                (Step::Totals, Some(vec![reads]))
            }
            // A sorted view's rows are its copy's, in DuckDB's memory.
            (Kind::Export, _) if self.reads_file(view, cx) && controller.sort().is_none() => {
                let reads = controller
                    .sql_columns()
                    .iter()
                    .map(|column| column.name.clone())
                    .collect();
                (Step::Export, Some(vec![reads]))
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
        let (bytes, asks) = self.remote_figure(step, queries.as_deref())?;
        Some((bytes, asks.filter(|_| !covered)))
    }

    /// A catalog question of the rows in view on a remote file: held for
    /// the press if it would fetch past the line (its column whole, and
    /// the filters' it reads them under), said in the notice; whether it
    /// was held. A question of a grouped view reads its stored table.
    pub(super) fn hold_question(
        &mut self,
        ask: &crate::command::plan::Ask,
        (line, words, origin, at): (&str, &str, Origin, f64),
        cx: &mut Context<Self>,
    ) -> bool {
        if std::mem::take(&mut self.fetching.pass) || self.remote.is_none() {
            return false;
        }
        let Some(current) = self.views().map(crate::views::Views::current) else {
            return false;
        };
        if !self.reads_file_rows(current, cx) {
            return false;
        }
        let Load::Open { view, .. } = &self.load else {
            return false;
        };
        let filters = view.filters().clone();
        let Some(column) = view.sql_columns().get(ask.column).map(|c| c.name.clone()) else {
            return false;
        };
        let mut reads = vec![column.as_str()];
        reads.extend(view.filters().columns());
        let Some((_, Some(asks))) = self.remote_figure(Step::Summary, Some(&[&reads])) else {
            return false;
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
        });
        // Said at once, over what the notice said.
        self.fetching.asked = None;
        self.sync_fetch(cx);
        true
    }

    /// The notice asks for what asks now: a held question first (dropped
    /// once its view or its filters change), else the first task asking;
    /// it goes once nothing asks. Each ask is said once, as it comes: a
    /// notice said after it keeps its place (the task's row in the list
    /// keeps the press), and the export's question and the recovery's line
    /// are waited for.
    pub(super) fn sync_fetch(&mut self, cx: &mut Context<Self>) {
        let outlived = self.fetching.question.as_ref().is_some_and(|held| {
            let current = self.views().map(crate::views::Views::current);
            let filters = match &self.load {
                Load::Open { view, .. } => Some(view.filters()),
                _ => None,
            };
            current != Some(held.view) || filters != Some(&held.filters)
        });
        if outlived {
            self.fetching.question = None;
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
        match now {
            Some((asked, asks)) if !held_by && self.fetching.asked != Some(asked) => {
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

    /// The notice's answer (`App.fetch_answer`): its press runs what it
    /// asked for, its × stops it (a task as its own Stop does) or drops
    /// the question.
    pub(crate) fn fetch_answer(&mut self, read: bool, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.fetching.asked.take();
        self.notice.take_if(|notice| notice.about == About::Fetch);
        match asked {
            Some(Asked::Question) => {
                if let Some(held) = self.fetching.question.take()
                    && read
                {
                    self.fetching.pass = true;
                    self.ask(held.ask, held.line, held.words, held.origin, held.at, cx);
                    self.fetching.pass = false;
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
    /// its own row's in the task list (`App.task_allow`). A grouping's
    /// covers its view's totals while no filter is typed in it.
    pub(crate) fn allow_task(&mut self, id: TaskId, cx: &mut Context<Self>) {
        let task = self.tasks.get(id).cloned();
        if self.tasks.allow(id)
            && let Some(task) = task
            && matches!(task.kind, Kind::Group | Kind::Duplicates)
        {
            self.fetching.totals_allowed.push(task.view);
        }
        self.start_tasks(cx);
        self.publish_views();
        self.sync_fetch(cx);
        cx.notify();
    }

    /// A held question is dropped: the next command was run.
    pub(super) fn drop_held_question(&mut self) {
        self.fetching.question = None;
    }

    /// What a profile's stage would fetch of the remote file the view in
    /// front reads: its column whole, and the filters' it's read under
    /// (`crate::profile::Fetch`). None for any other source.
    pub(super) fn profile_fetch(&self, cx: &App) -> Option<crate::profile::Fetch> {
        let remote = self.remote.as_ref()?;
        let (size, _) = remote.facts.as_ref()?;
        let current = self.views()?.current();
        if !self.reads_file_rows(current, cx) {
            return None;
        }
        let Load::Open { view, .. } = &self.load else {
            return None;
        };
        let filters: Vec<String> = view
            .filters()
            .columns()
            .into_iter()
            .map(str::to_owned)
            .collect();
        let (footer, size, host) = (remote.footer.clone(), *size, remote.address.host());
        Some(std::rc::Rc::new(move |reading, column: &str| {
            use crate::profile::Reading;
            let step = match reading {
                Reading::Sample => Step::Sample,
                Reading::Rows | Reading::Shape => Step::Exact,
            };
            let mut reads = vec![column];
            reads.extend(filters.iter().map(String::as_str));
            crate::remote::ask(step, Some(&[&reads]), footer.as_ref(), size, &host)
        }))
    }

    /// A profile's stage asked before it fetched, allowed (the panel's
    /// press, `App.profile_fetch`).
    pub(crate) fn profile_allow(&mut self, column: &str, cx: &mut Context<Self>) {
        self.profiling.allow(column);
        cx.notify();
    }

    /// A selection's figures of view `view` on a remote file: asked first
    /// past the line where it covers every row of its columns (a whole
    /// column's summary), its columns whole and the filters' it's read
    /// under; none once `allowed`, and for any smaller range.
    pub(super) fn summary_asks(
        &self,
        view: ViewId,
        selected: &crate::summary::Selected,
        allowed: bool,
        cx: &App,
    ) -> Option<Asks> {
        if allowed || self.remote.is_none() || !self.reads_file_rows(view, cx) {
            return None;
        }
        let (table, controller) = self.view_parts(view)?;
        let rows = table.read(cx).rows();
        if selected.rows.start > 0 || selected.rows.end < rows {
            return None;
        }
        let columns = controller.sql_columns();
        let mut reads: Vec<&str> = selected
            .columns
            .iter()
            .filter_map(|&index| columns.get(index).map(|column| column.name.as_str()))
            .collect();
        reads.extend(controller.filters().columns());
        self.remote_figure(Step::Summary, Some(&[&reads]))?.1
    }

    /// The readout's press on view `view`'s whole column's summary, asked
    /// before it fetched (`App.summary_fetch`).
    pub(crate) fn summary_allow(&mut self, cx: &mut Context<Self>) {
        if let Some(current) = self.views().map(crate::views::Views::current) {
            self.readout_event(current, crate::summary::readout::Event::Allow, cx);
        }
    }

    /// The file closed: nothing it asked is held.
    pub(super) fn forget_fetching(&mut self) {
        self.fetching = Fetching::default();
    }

    /// Task `id`, just started, fetches about `whole` bytes of the remote
    /// file: its line counts them as they come ("38 of 318 MB from
    /// huggingface.co"), a bar of its figure, read every [`FETCH_POLL`]
    /// while it runs. An export's line is its own (its bytes written). The
    /// count is the file's one read counter's, so the table's own page reads
    /// meanwhile are in it too: no read can be told apart by who asked.
    pub(super) fn watch_fetch(&mut self, id: TaskId, whole: u64, cx: &mut Context<Self>) {
        let (Some(counter), Some(remote)) = (self.read_counter.clone(), &self.remote) else {
            return;
        };
        let host = remote.address.host();
        let step = match self.tasks.get(id).map(|task| task.kind) {
            Some(Kind::Sort) => Step::Sort,
            _ => Step::Filter,
        };
        let start = counter.get();
        let say = move |this: &mut Self| {
            let done = counter.get().saturating_sub(start);
            this.tasks.set_progress(
                id,
                Some(Progress {
                    done: done.min(whole),
                    whole,
                }),
                crate::remote::fetched(step, done, whole, &host),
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
            line: words.line,
            screen: words.screen,
            view: words.view,
            top,
            at: top + gap,
        })
    }

    /// A press in the ask in the table's place: the shown table's held
    /// pages it covers are read.
    pub fn allow_rows(&mut self, view: bool, cx: &mut Context<Self>) {
        let Load::Open { table, .. } = &self.load else {
            return;
        };
        let allow = if view {
            crate::table::Allow::View
        } else {
            crate::table::Allow::Screen
        };
        if table.read(cx).delegate().allow(allow) {
            cx.notify();
        }
    }
}
