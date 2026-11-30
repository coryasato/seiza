//! What DuckDB holds, read for the views list's foot and the Engine tab
//! (`crate::holds`): the workbench's side. A reading is one query
//! (`holds::READ_SQL`), sent when what the views have built differs from
//! the last reading's and nothing is building (a query sent during a build
//! waits behind it, and would count a build no view shows yet), or when
//! the page asks (the Engine tab opening); never on a timer.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::*;

use super::{IngestState, Load, Workbench};
use crate::holds::{BuiltView, HoldsFacts, Reading, Sizes, Stamp};
use crate::views::ViewId;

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
    /// `globalThis.__tychoBuilt` as last published, while measuring.
    published: Option<String>,
}

impl Workbench {
    /// What each view has built in DuckDB, by its tables' names. A
    /// grouping's table is the first view's that reads it.
    fn built_stamps(&self, cx: &App) -> BTreeMap<ViewId, Stamp> {
        let Some(views) = self.views() else {
            return BTreeMap::new();
        };
        let mut groups = Vec::new();
        views
            .list()
            .iter()
            .map(|view| {
                let mut stamp = Stamp::default();
                if let Some((table, _)) = self.view_parts(view.id) {
                    let built = table.read(cx).delegate().view().built();
                    stamp.index = built.index.map(str::to_owned);
                    stamp.copy = built.copy.map(str::to_owned);
                }
                if let Some(stored) = &view.payload.stored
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
        self.filtering.is_some()
            || !self.tasks.list().is_empty()
            || table.read(cx).delegate().view().sorting()
            || csv
                .as_ref()
                .is_some_and(|load| load.state == IngestState::Loading)
            || views.list().iter().any(|view| {
                view.payload.parked.as_ref().is_some_and(|parked| {
                    parked.filtering.is_some() || parked.table.read(cx).delegate().view().sorting()
                })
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
        if self.holding.out.is_some() || self.building(cx) {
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
        let open = self.file_open;
        self.holding.out = Some(cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |this, cx| {
                this.holding.out = None;
                // Another file since: its own reading follows.
                if this.file_open != open {
                    return;
                }
                let bytes = |column: usize| {
                    use seiza_duckdb::arrow::Value;
                    match result.as_ref().ok()?.value(0, column)? {
                        Value::Int(n) => u64::try_from(n).ok(),
                        Value::UInt(n) => Some(n),
                        _ => None,
                    }
                };
                let (Some(counted), Some(tables), Some(cache)) = (bytes(0), bytes(1), bytes(2))
                else {
                    this.holding.failed = Some(stamps);
                    return;
                };
                this.holding.failed = None;
                this.holding.sizes.read(stamps, tables);
                this.holding.reading = Some(Reading {
                    counted,
                    tables,
                    cache,
                });
                this.holding.loaded = match &this.load {
                    Load::Open { table, .. } => {
                        let now = seiza::marks::now();
                        let (stats, rows) =
                            table.update(cx, |table, _| (table.stats(now), table.rows()));
                        let page = crate::table::page_rows();
                        Some((
                            (stats.loaded_pages as u64 * page).min(rows),
                            stats.cache_bytes as u64,
                        ))
                    }
                    _ => None,
                };
                cx.notify();
            });
        }));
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
                // A sort that failed parked is gone, its controller's
                // following when it's shown.
                let refused = self
                    .views()
                    .and_then(|views| views.get(*id))
                    .and_then(|slot| slot.payload.parked.as_ref())
                    .is_some_and(|parked| parked.sort_cleared.is_some());
                let rows = self.view_parts(*id).map(|(table, view)| {
                    (
                        table.read(cx).delegate().view().sorting(),
                        view.view()
                            .sort
                            .filter(|_| !refused)
                            .map(|sort| sort.column),
                    )
                });
                serde_json::json!({
                    "id": id,
                    "index": stamp.index,
                    "copy": stamp.copy,
                    "groups": stamp.groups,
                    "sorting": rows.as_ref().is_some_and(|(sorting, _)| *sorting),
                    "sort": rows.and_then(|(_, sort)| sort),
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
                }) || if views.current() == view.id {
                    self.filtering.is_some()
                } else {
                    view.payload
                        .parked
                        .as_ref()
                        .is_some_and(|parked| parked.filtering.is_some())
                };
                let (rows, sorting) = self
                    .view_parts(view.id)
                    .map(|(table, _)| {
                        let table = table.read(cx);
                        (Some(table.rows()), table.delegate().view().sorting())
                    })
                    .unwrap_or((None, false));
                Some(BuiltView {
                    id: view.id,
                    name: view.name.text(),
                    kind: view.kind,
                    index: stamp.index.is_some(),
                    copy: stamp.copy.is_some(),
                    groups: stamp.groups.is_some(),
                    sorting,
                    filtering,
                    grouping,
                    rows,
                    size: self.holding.sizes.of(view.id),
                })
            })
            .collect();
        let facts = crate::holds::facts(
            self.holding.reading,
            crate::csv::MEMORY_BUDGET,
            &built,
            csv.is_some(),
            self.holding.loaded,
        );
        if *self.holding.written != facts {
            self.holding.written = Rc::new(facts);
        }
    }
}
