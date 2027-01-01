//! The open file's recovery in the workbench: the machine
//! (`crate::recovery`) is sent what happened to the engine and the file,
//! and what it answers is carried out, in order. Nothing here decides
//! whether a file is recovered, asked about, or closed, nor anything of a
//! view's rows: those are the two machines'. What's left here is what they
//! can't know: what the page holds to open the file again
//! ([`Kept`]), what the queue ran when the stop was heard, and the
//! engine's calls.
//!
//! **A stop is heard once, at its first sign** ([`Workbench::hear_stop`]):
//! the engine's status turning `Stopped`, or the first answer that fails
//! while the engine says it is down (`Engine::is_down`, set before any
//! caller sees its error). From there no failure of that engine reaches a
//! view's rows as an ordinary one ([`Workbench::engine_went_down`], asked
//! before every failed answer is passed on), and none of its tasks'
//! answers does: every task is forgotten when the stop is heard, after
//! the running one is read from the queue.
//!
//! **A correction to how a CSV is read** comes through here too
//! ([`Workbench::read_file_again`]): the file's bytes are checked, the
//! machine hears [`recovery::Event::Correct`], and its effects give the
//! views' rows up on an engine that is up and read the file again. What
//! the read's end means for each view ([`Workbench::take_reread`]) and
//! what its entry says ([`Workbench::read_ended`]) are carried out here;
//! what a view keeps is its controller's and its machine's.
//!
//! The model test's holder is this file's twin
//! (`rows/model/recovering.rs`, `Model::holds`, `Model::refused_down`):
//! a change to when a task is queued again, when the shown view's rows are
//! settled, or what is refused while a view is down goes there first.

use std::collections::VecDeque;

use gpui_kit::*;
use seiza_duckdb::{Engine, EngineStatus};

use super::{About, IngestState, Load, LoadReading, Notice, ShownReader, Workbench};
use crate::chunked::Early;
use crate::opening::{self, Source, What};
use crate::read::Corrections;
use crate::recovery::{self, Opened, Recovery, Shape, State, Why, words};
use crate::task::TaskId;
use crate::views::ViewId;

/// How much of a file's two ends is hashed at its open, and read again
/// before it is opened again: a held `File` keeps its size and its date
/// after its file is rewritten, so only its bytes tell
/// (`docs/DECISIONS.md`, "Scope", 2026-12-04).
const FINGERPRINT_BYTES: f64 = 65_536.0;

/// `most` ms, or lower under a check's `?bench` and `name=` in the URL
/// (never higher).
fn lowered(name: &str, most: u32) -> u32 {
    seiza::url::has_param("bench")
        .then(|| seiza::url::param(name))
        .flatten()
        .and_then(|ms| ms.parse::<u32>().ok())
        .map_or(most, |ms| ms.min(most))
}

/// How long a running task goes unanswered before it and the Engine tab say so:
/// [`recovery::UNANSWERED_MS`], or a check's `?unanswered_ms=` ([`lowered`]).
fn unanswered_ms() -> u32 {
    // Read once: the Engine tab asks every render while a task runs.
    thread_local! {
        static MS: u32 = lowered("unanswered_ms", recovery::UNANSWERED_MS);
    }
    MS.with(|ms| *ms)
}

/// How long a step of the engine's start goes unanswered before the status
/// bar says so: [`recovery::SILENT_START_MS`], or a check's
/// `?silent_start_ms=` ([`lowered`]).
fn silent_start_ms() -> u32 {
    lowered("silent_start_ms", recovery::SILENT_START_MS)
}

/// What the page holds to open the file again.
#[derive(Clone)]
pub(super) struct Kept {
    /// What it was opened as, its address and where it came from with it; a
    /// CSV's corrections are those it was last asked to be read with: what
    /// any read of it from here reads with.
    what: What,
    /// Its handle; none for an address.
    file: Option<web_sys::File>,
    /// Its two ends' hash at its open; none until they're read, or where
    /// they couldn't be (a URL).
    fingerprint: Option<u64>,
    /// Which file was kept, by a count of the files kept: an answer about
    /// one (its hash, a read again's check) is held to it by this, never
    /// by a clock's reading, which two opens in one millisecond share.
    serial: u64,
    /// When its open reached the engine (ms from `timeOrigin`), and how
    /// long that took once it finished: the offer's estimate.
    began: f64,
    took_ms: Option<u32>,
}

/// The stop being recovered from, as the page says it.
struct Stopped {
    /// The task the queue ran, the views whose build it was, and its name
    /// ("the sort by rating").
    blamed: Option<(TaskId, Vec<ViewId>, String)>,
    by_visitor: bool,
    /// The log's entry for it.
    mark: Option<u32>,
}

/// The views' database ended, DuckDB up, as the page says it.
#[derive(Default)]
struct Ended {
    /// The views whose table was being stored, told first.
    views: Vec<ViewId>,
    /// It as its line names it (`words::Ended::storing`).
    storing: Option<String>,
    memory: bool,
    /// The exports that went with their view's rows, in words.
    exports: Option<String>,
}

/// A build whose own table ended the views' database: its task, the views
/// that were to read it, and its name.
pub(super) struct RanOut {
    pub(super) task: TaskId,
    pub(super) views: Vec<ViewId>,
    pub(super) storing: String,
}

/// A CSV being read again: what stops it, the number its tables are named
/// with, and how far it is.
struct Reading {
    stop: crate::chunked::Stop,
    /// The visitor's Stop of a correction's read: it ends after the chunk
    /// it is on, its rows kept.
    halt: std::rc::Rc<std::cell::Cell<bool>>,
    open: u64,
    read: f64,
    bytes: f64,
    /// Its rows so far.
    rows: u64,
}

/// A correction's read, asked: what its end writes and gives back.
struct Correcting {
    /// Its step in the log; none for `undo`'s read.
    entry: Option<u32>,
    /// The view it was asked in.
    view: ViewId,
    /// `undo`'s: the state given back once the file is read.
    undo: Option<crate::log::Target>,
    /// The file's columns before it, for its entry's words.
    columns: Vec<seiza_duckdb::sql::ColumnInfo>,
    /// What it reads differently, in words: the haze's line (Read 4).
    said: String,
    /// The reading it started from, the one on screen: what a read that
    /// replaces it, with no step of its own to ask (`undo`'s), says it
    /// changes from.
    from: Corrections,
}

/// What every view kept of a read again: what each dropped, and each
/// grouping the new types can't write, with why.
#[derive(Default)]
struct Taken {
    lost: Vec<(ViewId, crate::view::Retyped)>,
    unwritable: Vec<(ViewId, String)>,
}

/// A read of the file again, asked by `read`, by `undo` of one, or by
/// "Read the whole file".
pub(super) struct ReadAsked {
    pub(super) corrections: Corrections,
    /// Its step: its command line, its words, and where it came from.
    /// None for `undo`'s read, which adds no entry.
    pub(super) step: Option<(Option<String>, String, crate::log::Origin, f64)>,
    pub(super) undo: Option<crate::log::Target>,
    /// The command it answers in the bar (`Workbench::asking`; 0: none),
    /// once the file's bytes are checked.
    pub(super) ask: u32,
    /// The stopped read's notice it cleared ("Read the whole file"), put
    /// back where an export's question holds it and it's dropped.
    pub(super) replaced: Option<Notice>,
}

/// A Parquet file registered again: its summary, its read counter, and a
/// URL's size and `Last-Modified` as its host now answers.
type Reopened = (
    crate::dataset::FileSummary,
    Option<crate::sources::ReadCounter>,
    Option<(u64, Option<String>)>,
);

/// The file that closed with the engine, for the first screen's line.
struct Closed {
    name: String,
    /// How far its first read was, in percent.
    read: Option<u8>,
    /// The rows it had.
    rows: u64,
    /// Why its read had ended there before the engine stopped.
    early: Option<Early>,
    /// The visitor had stopped it, a correction's read.
    halted: bool,
}

#[derive(Default)]
pub(super) struct Recovering {
    machine: Recovery,
    kept: Option<Kept>,
    /// The engine is down and the machine was told: a stop is heard once.
    heard: bool,
    /// A retry asked before the engine's status said it was down: sent
    /// once it does (the engine's `retry` runs only then).
    retry_due: bool,
    stopped: Option<Stopped>,
    /// The views' database that ended last.
    ended: Ended,
    /// Counts the views' databases, a new one at each start of the engine
    /// and each put back: what a checkpoint says of one is heard only while
    /// it's the one attached (`Workbench::views_ended`).
    base: u64,
    /// A build was let into that database (`recovery::Event::Ended`'s
    /// `kept`).
    kept_in: bool,
    /// It is being put back: no task starts, and an admission waits.
    putting_back: bool,
    /// What the views' rows are built again since.
    since: words::Since,
    reopening: Option<Task<()>>,
    /// A file from a URL being registered again by `reopening`: its way to
    /// give the open up and its name, dropped if the reopen is stopped (the
    /// registration may land after its task is gone).
    reopening_url: Option<(crate::sources::GiveUp, String)>,
    reading: Option<Reading>,
    /// The correction whose read is under way, or was when DuckDB stopped.
    correcting: Option<Correcting>,
    /// What a screen reader is told of a read again, numbered: its start,
    /// then its end (`crate::frame::ReadNews`).
    news: Option<crate::frame::ReadNews>,
    /// The last news was a read's start, its end not said yet.
    news_begun: bool,
    /// Counts the file's reopenings: each registers under a new name
    /// (`-s<n>`).
    reopens: u64,
    /// Counts the files kept: each one's [`Kept::serial`].
    kepts: u64,
    /// A remote file registered again whose host gives no date: what the
    /// notice says after "started again" (`remote::unchecked`).
    unchecked: Option<String>,
    closed: Option<Closed>,
    /// Counts the running task's silence once it is long
    /// (`Workbench::watch_unanswered`).
    unanswered: Option<Task<()>>,
    /// Times the engine's start since it last said something
    /// (`Workbench::start_spoke`).
    silence: Option<Task<()>>,
    /// The events waiting for the one being carried out.
    queue: VecDeque<recovery::Event>,
    draining: bool,
}

impl Recovering {
    pub(super) fn state(&self) -> &State {
        self.machine.state()
    }

    /// A read again's news, a new number each time, the same words or not:
    /// `begun` for its start.
    fn say(&mut self, text: String, begun: bool) {
        let id = self.news.as_ref().map_or(1, |news| news.id + 1);
        self.news = Some(crate::frame::ReadNews { id, text });
        self.news_begun = begun;
    }

    /// The file closes: a read of it begun has no end to say but the
    /// close's own.
    pub(super) fn forget_news_begun(&mut self) {
        self.news_begun = false;
    }

    /// What a screen reader was last told of a read again.
    pub(super) fn news(&self) -> Option<crate::frame::ReadNews> {
        self.news.clone()
    }

    /// The file's recovery is offered or under way: nothing reads the
    /// engine for the open file.
    pub(super) fn mending(&self) -> bool {
        !matches!(self.state(), State::Running | State::Closed(_))
    }

    /// The state's name, for the checks' probe.
    pub(super) fn state_name(&self) -> &'static str {
        match self.state() {
            State::Running => "running",
            State::Stopped(_) => "stopped",
            State::Starting(_) => "starting",
            State::Opening(_) => "opening",
            State::Restoring(_) => "restoring",
            State::Restarting { .. } => "restarting",
            State::Rereading(_) => "rereading",
            State::PuttingBack { .. } => "putting-back",
            State::Closed(_) => "closed",
        }
    }

    /// What a step refused on a view that is down says.
    pub(super) fn refused_words(&self) -> &'static str {
        match self.state() {
            State::Rereading(_) => words::REFUSED_READING,
            State::PuttingBack { .. } => words::REFUSED_PUTTING_BACK,
            State::Stopped(_) => words::refused(true),
            _ => words::refused(false),
        }
    }

    /// The rows the file had when last read whole, while it is read again.
    fn rows_then(&self) -> Option<u64> {
        match self.state() {
            State::Opening(stop) => Some(stop.file.shape.rows).filter(|&rows| rows > 0),
            State::Rereading(Some(file)) => Some(file.shape.rows).filter(|&rows| rows > 0),
            _ => None,
        }
    }

    /// What the open file was opened as, and its handle, where the page has
    /// one: what another sheet of it is opened from.
    pub(super) fn kept_file(&self) -> Option<(What, web_sys::File)> {
        let kept = self.kept.as_ref()?;
        Some((kept.what.clone(), kept.file.clone()?))
    }

    /// The corrections the kept CSV is read with.
    pub(super) fn corrections(&self) -> Corrections {
        match self.kept.as_ref().map(|kept| &kept.what.read) {
            Some(opening::ReadAs::Csv(corrections) | opening::ReadAs::Sheet(_, corrections)) => {
                corrections.clone()
            }
            _ => Corrections::default(),
        }
    }

    /// How far a CSV read again is, 0 to 1: by its rows against its rows
    /// at the first read, else by its bytes.
    fn read_share(&self) -> Option<f64> {
        let reading = self.reading.as_ref()?;
        match self.rows_then() {
            Some(rows) => Some(reading.rows as f64 / rows as f64),
            None => (reading.bytes > 0.0).then_some(reading.read / reading.bytes),
        }
        .map(|share| share.clamp(0.0, 1.0))
    }

    /// The same in percent, for the status bar.
    fn read_percent(&self) -> Option<u8> {
        self.read_share().map(|share| (share * 100.0) as u8)
    }

    /// The bar on the haze, and what's read in words.
    fn progress(&self) -> Option<crate::frame::ProgressView> {
        let share = self.read_share()?;
        let read = match (self.reading.as_ref(), self.rows_then()) {
            (Some(reading), Some(rows)) => words::rows_read(reading.rows.min(rows), rows),
            _ => format!("{}%", (share * 100.0) as u8),
        };
        Some(crate::frame::ProgressView {
            share: share as f32,
            read,
        })
    }
}

/// The engine is starting: loading, or not locked yet.
fn engine_loading(cx: &App) -> bool {
    matches!(
        cx.try_global::<EngineStatus>(),
        None | Some(EngineStatus::Loading)
    )
}

/// The hash of `file`'s first and last [`FINGERPRINT_BYTES`], and its
/// size.
async fn fingerprint(file: &web_sys::File) -> Result<u64, String> {
    use std::hash::{Hash as _, Hasher as _};

    let size = file.size();
    let head = crate::files::read(file, 0.0, size.min(FINGERPRINT_BYTES)).await?;
    let tail = crate::files::read(file, (size - FINGERPRINT_BYTES).max(0.0), size).await?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (size as u64).hash(&mut hasher);
    head.hash(&mut hasher);
    tail.hash(&mut hasher);
    Ok(hasher.finish())
}

/// The file's rows and columns, as the recovery compares them.
fn shape(rows: u64, columns: &[seiza_duckdb::sql::ColumnInfo]) -> Shape {
    Shape {
        rows,
        columns: columns
            .iter()
            .map(|column| (column.name.clone(), column.data_type.clone()))
            .collect(),
    }
}

impl Workbench {
    // What recovery holds.

    /// The kept CSV is read with `corrections` from here.
    pub(super) fn kept_reads(&mut self, corrections: Corrections) {
        self.log.set_reading(corrections.clone());
        if let Some(kept) = &mut self.recovering.kept
            && let opening::ReadAs::Csv(kept) | opening::ReadAs::Sheet(_, kept) =
                &mut kept.what.read
        {
            *kept = corrections;
        }
    }

    /// The file opened as `what` is kept from here, to be opened again: its
    /// handle, and (read now) its two ends' hash.
    pub(super) fn keep(&mut self, what: What, file: Option<web_sys::File>, cx: &mut Context<Self>) {
        self.recovering.kepts += 1;
        let serial = self.recovering.kepts;
        let kept = Kept {
            what,
            file,
            fingerprint: None,
            serial,
            began: seiza::marks::now(),
            took_ms: None,
        };
        if let Some(file) = kept.file.clone() {
            cx.spawn(async move |this, cx| {
                let Ok(read) = fingerprint(&file).await else {
                    return;
                };
                let _ = this.update(cx, |this, _| {
                    // Still this open's: a later one has its own.
                    if let Some(kept) = &mut this.recovering.kept
                        && kept.serial == serial
                    {
                        kept.fingerprint = Some(read);
                    }
                });
            })
            .detach();
        }
        self.recovering.kept = Some(kept);
        self.log.set_reading(self.recovering.corrections());
    }

    /// Whether the bytes of the open file, one from the device, are no
    /// longer those opened: its name, and the read that says so. None where
    /// nothing can tell (a URL, or its first hash not read yet).
    pub(super) fn kept_changed(&self) -> Option<(String, impl Future<Output = bool> + 'static)> {
        let kept = self.recovering.kept.as_ref()?;
        let (before, file) = (kept.fingerprint?, kept.file.clone()?);
        Some((kept.what.name.clone(), async move {
            !fingerprint(&file).await.is_ok_and(|now| now == before)
        }))
    }

    /// The kept file's first open finished: how long it took is the
    /// offer's estimate.
    pub(super) fn first_open_ended(&mut self) {
        if let Some(kept) = &mut self.recovering.kept
            && kept.took_ms.is_none()
        {
            kept.took_ms = Some((seiza::marks::now() - kept.began).max(0.0) as u32);
        }
    }

    /// A file that didn't open: nothing of it is kept to open again.
    pub(super) fn forget_kept(&mut self) {
        self.recovering.kept = None;
    }

    /// The visitor closes the file, or an open takes its place: what was
    /// open goes, what was kept of it is let go, and its recovery, if one
    /// was offered or under way, is given up. A file chosen brings its kept
    /// views back; one opened again from its handle (`again`: after a stop,
    /// "Open it as it is now", or read anew by a correction) keeps those it
    /// has, and a context copied of it noted, so a column's number is refused
    /// as moved where its columns changed (`plan::Numbered`), never as
    /// uncopied.
    pub(super) fn replace_for(&mut self, again: bool, cx: &mut Context<Self>) {
        let noted = if again {
            self.context_columns.take()
        } else {
            self.kept_fresh();
            None
        };
        // Another sheet of the workbook shown opens: this one's views are
        // written down before they go, and its log goes on.
        let within = self
            .opening
            .job()
            .is_some_and(|job| self.sheet_was_asked(job.open()));
        self.leave_sheet(within);
        self.close_current(cx);
        self.sheet_left();
        self.context_columns = noted;
        self.recovering.kept = None;
        self.recovering.closed = None;
        self.recovering.stopped = None;
        self.recovering.correcting = None;
        self.recovering.unchecked = None;
        self.recover(recovery::Event::Replaced, cx);
    }

    // Hearing the engine.

    /// The engine's status changed: ready, failed to load or lock, or
    /// stopped.
    pub(super) fn engine_status(&mut self, cx: &mut Context<Self>) {
        let status = cx.try_global::<EngineStatus>().cloned().unwrap_or_default();
        if !matches!(status, EngineStatus::Loading) {
            self.recovering.silence = None;
        }
        match status {
            EngineStatus::Loading => {}
            EngineStatus::Ready { .. } => {
                // Up: a retry asked of a start as it answered is due no
                // more, or the next stop would start an engine unasked.
                self.recovering.retry_due = false;
                self.recover(recovery::Event::Ready, cx);
            }
            EngineStatus::Failed(_) => {
                if !std::mem::replace(&mut self.recovering.heard, true) {
                    self.opening_event(opening::Event::EngineDown, cx);
                    self.recover(recovery::Event::Unstarted, cx);
                }
            }
            EngineStatus::Stopped(_) => self.hear_stop(cx),
        }
        // A retry asked before the status said the engine was down.
        if self.recovering.retry_due {
            self.start_engine(cx);
        }
    }

    /// The engine's start said something: an event of it
    /// (`crate::engine::Word`), or its wasm all in. From there its next
    /// step has [`recovery::SILENT_START_MS`] to answer before the recovery
    /// hears it went silent. The wasm's own download isn't timed: its
    /// figure in the status bar says how it goes.
    pub(super) fn start_spoke(&mut self, cx: &mut Context<Self>) {
        if self.recovering.machine.silent() {
            self.recover(recovery::Event::Answered, cx);
        }
        let timed = engine_loading(cx) && self.trust.duckdb_in();
        self.recovering.silence = timed.then(|| {
            cx.spawn(async move |this, cx| {
                let after = std::time::Duration::from_millis(silent_start_ms().into());
                cx.background_executor().timer(after).await;
                let _ = this.update(cx, |this, cx| {
                    if engine_loading(cx) {
                        this.recover(recovery::Event::Silent, cx);
                    }
                });
            })
        });
    }

    /// Whether the engine is down, so a failure in hand is its stop's and
    /// never an ordinary one: heard here if it wasn't yet. Asked before
    /// any failed answer is passed on.
    pub(super) fn engine_went_down(&mut self, cx: &mut Context<Self>) -> bool {
        if !cx.global::<Engine>().is_down() {
            return false;
        }
        // An engine that failed to load or lock says so by its status,
        // set with the flag; a stop's status comes an update later.
        let failed = matches!(
            cx.try_global::<EngineStatus>(),
            Some(EngineStatus::Failed(_))
        );
        if !failed {
            self.hear_stop(cx);
        }
        true
    }

    /// Whether a failure of the engine's own, in hand, is a stop's: the
    /// engine is down ([`Workbench::engine_went_down`]), or the failure is
    /// a call the old engine refused as it stopped, answering after the
    /// retry has brought another up. For the file's own reads, which no
    /// job or task guards.
    pub(super) fn failed_by_stop(
        &mut self,
        error: &seiza_duckdb::EngineError,
        cx: &mut Context<Self>,
    ) -> bool {
        self.engine_went_down(cx) || matches!(error, seiza_duckdb::EngineError::Stopped(_))
    }

    /// The engine stopped: told to the recovery once, with what was open
    /// and what the queue ran, read before every task is forgotten.
    fn hear_stop(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.recovering.heard, true) {
            return;
        }
        self.opening_event(opening::Event::EngineDown, cx);
        let file = self.file_now();
        let blamed = self.blamed_now(cx);
        let task = blamed.as_ref().map(|(task, ..)| *task);
        self.forget_tasks(cx);
        // The next worker holds no read-ahead until it registers a URL.
        self.read_ahead = false;
        self.fetching.exported = false;
        // The file being opened again was on the engine that stopped: its
        // task goes with it, never to read into the next engine (its
        // tables went with the old one).
        self.recovering.reopening = None;
        self.recovering.reading = None;
        self.question = None;
        self.spread_ask = None;
        self.summing = None;
        // A stop still being recovered from (the visitor's restart while
        // it was): its entry never says the file is back, so it says why.
        if let Some(mark) = self
            .recovering
            .stopped
            .as_ref()
            .and_then(|stopped| stopped.mark)
        {
            let overtaken = self.stop_words(|stop| stop.mark_overtaken());
            self.log.settle(mark, crate::log::Reply::Answer(overtaken));
        }
        self.holding = Default::default();
        // The next engine attaches the views' database itself.
        self.recovering.base += 1;
        self.recovering.kept_in = false;
        self.recovering.putting_back = false;
        self.clear_notice_about(&[About::Unkept]);
        self.recovering.stopped = Some(Stopped {
            blamed,
            by_visitor: false,
            mark: None,
        });
        // Every ask outstanding goes (a rebuild asks again), and every
        // step's grant; the pages' and the opens' stay.
        self.end_consent(crate::consent::Scope::Stop, cx);
        self.recover(recovery::Event::Stopped { blamed: task, file }, cx);
        // After the views heard it: a blamed build is named from the jobs
        // out (`Workbench::rows_heard`).
        self.rowing.forget_jobs();
    }

    /// What is open, as a stop is told with.
    pub(super) fn file_now(&self) -> recovery::File {
        match &self.load {
            // A CSV still being read, or one whose read stopped partway
            // (at its limit): never read whole, so there is nothing to read
            // again as it was. A re-read would stop at another row, its
            // chunks sized by timing, and the views' rows couldn't be had
            // again; it closes, saying why it stopped. A compressed file
            // that stopped where it's damaged stops there again.
            Load::Open {
                csv: Some(load), ..
            } if !load.to_its_end() => recovery::File::Reading,
            Load::Open { summary, .. } => {
                match self.recovering.kept.as_ref().and_then(|kept| kept.took_ms) {
                    Some(took_ms) => recovery::File::Open(Opened {
                        took_ms,
                        shape: shape(summary.rows, &summary.columns),
                    }),
                    None => recovery::File::Reading,
                }
            }
            // One held for the engine never reached it, and the sample's
            // download isn't the engine's.
            Load::None if self.opening.in_engine() => recovery::File::Reading,
            Load::None => recovery::File::None,
        }
    }

    /// The task the queue runs, the views whose build it is, and its
    /// name. A build its view gave up already (stopping) is no view's.
    fn blamed_now(&self, cx: &App) -> Option<(TaskId, Vec<ViewId>, String)> {
        use crate::task::Kind;

        let task = self.tasks.running()?;
        let views = match task.kind {
            Kind::Group | Kind::AllRows | Kind::Duplicates => vec![task.view],
            // It makes no view's rows: a stop under it rebuilds them, and
            // they read their totals again. An export makes none either:
            // the stop fails it.
            Kind::Totals | Kind::Export => Vec::new(),
            Kind::Filter => self
                .rowing
                .job_of(task.id)
                .filter(|job| {
                    self.machine(task.view).and_then(|machine| machine.job()) == Some(*job)
                })
                .map(|_| vec![task.view])
                .unwrap_or_default(),
            Kind::Sort => {
                let readers = match &task.table {
                    Some(table) => self.copy_readers(table, None, cx),
                    None => vec![task.view],
                };
                readers
                    .into_iter()
                    .filter(|view| {
                        let waits = self
                            .machine(*view)
                            .is_some_and(|machine| machine.job().is_some());
                        let builds = self.view_parts(*view).is_some_and(|(table, _)| {
                            table.read(cx).delegate().building_copy().as_deref()
                                == task.table.as_deref()
                        });
                        waits && builds
                    })
                    .collect()
            }
        };
        Some((task.id, views, task.noun.clone()))
    }

    // The machine.

    /// `event` happened to the engine or the file: the recovery hears it,
    /// and what it answers is carried out, after any event before it.
    pub(crate) fn recover(&mut self, event: recovery::Event, cx: &mut Context<Self>) {
        self.recovering.queue.push_back(event);
        if self.recovering.draining {
            return;
        }
        self.recovering.draining = true;
        while let Some(event) = self.recovering.queue.pop_front() {
            let offered = matches!(self.recovering.state(), State::Stopped(_));
            let effects = self.recovering.machine.handle(event);
            // A refusal said while the visitor was asked is untrue once
            // they've answered.
            if offered && !matches!(self.recovering.state(), State::Stopped(_)) {
                self.clear_notice_about(&[About::Down]);
            }
            for effect in effects {
                self.carry_recovery(effect, cx);
            }
        }
        self.recovering.draining = false;
        self.holds(cx);
        self.publish_views();
        cx.notify();
    }

    fn carry_recovery(&mut self, effect: recovery::Effect, cx: &mut Context<Self>) {
        use recovery::Effect;

        match effect {
            Effect::Retry => {
                crate::targets::gate("retry");
                self.start_engine(cx);
            }
            Effect::StopEngine => {
                crate::targets::gate("stop-engine");
                // The first screen's refusal whose way on this was goes
                // with the press.
                self.opening_event(opening::Event::Restarting, cx);
                cx.global::<Engine>().stop();
            }
            Effect::OpenFile => {
                crate::targets::gate("open-file");
                self.reopen(cx);
            }
            Effect::Lose { blamed } => {
                crate::targets::gate("lose");
                self.lose(blamed, cx);
            }
            Effect::Restore => {
                crate::targets::gate("restore");
                self.restore_views(cx);
                crate::targets::gate("restore:sent");
            }
            Effect::GiveUp => {
                crate::targets::gate("give-up");
                self.give_up(cx);
            }
            Effect::Read => {
                crate::targets::gate("read");
                self.read_corrected(cx);
            }
            Effect::Mark { by_visitor } => {
                crate::targets::gate("mark");
                self.mark_stop(by_visitor);
            }
            Effect::OpenAfresh => {
                crate::targets::gate("open-afresh");
                self.open_afresh(cx);
            }
            Effect::Close { why } => {
                crate::targets::gate("close");
                self.close_stopped(&why, cx);
            }
            Effect::Recovered { blamed, by_visitor } => {
                crate::targets::gate("recovered");
                self.say_recovered(blamed, by_visitor);
            }
            Effect::Empty { ran_out: _ } => {
                crate::targets::gate("empty");
                self.empty_views(cx);
            }
            Effect::PutBack => {
                crate::targets::gate("put-back");
                self.put_back(cx);
            }
            Effect::Emptied { ran_out: _ } => {
                crate::targets::gate("emptied");
                self.say_ended(|ended| ended.notice(), About::Recovered);
            }
            Effect::Unkept => {
                crate::targets::gate("unkept");
                self.say_ended(|ended| ended.unkept(), About::Unkept);
            }
        }
    }

    /// Starts a new engine: the engine's own retry, which runs once its
    /// status says it is down. A stop heard from a failed answer is ahead
    /// of that status by an update, so the retry waits for it.
    fn start_engine(&mut self, cx: &mut Context<Self>) {
        let down = cx
            .try_global::<EngineStatus>()
            .is_some_and(EngineStatus::is_down);
        self.recovering.retry_due = !down;
        if down {
            self.recovering.heard = false;
            seiza_duckdb::retry(cx);
            crate::targets::gate("retry:sent");
        }
    }

    /// Every view's rows hear the engine is gone, `blamed`'s build the
    /// one that was running.
    fn lose(&mut self, blamed: Option<TaskId>, cx: &mut Context<Self>) {
        let before = self.notice.clone();
        let blamed_views: Vec<ViewId> = self
            .recovering
            .stopped
            .as_ref()
            .and_then(|stopped| stopped.blamed.as_ref())
            .filter(|(task, ..)| Some(*task) == blamed)
            .map(|(_, views, _)| views.clone())
            .unwrap_or_default();
        let views: Vec<ViewId> = self
            .views()
            .map(|views| views.list().iter().map(|view| view.id).collect())
            .unwrap_or_default();
        // One Stop of a find, one read of the profile, each of the old
        // engine: nothing of theirs is waited for.
        self.cancel_question();
        for view in views {
            let blames = blamed_views.contains(&view);
            let making = self.machine(view).is_some_and(|machine| machine.making());
            let blamed = blames.then(|| words::BLAMED.to_owned());
            self.rows_event(view, crate::rows::Event::Lost { blamed }, cx);
            // A task's view whose task was the one running has no rows,
            // and says so as where its task fails.
            if blames && making {
                self.task_view_failed(view, words::BLAMED, cx);
            }
        }
        self.recovering.since = words::Since::Stopped;
        // Each table forgot its own; none is found again by a later sort.
        self.copies.forget();
        // The haze says what was running, and the log has the step's
        // reply: the blamed step's failure isn't said over it (the Frame
        // page's "When DuckDB runs out" 1 and 3). What was said before the
        // stop stays, until the recovery's own.
        self.notice = before.map(Notice::settled);
    }

    // The views' database.

    /// The views' database attached now, for a checkpoint about to be sent.
    pub(super) fn views_base(&self) -> u64 {
        self.recovering.base
    }

    /// Whether the views' database is being put back.
    pub(super) fn putting_back(&self) -> bool {
        self.recovering.putting_back
    }

    /// Whether the views have a database to keep their tables in.
    pub(super) fn keeps_views(&self) -> bool {
        self.recovering.machine.keeps()
    }

    /// A build that stores a table is let into it.
    pub(super) fn let_into_views(&mut self) {
        self.recovering.kept_in = true;
    }

    /// A checkpoint ended the views' database, or found it ended, in
    /// DuckDB's words `why`: the recovery hears it, once for each database
    /// (`base`, [`Workbench::views_base`] as the checkpoint was sent).
    /// `ran_out`: the build whose table it was storing, out of the queue
    /// already. Whether it was heard.
    pub(super) fn views_ended(
        &mut self,
        base: u64,
        ran_out: Option<RanOut>,
        why: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if base != self.recovering.base
            || self.recovering.putting_back
            || !self.keeps_views()
            || self.engine_went_down(cx)
        {
            return false;
        }
        let task = ran_out.as_ref().map(|ran_out| ran_out.task);
        let (views, storing) = ran_out
            .map(|ran_out| (ran_out.views, ran_out.storing))
            .unzip();
        self.recovering.ended = Ended {
            views: views.unwrap_or_default(),
            storing,
            memory: crate::chunked::duckdb_out_of_memory(why),
            exports: None,
        };
        let event = recovery::Event::Ended {
            ran_out: task,
            file: self.file_now(),
            kept: self.recovering.kept_in,
        };
        self.recover(event, cx);
        self.recovering.putting_back || !self.keeps_views()
    }

    /// What the views' database's end is said with.
    fn ended_words<T>(&self, say: impl FnOnce(&words::Ended<'_>) -> T) -> T {
        let ended = &self.recovering.ended;
        // One that ran out says so itself, and waits for "Try again".
        let others = self.views().is_some_and(|views| {
            views.list().iter().any(|view| {
                !ended.views.contains(&view.id)
                    && view.payload.machine.rest().is_none()
                    && !view.payload.machine.is_unmade()
                    && self.views_kept(view.id).is_some()
            })
        });
        say(&words::Ended {
            storing: ended.storing.as_deref(),
            memory: ended.memory,
            others,
        })
    }

    /// Every table the views had is gone, DuckDB up: each task that builds
    /// or reads one goes, and every view's rows hear it, those whose own
    /// table was being stored told so. No table of it is named again.
    fn empty_views(&mut self, cx: &mut Context<Self>) {
        // From here to the database put back nothing starts.
        self.recovering.putting_back = true;
        let before = self.notice.clone();
        self.cancel_question();
        self.spread_ask = None;
        self.summing = None;
        let lost = self.exports_of_stored();
        self.empty_tasks();
        let line = self.ended_words(|ended| ended.line());
        // An index or a copy waiting for its turn, or being built, ends
        // before its table's jobs are forgotten.
        for table in self.tables() {
            table.read(cx).delegate().cancel_builds();
        }
        self.copies.empty();
        let views: Vec<ViewId> = self
            .views()
            .map(|views| views.list().iter().map(|view| view.id).collect())
            .unwrap_or_default();
        for view in views {
            let ran_out = self.recovering.ended.views.contains(&view);
            let making = self.machine(view).is_some_and(|machine| machine.making());
            let event = crate::rows::Event::Emptied {
                ran_out: ran_out.then(|| line.clone()),
            };
            self.rows_event(view, event, cx);
            if ran_out && making {
                self.task_unstored(view, &line, cx);
            }
        }
        self.rowing.forget_jobs();
        self.holding = Default::default();
        self.recovering.since = words::Since::Ended {
            memory: self.recovering.ended.memory,
        };
        // One of the file's own rows goes on.
        let names = self.exports_rows_lost(&lost, &line, cx);
        self.recovering.ended.exports = words::exports_lost(&names);
        // The recovery's own notice says it.
        self.notice = before.map(Notice::settled);
    }

    /// The ended database let go of and an empty one attached in its place,
    /// both taken under the lock. A stop, or a start, meanwhile answers
    /// nothing: the new engine attached its own.
    fn put_back(&mut self, cx: &mut Context<Self>) {
        let engine = cx.global::<Engine>().clone();
        let base = self.recovering.base;
        let (_, detached) = engine.query(crate::table::VIEW_DETACH_SQL);
        cx.spawn(async move |this, cx| {
            let back = match detached.keep().await {
                Ok(_) => {
                    let (_, attached) = engine.query(crate::table::VIEW_ATTACH_SQL);
                    attached.keep().await.map(drop)
                }
                Err(why) => Err(why),
            };
            let _ = this.update(cx, |this, cx| {
                if this.recovering.base != base || this.engine_went_down(cx) {
                    return;
                }
                this.recovering.putting_back = false;
                let event = if back.is_ok() {
                    this.recovering.base += 1;
                    this.recovering.kept_in = false;
                    recovery::Event::PutBack
                } else {
                    recovery::Event::NotPutBack
                };
                this.recover(event, cx);
                // What waited in the queue goes on.
                this.start_tasks(cx);
            });
        })
        .detach();
    }

    /// The notice of the views' database's end, `say`'s words, with the
    /// exports that went with it, beside what a load said and what waits on
    /// the visitor; it replaces only what was said of DuckDB before.
    fn say_ended(&mut self, say: impl FnOnce(&words::Ended<'_>) -> String, about: About) {
        let mut text = self.ended_words(say);
        if let Some(exports) = self.recovering.ended.exports.take() {
            text = format!("{text} {exports}");
        }
        self.clear_notice_about(&[About::Down, About::Recovered, About::Unkept]);
        self.say_beside(Notice::new(text.into(), false, about));
    }

    /// The engine and the file are back: every view's rows hear it, the
    /// shown view's built at once, each other's when it is shown.
    fn restore_views(&mut self, cx: &mut Context<Self>) {
        let views: Vec<ViewId> = self
            .views()
            .map(|views| views.list().iter().map(|view| view.id).collect())
            .unwrap_or_default();
        if let Some(mark) = self
            .recovering
            .stopped
            .as_ref()
            .and_then(|stopped| stopped.mark)
        {
            let opened = self.stop_words(|stop| stop.mark_opened());
            self.log.settle(mark, crate::log::Reply::Answer(opened));
        }
        for view in views {
            self.rows_event(view, crate::rows::Event::Restored, cx);
        }
        // A new file the stop came before its first rows were drawn: its
        // kept views come back now.
        self.kept_ready_soon(cx);
    }

    /// The log's entry for the stop: no step, and no way back.
    fn mark_stop(&mut self, by_visitor: bool) {
        if let Some(stopped) = &mut self.recovering.stopped {
            stopped.by_visitor = by_visitor;
        }
        let (words, opening) = self.stop_words(|stop| (stop.mark(), stop.mark_opening()));
        let origin = if by_visitor {
            crate::log::Origin::Click
        } else {
            crate::log::Origin::Tycho
        };
        let entry = self.log.note(
            None,
            words.to_owned(),
            crate::log::Reply::Asking(opening),
            origin,
            crate::log::now(),
        );
        if let Some(stopped) = &mut self.recovering.stopped {
            stopped.mark = Some(entry);
        }
    }

    /// What the stop is said with, read from what the page holds.
    fn stop_words<T>(&self, say: impl FnOnce(&words::Stop<'_>) -> T) -> T {
        let name = match &self.load {
            Load::Open { summary, .. } => summary.name.as_str(),
            Load::None => match (self.opening.job(), self.opening.state()) {
                (Some(job), _) => &job.what().name,
                (None, opening::State::Failed(unopened)) => &unopened.name,
                _ => "the file",
            },
        };
        let stopped = self.recovering.stopped.as_ref();
        // Whose stop it was is the machine's, read from its state while it
        // has one; the holder keeps only what it can't know (the running
        // task's name), and what the notice after says.
        let by_visitor = match self.recovering.state() {
            State::Stopped(stop)
            | State::Starting(stop)
            | State::Opening(stop)
            | State::Restoring(stop)
            | State::PuttingBack {
                recovering: Some(stop),
                ..
            } => stop.by_visitor,
            State::Running
            | State::Restarting { .. }
            | State::Rereading(_)
            | State::PuttingBack { .. }
            | State::Closed(_) => stopped.is_some_and(|stopped| stopped.by_visitor),
        };
        say(&words::Stop {
            file: name,
            views: self.views().map_or(0, |views| views.list().len()),
            running: stopped
                .and_then(|stopped| stopped.blamed.as_ref())
                .map(|(_, _, noun)| noun.as_str()),
            by_visitor,
        })
    }

    /// The file closes with the engine, the first screen saying why. Its
    /// handle is kept: a file found changed is offered as it is now.
    fn close_stopped(&mut self, why: &Why, cx: &mut Context<Self>) {
        // A read again under way, read before the close forgets it.
        let reading = self.recovering.news_begun;
        let name = match &self.load {
            Load::Open { summary, .. } => Some(summary.name.clone()),
            Load::None => self.opening.job().map(|job| job.what().name.clone()),
        };
        let read = match &self.load {
            Load::Open {
                csv: Some(load), ..
            } if *why == Why::FirstRead && load.bytes > 0 => {
                Some((load.read as f64 / load.bytes as f64 * 100.0).min(100.0) as u8)
            }
            _ => None,
        };
        // Read before the close: its read had ended before the engine.
        let (rows, early, halted) = match &self.load {
            Load::Open {
                summary,
                csv: Some(load),
                ..
            } => (summary.rows, load.early, load.halted),
            _ => (0, None, false),
        };
        self.recovering.correcting = None;
        self.opening_event(opening::Event::Closed, cx);
        self.close_current(cx);
        self.notice = None;
        // Its exports went with the file; the first screen says it closed.
        let _ = self.exports_stopped_words();
        self.recovering.stopped = None;
        self.recovering.closed = name.map(|name| Closed {
            name,
            read,
            rows,
            early,
            halted,
        });
        // A read again that ends in the close (it made no rows, or DuckDB
        // stopped twice) is said ended in the first screen's words.
        if reading && let Some(line) = self.closed_line() {
            self.recovering.say(line.text, false);
        }
    }

    /// Running again: the notice says what happened.
    fn say_recovered(&mut self, _blamed: Option<TaskId>, by_visitor: bool) {
        if let Some(stopped) = &mut self.recovering.stopped {
            stopped.by_visitor = by_visitor;
        } else {
            // The visitor's restart with no file: nothing was running.
            self.recovering.stopped = Some(Stopped {
                blamed: None,
                by_visitor,
                mark: None,
            });
        }
        let mut text = self.stop_words(|stop| stop.after());
        // The exports the stop failed, which the notice said until now.
        if let Some(exports) = self.exports_stopped_words() {
            text = format!("{text} {exports}");
        }
        // A remote file whose host gives no date, read again as it is.
        if let Some(unchecked) = self.recovering.unchecked.take() {
            text = format!("{text} {unchecked}");
        }
        // Beside what the file's load said as it came back, and that nothing
        // built can be kept.
        self.clear_notice_where(|notice| !notice.ending && notice.about != About::Unkept);
        self.say_beside(Notice::new(text.into(), false, About::Recovered));
        self.recovering.stopped = None;
    }

    // Opening the file again.

    /// The kept file is opened again: its bytes checked first, then a
    /// Parquet file registered under a new name, a CSV read again whole, a
    /// JSON Lines file too, with the columns its load ended with. The
    /// recovery hears how it ended.
    fn reopen(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = self.recovering.kept.clone() else {
            let why = "its handle wasn't kept".to_owned();
            return self.recover(recovery::Event::Unopened(why), cx);
        };
        let engine = cx.global::<Engine>().clone();
        // A CSV read again gets tables no open has: an old read's late
        // `DROP` names its own schema, never the new one's.
        let open = self.opening.number_again();
        self.recovering.reopens += 1;
        let file_open = self.file_open();
        let reopens = self.recovering.reopens;
        // A URL's registration can be given up, and is if the reopen is
        // stopped (`stop_reopening`). Its name says so (`url-…`), as its
        // first open's, for the page's probe of ungranted queries.
        let address = match &kept.what.source {
            Source::Url(address) => Some(address.href()),
            Source::Device | Source::Sample => None,
        };
        let stem = if address.is_some() { "url" } else { "file" };
        let name = crate::engine::path(&format!("{stem}-{file_open}-s{reopens}.parquet"));
        let give_up = address.as_ref().and_then(|_| crate::sources::GiveUp::new());
        self.recovering.reopening_url = give_up.clone().map(|give_up| (give_up, name.clone()));
        // A JSON Lines file is read again with the columns its load ended
        // with: only a load that ended is read again (`file_now`).
        let lines = match &self.load {
            Load::Open {
                csv: Some(load), ..
            } => load.reading.lines().cloned(),
            _ => None,
        };
        self.recovering.reopening = Some(cx.spawn(async move |this, cx| {
            // The bytes first: a file rewritten since is never built over.
            if let (Some(before), Some(file)) = (kept.fingerprint, &kept.file) {
                let same = fingerprint(file).await.is_ok_and(|now| now == before);
                if !same {
                    let _ = this.update(cx, |this, cx| {
                        this.recover(recovery::Event::Changed, cx);
                    });
                    return;
                }
            }
            let shown = &kept.what.name;
            match (&kept.what.read, kept.file.clone()) {
                (opening::ReadAs::Parquet, file) => {
                    let source = super::opening::source_of(&kept.what, file.as_ref(), give_up);
                    let Some(source) = source else { return };
                    // A footer no larger than the one allowed reads unasked;
                    // a larger one is the file changed (`reopen_footer`).
                    let gate = async |size: u64, length: u64| {
                        this.update(cx, |this, _| match address {
                            Some(address) => this.reopen_footer(address, size, length),
                            // A file of the device's read by range (a
                            // check's): granted at once.
                            None => this.consent.borrow().small(0),
                        })
                        .ok()
                        .flatten()
                    };
                    let sent = crate::dataset::open(&engine, &name, shown, source, gate);
                    crate::targets::gate("open-file:sent");
                    let opened = sent.await.map(|opened| {
                        let summary = crate::dataset::FileSummary::parquet(
                            shown,
                            opened.summary,
                            kept.what.source == Source::Sample,
                        );
                        let facts = opened.remote.map(|(size, facts)| (size, facts.modified));
                        (summary, opened.counter, facts)
                    });
                    let _ = this.update(cx, |this, cx| {
                        this.parquet_reopened(name, opened, cx);
                    });
                }
                (opening::ReadAs::Csv(corrections), Some(file)) => {
                    let read = ReadAs::Csv(corrections.clone());
                    let read = read_again(&this, engine, file, open, read, shown, cx).await;
                    let _ = this.update(cx, |this, cx| this.csv_reread(open, read, cx));
                }
                (opening::ReadAs::JsonLines, Some(file)) => {
                    let Some(reading) = lines else {
                        let why = "its columns weren't kept".to_owned();
                        let _ = this.update(cx, |this, cx| {
                            this.recover(recovery::Event::Unopened(why), cx);
                        });
                        return;
                    };
                    let read = ReadAs::Lines(Box::new(reading));
                    let read = read_again(&this, engine, file, open, read, shown, cx).await;
                    let _ = this.update(cx, |this, cx| this.csv_reread(open, read, cx));
                }
                (opening::ReadAs::Sheet(sheet, corrections), Some(file)) => {
                    let read = ReadAs::Sheet(sheet.clone(), corrections.clone());
                    let read = read_again(&this, engine, file, open, read, shown, cx).await;
                    let _ = this.update(cx, |this, cx| this.csv_reread(open, read, cx));
                }
                // A URL is a Parquet file's.
                (_, None) => {}
            }
        }));
    }

    /// The Parquet file is registered again as `name`, or isn't: every
    /// view's table of its rows reads it there.
    fn parquet_reopened(
        &mut self,
        name: String,
        opened: Result<Reopened, crate::dataset::Unopened>,
        cx: &mut Context<Self>,
    ) {
        use crate::dataset::Unopened;

        // Landed: nothing of it to give up.
        self.recovering.reopening_url = None;
        let (summary, counter, facts) = match opened {
            Ok(opened) => opened,
            // A footer larger than the one allowed: the file changed.
            Err(Unopened::NotNow) => return self.recover(recovery::Event::Changed, cx),
            Err(error) => {
                if !self.engine_went_down(cx) {
                    let why = match error {
                        Unopened::Told(crate::remote::Refused::LetGo) => {
                            "its host stopped answering".to_owned()
                        }
                        Unopened::Engine(error) => error.to_string(),
                        Unopened::Host(refusal) => refusal.to_string(),
                        Unopened::Told(_) => "it isn't the Parquet file it was".to_owned(),
                        Unopened::TooLarge(words) => words,
                        Unopened::NotNow => "its footer is larger than the one allowed".to_owned(),
                    };
                    self.recover(recovery::Event::Unopened(why), cx);
                }
                return;
            }
        };
        // A remote file's size and date against its open's: one changed
        // on its host is never built over, and one whose host gives no
        // date is read as it is, and said.
        let opened_facts = self.remote().and_then(|remote| {
            let (host, name) = (remote.address.host(), remote.address.name());
            Some((remote.facts.clone()?, host, name))
        });
        if let (Some(((size, date), host, file)), Some((now_size, now_date))) =
            (opened_facts, facts)
        {
            match crate::remote::since((size, date.as_deref()), (now_size, now_date.as_deref())) {
                crate::remote::Since::Changed => {
                    drop(cx.global::<Engine>().drop_file(&name));
                    return self.recover(recovery::Event::Changed, cx);
                }
                crate::remote::Since::Unchecked => {
                    self.recovering.unchecked = Some(crate::remote::unchecked(&host, &file));
                }
                crate::remote::Since::Same => {}
            }
        }
        for table in self.tables() {
            table.update(cx, |table, _| {
                if let crate::table::Source::Parquet(parquet) =
                    &mut *table.delegate_mut().query_mut()
                {
                    parquet.set_name(name.clone());
                }
            });
        }
        self.read_counter = counter;
        let limited = self.remote().is_some();
        if limited {
            self.read_ahead = true;
        }
        self.parquet_named(name);
        self.again.reset();
        if limited {
            self.again.limit();
        }
        self.again_wake = None;
        self.again_owed = false;
        let opened = shape(summary.rows, &summary.columns);
        self.recover(recovery::Event::Opened(opened), cx);
    }

    /// The CSV or JSON Lines file is read again into `read`'s tables, or
    /// isn't: every view's table of its rows reads them. A JSON Lines
    /// file whose first chunk doesn't fit its columns is the file changed.
    fn csv_reread(&mut self, open: u64, read: Result<Reread, Unread>, cx: &mut Context<Self>) {
        self.recovering.reading = None;
        let read = match read {
            // Damage met again, as the first read did.
            Ok(read) if read.to_its_end() => read,
            Ok(Reread {
                failed: Some(why), ..
            })
            | Err(Unread::Failed(why)) => {
                if !self.engine_went_down(cx) {
                    // What it read is dropped with it.
                    let engine = cx.global::<Engine>();
                    drop(engine.query(&crate::chunked::drop_sql(open)).1.keep());
                    self.recovering.correcting = None;
                    self.recover(recovery::Event::Unopened(why), cx);
                }
                return;
            }
            Err(Unread::Changed) => {
                if !self.engine_went_down(cx) {
                    let engine = cx.global::<Engine>();
                    drop(engine.query(&crate::chunked::drop_sql(open)).1.keep());
                    self.recover(recovery::Event::Changed, cx);
                }
                return;
            }
            Ok(_) => unreachable!("a read that failed has its reason"),
        };
        // A correction's read the stop interrupted: the file comes back
        // as the correction reads it, each view keeping what it can.
        if matches!(self.recovering.state(), State::Opening(stop) if stop.corrected) {
            let taken = self.take_reread(open, &read, cx);
            let opened = shape(read.chunks.rows(), &read.columns);
            self.recover(recovery::Event::Opened(opened), cx);
            self.read_ended(&read, taken, cx);
            return;
        }
        for table in self.tables() {
            table.update(cx, |table, _| {
                if let source @ crate::table::Source::Chunks(_) =
                    &mut *table.delegate_mut().query_mut()
                {
                    *source = crate::table::Source::Chunks(read.chunks.clone());
                }
            });
        }
        // Its tables are the file's from here: a close drops these.
        if let Load::Open {
            csv: Some(load), ..
        } = &mut self.load
        {
            load.open = open;
        }
        let opened = shape(read.chunks.rows(), &read.columns);
        self.recover(recovery::Event::Opened(opened), cx);
    }

    // A correction to how the CSV is read.

    /// Reads the open CSV again with `asked`'s corrections: `read`'s
    /// step, `undo` of one, or "Read the whole file". Refused while the
    /// file is down, as a step is; a new delimiter or first row opens the
    /// file anew; else the file's two ends are hashed first, where its
    /// first hash is known, and a changed file refuses the read with the
    /// file kept as it is.
    pub(super) fn read_file_again(
        &mut self,
        asked: ReadAsked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(
            self.recovering.state(),
            State::Running | State::Rereading(_)
        ) || cx.global::<Engine>().is_down()
        {
            let refused = self.recovering.refused_words().to_owned();
            return self.say("refused", refused, Vec::new(), false, cx);
        }
        // It stops every task: an export that would stop asks first, as
        // an open does, the bar pointed at the question.
        if self.exporting() {
            if asked.ask != 0 {
                let ask = asked.ask;
                self.say_for(ask, "answer", super::exporting::STOP_IT.into(), false, cx);
            }
            return self.hold_for_export(
                super::exporting::Held::Read {
                    asked: Box::new(asked),
                },
                cx,
            );
        }
        let Some(kept) = self.recovering.kept.clone() else {
            return;
        };
        if !matches!(
            kept.what.read,
            opening::ReadAs::Csv(_) | opening::ReadAs::Sheet(..)
        ) {
            return;
        }
        let reading = crate::read::reading_again(&kept.what.name);
        let ask = asked.ask;
        let anew =
            asked.undo.is_none() && self.recovering.corrections().opens_anew(&asked.corrections);
        let serial = kept.serial;
        let fingerprinted = kept.fingerprint;
        let (what, hashed) = (kept.what, kept.file);
        let file = hashed.clone();
        let _ = window;
        let checked = move |this: &mut Self, cx: &mut Context<Self>| {
            // Still this open's, and still up.
            if this.recovering.kept.as_ref().map(|kept| kept.serial) != Some(serial) {
                return;
            }
            // DuckDB stopped while the bytes were read: refused, as a step.
            if !matches!(
                this.recovering.state(),
                State::Running | State::Rereading(_)
            ) || this.engine_went_down(cx)
            {
                let refused = this.recovering.refused_words().to_owned();
                return this.say_for(ask, "refused", refused, false, cx);
            }
            // Said once the read begins, never before a refusal.
            this.say_for(ask, "done", reading, false, cx);
            if anew {
                match &what.read {
                    // A sheet under another header's row is asked beside the
                    // one shown, which stays if that row names nothing.
                    opening::ReadAs::Sheet(sheet, _) => {
                        let asked = super::sheets::Asked {
                            sheet: sheet.clone(),
                            read: asked.corrections,
                            anew: true,
                            step: asked.step,
                            ask,
                            link: None,
                        };
                        this.open_sheet(asked, cx);
                    }
                    _ => {
                        let read = opening::ReadAs::Csv(asked.corrections);
                        this.open_anew(What { read, ..what }, file, true, cx);
                    }
                }
            } else {
                this.correct(asked, cx);
            }
        };
        let Some(before) = fingerprinted else {
            // Its first hash isn't read yet: skipped, as the recovery
            // skips it.
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, checked);
            });
            return;
        };
        cx.spawn(async move |this, cx| {
            let same = match &hashed {
                Some(file) => fingerprint(file).await.is_ok_and(|now| now == before),
                None => true,
            };
            let _ = this.update(cx, |this, cx| {
                if same {
                    checked(this, cx);
                } else {
                    this.read_refused_changed(serial, ask, cx);
                }
            });
        })
        .detach();
    }

    /// The way back to `target`, an entry of another reading of the open
    /// CSV: whether the file is read as it was then, its state given back
    /// at the read's end as `undo`'s read gives back its own. The latest
    /// press wins: another reading replaces the one under way, and the one
    /// under way goes on, `target` what its end gives back. False where
    /// the file has that reading already.
    pub(super) fn back_by_read(
        &mut self,
        target: &crate::log::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let reading = matches!(self.recovering.state(), State::Rereading(_));
        if !reading && !matches!(self.recovering.state(), State::Running) {
            return false;
        }
        let then = target.view.source.read.clone().unwrap_or_default();
        if then.said_since(&self.recovering.corrections()).is_empty() {
            let under_way = self.recovering.correcting.as_mut().filter(|_| reading);
            let Some(correcting) = under_way else {
                return false;
            };
            correcting.undo = Some(target.clone());
            return true;
        }
        let asked = ReadAsked {
            corrections: then,
            step: None,
            undo: Some(target.clone()),
            ask: 0,
            replaced: None,
        };
        self.read_file_again(asked, window, cx);
        true
    }

    /// The file isn't the one opened: the read is refused, the file kept
    /// as it is.
    fn read_refused_changed(&mut self, serial: u64, ask: u32, cx: &mut Context<Self>) {
        let Some(kept) = self
            .recovering
            .kept
            .as_ref()
            .filter(|kept| kept.serial == serial)
        else {
            return;
        };
        let refusal = crate::read::changed_refusal(&kept.what.name);
        self.log.note(
            None,
            "Read again".into(),
            crate::log::Reply::Error(refusal.clone()),
            crate::log::Origin::Tycho,
            crate::log::now(),
        );
        self.say_for(ask, "refused", refusal.clone(), true, cx);
        self.notice = Some(Notice::new(refusal.into(), true, About::File));
        cx.notify();
    }

    /// The file's bytes are those opened: the read's step is logged in
    /// the view it was asked in, and the recovery hears the correction.
    fn correct(&mut self, asked: ReadAsked, cx: &mut Context<Self>) {
        if !matches!(
            self.recovering.state(),
            State::Running | State::Rereading(_)
        ) || self.engine_went_down(cx)
        {
            return;
        }
        // A stopped read's notice is of the read this one replaces.
        self.clear_notice_about(&[About::ReadStopped]);
        self.clear_notice_about(&[About::Ended]);
        // A read this one replaces never ends: its entry says so and is no
        // step any more, and this read starts from the reading before it,
        // so one `undo` sets back both.
        let replaced = self
            .recovering
            .correcting
            .take()
            .filter(|_| matches!(self.recovering.state(), State::Rereading(_)));
        let mut before = self.recovering.corrections();
        // A read this one replaces started from the reading on screen:
        // `kept_reads` already holds the replaced one's corrections.
        if let Some(replaced) = &replaced {
            before.clone_from(&replaced.from);
        }
        if let Some(entry) = replaced.as_ref().and_then(|replaced| replaced.entry) {
            if let Some(earlier) = self.log.replaced(entry) {
                before = earlier;
            }
            let reply = crate::log::Reply::Answer(crate::read::REPLACED.into());
            self.log.settle(entry, reply);
        }
        let Load::Open {
            summary,
            view,
            views,
            ..
        } = &self.load
        else {
            return;
        };
        let shown = views.current();
        let columns = summary.columns.clone();
        let mut after = (**view).clone();
        let name = summary.name.clone();
        let entry = asked.step.map(|(lines, words, origin, at)| {
            // The view's state with the reading asked: the rest of it is
            // written once the file is read (`Log::reread`), and its rows
            // hear of the step then, counted as they are read now.
            after.set_read(asked.corrections.clone());
            let reply = crate::log::Reply::Asking(crate::read::reading_again(&name));
            let entry = self.log.step(lines, words, reply, origin, at, after.view());
            self.log
                .reads(entry, before.clone(), asked.corrections.clone());
            entry
        });
        // A read this one replaces keeps the columns it started from.
        let columns = replaced.map_or(columns, |replaced| replaced.columns);
        let said = asked.corrections.said_since(&before);
        self.recovering.correcting = Some(Correcting {
            entry,
            view: shown,
            undo: asked.undo,
            columns,
            said,
            from: before,
        });
        self.kept_reads(asked.corrections);
        let file = self.file_now();
        self.recover(recovery::Event::Correct { file }, cx);
    }

    /// A correction gives every view's rows up on an engine that is up:
    /// each task stopped, each table a view built dropped, then each
    /// view's machine told its rows are gone, nothing blamed. Every drop
    /// comes before any view forgets: a copy two views read is dropped
    /// with its last reader, and forgotten it would be left behind.
    fn give_up(&mut self, cx: &mut Context<Self>) {
        let before = self.notice.clone();
        self.cancel_question();
        self.spread_ask = None;
        self.summing = None;
        self.stop_tasks(super::exporting::Closing::Correction, cx);
        for table in self.tables() {
            table.update(cx, |table, _| {
                table.delegate().forget_all();
                table.delegate_mut().view_mut().close();
            });
        }
        let ids: Vec<ViewId> = self
            .views()
            .map(|views| views.list().iter().map(|view| view.id).collect())
            .unwrap_or_default();
        if let Some(views) = self.views() {
            for view in views.list() {
                if let Some(stored) = &view.payload.stored {
                    stored.drop_now();
                }
            }
        }
        for &view in &ids {
            self.rows_event(view, crate::rows::Event::Lost { blamed: None }, cx);
        }
        // Read another way, a row's number may be another row's.
        if let Load::Open { views, .. } = &mut self.load {
            for view in ids {
                if let Some(slot) = views.get_mut(view) {
                    slot.payload.place = None;
                }
            }
        }
        self.copies.forget();
        self.rowing.forget_jobs();
        self.holding = Default::default();
        self.notice = before;
    }

    /// The kept CSV is read again from its start with the corrections
    /// asked, into a new open's number: a read of it still running is
    /// stopped first, and the rows there were are dropped.
    fn read_corrected(&mut self, cx: &mut Context<Self>) {
        let engine = cx.global::<Engine>().clone();
        self.stop_reopening(&engine);
        let Some(kept) = self.recovering.kept.clone() else {
            let why = "its handle wasn't kept".to_owned();
            return self.recover(recovery::Event::Unopened(why), cx);
        };
        let read = match kept.what.read {
            opening::ReadAs::Csv(corrections) => Some(ReadAs::Csv(corrections)),
            opening::ReadAs::Sheet(sheet, corrections) => Some(ReadAs::Sheet(sheet, corrections)),
            _ => None,
        };
        let (Some(read), Some(file)) = (read, kept.file) else {
            return self.recover(recovery::Event::Unopened("it isn't a CSV".into()), cx);
        };
        if let Load::Open {
            csv: Some(load), ..
        } = &mut self.load
        {
            match load.state {
                // Its load's task drops its tables once its query answers.
                IngestState::Loading if !load.rereading => load.stop.stop(&engine),
                // Dropped already, with the read this one replaces.
                IngestState::Loading => {}
                _ => drop(engine.query(&crate::chunked::drop_sql(load.open)).1.keep()),
            }
            load.state = IngestState::Loading;
            load.rereading = true;
            load.halted = false;
            load.met = None;
            load.early = None;
            load.read = 0;
            load.chunks = 0;
            load.started_at = seiza::marks::now();
            load.finished_at = None;
        }
        let begun = self.stop_words(|stop| {
            format!(
                "{} {}",
                crate::read::reading_again(stop.file),
                words::READING_NOTE
            )
        });
        self.recovering.say(begun, true);
        let open = self.opening.number_again();
        self.recovering.reopening = Some(cx.spawn(async move |this, cx| {
            let read = read_again(&this, engine, file, open, read, &kept.what.name, cx).await;
            let read = read.map_err(Unread::why);
            let _ = this.update(cx, |this, cx| this.csv_corrected(open, read, cx));
        }));
        crate::targets::gate("read:sent");
    }

    /// The correction's read ended, whole or part way with rows to keep,
    /// or made none.
    fn csv_corrected(&mut self, open: u64, read: Result<Reread, String>, cx: &mut Context<Self>) {
        self.recovering.reading = None;
        self.recovering.reopening = None;
        let read = match read {
            Ok(read) => read,
            Err(why) => {
                if !self.engine_went_down(cx) {
                    let engine = cx.global::<Engine>();
                    drop(engine.query(&crate::chunked::drop_sql(open)).1.keep());
                    self.recovering.correcting = None;
                    self.recover(recovery::Event::Unopened(why), cx);
                }
                return;
            }
        };
        let taken = self.take_reread(open, &read, cx);
        let opened = shape(read.chunks.rows(), &read.columns);
        self.recover(recovery::Event::Opened(opened), cx);
        self.read_ended(&read, taken, cx);
        // A correction asked while a new file was still being read: its
        // kept views come back once this read ends.
        self.kept_ready_soon(cx);
    }

    /// The file's rows and columns are `read`'s from here, in tables
    /// named with `open`: the file's facts, every view's source and its
    /// table's, and each view of the file's rows retyped, by the rule a
    /// widened column has. What each view dropped. A grouping holds its
    /// own columns and is made again, never retyped; a view whose task
    /// had failed is made again too.
    fn take_reread(&mut self, open: u64, read: &Reread, cx: &mut Context<Self>) -> Taken {
        use crate::view::Of;

        let corrections = read.reading.corrections();
        let rows = read.chunks.rows();
        let whole = read.to_its_end() && !read.halted;
        let Load::Open {
            summary,
            csv: Some(load),
            views,
            ..
        } = &mut self.load
        else {
            return Taken::default();
        };
        summary.rows = rows;
        summary.columns.clone_from(&read.columns);
        load.state = match &read.failed {
            Some(why) => IngestState::Stopped(why.clone().into()),
            None if read.halted => IngestState::Stopped("stopped".into()),
            None => IngestState::Done,
        };
        load.rereading = false;
        load.halted = read.halted;
        load.met = read.met;
        load.early = read.early;
        load.read = read.read as u64;
        load.chunks = read.made;
        load.slowest_ms = read.slowest_ms;
        load.started_at = read.began;
        load.finished_at = Some(seiza::marks::now());
        load.widened.clone_from(&read.widened);
        load.reading = read.reading.clone();
        load.unzipped = read.unzipped;
        load.open = open;
        let ids: Vec<ViewId> = views.list().iter().map(|view| view.id).collect();
        for id in &ids {
            self.made_again_by_read(*id, cx);
        }
        let mut lost = Vec::new();
        for id in ids.clone() {
            let Some((table, controller)) = self.view_parts_mut(id) else {
                continue;
            };
            let grouped = matches!(controller.of(), Some(Of::Grouping(_)));
            controller.set_read(corrections.clone());
            let dropped = if grouped {
                crate::view::Retyped::default()
            } else {
                let dropped = controller.retype(&read.columns);
                if controller.of().is_none() {
                    controller.set_rows(rows);
                }
                dropped
            };
            let calls = controller.calls();
            let chunks = read.chunks.clone();
            table.update(cx, |table, cx| {
                if let source @ crate::table::Source::Chunks(_) =
                    &mut *table.delegate_mut().query_mut()
                {
                    *source = crate::table::Source::Chunks(chunks);
                }
                // The columns' types changed, which resets the table's
                // order: the controller gives it the view back.
                if !grouped {
                    calls.apply(table, cx);
                }
            });
            let event = crate::rows::Event::Reread {
                dropped: dropped.filters.clone(),
            };
            self.rows_event(id, event, cx);
            if !dropped.is_empty() {
                lost.push((id, dropped));
            }
        }
        self.log.set_rows(rows);
        // Nothing read of the columns as they were speaks for them now.
        self.profiling.reread();
        // The line between quick and slow is the last whole read's time.
        if whole && let Some(kept) = &mut self.recovering.kept {
            kept.took_ms = Some((seiza::marks::now() - read.began).max(0.0) as u32);
        }
        // Read once every table has the file's new rows.
        let unwritable = ids
            .into_iter()
            .filter_map(|id| Some((id, self.unwritable(id, cx)?)))
            .collect();
        Taken { lost, unwritable }
    }

    /// After the views heard the file is back: the read's entry says what
    /// changed and what each view lost, a column a chunk made text is
    /// said as a load says it, a stopped read leaves its notice, and
    /// `undo`'s read gives back the state it came from.
    fn read_ended(&mut self, read: &Reread, taken: Taken, cx: &mut Context<Self>) {
        let Taken { lost, unwritable } = taken;
        let Some(correcting) = self.recovering.correcting.take() else {
            return;
        };
        let retyped = crate::read::retyped(&correcting.columns, &read.columns);
        let was = |column: &str| {
            correcting
                .columns
                .iter()
                .find(|info| info.name == column)
                .map(|info| info.data_type.clone())
                .unwrap_or_default()
        };
        let named = |view: ViewId| {
            (view != correcting.view)
                .then(|| self.views()?.get(view).map(|view| view.name.text()))
                .flatten()
        };
        let kept = unwritable
            .into_iter()
            .map(|(view, why)| (named(view), vec![crate::read::Lost::View { why }]));
        let lost: Vec<(Option<String>, Vec<crate::read::Lost>)> = lost
            .into_iter()
            .map(|(view, dropped)| {
                let name = named(view);
                let filters = dropped
                    .filters
                    .iter()
                    .map(|filter| crate::read::Lost::Filter {
                        written: crate::command::filter_written(filter),
                        was: was(&filter.column),
                    });
                let formats = dropped
                    .formats
                    .into_iter()
                    .map(|column| crate::read::Lost::Format { column });
                (name, filters.chain(formats).collect())
            })
            .chain(kept)
            .collect();
        let rows = read.chunks.rows();
        let stopped = (read.halted || read.failed.is_some()).then_some(rows);
        let mut lines = crate::read::read_lines(&retyped, &lost, stopped);
        // A sheet's column read as numbers or as dates: what that emptied.
        if let LoadReading::Sheet { reading } = &read.reading {
            lines.extend(reading.emptied_said(&correcting.from));
        }
        // Its end, `undo`'s read's too: what this read made, or the
        // visitor's Stop as the notice says it.
        let end = if read.halted {
            crate::read::stopped_notice(rows, &retyped)
        } else {
            lines.join(" ")
        };
        self.recovering.say(end, false);
        if let Some(entry) = correcting.entry {
            let state = self
                .view_parts(correcting.view)
                .map(|(_, controller)| controller.view());
            let rows = state.as_ref().map(crate::rows::Rows::of);
            self.log.reread(entry, lines, state);
            // Its view's rows hear of the step now, the file back: it is
            // counted as the rows land.
            if let Some(rows) = rows {
                self.log.settle(entry, crate::log::Reply::Counting);
                let step = crate::rows::Event::Step { entry, rows };
                self.rows_event(correcting.view, step, cx);
            }
        }
        for widened in &read.widened {
            self.say_widened(widened);
        }
        // A sheet's opening's lines are of how it is read now.
        self.sheet_says(!read.halted, true);
        if read.halted {
            let text = crate::read::stopped_notice(rows, &retyped);
            self.notice = Some(Notice::new(text.into(), false, About::ReadStopped));
        } else {
            self.say_end();
        }
        if let Some(target) = correcting.undo {
            let (window, this) = (self.window, cx.entity().downgrade());
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.undo_read_ended(&target, window, cx));
                });
            });
        }
        self.publish_view();
        cx.notify();
    }

    /// The visitor's Stop of a correction's read: it ends after the chunk
    /// it is on, the rows read so far kept, read the new way.
    pub(crate) fn stop_reading(&mut self, cx: &mut Context<Self>) {
        if matches!(self.recovering.state(), State::Rereading(_))
            && let Some(reading) = &self.recovering.reading
        {
            reading.halt.set(true);
            cx.notify();
        }
    }

    /// "Read the whole file", after a read the visitor stopped: the same
    /// reading, from the file's start, a step of the view it's pressed in.
    pub(crate) fn read_whole(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stopped = matches!(
            &self.load,
            Load::Open { csv: Some(load), .. } if matches!(load.state, IngestState::Stopped(_))
        );
        if !stopped || self.refused_down(cx) {
            return;
        }
        let replaced = self.notice.clone();
        self.clear_notice_about(&[About::ReadStopped]);
        let asked = ReadAsked {
            corrections: self.recovering.corrections(),
            step: Some((
                None,
                crate::read::READ_WHOLE.to_owned(),
                crate::log::Origin::Click,
                crate::log::now(),
            )),
            undo: None,
            ask: 0,
            replaced: replaced.filter(|notice| notice.about == About::ReadStopped),
        };
        self.read_file_again(asked, window, cx);
    }

    /// Every view's table, shown or parked.
    pub(super) fn tables(&self) -> Vec<Entity<crate::table::RowTable>> {
        let Some(views) = self.views() else {
            return Vec::new();
        };
        views
            .list()
            .iter()
            .filter_map(|view| Some(self.view_parts(view.id)?.0.clone()))
            .collect()
    }

    /// The file that was in its first read is opened again from its
    /// handle, as a new open: on GPUI's next turn, so what the recovery says
    /// with it ("DuckDB started again") is said before the file is replaced.
    fn open_afresh(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = self.recovering.kept.clone() else {
            return;
        };
        let this = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| {
                this.open_anew(kept.what, kept.file, false, cx);
            });
        });
    }

    // The holder's part, as the model test's has it.

    /// Task `id` started running: from [`recovery::UNANSWERED_MS`] on, its
    /// silence is counted every second while it still runs, for its own
    /// line (`Tasks::set_silent`) and the Engine tab's.
    pub(super) fn watch_unanswered(&mut self, id: TaskId, cx: &mut Context<Self>) {
        self.recovering.unanswered = Some(cx.spawn(async move |this, cx| {
            let after = std::time::Duration::from_millis(unanswered_ms().into());
            cx.background_executor().timer(after).await;
            loop {
                let running = this
                    .update(cx, |this, cx| {
                        let long = unanswered_ms().into();
                        let running = this.tasks.set_silent(id, seiza::marks::now(), long);
                        if running {
                            cx.notify();
                        }
                        running
                    })
                    .unwrap_or(false);
                if !running {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
            }
        }));
    }

    /// The Engine tab's "Restart DuckDB", with a file open.
    pub(super) fn restart_view(&self, cx: &App) -> Option<crate::frame::RestartView> {
        let views = self.views()?;
        let building = self.blamed_now(cx).map(|(_, on, noun)| {
            let view = on
                .first()
                .and_then(|id| views.get(*id))
                .map(|view| view.name.text())
                .unwrap_or_default();
            (noun, view)
        });
        let slow = self
            .recovering
            .kept
            .as_ref()
            .and_then(|kept| Some((kept.what.name.clone(), kept.took_ms?)))
            .filter(|(_, took)| *took >= recovery::SLOW_OPEN_MS);
        // A file not yet read whole is opened afresh, as a new open: its
        // views and the log go with it.
        let afresh = matches!(self.file_now(), recovery::File::Reading);
        let asks = if afresh {
            let name = self.stop_words(|stop| stop.file.to_owned());
            words::restart_ask_afresh(&name)
        } else {
            words::restart_ask(
                building
                    .as_ref()
                    .filter(|(_, view)| !view.is_empty())
                    .map(|(noun, view)| (noun.as_str(), view.as_str())),
                slow.as_ref().map(|(name, took)| (name.as_str(), *took)),
            )
        };
        let starting = matches!(
            self.recovering.state(),
            State::Starting(_) | State::Opening(_) | State::Restarting { .. }
        )
        .then_some(words::RESTARTING);
        // A task stopped and still unanswered keeps its place in the
        // queue: a stuck DuckDB never answers the Stop either.
        let unanswered = self
            .tasks
            .silent()
            .map(|(task, seconds)| words::unanswered(&task.noun, seconds, task.stopping));
        Some(crate::frame::RestartView {
            asks,
            starting,
            unanswered,
        })
    }

    /// The first screen's offer of a file closed as changed on disk.
    pub(super) fn reopen_offer(&self) -> Option<&'static str> {
        if !matches!(
            self.recovering.state(),
            State::Closed(Why::Changed | Why::ChangedOpen)
        ) {
            return None;
        }
        let kept = self.recovering.kept.as_ref()?;
        Some(if kept.file.is_some() { "pick" } else { "fetch" })
    }

    /// "Open it as it is now", for a file from a URL: fetched again, as a
    /// new open. A file from the device is chosen again in the dialog.
    pub(crate) fn open_now(&mut self, cx: &mut Context<Self>) {
        if self.reopen_offer() == Some("fetch") {
            // It exists for a file that changed: its footer asks again
            // past the line (`docs/DECISIONS.md`, "Scope", 2026-12-12, "A
            // footer's allowance covers the same file…").
            if let Some(kept) = &self.recovering.kept
                && let Source::Url(address) = &kept.what.source
            {
                self.consent
                    .borrow_mut()
                    .end(crate::consent::Scope::Open(address.href()));
            }
            self.open_afresh(cx);
            // The offer goes with its press: a second press finds none.
            self.recover(recovery::Event::Replaced, cx);
        }
    }

    /// What view `id` keeps to be built again: "its filter and its sort
    /// are kept" (`words::kept`).
    pub(super) fn views_kept(&self, id: ViewId) -> Option<String> {
        let (_, controller) = self.view_parts(id)?;
        let grouped = matches!(controller.of(), Some(crate::view::Of::Grouping(_)));
        words::kept(
            controller.filters().len(),
            controller.sort().is_some(),
            grouped,
        )
    }

    /// Whether view `id` waits since DuckDB stopped with nothing building
    /// it: no build out for its rows and no task of its own in the queue.
    /// The list's clock and "not rebuilt", and the Engine tab's line.
    pub(super) fn not_rebuilt(&self, id: ViewId) -> bool {
        let Some(view) = self.views().and_then(|views| views.get(id)) else {
            return false;
        };
        let machine = &view.payload.machine;
        let waiting =
            !machine.is_unmade() && (machine.down() || machine.forgot() || view.payload.remaking);
        let building = !machine.down()
            && (machine.job().is_some()
                || self
                    .tasks
                    .list()
                    .iter()
                    .any(|task| task.view == id && !task.stopping));
        waiting && !building
    }

    /// Whether the shown view's rows are being built again since DuckDB
    /// stopped: no table holds the rows it had, and a build is out.
    pub(super) fn shown_rebuilding(&self) -> bool {
        self.views().is_some_and(|views| {
            let machine = &views.shown().payload.machine;
            !machine.down() && machine.forgot() && machine.waits()
        })
    }

    /// What the haze says over the shown view while its rows are built
    /// again.
    pub(super) fn rebuild_view(
        &self,
        tools: &crate::frame::Tools,
    ) -> Option<crate::frame::RestView> {
        // Until the file is back, the recovery's own haze says it.
        if !self.shown_rebuilding() || self.recovery_view().is_some() {
            return None;
        }
        let name = self.views()?.shown().name.text();
        let said = words::rebuilding(
            &name,
            tools.filters.len(),
            tools.sort.is_some(),
            tools.grouped.is_some(),
            self.recovering.since,
        );
        // Its build long unanswered says so, as any task's line does.
        let shown = self.views()?.current();
        let silence = self
            .tasks
            .silence()
            .filter(|(task, _)| task.view == shown)
            .map(|(_, line)| line);
        Some(crate::frame::RestView {
            label: said.label,
            note: silence.unwrap_or(said.note),
        })
    }

    /// A step, an arrow, `undo`, the way back, a new view, or "Try again"
    /// on a shown view that is down is refused whole, before its rows
    /// hear of it, with the notice's line: whether it was.
    pub(super) fn refused_down(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(views) = self.views() else {
            return false;
        };
        let shown = views.current();
        if !views.shown().payload.machine.down() {
            return false;
        }
        let refused = self.recovering.refused_words();
        self.notice = Some(Notice::new(refused.into(), false, About::Down).of(Some(shown)));
        cx.notify();
        true
    }

    /// "Try again", on the shown view's rows that couldn't be built again.
    pub(crate) fn try_again(&mut self, cx: &mut Context<Self>) {
        if self.refused_down(cx) {
            return;
        }
        if let Some(view) = self.views().map(crate::views::Views::current) {
            self.rows_event(view, crate::rows::Event::TryAgain, cx);
        }
    }

    /// After every event of either machine: the shown view whose rows a
    /// task makes again has its task queued; once it no longer waits for
    /// rows the recovery hears they're settled, and the line that refused
    /// a step meanwhile goes.
    pub(super) fn holds(&mut self, cx: &mut Context<Self>) {
        if self.recovering.draining {
            return;
        }
        let Some(views) = self.views() else {
            return;
        };
        let shown = views.current();
        let slot = &views.shown().payload;
        let (down, waits, making) = (
            slot.machine.down(),
            slot.machine.waits(),
            slot.machine.making(),
        );
        // One whose table ran out waits for "Try again".
        if slot.remaking && making && !down && slot.machine.rest().is_none() {
            self.remake(shown, cx);
        }
        if !down && !waits {
            self.clear_notice_about(&[About::Down]);
        }
        if matches!(self.recovering.state(), State::Restoring(_)) && !down && !waits {
            self.recover(recovery::Event::Settled, cx);
        }
    }

    // What the page is told.

    /// The engine's state in the status bar: the engine's own, or, while
    /// the open file's recovery is offered or under way, the recovery's.
    pub(super) fn engine_view(&self, status: &EngineStatus) -> crate::frame::EngineView {
        use crate::frame::EngineView;

        if self.recovering.machine.silent() {
            return EngineView::silent();
        }
        match self.recovering.state() {
            State::Stopped(_) => EngineView::asked(),
            State::Starting(_) | State::Restarting { .. } => {
                EngineView::starting(words::STARTING.into())
            }
            State::Opening(stop) if stop.file.slow() || self.recovering.reading.is_some() => {
                let name = self.stop_words(|stop| stop.file.to_owned());
                EngineView::starting(words::reading_status(&name, self.recovering.read_percent()))
            }
            State::Opening(_) => EngineView::starting(words::STARTING.into()),
            State::Restoring(_)
            | State::Running
            | State::Rereading(_)
            | State::PuttingBack { .. }
            | State::Closed(_) => EngineView::of(status).arriving(self.trust.duckdb_bytes()),
        }
    }

    /// What the shown view's haze says while DuckDB isn't back.
    pub(super) fn recovery_view(&self) -> Option<crate::frame::RecoveryView> {
        let (state, said) = match self.recovering.state() {
            State::Stopped(stop) => {
                let took = stop.file.took_ms;
                ("asked", self.stop_words(|stop| stop.asked(took)))
            }
            State::Opening(stop) if stop.file.slow() => {
                ("reading", self.stop_words(|stop| stop.reading()))
            }
            State::Starting(_) | State::Opening(_) => {
                ("starting", self.stop_words(|stop| stop.starting()))
            }
            // A correction's read, DuckDB up: its line, over Stop.
            State::Rereading(_) => {
                let label = self.stop_words(|stop| crate::read::reading_again(stop.file));
                let note = words::READING_NOTE.to_owned();
                ("correcting", words::Said { label, note })
            }
            // The views' database takes two statements to put back: the view
            // whose table ran out says so already, any other a moment later.
            State::Running
            | State::Restoring(_)
            | State::Restarting { .. }
            | State::PuttingBack { .. }
            | State::Closed(_) => return None,
        };
        let mut progress = self.recovering.progress();
        // A correction's line says what it reads differently (Read 4).
        if state == "correcting"
            && let Some(progress) = &mut progress
        {
            let said = self
                .recovering
                .correcting
                .as_ref()
                .map(|asked| asked.said.as_str());
            if let Some(said) = said.filter(|said| !said.is_empty()) {
                progress.read = format!("{} · {said}", progress.read);
            }
        }
        Some(crate::frame::RecoveryView {
            state,
            label: said.label,
            note: said.note,
            progress,
        })
    }

    /// The first screen's line for the file that closed with the engine.
    pub(super) fn closed_line(&self) -> Option<crate::frame::Line> {
        let State::Closed(why) = self.recovering.state() else {
            return None;
        };
        let closed = self.recovering.closed.as_ref()?;
        let text = match (why, closed.early) {
            (Why::FirstRead, _) if closed.halted => words::closed_stopped(&closed.name),
            (Why::FirstRead, Some(early)) => {
                words::closed_early(&closed.name, early, closed.read, closed.rows)
            }
            _ => words::closed(why, &closed.name, closed.read)?,
        };
        Some(crate::frame::Line {
            text,
            error: !matches!(why, Why::Changed | Why::ChangedOpen),
        })
    }

    /// The shown view's rows that couldn't be built again, in words.
    pub(super) fn rest_view(&self) -> Option<crate::frame::RestView> {
        let views = self.views()?;
        let rest = views.shown().payload.machine.rest()?;
        let name = views.shown().name.text();
        let kept = self.views_kept(views.current());
        let said = match rest {
            crate::rows::Rest::Failed(why) => words::rest(&name, Some(why), kept.as_deref()),
            crate::rows::Rest::Stopped => words::rest(&name, None, kept.as_deref()),
            crate::rows::Rest::RanOut(line) => words::ran_out(line, kept.as_deref()),
            crate::rows::Rest::Unmade(line) => words::ran_out(line, None),
        };
        Some(crate::frame::RestView {
            label: said.label,
            note: said.note,
        })
    }

    /// A CSV read again got this far.
    fn reading_at(&mut self, read: f64, rows: u64, cx: &mut Context<Self>) {
        if let Some(reading) = &mut self.recovering.reading {
            reading.read = read;
            reading.rows += rows;
            cx.notify();
        }
    }

    /// What a close stops of a file being opened again: its task, and a
    /// CSV's read, whose tables go once its query answers.
    pub(super) fn stop_reopening(&mut self, engine: &Engine) {
        self.recovering.reopening = None;
        if let Some((give_up, name)) = self.recovering.reopening_url.take() {
            give_up.now();
            drop(engine.drop_file(&name));
        }
        if let Some(reading) = self.recovering.reading.take() {
            reading.stop.stop(engine);
            drop(
                engine
                    .query(&crate::chunked::drop_sql(reading.open))
                    .1
                    .keep(),
            );
        }
    }
}

/// A chunked file read again: its tables, its columns as its chunks left
/// them, and why it ended early, if it did.
pub(super) struct Reread {
    chunks: crate::chunked::Chunks,
    columns: Vec<seiza_duckdb::sql::ColumnInfo>,
    failed: Option<String>,
    /// How the file itself ended, as the load's
    /// (`crate::workbench::CsvLoad::met`).
    met: Option<crate::chunked::Ended>,
    /// The kind of that why, as the load's.
    early: Option<Early>,
    /// The visitor stopped it: the rows read so far are kept.
    halted: bool,
    /// How it was read: a CSV's, with what its first chunk says of it.
    reading: LoadReading,
    /// A compressed file's, as the load's.
    unzipped: Option<crate::chunked::Unzipped>,
    /// The columns a CSV's chunks made text.
    widened: Vec<crate::read::Widened>,
    /// The file's bytes read, its chunks made, and the slowest, in ms.
    read: f64,
    made: u64,
    slowest_ms: f64,
    /// When it began, ms from `timeOrigin`.
    began: f64,
}

impl Reread {
    /// Read as far as the file can be, as [`CsvLoad::to_its_end`].
    fn to_its_end(&self) -> bool {
        matches!(self.early, None | Some(Early::Cut))
    }
}

/// What a file is read again as: a CSV, with the corrections it is read
/// with, or a JSON Lines file, with the reading its load ended with, its
/// columns fixed from the first chunk on (`crate::jsonl::start_again`).
enum ReadAs {
    Csv(Corrections),
    Lines(Box<crate::jsonl::Reading>),
    /// A workbook's sheet, with the corrections it is read with: its cells
    /// say what they are, so the same file reads the same, and nothing is
    /// fixed.
    Sheet(String, Corrections),
}

/// Why a read again made no rows: the file changed (a JSON Lines file's
/// first chunk holds a key its columns don't), or anything else, in words.
enum Unread {
    Changed,
    Failed(String),
}

impl Unread {
    /// In words, where only a CSV is read (a correction's read).
    fn why(self) -> String {
        match self {
            Self::Changed => "it isn't the file it was".to_owned(),
            Self::Failed(why) => why,
        }
    }
}

impl From<String> for Unread {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// Reads `file` again whole, as its first read did (`read`: a CSV's with
/// its corrections, or a JSON Lines file's with its columns fixed), into
/// tables named with `open`. Nothing of it is shown until it ends: the
/// views wait for all of it.
async fn read_again(
    this: &WeakEntity<Workbench>,
    engine: Engine,
    file: web_sys::File,
    open: u64,
    read: ReadAs,
    name: &str,
    cx: &mut AsyncApp,
) -> Result<Reread, Unread> {
    use crate::chunked::Browser;

    let stop = crate::chunked::Stop::default();
    let halt = std::rc::Rc::new(std::cell::Cell::new(false));
    let bytes = file.size();
    let began = seiza::marks::now();
    let _ = this.update(cx, |this, cx| {
        this.recovering.reading = Some(Reading {
            stop: stop.clone(),
            halt: halt.clone(),
            open,
            read: 0.0,
            bytes,
            rows: 0,
        });
        cx.notify();
    });
    let again = Again {
        open,
        stop: stop.clone(),
        halt,
        began,
    };
    if let ReadAs::Sheet(sheet, corrections) = read {
        let started =
            super::opening::start_sheet(&engine, file, stop, None, open, &sheet, &corrections);
        crate::targets::gate("open-file:sent");
        let (host, started) = started.await.map_err(|error| error.to_string())?;
        return Ok(again.read(this, host, started, cx).await?);
    }
    let host = Browser::of(engine, file, stop).await;
    let read = match read {
        ReadAs::Sheet(..) => unreachable!("read above"),
        ReadAs::Csv(corrections) => {
            let started = crate::csv::start(&host, open, name, corrections);
            crate::targets::gate("open-file:sent");
            let started = started.await.map_err(|error| error.to_string())?;
            again.read(this, host, started, cx).await
        }
        ReadAs::Lines(reading) => {
            let started = crate::jsonl::start_again(&host, open, name, *reading);
            crate::targets::gate("open-file:sent");
            let started = started.await.map_err(|unread| match unread {
                crate::jsonl::Unread::Changed => Unread::Changed,
                crate::jsonl::Unread::Failed(error) => Unread::Failed(error.to_string()),
            })?;
            again.read(this, host, started, cx).await
        }
    };
    Ok(read?)
}

/// A read again under way: the number its tables are named with, what
/// stops it, the visitor's Stop, and when it began.
struct Again {
    open: u64,
    stop: crate::chunked::Stop,
    halt: std::rc::Rc<std::cell::Cell<bool>>,
    began: f64,
}

impl Again {
    /// Every chunk from `started`'s first, read by its format's reader.
    async fn read<R: ShownReader>(
        self,
        this: &WeakEntity<Workbench>,
        host: crate::chunked::Browser,
        (reader, first): (R, crate::chunked::First),
        cx: &mut AsyncApp,
    ) -> Result<Reread, String> {
        use crate::chunked::{Chunks, Ingest};

        let Self {
            open,
            stop,
            halt,
            began,
        } = self;
        let mut ingest = Ingest::new(host, reader, open, first);
        let mut chunks = Chunks::new(ingest.own_names());
        let mut columns = ingest.columns();
        let mut failed = None;
        let mut early = None;
        let mut halted = false;
        let mut widened = Vec::new();
        let (mut read, mut made, mut slowest_ms) = (0.0, 0, 0.0_f64);
        loop {
            match ingest.next().await {
                Some(Ok(chunk)) => {
                    // A sheet's types are its cells', known once its first
                    // rows are read.
                    if chunks.is_empty() && !R::CSV {
                        columns = ingest.columns();
                    }
                    for widening in &chunk.widened {
                        if let Some(column) = columns
                            .iter_mut()
                            .find(|column| column.name == widening.column)
                        {
                            let was = std::mem::replace(
                                &mut column.data_type,
                                widening.data_type.clone(),
                            );
                            if R::CSV {
                                widened.push(crate::read::Widened {
                                    column: widening.column.clone(),
                                    was,
                                    rows: chunks.rows(),
                                    why: widening.why,
                                });
                            }
                        }
                    }
                    let rows = chunk.rows;
                    // The visitor's Stop, once a chunk is in: what was read
                    // is kept. After the last there's nothing left to stop,
                    // only how the file ended to hear.
                    halted = halt.get() && !chunk.last;
                    chunks.take(&chunk);
                    read = chunk.bytes_read;
                    made += 1;
                    slowest_ms = slowest_ms.max(chunk.ms);
                    let _ = this.update(cx, |this, cx| this.reading_at(read, rows, cx));
                }
                Some(Err(error)) => {
                    failed = Some(error.to_string());
                    early = Some(ingest.early(&error));
                    break;
                }
                None => break,
            }
            if stop.stopped() {
                return Err("it was stopped".into());
            }
            if halted {
                // Its rows are gone: why is said, not the visitor's Stop.
                if let Err(error) = ingest.settle().await {
                    halted = false;
                    failed = Some(error.to_string());
                    early = Some(ingest.early(&error));
                }
                break;
            }
        }
        chunks.set_memory(ingest.held());
        if chunks.is_empty() {
            return Err(failed.unwrap_or_else(|| "it has no rows".into()));
        }
        chunks.finish();
        // A JSON Lines file's late columns are its tables' last, as its
        // first load's were.
        columns.extend_from_slice(chunks.late());
        Ok(Reread {
            chunks,
            columns,
            failed,
            met: ingest.met_end(),
            early,
            halted,
            reading: ingest.reader().shown(),
            unzipped: ingest.unzipped(),
            widened,
            read,
            made,
            slowest_ms,
            began,
        })
    }
}
