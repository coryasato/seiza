//! The workbench's exports (`crate::export`; `docs/DECISIONS.md`, "Scope",
//! 2026-12-09 and 2026-12-13): the view in front written as a file, as a
//! task of the queue (`crate::task::Kind::Export`), and saved by the page
//! (`web/src/frame/export.ts`), which alone touches the browser's storage,
//! its locks, the save dialog, and the download.
//!
//! **Every export's life is its machine's** (`crate::export::machine`):
//! this module sends it what happened, one event at a time, and carries
//! out what it answers, in order, answering each step it starts with its
//! event ([`Workbench::export_event`], [`Workbench::carry_exports`]). It
//! decides nothing of an export: what it keeps is what the machine can't
//! hold (the place picked, the command it answers, its task, the rows it
//! writes, DuckDB's request in flight, the stored files' names on the
//! page, the bytes read out of DuckDB's memory).
//!
//! - **An XLSX file is no `COPY`** (`crate::export::xlsx`): what writes it is
//!   fetched at its turn, opens the stored file in a worker of its own, and is
//!   handed the rows of one query, batch by batch, by DuckDB's worker.
//! - **The press** (`export csv`, `xlsx`, `parquet`, or `jsonl`, and Share's items, one
//!   path): the storage read if it isn't yet (the route), then the machine
//!   pressed: the save dialog where the browser has one, then its entry
//!   and its task, which waits its turn behind its view's build and any
//!   other task, an export of the same view included.
//! - **The queue tells it:** its turn (`start_tasks`), a Stop of its task
//!   (`drop_work`), its view closed (`stop_view_tasks`), the file closed or
//!   a correction (`stop_tasks`), DuckDB stopped (`forget_tasks`); its end
//!   of turn and its leaving the queue are its effects.
//! - **The estimates** of the shown view (each item's line, the bar's
//!   preview, the room) are read whenever what they'd write changed, kept
//!   only for the key they were read for (`machine::Estimating`): a CSV's
//!   from its first rows' text, a JSONL file's from their lines, an XLSX
//!   file's from a workbook of them where what writes one is in, a Parquet
//!   file's from the source's footer,
//!   never more than a page of rows; and the storage's room from the page.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use gpui_kit::*;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use super::{Load, Workbench};
use crate::command::plan::ExportFacts;
use crate::export::machine::{
    self, Admission, Answer, Effect, Effects, Estimates, Estimating, Event, ExportId, Failure,
    Machine, Name, Pick, Press, Sample, Save, Stage, Stored,
};
use crate::export::texts::Texts;
use crate::export::xlsx;
use crate::export::{self, Dated, Estimate, ExportView, Format, Said, Storage, Target};
use crate::log::{Origin, Reply};
use crate::task::{Kind, Progress, TaskId};
use crate::view_rows::Unreadable;
use crate::views::ViewId;

/// How often a write's bytes are read through the page's handle.
const PROGRESS_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// Why an export's size couldn't be measured: no rows to sample.
const UNREAD: &str = "its first rows couldn't be read";

/// What the workbench keeps of exports.
#[derive(Default)]
pub(super) struct Exports {
    /// The storage as the page last read it: none before it's read;
    /// `Storage::None` in a window that gives none.
    storage: Option<Storage>,
    /// Every export's machine, by its id, and what spans them: the copy
    /// kept for "Save again", the page's `writing`.
    machines: machine::Exports,
    /// What only the workbench holds of each export not ended.
    runs: BTreeMap<ExportId, Run>,
    /// Each stored file named by a machine, by its number: the page's
    /// name for it once made.
    files: BTreeMap<Stored, File>,
    /// Effects being carried: an event sent while effects are carried out
    /// carries its own first, and the outermost call ends the turn.
    depth: u32,
    /// An export's turn ended while effects were carried: the next task
    /// starts once they're all carried out.
    turn_ended: bool,
    /// The shown view's estimates, by what they were read for.
    estimating: Estimating<Key>,
    /// The estimates' read under way.
    reading: Option<Task<()>>,
    /// The task the estimates gave way to: none is read while it's listed.
    gave_way_to: Option<TaskId>,
    /// What the shown view's estimates were last looked at for
    /// ([`Gate`]): a render with nothing new reads nothing.
    gate: Option<Gate>,
    /// The facts the menu and the bar read, written again as they change.
    view: RefCell<Rc<ExportView>>,
    /// What the live region says, a new number each time.
    news: Option<(u32, String)>,
    said: u32,
    /// The question asked before a step that would stop an export (an
    /// `undo` that closes its view, a file dropped on the page), held
    /// until it's answered.
    held: Option<Held>,
    /// The stopped read's notice a held correction cleared ("Read the
    /// whole file"), carried while a later step held in its place asks:
    /// given back when that one ends without its step taken.
    carried: Option<super::Notice>,
    /// What the notice said of the exports DuckDB's last stop failed,
    /// said again with the recovery's notice, which replaces it.
    stopped: Option<String>,
    /// The names this visit's downloads were given: no two have one.
    downloads: std::collections::BTreeSet<String>,
}

/// What only the workbench holds of an export.
struct Run {
    format: Format,
    /// The file it was pressed over.
    file: u64,
    /// The place picked in the save dialog.
    picked: Option<web_sys::FileSystemFileHandle>,
    /// The command it answers: its number, line, words, origin, and time.
    ask: u32,
    line: String,
    words: String,
    origin: Origin,
    at: f64,
    /// Its task, once queued.
    task: Option<TaskId>,
    /// Whether its ask counted a read of its view's first rows, as last
    /// reckoned: at its turn ([`Workbench::export_reads_first`]).
    counted: Cell<bool>,
    /// The view's rows as they stood at its turn: what it writes.
    rows: Option<Key>,
    /// What one of them holds, as it was admitted by or measured with its
    /// size at its turn.
    row: Option<crate::peak::Row>,
    /// Its sheet's XML, and what DuckDB hands over of a row, as its size was
    /// told: a workbook's alone.
    sheet: Option<u64>,
    handed: Option<crate::peak::Handed>,
    /// What writes it, a workbook's alone, from its file's open until
    /// DuckDB's part is over.
    writer: Option<Rc<xlsx::Writer>>,
    /// A Parquet file's row groups' rows, where its rows are too wide for
    /// DuckDB's own (`peak::Group::cut`): of the peak it's admitted by.
    row_group: Option<u64>,
    /// Whether those rows are read from the opened file as it's written,
    /// not from a table DuckDB holds: a write that fails is then held
    /// against the file's bytes ([`Workbench::export_failed`]).
    reads: bool,
    /// DuckDB's request in flight, for its cancel.
    request: Rc<Cell<Option<seiza_duckdb::RequestId>>>,
    /// Canceled by its Stop: a read of several queries sends no more.
    canceled: Rc<Cell<bool>>,
    /// The file read out of DuckDB's memory, for its save.
    bytes: Option<js_sys::Uint8Array>,
    /// Its bytes read as it copies, until it's dropped as the `COPY`
    /// answers: a read landing after the last would say fewer bytes.
    watching: Option<Task<()>>,
}

/// A stored file, as the page holds it.
enum File {
    /// The page is making it.
    Making,
    /// Given up before the page answered: removed as it lands.
    GivenUp,
    Made {
        /// Its name in the storage (the page's), and its path from the
        /// storage's root, which DuckDB's worker opens it by.
        name: String,
        path: String,
        /// The name it's saved under, and whether a CSV's mark goes first.
        save_as: String,
        mark: bool,
    },
}

/// The columns `view`'s export writes, each with its place in a page.
fn placed(view: &crate::view::Controller) -> Vec<(usize, export::Column)> {
    export::shown(view)
        .into_iter()
        .zip(export::columns(view))
        .collect()
}

/// Which stop the file's tasks take as they all go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Closing {
    /// The file closed: another opened, or closed by the visitor.
    File,
    /// A correction of how a CSV is read: the file stays.
    Correction,
}

/// What would stop an export, held for its question's answer.
pub(super) enum Held {
    /// `undo` of the step that opened exporting view `view`.
    Undo { view: ViewId },
    /// A file dropped on the page, or one from a URL on the page in its
    /// remote state: its open sent again whole (`crate::opening::Again`);
    /// another sheet of the workbook shown, as it was asked (`sheet`).
    Open {
        again: crate::opening::Again,
        file: Option<web_sys::File>,
        sheet: Option<Box<super::sheets::Asked>>,
    },
    /// A correction of how the CSV is read (`read`, `undo` of one, "Read
    /// the whole file"), which stops every task (`docs/DECISIONS.md`,
    /// "Scope", 2026-12-13, "A correction … asks \"Stop it?\" first").
    Read {
        asked: Box<super::recovering::ReadAsked>,
    },
}

/// The bar's answer to a correction the question's other answer dropped.
const NOT_READ: &str = "Not read again: the export goes on.";

/// The bar's answer to a correction whose question went unanswered: its
/// notice replaced, another step held in its place, or its file closed.
const NOT_READ_UNANSWERED: &str = "Not read again: its question went unanswered.";

/// The same of another sheet's.
const NOT_OPENED: &str = "Not opened: the export goes on.";
const NOT_OPENED_UNANSWERED: &str = "Not opened: its question went unanswered.";

/// Why a held step is dropped, unasked or answered "keep it".
#[derive(Clone, Copy, PartialEq, Eq)]
enum Dropped {
    /// The question's other answer: the export goes on.
    Kept,
    /// Every export it would stop ended first: the step goes ahead.
    Ended,
    /// Its notice replaced, or another step held in its place.
    Unanswered,
    /// Its file closed.
    FileClosed,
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
    /// waits for one ([`Workbench::estimate_reads`]).
    held: bool,
    /// Whether what writes an XLSX file is in: its size is told once it is.
    xlsx: bool,
}

/// What the estimates are of, and what an export writes: the view, the
/// relation of its rows, the columns written, and its rows; and, of a
/// remote file, whether the table holds rows to sample, so the CSV's
/// figure is read once it does; and whether an XLSX file's size can be told.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Key {
    view: ViewId,
    whole: String,
    columns: Vec<export::Column>,
    rows: u64,
    held: bool,
    xlsx: bool,
}

/// An export measuring its size at its turn.
struct Measuring {
    format: Format,
    /// Its ask counted a read of its view's first rows ([`Run::counted`]).
    counted: bool,
}

/// Where a CSV's and a JSONL file's estimates take their samples from.
enum Sampled {
    /// Measured from the rows the table holds (a remote file): the CSV's,
    /// and the JSONL file's where no value held was cut.
    Held(export::Sample, Option<export::Sample>),
    /// Read by a query of the view's first rows.
    Read(crate::view_rows::RangeRows),
    /// None: a remote file whose table holds no rows yet, for Share's
    /// menu, which reads none of its rows (an export measuring reads them
    /// under its own ask).
    None,
}

/// The estimates' reads, once started.
type Reads = Pin<Box<dyn Future<Output = Estimates>>>;

/// An export's measuring read: DuckDB's request in flight, and whether
/// its Stop canceled it.
type Sending = (Rc<Cell<Option<seiza_duckdb::RequestId>>>, Rc<Cell<bool>>);

/// The question before a step that would stop an export.
pub(super) const STOP_IT: &str = "An export is being written. Stop it?";

impl Workbench {
    /// `export csv`, `xlsx`, `parquet`, or `jsonl`, checked (`Plan::export`), command
    /// `ask`'s: the storage read if it isn't yet (which says the route),
    /// then the export pressed.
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
        let named = self.export_named(view);
        let run = Run {
            format,
            file: self.file_open(),
            picked: None,
            ask,
            line,
            words,
            origin,
            at,
            task: None,
            counted: Cell::new(false),
            rows: None,
            row: None,
            sheet: None,
            handed: None,
            writer: None,
            row_group: None,
            reads: false,
            request: Rc::new(Cell::new(None)),
            canceled: Rc::new(Cell::new(false)),
            bytes: None,
            watching: None,
        };
        if let Some(storage) = self.exports.storage {
            return self.press_export(view, named, storage, run, cx);
        }
        cx.spawn(async move |this, cx| {
            let storage = page::room().await.unwrap_or(Storage::None);
            let _ = this.update(cx, |this, cx| {
                let storage = *this.exports.storage.get_or_insert(storage);
                this.press_export(view, named, storage, run, cx);
            });
        })
        .detach();
    }

    /// The export pressed, its route known: the machine takes it from here.
    /// `named` is what its file's name is made of ([`Self::export_named`]).
    /// With no save dialog to open it downloads, its name with the press's
    /// time.
    fn press_export(
        &mut self,
        view: ViewId,
        named: (String, String),
        storage: Storage,
        mut run: Run,
        cx: &mut Context<Self>,
    ) {
        let stored = storage != Storage::None;
        let pickable = stored && page::pickable();
        let (file, named) = named;
        let name = if pickable {
            export::file_name(&file, &named, &Dated::No, run.format)
        } else {
            let names = &self.exports.downloads;
            let name = export::download_name(&file, &named, &page::stamp(), run.format, |name| {
                names.contains(name)
            });
            self.exports.downloads.insert(name.clone());
            // The words the bar said before the press, its name now known.
            run.words = export::words_named(&run.words, &file, &named, &name, run.format);
            name
        };
        let press = Press {
            view,
            name,
            format: run.format,
            storage: stored,
            pickable,
        };
        let (id, effects) = self.exports.machines.press(press);
        self.exports.runs.insert(id, run);
        self.carry_exports(effects, cx);
    }

    /// Export `id`'s event, and its effects carried out.
    pub(super) fn export_event(&mut self, id: ExportId, event: Event, cx: &mut Context<Self>) {
        let effects = self.exports.machines.handle(id, event);
        self.carry_exports(effects, cx);
    }

    /// The machine's effects, carried out in order. The outermost call
    /// then lets go of what ended exports held, marks their tasks
    /// stopping or past their Stop, and starts the next task if a turn
    /// ended.
    fn carry_exports(&mut self, effects: Effects, cx: &mut Context<Self>) {
        if effects.is_empty() {
            return;
        }
        self.exports.depth += 1;
        for (id, effect) in effects {
            self.export_effect(id, effect, cx);
        }
        self.exports.depth -= 1;
        if self.exports.depth > 0 {
            return;
        }
        let machines = &self.exports.machines;
        self.exports
            .runs
            .retain(|id, _| machines.get(*id).is_some());
        self.sync_export_tasks();
        if std::mem::take(&mut self.exports.turn_ended) {
            self.start_tasks(cx);
        }
        self.publish_views();
        cx.notify();
    }

    /// An export's task is listed as its machine stands: stopping while it
    /// lets go, with no Stop while it saves.
    fn sync_export_tasks(&mut self) {
        let marks: Vec<(TaskId, bool)> = self
            .exports
            .machines
            .list()
            .filter_map(|(id, machine)| {
                let task = self.exports.runs.get(&id)?.task?;
                match machine.stage() {
                    Stage::Stopping { .. } => Some((task, true)),
                    Stage::Saving => Some((task, false)),
                    _ => None,
                }
            })
            .collect();
        for (task, stopping) in marks {
            if stopping {
                self.tasks.stop(task);
            } else {
                self.tasks.past_stop(task);
            }
        }
    }

    /// One effect of export `id`'s.
    fn export_effect(&mut self, id: ExportId, effect: Effect, cx: &mut Context<Self>) {
        match effect {
            Effect::Pick => self.pick_export(id, cx),
            Effect::Queue => self.queue_export(id, cx),
            Effect::Admit => self.admit_export(id, cx),
            Effect::Load => {
                let loaded = xlsx::support();
                self.export_answer(id, loaded, |_, loaded, _| Event::Loaded(loaded), cx);
            }
            Effect::Measure => self.measure_export(id, cx),
            Effect::Reserve(estimate) => self.reserve_export(id, estimate, cx),
            Effect::Count => self.count_export(id, cx),
            Effect::Make(stored) => self.make_export(id, stored, cx),
            Effect::Register(stored) => {
                let Some((db, path)) = self.stored_db(stored) else {
                    let failed = Failure::Error("the stored file is gone".into());
                    return self.export_event(id, Event::Registered(Err(failed)), cx);
                };
                if self.writes_xlsx(id) {
                    return self.open_xlsx(id, path, cx);
                }
                let engine = cx.global::<seiza_duckdb::Engine>().clone();
                let registered = crate::sources::register_writable(&engine, &db, &path);
                self.export_answer(
                    id,
                    registered,
                    |this, answer, cx| {
                        Event::Registered(answer.map_err(|error| this.engine_failure(error, cx)))
                    },
                    cx,
                );
            }
            Effect::Copy(name) if self.writes_xlsx(id) => self.write_xlsx(id, name, cx),
            Effect::Copy(name) => self.copy_export(id, name, cx),
            Effect::Watch(stored) => self.watch_export(id, stored, cx),
            // Its bytes came with what it was written to.
            Effect::ReadOut(_) if self.writes_xlsx(id) => {
                self.export_event(id, Event::ReadOut(Ok(())), cx);
            }
            Effect::ReadOut(built) => {
                let Some(db) = self.duckdb_name(id, Name::Built(built)) else {
                    return;
                };
                let engine = cx.global::<seiza_duckdb::Engine>().clone();
                let read = engine.read_file(&db);
                self.export_answer(
                    id,
                    read,
                    move |this, answer, cx| match answer {
                        Ok(bytes) => {
                            if let Some(run) = this.exports.runs.get_mut(&id) {
                                run.bytes = Some(bytes);
                            }
                            Event::ReadOut(Ok(()))
                        }
                        Err(error) => Event::ReadOut(Err(this.engine_failure(error, cx))),
                    },
                    cx,
                );
            }
            Effect::Release(_) if self.writes_xlsx(id) => {
                if let Some(run) = self.exports.runs.get_mut(&id)
                    && let Some(writer) = run.writer.take()
                {
                    writer.end();
                }
                self.export_event(id, Event::Released(Ok(())), cx);
            }
            Effect::Release(name) => {
                let Some(db) = self.duckdb_name(id, name) else {
                    return self.export_event(id, Event::Released(Ok(())), cx);
                };
                let engine = cx.global::<seiza_duckdb::Engine>().clone();
                let released = engine.drop_file(&db);
                self.export_answer(
                    id,
                    released,
                    |this, answer, cx| {
                        Event::Released(answer.map_err(|error| this.engine_failure(error, cx)))
                    },
                    cx,
                );
            }
            Effect::Save(save) => self.save_export(id, save, cx),
            Effect::Cancel => {
                if let Some(run) = self.exports.runs.get(&id) {
                    run.canceled.set(true);
                    if let Some(request) = run.request.take() {
                        cx.global::<seiza_duckdb::Engine>().cancel(request);
                    }
                    // Its rows wait for it, and it for them.
                    if let Some(writer) = &run.writer {
                        writer.end();
                    }
                }
            }
            Effect::Remove(stored) => match self.exports.files.remove(&stored) {
                Some(File::Made { name, .. }) => page::remove(&name),
                Some(File::Making) => {
                    self.exports.files.insert(stored, File::GivenUp);
                }
                Some(File::GivenUp) | None => {}
            },
            Effect::Keep { entry, .. } => self.log.keep(Some(entry)),
            Effect::Unkeep => self.log.keep(None),
            Effect::Settle { entry, said } => self.settle_export(id, entry, said),
            Effect::News(news) => self.say_export(Some(news)),
            Effect::Notice { text, error } => self.notice_export_text(text, error),
            Effect::ClearNotice => {
                self.notice
                    .take_if(|notice| notice.about == super::About::Export);
            }
            Effect::StoppedNotice(text) => {
                self.exports.stopped = Some(text.clone());
                self.notice_export_text(text, true);
            }
            Effect::Writing(on) => {
                if let Err(why) = page::writing(on) {
                    self.export_event(id, Event::Threw(why), cx);
                }
            }
            Effect::EndTurn => {
                if let Some(task) = self.exports.runs.get(&id).and_then(|run| run.task) {
                    self.exports.turn_ended |= self.task_gone(task);
                }
            }
            Effect::Dequeue => {
                if let Some(task) = self.exports.runs.get(&id).and_then(|run| run.task) {
                    self.task_gone(task);
                }
            }
            Effect::ReadRoom => self.read_room(cx),
            Effect::Answer(answer) => {
                let Some(run) = self.exports.runs.get(&id) else {
                    return;
                };
                let ask = run.ask;
                let words = match answer {
                    Answer::Queued => run.words.clone(),
                    Answer::Said(words) => words,
                };
                self.say_for(ask, "answer", words, false, cx);
            }
        }
    }

    /// `answered`, awaited, then what `event` makes of its answer sent to
    /// export `id`.
    fn export_answer<T: 'static>(
        &mut self,
        id: ExportId,
        answered: impl Future<Output = T> + 'static,
        event: impl FnOnce(&mut Self, T, &mut Context<Self>) -> Event + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let answer = answered.await;
            let _ = this.update(cx, |this, cx| {
                let event = event(this, answer, cx);
                this.export_event(id, event, cx);
            });
        })
        .detach();
    }

    /// A failed answer of DuckDB's, asked first whether DuckDB went down
    /// (its stop heard if it wasn't yet): down, it's the stop's.
    fn engine_failure(
        &mut self,
        error: seiza_duckdb::EngineError,
        cx: &mut Context<Self>,
    ) -> Failure {
        if self.engine_went_down(cx) {
            Failure::Down
        } else if matches!(error, seiza_duckdb::EngineError::Cancelled) {
            Failure::Canceled
        } else {
            Failure::Error(error.to_string())
        }
    }

    /// The save dialog, answered.
    fn pick_export(&mut self, id: ExportId, cx: &mut Context<Self>) {
        let (Some(machine), Some(run)) =
            (self.exports.machines.get(id), self.exports.runs.get(&id))
        else {
            return;
        };
        let picking = page::pick(machine.name(), run.format);
        self.export_answer(
            id,
            picking,
            move |this, picked, _| {
                Event::Picked(match picked {
                    page::Picked::File(file) => {
                        let name = file.name();
                        if let Some(run) = this.exports.runs.get_mut(&id) {
                            run.picked = Some(file);
                        }
                        Pick::File(name)
                    }
                    // The browser wouldn't open it: the download's way.
                    page::Picked::Refused => Pick::Download,
                    page::Picked::Canceled => Pick::Canceled,
                })
            },
            cx,
        );
    }

    /// Its entry logged and its task queued, or why not: another file
    /// opened since its press, DuckDB starting again, its view closed, or
    /// its view's sort still held before it's queued, whose copy it writes.
    fn queue_export(&mut self, id: ExportId, cx: &mut Context<Self>) {
        let (Some(machine), Some(run)) =
            (self.exports.machines.get(id), self.exports.runs.get(&id))
        else {
            return;
        };
        let (view, name, file, format) = (
            machine.view(),
            machine.name().to_owned(),
            run.file,
            run.format,
        );
        // The file pressed on: another opened since has a view of the same
        // id (All rows is always 0), and its rows aren't this name's.
        let event = if !self.is_open(file) {
            Event::Unqueued(machine::Gone::FileChanged)
        } else if self.export_refused(cx).is_some() {
            Event::Unqueued(machine::Gone::Restarting)
        } else if self.view_parts(view).is_none() {
            Event::Unqueued(machine::Gone::ViewClosed)
        } else if self.sort_held(view, cx) {
            Event::SortHeld
        } else {
            let Some((table, controller)) = self.view_parts(view) else {
                return;
            };
            let rows = table.read(cx).rows();
            let build = self.export_build(view, format, controller, None, (None, None), cx);
            let waiting = Said::Waiting { name: name.clone() };
            let run = &self.exports.runs[&id];
            let entry = self.log.note(
                Some(run.line.clone()),
                run.words.clone(),
                Reply::Answer(waiting.words()),
                run.origin,
                run.at,
            );
            let task = self.enqueue_task(
                Kind::Export,
                view,
                export::task_label(&name),
                export::task_noun(&name),
                Some(rows),
                build,
                super::tasks::Work::Export(id),
                cx,
            );
            if let Some(run) = self.exports.runs.get_mut(&id) {
                run.task = Some(task);
            }
            Event::Queued {
                entry,
                waiting: self.tasks.running().is_some(),
            }
        };
        let queued = matches!(event, Event::Queued { .. });
        self.export_event(id, event, cx);
        if queued {
            self.start_tasks(cx);
        }
    }

    /// Whether view `view` has a sort asked and held before it's queued
    /// (`Workbench::queue_sort`'s hold): its rows wait for a copy no task
    /// is building yet. A copy views share is the first reader's task
    /// (`Workbench::sync_sort_tasks`), so a task of another view's building
    /// a copy this view reads counts too.
    fn sort_held(&self, view: ViewId, cx: &App) -> bool {
        self.machine(view)
            .is_some_and(crate::rows::Machine::sort_waits)
            && !self.tasks.list().iter().any(|task| {
                task.kind == Kind::Sort
                    && (task.view == view
                        || task.table.as_deref().is_some_and(|table| {
                            self.copy_readers(table, None, cx).contains(&view)
                        }))
            })
    }

    /// The exports waiting for their view's sort to be queued, told its
    /// hold ended where it has: at a hold's end, and as the workbench
    /// renders (a sort replaced or cleared).
    pub(super) fn sort_holds_ended(&mut self, cx: &mut Context<Self>) {
        let mut views: Vec<ViewId> = self
            .exports
            .machines
            .list()
            .filter(|(_, machine)| *machine.stage() == Stage::SortHeld)
            .map(|(_, machine)| machine.view())
            .collect();
        views.dedup();
        for view in views {
            if !self.sort_held(view, cx) {
                let effects = self.exports.machines.sort_settled(view);
                self.carry_exports(effects, cx);
            }
        }
    }

    /// Its admission at its turn: by its peak, then its rows as they stand
    /// now, its estimate where one is known for them, and the storage as
    /// it is.
    fn admit_export(&mut self, id: ExportId, cx: &mut Context<Self>) {
        let (Some(machine), Some(task)) = (
            self.exports.machines.get(id),
            self.exports.runs.get(&id).and_then(|run| run.task),
        ) else {
            return;
        };
        let view = machine.view();
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        cx.spawn(async move |this, cx| {
            // By what's known at its turn, not at its press.
            let estimate = this.update(cx, |this, cx| {
                let estimate = this.export_peak(id, None, cx);
                this.tasks.set_estimate(task, estimate);
                estimate
            });
            let Ok(mut estimate) = estimate else {
                return;
            };
            loop {
                let admitted =
                    Workbench::admit(this.clone(), engine.clone(), task, estimate, cx).await;
                let room = match admitted {
                    Ok(()) => page::room().await,
                    Err(_) => None,
                };
                let more = this.update(cx, |this, cx| {
                    // Its size learned meanwhile may need more. Asked in the
                    // step that takes that size: one known goes on to the
                    // write, with no peak asked after it.
                    let needs = this.export_peak(id, None, cx);
                    if admitted.is_ok() && needs > estimate {
                        this.tasks.set_estimate(task, needs);
                        return Some(needs);
                    }
                    let event = Event::Admitted(match admitted {
                        // DuckDB went down under it: its stop ends it.
                        Err(_) if this.engine_went_down(cx) => Err(Failure::Down),
                        Err(why) => Err(Failure::Error(why)),
                        Ok(()) => this.admission(id, view, room, cx),
                    });
                    this.export_event(id, event, cx);
                    None
                });
                match more {
                    Ok(Some(needs)) => estimate = needs,
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// Export `id`'s size is measured: admitted again where the peak it
    /// gives is over the one it was admitted by (a JSONL file's lines and a
    /// Parquet file's rows were taken as wide as the file's own until then).
    fn reserve_export(&mut self, id: ExportId, measured: Estimate, cx: &mut Context<Self>) {
        let Some(task) = self.exports.runs.get(&id).and_then(|run| run.task) else {
            return;
        };
        let had = self.tasks.get(task).map_or(0, |task| task.estimate);
        let estimate = self.export_peak(id, Some(measured), cx);
        if estimate <= had {
            return self.export_event(id, Event::Reserved(Ok(())), cx);
        }
        self.tasks.set_estimate(task, estimate);
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        cx.spawn(async move |this, cx| {
            let admitted = Workbench::admit(this.clone(), engine, task, estimate, cx).await;
            let _ = this.update(cx, |this, cx| {
                let event = Event::Reserved(match admitted {
                    Err(_) if this.engine_went_down(cx) => Err(Failure::Down),
                    admitted => admitted.map_err(Failure::Error),
                });
                this.export_event(id, event, cx);
            });
        })
        .detach();
    }

    /// Export `id`'s peak as its view stands, in bytes, its size `measured`
    /// where it measured one ([`Workbench::export_build`]). Its row groups
    /// are kept with it, so the file is written by the peak last asked.
    fn export_peak(&mut self, id: ExportId, measured: Option<Estimate>, cx: &App) -> u64 {
        let (Some(machine), Some(run)) =
            (self.exports.machines.get(id), self.exports.runs.get(&id))
        else {
            return 0;
        };
        let Some((_, controller)) = self.view_parts(machine.view()) else {
            return 0;
        };
        let (view, format, widths) = (machine.view(), run.format, (run.row, run.handed));
        let build = self.export_build(view, format, controller, measured, widths, cx);
        if let (crate::peak::Build::Export { parquet, .. }, Some(run)) =
            (build, self.exports.runs.get_mut(&id))
        {
            run.row_group = parquet.and_then(crate::peak::Group::cut);
        }
        build.estimate()
    }

    /// What export `id`'s admission found: the rows it writes, kept for
    /// its `COPY`, and its estimate for them where it's known.
    fn admission(
        &mut self,
        id: ExportId,
        view: ViewId,
        room: Option<Storage>,
        cx: &mut Context<Self>,
    ) -> Result<Admission, Failure> {
        let key = self.export_key(view, cx).map_err(Failure::Error)?;
        let storage = room.unwrap_or(Storage::None);
        self.exports.storage = Some(storage);
        // Over a remote file's own rows the count would fetch its columns
        // a second time; a sort's copy and a grouping's table are held.
        let reads = self.reads_file_rows(view, cx);
        let fetches = reads && self.reads_remote(view, cx);
        let run = self
            .exports
            .runs
            .get_mut(&id)
            .ok_or_else(|| Failure::Error("its view was closed".into()))?;
        let known = self.exports.estimating.known(&key);
        let estimate = known.and_then(|estimates| estimates.of(run.format));
        run.row = known.and_then(|estimates| estimates.row);
        run.sheet = known.and_then(|estimates| estimates.sheet);
        run.handed = known.and_then(|estimates| estimates.handed);
        let holds_rows = export::fits(run.format, Some(key.rows), key.columns.len(), None, None);
        let holds = run.format == Format::Jsonl && Texts::holding(&key.columns);
        run.rows = Some(key);
        run.reads = reads;
        Ok(Admission {
            estimate,
            room: storage,
            holds: holds_rows,
            count: machine::Count::of(holds, fetches),
            emptied: self.emptied_lines(view),
        })
    }

    /// What a file of view `view` says of the cells the open sheet's reading
    /// emptied, in the columns it holds; nothing of any other file.
    fn emptied_lines(&self, view: ViewId) -> Vec<String> {
        let (Some(reading), Some((_, view))) = (self.sheet_read(), self.view_parts(view)) else {
            return Vec::new();
        };
        let sources = export::sources(view);
        reading.emptied_lines(sources.iter().map(String::as_str))
    }

    /// Its size read, for its rows as they stood at its turn, as the shown
    /// view's estimates are read; canceled by its Stop.
    fn measure_export(&mut self, id: ExportId, cx: &mut Context<Self>) {
        let Some(run) = self.exports.runs.get(&id) else {
            return;
        };
        let (format, request) = (run.format, run.request.clone());
        let measuring = Measuring {
            format,
            counted: run.counted.get(),
        };
        let sending = (request.clone(), run.canceled.clone());
        let reads = match run.rows.clone() {
            Some(key) => self.estimate_reads(&key, Some(sending), Some(measuring), cx),
            None => None,
        };
        let Some(reads) = reads else {
            let unread = Failure::Error(UNREAD.into());
            return self.export_event(id, Event::Measured(Err(unread)), cx);
        };
        cx.spawn(async move |this, cx| {
            let estimates = reads.await;
            request.set(None);
            let _ = this.update(cx, |this, cx| {
                if let Some(run) = this.exports.runs.get_mut(&id) {
                    run.row = estimates.row;
                    run.sheet = estimates.sheet;
                    run.handed = estimates.handed;
                }
                match estimates.of(format) {
                    Some(estimate) => this.export_event(id, Event::Measured(Ok(estimate)), cx),
                    None => {
                        // A sorted view's Parquet figure is the file's footer's.
                        let reads = this
                            .export_view_of(id)
                            .is_some_and(|view| this.reads_file(view, cx));
                        let failed = |failure| Event::Measured(Err(failure));
                        this.export_failed(id, reads, UNREAD.into(), failed, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// A step of export `id`'s failed in DuckDB, `why`: where it `reads`
    /// the opened file, held against the file's bytes first, since each
    /// browser says in words of its own that they changed. Its event is
    /// `event` of what came of it, DuckDB's state read as it's sent.
    fn export_failed(
        &mut self,
        id: ExportId,
        reads: bool,
        why: String,
        event: impl FnOnce(Failure) -> Event + 'static,
        cx: &mut Context<Self>,
    ) {
        let changed = if reads { self.kept_changed() } else { None };
        cx.spawn(async move |this, cx| {
            let changed = match changed {
                Some((file, changed)) => changed.await.then_some(file),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                let failure = if this.engine_went_down(cx) {
                    Failure::Down
                } else {
                    changed.map_or(Failure::Error(why), Failure::Changed)
                };
                this.export_event(id, event(failure), cx);
            });
        })
        .detach();
    }

    /// Its values written as text counted over the rows its `COPY` writes
    /// (`export::texts`), in the background lane; canceled by its Stop.
    fn count_export(&mut self, id: ExportId, cx: &mut Context<Self>) {
        let Some(run) = self.exports.runs.get(&id) else {
            return;
        };
        let counted = run.rows.as_ref().and_then(|key| {
            let sql = export::texts::count_sql(&key.whole, &key.columns)?;
            Some((sql, key.columns.clone()))
        });
        let Some((sql, columns)) = counted else {
            return self.export_event(id, Event::Counted(Ok(Texts::None)), cx);
        };
        let request = run.request.clone();
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let (sent, answer) = engine.query_background(&sql);
        request.set(Some(sent));
        self.export_answer(
            id,
            answer,
            move |this, answer, cx| {
                request.set(None);
                Event::Counted(match answer {
                    Ok(read) => Texts::read(&read, &columns).map_err(Failure::Error),
                    Err(error) => Err(this.engine_failure(error, cx)),
                })
            },
            cx,
        );
    }

    /// The page makes stored file `stored`; one given up meanwhile is
    /// removed as it lands.
    fn make_export(&mut self, id: ExportId, stored: Stored, cx: &mut Context<Self>) {
        let (Some(machine), Some(run)) =
            (self.exports.machines.get(id), self.exports.runs.get(&id))
        else {
            return;
        };
        let (format, save_as) = (run.format, machine.name().to_owned());
        crate::targets::gate("build");
        self.exports.files.insert(stored, File::Making);
        cx.spawn(async move |this, cx| {
            let made = page::make(format).await;
            let _ = this.update(cx, |this, cx| {
                let given_up = matches!(this.exports.files.get(&stored), Some(File::GivenUp));
                match made {
                    Ok((name, _)) if given_up => {
                        this.exports.files.remove(&stored);
                        page::remove(&name);
                    }
                    Err(_) if given_up => {
                        this.exports.files.remove(&stored);
                    }
                    Ok((name, path)) => {
                        this.exports.files.insert(
                            stored,
                            File::Made {
                                name,
                                path,
                                save_as,
                                mark: format == Format::Csv,
                            },
                        );
                        this.export_event(id, Event::Made(Ok(())), cx);
                    }
                    Err(why) => {
                        this.exports.files.remove(&stored);
                        this.export_event(id, Event::Made(Err(why)), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// The `COPY` of its rows as they stood at its turn, in the engine's
    /// background lane, so the rows stay in use; through the storage, its
    /// bytes read once more as it answers, for the save's words.
    fn copy_export(&mut self, id: ExportId, name: Name, cx: &mut Context<Self>) {
        let (Some(run), Some(db)) = (self.exports.runs.get(&id), self.duckdb_name(id, name)) else {
            let failed = Failure::Error("its file has no name".into());
            return self.export_event(id, Event::Copied(Err(failed)), cx);
        };
        let Some(Key { whole, columns, .. }) = &run.rows else {
            let failed = Failure::Error("the view's rows aren't ready".into());
            return self.export_event(id, Event::Copied(Err(failed)), cx);
        };
        let (target, stored) = match name {
            Name::Stored(stored) => (Target::Storage, self.stored_name(stored)),
            Name::Built(_) => {
                crate::targets::gate("build");
                (Target::Memory, None)
            }
        };
        let sql = export::copy_sql(whole, columns, run.format, &db, target, run.row_group);
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        let (sent, answer) = engine.query_background(&sql);
        let (request, reads) = (run.request.clone(), run.reads);
        request.set(Some(sent));
        // As it's sent, while its file is the one open: a canceled one's
        // answer may land after the next file has opened.
        self.fetching.exported |= reads;
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            request.set(None);
            // The watcher goes first: a read of its landing after the last
            // would say fewer bytes.
            let _ = this.update(cx, |this, _| {
                if let Some(run) = this.exports.runs.get_mut(&id) {
                    run.watching = None;
                }
            });
            let wrote = match (&answer, stored) {
                (Ok(_), Some(stored)) => Some(page::size(&stored).await),
                _ => None,
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(bytes) = wrote {
                    this.export_event(id, Event::Wrote(bytes), cx);
                }
                let failure = match answer {
                    Ok(_) => return this.export_event(id, Event::Copied(Ok(())), cx),
                    Err(error) => this.engine_failure(error, cx),
                };
                let failed = |failure| Event::Copied(Err(failure));
                match failure {
                    Failure::Error(why) => this.export_failed(id, reads, why, failed, cx),
                    failure => this.export_event(id, failed(failure), cx),
                }
            });
        })
        .detach();
    }

    /// Whether export `id` writes an XLSX file.
    fn writes_xlsx(&self, id: ExportId) -> bool {
        (self.exports.runs.get(&id)).is_some_and(|run| run.format == Format::Xlsx)
    }

    /// What writes export `id`'s workbook opens its stored file, at `path`.
    fn open_xlsx(&mut self, id: ExportId, path: String, cx: &mut Context<Self>) {
        let Some(run) = self.exports.runs.get(&id) else {
            return;
        };
        let columns = (run.rows.as_ref()).map_or_else(Vec::new, |key| key.columns.clone());
        let large = xlsx::large(run.sheet.unwrap_or_default());
        let opened = async move { xlsx::Writer::open(Some(&path), &columns, large, false).await };
        self.export_answer(
            id,
            opened,
            move |this, opened, cx| {
                Event::Registered(match opened {
                    Ok(writer) => {
                        if let Some(run) = this.exports.runs.get_mut(&id) {
                            run.writer = Some(Rc::new(writer));
                        }
                        Ok(())
                    }
                    Err(_) if this.engine_went_down(cx) => Err(Failure::Down),
                    Err(why) => Err(Failure::Error(why)),
                })
            },
            cx,
        );
    }

    /// Its rows as they stood at its turn, handed to what writes its workbook
    /// as DuckDB makes them, in the engine's background lane; held in memory
    /// where the window has no storage, its writer opened here. What its cells
    /// couldn't hold is told before it's said written.
    fn write_xlsx(&mut self, id: ExportId, name: Name, cx: &mut Context<Self>) {
        let Some(run) = self.exports.runs.get(&id) else {
            return;
        };
        let Some(Key { whole, columns, .. }) = &run.rows else {
            let failed = Failure::Error("the view's rows aren't ready".into());
            return self.export_event(id, Event::Copied(Err(failed)), cx);
        };
        if let Name::Built(_) = name {
            crate::targets::gate("build");
        }
        let (sql, columns) = (xlsx::rows_sql(whole, columns), columns.clone());
        let large = xlsx::large(run.sheet.unwrap_or_default());
        let (request, canceled) = (run.request.clone(), run.canceled.clone());
        let (writer, reads) = (run.writer.clone(), run.reads);
        let engine = cx.global::<seiza_duckdb::Engine>().clone();
        self.fetching.exported |= reads;
        cx.spawn(async move |this, cx| {
            let writer = match writer {
                Some(writer) => Ok(writer),
                None => xlsx::Writer::open(None, &columns, large, false)
                    .await
                    .map(Rc::new),
            };
            let written = match writer {
                Ok(_) if canceled.get() => {
                    Err(Unwritten::Engine(seiza_duckdb::EngineError::Cancelled))
                }
                Ok(writer) => {
                    let _ = this.update(cx, |this, _| {
                        if let Some(run) = this.exports.runs.get_mut(&id) {
                            run.writer = Some(writer.clone());
                        }
                    });
                    write_rows(&engine, &writer, &sql, &request).await
                }
                Err(why) => Err(Unwritten::Writer(why)),
            };
            request.set(None);
            let _ = this.update(cx, |this, cx| {
                if let Some(run) = this.exports.runs.get_mut(&id) {
                    run.watching = None;
                }
                let failure = match written {
                    Ok(written) => {
                        let told = match xlsx::read(&written.held, &columns) {
                            Some(cells) if cells.is_empty() => Texts::None,
                            Some(cells) => Texts::Cells(cells),
                            None => Texts::Uncounted,
                        };
                        if let Some(run) = this.exports.runs.get_mut(&id) {
                            run.bytes = written.bytes;
                        }
                        this.export_event(id, Event::Told(told), cx);
                        this.export_event(id, Event::Wrote(written.size), cx);
                        return this.export_event(id, Event::Copied(Ok(())), cx);
                    }
                    Err(Unwritten::Engine(error)) => this.engine_failure(error, cx),
                    Err(Unwritten::Writer(_)) if this.engine_went_down(cx) => Failure::Down,
                    Err(Unwritten::Writer(why)) => Failure::Error(why),
                };
                let failed = |failure| Event::Copied(Err(failure));
                match failure {
                    Failure::Error(why) => this.export_failed(id, reads, why, failed, cx),
                    failure => this.export_event(id, failed(failure), cx),
                }
            });
        })
        .detach();
    }

    /// Reads its stored file's bytes through the page's handle every
    /// [`PROGRESS_EVERY`] while it copies.
    fn watch_export(&mut self, id: ExportId, stored: Stored, cx: &mut Context<Self>) {
        let Some(name) = self.stored_name(stored) else {
            return;
        };
        let watching = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PROGRESS_EVERY).await;
                let copying = this
                    .update(cx, |this, _| {
                        this.exports.machines.get(id).is_some_and(Machine::copying)
                    })
                    .unwrap_or(false);
                if !copying {
                    return;
                }
                let done = page::size(&name).await;
                let _ = this.update(cx, |this, cx| this.export_event(id, Event::Wrote(done), cx));
            }
        });
        if let Some(run) = self.exports.runs.get_mut(&id) {
            run.watching = Some(watching);
        }
    }

    /// The page saves it: the stored file copied to the file picked or
    /// downloaded, or the bytes read out of DuckDB's memory downloaded.
    fn save_export(&mut self, id: ExportId, save: Save, cx: &mut Context<Self>) {
        let (Some(machine), Some(run)) = (
            self.exports.machines.get(id),
            self.exports.runs.get_mut(&id),
        ) else {
            return;
        };
        let (save_as, mark) = (machine.name().to_owned(), run.format == Format::Csv);
        let stored = match save {
            Save::Picked(stored) | Save::Download(stored) => stored,
            Save::Bytes => {
                let saved = match run.bytes.take() {
                    Some(bytes) => page::save_bytes(&bytes, &save_as, mark),
                    None => Err("its bytes are gone".to_owned()),
                };
                return self.export_event(id, Event::Saved(saved), cx);
            }
        };
        let picked = match save {
            Save::Picked(_) => run.picked.clone(),
            _ => None,
        };
        let Some(name) = self.stored_name(stored) else {
            let gone = Err("the stored file is gone".to_owned());
            return self.export_event(id, Event::Saved(gone), cx);
        };
        let saving = async move { page::save(&name, picked.as_ref(), &save_as, mark).await };
        self.export_answer(id, saving, |_, saved, _| Event::Saved(saved), cx);
    }

    /// Its entry says `said`, and its task's line with it.
    fn settle_export(&mut self, id: ExportId, entry: u32, said: Said) {
        if let Some(task) = self.exports.runs.get(&id).and_then(|run| run.task) {
            let now = seiza::marks::now();
            match &said {
                Said::Writing {
                    name,
                    done,
                    estimate,
                } => {
                    let progress = done.zip(*estimate).map(|(done, estimate)| Progress {
                        done,
                        whole: estimate.bar(),
                    });
                    self.tasks.set_progress(
                        task,
                        progress,
                        export::task_reads(name, *done, *estimate),
                        now,
                    );
                }
                Said::Loading { .. }
                | Said::Measuring { .. }
                | Said::Counting { .. }
                | Said::Saving { .. } => {
                    self.tasks.set_progress(task, None, said.task_line(), now);
                }
                _ => {}
            }
        }
        let error = matches!(
            said,
            Said::Failed { .. } | Said::Unmeasured { .. } | Said::Changed { .. }
        );
        let words = said.words();
        self.log.wrote(entry, said.lines());
        self.log.settle(
            entry,
            if error {
                Reply::Error(words)
            } else {
                Reply::Answer(words)
            },
        );
    }

    /// Stored file `stored`'s name on the page, once made.
    fn stored_name(&self, stored: Stored) -> Option<String> {
        match self.exports.files.get(&stored)? {
            File::Made { name, .. } => Some(name.clone()),
            File::Making | File::GivenUp => None,
        }
    }

    /// Stored file `stored` as DuckDB names it, and its path.
    fn stored_db(&self, stored: Stored) -> Option<(String, String)> {
        match self.exports.files.get(&stored)? {
            File::Made { name, path, .. } => {
                Some((crate::engine::path(&format!("export-{name}")), path.clone()))
            }
            File::Making | File::GivenUp => None,
        }
    }

    /// Export `id`'s file as DuckDB names it.
    fn duckdb_name(&self, id: ExportId, name: Name) -> Option<String> {
        match name {
            Name::Stored(stored) => self.stored_db(stored).map(|(db, _)| db),
            Name::Built(built) => {
                let format = self.exports.runs.get(&id)?.format;
                Some(crate::engine::path(&format!(
                    "export-m{built}.{}",
                    format.as_str()
                )))
            }
        }
    }

    /// Whether an export of view `view` reads its rows through a condition
    /// ([`Workbench::conditioned`]): never once they're a sort's copy, which
    /// it reads as stored (`ViewRows::whole_sql`).
    fn export_conditioned(&self, view: ViewId, cx: &App) -> bool {
        let copied = self
            .view_parts(view)
            .is_some_and(|(table, _)| table.read(cx).delegate().view().copy_table().is_some());
        !copied && self.conditioned(view)
    }

    /// An export's peak (`peak::Build::Export`): a Parquet file's row
    /// group by what its rows hold (`row`, or as its estimates have it), a
    /// JSONL file's lines as wide as its size has them (`measured`, or its
    /// estimate), which are its first ones, or as what its rows hold across
    /// the view where that is more, or either as its columns are where none
    /// is known; an XLSX file's rows by what DuckDB hands over of one
    /// (`handed`), and by the pages it reads of a Parquet file. Each
    /// counts no more rows than the view has: a small file's tables are
    /// whole blocks, so each of its few rows reads as thousands of bytes.
    fn export_build(
        &self,
        view: ViewId,
        format: Format,
        controller: &crate::view::Controller,
        measured: Option<Estimate>,
        (row, handed): (Option<crate::peak::Row>, Option<crate::peak::Handed>),
        cx: &App,
    ) -> crate::peak::Build {
        let bytes = self.view_parts(view).map_or(0, |(table, _)| {
            table.read(cx).delegate().view().query().bytes_per_row()
        });
        let estimates = self
            .export_key(view, cx)
            .ok()
            .and_then(|key| self.exports.estimating.known(&key));
        // What a row written holds in memory, where it was measured.
        let row = row.or_else(|| estimates?.row);
        let written = self
            .view_parts(view)
            .map_or(0, |(table, _)| table.read(cx).rows());
        let parquet = (format == Format::Parquet).then(|| crate::peak::Group {
            rows: written,
            row: row.unwrap_or_else(|| crate::peak::Row {
                bytes: crate::peak::row_bytes(&controller.sql_columns(), bytes),
                items: 0,
            }),
        });
        let jsonl = (format == Format::Jsonl).then(|| {
            let estimate = measured.or_else(|| estimates?.of(format));
            let rows = written;
            let bytes = estimate.map_or_else(
                || crate::peak::row_bytes(&controller.sql_columns(), bytes),
                |estimate| estimate.judged() / rows.max(1),
            );
            let bytes = bytes.max(row.map_or(0, |row| row.bytes));
            crate::peak::Lines { rows, bytes }
        });
        let sheet = (format == Format::Xlsx).then(|| {
            let handed = handed.or_else(|| estimates?.handed);
            let bytes = handed
                .map_or_else(
                    || crate::peak::row_bytes(&controller.sql_columns(), bytes),
                    |handed| handed.bytes,
                )
                .max(row.map_or(0, |row| row.bytes));
            // Nothing is said of its pages until its size is measured, which
            // admits it again.
            let pages = handed
                .filter(|_| self.reads_file_rows(view, cx))
                .map_or(0, |handed| {
                    handed
                        .pages
                        .unwrap_or_else(|| self.unread_pages(view, controller, cx))
                });
            crate::peak::Sheet {
                rows: written,
                bytes,
                pages,
            }
        });
        crate::peak::Build::Export {
            parquet,
            jsonl,
            sheet,
            condition: self.export_conditioned(view, cx),
        }
    }

    /// The pages a workbook of view `view` holds of a Parquet file whose
    /// footer wasn't read.
    fn unread_pages(&self, view: ViewId, controller: &crate::view::Controller, cx: &App) -> u64 {
        let rows = self.view_parts(view).map_or(0, |(table, _)| {
            match table.read(cx).delegate().view().query() {
                crate::table::Source::Parquet(parquet) => parquet.rows,
                _ => 0,
            }
        });
        let columns = export::columns(controller);
        crate::peak::unread_pages(columns.iter().map(|column| &*column.data_type), rows)
    }

    /// What the name of a file saved of view `view` is made of
    /// (`export::file_name`): the open file's name and the view's.
    fn export_named(&self, view: ViewId) -> (String, String) {
        let file = self.export_file();
        let named = self
            .views()
            .and_then(|views| views.get(view))
            .map(|view| view.name.text())
            .unwrap_or_default();
        (file, named)
    }

    /// What an export's file is named after: the open file, and its sheet
    /// where the workbook has others with cells.
    fn export_file(&self) -> String {
        let Load::Open { view, .. } = &self.load else {
            return String::new();
        };
        let several = self
            .book_sheets()
            .iter()
            .filter(|sheet| sheet.cells)
            .count()
            > 1;
        let sheet = self.open_sheet_name().filter(|_| several);
        export::named_after(&view.source().name, sheet)
    }

    /// The view's rows as one relation, and the columns written: what
    /// `export::copy_sql` writes. Why not, while its sort's copy is built.
    pub(super) fn export_rows(
        &self,
        view: ViewId,
        cx: &App,
    ) -> Result<(String, Vec<export::Column>), String> {
        let (table, controller) = self
            .view_parts(view)
            .ok_or_else(|| "its view was closed".to_owned())?;
        let rows = table.read(cx).delegate();
        // A grouping's table not stored yet has no name to read.
        if rows.making() {
            return Err("the view's rows aren't made yet".to_owned());
        }
        // Its table draws none, and its source would write the file's: the
        // rows it had went with their table.
        let gone = |machine: &crate::rows::Machine| {
            machine.shows_stored() && (machine.down() || machine.forgot())
        };
        if self.machine(view).is_some_and(gone) {
            return Err("the view's rows aren't built again yet".to_owned());
        }
        let whole = rows.view().whole_sql().map_err(|why| match why {
            Unreadable::Sorting => "the view's rows aren't ready".to_owned(),
            // An index or a copy built over rows made again since.
            Unreadable::OtherRows => "the view's rows were made again".to_owned(),
        })?;
        Ok((whole, export::columns(controller)))
    }

    /// What export of view `view` writes now, as its estimates are keyed.
    fn export_key(&self, view: ViewId, cx: &App) -> Result<Key, String> {
        let (whole, columns) = self.export_rows(view, cx)?;
        let (table, _) = self
            .view_parts(view)
            .ok_or_else(|| "its view was closed".to_owned())?;
        let table = table.read(cx);
        // As `estimate_reads` samples them: a page of no rows holds none.
        let held = self.reads_remote(view, cx)
            && !table
                .delegate()
                .held(export::SAMPLE_ROWS as usize)
                .is_empty();
        Ok(Key {
            view,
            whole,
            columns,
            rows: table.rows(),
            held,
            xlsx: self.sizes_xlsx(view, cx),
        })
    }

    /// Whether an XLSX file of view `view` is sized before its export: what
    /// writes one is in, its file loaded, and its first rows read for nothing.
    fn sizes_xlsx(&self, view: ViewId, cx: &App) -> bool {
        let loading = matches!(
            &self.load,
            Load::Open { csv: Some(load), .. } if load.state == super::IngestState::Loading
        );
        self.trust.xlsx_in() && !loading && !self.reads_remote(view, cx)
    }

    /// Whether view `view`'s rows are a remote file's own, its CSV
    /// figure sampled from the rows its table holds, or read.
    fn reads_remote(&self, view: ViewId, cx: &App) -> bool {
        self.view_parts(view).is_some_and(|(table, _)| {
            matches!(
                table.read(cx).delegate().view().query(),
                crate::table::Source::Parquet(parquet) if parquet.remote
            )
        })
    }

    /// Whether the rows view `view`'s table holds have a nested value cut,
    /// so a JSONL file's size can't be told from them (`export::jsonl::cut`).
    fn held_cut(&self, view: ViewId, cx: &App) -> bool {
        self.view_parts(view).is_some_and(|(table, controller)| {
            let pages = table.read(cx).delegate().held(export::SAMPLE_ROWS as usize);
            let rows: Vec<_> = pages
                .iter()
                .map(|(page, places)| (&**page, places.clone()))
                .collect();
            export::jsonl::cut(&rows, &placed(controller))
        })
    }

    /// Whether export `export`, at its turn now, would measure its size
    /// by reading its view's first rows: no figure known for its rows, a
    /// remote file's whose table holds none to sample, and a figure the
    /// footer can't give (a CSV, or a Parquet file of rows not the file's
    /// own). That read is counted in its ask (`Workbench::task_fetches`).
    pub(super) fn export_reads_first(&self, export: ExportId, cx: &App) -> bool {
        let (Some(machine), Some(run)) = (
            self.exports.machines.get(export),
            self.exports.runs.get(&export),
        ) else {
            return false;
        };
        let view = machine.view();
        let Ok(key) = self.export_key(view, cx) else {
            return false;
        };
        let footer = self
            .view_parts(view)
            .is_some_and(|(_, controller)| controller.of().is_none());
        let holding = key.held
            && match run.format {
                // A workbook is sized by its writer, never from rows held.
                Format::Xlsx => false,
                Format::Jsonl => !self.held_cut(view, cx),
                Format::Csv | Format::Parquet => true,
            };
        let counted = machine::reads_first(
            run.format,
            self.reads_remote(view, cx),
            holding,
            footer,
            self.exports.estimating.known(&key),
        );
        run.counted.set(counted);
        counted
    }

    /// Whether export `export`'s rows are read from the opened file as they
    /// stand now, not from a table DuckDB holds.
    pub(super) fn export_reads_file(&self, export: ExportId, cx: &App) -> bool {
        (self.exports.machines.get(export))
            .is_some_and(|machine| self.reads_file_rows(machine.view(), cx))
    }

    /// Whether `file` is still the file open.
    fn is_open(&self, file: u64) -> bool {
        file == self.file_open() && matches!(self.load, Load::Open { .. })
    }

    /// What the notice said of the exports DuckDB's last stop failed,
    /// once: the recovery's notice says it after its own words.
    pub(super) fn exports_stopped_words(&mut self) -> Option<String> {
        self.exports.stopped.take()
    }

    /// Sets an export's end as the notice, unless the notice shown is one
    /// it mustn't replace: a "Stop it" question about another export still
    /// running, or one [`super::Notice::outlives_export`] keeps.
    /// It joins the one that says nothing can be kept, which stays up until
    /// DuckDB is started again.
    fn notice_export_text(&mut self, text: String, error: bool) {
        let unkept =
            (self.notice.as_ref()).is_some_and(|notice| notice.about == super::About::Unkept);
        if unkept {
            return self.say_beside(super::Notice::new(text.into(), error, super::About::Export));
        }
        let keeps = self
            .notice
            .as_ref()
            .is_some_and(|notice| match notice.about {
                super::About::StopExport => self.exporting(),
                super::About::Export => false,
                _ => notice.outlives_export(),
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

    /// The log's "Save again" on entry `entry`: its kept copy downloaded
    /// once more; a failure said in its entry, the copy still kept.
    pub(crate) fn export_save_again(&mut self, entry: u32, cx: &mut Context<Self>) {
        let Some(kept) = self
            .exports
            .machines
            .kept()
            .filter(|kept| kept.entry == entry)
        else {
            return;
        };
        let Some(File::Made {
            name,
            save_as,
            mark,
            ..
        }) = self.exports.files.get(&kept.stored)
        else {
            return;
        };
        let saving = page::save_again(name, save_as, *mark);
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            let _ = this.update(cx, |this, cx| {
                // Its entry's words as they stand, if its copy is still the
                // one kept; a press that works takes back an earlier
                // failure's.
                let Some(kept) = this
                    .exports
                    .machines
                    .kept()
                    .filter(|kept| kept.entry == entry)
                else {
                    return;
                };
                let reply = match saved {
                    Ok(()) => Reply::Answer(kept.said().words()),
                    // Removed outside this tab's exports (another tab's
                    // Remove): its entry says it's no longer kept.
                    Err(page::SaveAgain::Gone) => {
                        let effects = this.exports.machines.forget_kept();
                        this.carry_exports(effects, cx);
                        cx.notify();
                        return;
                    }
                    Err(page::SaveAgain::Failed(why)) => {
                        Reply::Error(export::save_again_failed(kept.said(), &why))
                    }
                };
                this.log.settle(entry, reply);
                cx.notify();
            });
        })
        .detach();
    }

    /// The Connections section's Remove of stored file `file`: this tab's
    /// kept copy goes through the machine, its entry saying it's no longer
    /// kept; another tab's, or one this tab no longer keeps, is removed by
    /// the page alone, and that tab's "Save again" finds it gone.
    pub(crate) fn remove_kept(&mut self, file: String, cx: &mut Context<Self>) {
        // Only a file the section offered a Remove on.
        if !self.trust.removable(&file) {
            return;
        }
        let mine = self.exports.machines.kept().is_some_and(|kept| {
            matches!(self.exports.files.get(&kept.stored), Some(File::Made { name, .. }) if *name == file)
        });
        if mine {
            let effects = self.exports.machines.forget_kept();
            self.carry_exports(effects, cx);
            cx.notify();
        } else {
            page::remove(&file);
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
            self.clear_notice_about(&[super::About::StopExport]);
        }
        if self.exports.held.is_some() {
            let why = if !self.exporting() {
                Some(Dropped::Ended)
            } else if self
                .notice
                .as_ref()
                .is_none_or(|notice| notice.about != super::About::StopExport)
            {
                Some(Dropped::Unanswered)
            } else {
                None
            };
            if let Some(why) = why
                && let Some(held) = self.exports.held.take()
            {
                self.held_dropped(held, why, cx);
            }
        }
        self.sort_holds_ended(cx);
        let Load::Open { table, .. } = &self.load else {
            if self.exports.gate.take().is_some() {
                self.exports.estimating.unread();
                self.exports.reading = None;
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
            file: self.file_open(),
            held: table.read(cx).delegate().holds_rows(),
            xlsx: self.sizes_xlsx(view, cx),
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
        let Ok(key) = self.export_key(view, cx) else {
            self.exports.estimating.unread();
            self.exports.reading = None;
            return;
        };
        // Given up for a task still listed: its end moves the gate again.
        if let Some(task) = self.exports.gave_way_to {
            if self.tasks.get(task).is_some() {
                return;
            }
            self.exports.gave_way_to = None;
        }
        if self.exports.estimating.ask(key.clone()) {
            self.estimate(key, cx);
        }
    }

    /// The shown view's estimates give way to `task`, which doesn't fit
    /// beside what their read holds ([`Workbench::admit`]): whether one was
    /// under way, canceled. None is asked again until `task` has left the
    /// queue: an export writes in their lane, where nothing else would hold
    /// them back.
    pub(super) fn estimates_give_way(&mut self, task: TaskId) -> bool {
        let reading = self.exports.estimating.give_way();
        if reading {
            self.exports.reading = None;
            self.exports.gave_way_to = Some(task);
        }
        reading
    }

    /// Reads `key`'s estimates, the read under way for another dropped;
    /// one that can't start leaves them unknown.
    fn estimate(&mut self, key: Key, cx: &mut Context<Self>) {
        self.exports.reading = None;
        let Some(reads) = self.estimate_reads(&key, None, None, cx) else {
            self.exports.estimating.unread();
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let estimates = reads.await;
            let room = page::room().await;
            let _ = this.update(cx, |this, cx| {
                this.exports.storage = Some(room.unwrap_or(Storage::None));
                this.exports.estimating.landed(key, estimates);
                cx.notify();
            });
        });
        self.exports.reading = Some(task);
    }

    /// The reads of `key`'s estimates, `sending`'s request set as each query
    /// is sent, and none sent once it's canceled:
    /// the CSV's from its first rows' text, the Parquet file's from the
    /// source's footer where its rows are the file's own Parquet rows; none
    /// for Parquet otherwise (judged on the CSV's). On a remote file the
    /// CSV's is the text of the rows the table already holds, measured
    /// here with no query, since a read of a filter's first rows fetches
    /// every row group between them (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-11); until it holds some, the CSV's is unknown, and the
    /// key's `held` reads it again once it does, but where an export
    /// `measuring` its format at its turn, its figure a sample's, reads the
    /// view's first rows under its own ask (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-13, "An export whose size isn't known…"). The Parquet file's
    /// footer needs no page.
    fn estimate_reads(
        &mut self,
        key: &Key,
        sending: Option<Sending>,
        measuring: Option<Measuring>,
        cx: &mut Context<Self>,
    ) -> Option<Reads> {
        use crate::view_rows::RangeRows;

        let (table, controller) = self.view_parts(key.view)?;
        let held = table.read(cx).delegate();
        let rows = held.view();
        let remote =
            matches!(rows.query(), crate::table::Source::Parquet(parquet) if parquet.remote);
        let pages = if remote {
            held.held(export::SAMPLE_ROWS as usize)
        } else {
            Vec::new()
        };
        // An export measuring reads its first rows only where its figure
        // is a sample's, as its ask counted (`machine::reads_first`).
        let own = matches!(
            (rows.query(), controller.of()),
            (crate::table::Source::Parquet(_), None)
        );
        // The rows held may have changed since that count (a scroll while
        // it was admitted): one that didn't count the read never makes it,
        // and says its size couldn't be measured.
        let reads = measuring.as_ref().is_some_and(|measuring| {
            machine::samples(measuring.format, own)
                && (measuring.counted || !self.reads_file_rows(key.view, cx))
        });
        let measuring = measuring.map(|measuring| measuring.format);
        let of_pages: Vec<_> = pages
            .iter()
            .map(|(page, places)| (&**page, places.clone()))
            .collect();
        let lines = export::jsonl::held(&of_pages, &placed(controller));
        // Rows held that can't size a file are none to measure it by.
        let holding = !pages.is_empty()
            && match measuring {
                Some(Format::Jsonl) => lines.is_some(),
                Some(Format::Xlsx) => false,
                None | Some(Format::Csv | Format::Parquet) => true,
            };
        let first = match Sample::of(remote, holding, reads) {
            Sample::Held => {
                let shown = export::shown(controller);
                Sampled::Held(export::Sample::of_rows(of_pages, &shown), lines)
            }
            Sample::None => Sampled::None,
            Sample::Read => Sampled::Read(rows.range_rows(0..export::SAMPLE_ROWS).ok()?),
        };
        // Where no footer says how wide the rows past the first are, as
        // many are read at places across the view (`width::places`).
        let across: Vec<RangeRows> = if remote
            || own
            || !matches!(first, Sampled::Read(_))
            || measuring == Some(Format::Csv)
        {
            Vec::new()
        } else {
            export::width::places(key.rows)
                .into_iter()
                .filter_map(|place| rows.range_rows(place).ok())
                .collect()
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
        // Share's menu sizes one only where that asks nothing: what writes it
        // in, and a sheet that holds the view.
        let sizes = match measuring {
            Some(format) => format == Format::Xlsx,
            None => key.xlsx && xlsx::fits(Some(key.rows), key.columns.len()) == export::Room::Fits,
        };
        Some(Box::pin(async move {
            let ask = |sql: String| {
                let sent = match &sending {
                    Some((_, canceled)) if canceled.get() => None,
                    _ => Some(engine.query_background(&sql)),
                };
                if let (Some((request, _)), Some((id, _))) = (&sending, &sent) {
                    request.set(Some(*id));
                }
                async move {
                    match sent {
                        Some((_, answer)) => answer.await,
                        None => Err(seiza_duckdb::EngineError::Cancelled),
                    }
                }
            };
            // A range's rows as a relation, a filter's after its bounds.
            let relation = async |range: RangeRows| match range {
                RangeRows::Ready(sql) => Some(sql),
                RangeRows::Filtered(filtered) => ask(filtered.slice_sql().to_owned())
                    .await
                    .ok()
                    .map(|bounds| filtered.rows_sql(&bounds)),
            };
            let header = export::header_bytes(&asked.columns);
            // Each read alone: one that fails leaves the other's figure. An
            // export measuring reads the one it's judged by.
            let mut book = None;
            let (csv, lines, cut, row) = match first {
                Sampled::Held(sample, lines) => (Some(sample), lines, lines.is_none(), None),
                Sampled::None => (None, None, false, None),
                Sampled::Read(first) => {
                    let first = relation(first).await;
                    let csv = first
                        .as_ref()
                        .filter(|_| !matches!(measuring, Some(Format::Jsonl | Format::Xlsx)))
                        .map(|first| export::csv_sample_sql(first, &asked.columns));
                    let lines = first
                        .as_ref()
                        .filter(|_| measuring.is_none_or(|format| format == Format::Jsonl))
                        .map(|first| export::jsonl::sample_sql(first, &asked.columns));
                    let mut samples = [None, None];
                    for (sample, sql) in samples.iter_mut().zip([csv, lines]) {
                        if let Some(sql) = sql {
                            *sample = ask(sql)
                                .await
                                .ok()
                                .and_then(|read| export::Sample::read(&read).ok());
                        }
                    }
                    if sizes && let Some(first) = &first {
                        let sending = sending.clone().unwrap_or_default();
                        book = size_xlsx(&engine, first, &asked.columns, sending).await;
                    }
                    // A remote file's is the footer's alone: this would
                    // fetch its rows once more.
                    let width = async |rows: Option<String>| {
                        let sql = export::width::sample_sql(&rows?, &asked.columns);
                        export::width::read(&ask(sql).await.ok()?)
                    };
                    let wide = !remote && measuring != Some(Format::Csv);
                    let mut row = if wide { width(first).await } else { None };
                    // The widest place's: a row group is rows side by side.
                    for place in across {
                        if let Some(read) = width(relation(place).await).await {
                            row = Some(row.map_or(read, |row| row.most(read)));
                        }
                    }
                    let [csv, lines] = samples;
                    (csv, lines, false, row)
                }
            };
            let csv = csv.map(|sample| sample.csv_bytes(header, asked.rows));
            let mut row = row;
            let mut pages = None;
            let parquet = match (footer, csv) {
                (Some(((sql, _granted), source_rows, names)), _) => ask(sql)
                    .await
                    .ok()
                    .and_then(|read| export::Footer::read(&read).ok())
                    .map(|footer| {
                        let kept: Vec<&str> =
                            asked.columns.iter().map(|c| c.sql.as_str()).collect();
                        let names: Vec<&str> = names.iter().map(String::as_str).collect();
                        // Its widest row group's, beside its first rows'.
                        let widest = footer.row(&kept, &names);
                        pages = Some(footer.pages(&kept, &names));
                        row = Some(row.map_or(widest, |row| row.most(widest)));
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
            Estimates {
                csv: csv.map(Estimate::Bytes),
                xlsx: book.map(|book| book.estimate(asked.rows)),
                parquet,
                jsonl: lines.map(|sample| Estimate::Bytes(sample.lines_bytes(asked.rows))),
                cut,
                row,
                sheet: book.map(|book| book.sheet_of(asked.rows)),
                handed: book.map(|book| crate::peak::Handed {
                    bytes: book.handed_a_row(),
                    pages,
                }),
            }
        }))
    }

    /// What `export` is checked against and says, of the shown view.
    pub(super) fn export_facts(&self, cx: &App) -> ExportFacts {
        let Some(view) = self.views().map(crate::views::Views::current) else {
            return ExportFacts::default();
        };
        // The estimates known are the last key asked's: `sync_export` asks
        // again as soon as what they'd write changes.
        let estimates = match &self.exports.estimating {
            Estimating::Known(key, estimates) if key.view == view => *estimates,
            _ => Estimates::default(),
        };
        ExportFacts {
            file: self.export_file(),
            view: self
                .views()
                .and_then(|views| views.get(view))
                .map(|view| view.name.text())
                .unwrap_or_default(),
            rows: self
                .view_parts(view)
                .map(|(table, _)| table.read(cx).rows()),
            estimates,
            storage: self.exports.storage,
            refused: self.export_refused(cx),
            downloads: self.exports.storage == Some(Storage::None) || !page::pickable(),
        }
    }

    /// Why nothing can be saved now: DuckDB restarting.
    fn export_refused(&self, cx: &App) -> Option<String> {
        use crate::recovery::State;

        let down = cx.global::<seiza_duckdb::Engine>().is_down()
            || !matches!(
                self.recovering.state(),
                State::Running | State::Rereading(_) | State::PuttingBack { .. }
            );
        down.then(|| machine::RESTARTING.to_owned())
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
                    cut: facts.estimates.cut,
                    unsized_xlsx: shown.is_some_and(|view| !self.sizes_xlsx(view, cx)),
                })
                .unwrap_or_default();
            let item = |format: Format| {
                let name = match shown {
                    Some(view) => {
                        let (file, named) = self.export_named(view);
                        export::file_name(&file, &named, &facts.dated(), format)
                    }
                    None => String::new(),
                };
                let note = shown
                    .and_then(|view| self.view_parts(view))
                    .and_then(|(_, view)| export::not_reopened(view, format));
                let estimate = facts.estimates.of(format);
                let (rows, storage) = (facts.rows, facts.storage);
                let room = export::fits(format, rows, shape.shown, estimate, storage);
                let switch = storage.and_then(|storage| {
                    export::smallest_other(format, rows, shape.shown, facts.estimates, storage)
                });
                export::item(name, format, rows, estimate, Some(room), shape, switch).noted(note)
            };
            ExportView {
                csv: Some(item(Format::Csv)),
                xlsx: Some(item(Format::Xlsx)),
                parquet: Some(item(Format::Parquet)),
                jsonl: Some(item(Format::Jsonl)),
                refused: facts.refused,
                writing: self.exports.machines.writing_views(),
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

    /// Whether a Stop would stop an export of view `view`: closing it asks
    /// first.
    pub(super) fn exports_of(&self, view: ViewId) -> bool {
        self.exports.machines.asks(Some(view))
    }

    /// Whether a Stop would stop any export: opening another file asks
    /// first.
    pub(super) fn exporting(&self) -> bool {
        self.exports.machines.asks(None)
    }

    /// The question held for an export, dropped: its file closed.
    pub(super) fn forget_export_question(&mut self, cx: &mut Context<Self>) {
        if let Some(held) = self.exports.held.take() {
            self.held_dropped(held, Dropped::FileClosed, cx);
        }
    }

    /// A held step dropped: a correction is said in the bar under its
    /// command and gives back the stopped read's notice it cleared, or,
    /// every export it would stop ended first, goes ahead; so is another
    /// sheet's, whose command said it was opening. Another held step goes
    /// with nothing said, its press the visitor's to make again.
    fn held_dropped(&mut self, held: Held, why: Dropped, cx: &mut Context<Self>) {
        let carried = self.exports.carried.take();
        let mut asked = match held {
            Held::Read { asked } => asked,
            held => {
                if let Held::Open {
                    sheet: Some(sheet), ..
                } = held
                {
                    self.held_sheet_dropped(*sheet, why, cx);
                }
                if why != Dropped::FileClosed && self.notice.is_none() {
                    self.notice = carried;
                }
                cx.notify();
                return;
            }
        };
        asked.replaced = asked.replaced.or(carried);
        if why == Dropped::Ended {
            let (window, this) = (self.window, cx.entity().downgrade());
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.read_file_again(*asked, window, cx));
                });
            });
            return;
        }
        if asked.ask != 0 {
            let words = match why {
                Dropped::Kept => NOT_READ,
                _ => NOT_READ_UNANSWERED,
            };
            self.say_for(asked.ask, "refused", words.into(), false, cx);
        }
        if why != Dropped::FileClosed && self.notice.is_none() {
            self.notice = asked.replaced;
        }
        cx.notify();
    }

    /// Another sheet held, dropped: opened after all where the exports ended
    /// first, or said under its command.
    fn held_sheet_dropped(
        &mut self,
        asked: super::sheets::Asked,
        why: Dropped,
        cx: &mut Context<Self>,
    ) {
        if why == Dropped::Ended {
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| this.open_sheet(asked, cx));
            });
            return;
        }
        if asked.ask != 0 {
            let words = match why {
                Dropped::Kept => NOT_OPENED,
                _ => NOT_OPENED_UNANSWERED,
            };
            self.say_for(asked.ask, "refused", words.into(), false, cx);
        }
    }

    /// Holds `held` until the question is answered, asked in the notice.
    /// A correction held earlier gives up its question, its stopped read's
    /// notice carried for the step held now.
    pub(super) fn hold_for_export(&mut self, held: Held, cx: &mut Context<Self>) {
        let mut carried = self.exports.carried.take();
        if let Some(mut earlier) = self.exports.held.take() {
            if let Held::Read { asked } = &mut earlier {
                carried = asked.replaced.take().or(carried);
            }
            self.held_dropped(earlier, Dropped::Unanswered, cx);
        }
        self.exports.carried = carried;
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
        self.clear_notice_about(&[super::About::StopExport]);
        if stop {
            // A notice carried for it stays with the file it was said of.
            let carried = self.exports.carried.take();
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
                    if self.notice.is_none() {
                        self.notice = carried;
                    }
                }
                Held::Open { again, file, sheet } => {
                    self.stop_exports_of(None, cx);
                    self.open_again(again, file, sheet, cx);
                }
                Held::Read { mut asked } => {
                    asked.replaced = asked.replaced.or(carried);
                    self.stop_exports_of(None, cx);
                    self.read_file_again(*asked, window, cx);
                }
            }
        } else {
            self.held_dropped(held, Dropped::Kept, cx);
        }
        cx.notify();
    }

    /// Stops every export of view `view`, or every export.
    pub(super) fn stop_exports_of(&mut self, view: Option<ViewId>, cx: &mut Context<Self>) {
        let effects = self.exports.machines.stop(view);
        self.carry_exports(effects, cx);
    }

    /// Task `task`'s Stop, an export's: its machine stops it, or leaves it
    /// to its save.
    pub(super) fn stop_export(&mut self, task: TaskId, cx: &mut Context<Self>) {
        if let Some(export) = self.export_of_task(task) {
            self.export_event(export, Event::Stop, cx);
        }
    }

    /// Export `export`'s view, while it hasn't ended.
    pub(super) fn export_view_of(&self, export: ExportId) -> Option<ViewId> {
        self.exports.machines.get(export).map(Machine::view)
    }

    /// The export whose task is `task`.
    fn export_of_task(&self, task: TaskId) -> Option<ExportId> {
        self.exports
            .runs
            .iter()
            .find(|(_, run)| run.task == Some(task))
            .map(|(id, _)| *id)
    }

    /// View `view` closed: its exports stop, but one past DuckDB, and one
    /// waiting for its sort's hold is dropped.
    pub(super) fn exports_view_closed(&mut self, view: ViewId, cx: &mut Context<Self>) {
        let effects = self.exports.machines.view_closed(view);
        self.carry_exports(effects, cx);
    }

    /// Every export, as the file's tasks all go: the file closed (its kept
    /// copy with it) or a correction.
    pub(super) fn exports_closing(&mut self, closing: Closing, cx: &mut Context<Self>) {
        let effects = match closing {
            Closing::File => self.exports.machines.file_closed(),
            Closing::Correction => self.exports.machines.stop(None),
        };
        self.carry_exports(effects, cx);
    }

    /// The exports that write from a table in the views' database: of a view
    /// that draws its rows from one, or asked after a filter or a sort still
    /// to be built. One of the file's own rows isn't, whatever was asked of
    /// its view since. Read before the queue is emptied, which holds the
    /// order they were asked in.
    pub(super) fn exports_of_stored(&self) -> Vec<ExportId> {
        (self.exports.machines.list())
            .filter(|(id, machine)| {
                let view = machine.view();
                let task = self.exports.runs.get(id).and_then(|run| run.task);
                self.machine(view).is_some_and(|rows| rows.shows_stored())
                    || *machine.stage() == Stage::SortHeld
                    || self.tasks.follows_build(task, view)
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// The tables exports `lost` were to write from are gone, `why` in
    /// words, DuckDB up: each that hadn't written them fails, its file's name
    /// answered for the recovery's notice.
    pub(super) fn exports_rows_lost(
        &mut self,
        lost: &[ExportId],
        why: &str,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        let (names, effects) = self.exports.machines.rows_lost(lost, why);
        self.carry_exports(effects, cx);
        names
    }

    /// DuckDB stopped: every export it fails, one notice for them all
    /// ([`Workbench::exports_stopped_words`]), but one past DuckDB, whose
    /// save goes on.
    pub(super) fn exports_down(&mut self, cx: &mut Context<Self>) {
        self.exports.stopped = None;
        let effects = self.exports.machines.engine_down();
        self.carry_exports(effects, cx);
    }
}

/// Why a workbook's rows weren't written.
enum Unwritten {
    Engine(seiza_duckdb::EngineError),
    /// What writes it failed or ended, in its words.
    Writer(String),
}

/// `sql`'s rows handed to `writer` as DuckDB makes them, `request` the
/// query's while it runs: what they came to once its last is written.
async fn write_rows(
    engine: &seiza_duckdb::Engine,
    writer: &xlsx::Writer,
    sql: &str,
    request: &Cell<Option<seiza_duckdb::RequestId>>,
) -> Result<xlsx::Written, Unwritten> {
    use futures::future::{Either, select};

    let (sent, answer) = engine.query_background(&format!("{}{sql}", writer.mark()));
    request.set(Some(sent));
    let answer = std::pin::pin!(answer);
    let done = std::pin::pin!(writer.done());
    match select(answer, done).await {
        // DuckDB's last answer is the page's after the last batch is the
        // writer's.
        Either::Left((Ok(_), done)) => done.await.map_err(Unwritten::Writer),
        Either::Left((Err(error), _)) => Err(Unwritten::Engine(error)),
        Either::Right((Ok(written), answer)) => match answer.await {
            Ok(_) => Ok(written),
            Err(error) => Err(Unwritten::Engine(error)),
        },
        // Nothing takes its rows any more: its query's answer, dropped,
        // cancels it.
        Either::Right((Err(why), _)) => {
            writer.end();
            Err(Unwritten::Writer(why))
        }
    }
}

/// A workbook of `first`, a view's first rows, written for its size: none
/// where it couldn't be. A Stop heard while its writer opens sends no query.
async fn size_xlsx(
    engine: &seiza_duckdb::Engine,
    first: &str,
    columns: &[export::Column],
    (request, canceled): Sending,
) -> Option<xlsx::Sized> {
    if canceled.get() {
        return None;
    }
    let writer = xlsx::Writer::open(None, columns, false, true).await.ok()?;
    if canceled.get() {
        return None;
    }
    let sql = format!(
        "{} LIMIT {}",
        xlsx::rows_sql(first, columns),
        xlsx::sample_rows(columns.len())
    );
    let written = write_rows(engine, &writer, &sql, &request).await.ok()?;
    Some(written.sized)
}

/// The page's half (`web/src/frame/export.ts`), through the frame's sink.
mod page {
    use super::*;

    fn sink<R>(call: impl FnOnce(&crate::frame::Frame) -> R) -> Option<R> {
        crate::frame::with_sink(call)
    }

    /// Why a page call threw, or its promise was rejected, in its words.
    fn why(error: JsValue) -> String {
        error
            .dyn_ref::<js_sys::Error>()
            .map(|error| String::from(error.message()))
            .or_else(|| error.as_string())
            .unwrap_or_else(|| "the browser refused it".into())
    }

    /// A page call's answer: a throw before it returned and a rejection
    /// alike are its failure.
    async fn settle(promise: Option<Result<js_sys::Promise, JsValue>>) -> Result<JsValue, String> {
        let promise = promise
            .ok_or_else(|| "the page isn't ready".to_owned())?
            .map_err(why)?;
        JsFuture::from(promise).await.map_err(why)
    }

    /// The storage's room; none where the browser gives none.
    pub(super) fn room() -> impl std::future::Future<Output = Option<Storage>> + 'static {
        let promise = sink(|frame| frame.export_room());
        async move {
            let room = settle(promise).await.ok()?;
            if room.is_null() || room.is_undefined() {
                return None;
            }
            let json = js_sys::JSON::stringify(&room).ok().map(String::from)?;
            crate::export::RoomAnswer::read(&json)
                .inspect_err(|why| {
                    web_sys::console::error_1(&JsValue::from_str(&format!(
                        "tycho: the storage's room unread: {why}"
                    )));
                })
                .ok()
        }
    }

    pub(super) fn pickable() -> bool {
        sink(|frame| frame.export_pickable().unwrap_or(false)).unwrap_or(false)
    }

    /// The time now on the visitor's clock, as a download's name holds it.
    pub(super) fn stamp() -> String {
        let now = js_sys::Date::new_0();
        crate::export::stamp(
            [now.get_full_year(), now.get_month() + 1, now.get_date()],
            [now.get_hours(), now.get_minutes(), now.get_seconds()],
        )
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

    /// The bytes downloaded: their size as saved, or why the page threw.
    pub(super) fn save_bytes(
        bytes: &js_sys::Uint8Array,
        save_as: &str,
        mark: bool,
    ) -> Result<u64, String> {
        let saved = sink(|frame| frame.export_save_bytes(bytes, save_as, mark))
            .ok_or_else(|| "the page isn't ready".to_owned())?;
        Ok(saved.map_err(why)? as u64)
    }

    /// Why "Save again" didn't start a download.
    pub(super) enum SaveAgain {
        /// Its stored file is gone: removed by another tab, or no longer
        /// this tab's.
        Gone,
        Failed(String),
    }

    /// "Save again": `Ok` once the page has started its download.
    pub(super) fn save_again(
        stored: &str,
        save_as: &str,
        mark: bool,
    ) -> impl std::future::Future<Output = Result<(), SaveAgain>> + 'static {
        let promise = sink(|frame| frame.export_save_again(stored, save_as, mark));
        async move {
            match settle(promise).await.map_err(SaveAgain::Failed)?.as_bool() {
                Some(true) => Ok(()),
                _ => Err(SaveAgain::Gone),
            }
        }
    }

    /// Removes stored file `stored` and lets its lock go; nothing waits
    /// for it.
    pub(super) fn remove(stored: &str) {
        // It catches its own failures; a throw leaves nothing more to do.
        sink(|frame| drop(frame.export_remove(stored)));
    }

    /// The prompt on leaving, on or off: why not where the page threw.
    pub(super) fn writing(on: bool) -> Result<(), String> {
        sink(|frame| frame.export_writing(on))
            .unwrap_or(Ok(()))
            .map_err(why)
    }
}
