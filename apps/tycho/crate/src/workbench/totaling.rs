//! A grouped or pivoted view's totals row: the workbench sends its machine
//! (`crate::totals`, held in the view's slot) events and carries out what
//! it answers: the folded read of the stored table under a filter typed in
//! the view (no task: it reads no rows), the totals' task from the rows
//! (`task::Kind::Totals`, queued in `super::tasks`), and the row the page
//! draws under the table (`totals_written`, in the frame; laid out from
//! the table's layout and scroll, `Workbench::footing_event`).

use gpui_kit::*;

use super::tasks::scan_of;
use super::{Load, Workbench};
use crate::filter::{Filter, Filters, Op, Value, Values};
use crate::group::{Folded, Summary};
use crate::task::{Kind, TaskId};
use crate::totals::{Asked, Effect, Event, Totals, Written, written};
use crate::view::Of;
use crate::views::ViewId;

/// What a grouping's task hands its views' totals: its folded totals with
/// no filter, with its own filter alone (`duplicates`'), that filter, and
/// the rows it grouped.
#[derive(Clone)]
pub(super) struct Made {
    pub(super) base: Folded,
    pub(super) own_base: Option<Folded>,
    pub(super) own: Filters,
    pub(super) rows: u64,
}

/// How the totals' read from the rows ended, where it read nothing.
pub(super) enum Totaled {
    /// Its peak didn't fit at its turn: the refusal's words.
    Refused(String),
    /// Stopped, or replaced, before it answered.
    Stopped,
    Failed(String),
}

impl Workbench {
    /// `duplicates`' own filter on its view's groups, `count > 1` on its
    /// count's column, as `crate::group::duplicates` writes it.
    pub(super) fn repeated_filter(&self, view: ViewId) -> Filters {
        let Some((_, controller)) = self.view_parts(view) else {
            return Filters::new();
        };
        let Some(Of::Grouping(grouping)) = controller.of() else {
            return Filters::new();
        };
        match controller.columns().get(grouping.keys.len()) {
            Some(count) => vec![Filter {
                column: count.name.clone(),
                period: None,
                op: Op::Gt,
                value: Values::One(Value::Number(1.into())),
            }]
            .into(),
            None => Filters::new(),
        }
    }

    /// View `view`'s rows are made from stored `table`: its totals are of
    /// it from now on, read as its table takes its rows.
    pub(super) fn totals_made(
        &mut self,
        view: ViewId,
        table: &str,
        made: Made,
        cx: &mut Context<Self>,
    ) {
        let grouping = match self
            .view_parts(view)
            .and_then(|(_, view)| view.of().cloned())
        {
            Some(Of::Grouping(grouping)) => grouping,
            _ => return,
        };
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(view)
        {
            slot.payload
                .totals
                .get_or_insert_with(|| Totals::new(grouping, made.own));
        }
        let event = Event::Made(crate::totals::Made {
            table: table.to_owned(),
            base: made.base,
            own_base: made.own_base,
            rows: made.rows,
        });
        self.totals_event(view, event, cx);
    }

    /// View `copy`, a duplicate of view `of`, reads the same stored table:
    /// it has the same totals, drawn on its own table as it takes its
    /// rows.
    pub(super) fn totals_copied(&mut self, of: ViewId, copy: ViewId) {
        let copied = self.totals_of(of).map(Totals::copied);
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(copy)
        {
            slot.payload.totals = copied;
        }
    }

    /// View `view`'s table took its rows under `filters`: its totals are
    /// read again if those are new.
    pub(super) fn totals_take(&mut self, view: ViewId, filters: Filters, cx: &mut Context<Self>) {
        self.totals_event(view, Event::Takes { filters }, cx);
    }

    /// View `view`'s totals' task was stopped: its read alone ends.
    pub(super) fn totals_stopped(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let Some(asked) = self.totals_of(view).and_then(Totals::asked) else {
            return;
        };
        self.totals_event(view, Event::RowsStopped { asked }, cx);
    }

    fn totals_of(&self, view: ViewId) -> Option<&Totals> {
        self.views()?.get(view)?.payload.totals.as_ref()
    }

    /// `event` to view `view`'s totals, and what they answer carried out.
    pub(super) fn totals_event(&mut self, view: ViewId, event: Event, cx: &mut Context<Self>) {
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        let Some(totals) = views
            .get_mut(view)
            .and_then(|slot| slot.payload.totals.as_mut())
        else {
            return;
        };
        let grouping = totals.grouping().clone();
        let effects = totals.event(event);
        let mut footer = false;
        for effect in effects {
            match effect {
                Effect::Footer(_) => footer = true,
                Effect::ReadFolded { asked, own, typed } => {
                    self.read_folded(view, asked, &own, &typed, &grouping, cx);
                }
                Effect::ReadRows { asked, kept, rows } => {
                    self.queue_totals(view, asked, &kept, rows, &grouping, cx);
                }
            }
        }
        // The page draws the row from the frame (`totals_written`).
        if footer {
            cx.notify();
        }
    }

    /// The shown view's totals row as the page draws it, a cell a column
    /// of its table by index; none for a view of rows or before its
    /// totals are in.
    pub(super) fn totals_written(&self, cx: &App) -> Option<std::rc::Rc<[Written]>> {
        let Load::Open {
            table, view, views, ..
        } = &self.load
        else {
            return None;
        };
        let totals = views.shown().payload.totals.as_ref()?;
        let row = totals.row()?;
        let keys = totals.grouping().keys.len();
        let columns = table.read(cx).columns();
        let footing = self.shown_footing();
        let padding = cx
            .try_global::<crate::table::Density>()
            .copied()
            .unwrap_or_default()
            .cell_padding();
        // A float's cell's room and budget, as the table fits its cells.
        let fit = |index: usize| {
            let footing = footing?;
            let column = footing
                .columns
                .iter()
                .find(|column| column.index == index)?;
            Some(crate::totals::Fit {
                room: column.width - padding - 1.0,
                budget: column.budget,
                advances: &footing.advances,
            })
        };
        Some(
            row.iter()
                .enumerate()
                .map(|(index, total)| {
                    // A key's cell holds words, at its left whatever its
                    // kind ("Not read" too).
                    let kind = columns
                        .get(index)
                        .filter(|_| index >= keys)
                        .map_or(seiza_tall_table::ColumnKind::Text, |column| column.kind());
                    written(total, kind, view.format_of(index), fit(index))
                })
                .collect(),
        )
    }

    /// Reads view `view`'s folded totals under `own` and `typed`, of the
    /// stored table `asked` names: no task, since it reads no rows. Its
    /// answer names the table, so one of a file closed since is dropped.
    fn read_folded(
        &mut self,
        view: ViewId,
        asked: Asked,
        own: &Filters,
        typed: &Filters,
        grouping: &crate::group::Grouping,
        cx: &mut Context<Self>,
    ) {
        let sql = self
            .file_parts(cx)
            .map(|(_, file)| grouping.folded_totals_sql(&asked.table, file.columns(), own, typed));
        let Some(Ok(sql)) = sql else {
            return self.totals_event(view, Event::FoldedFailed { asked }, cx);
        };
        let folding = grouping.folding();
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let (_, answer) = engine.query_background(&sql);
        cx.spawn(async move |this, cx| {
            let read = answer.await;
            let _ = this.update(cx, |this, cx| {
                let folded = match &read {
                    Ok(read) => Folded::read(read, 0, &folding).ok(),
                    // The stop is the recovery's: the rows forget their
                    // totals with it.
                    Err(_) if this.engine_went_down(cx) => return,
                    Err(_) => None,
                };
                let event = match folded {
                    Some(folded) => Event::FoldedRead { asked, folded },
                    None => Event::FoldedFailed { asked },
                };
                this.totals_event(view, event, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The SQL of `grouping`'s totals of the groups `kept` keeps in read
    /// `asked`'s table (none: every group), over the file as it is now: a
    /// task writes it at its turn, so a file registered again while it
    /// waited is read under its new name.
    pub(super) fn totals_sql(
        &self,
        asked: &Asked,
        grouping: &crate::group::Grouping,
        kept: &Filters,
        cx: &App,
    ) -> Result<String, String> {
        let (source, file) = self.file_parts(cx).ok_or("the file is closed")?;
        let kept_table = (!kept.is_empty()).then_some((asked.table.as_str(), kept));
        grouping
            .totals_sql(
                scan_of(&source, &self.door(crate::consent::Door::Turn)),
                file.columns(),
                kept_table,
            )
            .map_err(|why| why.to_string())
    }

    /// Queues view `view`'s totals' task from its `rows` rows, the groups
    /// `kept` keeps: the latest for the view replaces the one before, and
    /// one running is canceled in DuckDB (it keeps its place until DuckDB
    /// answers).
    fn queue_totals(
        &mut self,
        view: ViewId,
        asked: Asked,
        kept: &Filters,
        rows: u64,
        grouping: &crate::group::Grouping,
        cx: &mut Context<Self>,
    ) {
        let Some((source, _)) = self.file_parts(cx) else {
            return self.totals_event(view, Event::RowsRefused { asked }, cx);
        };
        let kept_table = (!kept.is_empty()).then_some((asked.table.as_str(), kept));
        let name = self
            .views()
            .and_then(|views| views.get(view))
            .map(|view| view.name.text())
            .unwrap_or_default();
        let groups = self.totals_of(view).map_or(0, Totals::groups);
        let counted = |summary: fn(&Summary) -> bool| {
            grouping
                .summaries
                .iter()
                .filter(|value| summary(value))
                .count() as u64
        };
        let build = crate::peak::Build::Totals {
            rows,
            kept: if kept_table.is_some() { groups } else { 0 },
            distinct: counted(|summary| matches!(summary, Summary::Distinct(_))),
            values: self.totals_of(view).map_or(0, Totals::distinct),
            csv: matches!(source, crate::table::Source::Chunks(_)),
            medians: counted(|summary| matches!(summary, Summary::Median(_))),
        };
        self.cancel_totals_of(view);
        self.queue_task(
            Kind::Totals,
            view,
            format!("Totals of {name}"),
            format!("the totals of {name}"),
            Some(rows),
            build,
            super::tasks::Work::Totals {
                view,
                asked,
                grouping: grouping.clone(),
                kept: kept.clone(),
            },
            cx,
        );
    }

    /// Task `id`, view `view`'s totals' read `asked`, answered.
    pub(super) fn totals_answered(
        &mut self,
        id: TaskId,
        view: ViewId,
        asked: Asked,
        outcome: Result<Vec<seiza_tall_table::CellValue<'static>>, Totaled>,
        cx: &mut Context<Self>,
    ) {
        // The engine stopped under it: the rows forget their totals.
        if matches!(outcome, Err(Totaled::Failed(_) | Totaled::Refused(_)))
            && self.engine_went_down(cx)
        {
            return;
        }
        // One the visitor stopped says nothing of how it ended: its cells
        // say "Stopped" already (a Stop while it's admitted leaves its ask).
        let stopped = self.tasks.get(id).is_some_and(|task| task.stopping);
        self.task_left(id);
        let latest = !stopped
            && self
                .totals_of(view)
                .and_then(Totals::asked)
                .is_some_and(|latest| latest == asked);
        let event = match outcome {
            Ok(values) => Event::RowsRead { asked, values },
            Err(Totaled::Stopped) => Event::RowsStopped { asked },
            Err(Totaled::Refused(why)) => {
                if latest {
                    let why = why.trim_end_matches('.').to_owned();
                    self.rows_notice(format!("Couldn't read the totals: {why}."), Some(view));
                }
                Event::RowsRefused { asked }
            }
            Err(Totaled::Failed(why)) => {
                if latest {
                    let why = why.trim_end_matches('.').to_owned();
                    self.rows_notice(format!("Couldn't read the totals: {why}."), Some(view));
                }
                Event::RowsRefused { asked }
            }
        };
        self.totals_event(view, event, cx);
        self.publish_views();
        cx.notify();
    }
}
