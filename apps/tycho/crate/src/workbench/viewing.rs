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
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
pub(super) struct Slot {
    /// Its rows, shown or parked alike (`crate::rows`): which filters and
    /// sort they have, what's built for them, and the log's steps that
    /// wait for it. The workbench sends it events and carries out what it
    /// answers (`super::rowing`).
    pub(super) machine: crate::rows::Machine,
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
    /// The task that makes its rows, to queue again after the engine
    /// stops (`super::tasks::Remake`); none for a view of the file's rows.
    #[cfg(target_family = "wasm")]
    pub(super) remake: Option<super::tasks::Remake>,
    /// The engine stopped and its task isn't queued again yet: it is once
    /// the view is shown (`Workbench::holds`).
    pub(super) remaking: bool,
    /// Its opening's entry said its table couldn't be stored: it asks again
    /// with the task "Try again" queues.
    pub(super) unstored: bool,
    /// The rows its table drew as the engine stopped, and where it stood
    /// over them: given back once the same rows are in
    /// (`Workbench::place_back`).
    pub(super) place: Option<(crate::rows::Rows, crate::table::Place)>,
    /// A grouped or pivoted view's totals row (`crate::totals`), from its
    /// rows' first making on; none for a view of the file's rows.
    pub(super) totals: Option<crate::totals::Totals>,
    /// Its selection's readout (`crate::summary::readout`), kept while
    /// it's parked.
    pub(super) readout: crate::summary::readout::Readout,
}

impl Slot {
    /// A view whose rows are `machine`'s, shown until it's parked.
    #[cfg_attr(
        not(target_family = "wasm"),
        expect(dead_code, reason = "only the web build opens files")
    )]
    pub(super) fn new(machine: crate::rows::Machine) -> Self {
        Self {
            machine,
            parked: None,
            #[cfg(target_family = "wasm")]
            stored: None,
            failed: None,
            making: false,
            answer: None,
            #[cfg(target_family = "wasm")]
            remake: None,
            remaking: false,
            unstored: false,
            place: None,
            totals: None,
            readout: Default::default(),
        }
    }
}

/// A view not shown: its table, its controller, and what the workbench
/// keeps for the shown table. Its rows are its slot's machine's.
#[cfg_attr(
    not(target_family = "wasm"),
    expect(dead_code, reason = "only the web build opens files")
)]
pub(super) struct Parked {
    pub(super) table: Entity<RowTable>,
    pub(super) view: Box<Controller>,
    /// Each column's width as drawn (`Workbench::drawn`).
    pub(super) drawn: Vec<f32>,
    /// Its table has been laid out (`Workbench::laid_out`).
    pub(super) laid_out: bool,
}

/// A grouping's table in `tycho_view`: dropped in DuckDB when the last
/// view reading it goes.
#[cfg(target_family = "wasm")]
pub(super) struct Stored {
    pub(super) name: String,
    pub(super) engine: seiza_duckdb::Engine,
    /// The engine that held it is gone: nothing is sent for it again. The
    /// views that read it still share it, so the one made again in its
    /// place is given to each (`Workbench::read_stored`).
    pub(super) gone: std::cell::Cell<bool>,
}

#[cfg(target_family = "wasm")]
impl Stored {
    /// Dropped in DuckDB now, on an engine that is up (a CSV read again):
    /// the views that read it share it still, and the one made again in
    /// its place is given to each.
    pub(super) fn drop_now(&self) {
        if self.gone.replace(true) {
            return;
        }
        drop(
            self.engine
                .query(&format!("DROP TABLE IF EXISTS {}", self.name))
                .1
                .keep(),
        );
    }
}

#[cfg(target_family = "wasm")]
impl Drop for Stored {
    fn drop(&mut self) {
        if self.gone.get() {
            return;
        }
        // Sent now, behind any read DuckDB already started on it.
        drop(
            self.engine
                .query(&format!("DROP TABLE IF EXISTS {}", self.name))
                .1
                .keep(),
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
    /// A task makes its rows: its own start no build until they're in.
    pub(super) made_by_task: bool,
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
                    facts.pivot = self
                        .view_parts(facts.id)
                        .is_some_and(|(_, controller)| controller.is_pivot());
                }
                if let Some(view) = views.get(facts.id) {
                    let machine = &view.payload.machine;
                    facts.waiting = !machine.is_unmade()
                        && (machine.down() || machine.forgot() || view.payload.remaking);
                    // The shown view's rows on their way back carry the
                    // haze, never the clock.
                    #[cfg(target_family = "wasm")]
                    let under_way = facts.current
                        && (self.shown_rebuilding()
                            || matches!(
                                self.recovering.state(),
                                crate::recovery::State::Starting(_)
                                    | crate::recovery::State::Opening(_)
                                    | crate::recovery::State::Restoring(_)
                            ));
                    #[cfg(not(target_family = "wasm"))]
                    let under_way = false;
                    #[cfg(target_family = "wasm")]
                    let not_rebuilt = self.not_rebuilt(facts.id);
                    #[cfg(not(target_family = "wasm"))]
                    let not_rebuilt = facts.waiting;
                    facts.clock = not_rebuilt && !under_way;
                }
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
                    if facts.clock {
                        facts.size = Some(crate::recovery::words::NOT_REBUILT.into());
                    }
                }
                facts
            })
            .collect()
    }

    /// Why the shown view's rows can't be read yet, if so: still being
    /// made by a task, or never made (its grouping failed), as the catalog
    /// refuses a step that reads them.
    pub(super) fn rows_wait(&self) -> Option<String> {
        self.rows_wait_of(self.views()?.current())
    }

    /// Why view `id`'s rows can't be read yet, shown or parked, as
    /// [`Self::rows_wait`] says it.
    pub(super) fn rows_wait_of(&self, id: crate::views::ViewId) -> Option<String> {
        let slot = self.views()?.get(id)?;
        if slot.payload.making || self.tasks.making(id).is_some() {
            return Some(format!("{}.", crate::table::MAKING));
        }
        let why = slot.payload.failed.as_ref()?;
        Some(format!("{why} Group again for a fresh view of its groups."))
    }

    /// The view the shown grouping came from, where an action written for
    /// the file's rows runs (`crate::command::plan::GroupedFrom`): back
    /// through the views it came from (a grouping duplicated came from
    /// another) to the first of the file's own rows, while each is open.
    /// None for a view that isn't a grouping, one whose way back is
    /// closed, and one whose rows aren't back after DuckDB stopped (they
    /// come back when it's shown, and take no step meanwhile).
    #[cfg(target_family = "wasm")]
    pub(super) fn grouped_source(&self) -> Option<(ViewId, String, &Controller)> {
        let views = self.views()?;
        let (_, shown) = self.view_parts(views.current())?;
        let Some(crate::view::Of::Grouping(_)) = shown.of() else {
            return None;
        };
        let mut from = views.shown().from;
        // Each step goes back one view, so the walk ends.
        for _ in 0..views.list().len() {
            let id = from.filter(|&id| views.is_open(id))?;
            let slot = views.get(id)?;
            let (_, controller) = self.view_parts(id)?;
            match controller.of() {
                Some(crate::view::Of::Grouping(_)) => from = slot.from,
                Some(crate::view::Of::AllRows { .. }) => return None,
                None if slot.payload.machine.down() => return None,
                None => return Some((id, slot.name.text(), controller)),
            }
        }
        None
    }
}

#[cfg(target_family = "wasm")]
impl Workbench {
    /// Each view's line under its name (`views::view_line`): its rows or
    /// groups as its table counts them, only once its table's rows are
    /// chosen by the filters it has (a parked view's are applied when it's
    /// shown, a shown view's once their index is built), and its filters.
    pub(super) fn view_lines(&self, facts: &mut [crate::views::ViewFacts], cx: &App) {
        use crate::views::{LineOf, view_line};
        let Load::Open { summary, .. } = &self.load else {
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
                // Counted once its table draws the rows its filters ask,
                // whatever its sort waits for.
                let counted = self
                    .machine(view.id)
                    .is_some_and(crate::rows::Machine::count_known)
                    .then(|| table.read(cx).rows());
                let own = controller.filters().len();
                match controller.of() {
                    Some(crate::view::Of::Grouping(grouping)) => LineOf::Groups {
                        groups: counted,
                        columns: grouping
                            .across
                            .as_ref()
                            .filter(|across| across.values.is_some())
                            .map(crate::group::Across::columns),
                        own,
                        made_with: grouping.filters.drawn(),
                    },
                    Some(crate::view::Of::AllRows { filters, .. }) => LineOf::AllRows {
                        rows: counted,
                        file: summary.rows,
                        filters: own,
                        groups_kept: filters.drawn(),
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
        super::rowing::parts(&self.load, id)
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

    /// The shown view as SQL text over the file by its name
    /// (`crate::export::as_sql`): a CSV read with its options and the
    /// types Tycho ended with. Why not, as a sentence. Refused for a CSV
    /// whose read stopped part way: SQL over the whole file would read
    /// rows the view doesn't hold, or the bytes that stopped it. Refused
    /// too while a chunked file loads: its types are those read so far, and
    /// a JSON Lines file's whole numbers would round a later decimal with
    /// no error (`docs/DECISIONS.md`, "Scope", 2026-12-20, "\"Copy as SQL\"
    /// waits for a file's load…").
    pub(crate) fn view_sql(&self, cx: &App) -> Result<String, String> {
        use crate::export::{FileRead, as_sql};

        const NO_FILE: &str = "No file is open.";
        let Load::Open { view, csv, .. } = &self.load else {
            return Err(NO_FILE.into());
        };
        let (_, own) = self.file_parts(cx).ok_or(NO_FILE)?;
        let read = match csv {
            Some(load) if load.state == super::IngestState::Loading => {
                return Err(crate::table::still_loading("copy the SQL"));
            }
            Some(load) => match (&load.reading, &load.state) {
                // Over a Parquet file of the rows Tycho read, the whole
                // sheet's or not (`docs/DECISIONS.md`, "Scope", 2026-12-30,
                // "\"Copy as SQL\" on a workbook…").
                (super::LoadReading::Sheet { reading }, state) => {
                    let part =
                        reading.totals.is_none() || matches!(state, super::IngestState::Stopped(_));
                    FileRead::sheet(&view.source().name, &reading.sheet, part)
                }
                (reading, super::IngestState::Stopped(_)) => {
                    let file = match reading {
                        super::LoadReading::Lines { .. } => "JSONL file",
                        _ => "CSV",
                    };
                    return Err(format!(
                        "Tycho read only part of this {file}, so SQL over the whole file wouldn't give the view's rows."
                    ));
                }
                (super::LoadReading::Csv { reading, .. }, _) => FileRead::Csv {
                    read: reading.copied(own.columns()),
                    unzipped: load.unzipped,
                },
                (super::LoadReading::Lines { reading, marked }, _) => FileRead::Jsonl {
                    columns: reading.columns.clone(),
                    marked: *marked,
                    unzipped: load.unzipped,
                },
            },
            None => FileRead::Parquet,
        };
        as_sql(view, own.columns(), &read).map_err(|why| why.0)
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
            drawn: std::mem::replace(&mut self.drawn, target.drawn),
        };
        let current = views.current();
        if let Some(slot) = views.get_mut(current) {
            slot.payload.parked = Some(parked);
        }
        views.switch(id);
        self.park_pages(current, cx);
        self.laid_out = laid_out;
        self.log.show(id);
        // What's the shown table's alone starts again with it: its
        // selection, which the Row tab follows, is the table's own still.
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
        // The parked view's rows hold what touches its table from here;
        // the shown one's are given what they held, and start what they
        // waited to.
        self.rows_event(current, crate::rows::Event::Parked, cx);
        // A refusal's line about the view parked goes; its log keeps it.
        self.clear_other_views_line(id);
        self.rows_event(id, crate::rows::Event::Shown, cx);
        // The shown table's selection, for the Row tab and the readout:
        // the table kept it while parked.
        if let Load::Open { table, .. } = &self.load {
            let table = table.read(cx);
            self.active = super::active_of(table.selection(), table.order());
        }
        self.readout_switched(current, id, cx);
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
        // The view left takes what another tab did to it while it was
        // shown (`crate::written::merge`, `Tab::leave`).
        #[cfg(target_family = "wasm")]
        {
            self.kept_left(current, window, cx);
            // Another tab's version it couldn't take while parked: now.
            self.kept_retry_soon(cx);
        }
        cx.notify();
        true
    }

    /// The page's density: every view's table takes it, and every table
    /// opened from now on (`crate::table::new`).
    #[cfg(target_family = "wasm")]
    pub(crate) fn set_density(&mut self, density: crate::table::Density, cx: &mut Context<Self>) {
        if cx
            .try_global::<crate::table::Density>()
            .copied()
            .unwrap_or_default()
            == density
        {
            return;
        }
        cx.set_global(density);
        let tables: Vec<Entity<RowTable>> = match &self.load {
            Load::Open { table, views, .. } => std::iter::once(table.clone())
                .chain(
                    views
                        .list()
                        .iter()
                        .filter_map(|view| view.payload.parked.as_ref())
                        .map(|parked| parked.table.clone()),
                )
                .collect(),
            _ => Vec::new(),
        };
        for table in tables {
            table.update(cx, |table, cx| table.set_density(density.table(), cx));
        }
        cx.notify();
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
            return Err(crate::table::still_loading(crate::table::ADD_A_VIEW));
        }
        let open = self.file_open();
        let set_aside = self.set_aside();
        let Load::Open { views, .. } = &mut self.load else {
            return Err("No file is open.".into());
        };
        views.room().map_err(|why| why.to_string())?;
        let count = views.list().len();
        // The ceiling is the workbook's: every sheet's views count.
        if count + set_aside >= crate::views::MOST {
            return Err(crate::views::FULL.into());
        }
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        // Every group's rows keep a condition: an index, whatever is asked.
        let conditioned = matches!(making.view.of(), Some(crate::view::Of::AllRows { .. }));
        let machine = crate::rows::Machine::view(conditioned, making.made_by_task);
        let id = views
            .add(making.base, making.kind, from, Slot::new(machine))
            .map_err(|why| why.to_string())?;
        let view = making.view;
        let calls = view.calls();
        // Opened with filters: none of its source's rows are drawn before
        // theirs (`crate::rows`, "A view opened with filters").
        let rows = if view.filters().is_empty() {
            making.rows
        } else {
            0
        };
        let table =
            cx.new(|cx| crate::table::new(making.source, open, id, rows, calls, engine, cx));
        self.watch_view_table(&table, cx);
        if let Load::Open { views, .. } = &mut self.load
            && let Some(slot) = views.get_mut(id)
        {
            slot.payload.stored = making.stored;
            slot.payload.parked = Some(Parked {
                table,
                view: Box::new(view),
                drawn: Vec::new(),
                laid_out: false,
            });
            // Made parked: its readout reads nothing until it's shown.
            slot.payload
                .readout
                .event(crate::summary::readout::Event::Parked);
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
        // No view is made while DuckDB is down: refused whole.
        if self.refused_down(cx) {
            return;
        }
        // Its rows still being made: the copy would never get them.
        if self.tasks.making(id).is_some()
            || self.machine(id).is_some_and(crate::rows::Machine::making)
        {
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
            use crate::view_rows::RowSource as _;
            source.rows()
        };
        let copy = view.clone();
        if let Load::Open {
            csv: Some(load), ..
        } = &self.load
            && load.state == super::IngestState::Loading
        {
            self.click_notice(crate::table::still_loading(crate::table::ADD_A_VIEW));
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
        // A grouping's table a task stored is the copy's too: if the
        // engine stops, the task that made it makes it again for both.
        let remake = stored
            .as_ref()
            .and(views.get(id))
            .and_then(|slot| slot.payload.remake.clone())
            .map(super::tasks::Remake::of_a_copy);
        // Added through the list's own duplicate, so it's numbered and
        // placed after its view; its table is made here.
        let open = self.file_open();
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        // Its table starts on every row of its source, or on none where it
        // is filtered or is every group's rows: its opening asks its
        // state's.
        let conditioned = matches!(copy.of(), Some(crate::view::Of::AllRows { .. }));
        let rows = if conditioned || !copy.filters().is_empty() {
            0
        } else {
            rows
        };
        let machine = crate::rows::Machine::view(conditioned, remake.is_some());
        let Ok(new) = views.duplicate(id, Slot::new(machine)) else {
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
            // Its rows are a task's, made already: told before its
            // opening, so its own filters and sort are built from there.
            let made = remake.is_some();
            slot.payload.remake = remake;
            slot.payload.parked = Some(Parked {
                table,
                view: Box::new(copy),
                drawn: Vec::new(),
                laid_out: false,
            });
            if made {
                #[cfg(target_family = "wasm")]
                self.totals_copied(id, new);
                self.rows_event(new, crate::rows::Event::Made { count: None }, cx);
            }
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
        // No view is made while DuckDB is down: refused whole.
        if self.refused_down(cx) {
            return;
        }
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
            made_by_task: false,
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
        // Its rows hear of its opening, then that it's shown: what they
        // answer is its entry's reply (but where a task makes them, which
        // writes its own).
        let rows = crate::rows::Rows::of(&state);
        let entry = self.log.opened(
            id,
            from,
            command,
            words,
            crate::log::Reply::Counting,
            origin,
            crate::log::now(),
            state,
        );
        self.rows_event(id, crate::rows::Event::Opened { entry, rows }, cx);
        self.switch_view(id, window, cx);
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
        // Its selection's summary out, if any, is canceled in DuckDB.
        self.summing.take_if(|out| out.view == id);
        // Its rows give up what they wait for and hold, while its table
        // is still there; entries still counting them never will.
        self.close_rows(id, cx);
        self.stop_view_tasks(id, cx);
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        if let Ok(slot) = views.close(id)
            && let Some(parked) = slot.parked
        {
            parked.table.update(cx, |table, cx| {
                table.delegate().forget_all();
                table.delegate_mut().view_mut().close();
                table.close(cx);
            });
        }
        self.log.close_view(id);
        self.end_consent(crate::consent::Scope::View(id), cx);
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
            format!("Closed the view {}", crate::command::said(&name)),
            crate::log::Reply::Answer(format!("Showing {}.", crate::command::said(&shown))),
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
            crate::log::Reply::Answer(r#"Showing "All rows"."#.into()),
            crate::log::Origin::Click,
            crate::log::now(),
        );
        cx.notify();
    }

    /// The row's menu's Move up or Move down of view `id`.
    pub(crate) fn move_view(&mut self, id: ViewId, up: bool, cx: &mut Context<Self>) {
        self.move_view_with(id, |views| views.move_by(id, up), cx);
    }

    /// A row dragged in the left panel's list and dropped at place `to`.
    pub(crate) fn move_view_to(&mut self, id: ViewId, to: usize, cx: &mut Context<Self>) {
        self.move_view_with(id, |views| views.move_to(id, to), cx);
    }

    /// A move of view `id` by `how`: refused in the notice, or said in the
    /// kept views' live region where it moved.
    fn move_view_with(
        &mut self,
        id: ViewId,
        how: impl FnOnce(&mut Views<Slot>) -> Result<bool, crate::views::Refused>,
        cx: &mut Context<Self>,
    ) {
        self.clear_click_notice();
        let Load::Open { views, .. } = &mut self.load else {
            return;
        };
        match how(views) {
            Err(why) => self.click_notice(why.to_string()),
            Ok(true) => {
                if let Some(place) = views.list().iter().position(|view| view.id == id) {
                    let of = views.list().len();
                    let name = views.list()[place].name.text();
                    self.kept_say(crate::written::keep::moved(&name, place + 1, of));
                }
            }
            Ok(false) => {}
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
