//! What DuckDB holds, read for the views list's foot and the Engine tab
//! (`crate::holds`), and each build's admission (`crate::peak`): the
//! workbench's side. A reading is one query (`holds::READ_SQL`), sent at
//! each build's turn (its admission, which every view's size is measured
//! from), when what the views have built differs from the last reading's
//! and nothing is building (a query sent during a build waits for one of
//! its slices, and would count a build no view shows yet), or when the
//! page asks (the Engine tab opening). The one on a timer is the running
//! build's, every half second, for what it has taken so far.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;

use super::{IngestState, Load, Workbench};
use crate::holds::{BuiltView, HoldsFacts, Reading, Sizes, Stamp};
use crate::task::TaskId;
use crate::views::ViewId;

/// How often the running build's memory is read.
const POLL: Duration = Duration::from_millis(500);

/// What runs beside a build that doesn't fit (a page read, a profile's
/// query, the last build's buffers) past which DuckDB is read again before
/// it's refused: what's under way gives its memory back as it ends.
const UNDER_WAY: u64 = 32 << 20;

/// How many times DuckDB is read again for it, [`POLL`] apart.
const SETTLE_TRIES: usize = 4;

/// How often an admission looks whether the views' database is back, which
/// takes two statements.
const PUT_BACK_POLL: Duration = Duration::from_millis(20);

/// How many times an admission's checkpoint may find it ended: once for the
/// tables that went, once for an empty one with no room.
const PUT_BACK_TRIES: usize = 3;

/// One reading's figures, from [`crate::holds::READ_SQL`]'s answer.
fn reading_of(result: &seiza_duckdb::arrow::QueryResult) -> Option<Reading> {
    let bytes = |column: usize| {
        use seiza_duckdb::arrow::Value;
        match result.value(0, column)? {
            Value::Int(n) => u64::try_from(n).ok(),
            Value::UInt(n) => Some(n),
            _ => None,
        }
    };
    Reading::of(bytes)
}

/// What the workbench keeps of DuckDB's memory.
#[derive(Default)]
pub(super) struct Holding {
    pub(super) sizes: Sizes,
    reading: Option<Reading>,
    /// The shown table's loaded rows and their bytes, at the last reading.
    loaded: Option<(u64, u64)>,
    /// The reading out.
    out: Option<Task<()>>,
    /// The page asked for a reading (the Engine tab opened).
    asked: bool,
    /// What a reading that failed was sent for: not sent again until what's
    /// built changes or the page asks.
    failed: Option<BTreeMap<ViewId, Stamp>>,
    /// As the frame carries it: shared, written again only when it differs.
    pub(super) written: Rc<HoldsFacts>,
    /// What DuckDB's memory has grown by since the running build started,
    /// read every [`POLL`].
    so_far: Option<(TaskId, u64)>,
    /// The running build's reading every [`POLL`].
    poll: Option<Task<()>>,
    /// `globalThis.__tychoBuilt` as last published, while measuring.
    published: Option<String>,
}

impl Workbench {
    /// What each view has built in DuckDB, by its tables' names. A table
    /// views share (a grouping's, a sort's copy) is the first view's in the
    /// list that reads it, so it's measured and said once.
    fn built_stamps(&self, cx: &App) -> BTreeMap<ViewId, Stamp> {
        let Some(views) = self.views() else {
            return BTreeMap::new();
        };
        let mut groups = Vec::new();
        let mut copies = Vec::new();
        views
            .list()
            .iter()
            .map(|view| {
                let mut stamp = Stamp::default();
                if let Some((table, _)) = self.view_parts(view.id) {
                    let rows = table.read(cx).delegate();
                    let built = rows.view().built();
                    stamp.index = built.index.map(str::to_owned);
                    // The copy it reads, or one built that it holds until
                    // its rows land (parked, or waiting on their index).
                    let copy = built
                        .copy
                        .map(str::to_owned)
                        .or_else(|| rows.held_copies(true).into_iter().next());
                    if let Some(copy) = copy
                        && !copies.contains(&copy)
                    {
                        copies.push(copy.clone());
                        stamp.copy = Some(copy);
                    }
                    // An index built and held, in DuckDB already.
                    stamp.finished = rows.held_indexes().into_iter().next();
                }
                if let Some(stored) = &view.payload.stored
                    && !stored.gone.get()
                    && !groups.contains(&stored.name)
                {
                    groups.push(stored.name.clone());
                    stamp.groups = Some(stored.name.clone());
                }
                (view.id, stamp)
            })
            .collect()
    }

    /// Whether DuckDB is building something for a view, or loading a CSV:
    /// a reading waits for it.
    fn building(&self, cx: &App) -> bool {
        let Load::Open {
            table, csv, views, ..
        } = &self.load
        else {
            return false;
        };
        views
            .list()
            .iter()
            .any(|view| view.payload.machine.job().is_some())
            || !self.tasks.list().is_empty()
            || table.read(cx).delegate().sorting()
            || csv
                .as_ref()
                .is_some_and(|load| load.state == IngestState::Loading)
            || views.list().iter().any(|view| {
                view.payload
                    .parked
                    .as_ref()
                    .is_some_and(|parked| parked.table.read(cx).delegate().sorting())
            })
    }

    /// The page's ask for a reading: the Engine tab opened.
    pub(crate) fn read_holds(&mut self, cx: &mut Context<Self>) {
        self.holding.asked = true;
        cx.notify();
    }

    /// Sends a reading if one is due (from the render).
    pub(super) fn sync_holds(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.load, Load::Open { .. }) {
            if self.holding.reading.is_some() || self.holding.out.is_some() {
                self.holding = Holding::default();
            }
            return;
        }
        // Nothing reads an engine that is down, or a file that isn't back.
        if self.holding.out.is_some() || self.building(cx) || self.recovering.mending() {
            return;
        }
        let stamps = self.built_stamps(cx);
        let due = self.holding.asked
            || (self.holding.sizes.changed(&stamps)
                && self.holding.failed.as_ref() != Some(&stamps))
            || self.holding.reading.is_none() && self.holding.failed.is_none();
        if !due {
            return;
        }
        self.holding.asked = false;
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let (_, result) = engine.query(crate::holds::READ_SQL);
        let open = self.file_open();
        self.holding.out = Some(cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |this, cx| {
                this.holding.out = None;
                // Another file since: its own reading follows.
                if this.file_open() != open {
                    return;
                }
                let Some(reading) = result.ok().as_ref().and_then(reading_of) else {
                    this.holding.failed = Some(stamps);
                    return;
                };
                this.took_reading(stamps, reading, cx);
            });
        }));
    }

    /// A reading taken while nothing builds: the views' sizes, the meter,
    /// and the shown table's loaded rows.
    fn took_reading(
        &mut self,
        stamps: BTreeMap<ViewId, Stamp>,
        reading: Reading,
        cx: &mut Context<Self>,
    ) {
        self.holding.failed = None;
        self.holding.sizes.read(stamps, reading.tables);
        self.holding.reading = Some(reading);
        self.holding.loaded = match &self.load {
            Load::Open { table, .. } => {
                let now = seiza::marks::now();
                // The table's own page: a remote file's filtered view pages
                // apart (`table::paging_for`).
                let (stats, rows, page) = table.update(cx, |table, _| {
                    (table.stats(now), table.rows(), table.paging().page_rows)
                });
                Some((
                    (stats.loaded_pages as u64 * page).min(rows),
                    stats.cache_bytes as u64,
                ))
            }
            _ => None,
        };
        cx.notify();
    }

    /// Task `id`'s admission at its turn (`crate::peak`): DuckDB read, after
    /// a checkpoint (a table dropped while nothing built gives its memory
    /// back at one), that reading taken for the views' sizes, and whether
    /// what's held plus its `estimate` fits under the peak's line: if not,
    /// why, in Tycho's words. Nothing else stops a build that doesn't fit, so
    /// one whose reading fails isn't let through either. What runs beside it is waited for first, a
    /// few readings apart, but Share's estimates: a chain of reads that can
    /// outlast every one of them, so they give way. Once admitted, its
    /// memory is read every [`POLL`] while it runs. A task stopped meanwhile
    /// (one whose future is detached as it stops: "Show all rows") reads
    /// nothing more: the next build may be running.
    pub(super) async fn admit(
        this: WeakEntity<Self>,
        engine: seiza_duckdb::Engine,
        id: TaskId,
        estimate: u64,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        let running = |this: &WeakEntity<Self>, cx: &mut AsyncApp| {
            this.update(cx, |this, _| this.running_task(id))
                .unwrap_or(false)
        };
        for tries in 0.. {
            if !running(&this, cx) {
                return Ok(());
            }
            Self::settle_views(&this, &engine, id, cx).await?;
            let (_, answer) = engine.query(crate::holds::READ_SQL);
            let Some(reading) = answer.await.ok().as_ref().and_then(reading_of) else {
                // A task stopped meanwhile is refused nothing.
                if !running(&this, cx) {
                    return Ok(());
                }
                return Err(crate::peak::unread(estimate));
            };
            let read = this.update(cx, |this, cx| {
                if !this.running_task(id) {
                    return None;
                }
                let stamps = this.built_stamps(cx);
                let holding = stamps.values().any(|stamp| !stamp.is_empty());
                this.took_reading(stamps, reading, cx);
                Some((this.read_ahead, holding))
            });
            let Some((read_ahead, holding)) = read.ok().flatten() else {
                return Ok(());
            };
            // DuckDB-Wasm's read-ahead, which it doesn't count, once the
            // worker has registered a remote file.
            let held = crate::peak::held(reading.counted, read_ahead);
            match crate::peak::refusal_under(crate::peak::line(), held, estimate, holding) {
                None => {
                    let _ = this.update(cx, |this, cx| {
                        if this.stores(id) {
                            this.let_into_views();
                        }
                        this.poll_build(engine, id, reading, cx);
                    });
                    return Ok(());
                }
                Some(why) => {
                    let gave_way = tries < SETTLE_TRIES
                        && this
                            .update(cx, |this, _| this.estimates_give_way(id))
                            .unwrap_or(false);
                    let under_way = reading.under_way() >= UNDER_WAY;
                    if tries == SETTLE_TRIES || !(gave_way || under_way) {
                        return Err(why);
                    }
                    cx.background_executor().timer(POLL).await;
                }
            }
        }
        unreachable!("the loop returns")
    }

    /// The checkpoint before task `id`'s reading. One that finds the views'
    /// database ended (a dropped table's memory was the last there was) says
    /// so, and waits while it is put back: the task's own build goes with
    /// its view's rows, built again as they are, and an export goes on.
    /// Refused where the views have no database to store its table in.
    async fn settle_views(
        this: &WeakEntity<Self>,
        engine: &seiza_duckdb::Engine,
        id: TaskId,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        for _ in 0..PUT_BACK_TRIES {
            while this
                .update(cx, |this, _| this.putting_back())
                .unwrap_or(false)
            {
                cx.background_executor().timer(PUT_BACK_POLL).await;
            }
            // Gone with its view's rows, or its view or its file closed.
            let Ok(Some((base, keeps, stores))) = this.update(cx, |this, _| {
                this.running_task(id)
                    .then(|| (this.views_base(), this.keeps_views(), this.stores(id)))
            }) else {
                return Ok(());
            };
            if !keeps {
                return if stores {
                    Err(crate::recovery::words::UNKEPT.to_owned())
                } else {
                    Ok(())
                };
            }
            let database = crate::table::VIEW_DATABASE;
            let Some(why) = crate::view_rows::checkpoint(engine, database, false).await else {
                return Ok(());
            };
            let _ = this.update(cx, |this, cx| this.views_ended(base, None, &why, cx));
        }
        // Ended each time, and none heard of it: nothing is stored there.
        let stores = this.update(cx, |this, _| this.stores(id)).unwrap_or(false);
        if stores {
            Err(crate::recovery::words::UNKEPT.to_owned())
        } else {
            Ok(())
        }
    }

    /// Whether task `id` stores a table in the views' database.
    fn stores(&self, id: TaskId) -> bool {
        self.tasks.get(id).is_some_and(|task| task.kind.stores())
    }

    /// Whether task `id` is the one running.
    fn running_task(&self, id: TaskId) -> bool {
        self.works
            .running
            .as_ref()
            .is_some_and(|running| running.id == id)
    }

    /// Reads DuckDB's memory every [`POLL`] while task `id` runs, for what
    /// it has taken so far beyond `start`, and what of it the tab's memory
    /// holds, spilled; nothing for a task no longer running.
    fn poll_build(
        &mut self,
        engine: seiza_duckdb::Engine,
        id: TaskId,
        start: Reading,
        cx: &mut Context<Self>,
    ) {
        self.holding.so_far = None;
        if !self.running_task(id) {
            return;
        }
        // One that keeps nothing (the totals', an export) has no "so far" to
        // say, and may spill as any other.
        let stores = self.stores(id);
        self.holding.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if !this
                    .update(cx, |this, _| this.running_task(id))
                    .unwrap_or(false)
                {
                    return;
                }
                let (_, answer) = engine.query(crate::holds::READ_SQL);
                let Some(reading) = answer.await.ok().as_ref().and_then(reading_of) else {
                    continue;
                };
                let _ = this.update(cx, |this, cx| {
                    if this.running_task(id) {
                        let more = |now: u64, then: u64| now.saturating_sub(then);
                        this.holding.so_far =
                            stores.then(|| (id, more(reading.counted, start.counted)));
                        this.tasks
                            .set_spilled(id, more(reading.spilled, start.spilled));
                        cx.notify();
                    }
                });
            }
        }));
    }

    /// What the running build has taken so far, if it's view `view`'s.
    fn so_far(&self, view: ViewId) -> Option<u64> {
        let running = self.works.running.as_ref()?;
        let task = self.tasks.get(running.id)?;
        let (id, bytes) = self.holding.so_far?;
        (task.id == id && task.view == view && !task.stopping).then_some(bytes)
    }

    /// Publishes what each view has built and whether its sort's copy is
    /// still building to `globalThis.__tychoBuilt` while measuring (a
    /// parked view's too, which no other probe shows), read-only, for the
    /// checks (`perf/sorts.ts`).
    pub(super) fn publish_built(&mut self, cx: &App) {
        if !crate::targets::measuring() {
            return;
        }
        let stamps = self.built_stamps(cx);
        let views: Vec<serde_json::Value> = stamps
            .iter()
            .map(|(id, stamp)| {
                let rows = self.view_parts(*id).map(|(table, view)| {
                    let delegate = table.read(cx).delegate();
                    let rows = delegate.view();
                    (
                        delegate.sorting(),
                        view.view().sort.map(|sort| sort.column),
                        // Each view's own: two reading one copy name it.
                        rows.built()
                            .copy
                            .map(str::to_owned)
                            .or_else(|| delegate.held_copies(true).into_iter().next()),
                        // The copy a job waits on, or the one it reads.
                        delegate.building_copy().or_else(|| {
                            rows.copy_table()
                                .filter(|_| rows.sorting())
                                .map(str::to_owned)
                        }),
                    )
                });
                // What it holds beside what its table reads: the index of
                // rows asked with a sort, while a job is out for them (with
                // none out, landed while it's parked or waiting to be shown
                // for its copy, the index is `finished`), and every copy
                // built and held that isn't the one said as its own (a
                // parked view's table reads the copy before it until it's
                // shown).
                let out = self
                    .machine(*id)
                    .is_some_and(|machine| machine.job().is_some());
                let own = rows.as_ref().and_then(|(_, _, copy, _)| copy.clone());
                let waiting: Vec<String> = self
                    .view_parts(*id)
                    .map(|(table, _)| {
                        let delegate = table.read(cx).delegate();
                        let mut held = if out {
                            delegate.held_indexes()
                        } else {
                            Vec::new()
                        };
                        held.extend(
                            delegate
                                .held_copies(true)
                                .into_iter()
                                .filter(|copy| Some(copy) != own.as_ref()),
                        );
                        held
                    })
                    .unwrap_or_default();
                serde_json::json!({
                    "id": id,
                    "index": stamp.index,
                    "waiting": waiting,
                    // Built while it was parked: held until it's shown.
                    "finished": stamp.finished.as_ref().filter(|_| !out),
                    "copy": rows.as_ref().and_then(|(_, _, copy, _)| copy.clone()),
                    "building": rows.as_ref().and_then(|(.., building)| building.clone()),
                    "groups": stamp.groups,
                    "sorting": rows.as_ref().is_some_and(|(sorting, ..)| *sorting),
                    "sort": rows.and_then(|(_, sort, ..)| sort),
                })
            })
            .collect();
        let json = serde_json::json!({ "views": views }).to_string();
        if self.holding.published.as_deref() == Some(json.as_str()) {
            return;
        }
        let value = js_sys::JSON::parse(&json).unwrap_or(wasm_bindgen::JsValue::NULL);
        crate::view::freeze(&value);
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &wasm_bindgen::JsValue::from_str("__tychoBuilt"),
            &value,
        );
        self.holding.published = Some(json);
    }

    /// Writes what the frame carries of it (from the render, after
    /// [`Workbench::sync_holds`]): shared, and replaced only when it
    /// differs, since the table renders the workbench every frame of a
    /// scroll.
    pub(super) fn write_holds(&mut self, cx: &App) {
        let Load::Open { views, csv, .. } = &self.load else {
            if *self.holding.written != HoldsFacts::default() {
                self.holding.written = Rc::default();
            }
            return;
        };
        let stamps = self.built_stamps(cx);
        // Each view's tables another may read: its sort's copy (built or
        // building) and its grouping's table, each said on the first view
        // in the list reading it (`holds::Shares`).
        struct Reads {
            id: ViewId,
            name: String,
            /// The copy the table reads (built, or building on the table).
            copy: Option<String>,
            /// A copy building off the table, which the view reads once
            /// it's in: views asking one sort share it meanwhile.
            building: Option<String>,
            groups: Option<String>,
        }
        let reads: Vec<Reads> = views
            .list()
            .iter()
            .map(|view| Reads {
                id: view.id,
                name: view.name.text(),
                copy: self.view_parts(view.id).and_then(|(table, _)| {
                    let rows = table.read(cx).delegate().view();
                    let held = rows.sorting() || rows.built().copy.is_some();
                    rows.copy_table().filter(|_| held).map(str::to_owned)
                }),
                building: self
                    .view_parts(view.id)
                    .and_then(|(table, _)| table.read(cx).delegate().building_copy()),
                groups: view
                    .payload
                    .stored
                    .as_ref()
                    .map(|stored| stored.name.clone()),
            })
            .collect();
        // Who else reads `table` (by `pick`), if `id` is the first; else
        // the first, whose it is.
        let shared =
            |id: ViewId, table: Option<&String>, pick: fn(&Reads) -> [Option<&String>; 2]| {
                let readers: Vec<&Reads> = match table {
                    Some(table) => reads
                        .iter()
                        .filter(|other| pick(other).contains(&Some(table)))
                        .collect(),
                    None => Vec::new(),
                };
                match readers.split_first() {
                    Some((first, others)) if first.id == id => (
                        others.iter().map(|other| other.name.clone()).collect(),
                        None,
                    ),
                    Some((first, _)) => (Vec::new(), Some(first.name.clone())),
                    None => (Vec::new(), None),
                }
            };
        let shares = |id: ViewId| {
            let Some(me) = reads.iter().find(|view| view.id == id) else {
                return crate::holds::Shares::default();
            };
            // Said of the copy the view holds (stamped and sized as its
            // own: `built_stamps`) if it has one, else of the one building
            // off the table; a view reads either.
            let (copy_with, copy_of) =
                shared(id, me.copy.as_ref().or(me.building.as_ref()), |view| {
                    [view.copy.as_ref(), view.building.as_ref()]
                });
            let (groups_with, groups_of) =
                shared(id, me.groups.as_ref(), |view| [view.groups.as_ref(), None]);
            crate::holds::Shares {
                copy_with,
                groups_with,
                copy_of,
                groups_of,
            }
        };
        let built: Vec<BuiltView> = views
            .list()
            .iter()
            .filter_map(|view| {
                let stamp = stamps.get(&view.id)?;
                let tasks = self.tasks.list().iter().filter(|task| task.view == view.id);
                let grouping = tasks.clone().any(|task| {
                    matches!(
                        task.kind,
                        crate::task::Kind::Group | crate::task::Kind::Duplicates
                    )
                });
                let filtering = tasks.clone().any(|task| {
                    matches!(
                        task.kind,
                        crate::task::Kind::AllRows | crate::task::Kind::Filter
                    )
                }) || matches!(
                    view.payload.machine.building_stage(),
                    crate::rows::Stage::Index | crate::rows::Stage::RowsCopy
                ) && view.payload.machine.job().is_some();
                // A copy another view holds is said there.
                let reads_copy = shares(view.id).copy_of.is_some();
                let (rows, sorting) = self
                    .view_parts(view.id)
                    .map(|(table, _)| {
                        let table = table.read(cx);
                        (Some(table.rows()), table.delegate().sorting())
                    })
                    .unwrap_or((None, false));
                Some(BuiltView {
                    id: view.id,
                    name: view.name.text(),
                    kind: view.kind,
                    // A parked view's index, built, is held as its own.
                    index: stamp.index.is_some() || stamp.finished.is_some(),
                    copy: stamp.copy.is_some(),
                    groups: stamp.groups.is_some(),
                    sorting: sorting && !reads_copy,
                    filtering,
                    grouping,
                    rows,
                    size: self.holding.sizes.of(view.id),
                    so_far: self.so_far(view.id),
                    shares: shares(view.id),
                })
            })
            .collect();
        let mut facts = crate::holds::facts(
            self.holding.reading,
            crate::peak::line(),
            self.read_ahead,
            &built,
            csv.as_ref().map(|load| match load.reading {
                super::LoadReading::Csv { .. } => crate::holds::Copied::Csv,
                super::LoadReading::Lines { .. } => crate::holds::Copied::Lines,
                super::LoadReading::Sheet { .. } => crate::holds::Copied::Sheet,
            }),
            self.holding.loaded,
        );
        // A view not rebuilt since DuckDB stopped holds nothing yet: what it
        // keeps to build again (the Frame page's "When DuckDB runs out"
        // 12).
        for view in &mut facts.built {
            view.pivot = self
                .view_parts(view.id)
                .is_some_and(|(_, controller)| controller.is_pivot());
            if !self.not_rebuilt(view.id) {
                continue;
            }
            let kept = self.views_kept(view.id);
            view.what = crate::recovery::words::not_rebuilt(kept.as_deref());
            view.size = None;
        }
        // What a restart keeps is said only of a file it reads again as it
        // was; one not yet read whole is opened afresh.
        if self.views().is_some() && !matches!(self.file_now(), crate::recovery::File::Reading) {
            facts.freeing_restart = Some(crate::recovery::words::FREEING_RESTART);
        }
        if *self.holding.written != facts {
            self.holding.written = Rc::new(facts);
        }
    }
}
