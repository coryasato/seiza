//! The workbench's slow tasks (`crate::task`): a grouping, "Show all rows",
//! and `duplicates`, each a query of every row in view sent in the
//! engine's background lane, one running across views. The queue is
//! `crate::task::Tasks`; here is what each sends, holds, and does with its
//! answer, and how a stop cancels it in DuckDB.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

use super::viewing::{Making, Stored};
use super::{Load, Workbench};
use crate::command::plan::Opening;
use crate::group::Grouping;
use crate::log::{Origin, Reply};
use crate::task::{Kind, TaskId};
use crate::view::{Controller, Of};
use crate::views::ViewId;

/// What a task waiting its turn will send.
pub(super) enum Work {
    /// A grouping's table, for view `view`, whose opening is log entry
    /// `entry`.
    Group {
        view: ViewId,
        entry: u32,
        ask: u32,
        grouping: Grouping,
        /// The file's columns, and its rows as a relation.
        columns: Vec<seiza_duckdb::sql::ColumnInfo>,
        scan: crate::profile::Scan,
        /// The rows in view it groups, where they're known: its stored
        /// count is checked against them.
        expected: Option<u64>,
    },
    /// "Show all rows": the index of every group's rows, for view `view`.
    AllRows {
        view: ViewId,
        entry: u32,
        ask: u32,
        job: seiza_duckdb::view::FilterJob<seiza_duckdb::view::EngineRunner>,
    },
    /// `duplicates` asked in view `from` (entry `entry`, a note until its
    /// view opens): the grouping of its columns stored, then read for how
    /// many keys repeat.
    Duplicates {
        from: ViewId,
        entry: u32,
        ask: u32,
        grouping: Grouping,
        repeated: crate::filter::Filter,
        shown: Vec<String>,
        columns: Vec<seiza_duckdb::sql::ColumnInfo>,
        scan: crate::profile::Scan,
        expected: Option<u64>,
    },
}

/// The task running: what cancels it in DuckDB, and its future.
pub(super) struct Running {
    pub(super) id: TaskId,
    /// Its log entry, and the command whose answer it is.
    entry: u32,
    ask: u32,
    cancel: Cancel,
    task: Task<()>,
}

enum Cancel {
    /// A query in flight (its id set as each is sent), and the table it
    /// may have stored before the cancel lands, dropped after it.
    Query {
        engine: seiza_duckdb::Engine,
        request: Rc<Cell<Option<seiza_duckdb::RequestId>>>,
        table: String,
    },
    Filter(seiza_duckdb::view::FilterHandle<seiza_duckdb::view::EngineRunner>),
}

impl Work {
    /// Its log entry, and the command whose answer it is.
    fn asked(&self) -> (u32, u32) {
        match self {
            Work::Group { entry, ask, .. }
            | Work::AllRows { entry, ask, .. }
            | Work::Duplicates { entry, ask, .. } => (*entry, *ask),
        }
    }
}

impl Running {
    /// Cancels it in DuckDB: what it stored is dropped once DuckDB is done
    /// with it.
    fn stop(self) {
        match self.cancel {
            Cancel::Query {
                engine,
                request,
                table,
            } => {
                if let Some(id) = request.take() {
                    engine.cancel(id);
                }
                drop(engine.query(&format!("DROP TABLE IF EXISTS {table}")).1);
            }
            Cancel::Filter(handle) => {
                handle.cancel();
                // Left to run to its end, as a view's own index is
                // (`Filtering::stop`): a cancel that lands after DuckDB
                // finished the `CREATE` still builds the index, and only
                // the job, once it answers, drops it. Its answer finds its
                // task gone (`task_ended`).
                self.task.detach();
            }
        }
    }
}

/// What a task came back with.
enum Outcome {
    Stored {
        table: String,
        stored: crate::group::Stored,
    },
    Filtered(seiza_duckdb::view::Filtered),
}

/// The waiting tasks' work, and the one running.
#[derive(Default)]
pub(super) struct Works {
    pending: Vec<(TaskId, Work)>,
    pub(super) running: Option<Running>,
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
            && !matches!(opening, Opening::Duplicates { .. } | Opening::Rows { .. })
        {
            refuse(self, why.to_string(), cx);
            return;
        }
        let Some((source, file)) = self.file_parts(cx) else {
            return;
        };
        let file_columns = file.columns().to_vec();
        let scan = scan_of(&source);
        // The rows the shown view keeps, once its filters' index is built.
        // Unknown while an action's filter is still being built: counted
        // by the task then.
        let expected = match &self.load {
            Load::Open { table, view, .. } => {
                let applied = self.rows_applied == view.filters() && self.filtering.is_none();
                applied.then(|| table.read(cx).rows())
            }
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
                let base = crate::views::group_name(&keys);
                let view = Controller::made_of(
                    crate::view::SourceView {
                        rows: 0,
                        ..file.view().source
                    },
                    &columns,
                    Of::Grouping(grouping.clone()),
                );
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
                };
                let id = match self.add_view(making, from, cx) {
                    Ok(id) => id,
                    Err(why) => return refuse(self, why, cx),
                };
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
                let label = format!("Grouping {base}");
                self.log.settle(entry, Reply::Asking(format!("{label}…")));
                self.say("asking", format!("{label}…"), vec![step.words], false, cx);
                self.queue_task(
                    Kind::Group,
                    id,
                    label,
                    format!("the grouping {base}"),
                    expected,
                    Work::Group {
                        view: id,
                        entry,
                        ask: self.asking,
                        grouping,
                        columns: file_columns,
                        scan,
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
                };
                let id = match self.add_view(making, from, cx) {
                    Ok(id) => id,
                    Err(why) => return refuse(self, why, cx),
                };
                self.opened_view(
                    id,
                    from,
                    Some(step.line),
                    step.words.clone(),
                    origin,
                    state,
                    window,
                    cx,
                );
                let reply = self.rows_reply(cx);
                self.say("done", reply.text(), vec![step.words], false, cx);
            }
            Opening::AllRows => {
                let (grouping, grouped) = match &self.load {
                    Load::Open { view, .. } => match view.of() {
                        Some(Of::Grouping(grouping)) => (grouping.clone(), view.filters().to_vec()),
                        _ => return,
                    },
                    _ => return,
                };
                let condition = match grouping.all_rows_sql(scan.clone(), &file_columns, &grouped) {
                    Ok(condition) => condition,
                    Err(why) => return refuse(self, why.to_string(), cx),
                };
                let name = self
                    .views()
                    .map(|views| views.shown().name.text())
                    .unwrap_or_default();
                let base = crate::views::all_rows_name(&name);
                let file_rows = file.view().source.rows;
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
                };
                let id = match self.add_view(making, from, cx) {
                    Ok(id) => id,
                    Err(why) => return refuse(self, why, cx),
                };
                let job = match self
                    .view_parts(id)
                    .map(|(table, _)| table.read(cx).delegate().view().filter_job(condition))
                {
                    Some(Ok(job)) => job.in_background(),
                    Some(Err(why)) => {
                        self.close_view(id, window, cx);
                        return refuse(self, why, cx);
                    }
                    None => return,
                };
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
                let rows = Some(file_rows);
                self.queue_task(
                    Kind::AllRows,
                    id,
                    label,
                    format!("the {base}"),
                    rows,
                    Work::AllRows {
                        view: id,
                        entry,
                        ask: self.asking,
                        job,
                    },
                    cx,
                );
            }
            Opening::Duplicates { columns, shown } => {
                let filters = match &self.load {
                    Load::Open { view, .. } => view.filters().to_vec(),
                    _ => return,
                };
                let Ok((grouping, repeated)) =
                    crate::group::duplicates(&columns, filters, &file_columns)
                else {
                    return;
                };
                let words = step.words.clone();
                let asking = format!("{}…", crate::group::DUPLICATES.asking(&shown.join(", ")));
                let entry = self.log.note(
                    Some(step.line),
                    step.words,
                    Reply::Asking(asking.clone()),
                    origin,
                    at,
                );
                self.say("asking", asking, vec![words], false, cx);
                let base = crate::views::duplicates_name(&columns);
                let _ = engine;
                self.queue_task(
                    Kind::Duplicates,
                    from,
                    format!("Finding the {base}"),
                    format!("the {base}"),
                    expected,
                    Work::Duplicates {
                        from,
                        entry,
                        ask: self.asking,
                        grouping,
                        repeated,
                        shown,
                        columns: file_columns,
                        scan,
                        expected,
                    },
                    cx,
                );
            }
        }
    }

    /// A view of the file's rows that keeps the same rows as `filters`,
    /// if one is open (its sort and columns its own).
    fn rows_view_of(&self, filters: &[crate::filter::Filter]) -> Option<ViewId> {
        let views = self.views()?;
        views
            .list()
            .iter()
            .filter(|view| view.kind == crate::views::Kind::Rows)
            .find(|view| {
                self.view_parts(view.id).is_some_and(|(_, controller)| {
                    controller.of().is_none()
                        && crate::views::same_filters(controller.filters(), filters)
                })
            })
            .map(|view| view.id)
    }

    /// Asks for a task: it waits its turn, the one of its kind for its
    /// view stopped (the latest step wins).
    #[expect(clippy::too_many_arguments, reason = "a task's every part")]
    fn queue_task(
        &mut self,
        kind: Kind,
        view: ViewId,
        label: String,
        noun: String,
        rows: Option<u64>,
        work: Work,
        cx: &mut Context<Self>,
    ) {
        let (id, replaced) = self.tasks.add(kind, view, label, noun, rows);
        if let Some(replaced) = replaced {
            self.drop_work(replaced, cx);
        }
        self.works.pending.push((id, work));
        self.start_tasks(cx);
        self.publish_views();
    }

    /// Task `id`'s work dropped, waiting or running (canceled in DuckDB):
    /// its entry says it stopped, and so does the bar if it's still on its
    /// command.
    fn drop_work(&mut self, id: TaskId, cx: &mut Context<Self>) {
        let asked = if let Some(running) = self.works.running.take_if(|running| running.id == id) {
            let asked = (running.entry, running.ask);
            running.stop();
            Some(asked)
        } else if let Some(at) = self.works.pending.iter().position(|(task, _)| *task == id) {
            let (_, work) = self.works.pending.remove(at);
            Some(work.asked())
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

    /// Starts the next task if none is running.
    fn start_tasks(&mut self, cx: &mut Context<Self>) {
        if self.works.running.is_some() {
            return;
        }
        let Some(id) = self.tasks.start_next(seiza::marks::now()) else {
            return;
        };
        let Some(at) = self.works.pending.iter().position(|(task, _)| *task == id) else {
            self.tasks.remove(id);
            return self.start_tasks(cx);
        };
        let (_, work) = self.works.pending.remove(at);
        let (entry, ask) = work.asked();
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let request = Rc::new(Cell::new(None));
        let (cancel, task) = match work {
            Work::Group {
                view,
                entry,
                ask,
                grouping,
                columns,
                scan,
                expected,
            } => {
                let table = self.next_stored();
                let sent = store(
                    &engine, &request, &grouping, scan, &columns, &table, expected,
                );
                let task = cx.spawn(async move |this, cx| {
                    let outcome = sent.await;
                    let _ = this.update(cx, |this, cx| {
                        this.grouped(id, view, entry, ask, outcome, cx);
                    });
                });
                (
                    Cancel::Query {
                        engine,
                        request,
                        table: table.clone(),
                    },
                    task,
                )
            }
            Work::AllRows {
                view,
                entry,
                ask,
                job,
            } => {
                let handle = job.handle();
                let task = cx.spawn(async move |this, cx| {
                    let outcome = job.run().await;
                    let _ = this.update(cx, |this, cx| {
                        let outcome = match outcome {
                            Ok(Some(filtered)) => Ok(Outcome::Filtered(filtered)),
                            Ok(None) => Err(None),
                            Err(why) => Err(Some(why)),
                        };
                        this.all_rows_read(id, view, entry, ask, outcome, cx);
                    });
                });
                (Cancel::Filter(handle), task)
            }
            Work::Duplicates {
                from,
                entry,
                ask,
                grouping,
                repeated,
                shown,
                columns,
                scan,
                expected,
            } => {
                let table = self.next_stored();
                let sent = store(
                    &engine, &request, &grouping, scan, &columns, &table, expected,
                );
                let task = cx.spawn(async move |this, cx| {
                    let outcome = sent.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.duplicates_found(
                            id, from, entry, ask, grouping, repeated, shown, columns, outcome,
                            window, cx,
                        );
                    });
                });
                (
                    Cancel::Query {
                        engine,
                        request,
                        table: table.clone(),
                    },
                    task,
                )
            }
        };
        self.works.running = Some(Running {
            id,
            entry,
            ask,
            cancel,
            task,
        });
        self.publish_views();
        cx.notify();
    }

    /// The next grouping's table's name.
    fn next_stored(&mut self) -> String {
        self.stored_count += 1;
        crate::table::stored_name(self.file_open, self.stored_count)
    }

    /// Task `id` answered: it leaves the queue, the next starts. Whether
    /// it was still asked for (a task stopped since answers into nothing).
    fn task_ended(&mut self, id: TaskId, cx: &mut Context<Self>) -> bool {
        let asked = self.tasks.remove(id).is_some();
        if self
            .works
            .running
            .as_ref()
            .is_some_and(|running| running.id == id)
        {
            // Answered: nothing to cancel.
            self.works.running = None;
        }
        self.start_tasks(cx);
        self.publish_views();
        cx.notify();
        asked
    }

    /// A grouping's table, stored or not: its view reads it, or says why
    /// it has no rows.
    fn grouped(
        &mut self,
        id: TaskId,
        view: ViewId,
        entry: u32,
        ask: u32,
        outcome: Result<Outcome, Option<String>>,
        cx: &mut Context<Self>,
    ) {
        if !self.task_ended(id, cx) {
            return;
        }
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        match outcome {
            Ok(Outcome::Stored { table, stored }) => {
                let reply = Reply::Answer(groups_words(stored.groups, stored.rows));
                if let Some((shown, controller)) = self.view_parts_mut(view) {
                    controller.set_rows(stored.groups);
                    let paint = controller.paint(stored.most);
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
                        shown.replace_rows(stored.groups, seiza_tall_table::ViewAt::Top, cx);
                    });
                }
                if let Load::Open { views, .. } = &mut self.load
                    && let Some(slot) = views.get_mut(view)
                {
                    slot.payload.stored = Some(Rc::new(Stored {
                        name: table,
                        engine,
                    }));
                }
                self.log.settle(entry, reply.clone());
                self.say_for(ask, "answer", reply.text(), false, cx);
                // Its own filters, if it has some (`duplicates`' count).
                if self.views().is_some_and(|views| views.current() == view) {
                    self.sync_rows(cx);
                }
            }
            Ok(Outcome::Filtered(_)) => {}
            Err(why) => self.view_failed(view, entry, ask, "Couldn't group", why, cx),
        }
        self.publish_view();
    }

    /// "Show all rows"' index, built or not: its view's rows, or why it has
    /// none.
    fn all_rows_read(
        &mut self,
        id: TaskId,
        view: ViewId,
        entry: u32,
        ask: u32,
        outcome: Result<Outcome, Option<String>>,
        cx: &mut Context<Self>,
    ) {
        if !self.task_ended(id, cx) {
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
                        table.replace_rows(rows, seiza_tall_table::ViewAt::Top, cx);
                    });
                    self.log.settle(entry, reply.clone());
                    self.say_for(ask, "answer", reply.text(), false, cx);
                }
            }
            Ok(Outcome::Stored { .. }) => {}
            Err(why) => self.view_failed(view, entry, ask, "Couldn't read the rows", why, cx),
        }
        self.publish_view();
    }

    /// `duplicates`' grouping, stored or not: how many keys repeat in the
    /// log, and if any do, their view opened (shown if the view it was
    /// asked in still is).
    #[expect(clippy::too_many_arguments, reason = "a task's every part")]
    fn duplicates_found(
        &mut self,
        id: TaskId,
        from: ViewId,
        entry: u32,
        ask: u32,
        grouping: Grouping,
        repeated: crate::filter::Filter,
        shown: Vec<String>,
        file_columns: Vec<seiza_duckdb::sql::ColumnInfo>,
        outcome: Result<Outcome, Option<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.task_ended(id, cx) {
            return;
        }
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let shown_refs: Vec<&str> = shown.iter().map(String::as_str).collect();
        let (table, stored) = match outcome {
            Ok(Outcome::Stored { table, stored }) => (table, stored),
            // A grouping's task answers with what it stored, never an
            // index: said all the same, so the entry never waits on.
            Ok(Outcome::Filtered(_)) => {
                return self.duplicates_failed(entry, ask, "its answer wasn't a grouping", cx);
            }
            Err(why) => {
                let why = why.unwrap_or_else(|| "it stopped".into());
                return self.duplicates_failed(entry, ask, &why, cx);
            }
        };
        let stored_table = Rc::new(Stored {
            name: table.clone(),
            engine,
        });
        let mut words = stored.repeated.words(&shown_refs);
        if stored.repeated.keys == 0 {
            words.push_str(&format!(
                " in the {} rows in view",
                crate::dataset::format_count(stored.rows)
            ));
            // Its table goes with `stored_table`.
            self.log.settle(entry, Reply::Answer(words.clone()));
            self.say_for(ask, "answer", words, false, cx);
            return;
        }
        let columns = match grouping.columns(&file_columns) {
            Ok(columns) => columns,
            Err(why) => return self.duplicates_failed(entry, ask, &why.to_string(), cx),
        };
        let base = crate::views::duplicates_name(
            &grouping
                .keys
                .iter()
                .map(|key| key.column.clone())
                .collect::<Vec<_>>(),
        );
        let Some((_, file)) = self.file_parts(cx) else {
            return self.duplicates_failed(entry, ask, "the file's rows aren't open", cx);
        };
        let grouping_keys = grouping.keys.len();
        let mut view = Controller::made_of(
            crate::view::SourceView {
                rows: stored.groups,
                ..file.view().source
            },
            &columns,
            Of::Grouping(grouping),
        );
        view.set_filters(vec![repeated]);
        let state = view.view();
        let paint = view.paint(stored.most);
        let making = Making {
            base: base.clone(),
            kind: crate::views::Kind::Group,
            view,
            source: crate::table::Source::Stored(crate::table::Stored {
                table,
                rows: stored.groups,
                paint,
                repeated: stored.repeated.rows,
                count: grouping_keys,
            }),
            rows: stored.groups,
            stored: Some(stored_table),
        };
        let from = if self.views().is_some_and(|views| views.is_open(from)) {
            from
        } else {
            crate::views::ALL_ROWS
        };
        match self.add_view(making, from, cx) {
            Ok(view) => {
                let name = self
                    .views()
                    .and_then(|views| views.get(view))
                    .map(|view| view.name.text())
                    .unwrap_or(base);
                words.push_str(&format!(" · opened as \"{name}\""));
                self.log
                    .adopt(entry, view, from, state, Reply::Answer(words.clone()));
                if self.views().is_some_and(|views| views.current() == from) {
                    self.switch_view(view, window, cx);
                }
                self.publish_views();
                self.say_for(ask, "answer", words, false, cx);
            }
            Err(why) => {
                let text = format!("{words}; its view didn't open: {why}");
                self.log.settle(entry, Reply::Answer(text.clone()));
                self.say_for(ask, "answer", text, false, cx);
            }
        }
    }

    /// View `view`'s rows couldn't be made: it stays, with none, and says
    /// why, as its entry and the bar do.
    fn view_failed(
        &mut self,
        view: ViewId,
        entry: u32,
        ask: u32,
        what: &str,
        why: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let why = format!(
            "{what}: {}.",
            why.unwrap_or_else(|| "it stopped".into())
                .trim_end_matches('.')
        );
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            slot.payload.failed = Some(why.clone());
        }
        self.log.settle(entry, Reply::Error(why.clone()));
        self.say_for(ask, "refused", why, true, cx);
        self.publish_views();
    }

    /// The bar's answer under command `ask`'s number, as a question's
    /// answer comes after its command.
    /// `duplicates`' entry settled as an error, and said in a bar still
    /// open on it: "Couldn't find them: …". Every way it ends without its
    /// answer goes through here, so its entry never waits on.
    fn duplicates_failed(&mut self, entry: u32, ask: u32, why: &str, cx: &mut Context<Self>) {
        let why = format!("Couldn't find them: {}.", why.trim_end_matches('.'));
        self.log.settle(entry, Reply::Error(why.clone()));
        self.say_for(ask, "refused", why, true, cx);
    }

    fn say_for(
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

    /// Stops task `id` (its Stop): canceled in DuckDB; a grouping's or
    /// "Show all rows"' view closes with it.
    pub(crate) fn stop_task(&mut self, id: TaskId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(id).cloned() else {
            return;
        };
        if task.kind == Kind::Duplicates {
            self.tasks.remove(id);
            self.drop_work(id, cx);
            self.start_tasks(cx);
            self.publish_views();
            cx.notify();
        } else {
            self.close_view(task.view, window, cx);
        }
    }

    /// Every task for view `view`, which is closing: stopped.
    pub(super) fn stop_view_tasks(&mut self, view: ViewId, cx: &mut Context<Self>) {
        for task in self.tasks.remove_view(view) {
            self.drop_work(task.id, cx);
        }
        self.start_tasks(cx);
    }

    /// Every task: the file is closing.
    pub(super) fn stop_tasks(&mut self) {
        self.tasks.clear();
        self.works.pending.clear();
        if let Some(running) = self.works.running.take() {
            running.stop();
        }
    }
}

/// A grouping's groups in words: "10 groups of the 29,118 rows in view".
fn groups_words(groups: u64, rows: u64) -> String {
    use crate::dataset::format_count;
    format!(
        "{} group{} of the {} row{} in view",
        format_count(groups),
        if groups == 1 { "" } else { "s" },
        format_count(rows),
        if rows == 1 { "" } else { "s" }
    )
}

/// The source's rows as the profile and the grouping read them: a Parquet
/// file by its SQL name, a CSV's tables, a stored table.
pub(super) fn scan_of(source: &crate::table::Source) -> crate::profile::Scan {
    use seiza_duckdb::view::RowSource as _;

    use crate::profile::Scan;
    use crate::table::Source;

    match source {
        Source::Parquet(parquet) => Scan::parquet(parquet.file.name(), parquet.rows),
        Source::Csv(chunks) => Scan::relation(&chunks.numbered_sql(None), chunks.rows()),
        Source::Stored(stored) => Scan::relation(&source.numbered_sql(None), stored.rows),
    }
}

/// Stores `grouping` of `scan` as `table` in the background lane, then
/// reads what it holds: the rows it grouped checked against `expected`, the
/// rows in view, or where they weren't counted yet (an action's filter
/// still being built), against a count of its own of them. A cancel's
/// answer is `Err(None)`; a failure after the table was made drops it.
fn store(
    engine: &seiza_duckdb::Engine,
    request: &Rc<Cell<Option<seiza_duckdb::RequestId>>>,
    grouping: &Grouping,
    scan: crate::profile::Scan,
    columns: &[seiza_duckdb::sql::ColumnInfo],
    table: &str,
    expected: Option<u64>,
) -> impl std::future::Future<Output = Result<Outcome, Option<String>>> + 'static {
    let count = expected
        .is_none()
        .then(|| grouping.rows_sql(scan.clone(), columns));
    let sql = grouping
        .sql(scan, columns)
        .map(|select| format!("CREATE TABLE {table} AS {select}"));
    let counts = grouping.stored_rows_sql(table, columns);
    let (engine, request, table) = (engine.clone(), request.clone(), table.to_owned());
    async move {
        let sql = sql.map_err(|why| Some(why.to_string()))?;
        let counts = counts.map_err(|why| Some(why.to_string()))?;
        let failed = |error: seiza_duckdb::EngineError| match error {
            seiza_duckdb::EngineError::Cancelled => None,
            error => Some(error.to_string()),
        };
        let expected = match (expected, count) {
            (Some(expected), _) => expected,
            (None, Some(count)) => {
                let count = count.map_err(|why| Some(why.to_string()))?;
                let (id, counted) = engine.query_background(&count);
                request.set(Some(id));
                let counted = counted.await.map_err(failed)?;
                crate::profile::count(&counted, 0, 0).map_err(|why| Some(why.0))?
            }
            (None, None) => unreachable!("a count is written when none is known"),
        };
        let (id, created) = engine.query_background(&sql);
        request.set(Some(id));
        created.await.map_err(failed)?;
        let drop_table = || drop(engine.query(&format!("DROP TABLE IF EXISTS {table}")).1);
        let (id, read) = engine.query_background(&counts);
        request.set(Some(id));
        let read = match read.await {
            Ok(read) => read,
            Err(error) => {
                drop_table();
                return Err(failed(error));
            }
        };
        request.set(None);
        let stored = match crate::group::Stored::read(&read) {
            Ok(stored) => stored,
            Err(why) => {
                drop_table();
                return Err(Some(why.0));
            }
        };
        if stored.rows != expected {
            drop_table();
            return Err(Some(format!(
                "DuckDB stored {} of the {} rows: it's out of memory",
                crate::dataset::format_count(stored.rows),
                crate::dataset::format_count(expected)
            )));
        }
        Ok(Outcome::Stored { table, stored })
    }
}
