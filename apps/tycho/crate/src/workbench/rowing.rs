//! A view's rows in the workbench: each view's machine (`crate::rows`) is
//! sent what happened, and what it answers is carried out, in order.
//! Nothing here decides anything about a view's rows: which filters and
//! sort they have, what's built for them, and what the log says of each
//! step are the machine's. What's left here is what can be refused before
//! a build is asked ([`Workbench::rows_refusal`], as a command's plan is
//! checked), the SQL and the queue's side of a build, and the table.
//!
//! Events are taken one at a time: one that comes while another's effects
//! are carried out (a copy refused as it's asked) waits for them.

use std::collections::VecDeque;

use gpui_kit::*;

use super::{About, Load, Notice, Workbench};
use crate::filter::{Filters, SortView};
use crate::log::Building;
use crate::rows::{Effect, Event, JobId, Machine, Over, Rows, RowsFrom};
use crate::table::{CopyOf, RowTable, Taking};
use crate::task::TaskId;
use crate::view::{Controller, Of, ViewState};
use crate::views::ViewId;

/// A view's rows' condition: its own filters' alone, or written over the
/// file's source where it reads the file again ("Show all rows").
enum Condition {
    Own(Option<String>),
    Over(Box<super::tasks::WriteOver>),
}

/// What the workbench keeps to send its views' rows their events.
#[derive(Default)]
pub(super) struct Rowing {
    /// The id the log gives its next entry, set before each event, and the
    /// one job counter across views and files.
    ids: crate::rows::Ids,
    /// The events waiting for the one being carried out.
    queue: VecDeque<(ViewId, Event)>,
    draining: bool,
    /// The jobs out: what each builds, and its index's task in the queue.
    out: Vec<(JobId, Out)>,
}

#[derive(Clone, Copy)]
struct Out {
    building: Building,
    task: Option<TaskId>,
}

impl Rowing {
    /// Nothing waits and no job is out: the file closed.
    pub(super) fn clear(&mut self) {
        self.queue.clear();
        self.out.clear();
    }

    fn take(&mut self, job: JobId) -> Option<Out> {
        let at = self.out.iter().position(|(out, _)| *out == job)?;
        Some(self.out.remove(at).1)
    }

    /// The engine stopped: no job out is its successor's, and an answer
    /// still to come names one its view's rows no longer wait for.
    pub(super) fn forget_jobs(&mut self) {
        self.out.clear();
    }

    /// The job whose index task `task` builds.
    pub(super) fn job_of(&self, task: TaskId) -> Option<JobId> {
        self.out
            .iter()
            .find(|(_, out)| out.task == Some(task))
            .map(|(job, _)| *job)
    }
}

/// Why a build failed, in the words its step's reply ends with. One whose
/// `CREATE` ended the views' database says so in Tycho's words, not DuckDB's
/// of a database: its turn's end tells the recovery.
fn unstored(why: String) -> String {
    if crate::chunked::ended_database(&why) {
        crate::recovery::words::UNSTORED.to_owned()
    } else {
        why.trim_end_matches('.').to_owned()
    }
}

/// View `id`'s table and controller in `load`, shown or parked.
pub(super) fn parts(load: &Load, id: ViewId) -> Option<(&Entity<RowTable>, &Controller)> {
    let Load::Open {
        views, table, view, ..
    } = load
    else {
        return None;
    };
    if views.current() == id {
        return Some((table, view));
    }
    let parked = views.get(id)?.payload.parked.as_ref()?;
    Some((&parked.table, &parked.view))
}

/// A sort by name as the controller holds it, by its column's index.
pub(super) fn sort_index(
    controller: &Controller,
    sort: Option<&SortView>,
) -> Option<(usize, crate::filter::Direction)> {
    let sort = sort?;
    let index = controller
        .columns()
        .iter()
        .position(|column| column.name == sort.column)?;
    Some((index, sort.direction))
}

/// The table's key as the machine names a sort.
fn sort_view(controller: &Controller, key: seiza_tall_table::Sort) -> Option<SortView> {
    Some(SortView {
        column: controller.columns().get(key.column)?.name.clone(),
        direction: crate::filter::Direction::of(key.direction),
    })
}

impl Workbench {
    /// View `view`'s rows' machine.
    pub(super) fn machine(&self, view: ViewId) -> Option<&Machine> {
        Some(&self.views()?.get(view)?.payload.machine)
    }

    /// The shown view's rows' machine.
    pub(super) fn shown_machine(&self) -> Option<&Machine> {
        Some(&self.views()?.shown().payload.machine)
    }

    /// The filters the shown table's rows are chosen by.
    pub(super) fn shown_filters(&self) -> Filters {
        self.shown_machine()
            .map(|machine| machine.shown().filters.clone())
            .unwrap_or_default()
    }

    /// The view whose table is `table`, shown or parked.
    pub(super) fn view_of(&self, table: &Entity<RowTable>) -> Option<ViewId> {
        let views = self.views()?;
        views
            .list()
            .iter()
            .map(|view| view.id)
            .find(|&id| parts(&self.load, id).is_some_and(|(held, _)| held == table))
    }

    /// Log entry `id`'s reply, as the bar says it.
    pub(super) fn reply_of(&self, id: u32) -> crate::log::Reply {
        self.log
            .entries()
            .iter()
            .find(|entry| entry.id == id)
            .map_or(crate::log::Reply::Counting, |entry| entry.reply.clone())
    }

    /// `event` happened to view `view`'s rows: its machine hears it, and
    /// what it answers is carried out, after any event before it.
    pub(super) fn rows_event(&mut self, view: ViewId, event: Event, cx: &mut Context<Self>) {
        self.rowing.queue.push_back((view, event));
        if self.rowing.draining {
            return;
        }
        self.rowing.draining = true;
        while let Some((view, event)) = self.rowing.queue.pop_front() {
            self.rows_heard(view, event, cx);
        }
        self.rowing.draining = false;
        self.sync_sort_tasks(None, cx);
        // What the holder does of a stop, once the rows have answered: a
        // task queued again, the recovery told the shown view's rows are
        // settled (`recovering`).
        self.holds(cx);
        self.publish_view();
        self.publish_views();
        cx.notify();
    }

    /// One event, heard and carried out. A view closed since hears
    /// nothing: its jobs went with its table.
    fn rows_heard(&mut self, view: ViewId, event: Event, cx: &mut Context<Self>) {
        // What the job named was building, and its place among the jobs
        // out given up: it has answered.
        let answered = match &event {
            Event::IndexIn { job, .. } | Event::CopyIn { job } | Event::Failed { job, .. } => {
                self.rowing.take(*job)
            }
            // The build that was running when the engine stopped fails as
            // what it was: the job its view has out.
            Event::Lost { blamed: Some(_) } => self
                .machine(view)
                .and_then(Machine::job)
                .and_then(|job| self.rowing.take(job)),
            _ => None,
        };
        let failed = answered.map_or(Building::Index, |out| out.building);
        self.kept_rows_event(view, &event);
        let mut ids = self.rowing.ids;
        ids.entry = self.log.next_id();
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        let Some(slot) = views.get_mut(view) else {
            return;
        };
        let effects = slot.payload.machine.handle(event, &mut ids);
        self.rowing.ids = ids;
        // A view that closes says its refusal on the view shown in its
        // place: a line about whichever is shown.
        let closes = effects.contains(&Effect::ViewClosed);
        let about = (!closes).then_some(view);
        // Only a refusal's line: a Stop on the view shown sends a clear,
        // which can leave a line about something else up.
        let refused = effects
            .iter()
            .any(|out| matches!(out, Effect::Notice(notice) if notice.refuses()));
        let lost = crate::rows::lost(&effects);
        let landed = effects.iter().find_map(|out| match out {
            Effect::TableTakes { rows, .. } => Some(rows.clone()),
            _ => None,
        });
        for effect in effects {
            match effect {
                Effect::Notice(notice) => self.rows_said(notice, about),
                Effect::ViewClosed => {}
                effect => self.carry(view, effect, failed, cx),
            }
        }
        self.place_back(view, cx);
        // What is kept of the view keeps what it lost to a failure.
        self.kept_rows_heard(view, landed.as_ref(), lost);
        // Once the event's effects are carried out, with the window: its
        // table still holds what they give up.
        if closes {
            let (window, this) = (self.window, cx.entity().downgrade());
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        // Not the visitor's close: what is kept of it stays.
                        this.close_unopened(view, refused, window, cx);
                    });
                });
            });
        }
    }

    /// View `view`'s table has rows again after the engine stopped: where
    /// they are the ones it drew then, it stands over them as it did (a
    /// sort's order and a grouping's are total, so each number is the same
    /// row's). Over any others it stays at the top, and the place goes.
    fn place_back(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        let Some(slot) = views.get_mut(view) else {
            return;
        };
        let machine = &slot.payload.machine;
        if slot.payload.place.is_none() || machine.down() || machine.making() || machine.forgot() {
            return;
        }
        let same = |(rows, _): &(Rows, crate::table::Place)| rows == machine.shown();
        let Some((_, place)) = slot.payload.place.take().filter(same) else {
            return;
        };
        let Some((table, _)) = parts(&self.load, view) else {
            return;
        };
        table
            .clone()
            .update(cx, |table, cx| crate::table::give_back(table, &place, cx));
        self.readout_rows_changed(view, cx);
    }

    /// Carries out one effect for view `view`.
    fn carry(&mut self, view: ViewId, effect: Effect, failed: Building, cx: &mut Context<Self>) {
        let Some((table, controller)) = parts(&self.load, view) else {
            return;
        };
        let table = table.clone();
        match effect {
            Effect::StartIndex { job, filters } => self.start_index(view, job, &filters, cx),
            Effect::StartCopy {
                job,
                sort,
                over,
                index,
            } => {
                let of = match (over, index) {
                    (Over::OnScreen, _) => CopyOf::OnScreen,
                    (Over::ToCome, Some(index)) => CopyOf::Index(index),
                    (Over::ToCome, None) => CopyOf::EveryRow,
                };
                self.start_copy(view, job, &sort, of, cx);
            }
            Effect::GiveUp { job } => {
                // Its index's task, running, says it's stopping until
                // DuckDB answers the cancel (a waiting one leaves as its
                // turn ends).
                if let Some(Out {
                    task: Some(task), ..
                }) = self.rowing.take(job)
                {
                    self.tasks.stop(task);
                }
                table.read(cx).delegate().forget(job);
            }
            Effect::DropTable { job } => table.read(cx).delegate().forget(job),
            Effect::TableTakes { rows, from, copy } => {
                let keys = sort_index(controller, rows.sort.as_ref())
                    .map(|(index, direction)| seiza_tall_table::Sort::new(index, direction.table()))
                    .into_iter()
                    .collect();
                let from = match from {
                    RowsFrom::OnScreen => Taking::OnScreen,
                    RowsFrom::Index(job) => Taking::Index(job),
                    RowsFrom::EveryRow => Taking::EveryRow,
                };
                let landed = table.update(cx, |table, cx| {
                    crate::table::land(table, from, keys, copy, cx)
                });
                // The table couldn't take the sort, or the rows it was to
                // read weren't held (not expected): said, and the view's
                // rows follow the order it kept. Loud while measuring, so a
                // check that meets it fails: what the machine believes is
                // on screen may not be. Kept here as a fallback
                // (`docs/DECISIONS.md`, "Scope", 2026-12-04): if a check
                // meets it, it becomes a machine event, not another branch.
                if let Err(refused) = landed {
                    crate::targets::unexpected(&format!(
                        "the table refused a land: {}",
                        refused.message
                    ));
                    self.rows_notice(
                        format!("Couldn't sort: {}.", refused.message.trim_end_matches('.')),
                        Some(view),
                    );
                    self.arrow_pressed(&table, table.read(cx).sort().first().copied(), false, cx);
                }
                // A grouped view's totals follow the filters its rows show.
                self.totals_take(view, rows.filters, cx);
                // Other rows under the selection: its figures are read
                // again.
                self.readout_rows_changed(view, cx);
            }
            Effect::Controller { rows, back_to } => self.controller_takes(view, &rows, back_to, cx),
            Effect::ViewClosed | Effect::Notice(_) => {}
            Effect::Forgotten => self.forget_tables(view, cx),
            effect @ (Effect::Says { .. }
            | Effect::Ended { .. }
            | Effect::Rebased { .. }
            | Effect::StepAdded { .. }) => {
                let with = crate::log::Carrying {
                    view,
                    controller,
                    failed,
                    at: crate::log::now(),
                };
                self.log.carry(&effect, &with);
            }
        }
    }

    /// A line of the frame's notice about the rows, of view `about` (none:
    /// of whichever is shown).
    fn rows_said(&mut self, notice: crate::rows::Notice, about: Option<ViewId>) {
        use crate::rows::Notice as Said;

        match notice {
            Said::CouldntFilter(why) => self.rows_notice(format!("Couldn't filter: {why}."), about),
            Said::CouldntSort(why) => self.rows_notice(format!("Couldn't sort: {why}."), about),
            Said::Back(why) => {
                self.notice = Some(Notice::new(why.into(), true, About::Back).of(about));
            }
            // The visitor acted: a refusal's line goes, and the line that
            // said DuckDB was started again.
            Said::Cleared => {
                self.clear_notice_about(&[
                    About::Refused,
                    About::Back,
                    About::Click,
                    About::Copy,
                    About::Recovered,
                ]);
            }
            Said::Landed => self.clear_notice_about(&[About::NoRows]),
            // A filter that leaves no row is applied, and said. A view
            // that says why it has none (`duplicates` with nothing
            // repeating) has said it.
            Said::NoRows => {
                self.clear_notice_about(&[About::NoRows]);
                let answered = self
                    .views()
                    .is_some_and(|views| views.shown().payload.answer.is_some());
                if self.notice.is_none() && !answered {
                    self.notice = Some(
                        Notice::new(
                            "No row matches the filters: undo, or clear one.".into(),
                            false,
                            About::NoRows,
                        )
                        .of(about),
                    );
                }
            }
        }
    }

    /// The condition view `view`'s rows are kept by under `filters`:
    /// theirs, and for every group's rows ("Show all rows") their
    /// grouping's, written by the one function that writes each. None
    /// keeps every row.
    pub(super) fn rows_condition_of(
        &self,
        view: ViewId,
        filters: &Filters,
        cx: &App,
    ) -> Result<Option<String>, String> {
        match self.rows_condition_over(view, filters)? {
            Condition::Own(own) => Ok(own),
            Condition::Over(write) => {
                let (source, _) = self.file_parts(cx).ok_or("the file is closed")?;
                write(&source).map(Some)
            }
        }
    }

    /// [`Workbench::rows_condition_of`], written where it names the file
    /// (every group's rows read again inside an `EXISTS`) from the source
    /// it's given: a build writes it at its turn, from the file as it is
    /// then (`ViewRows::filter_job_over`).
    fn rows_condition_over(&self, view: ViewId, filters: &Filters) -> Result<Condition, String> {
        let Some((_, controller)) = parts(&self.load, view) else {
            return Ok(Condition::Own(None));
        };
        let own = controller.condition(filters).map_err(|(_, why)| why)?;
        let Some(Of::AllRows {
            grouping,
            filters: grouped,
        }) = controller.of()
        else {
            return Ok(Condition::Own(own));
        };
        Ok(Condition::Over(Box::new(super::tasks::all_rows_over(
            self.consent.clone(),
            grouping.clone(),
            grouped.clone(),
            controller.columns().to_vec(),
            own,
        ))))
    }

    /// [`Workbench::rows_condition_of`] the shown view.
    pub(super) fn rows_condition(
        &self,
        filters: &Filters,
        cx: &App,
    ) -> Result<Option<String>, String> {
        match self.views() {
            Some(views) => self.rows_condition_of(views.current(), filters, cx),
            None => Ok(None),
        }
    }

    /// Why view `view` can't be given `next`'s filters and sort, if
    /// something refuses them before any build is asked: filters that
    /// don't compile, a source still loading, a file that can't be
    /// sorted. Checked before the controller is touched, as a command's
    /// plan is, so the action is refused whole and never reaches the
    /// view's rows. In the notice's words.
    pub(super) fn rows_refusal(&self, view: ViewId, next: &Controller, cx: &App) -> Option<String> {
        use crate::view_rows::RowSource as _;

        // A view whose rows a task still makes is given them once they're
        // in: its source refuses nothing yet.
        if self.machine(view).is_none() || self.tasks.making(view).is_some() {
            return None;
        }
        let (table, now) = parts(&self.load, view)?;
        let rows = table.read(cx).delegate().view();
        let source = rows.query();
        if next.filters() != now.filters() {
            let refused = self
                .rows_condition_of(view, next.filters(), cx)
                .err()
                .or_else(|| source.busy().filter(|_| !next.filters().is_empty()));
            if let Some(why) = refused {
                return Some(format!("Couldn't filter: {}.", why.trim_end_matches('.')));
            }
        }
        if next.sort() != now.sort() && next.sort().is_some() {
            let refused = next
                .sort_refusal()
                .map(str::to_owned)
                .or_else(|| next.no_order_said(next.sort()?.0))
                .or_else(|| source.busy())
                // The rows it would copy are known only where they stay: a
                // filter still building has others, judged at its copy.
                .or_else(|| {
                    let stay = self
                        .machine(view)
                        .is_some_and(|machine| machine.shown().filters == *next.filters());
                    (stay && next.filters() == now.filters())
                        .then(|| source.refuse_sort(rows.rows_in_view()))
                        .flatten()
                });
            if let Some(why) = refused {
                return Some(format!("Couldn't sort: {}.", why.trim_end_matches('.')));
            }
        }
        None
    }

    /// Starts `filters`' index as `job`: built by the engine when the
    /// queue gives its turn, and told to the view's rows as it answers.
    fn start_index(&mut self, view: ViewId, job: JobId, filters: &Filters, cx: &mut Context<Self>) {
        use crate::view_rows::RowSource as _;

        let Some((table, controller)) = parts(&self.load, view) else {
            return;
        };
        let table = table.clone();
        let all_rows = matches!(controller.of(), Some(Of::AllRows { .. }));
        // Its SQL is written at its turn, the file's name with it where the
        // condition reads the file again.
        let built = self
            .rows_condition_over(view, filters)
            .and_then(|condition| {
                let rows = table.read(cx).delegate().view();
                match condition {
                    Condition::Over(write) => {
                        // Refused now if it can't be written now.
                        let (source, _) = self.file_parts(cx).ok_or("the file is closed")?;
                        write(&source)?;
                        rows.filter_job_over(write)
                    }
                    // Filters that compile to nothing keep every row:
                    // there are some, so that can't be.
                    Condition::Own(sql) => rows.filter_job(sql.ok_or("no filter compiled")?),
                }
            });
        let built = match built {
            Ok(built) => built,
            Err(why) => {
                let why = why.trim_end_matches('.').to_owned();
                return self.rows_event(view, Event::Failed { job, why }, cx);
            }
        };
        let turn = crate::view_rows::Turn::new();
        let built = built.after(turn.clone());
        let rows = table.read(cx).delegate().view().query().rows();
        table
            .read(cx)
            .delegate()
            .building_index(job, built.handle());
        let name = self
            .views()
            .and_then(|views| views.get(view))
            .map(|view| view.name.text())
            .unwrap_or_default();
        // Its turn ends after its checkpoint: the task runs on to there,
        // whatever became of the job.
        cx.spawn(async move |this, cx| {
            let (result, settle) = built.answer().await;
            let _ = this.update(cx, |this, cx| {
                this.index_answered(view, &table, job, result, cx);
            });
            settle.finish().await;
        })
        .detach();
        let task = self.queue_turn(
            crate::task::Kind::Filter,
            view,
            format!("Filtering {name}"),
            format!("the filter of {name}"),
            Some(rows),
            crate::peak::Build::Index {
                rows,
                condition: all_rows,
            },
            super::tasks::Work::Turn(turn),
            cx,
        );
        self.rowing.out.push((
            job,
            Out {
                building: Building::Index,
                task,
            },
        ));
    }

    /// `job`'s index answered: held by its table until the view's rows
    /// take it, or failed. One given up meanwhile says nothing.
    fn index_answered(
        &mut self,
        view: ViewId,
        table: &Entity<RowTable>,
        job: JobId,
        result: Result<Option<crate::view_rows::Filtered>, String>,
        cx: &mut Context<Self>,
    ) {
        // The engine stopped under it: its view's rows hear of the stop,
        // never of a build that failed.
        if !matches!(result, Ok(Some(_))) && self.engine_went_down(cx) {
            return;
        }
        let rows = table.read(cx).delegate();
        let event = match result {
            Ok(Some(index)) => {
                let count = index.rows();
                rows.index_built(job, index)
                    .then_some(Event::IndexIn { job, count })
            }
            // Canceled by other than its view's rows (not expected).
            Ok(None) => rows.index_failed(job).then(|| Event::Failed {
                job,
                why: "it stopped".into(),
            }),
            Err(why) => rows.index_failed(job).then(|| Event::Failed {
                job,
                why: unstored(why),
            }),
        };
        if let Some(event) = event {
            self.rows_event(view, event, cx);
        }
    }

    /// Starts (or joins) the copy sorted by `sort` of `of` as `job`, built
    /// off its table; refused as it's asked, the job failed.
    fn start_copy(
        &mut self,
        view: ViewId,
        job: JobId,
        sort: &SortView,
        of: CopyOf,
        cx: &mut Context<Self>,
    ) {
        let Some((table, controller)) = parts(&self.load, view) else {
            return;
        };
        let table = table.clone();
        self.rowing.out.push((
            job,
            Out {
                building: Building::Copy,
                task: None,
            },
        ));
        let started = match sort_index(controller, Some(sort)) {
            Some((index, direction)) => {
                let key = seiza_tall_table::Sort::new(index, direction.table());
                table
                    .update(cx, |table, cx| {
                        table.delegate_mut().start_copy(job, key, of, cx)
                    })
                    .map_err(|refused| refused.message.to_string())
            }
            None => Err("There's no such column".to_owned()),
        };
        if let Err(why) = started {
            let why = why.trim_end_matches('.').to_owned();
            self.rows_event(view, Event::Failed { job, why }, cx);
        }
    }

    /// `job`'s copy came out for `table`'s view (`table::Rows::on_built`).
    pub(super) fn copy_built(
        &mut self,
        table: &Entity<RowTable>,
        job: JobId,
        result: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        seiza::marks::mark("tycho:sort-built");
        // The engine stopped under it: its view's rows hear of the stop,
        // never of a copy that failed.
        if result.is_err() && self.engine_went_down(cx) {
            return;
        }
        let Some(view) = self.view_of(table) else {
            return table.read(cx).delegate().forget(job);
        };
        let event = match result {
            Ok(()) => Event::CopyIn { job },
            Err(why) => Event::Failed {
                job,
                why: unstored(why),
            },
        };
        self.rows_event(view, event, cx);
    }

    /// A header arrow's press on `table` (`table::Rows::on_arrow`): a step
    /// as a typed sort is, its entry in the log where it was pressed. Not
    /// `pressed`: the table's own clear of a sort it refused.
    pub(super) fn arrow_pressed(
        &mut self,
        table: &Entity<RowTable>,
        key: Option<seiza_tall_table::Sort>,
        pressed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.view_of(table) else {
            return;
        };
        // An arrow pressed while DuckDB is down is refused whole.
        let shown = self.views().is_some_and(|views| views.current() == view);
        if pressed && shown && self.refused_down(cx) {
            return;
        }
        let Some((_, controller)) = parts(&self.load, view) else {
            return;
        };
        let sort = key.and_then(|key| sort_view(controller, key));
        // Nothing to sort, nothing changed, or nothing to hear it.
        if self.machine(view).is_none_or(|machine| {
            machine.is_unmade() || machine.down() || machine.asked().sort == sort
        }) {
            return;
        }
        if !pressed {
            let clear = |entry, rows| Event::Unsorted { entry, rows };
            return self.sort_own(view, sort.as_ref(), clear, cx);
        }
        // Refused whole before any build is asked, as a typed sort is.
        let mut next = controller.clone();
        next.set_sort(sort_index(controller, sort.as_ref()));
        if let Some(why) = self.rows_refusal(view, &next, cx) {
            self.log
                .sort_refused(view, &next, why.clone(), crate::log::now());
            self.rows_notice(why, Some(view));
            cx.notify();
            return;
        }
        let step = |entry, rows| Event::Step { entry, rows };
        self.sort_own(view, sort.as_ref(), step, cx);
    }

    /// View `view`'s controller takes `rows`; with `back_to`, the whole
    /// state of that entry, the log's current one again, and its table
    /// the columns' arrangement with it.
    fn controller_takes(
        &mut self,
        view: ViewId,
        rows: &Rows,
        back_to: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        let state: Option<ViewState> = back_to.and_then(|id| {
            let entry = self.log.entries().iter().find(|entry| entry.id == id)?;
            entry.view.clone()
        });
        let Some((table, controller)) = self.view_parts_mut(view) else {
            return;
        };
        let before = controller.clone();
        let mut refused = None;
        if let Some(state) = &state
            && let Err(why) = controller.restore(state)
        {
            refused = Some(format!("Couldn't go back: {why}."));
        }
        controller.set_filters(rows.filters.clone());
        let sort = sort_index(controller, rows.sort.as_ref());
        controller.set_sort(sort);
        if state.is_some() {
            let columns = !controller.same_columns(&before);
            let calls = controller.calls();
            let pinned = table.update(cx, |table, cx| {
                calls.arrange(columns, table, cx);
                table.pinned()
            });
            controller.set_pinned(pinned);
        }
        // A state the controller refuses (a failure's, which nothing
        // checks first): the view's rows say it, held while it's parked.
        if let Some(why) = refused {
            self.rows_event(view, Event::BackRefused { why }, cx);
        }
    }

    /// Stop of view `view`'s filters' build (its task's Stop). Checked
    /// first, as every Stop is: where it would make an earlier entry
    /// current again and the controller refuses its state, the Stop
    /// carries the refusal.
    pub(super) fn stop_build(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let stop = Event::StopBuild { refused: None };
        let refused = self.falls_back_refused(view, &stop);
        self.rows_event(view, Event::StopBuild { refused }, cx);
    }

    /// Why the controller refuses the state of the entry `event` would
    /// make current again in view `view`, if it would and it does: tried
    /// on a copy of the view's rows, which hears nothing.
    fn falls_back_refused(&self, view: ViewId, event: &Event) -> Option<String> {
        let mut tried = self.machine(view)?.clone();
        let mut ids = self.rowing.ids;
        ids.entry = self.log.next_id();
        let back_to = tried
            .handle(event.clone(), &mut ids)
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Controller { back_to, .. } => back_to,
                _ => None,
            })?;
        self.state_refused(view, back_to)
    }

    /// Why view `view`'s controller refuses log entry `id`'s state, if it
    /// does.
    fn state_refused(&self, view: ViewId, id: u32) -> Option<String> {
        let entry = self.log.entries().iter().find(|entry| entry.id == id)?;
        let state = entry.view.clone()?;
        let (_, controller) = parts(&self.load, view)?;
        let refused = controller.clone().restore(&state).err()?;
        Some(format!("Couldn't go back: {refused}."))
    }

    /// Stop of view `view`'s sort (its task's Stop, its chip's ×): where
    /// no waiting step set the sort, the Stop is the visitor's own step
    /// (`Machine::sort_step`), sent in its place.
    pub(super) fn stop_sort(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let Some(step) = self.machine(view).map(Machine::sort_step) else {
            return;
        };
        // The visitor's own step, refused whole while the view is down, as
        // every step is (the model's `step`, `Model::refused_down`).
        if step.is_some() && self.machine(view).is_some_and(Machine::down) {
            if self.views().is_some_and(|views| views.current() == view) {
                self.refused_down(cx);
            }
            return;
        }
        let Some(sort) = step else {
            // Checked first, as every Stop is: where it would make an
            // earlier entry current again and the controller refuses its
            // state, the Stop carries the refusal.
            let refused = self.falls_back_refused(view, &Event::StopSort { refused: None });
            return self.rows_event(view, Event::StopSort { refused }, cx);
        };
        let step = |entry, rows| Event::Step { entry, rows };
        self.sort_own(view, sort.as_ref(), step, cx);
    }

    /// A sort's step with no command behind it (an arrow's press, a Stop
    /// that is a step): the controller takes `sort`, the log its entry,
    /// and the view's rows `event` of both.
    fn sort_own(
        &mut self,
        view: ViewId,
        sort: Option<&SortView>,
        event: impl FnOnce(u32, Rows) -> Event,
        cx: &mut Context<Self>,
    ) {
        let Some((_, controller)) = self.view_parts_mut(view) else {
            return;
        };
        let sort = sort_index(controller, sort);
        controller.set_sort(sort);
        let rows = Rows::of(&controller.view());
        let Some((_, controller)) = parts(&self.load, view) else {
            return;
        };
        let entry = self.log.sorted(view, controller, crate::log::now());
        self.rows_event(view, event(entry, rows), cx);
    }

    /// A chip's × while its step builds (`frame::stop_chip`): `sort` stops
    /// the shown view's sort (a filter's row has its own,
    /// `stop_one_filter`). One that's no longer waiting (its build in
    /// since the page drew it) does nothing: the page sends a chip's own
    /// command at rest.
    pub(crate) fn stop_chip(&mut self, chip: &str, cx: &mut Context<Self>) {
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return;
        };
        if chip == "sort" && self.shown_machine().is_some_and(Machine::sort_waits) {
            self.stop_sort(view, cx);
        }
    }

    /// A waiting filter's row's Stop, the filter named by its command
    /// (`frame::filter_command`): that filter alone, or the whole build
    /// where its step can't be taken alone, which the view's rows decide.
    /// Checked first, as every Stop is: where it would make an earlier
    /// entry current again and the controller refuses its state, the Stop
    /// carries the refusal.
    pub(crate) fn stop_one_filter(&mut self, line: &str, cx: &mut Context<Self>) {
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return;
        };
        let Some(machine) = self.machine(view) else {
            return;
        };
        let Some(filter) = machine
            .asked()
            .filters
            .iter()
            .find(|filter| crate::frame::filter_command(filter) == line)
            .cloned()
        else {
            return;
        };
        let stop = Event::StopFilter {
            filter: filter.clone(),
            refused: None,
        };
        let refused = self.falls_back_refused(view, &stop);
        self.rows_event(view, Event::StopFilter { filter, refused }, cx);
    }

    /// View `view` is closing: its rows give up what they wait for and
    /// hold, at once, whatever waits to be heard.
    pub(super) fn close_rows(&mut self, view: ViewId, cx: &mut Context<Self>) {
        // Answers still waiting to be heard never are: their jobs leave
        // the jobs out with them.
        let (gone, kept) = std::mem::take(&mut self.rowing.queue)
            .into_iter()
            .partition(|(queued, _)| *queued == view);
        self.rowing.queue = kept;
        let gone: VecDeque<(ViewId, Event)> = gone;
        for (_, event) in gone {
            if let Event::IndexIn { job, .. } | Event::CopyIn { job } | Event::Failed { job, .. } =
                event
            {
                self.rowing.take(job);
            }
        }
        self.rows_heard(view, Event::Closed, cx);
        if let Some((table, _)) = parts(&self.load, view) {
            table.read(cx).delegate().forget_all();
        }
    }

    /// `undo`: the state of the log's entry the current one was taken
    /// from, current once it's given back. It adds no entry.
    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::log::Undo;

        match self.log.undo() {
            Some(Undo::To(target)) => match self.restore(&target.view, window, cx) {
                Ok(true) => {
                    self.went_back(&target, cx);
                    let text = format!("Back to: {}", target.words);
                    self.say("undone", text, Vec::new(), false, cx);
                }
                Ok(false) => {}
                Err(text) => self.say("refused", text, Vec::new(), true, cx),
            },
            // A read of the file: what it changed of the reading is set
            // back, another whole read, then the state it came from is
            // given back. Nothing of it left to set back (a later read
            // changed the same again): as any `undo`.
            Some(Undo::Read {
                target,
                before,
                after,
            }) => {
                let current = self.recovering.corrections();
                let back = current.set_back(&before, &after);
                if back == current {
                    return match self.restore(&target.view, window, cx) {
                        Ok(true) => {
                            self.went_back(&target, cx);
                            let text = format!("Back to: {}", target.words);
                            self.say("undone", text, Vec::new(), false, cx);
                        }
                        Ok(false) => {}
                        Err(text) => self.say("refused", text, Vec::new(), true, cx),
                    };
                }
                let asked = super::recovering::ReadAsked {
                    corrections: back,
                    step: None,
                    undo: Some(*target),
                    ask: self.asking,
                    replaced: None,
                };
                self.read_file_again(asked, window, cx);
            }
            // The step that opened the view: it closes, back to the view
            // it came from.
            // An export of it being written asks first.
            Some(Undo::Close { view, .. }) if self.exports_of(view) => {
                self.hold_for_export(super::exporting::Held::Undo { view }, cx);
            }
            Some(Undo::Close { view, to, words }) => {
                self.close_view(view, window, cx);
                // The view it came from, or, closed since, the one closing
                // went back to.
                self.switch_view(to, window, cx);
                let name = self
                    .views()
                    .map(|views| views.shown().name.text())
                    .unwrap_or_default();
                let text = format!(
                    "Undid {}: back to {name}",
                    crate::log::lowercase_first(&words)
                );
                self.say("undone", text, Vec::new(), false, cx);
            }
            Some(Undo::There) => self.say(
                "nothing",
                crate::written::merge::UNDO_THERE.into(),
                Vec::new(),
                false,
                cx,
            ),
            None if self.log.at_sheet_opening() => self.say(
                "nothing",
                "Nothing to undo on this sheet: undo doesn't cross the switch to it. read sheet opens another."
                    .into(),
                Vec::new(),
                false,
                cx,
            ),
            None => self.say("nothing", "Nothing to undo.".into(), Vec::new(), false, cx),
        }
    }

    /// Whether `undo` would read the file again now.
    pub(super) fn undo_reads(&self) -> bool {
        let Some(crate::log::Undo::Read { before, after, .. }) = self.log.undo() else {
            return false;
        };
        let current = self.recovering.corrections();
        current.set_back(&before, &after) != current
    }

    /// The way back on log entry `id` (`crate::frame::back_to`): its state,
    /// current again. It adds no entry; an entry with no state, or of a
    /// file since replaced, does nothing. An entry of another reading of
    /// a CSV reads the file as it was then (`Workbench::back_by_read`).
    pub(crate) fn back_to(&mut self, id: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.log.back_target(id) else {
            return;
        };
        if self.back_by_read(&target, window, cx) {
            return;
        }
        // No way back is taken while DuckDB is down: refused whole.
        if self.refused_down(cx) {
            return;
        }
        // Another view's entry: that view first.
        if !self.switch_view(target.view_id, window, cx) {
            return;
        }
        match self.restore(&target.view, window, cx) {
            Ok(true) => {
                self.went_back(&target, cx);
            }
            Ok(false) => return,
            // Pressed in the log, not the bar, so it's said in the frame's
            // line (the status bar's; a phone's under the top bar), as a
            // file refused is.
            Err(text) => {
                self.notice = Some(Notice::new(text.into(), true, About::Back));
            }
        }
        cx.notify();
    }

    /// `undo`'s read of the file ended: the state the read's step was
    /// taken from is given back in its view, what the read dropped there
    /// with it. A state the columns can't hold as they are now is refused
    /// as a way back is.
    pub(super) fn undo_read_ended(
        &mut self,
        target: &crate::log::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.switch_view(target.view_id, window, cx) {
            return;
        }
        match self.restore(&target.view, window, cx) {
            Ok(true) => self.went_back(target, cx),
            Ok(false) => {}
            Err(text) => {
                self.notice = Some(Notice::new(text.into(), true, About::Back));
            }
        }
        cx.notify();
    }

    /// `target`'s state was given back to the controller: its entry is
    /// current, and its view's rows hear of it.
    fn went_back(&mut self, target: &crate::log::Target, cx: &mut Context<Self>) {
        self.log.go(target);
        if let Some(entry) = self.log.current_id() {
            let rows = Rows::of(&target.view);
            self.rows_event(target.view_id, Event::Back { entry, rows }, cx);
        }
    }

    /// Gives the shown view's controller a log entry's state, its table
    /// the columns' arrangement, and the table focus: whether it could
    /// (none with no file open), or why not, for the caller to say,
    /// nothing changed: a state the controller won't take, or filters or
    /// a sort refused before a build. Its rows are the caller's
    /// to tell ([`Workbench::went_back`]).
    pub(super) fn restore(
        &mut self,
        state: &ViewState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        let Load::Open {
            table, view, views, ..
        } = &self.load
        else {
            return Ok(false);
        };
        let (table, id) = (table.clone(), views.current());
        let mut next = (**view).clone();
        if let Err(refused) = next.restore(state) {
            return Err(format!("Couldn't go back: {refused}."));
        }
        if let Some(why) = self.rows_refusal(id, &next, cx) {
            return Err(why);
        }
        let Load::Open { view, .. } = &mut self.load else {
            return Ok(false);
        };
        let columns = !view.same_columns(&next);
        **view = next;
        let calls = view.calls();
        let pinned = table.update(cx, |table, cx| {
            calls.arrange(columns, table, cx);
            table.pinned()
        });
        view.set_pinned(pinned);
        self.publish_view();
        let focus = table.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        Ok(true)
    }

    /// The shown table changed its widths, order, or pins: the view takes
    /// it, from the table as it is now, and a change the table made by
    /// itself (a drag; a command's own calls come back as none) is an
    /// entry in the log, a step that changes no rows.
    pub(super) fn table_changed(
        &mut self,
        table: &Entity<RowTable>,
        event: &seiza_tall_table::TallTableEvent,
        cx: &mut Context<Self>,
    ) {
        let (order, pinned) = {
            let table = table.read(cx);
            (table.order().to_vec(), table.pinned())
        };
        // A drag while DuckDB is down is no step: the table is given its
        // view back, and the notice says why.
        if self.shown_machine().is_some_and(Machine::down) {
            let Load::Open { view, .. } = &self.load else {
                return;
            };
            let mut tried = (**view).clone();
            if tried.take(event, &order, pinned) {
                let calls = view.calls();
                table.update(cx, |table, cx| calls.arrange(true, table, cx));
                self.refused_down(cx);
            }
            return;
        }
        let Load::Open { view, views, .. } = &mut self.load else {
            return;
        };
        let id = views.current();
        let before = (**view).clone();
        if view.take(event, &order, pinned) {
            let had = self.log.current_id();
            self.log
                .table_changed(&before, view, &self.drawn, crate::log::now());
            let rows = Rows::of(&view.view());
            if let Some(entry) = self.log.current_id()
                && Some(entry) != had
            {
                self.rows_event(id, Event::Step { entry, rows }, cx);
            }
            self.publish_view();
            cx.notify();
        }
        self.drawn = super::drawn_widths(table, cx);
    }
}

impl Workbench {
    /// The shown pivot's cells shaded by their size, or not (the view's
    /// switch, `view::Shade`): its pages answer no fill from the next
    /// frame, its columns as they were, and the log has an entry in
    /// words, which `undo` takes back. Nothing in a view that isn't a
    /// pivot's, or while DuckDB is down (said, as a drag then is).
    #[cfg(target_family = "wasm")]
    pub(crate) fn set_shade(&mut self, on: bool, cx: &mut Context<Self>) {
        use crate::view::Shade;

        let down = self.shown_machine().is_some_and(Machine::down);
        let Load::Open {
            table, view, views, ..
        } = &mut self.load
        else {
            return;
        };
        let shade = if on { Shade::Size } else { Shade::None };
        if view.spread_from().is_none() || view.shade() == shade {
            return;
        }
        if down {
            self.refused_down(cx);
            return;
        }
        let id = views.current();
        view.set_shade(shade);
        let calls = view.calls();
        let table = table.clone();
        table.update(cx, |table, cx| calls.arrange(false, table, cx));
        self.log.shaded(view, crate::log::now());
        let rows = Rows::of(&view.view());
        if let Some(entry) = self.log.current_id() {
            self.rows_event(id, Event::Step { entry, rows }, cx);
        }
        self.publish_view();
        cx.notify();
    }
}
