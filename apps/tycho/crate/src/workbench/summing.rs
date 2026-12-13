//! A view's selection readout: the workbench sends its machine
//! (`crate::summary::readout`, held in the view's slot) what the view's
//! table and rows do, and carries out what it answers: the settle's timer,
//! the summary's query in the engine's background (no task, no admission:
//! `docs/DECISIONS.md`, "Scope", 2026-12-08), and its cancel. The shown
//! view's readout goes out in the frame (`readout_view`).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

use super::{IngestState, Load, Workbench};
use crate::summary::readout::{Effect, Event, ReadoutView, SETTLE, Shape};
use crate::summary::{Selected, Summary, overflowed};
use crate::views::ViewId;

/// The summary's query out, for one view: canceled in DuckDB when dropped
/// (a later ask, the view parked or closed, the file closed, DuckDB down).
pub(super) struct Out {
    pub(super) view: ViewId,
    ask: u32,
    engine: seiza_duckdb::Engine,
    /// The statement in DuckDB now: a filter's range sends two.
    sent: Rc<Cell<Option<seiza_duckdb::RequestId>>>,
    /// None once it has answered: nothing to cancel.
    task: Option<Task<()>>,
}

impl Drop for Out {
    fn drop(&mut self) {
        if self.task.is_some()
            && let Some(id) = self.sent.get()
        {
            self.engine.cancel(id);
        }
    }
}

/// The summary's read failed.
struct Unread;

impl Workbench {
    /// What view `view`'s table has selected now, its hidden columns
    /// skipped.
    fn readout_shape(&self, view: ViewId, cx: &App) -> Option<Shape> {
        let (table, controller) = self.view_parts(view)?;
        let table = table.read(cx);
        let selection = table.selection()?;
        Shape::of(&selection, table.rows(), table.order(), |index| {
            !controller.is_hidden(index)
        })
    }

    /// The shown view's selection, or the columns shown in it, or its
    /// rows' count may have changed: its readout reads it again, and
    /// whether a CSV is loading under it.
    pub(super) fn readout_selected(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.views().map(|views| views.current()) else {
            return;
        };
        // A CSV's load alone: `busy()` is also a grouping's stored table
        // being made, which no load's end would clear.
        let loading = match &self.load {
            Load::Open { csv, .. } => csv
                .as_ref()
                .is_some_and(|load| load.state == IngestState::Loading),
            _ => false,
        };
        self.readout_event(view, Event::Loading(loading), cx);
        let shape = self.readout_shape(view, cx);
        self.readout_event(view, Event::Selected(shape), cx);
    }

    /// View `view`'s table took new rows: its figures are read again.
    pub(super) fn readout_rows_changed(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let shape = self.readout_shape(view, cx);
        self.readout_event(view, Event::RowsChanged(shape), cx);
    }

    /// View `parked` was parked and `shown` shown: the one's read stops,
    /// the other's readout is drawn again, read again if it must be.
    pub(super) fn readout_switched(
        &mut self,
        parked: ViewId,
        shown: ViewId,
        cx: &mut Context<Self>,
    ) {
        self.readout_event(parked, Event::Parked, cx);
        let shape = self.readout_shape(shown, cx);
        self.readout_event(shown, Event::Shown(shape), cx);
    }

    /// The engine went down under view `view`: its figures go.
    pub(super) fn readout_down(&mut self, view: ViewId, cx: &mut Context<Self>) {
        self.readout_event(view, Event::Down, cx);
    }

    /// What view `view`'s readout asks before its read fetches, while it
    /// waits for the press.
    pub(super) fn view_readout_asks(&self, view: ViewId) -> Option<crate::task::Asks> {
        let Load::Open { views, .. } = &self.load else {
            return None;
        };
        views.get(view)?.payload.readout.asking().cloned()
    }

    /// `event` to view `view`'s readout, and what it answers carried out.
    pub(super) fn readout_event(&mut self, view: ViewId, event: Event, cx: &mut Context<Self>) {
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        let Some(slot) = views.get_mut(view) else {
            return;
        };
        let effects = slot.payload.readout.event(event);
        for effect in effects {
            match effect {
                Effect::Settle(ask) => {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(SETTLE).await;
                        let _ = this.update(cx, |this, cx| {
                            this.readout_event(view, Event::Settled(ask), cx);
                        });
                    })
                    .detach();
                }
                Effect::Read { ask, selected, .. } => {
                    // On a remote file past the line, a whole column's
                    // read waits for the press: the ledger's.
                    match self.summary_asks(view, ask, &selected, cx) {
                        Some(asks) => self.readout_event(view, Event::Asks { ask, asks }, cx),
                        None => self.read_summary(view, ask, selected, cx),
                    }
                }
                Effect::Cancel => {
                    self.summing.take_if(|out| out.view == view);
                }
            }
        }
        // The frame is compared at its publish: a readout that didn't
        // change sends nothing.
        cx.notify();
    }

    /// Reads `selected`'s summary over its range's rows as view `view`'s
    /// table addresses them (`Rows::range_rows`: a filter's bounds first,
    /// then its rows), in the engine's background; the query a range's
    /// exact sum overflowed sent again in doubles.
    fn read_summary(&mut self, view: ViewId, ask: u32, selected: Selected, cx: &mut Context<Self>) {
        // Every read asked is answered, or the readout keeps its ring.
        let Some((table, controller)) = self.view_parts(view) else {
            return self.readout_event(view, Event::Unready(ask), cx);
        };
        // The names its rows are read by: a pivot's stored columns (`c0`,
        // …), not their labels.
        let columns = controller.sql_columns().to_vec();
        let range = table
            .read(cx)
            .delegate()
            .view()
            .range_rows(selected.rows.clone());
        let Some(range) = range else {
            return self.readout_event(view, Event::Unready(ask), cx);
        };
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let sent = Rc::new(Cell::new(None));
        let task = cx.spawn({
            let engine = engine.clone();
            let sent = sent.clone();
            async move |this, cx| {
                let read = summarize(&engine, &sent, range, &selected, &columns).await;
                let _ = this.update(cx, |this, cx| this.summary_answered(view, ask, read, cx));
            }
        });
        self.summing = Some(Out {
            view,
            ask,
            engine,
            sent,
            task: Some(task),
        });
    }

    /// View `view`'s summary `ask` answered.
    fn summary_answered(
        &mut self,
        view: ViewId,
        ask: u32,
        read: Result<Summary, Unread>,
        cx: &mut Context<Self>,
    ) {
        // Answered: nothing to cancel, and this task is the one running.
        // One canceled since answers nothing.
        let Some(mut out) = self
            .summing
            .take_if(|out| out.view == view && out.ask == ask)
        else {
            return;
        };
        if let Some(task) = out.task.take() {
            task.detach();
        }
        let event = match read {
            Ok(summary) => Event::Read { ask, summary },
            // The stop's: the figures go here too, as a view whose rows
            // have nothing to lose hears no `readout_down`.
            Err(Unread) if self.engine_went_down(cx) => Event::Down,
            Err(Unread) => Event::Failed(ask),
        };
        self.readout_event(view, event, cx);
    }

    /// The shown view's readout as the status bar draws it.
    pub(super) fn readout_view(&self) -> Option<ReadoutView> {
        let Load::Open { view, views, .. } = &self.load else {
            return None;
        };
        views
            .shown()
            .payload
            .readout
            .view(view.columns(), |index| view.format_of(index))
    }
}

/// The summary of `selected` over `range`'s rows: a filter's bounds read
/// first, then the summary; again in doubles past an exact sum's 38 digits.
async fn summarize(
    engine: &seiza_duckdb::Engine,
    sent: &Cell<Option<seiza_duckdb::RequestId>>,
    range: seiza_duckdb::view::RangeRows,
    selected: &Selected,
    columns: &[seiza_duckdb::sql::ColumnInfo],
) -> Result<Summary, Unread> {
    use seiza_duckdb::view::RangeRows;

    let ask = |sql: String| {
        let (id, answer) = engine.query_background(&sql);
        sent.set(Some(id));
        answer
    };
    let relation = match range {
        RangeRows::Ready(sql) => sql,
        RangeRows::Filtered(filtered) => {
            let bounds = ask(filtered.slice_sql().to_owned())
                .await
                .map_err(|_| Unread)?;
            filtered.rows_sql(&bounds)
        }
    };
    let sql = selected.sql(&relation, columns).map_err(|_| Unread)?;
    let answer = match ask(sql).await {
        Err(error) if overflowed(&error.to_string()) => {
            let sql = selected
                .sql_in_doubles(&relation, columns)
                .map_err(|_| Unread)?;
            ask(sql).await
        }
        answer => answer,
    };
    let answer = answer.map_err(|_| Unread)?;
    selected.read(&answer, columns).map_err(|_| Unread)
}
