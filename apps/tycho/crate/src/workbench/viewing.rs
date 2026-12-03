//! The open file's views in the workbench (`crate::views`): each a table
//! and a controller of its own. The shown view's are `Load::Open`'s
//! `table` and `view`, as they were before there were views, so everything
//! that reads the shown table reads it there; the others are parked in
//! their [`Slot`], with the shown table's state the workbench keeps beside
//! it (the filters applied, a filter's index being built, the widths
//! drawn), and swapped in when shown ([`Workbench::switch_view`]).
//!
//! A view's rows come from the file (All rows, a duplicate, a group's
//! rows, every group's rows) or from a table a grouping stored
//! ([`Stored`]), read by `rowid`, dropped with the last view that reads
//! it. Making a view's rows from a grouping is a task (`super::tasks`).

#[cfg(target_family = "wasm")]
use std::rc::Rc;

use gpui_kit::*;

use super::{Load, Workbench};
use crate::table::RowTable;
use crate::view::Controller;
#[cfg(target_family = "wasm")]
use crate::views::ViewId;
use crate::views::Views;

/// What the workbench keeps for each of the file's views.
#[derive(Default)]
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
pub(super) struct Slot {
    /// A view not shown: its table, its controller, and the state the
    /// workbench keeps for the shown table. None while it's shown.
    pub(super) parked: Option<Parked>,
    /// The grouping's table its rows are read from, shared with any
    /// duplicate of it: dropped in DuckDB with the last view reading it.
    #[cfg(target_family = "wasm")]
    pub(super) stored: Option<Rc<Stored>>,
    /// Why its rows couldn't be made (a grouping out of memory), said on
    /// its view; it stays, with no rows.
    pub(super) failed: Option<String>,
    /// Its rows are about to be made by a task not queued yet (its entry
    /// comes first): nothing reads them meanwhile, as while the task runs.
    pub(super) making: bool,
    /// What it says in its rows' place when it has none to show
    /// (`duplicates` with nothing repeating): it stays, under its haze.
    pub(super) answer: Option<crate::views::ViewAnswer>,
}

/// A view not shown.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
pub(super) struct Parked {
    pub(super) table: Entity<RowTable>,
    pub(super) view: Box<Controller>,
    /// The filters its table's rows are chosen by (`Workbench::rows_applied`).
    pub(super) rows_applied: Vec<crate::filter::Filter>,
    /// Each column's width as drawn (`Workbench::drawn`).
    pub(super) drawn: Vec<f32>,
    /// Its table has been laid out (`Workbench::laid_out`).
    pub(super) laid_out: bool,
    /// A filter's index being built when it was parked: built on, and
    /// given to its table when it's shown again.
    #[cfg(target_family = "wasm")]
    pub(super) filtering: Option<super::Filtering>,
    #[cfg(target_family = "wasm")]
    pub(super) finished: Option<Finished>,
    /// Its sort's copy failed, or its task was stopped, while it was
    /// parked: its table has the sort it can (none, or the one before the
    /// one asked), and its controller and the log follow when it's shown
    /// again, a refusal said then (`Workbench::order_done`,
    /// `Workbench::stop_sort`, `Workbench::sort_built`).
    #[cfg(target_family = "wasm")]
    pub(super) sort_cleared: Option<SortCleared>,
    /// Its filters' rows, asked with their sort, whose copy came out while
    /// it was parked: given to its table when it's shown again
    /// (`Workbench::land_shown`).
    #[cfg(target_family = "wasm")]
    pub(super) landing: Option<crate::table::Built>,
}

/// Why a parked view's sort was cleared.
#[cfg(target_family = "wasm")]
pub(super) enum SortCleared {
    /// Its copy couldn't be built: said when it's shown.
    Refused(String),
    /// Its task's Stop.
    Stopped,
}

/// A parked view's filter's index, built: given to its table when it's
/// shown again (`Workbench::filtered`).
#[cfg(target_family = "wasm")]
pub(super) struct Finished {
    pub(super) filters: Vec<crate::filter::Filter>,
    pub(super) result: Result<Option<seiza_duckdb::view::Filtered>, String>,
    pub(super) entries: super::Waiting,
}

#[cfg(target_family = "wasm")]
impl Finished {
    /// The index it built, for a view closed before it was shown again:
    /// nothing else drops it in DuckDB.
    pub(super) fn index(self) -> Option<seiza_duckdb::view::Filtered> {
        self.result.ok().flatten()
    }
}

/// A grouping's table in `tycho_view`: dropped in DuckDB when the last
/// view reading it goes.
#[cfg(target_family = "wasm")]
pub(super) struct Stored {
    pub(super) name: String,
    pub(super) engine: seiza_duckdb::Engine,
}

#[cfg(target_family = "wasm")]
impl Drop for Stored {
    fn drop(&mut self) {
        // Sent now, behind any read DuckDB already started on it.
        drop(
            self.engine
                .query(&format!("DROP TABLE IF EXISTS {}", self.name))
                .1,
        );
    }
}

/// How long a parked view keeps its pages when the shown table doesn't
/// fill (it had its rows already, or has none): the shown view's first
/// reads go ahead of the parked one's.
#[cfg(target_family = "wasm")]
const UNLOAD_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);

/// What a view is made as: its name, its kind, and what it reads.
#[cfg(target_family = "wasm")]
pub(super) struct Making {
    pub(super) base: String,
    pub(super) kind: crate::views::Kind,
    pub(super) view: Controller,
    pub(super) source: crate::table::Source,
    pub(super) rows: u64,
    pub(super) stored: Option<Rc<Stored>>,
}

impl Workbench {
    /// The open file's views.
    pub(super) fn views(&self) -> Option<&Views<Slot>> {
        match &self.load {
            Load::Open { views, .. } => Some(views),
            _ => None,
        }
    }

    /// The list as the page draws it, each view's error and task said.
    pub(super) fn view_facts(&self) -> Vec<crate::views::ViewFacts> {
        let Some(views) = self.views() else {
            return Vec::new();
        };
        views
            .facts()
            .into_iter()
            .map(|mut facts| {
                if let Some(view) = views.get(facts.id) {
                    facts.error.clone_from(&view.payload.failed);
                    facts.answer.clone_from(&view.payload.answer);
                }
                facts.reading = self.tasks.making(facts.id).is_some();
                #[cfg(target_family = "wasm")]
                {
                    // In the list, only where it holds something worth a
                    // figure: the Engine tab has the rest ("under 1 MiB").
                    facts.size = self
                        .holding
                        .sizes
                        .of(facts.id)
                        .filter(|&bytes| bytes >= 1 << 20)
                        .map(crate::holds::size_text);
                }
                facts
            })
            .collect()
    }

    /// Why the shown view's rows can't be read yet, if so: still being
    /// made by a task, or never made (its grouping failed), as the catalog
    /// refuses a step that reads them.
    pub(super) fn rows_wait(&self) -> Option<String> {
        if self.shown_building() {
            return Some(format!("{}.", crate::table::MAKING));
        }
        let why = self.views()?.shown().payload.failed.as_ref()?;
        Some(format!("{why} Group again for a fresh view of its groups."))
    }

    /// Whether the shown view's rows are still being made by a task: it's
    /// read by nothing until they are.
    pub(super) fn shown_building(&self) -> bool {
        self.views().is_some_and(|views| {
            views.shown().payload.making || self.tasks.making(views.current()).is_some()
        })
    }
}

#[cfg(target_family = "wasm")]
impl Workbench {
    /// Each view's line under its name (`views::view_line`): its rows or
    /// groups as its table counts them, only once its table's rows are
    /// chosen by the filters it has (a parked view's are applied when it's
    /// shown, a shown view's once their index is built), and its filters.
    pub(super) fn view_lines(&self, facts: &mut [crate::views::ViewFacts], cx: &App) {
        use crate::views::{LineOf, same_filters, view_line};
        let Load::Open { summary, views, .. } = &self.load else {
            return;
        };
        for view in facts {
            let of = if view.reading {
                LineOf::Reading
            } else if view.error.is_some() {
                LineOf::Failed
            } else {
                let Some((table, controller)) = self.view_parts(view.id) else {
                    continue;
                };
                let applied = if view.current {
                    (self.filtering.is_none()).then_some(&self.rows_applied)
                } else {
                    views
                        .get(view.id)
                        .and_then(|slot| slot.payload.parked.as_ref())
                        .map(|parked| &parked.rows_applied)
                };
                let counted = applied
                    .is_some_and(|applied| same_filters(applied, controller.filters()))
                    .then(|| table.read(cx).rows());
                let own = controller.filters().len();
                match controller.of() {
                    Some(crate::view::Of::Grouping(grouping)) => LineOf::Groups {
                        groups: counted,
                        own,
                        made_with: &grouping.filters,
                    },
                    Some(crate::view::Of::AllRows { filters, .. }) => LineOf::AllRows {
                        rows: counted,
                        file: summary.rows,
                        filters: own,
                        groups_kept: filters,
                    },
                    None => LineOf::Rows {
                        rows: counted,
                        file: summary.rows,
                        filters: own,
                    },
                }
            };
            view.line = view_line(&of, view.renamed);
            view.rows = view.line.split(" · ").next().unwrap_or_default().to_owned();
        }
    }

    /// View `id`'s table and controller, shown or parked.
    pub(super) fn view_parts(&self, id: ViewId) -> Option<(&Entity<RowTable>, &Controller)> {
        let Load::Open {
            views, table, view, ..
        } = &self.load
        else {
            return None;
        };
        if views.current() == id {
            return Some((table, view));
        }
        let parked = views.get(id)?.payload.parked.as_ref()?;
        Some((&parked.table, &parked.view))
    }

    /// View `id`'s table and controller to change, shown or parked.
    pub(super) fn view_parts_mut(
        &mut self,
        id: ViewId,
    ) -> Option<(Entity<RowTable>, &mut Controller)> {
        let Load::Open {
            views, table, view, ..
        } = &mut self.load
        else {
            return None;
        };
        if views.current() == id {
            return Some((table.clone(), view));
        }
        let parked = views.get_mut(id)?.payload.parked.as_mut()?;
        Some((parked.table.clone(), &mut parked.view))
    }

    /// The file's source and its own view (All rows', its filters and sort
    /// aside): what a new view of the file's rows starts from.
    pub(super) fn file_parts(&self, cx: &App) -> Option<(crate::table::Source, Controller)> {
        let (table, view) = self.view_parts(crate::views::ALL_ROWS)?;
        let source = table.read(cx).delegate().view().query().clone();
        let mut own = Controller::of_file(view.view().source, view.columns());
        if let Some(why) = view.sort_refusal() {
            own = own.unsortable(why.to_owned());
        }
        Some((source, own))
    }

    /// Shows view `id`: the shown one is parked as it is, and `id`'s table
    /// and controller take its place, with focus. Whether it's shown.
    pub(crate) fn switch_view(
        &mut self,
        id: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Load::Open {
            views, table, view, ..
        } = &mut self.load
        else {
            return false;
        };
        if views.current() == id {
            return true;
        }
        let Some(target) = views
            .get_mut(id)
            .and_then(|target| target.payload.parked.take())
        else {
            return false;
        };
        let laid_out = target.laid_out.then(|| target.table.entity_id());
        let old_table = std::mem::replace(table, target.table);
        let old_view = std::mem::replace(view, target.view);
        let parked = Parked {
            laid_out: self.laid_out == Some(old_table.entity_id()),
            table: old_table,
            view: old_view,
            rows_applied: std::mem::replace(&mut self.rows_applied, target.rows_applied),
            drawn: std::mem::replace(&mut self.drawn, target.drawn),
            filtering: std::mem::replace(&mut self.filtering, target.filtering),
            finished: None,
            sort_cleared: None,
            landing: None,
        };
        let current = views.current();
        if let Some(slot) = views.get_mut(current) {
            slot.payload.parked = Some(parked);
        }
        views.switch(id);
        self.park_pages(current, cx);
        self.laid_out = laid_out;
        self.log.show(id);
        // What's the shown table's alone starts again with it.
        self.uncounted = None;
        self.active = None;
        self.cancel_question();
        if self.find.term.is_some() {
            if let Some(parked) = self
                .views()
                .and_then(|views| views.get(current))
                .and_then(|slot| slot.payload.parked.as_ref())
            {
                let old = parked.table.clone();
                old.update(cx, |table, cx| table.set_find(None, cx));
            }
            self.find.set_term(None);
        }
        // Its sort failed, was stopped, or landed while it was parked
        // (an arrow's): the controller and the log follow its table, as
        // they do for the shown view's.
        let table = match &self.load {
            Load::Open { table, .. } => table.clone(),
            _ => return false,
        };
        let landed = table.read(cx).delegate().take_landed();
        // Stopped, its step is said stopped, as on the shown view; failed
        // or landed, the table's sort is a change of the table's own.
        if matches!(target.sort_cleared, Some(SortCleared::Stopped)) {
            self.sort_given_back(&table, cx);
        } else if target.sort_cleared.is_some() || landed {
            let sort = table.read(cx).sort().to_vec();
            self.table_changed(&table, &seiza_tall_table::TallTableEvent::Sorted(sort), cx);
        }
        if let Some(SortCleared::Refused(message)) = target.sort_cleared {
            self.rows_notice(format!(
                "Couldn't sort: {}.",
                super::refusal_words(&message)
            ));
        }
        // Its filters' rows, their sort's copy in while it was parked.
        if let Some(built) = target.landing {
            self.land_shown(&table, built, cx);
            // Its `Sorted` comes after this update, past `sync_rows` below,
            // which would ask the controller's sort again (rows waiting
            // with a sort whose task was stopped land with none): the
            // controller takes the table's sort now, as it would from it.
            let sort = table.read(cx).sort().to_vec();
            self.table_changed(&table, &seiza_tall_table::TallTableEvent::Sorted(sort), cx);
        }
        // An index built while it was parked, or the filters asked of it
        // (`duplicates`' count, a group's rows) still to build.
        if let Some(finished) = target.finished {
            let table = match &self.load {
                Load::Open { table, .. } => table.clone(),
                _ => return false,
            };
            self.apply_filtered(
                &table,
                finished.filters,
                finished.result,
                finished.entries,
                cx,
            );
        } else if !self.shown_building() {
            self.sync_rows(cx);
        }
        if let Load::Open { table, .. } = &self.load {
            let focus = table.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
            // Every table's probes go to the same globals, and a table
            // publishes only what changed since its own last: the shown
            // one's next frame publishes its probe, layout, and scrollbar
            // again. (The bridge's feature globals, the selection and the
            // hidden flags, still change only on their own events.)
            table.update(cx, |table, cx| table.republish_probes(cx));
        }
        self.publish_view();
        cx.notify();
        true
    }

    /// View `parked` was just parked: its table's loaded pages are to be
    /// dropped (`Workbench::unload_parked`), once the shown table has
    /// filled or [`UNLOAD_AFTER`] has passed, so its reads go first.
    fn park_pages(&mut self, parked: ViewId, cx: &mut Context<Self>) {
        let Load::Open { views, table, .. } = &self.load else {
            return;
        };
        let shown = table.entity_id();
        // The view shown again keeps its pages.
        self.unloading.retain(|table| {
            table
                .upgrade()
                .is_some_and(|table| table.entity_id() != shown)
        });
        if let Some(parked) = views
            .get(parked)
            .and_then(|slot| slot.payload.parked.as_ref())
        {
            self.unloading.push(parked.table.downgrade());
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNLOAD_AFTER).await;
            let _ = this.update(cx, |this, cx| this.unload_parked(cx));
        })
        .detach();
    }

    /// Drops the loaded pages of the views parked since the shown table
    /// last filled: a view that isn't shown keeps the pages its viewport
    /// reads and no others, where each kept up to the table's budget
    /// (`seiza_tall_table::Paging::budget_bytes`, 64 MiB) for as long as
    /// it was open (`docs/DECISIONS.md`, "Scope", 2026-11-29). The table's
    /// `invalidate_rows` does it: every page it holds goes stale, the ones
    /// outside its viewport are dropped, and its viewport's are read
    /// again behind the shown table's reads, so it's shown as it was left
    /// (its scroll, its selection, and its sort are the table's still).
    pub(super) fn unload_parked(&mut self, cx: &mut Context<Self>) {
        if self.unloading.is_empty() {
            return;
        }
        let shown = match &self.load {
            Load::Open { table, .. } => Some(table.entity_id()),
            _ => None,
        };
        for table in std::mem::take(&mut self.unloading) {
            let Some(table) = table.upgrade() else {
                continue;
            };
            if Some(table.entity_id()) == shown {
                continue;
            }
            table.update(cx, |table, cx| {
                let rows = table.rows();
                table.invalidate_rows(0..rows, cx);
            });
        }
    }

    /// A view made as `making`, from view `from`, parked after the last:
    /// its id, or why not (the list is full, a CSV loading).
    pub(super) fn add_view(
        &mut self,
        making: Making,
        from: ViewId,
        cx: &mut Context<Self>,
    ) -> Result<ViewId, String> {
        if let Load::Open {
            csv: Some(load), ..
        } = &self.load
            && load.state == super::IngestState::Loading
        {
            return Err(format!("{}.", crate::table::LOADING));
        }
        let open = self.opens_of_file();
        let Load::Open { views, .. } = &mut self.load else {
            return Err("No file is open.".into());
        };
        views.room().map_err(|why| why.to_string())?;
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let id = views
            .add(making.base, making.kind, from, Slot::default())
            .map_err(|why| why.to_string())?;
        let view = making.view;
        let calls = view.calls();
        let table =
            cx.new(|cx| crate::table::new(making.source, open, id, making.rows, calls, engine, cx));
        self.watch_view_table(&table, cx);
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(id)
        {
            slot.payload.stored = making.stored;
            slot.payload.parked = Some(Parked {
                table,
                view: Box::new(view),
                rows_applied: Vec::new(),
                drawn: Vec::new(),
                laid_out: false,
                filtering: None,
                finished: None,
                sort_cleared: None,
                landing: None,
            });
        }
        Ok(id)
    }

    /// Renames view `id` (the list's rename, in its row), or says why not.
    pub(crate) fn rename_view(&mut self, id: ViewId, text: &str, cx: &mut Context<Self>) {
        self.clear_click_notice();
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        if let Err(why) = views.rename(id, text) {
            self.click_notice(why.to_string());
        }
        self.publish_views();
        cx.notify();
    }

    /// A duplicate of view `id`, shown: its state, its rows read again (a
    /// grouping's from the same table), right after it in the list.
    pub(crate) fn duplicate_view(
        &mut self,
        id: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_click_notice();
        // Its rows still being made: the copy would never get them.
        if self.tasks.making(id).is_some() {
            self.click_notice(
                "Its rows are still being read: duplicate it once they're in.".into(),
            );
            cx.notify();
            return;
        }
        let Some((table, view)) = self.view_parts(id) else {
            return;
        };
        let source = table.read(cx).delegate().view().query().clone();
        let rows = {
            use seiza_duckdb::view::RowSource as _;
            source.rows()
        };
        let mut copy = view.clone();
        // Its sort failed, was stopped, or landed while it was parked (its
        // own controller follows when it's shown): the copy starts with
        // its table's.
        let behind = self
            .views()
            .and_then(|views| views.get(id))
            .and_then(|slot| slot.payload.parked.as_ref())
            .is_some_and(|parked| parked.sort_cleared.is_some())
            || table.read(cx).delegate().landed();
        if behind {
            copy.set_sort(
                table
                    .read(cx)
                    .sort()
                    .first()
                    .map(|key| (key.column, crate::filter::Direction::of(key.direction))),
            );
        }
        if let Load::Open {
            csv: Some(load), ..
        } = &self.load
            && load.state == super::IngestState::Loading
        {
            self.click_notice(format!("{}.", crate::table::LOADING));
            cx.notify();
            return;
        }
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        if let Err(why) = views.room() {
            self.click_notice(why.to_string());
            cx.notify();
            return;
        }
        let stored = views.get(id).and_then(|slot| slot.payload.stored.clone());
        let failed = views.get(id).and_then(|slot| slot.payload.failed.clone());
        let answer = views.get(id).and_then(|slot| slot.payload.answer.clone());
        // Added through the list's own duplicate, so it's numbered and
        // placed after its view; its table is made here.
        let open = self.opens_of_file();
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        let Ok(new) = views.duplicate(id, Slot::default()) else {
            return;
        };
        let calls = copy.calls();
        let table = cx.new(|cx| crate::table::new(source, open, new, rows, calls, engine, cx));
        self.watch_view_table(&table, cx);
        let state = copy.view();
        let name = self
            .views()
            .and_then(|views| views.get(new))
            .map(|view| view.name.text())
            .unwrap_or_default();
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(new)
        {
            slot.payload.stored = stored;
            slot.payload.failed = failed;
            slot.payload.answer = answer;
            slot.payload.parked = Some(Parked {
                table,
                view: Box::new(copy),
                rows_applied: Vec::new(),
                drawn: Vec::new(),
                laid_out: false,
                filtering: None,
                finished: None,
                sort_cleared: None,
                landing: None,
            });
        }
        self.opened_view(
            new,
            id,
            None,
            format!("Duplicated the view as {name}"),
            crate::log::Origin::Click,
            state,
            window,
            cx,
        );
    }

    /// A new view of every row of the file, shown.
    pub(crate) fn new_rows_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_click_notice();
        let Some((source, view)) = self.file_parts(cx) else {
            return;
        };
        let from = self.views().map_or(crate::views::ALL_ROWS, Views::current);
        let rows = view.view().source.rows;
        let state = view.view();
        let making = Making {
            base: "All rows".into(),
            kind: crate::views::Kind::Rows,
            view,
            source,
            rows,
            stored: None,
        };
        match self.add_view(making, from, cx) {
            Ok(id) => {
                self.opened_view(
                    id,
                    from,
                    None,
                    "A new view of all rows".into(),
                    crate::log::Origin::Click,
                    state,
                    window,
                    cx,
                );
            }
            Err(why) => {
                self.click_notice(why);
                cx.notify();
            }
        }
    }

    /// View `id` opened from view `from`: its first entry in the log, and
    /// it shown. The entry's id.
    #[expect(clippy::too_many_arguments, reason = "an opening's every part")]
    pub(super) fn opened_view(
        &mut self,
        id: ViewId,
        from: ViewId,
        command: Option<String>,
        words: String,
        origin: crate::log::Origin,
        state: crate::view::ViewState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> u32 {
        self.switch_view(id, window, cx);
        let reply = self.rows_reply(cx);
        let entry = self.log.opened(
            id,
            from,
            command,
            words,
            reply,
            origin,
            crate::log::now(),
            state,
        );
        self.count_current(super::Asked::Restored);
        self.publish_views();
        cx.notify();
        entry
    }

    /// Closes view `id` (the list's close, a task's Stop, `undo` of the
    /// step that opened it): its tasks stopped, its table closed, its
    /// grouping's table dropped with the last view reading it, its
    /// entries' ways back gone. If it was shown, the view it came from is.
    pub(crate) fn close_view(&mut self, id: ViewId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(views) = self.views() else {
            return;
        };
        if id == crate::views::ALL_ROWS {
            self.click_notice(crate::views::Refused::Fixed.to_string());
            cx.notify();
            return;
        }
        if !views.is_open(id) {
            return;
        }
        // Shown: the view it goes back to is shown first, so it's parked.
        if views.current() == id {
            let Some(view) = views.get(id) else {
                return;
            };
            let back = view
                .from
                .filter(|from| views.is_open(*from))
                .or_else(|| {
                    let list = views.list();
                    let at = list.iter().position(|view| view.id == id)?;
                    Some(list[at - 1].id)
                })
                .unwrap_or(crate::views::ALL_ROWS);
            if !self.switch_view(back, window, cx) {
                return;
            }
        }
        self.stop_view_tasks(id, cx);
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        if let Ok(slot) = views.close(id)
            && let Some(parked) = slot.parked
        {
            // Entries still counting its rows never will.
            const CLOSED: &str = "Not counted: its view closed first.";
            let mut counting = Vec::new();
            if let Some(filtering) = parked.filtering {
                counting.extend(filtering.entries.iter().map(|&(id, _)| id));
                filtering.stop();
            }
            let mut unshown = None;
            if let Some(finished) = parked.finished {
                counting.extend(finished.entries.iter().map(|&(id, _)| id));
                unshown = finished.index();
            }
            for entry in counting {
                if self
                    .log
                    .entries()
                    .iter()
                    .any(|logged| logged.id == entry && logged.reply == crate::log::Reply::Counting)
                {
                    self.log
                        .settle(entry, crate::log::Reply::Answer(CLOSED.into()));
                }
            }
            if unshown.is_none() {
                unshown = parked.landing.and_then(crate::table::Built::unlanded);
            }
            parked.table.update(cx, |table, cx| {
                table.delegate().forget_asked();
                let view = table.delegate_mut().view_mut();
                if let Some(index) = unshown {
                    view.discard(index);
                }
                view.close();
                table.close(cx);
            });
        }
        self.log.close_view(id);
        self.publish_views();
        cx.notify();
    }

    /// `?bench`'s pages hook (`crate::frame`'s `__tychoPages`): each
    /// view's loaded pages and their bytes, shown or parked, left in
    /// `globalThis.__tychoCache` for the check that a parked view gives
    /// its pages up.
    pub(crate) fn pages_for_bench(&mut self, cx: &mut Context<Self>) {
        let Some(views) = self.views() else {
            return;
        };
        let now = seiza::marks::now();
        let tables: Vec<(ViewId, Entity<RowTable>)> = views
            .list()
            .iter()
            .filter_map(|view| Some((view.id, self.view_parts(view.id)?.0.clone())))
            .collect();
        let list: Vec<serde_json::Value> = tables
            .into_iter()
            .map(|(id, table)| {
                let stats = table.update(cx, |table, _| table.stats(now));
                serde_json::json!({
                    "id": id,
                    "pages": stats.loaded_pages,
                    "bytes": stats.cache_bytes,
                })
            })
            .collect();
        let value = js_sys::JSON::parse(&serde_json::Value::Array(list).to_string())
            .unwrap_or(wasm_bindgen::JsValue::NULL);
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &wasm_bindgen::JsValue::from_str("__tychoCache"),
            &value,
        );
    }

    /// The list's Close of view `id` (its row's menu, the Engine tab's):
    /// closed, and said in the log, so an undo of it can be built on the
    /// log later (`docs/DECISIONS.md`, "Scope", 2026-11-29). A task's Stop
    /// and `undo` close a view without it: each has its own entry.
    pub(crate) fn close_view_asked(
        &mut self,
        id: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self
            .views()
            .and_then(|views| views.get(id))
            .filter(|view| view.id != crate::views::ALL_ROWS)
            .map(|view| view.name.text())
        else {
            // All rows, or a view closed since: said, or nothing.
            self.close_view(id, window, cx);
            return;
        };
        self.clear_click_notice();
        self.close_view(id, window, cx);
        let shown = self
            .views()
            .map(|views| views.shown().name.text())
            .unwrap_or_default();
        self.log.note(
            None,
            format!("Closed the view {name}"),
            crate::log::Reply::Answer(format!("Showing {shown}.")),
            crate::log::Origin::Click,
            crate::log::now(),
        );
        cx.notify();
    }

    /// The list's Close all (its head's menu, the Engine tab's): every view
    /// but All rows closed, All rows shown, one entry in the log.
    pub(crate) fn close_all_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(views) = self.views() else {
            return;
        };
        let ids: Vec<ViewId> = views
            .list()
            .iter()
            .map(|view| view.id)
            .filter(|&id| id != crate::views::ALL_ROWS)
            .collect();
        if ids.is_empty() {
            return;
        }
        self.clear_click_notice();
        // All rows first, so no close shows a view about to close.
        if !self.switch_view(crate::views::ALL_ROWS, window, cx) {
            return;
        }
        let closed = ids.len();
        for id in ids {
            self.close_view(id, window, cx);
        }
        self.log.note(
            None,
            if closed == 1 {
                "Closed the one other view".to_owned()
            } else {
                format!("Closed all {closed} other views")
            },
            crate::log::Reply::Answer("Showing All rows.".into()),
            crate::log::Origin::Click,
            crate::log::now(),
        );
        cx.notify();
    }

    /// The row's menu's Move up or Move down of view `id`.
    pub(crate) fn move_view(&mut self, id: ViewId, up: bool, cx: &mut Context<Self>) {
        self.clear_click_notice();
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        if let Err(why) = views.move_by(id, up) {
            self.click_notice(why.to_string());
        }
        self.publish_views();
        cx.notify();
    }

    /// A press in the list that goes on: the last one's refusal is gone
    /// (the notice stays "until the next action").
    pub(crate) fn clear_click_notice(&mut self) {
        if self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.about == super::About::Click)
        {
            self.notice = None;
        }
    }

    /// The open's number, which names its tables.
    pub(super) fn opens_of_file(&self) -> u64 {
        self.file_open
    }

    /// A press in the list refused: said in the notice, as a menu's
    /// refused command is, and marked as a refusal.
    pub(super) fn click_notice(&mut self, text: String) {
        self.notice = Some(super::Notice::new(text.into(), true, super::About::Click));
    }

    /// Hears a view's table as the file's first table is heard
    /// (`Workbench::watch_table`), its first-rows step left to the file's.
    pub(super) fn watch_view_table(&mut self, table: &Entity<RowTable>, cx: &mut Context<Self>) {
        let started_at = self.opened_at;
        self.watch_table(table, None, started_at, cx);
    }

    /// Publishes the views and the tasks to `globalThis.__tychoViews`
    /// when they changed, while measuring: read-only, for the checks.
    pub(super) fn publish_views(&mut self) {
        if !crate::targets::measuring() {
            return;
        }
        let views = self.view_facts();
        let tasks = self.tasks.facts();
        let json = serde_json::json!({
            "views": views,
            "tasks": tasks,
            "current": self.views().map(Views::current),
        })
        .to_string();
        if self.shown_views.as_deref() == Some(json.as_str()) {
            return;
        }
        let value = js_sys::JSON::parse(&json).unwrap_or(wasm_bindgen::JsValue::NULL);
        crate::view::freeze(&value);
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &wasm_bindgen::JsValue::from_str("__tychoViews"),
            &value,
        );
        self.shown_views = Some(json);
    }
}
