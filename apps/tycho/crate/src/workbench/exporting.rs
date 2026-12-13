//! The workbench's exports (`crate::export`; `docs/DECISIONS.md`, "Scope",
//! 2026-12-09): the view in front written as a file, as a task of the
//! queue (`crate::task::Kind::Export`), and saved by the page
//! (`web/src/frame/export.ts`), which alone touches the browser's storage,
//! its locks, the save dialog, and the download.
//!
//! - **The press** (`export csv`, `export parquet`, and Share's items, one
//!   path): where the browser has a save dialog it opens at once, before
//!   anything is written, and a cancel writes and logs nothing. Then the
//!   log's entry, and the task, which waits its turn behind its view's
//!   build and any other task, an export of the same view included.
//! - **At its turn** it's admitted by its peak (`peak::Build::Export`),
//!   writes the view's rows as they stand then (`export::copy_sql` over
//!   `ViewRows::whole_sql`) in the engine's background lane, so the rows
//!   stay in use: to a file of the browser's storage the page made and
//!   DuckDB holds registered (its bytes read through the page's own handle
//!   as it grows, the bar), or, in a window with no storage, to DuckDB's
//!   own file system, read out whole after (the ring). Then the save: the
//!   copy to the place picked and the stored copy removed, or the download
//!   and the copy kept for "Save again" until the next export, the file's
//!   close, or the next start.
//! - **Stop, a failure, a refusal, or DuckDB stopping** ends it with
//!   nothing left: the name DuckDB held dropped, the stored file removed,
//!   the entry saying so. One running holds its turn until DuckDB answers
//!   its cancel.
//! - **The estimates** of the shown view (each item's line, the bar's
//!   preview, the room) are read whenever what they'd write changed: a CSV's
//!   from its first rows' text, a Parquet file's from the source's footer,
//!   never more than a page of rows; and the storage's room from the page.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use super::tasks::Work;
use super::{Load, Workbench};
use crate::command::plan::ExportFacts;
use crate::export::{self, Copy, Estimate, Format, Said, Saved, Storage, Target};
use crate::log::{Origin, Reply};
use crate::task::{Kind, Progress, TaskId};
use crate::views::ViewId;

/// How often a write's bytes are read through the page's handle.
const PROGRESS_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// What the workbench keeps of exports.
#[derive(Default)]
pub(super) struct Exports {
    /// The storage as the page last read it: none before it's read;
    /// `Storage::None` in a window that gives none.
    storage: Option<Storage>,
    /// The shown view's estimates, and what they were read for.
    estimated: Option<(Key, Estimates)>,
    /// What the shown view's estimates were last looked at for
    /// ([`Gate`]): a render with nothing new reads nothing.
    gate: Option<Gate>,
    /// The estimates' read out, for the key it reads.
    estimating: Option<(Key, Task<()>)>,
    /// The stored copy kept for "Save again".
    kept: Option<Kept>,
    /// Counts the files built in DuckDB's memory, which name them.
    built: u32,
    /// The facts the menu and the bar read, written again as they change.
    view: RefCell<Rc<ExportView>>,
    /// What the live region says, a new number each time.
    news: Option<(u32, String)>,
    said: u32,
    /// The question asked before a step that would stop an export (an
    /// `undo` that closes its view, a file dropped on the page), held
    /// until it's answered.
    held: Option<Held>,
    /// What the notice said of the exports DuckDB's last stop failed,
    /// said again with the recovery's notice, which replaces it.
    stopped: Option<String>,
}

/// What would stop an export, held for its question's answer.
pub(super) enum Held {
    /// `undo` of the step that opened exporting view `view`.
    Undo { view: ViewId },
    /// A file dropped on the page.
    Open {
        file: web_sys::File,
        at: f64,
        more: u32,
        from: Origin,
    },
    /// A file from a URL, on the page in its remote state.
    OpenUrl {
        address: crate::remote::Address,
        from: Origin,
        at: f64,
    },
}

/// What a change of the shown view's estimates is looked for by, cheaply:
/// the view, its log's and queue's revisions, and its rows.
#[derive(Debug, Clone, PartialEq)]
struct Gate {
    view: ViewId,
    log: u64,
    tasks: u64,
    rows: u64,
    file: u64,
    /// Whether the shown table holds a page: a remote file's estimate
    /// waits for one ([`Workbench::estimate`]).
    held: bool,
}

/// What the estimates are of: the view, the relation of its rows, the
/// columns written, and its rows.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    view: ViewId,
    whole: String,
    columns: Vec<(String, String)>,
    rows: u64,
}

/// Where a CSV's estimate takes its sample from.
enum Sampled {
    /// Measured from the rows the table holds (a remote file).
    Held(export::Sample),
    /// Read by a query of the view's first rows.
    Read(seiza_duckdb::view::RangeRows),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Estimates {
    csv: Option<Estimate>,
    parquet: Option<Estimate>,
}

/// A downloaded export's stored copy.
struct Kept {
    /// Its name in the storage (the page's).
    stored: String,
    /// The name it's saved under.
    save_as: String,
    mark: bool,
    /// Its log entry, and what the entry says.
    entry: u32,
    said: Said,
}

/// What a waiting export will do at its turn.
pub(super) struct Exporting {
    pub(super) view: ViewId,
    pub(super) entry: u32,
    format: Format,
    /// The file's name.
    name: String,
    /// The place picked in the save dialog; none to download.
    picked: Option<web_sys::FileSystemFileHandle>,
    /// None: in DuckDB's memory (a window with no storage).
    storage: bool,
    estimate: Option<Estimate>,
}

/// What's held while an export runs, for its cleanup however it ends,
/// the engine's stop included (its future is then dropped).
pub(super) struct Written {
    pub(super) entry: u32,
    /// The file's name, for the notice if it fails.
    pub(super) name: String,
    /// The stored file's name, the page's, once it's made.
    stored: RefCell<Option<String>>,
}

impl Exporting {
    /// The file's name.
    pub(super) fn name(&self) -> &str {
        &self.name
    }
}

impl Written {
    /// The engine stopped under it: its stored file goes (DuckDB's name
    /// went with the worker).
    pub(super) fn forget(&self) {
        if let Some(stored) = self.stored.take() {
            page::remove(&stored);
        }
        page::writing(false);
    }
}

/// How an export ended.
enum Ended {
    Saved {
        to: Saved,
        bytes: u64,
        kept: Option<String>,
    },
    Stopped,
    Failed(String),
}

/// The menu's and the bar's facts of the shown view (`web/src/frame/
/// state.ts`, `ExportView`).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportView {
    /// Share's items; none with no file open.
    pub csv: Option<export::Item>,
    pub parquet: Option<export::Item>,
    /// Why nothing can be saved now (DuckDB restarting).
    pub refused: Option<String>,
    /// The views an export is being written of: closing one asks first.
    pub writing: Vec<ViewId>,
    /// The question held for its answer (`App.export_stop_answer`).
    pub asking: Option<String>,
    /// What the live region says once, a new number each time.
    pub news: Option<(u32, String)>,
}

/// The question before a step that would stop an export.
pub(super) const STOP_IT: &str = "An export is being written. Stop it?";

/// Why an export bound for the browser's storage found none at its turn.
const NO_STORAGE: &str = "the browser's storage isn't available in this window";

/// The bar's answer to a save dialog canceled: no entry is logged.
const CANCELED: &str = "Canceled: nothing was saved.";

impl Workbench {
    /// `export csv` or `export parquet`, checked (`Plan::export`), command
    /// `ask`'s: the storage read if it isn't yet (which says the route),
    /// the save dialog first where there is one, then the entry and the
    /// task, and the bar's answer once it's queued.
    #[expect(clippy::too_many_arguments, reason = "an export's every part")]
    pub(super) fn export(
        &mut self,
        format: Format,
        line: String,
        words: String,
        origin: Origin,
        at: f64,
        ask: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return;
        };
        let name = self.export_name(view, format, cx);
        let known = self.exports.storage;
        // The last export's end goes as the next is pressed.
        self.notice
            .take_if(|notice| notice.about == super::About::Export);
        // The file pressed on: another opened during the awaits below has
        // a view of the same id (All rows is always 0), and its rows aren't
        // this name's.
        let file = self.file_open;
        cx.spawn(async move |this, cx| {
            let storage = match known {
                Some(storage) => storage,
                None => page::room().await.unwrap_or(Storage::None),
            };
            let stored = storage != Storage::None;
            // The dialog opens on the press, before anything is written
            // (`docs/DECISIONS.md`, "Scope", 2026-12-09, "The save"); one
            // the browser won't open (no press it still counts) is the
            // download's way instead.
            let picked = if stored && page::pickable() {
                match page::pick(&name, format).await {
                    page::Picked::File(file) => Some(file),
                    page::Picked::Refused => None,
                    // A cancel writes nothing and logs nothing.
                    page::Picked::Canceled => {
                        let _ = this.update(cx, |this, cx| {
                            this.say_for(ask, "answer", CANCELED.into(), false, cx);
                        });
                        return;
                    }
                }
            } else {
                None
            };
            // A sort asked of the view and still held before it's queued:
            // the export waits until it is, so it queues behind that copy,
            // whose rows it writes.
            let held = this
                .update(cx, |this, _| this.sort_held(view))
                .unwrap_or(false);
            if held {
                cx.background_executor()
                    .timer(super::SORT_HOLD + std::time::Duration::from_millis(150))
                    .await;
            }
            let _ = this.update(cx, |this, cx| {
                if this.file_open != file || !matches!(this.load, Load::Open { .. }) {
                    return;
                }
                this.exports.storage.get_or_insert(storage);
                let estimate = this.estimate_of(view, format);
                if this.queue_export(
                    view,
                    format,
                    name,
                    picked,
                    stored,
                    estimate,
                    (line, words.clone(), origin, at),
                    cx,
                ) {
                    this.say_for(ask, "answer", words, false, cx);
                }
            });
        })
        .detach();
    }

    /// Whether view `view` has a sort asked and held before it's queued
    /// (`Workbench::queue_sort`'s hold): its rows wait for a copy no task
    /// is building yet.
    fn sort_held(&self, view: ViewId) -> bool {
        self.machine(view)
            .is_some_and(crate::rows::Machine::sort_waits)
            && !self
                .tasks
                .list()
                .iter()
                .any(|task| task.view == view && task.kind == Kind::Sort)
    }

    #[expect(clippy::too_many_arguments, reason = "an export's every part")]
    fn queue_export(
        &mut self,
        view: ViewId,
        format: Format,
        name: String,
        picked: Option<web_sys::FileSystemFileHandle>,
        storage: bool,
        estimate: Option<Estimate>,
        (line, words, origin, at): (String, String, Origin, f64),
        cx: &mut Context<Self>,
    ) -> bool {
        // The view may have closed while the dialog was open.
        let Some((table, controller)) = self.view_parts(view) else {
            return false;
        };
        let rows = table.read(cx).rows();
        let build = self.export_build(view, format, controller, cx);
        let said = match self.tasks.running() {
            Some(_) => Said::Waiting { name: name.clone() },
            None => Said::Writing {
                name: name.clone(),
                done: storage.then_some(0),
                estimate,
            },
        };
        let entry = self
            .log
            .note(Some(line), words, Reply::Answer(said.words()), origin, at);
        let waiting = Said::Waiting { name: name.clone() };
        self.queue_task(
            Kind::Export,
            view,
            export::task_label(&name),
            export::task_noun(&name),
            Some(rows),
            build,
            Work::Export(Exporting {
                view,
                entry,
                format,
                name,
                picked,
                storage,
                estimate,
            }),
            cx,
        );
        // A remote file's export past the line waits for the press, and
        // one behind it in its view waits too.
        let asks = self
            .tasks
            .list()
            .iter()
            .any(|task| task.kind == Kind::Export && task.view == view && task.asks.is_some());
        if asks {
            self.log.settle(entry, Reply::Answer(waiting.words()));
        }
        cx.notify();
        true
    }

    /// An export's peak (`peak::Build::Export`): a Parquet file's row
    /// group as wide as the columns it writes.
    fn export_build(
        &self,
        view: ViewId,
        format: Format,
        controller: &crate::view::Controller,
        cx: &App,
    ) -> crate::peak::Build {
        use seiza_duckdb::view::RowSource as _;

        let (bytes, rows) = self.view_parts(view).map_or((0, 0), |(table, _)| {
            let query = table.read(cx).delegate().view().query();
            (query.bytes_per_row(), query.rows())
        });
        let parquet_row = (format == Format::Parquet)
            .then(|| crate::peak::row_bytes(&controller.sql_columns(), bytes));
        // "Show all rows"' condition holds every row it reads once more,
        // each its whole row.
        let condition = matches!(controller.of(), Some(crate::view::Of::AllRows { .. }))
            .then_some(crate::peak::Condition { rows });
        let row_bytes = crate::peak::row_bytes(controller.columns(), bytes);
        crate::peak::Build::Export {
            parquet_row,
            row_bytes,
            condition,
        }
    }

    /// The file `format` saves of view `view`: the file's stem and the
    /// view's name.
    fn export_name(&self, view: ViewId, format: Format, cx: &App) -> String {
        let _ = cx;
        let file = match &self.load {
            Load::Open { view: shown, .. } => shown.source().name.clone(),
            _ => String::new(),
        };
        let named = self
            .views()
            .and_then(|views| views.get(view))
            .map(|view| view.name.text())
            .unwrap_or_default();
        export::file_name(&file, &named, format)
    }

    /// View `view`'s estimate for `format`, where it's been read.
    fn estimate_of(&self, view: ViewId, format: Format) -> Option<Estimate> {
        let (key, estimates) = self.exports.estimated.as_ref()?;
        if key.view != view {
            return None;
        }
        match format {
            Format::Csv => estimates.csv,
            Format::Parquet => estimates.parquet,
        }
    }

    /// Starts export `id`'s work at its turn: what cancels it, and its
    /// future.
    pub(super) fn run_export(
        &mut self,
        id: TaskId,
        work: Exporting,
        request: Rc<Cell<Option<seiza_duckdb::RequestId>>>,
        cx: &mut Context<Self>,
    ) -> (Rc<Written>, Task<()>) {
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let estimate = self.tasks.get(id).map_or(0, |task| task.estimate);
        let written = Rc::new(Written {
            entry: work.entry,
            name: work.name.clone(),
            stored: RefCell::new(None),
        });
        let held = written.clone();
        let file = self.file_open;
        let Exporting {
            view,
            entry,
            format,
            name,
            picked,
            storage,
            estimate: size,
        } = work;
        let writing = Said::Writing {
            name: name.clone(),
            done: storage.then_some(0),
            estimate: size,
        };
        // Said once, as it starts.
        self.say_export(writing.news());
        self.export_said(id, entry, writing);
        page::writing(true);
        let task = cx.spawn(async move |this, cx| {
            let ended = async {
                let still = |this: &WeakEntity<Workbench>, cx: &mut AsyncApp| {
                    this.update(cx, |this, _| {
                        this.tasks.get(id).is_some_and(|task| !task.stopping)
                    })
                    .unwrap_or(false)
                };
                Workbench::admit(this.clone(), engine.clone(), id, estimate, cx)
                    .await
                    .map_err(Ended::Failed)?;
                if !still(&this, cx) {
                    return Err(Ended::Stopped);
                }
                // The view's rows as they stand now, and the room judged
                // again on the storage as it is.
                let read = this
                    .update(cx, |this, cx| this.export_rows(view, cx))
                    .map_err(|_| Ended::Stopped)?;
                let (whole, columns) = read.map_err(Ended::Failed)?;
                let room = page::room().await.unwrap_or(Storage::None);
                if storage && room == Storage::None {
                    return Err(Ended::Failed(NO_STORAGE.into()));
                }
                if let Some(why) = size.and_then(|size| export::room(size, room).refusal()) {
                    return Err(Ended::Failed(why));
                }
                crate::targets::gate("build");
                if storage {
                    // A kept copy goes first: the room counted it as free.
                    let _ = this.update(cx, |this, _| this.drop_kept());
                    let (stored, path) = page::make(format).await.map_err(Ended::Failed)?;
                    held.stored.replace(Some(stored.clone()));
                    let db = crate::engine::path(&format!("export-{stored}"));
                    if !still(&this, cx) {
                        return Err(Ended::Stopped);
                    }
                    engine
                        .register_writable(&db, &path)
                        .await
                        .map_err(|error| Ended::Failed(error.to_string()))?;
                    let watching = Workbench::watch_bytes(
                        this.clone(),
                        id,
                        entry,
                        stored.clone(),
                        name.clone(),
                        size,
                        cx,
                    );
                    let sql = export::copy_sql(&whole, &columns, format, &db, Target::Storage);
                    let written = if still(&this, cx) {
                        let (sent, answer) = engine.query_background(&sql);
                        request.set(Some(sent));
                        let answer = answer.await;
                        request.set(None);
                        answer.map(drop).map_err(Some)
                    } else {
                        Err(None)
                    };
                    drop(watching);
                    // However it ended, DuckDB lets go of the file.
                    let _ = engine.drop_file(&db).await;
                    match written {
                        Ok(()) => {}
                        Err(None) => return Err(Ended::Stopped),
                        Err(Some(seiza_duckdb::EngineError::Cancelled)) => {
                            return Err(Ended::Stopped);
                        }
                        Err(Some(error)) => return Err(Ended::Failed(error.to_string())),
                    }
                    // Stopped (or its view or file closed) as DuckDB
                    // answered: nothing is saved.
                    if !still(&this, cx) {
                        return Err(Ended::Stopped);
                    }
                    let bytes = page::save(&stored, picked.as_ref(), &name, format == Format::Csv)
                        .await
                        .map_err(Ended::Failed)?;
                    held.stored.replace(None);
                    Ok(match picked {
                        Some(picked) => Ended::Saved {
                            to: Saved::Picked(picked.name()),
                            bytes,
                            kept: None,
                        },
                        None => Ended::Saved {
                            to: Saved::Downloaded,
                            bytes,
                            kept: Some(stored),
                        },
                    })
                } else {
                    let built = this
                        .update(cx, |this, _| {
                            this.exports.built += 1;
                            this.exports.built
                        })
                        .map_err(|_| Ended::Stopped)?;
                    let db = crate::engine::path(&format!("export-m{built}.{}", format.as_str()));
                    let sql = export::copy_sql(&whole, &columns, format, &db, Target::Memory);
                    let (sent, answer) = engine.query_background(&sql);
                    request.set(Some(sent));
                    let answer = answer.await;
                    request.set(None);
                    let read = match answer {
                        Ok(_) if !still(&this, cx) => Err(None),
                        Ok(_) => engine.read_file(&db).await.map_err(Some),
                        Err(error) => Err(Some(error)),
                    };
                    let _ = engine.drop_file(&db).await;
                    let bytes = match read {
                        Ok(bytes) => bytes,
                        Err(Some(seiza_duckdb::EngineError::Cancelled)) | Err(None) => {
                            return Err(Ended::Stopped);
                        }
                        Err(Some(error)) => return Err(Ended::Failed(error.to_string())),
                    };
                    if !still(&this, cx) {
                        return Err(Ended::Stopped);
                    }
                    let saved = page::save_bytes(&bytes, &name, format == Format::Csv);
                    Ok(Ended::Saved {
                        to: Saved::Downloaded,
                        bytes: saved,
                        kept: None,
                    })
                }
            }
            .await;
            let ended = match ended {
                Ok(ended) | Err(ended) => ended,
            };
            // Nothing left behind: the stored file of a write that didn't
            // save goes.
            if let Some(stored) = held.stored.take() {
                page::remove(&stored);
            }
            let _ = this.update(cx, |this, cx| {
                this.export_ended(id, entry, name, format, file, ended, cx);
            });
        });
        (written, task)
    }

    /// The view's rows as one relation, and the columns written: what
    /// `export::copy_sql` writes. Why not, while its sort's copy is built.
    pub(super) fn export_rows(
        &self,
        view: ViewId,
        cx: &App,
    ) -> Result<(String, Vec<(String, String)>), String> {
        let (table, controller) = self
            .view_parts(view)
            .ok_or_else(|| "its view was closed".to_owned())?;
        let rows = table.read(cx).delegate();
        // A grouping's table not stored yet has no name to read.
        if rows.making() {
            return Err("the view's rows aren't made yet".to_owned());
        }
        let whole = rows
            .view()
            .whole_sql()
            .ok_or_else(|| "the view's rows aren't ready".to_owned())?;
        Ok((whole, export::columns(controller)))
    }

    /// Reads a running export's bytes through the page's handle every
    /// [`PROGRESS_EVERY`], into its task's bar and its entry, until the
    /// returned task is dropped.
    fn watch_bytes(
        this: WeakEntity<Self>,
        id: TaskId,
        entry: u32,
        stored: String,
        name: String,
        estimate: Option<Estimate>,
        cx: &mut AsyncApp,
    ) -> Task<()> {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(PROGRESS_EVERY).await;
                let done = page::size(&stored).await;
                let going = this
                    .update(cx, |this, cx| {
                        if this.tasks.get(id).is_none_or(|task| task.stopping) {
                            return false;
                        }
                        this.export_said(
                            id,
                            entry,
                            Said::Writing {
                                name: name.clone(),
                                done: Some(done),
                                estimate,
                            },
                        );
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !going {
                    return;
                }
            }
        })
    }

    /// Export `id`'s entry and task say `said`.
    fn export_said(&mut self, id: TaskId, entry: u32, said: Said) {
        if let Said::Writing {
            name,
            done,
            estimate,
        } = &said
        {
            let progress = done.zip(*estimate).map(|(done, estimate)| Progress {
                done,
                whole: estimate.bar(),
            });
            self.tasks
                .set_progress(id, progress, export::task_reads(name, *done, *estimate));
        }
        self.log.settle(entry, Reply::Answer(said.words()));
    }

    /// Export `id` ended: its entry says how, a downloaded file's copy is
    /// kept, and the next task starts.
    #[expect(clippy::too_many_arguments, reason = "an export's every part")]
    fn export_ended(
        &mut self,
        id: TaskId,
        entry: u32,
        name: String,
        format: Format,
        file: u64,
        ended: Ended,
        cx: &mut Context<Self>,
    ) {
        // One the engine's stop forgot has said so already, but one whose
        // file was saved before the stop was heard: its entry says so
        // after all, and its stored copy, which the forgetting no longer
        // held, goes.
        if !self.task_ended(id, cx) {
            if let Ended::Saved { to, bytes, kept } = ended {
                if let Some(stored) = kept {
                    page::remove(&stored);
                }
                let said = Said::Saved {
                    name: name.clone(),
                    to,
                    bytes,
                    copy: Copy::None,
                };
                self.log.settle(entry, Reply::Answer(said.words()));
                self.say_export(said.news());
                if self.is_open(file) {
                    self.notice_export(&name, &said);
                }
                cx.notify();
            }
            return;
        }
        if !self.exports_running() {
            page::writing(false);
        }
        let ended = match ended {
            Ended::Failed(_) if self.engine_went_down(cx) => Ended::Failed("DuckDB stopped".into()),
            ended => ended,
        };
        // A copy kept for a file closed since goes with it.
        let ended = match ended {
            Ended::Saved {
                to,
                bytes,
                kept: Some(stored),
            } if file != self.file_open || !matches!(self.load, Load::Open { .. }) => {
                page::remove(&stored);
                Ended::Saved {
                    to,
                    bytes,
                    kept: None,
                }
            }
            ended => ended,
        };
        let said = match ended {
            Ended::Saved { to, bytes, kept } => {
                let copy = if kept.is_some() {
                    Copy::Kept
                } else {
                    Copy::None
                };
                let said = Said::Saved {
                    name: name.clone(),
                    to,
                    bytes,
                    copy,
                };
                if let Some(stored) = kept {
                    // One copy is kept at a time.
                    self.drop_kept();
                    self.exports.kept = Some(Kept {
                        stored,
                        save_as: name.clone(),
                        mark: format == Format::Csv,
                        entry,
                        said: said.clone(),
                    });
                    self.log.keep(Some(entry));
                }
                said
            }
            Ended::Stopped => Said::Stopped,
            Ended::Failed(why) => Said::Failed(why),
        };
        let error = matches!(said, Said::Failed(_));
        self.log.settle(
            entry,
            if error {
                Reply::Error(said.words())
            } else {
                Reply::Answer(said.words())
            },
        );
        self.say_export(said.news());
        // Said over the file it was written from, not another opened since.
        if self.is_open(file) {
            self.notice_export(&name, &said);
        }
        // The room is read again: the file took some, a kept copy holds it.
        self.read_room(cx);
        cx.notify();
    }

    /// Whether an export is running.
    fn exports_running(&self) -> bool {
        self.tasks
            .list()
            .iter()
            .any(|task| task.kind == Kind::Export && task.started.is_some())
    }

    /// A waiting export dropped (its Stop, its view or the file closed):
    /// its entry says it stopped.
    pub(super) fn export_dropped(&mut self, work: &Exporting) {
        self.log
            .settle(work.entry, Reply::Answer(Said::Stopped.words()));
        self.say_export(Said::Stopped.news());
    }

    /// DuckDB stopped under export `entry`, waiting or running: it fails.
    /// The notice is the caller's, one for them all
    /// ([`Workbench::exports_stopped`]).
    pub(super) fn export_forgotten(&mut self, entry: u32) {
        let said = Said::Failed("DuckDB stopped".into());
        self.log.settle(entry, Reply::Error(said.words()));
        self.say_export(said.news());
        if !self.exports_running() {
            page::writing(false);
        }
    }

    /// Whether `file` is still the file open.
    fn is_open(&self, file: u64) -> bool {
        file == self.file_open && matches!(self.load, Load::Open { .. })
    }

    /// An export's end in the notice, with the log closed or open: a save
    /// plain, a failure in the error's tone, a Stop nothing.
    fn notice_export(&mut self, name: &str, said: &Said) {
        if let Some(text) = said.notice(name) {
            self.notice_export_text(text, matches!(said, Said::Failed(_)));
        }
    }

    /// The exports DuckDB's stop failed (`names`, the running one first),
    /// one notice for them all, said again with the recovery's notice
    /// ([`Workbench::exports_stopped_words`]).
    pub(super) fn exports_stopped(&mut self, names: &[String]) {
        self.exports.stopped = Said::stopped_notice(names);
        if let Some(text) = self.exports.stopped.clone() {
            self.notice_export_text(text, true);
        }
    }

    /// What the notice said of the exports DuckDB's last stop failed,
    /// once: the recovery's notice says it after its own words.
    pub(super) fn exports_stopped_words(&mut self) -> Option<String> {
        self.exports.stopped.take()
    }

    /// Sets an export's end as the notice, unless the notice shown is one
    /// it mustn't replace: a "Stop it" question about another export still
    /// running, or one with a way on (its button: "Read the whole file",
    /// "What it holds") or the recovery's (the accent's tone).
    fn notice_export_text(&mut self, text: String, error: bool) {
        let keeps = self
            .notice
            .as_ref()
            .is_some_and(|notice| match notice.about {
                super::About::StopExport => self.exporting(),
                super::About::Export => false,
                _ => {
                    let shown = notice.view();
                    shown.button.is_some() || shown.tone == "accent"
                }
            });
        if !keeps {
            self.notice = Some(super::Notice::new(text.into(), error, super::About::Export));
        }
    }

    fn say_export(&mut self, news: Option<String>) {
        if let Some(news) = news {
            self.exports.said += 1;
            self.exports.news = Some((self.exports.said, news));
        }
    }

    /// The kept copy, removed (the next export, the file's close): its
    /// entry loses "Save again" and says the copy is no longer kept.
    pub(super) fn drop_kept(&mut self) {
        if let Some(kept) = self.exports.kept.take() {
            page::remove(&kept.stored);
            let said = match kept.said {
                Said::Saved {
                    name, to, bytes, ..
                } => Said::Saved {
                    name,
                    to,
                    bytes,
                    copy: Copy::Gone,
                },
                said => said,
            };
            self.log.settle(kept.entry, Reply::Answer(said.words()));
            self.log.keep(None);
        }
    }

    /// The log's "Save again" on entry `entry`: its kept copy downloaded
    /// once more.
    pub(crate) fn export_save_again(&mut self, entry: u32) {
        if let Some(kept) = &self.exports.kept
            && kept.entry == entry
        {
            page::save_again(&kept.stored, &kept.save_as, kept.mark);
        }
    }

    /// Reads the storage's room from the page, then the facts again.
    pub(crate) fn read_room(&mut self, cx: &mut Context<Self>) {
        let room = page::room();
        cx.spawn(async move |this, cx| {
            let room = room.await;
            let _ = this.update(cx, |this, cx| {
                this.exports.storage = Some(room.unwrap_or(Storage::None));
                cx.notify();
            });
        })
        .detach();
    }

    /// The shown view's estimates read again when what they'd write
    /// changed: looked for cheaply each render ([`Gate`]), then by the
    /// relation and columns themselves ([`Key`]).
    pub(super) fn sync_export(&mut self, cx: &mut Context<Self>) {
        // The question goes with its notice, and once no export is left,
        // its notice with it.
        if !self.exporting() {
            self.notice
                .take_if(|notice| notice.about == super::About::StopExport);
        }
        if self.exports.held.is_some()
            && (!self.exporting()
                || self
                    .notice
                    .as_ref()
                    .is_none_or(|notice| notice.about != super::About::StopExport))
        {
            self.exports.held = None;
        }
        let Load::Open { table, .. } = &self.load else {
            if self.exports.gate.take().is_some() {
                self.exports.estimated = None;
                self.exports.estimating = None;
            }
            return;
        };
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return;
        };
        let rows = table.read(cx).rows();
        let gate = Gate {
            view,
            log: self.log.view().revision,
            tasks: self.tasks.revision(),
            rows,
            file: self.file_open,
            held: table.read(cx).delegate().holds_rows(),
        };
        if self.exports.gate.as_ref() == Some(&gate) {
            return;
        }
        self.exports.gate = Some(gate);
        if self.exports.storage.is_none() {
            self.read_room(cx);
        }
        // Estimates of rows no longer the view's are never said: they're
        // read again, unknown meanwhile.
        let Ok((whole, columns)) = self.export_rows(view, cx) else {
            self.exports.estimated = None;
            return;
        };
        let key = Key {
            view,
            whole,
            columns,
            rows,
        };
        if self
            .exports
            .estimated
            .as_ref()
            .is_some_and(|(estimated, _)| *estimated != key)
        {
            self.exports.estimated = None;
        }
        let current = self.exports.estimated.as_ref().map(|(key, _)| key);
        let asked = self.exports.estimating.as_ref().map(|(key, _)| key);
        if current == Some(&key) || asked == Some(&key) {
            return;
        }
        self.estimate(key, cx);
    }

    /// Reads `key`'s estimates: the CSV's from its first rows' text, the
    /// Parquet file's from the source's footer where its rows are the
    /// file's own Parquet rows; none for Parquet otherwise (judged on the
    /// CSV's). On a remote file the CSV's is the text of the rows the
    /// table already holds, measured here with no query, since a read of
    /// a filter's first rows fetches every row group between them
    /// (`docs/DECISIONS.md`, "Scope", 2026-12-11); until it holds some,
    /// nothing is read, and the gate's `held` asks again.
    fn estimate(&mut self, key: Key, cx: &mut Context<Self>) {
        use seiza_duckdb::view::RangeRows;

        let Some((table, controller)) = self.view_parts(key.view) else {
            return;
        };
        let held = table.read(cx).delegate();
        let rows = held.view();
        let remote =
            matches!(rows.query(), crate::table::Source::Parquet(parquet) if parquet.remote);
        let first = if remote {
            let pages = held.held(export::SAMPLE_ROWS as usize);
            if pages.is_empty() {
                return;
            }
            let shown = export::shown(controller);
            let sample = export::Sample::of_rows(
                pages.iter().map(|(page, places)| (&**page, places.clone())),
                &shown,
            );
            Sampled::Held(sample)
        } else {
            match rows.range_rows(0..export::SAMPLE_ROWS) {
                Some(first) => Sampled::Read(first),
                None => return,
            }
        };
        // The footer's read, under the open's grant: what reads it held
        // until it's sent.
        let footer = match (rows.query(), controller.of()) {
            (crate::table::Source::Parquet(parquet), None) => Some((
                {
                    let read = self.door(crate::consent::Door::Footer);
                    (export::footer_sql(parquet.name(&read)), read)
                },
                parquet.rows,
                controller
                    .sql_columns()
                    .iter()
                    .map(|column| column.name.clone())
                    .collect::<Vec<_>>(),
            )),
            _ => None,
        };
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let asked = key.clone();
        let task = cx.spawn(async move |this, cx| {
            let ask = |sql: String| engine.query_background(&sql).1;
            let header = export::header_bytes(&asked.columns);
            let sample = match first {
                Sampled::Held(sample) => Some(sample),
                Sampled::Read(first) => {
                    let relation = match first {
                        RangeRows::Ready(sql) => Some(sql),
                        RangeRows::Filtered(filtered) => ask(filtered.slice_sql().to_owned())
                            .await
                            .ok()
                            .map(|bounds| filtered.rows_sql(&bounds)),
                    };
                    match relation {
                        Some(relation) => ask(export::csv_sample_sql(&relation, &asked.columns))
                            .await
                            .ok()
                            .and_then(|read| export::Sample::read(&read).ok()),
                        None => None,
                    }
                }
            };
            let csv = sample.map(|sample| sample.csv_bytes(header, asked.rows));
            let parquet = match (footer, csv) {
                (Some(((sql, _granted), source_rows, names)), _) => ask(sql)
                    .await
                    .ok()
                    .and_then(|read| export::Footer::read(&read).ok())
                    .map(|footer| {
                        let kept: Vec<&str> =
                            asked.columns.iter().map(|(sql, _)| sql.as_str()).collect();
                        let names: Vec<&str> = names.iter().map(String::as_str).collect();
                        Estimate::Bytes(footer.parquet_bytes(
                            &kept,
                            &names,
                            asked.rows,
                            source_rows,
                        ))
                    }),
                (None, Some(csv)) => Some(Estimate::Unknown { csv }),
                (None, None) => None,
            };
            let room = page::room().await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .exports
                    .estimating
                    .as_ref()
                    .is_some_and(|(key, _)| *key == asked)
                {
                    this.exports.estimating = None;
                }
                this.exports.storage = Some(room.unwrap_or(Storage::None));
                this.exports.estimated = Some((
                    asked,
                    Estimates {
                        csv: csv.map(Estimate::Bytes),
                        parquet,
                    },
                ));
                cx.notify();
            });
        });
        self.exports.estimating = Some((key, task));
    }

    /// What `export` is checked against and says, of the shown view.
    pub(super) fn export_facts(&self, cx: &App) -> ExportFacts {
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return ExportFacts::default();
        };
        let estimates = self
            .exports
            .estimated
            .as_ref()
            .filter(|(key, _)| key.view == view)
            .map(|(_, estimates)| *estimates)
            .unwrap_or_default();
        ExportFacts {
            view: self
                .views()
                .and_then(|views| views.get(view))
                .map(|view| view.name.text())
                .unwrap_or_default(),
            rows: self
                .view_parts(view)
                .map(|(table, _)| table.read(cx).rows()),
            csv: estimates.csv,
            parquet: estimates.parquet,
            storage: self.exports.storage,
            refused: self.export_refused(cx),
        }
    }

    /// Why nothing can be saved now: DuckDB restarting.
    fn export_refused(&self, cx: &App) -> Option<String> {
        use crate::recovery::State;

        let down = cx.global::<seiza_duckdb::Engine>().is_down()
            || !matches!(
                self.recovering.state(),
                State::Running | State::Rereading(_)
            );
        down.then(|| "DuckDB is starting again: export once it's back.".to_owned())
    }

    /// The menu's facts, written again only when they changed.
    pub(super) fn export_view(&self, cx: &App) -> Rc<ExportView> {
        let view = if matches!(self.load, Load::Open { .. }) {
            let facts = self.export_facts(cx);
            let shown = self.views().map(crate::views::Views::current);
            let shape = shown
                .and_then(|view| self.view_parts(view))
                .map(|(_, view)| export::Shape {
                    shown: export::columns(view).len(),
                    total: view.columns().len(),
                    sorted: view.sort().is_some(),
                })
                .unwrap_or_default();
            let estimate_of = |format: Format| match format {
                Format::Csv => facts.csv,
                Format::Parquet => facts.parquet,
            };
            let room_of = |format: Format| {
                facts
                    .storage
                    .zip(estimate_of(format))
                    .map(|(storage, estimate)| export::room(estimate, storage))
            };
            let item = |format: Format| {
                let name = match shown {
                    Some(view) => self.export_name(view, format, cx),
                    None => String::new(),
                };
                // The other format, a way around a refusal where it fits.
                let other = match format {
                    Format::Csv => Format::Parquet,
                    Format::Parquet => Format::Csv,
                };
                let switch = (room_of(other) == Some(export::Room::Fits))
                    .then(|| estimate_of(other).map(|estimate| (other, estimate)))
                    .flatten();
                export::item(
                    name,
                    format,
                    facts.rows,
                    estimate_of(format),
                    room_of(format),
                    shape,
                    switch,
                )
            };
            ExportView {
                csv: Some(item(Format::Csv)),
                parquet: Some(item(Format::Parquet)),
                refused: facts.refused,
                writing: self
                    .tasks
                    .list()
                    .iter()
                    .filter(|task| task.kind == Kind::Export && !task.stopping)
                    .map(|task| task.view)
                    .collect(),
                asking: self.exports.held.as_ref().map(|_| STOP_IT.to_owned()),
                news: self.exports.news.clone(),
            }
        } else {
            ExportView {
                news: self.exports.news.clone(),
                ..Default::default()
            }
        };
        let mut written = self.exports.view.borrow_mut();
        if **written != view {
            *written = Rc::new(view);
        }
        written.clone()
    }

    /// Whether an export is being written of view `view`.
    pub(super) fn exports_of(&self, view: ViewId) -> bool {
        self.tasks
            .list()
            .iter()
            .any(|task| task.kind == Kind::Export && task.view == view && !task.stopping)
    }

    /// Whether any export is being written or waits.
    pub(super) fn exporting(&self) -> bool {
        self.tasks
            .list()
            .iter()
            .any(|task| task.kind == Kind::Export && !task.stopping)
    }

    /// The question held for an export, dropped: its file closed.
    pub(super) fn forget_export_question(&mut self) {
        self.exports.held = None;
    }

    /// Holds `held` until the question is answered, asked in the notice.
    pub(super) fn hold_for_export(&mut self, held: Held, cx: &mut Context<Self>) {
        self.exports.held = Some(held);
        self.notice = Some(super::Notice::new(
            STOP_IT.into(),
            false,
            super::About::StopExport,
        ));
        cx.notify();
    }

    /// The question's answer (`App.export_stop_answer`): stopped and the
    /// held step taken, or the step dropped.
    pub(crate) fn export_stop_answer(
        &mut self,
        stop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(held) = self.exports.held.take() else {
            return;
        };
        self.notice
            .take_if(|notice| notice.about == super::About::StopExport);
        if stop {
            match held {
                // Its view's exports stop; the step is taken only if it's
                // still `undo`'s in the view shown.
                Held::Undo { view } => {
                    self.stop_exports_of(Some(view), cx);
                    let undoes = matches!(
                        self.log.undo(),
                        Some(crate::log::Undo::Close { view: closes, .. }) if closes == view
                    );
                    if undoes {
                        self.undo(window, cx);
                    }
                }
                Held::Open {
                    file,
                    at,
                    more,
                    from,
                } => {
                    self.stop_exports_of(None, cx);
                    self.file_chosen(file, at, more, from, window, cx);
                }
                Held::OpenUrl { address, from, at } => {
                    self.stop_exports_of(None, cx);
                    self.open_address(address, from, at, false, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Stops every export of view `view`, or every export.
    pub(super) fn stop_exports_of(&mut self, view: Option<ViewId>, cx: &mut Context<Self>) {
        let ids: Vec<TaskId> = self
            .tasks
            .list()
            .iter()
            .filter(|task| task.kind == Kind::Export && view.is_none_or(|view| task.view == view))
            .map(|task| task.id)
            .collect();
        for id in ids {
            self.stop_export(id, cx);
        }
    }

    /// Export `id`'s Stop: canceled in DuckDB if it runs, holding its turn
    /// until DuckDB answers; dropped if it waits.
    pub(super) fn stop_export(&mut self, id: TaskId, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(id).cloned() else {
            return;
        };
        self.drop_work(id, cx);
        if task.started.is_some() {
            self.tasks.stop(id);
        } else {
            self.tasks.remove(id);
        }
        self.start_tasks(cx);
        self.publish_views();
        cx.notify();
    }
}

/// The page's half (`web/src/frame/export.ts`), through the frame's sink.
mod page {
    use super::*;

    fn sink<R>(call: impl FnOnce(&crate::frame::Frame) -> R) -> Option<R> {
        crate::frame::with_sink(call)
    }

    async fn settle(promise: Option<js_sys::Promise>) -> Result<JsValue, String> {
        let promise = promise.ok_or_else(|| "the page isn't ready".to_owned())?;
        JsFuture::from(promise).await.map_err(|error| {
            error
                .dyn_ref::<js_sys::Error>()
                .map(|error| String::from(error.message()))
                .or_else(|| error.as_string())
                .unwrap_or_else(|| "the browser refused it".into())
        })
    }

    /// The storage's room; none where the browser gives none.
    pub(super) fn room() -> impl std::future::Future<Output = Option<Storage>> + 'static {
        let promise = sink(|frame| frame.export_room());
        async move {
            let room = settle(promise).await.ok()?;
            if room.is_null() || room.is_undefined() {
                return None;
            }
            let read = |key: &str| {
                js_sys::Reflect::get(&room, &JsValue::from_str(key))
                    .ok()
                    .and_then(|value| value.as_f64())
                    .unwrap_or(0.0) as u64
            };
            Some(Storage::Room {
                free: read("free"),
                kept: read("kept"),
            })
        }
    }

    pub(super) fn pickable() -> bool {
        sink(|frame| frame.export_pickable()).unwrap_or(false)
    }

    /// What the save dialog answered.
    pub(super) enum Picked {
        File(web_sys::FileSystemFileHandle),
        Canceled,
        /// The browser wouldn't open it: the download's way instead.
        Refused,
    }

    /// The save dialog.
    pub(super) fn pick(
        name: &str,
        format: Format,
    ) -> impl std::future::Future<Output = Picked> + 'static {
        let promise = sink(|frame| frame.export_pick(name, format.as_str()));
        async move {
            match settle(promise).await {
                Ok(picked) if picked.is_null() => Picked::Canceled,
                Ok(picked) => picked.dyn_into().map_or(Picked::Refused, Picked::File),
                Err(_) => Picked::Refused,
            }
        }
    }

    /// A new file in the storage, under this tab's lock: its name, and its
    /// path from the storage's root, which DuckDB's worker opens it by.
    pub(super) async fn make(format: Format) -> Result<(String, String), String> {
        let made = settle(sink(|frame| frame.export_make(format.as_str()))).await?;
        let get = |key: &str| js_sys::Reflect::get(&made, &JsValue::from_str(key)).ok();
        let name = get("name")
            .and_then(|name| name.as_string())
            .ok_or("no name")?;
        let path = get("path")
            .and_then(|path| path.as_string())
            .ok_or("no path")?;
        Ok((name, path))
    }

    pub(super) async fn size(stored: &str) -> u64 {
        settle(sink(|frame| frame.export_size(stored)))
            .await
            .ok()
            .and_then(|size| size.as_f64())
            .unwrap_or(0.0) as u64
    }

    pub(super) async fn save(
        stored: &str,
        picked: Option<&web_sys::FileSystemFileHandle>,
        save_as: &str,
        mark: bool,
    ) -> Result<u64, String> {
        let picked = picked.map_or(JsValue::NULL, |picked| picked.into());
        let saved = settle(sink(|frame| {
            frame.export_save(stored, &picked, save_as, mark)
        }))
        .await?;
        Ok(saved.as_f64().unwrap_or(0.0) as u64)
    }

    pub(super) fn save_bytes(bytes: &js_sys::Uint8Array, save_as: &str, mark: bool) -> u64 {
        sink(|frame| frame.export_save_bytes(bytes, save_as, mark)).unwrap_or(0.0) as u64
    }

    pub(super) fn save_again(stored: &str, save_as: &str, mark: bool) {
        sink(|frame| drop(frame.export_save_again(stored, save_as, mark)));
    }

    /// Removes stored file `stored` and lets its lock go; nothing waits
    /// for it.
    pub(super) fn remove(stored: &str) {
        sink(|frame| drop(frame.export_remove(stored)));
    }

    pub(super) fn writing(on: bool) {
        sink(|frame| frame.export_writing(on));
    }
}
