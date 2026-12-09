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
//! The model test's holder is this file's twin
//! (`rows/model/recovering.rs`, `Model::holds`, `Model::refused_down`):
//! a change to when a task is queued again, when the shown view's rows are
//! settled, or what is refused while a view is down goes there first.

use std::collections::VecDeque;

use gpui_kit::*;
use seiza_duckdb::{Engine, EngineStatus, FileSource};

use super::{About, IngestState, Load, Notice, Workbench};
use crate::recovery::{self, Opened, Recovery, Shape, State, Why, words};
use crate::task::TaskId;
use crate::views::ViewId;

/// How much of a file's two ends is hashed at its open, and read again
/// before it is opened again: a held `File` keeps its size and its date
/// after its file is rewritten, so only its bytes tell
/// (`docs/DECISIONS.md`, "Scope", 2026-12-04).
const FINGERPRINT_BYTES: f64 = 65_536.0;

/// How long a running task goes unanswered before the Engine tab says so:
/// [`recovery::UNANSWERED_MS`], or lower under a check's `?bench` and
/// `?unanswered_ms=` (never higher).
fn unanswered_ms() -> u32 {
    // Read once: the Engine tab asks every render while a task runs.
    thread_local! {
        static MS: u32 = seiza::url::has_param("bench")
            .then(|| seiza::url::param("unanswered_ms"))
            .flatten()
            .and_then(|ms| ms.parse::<u32>().ok())
            .map_or(recovery::UNANSWERED_MS, |ms| ms.min(recovery::UNANSWERED_MS));
    }
    MS.with(|ms| *ms)
}

/// What the page holds to open the file again.
#[derive(Clone)]
pub(super) struct Kept {
    name: SharedString,
    handle: Handle,
    /// The sample, shown as such again.
    sample: bool,
    /// Its two ends' hash at its open; none until they're read, or where
    /// they couldn't be (a URL).
    fingerprint: Option<u64>,
    /// When its open reached the engine (ms from `timeOrigin`), and how
    /// long that took once it finished: the offer's estimate.
    began: f64,
    took_ms: Option<u32>,
}

#[derive(Clone)]
enum Handle {
    Parquet(FileSource),
    Csv(web_sys::File),
}

impl Kept {
    fn file(&self) -> Option<&web_sys::File> {
        match &self.handle {
            Handle::Parquet(FileSource::File(file)) | Handle::Csv(file) => Some(file),
            Handle::Parquet(FileSource::Url(_)) => None,
        }
    }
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

/// A CSV being read again: what stops it, the number its tables are named
/// with, and how far it is.
struct Reading {
    stop: crate::csv::Stop,
    open: u64,
    read: f64,
    bytes: f64,
    /// Its rows so far.
    rows: u64,
}

/// The file that closed with the engine, for the first screen's line.
struct Closed {
    name: SharedString,
    /// How far its first read was, in percent.
    read: Option<u8>,
    /// Its read had stopped there before the engine did: too large to
    /// read whole.
    partial: bool,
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
    reopening: Option<Task<()>>,
    reading: Option<Reading>,
    /// Counts the file's reopenings: each registers under a new name.
    reopens: u64,
    closed: Option<Closed>,
    /// Wakes the page while the running task goes unanswered, so the
    /// Engine tab's line counts on.
    unanswered: Option<Task<()>>,
    /// The events waiting for the one being carried out.
    queue: VecDeque<recovery::Event>,
    draining: bool,
}

impl Recovering {
    pub(super) fn state(&self) -> &State {
        self.machine.state()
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
            State::Closed(_) => "closed",
        }
    }

    /// The rows the file had at its first open, while it is opened again.
    fn rows_then(&self) -> Option<u64> {
        match self.state() {
            State::Opening(stop) => Some(stop.file.shape.rows).filter(|&rows| rows > 0),
            _ => None,
        }
    }

    /// How far a CSV read again is, 0 to 1: by its rows against its rows
    /// at the first read, else by its bytes.
    fn read_share(&self) -> Option<f64> {
        let reading = self.reading.as_ref()?;
        match self.rows_then() {
            Some(rows) => Some(reading.rows as f64 / rows as f64),
            None => (reading.bytes > 0.0).then(|| reading.read / reading.bytes),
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

    /// A number no open has, for the tables of a CSV read again: an old
    /// read's late `DROP` names its own schema, never the new one's.
    fn next_open(&mut self) -> u64 {
        self.reopens += 1;
        (1 << 32) + self.reopens
    }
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

    /// The file chosen is kept from here, to be opened again: its handle,
    /// and (read now) its two ends' hash.
    pub(super) fn keep_parquet(
        &mut self,
        name: SharedString,
        source: FileSource,
        cx: &mut Context<Self>,
    ) {
        self.keep(name, Handle::Parquet(source), cx);
    }

    pub(super) fn keep_csv(
        &mut self,
        name: SharedString,
        file: web_sys::File,
        cx: &mut Context<Self>,
    ) {
        self.keep(name, Handle::Csv(file), cx);
    }

    fn keep(&mut self, name: SharedString, handle: Handle, cx: &mut Context<Self>) {
        let began = seiza::marks::now();
        let kept = Kept {
            name,
            handle,
            sample: false,
            fingerprint: None,
            began,
            took_ms: None,
        };
        if let Some(file) = kept.file().cloned() {
            cx.spawn(async move |this, cx| {
                let Ok(read) = fingerprint(&file).await else {
                    return;
                };
                let _ = this.update(cx, |this, _| {
                    // Still this open's: a later one began later.
                    if let Some(kept) = &mut this.recovering.kept
                        && kept.began == began
                    {
                        kept.fingerprint = Some(read);
                    }
                });
            })
            .detach();
        }
        self.recovering.kept = Some(kept);
    }

    /// The file kept is the sample.
    pub(super) fn kept_is_sample(&mut self) {
        if let Some(kept) = &mut self.recovering.kept {
            kept.sample = true;
        }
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

    /// A file refused once the engine had its first chunk (not UTF-8):
    /// nothing of it is kept to open again.
    pub(super) fn forget_kept(&mut self) {
        self.recovering.kept = None;
    }

    /// The visitor closes the file, or opens another in its place: what
    /// was open goes, what was kept of it is let go, and its recovery, if
    /// one was offered or under way, is given up.
    pub(super) fn replace_current(&mut self, cx: &mut Context<Self>) {
        self.close_current(cx);
        self.recovering.kept = None;
        self.recovering.closed = None;
        self.recovering.stopped = None;
        self.recover(recovery::Event::Replaced, cx);
    }

    /// "Close the file": the offer's, and a slow file's while it's read
    /// again.
    pub(crate) fn close_file(&mut self, cx: &mut Context<Self>) {
        self.replace_current(cx);
        self.notice = None;
        cx.notify();
    }

    // Hearing the engine.

    /// The engine's status changed: ready, failed to load or lock, or
    /// stopped.
    pub(super) fn engine_status(&mut self, cx: &mut Context<Self>) {
        match cx.try_global::<EngineStatus>().cloned().unwrap_or_default() {
            EngineStatus::Loading => {}
            EngineStatus::Ready { .. } => self.recover(recovery::Event::Ready, cx),
            EngineStatus::Failed(_) => {
                if !std::mem::replace(&mut self.recovering.heard, true) {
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
        let file = self.file_now();
        let blamed = self.blamed_now(cx);
        let task = blamed.as_ref().map(|(task, ..)| *task);
        self.forget_tasks();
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
        self.recovering.stopped = Some(Stopped {
            blamed,
            by_visitor: false,
            mark: None,
        });
        self.recover(recovery::Event::Stopped { blamed: task, file }, cx);
        // After the views heard it: a blamed build is named from the jobs
        // out (`Workbench::rows_heard`).
        self.rowing.forget_jobs();
    }

    /// What is open, as a stop is told with.
    pub(super) fn file_now(&self) -> recovery::File {
        match &self.load {
            // A CSV still being read, or one whose read stopped partway
            // (the budget): never read whole, so there is nothing to read
            // again as it was. A re-read would stop at another row, its
            // chunks sized by timing, and the views' rows couldn't be had
            // again; it closes, saying it was too large.
            Load::Open {
                csv: Some(load), ..
            } if load.state != IngestState::Done => recovery::File::Reading,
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
            Load::Opening { downloading, .. } if !downloading && self.held.is_none() => {
                recovery::File::Reading
            }
            _ => recovery::File::None,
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
            // they read their totals again.
            Kind::Totals => Vec::new(),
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
        // Each table forgot its own; none is found again by a later sort.
        self.copies.forget();
        // The haze says what was running, and the log has the step's
        // reply: the blamed step's failure isn't said over it (the Frame
        // page's "When DuckDB runs out" 1 and 3). What was said before the
        // stop stays.
        self.notice = before;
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
            Load::Opening { name, .. } | Load::Failed { name, .. } => name.as_ref(),
            Load::Idle => "the file",
        };
        let stopped = self.recovering.stopped.as_ref();
        // Whose stop it was is the machine's, read from its state while it
        // has one; the holder keeps only what it can't know (the running
        // task's name), and what the notice after says.
        let by_visitor = match self.recovering.state() {
            State::Stopped(stop)
            | State::Starting(stop)
            | State::Opening(stop)
            | State::Restoring(stop) => stop.by_visitor,
            State::Running | State::Restarting { .. } | State::Closed(_) => {
                stopped.is_some_and(|stopped| stopped.by_visitor)
            }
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
        let name = match &self.load {
            Load::Open { summary, .. } => Some(SharedString::from(summary.name.clone())),
            Load::Opening { name, .. } => Some(name.clone()),
            Load::Idle | Load::Failed { .. } => None,
        };
        let read = match &self.load {
            Load::Open {
                csv: Some(load), ..
            } if *why == Why::FirstRead && load.bytes > 0 => {
                Some((load.read as f64 / load.bytes as f64 * 100.0).min(100.0) as u8)
            }
            _ => None,
        };
        // Read before the close: its read had stopped before the engine.
        let partial = matches!(
            &self.load,
            Load::Open { csv: Some(load), .. } if matches!(load.state, IngestState::Stopped(_))
        );
        self.close_current(cx);
        self.notice = None;
        self.recovering.stopped = None;
        self.recovering.closed = name.map(|name| Closed {
            name,
            read,
            partial,
        });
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
        let text = self.stop_words(|stop| stop.after());
        self.notice = Some(Notice::new(text.into(), false, About::Recovered));
        self.recovering.stopped = None;
    }

    // Opening the file again.

    /// The kept file is opened again: its bytes checked first, then a
    /// Parquet file registered under a new name, a CSV read again whole.
    /// The recovery hears how it ended.
    fn reopen(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = self.recovering.kept.clone() else {
            let why = "its handle wasn't kept".to_owned();
            return self.recover(recovery::Event::Unopened(why), cx);
        };
        let engine = cx.global::<Engine>().clone();
        let open = self.recovering.next_open();
        let file_open = self.file_open;
        let reopens = self.recovering.reopens;
        self.recovering.reopening = Some(cx.spawn(async move |this, cx| {
            // The bytes first: a file rewritten since is never built over.
            if let (Some(before), Some(file)) = (kept.fingerprint, kept.file()) {
                let same = fingerprint(file).await.is_ok_and(|now| now == before);
                if !same {
                    let _ = this.update(cx, |this, cx| {
                        this.recover(recovery::Event::Changed, cx);
                    });
                    return;
                }
            }
            match kept.handle {
                Handle::Parquet(source) => {
                    let name = crate::engine::path(&format!("file-{file_open}-s{reopens}.parquet"));
                    let kept_source = source.clone();
                    let sent = crate::dataset::open(&engine, &name, &kept.name, source, |_| {});
                    crate::targets::gate("open-file:sent");
                    let opened = sent.await;
                    let _ = this.update(cx, |this, cx| {
                        this.parquet_reopened(name, kept_source, opened, cx);
                    });
                }
                Handle::Csv(file) => {
                    let read = read_again(&this, engine, file, open, cx).await;
                    let _ = this.update(cx, |this, cx| this.csv_reread(open, read, cx));
                }
            }
        }));
    }

    /// The Parquet file is registered again as `name`, or isn't: every
    /// view's table of its rows reads it there.
    fn parquet_reopened(
        &mut self,
        name: String,
        source: FileSource,
        opened: Result<
            (
                crate::dataset::FileSummary,
                Option<seiza_duckdb::ReadCounter>,
            ),
            seiza_duckdb::EngineError,
        >,
        cx: &mut Context<Self>,
    ) {
        let (summary, counter) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                if !self.engine_went_down(cx) {
                    self.recover(recovery::Event::Unopened(error.to_string()), cx);
                }
                return;
            }
        };
        for table in self.tables() {
            table.update(cx, |table, _| {
                if let crate::table::Source::Parquet(parquet) = table.delegate_mut().query_mut() {
                    parquet.file.set_name(name.clone());
                }
            });
        }
        self.read_counter = counter;
        self.parquet_source = Some((name, source));
        self.reregistered_at = None;
        self.reregistrations = 0;
        self.reregister_later = None;
        let opened = shape(summary.rows, &summary.columns);
        self.recover(recovery::Event::Opened(opened), cx);
    }

    /// The CSV is read again into `read`'s tables, or isn't: every view's
    /// table of its rows reads them.
    fn csv_reread(&mut self, open: u64, read: Result<Reread, String>, cx: &mut Context<Self>) {
        self.recovering.reading = None;
        let read = match read {
            Ok(read) if read.failed.is_none() => read,
            Ok(Reread {
                failed: Some(why), ..
            })
            | Err(why) => {
                if !self.engine_went_down(cx) {
                    // What it read is dropped with it.
                    let engine = cx.global::<Engine>();
                    drop(engine.query(&crate::csv::drop_sql(open)).1);
                    self.recover(recovery::Event::Unopened(why), cx);
                }
                return;
            }
            Ok(_) => unreachable!("a read that failed has its reason"),
        };
        for table in self.tables() {
            table.update(cx, |table, _| {
                if let source @ crate::table::Source::Csv(_) = table.delegate_mut().query_mut() {
                    *source = crate::table::Source::Csv(read.chunks.clone());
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

    /// Every view's table, shown or parked.
    fn tables(&self) -> Vec<Entity<crate::table::RowTable>> {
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
    /// handle, as a new open: with the window, as every open is.
    fn open_afresh(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = self.recovering.kept.clone() else {
            return;
        };
        let open = self.recovering.next_open();
        let (window, this) = (self.window, cx.entity().downgrade());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    let at = seiza::marks::now();
                    match kept.handle {
                        Handle::Parquet(source) => {
                            let name = crate::engine::path(&format!("file-a{open}.parquet"));
                            this.open(kept.name, name, source, at, window, cx);
                            if kept.sample {
                                if let Load::Opening { sample, .. } = &mut this.load {
                                    *sample = true;
                                }
                                this.kept_is_sample();
                            }
                        }
                        Handle::Csv(file) => this.open_csv(kept.name, file, open, at, window, cx),
                    }
                });
            });
        });
    }

    // The holder's part, as the model test's has it.

    /// Task `id` started running: from [`recovery::UNANSWERED_MS`] on, the
    /// page is woken every second while it still runs, for the Engine
    /// tab's line.
    pub(super) fn watch_unanswered(&mut self, id: TaskId, cx: &mut Context<Self>) {
        self.recovering.unanswered = Some(cx.spawn(async move |this, cx| {
            let after = std::time::Duration::from_millis(unanswered_ms().into());
            cx.background_executor().timer(after).await;
            loop {
                let running = this
                    .update(cx, |this, cx| {
                        let running = this.tasks.running().is_some_and(|task| task.id == id);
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
            .and_then(|kept| Some((kept.name.to_string(), kept.took_ms?)))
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
        let unanswered = self.tasks.running().and_then(|task| {
            let since = seiza::marks::now() - task.started?;
            (since >= f64::from(unanswered_ms()))
                .then(|| words::unanswered(&task.noun, (since / 1000.0) as u32, task.stopping))
        });
        Some(crate::frame::RestartView {
            asks,
            starting,
            unanswered,
        })
    }

    /// The first screen's offer of a file closed as changed on disk.
    pub(super) fn reopen_offer(&self) -> Option<&'static str> {
        if !matches!(self.recovering.state(), State::Closed(Why::Changed)) {
            return None;
        }
        let kept = self.recovering.kept.as_ref()?;
        Some(if kept.file().is_some() {
            "pick"
        } else {
            "fetch"
        })
    }

    /// "Open it as it is now", for a file from a URL: fetched again, as a
    /// new open. A file from the device is chosen again in the dialog.
    pub(crate) fn open_now(&mut self, cx: &mut Context<Self>) {
        if self.reopen_offer() == Some("fetch") {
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
        );
        Some(crate::frame::RestView {
            label: said.label,
            note: said.note,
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
        let offered = matches!(self.recovering.state(), State::Stopped(_));
        self.notice =
            Some(Notice::new(words::refused(offered).into(), false, About::Down).of(Some(shown)));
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
        if slot.remaking && making && !down {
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
            State::Restoring(_) | State::Running | State::Closed(_) => EngineView::of(status),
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
            State::Running | State::Restoring(_) | State::Restarting { .. } | State::Closed(_) => {
                return None;
            }
        };
        Some(crate::frame::RecoveryView {
            state,
            label: said.label,
            note: said.note,
            progress: self.recovering.progress(),
        })
    }

    /// The first screen's line for the file that closed with the engine.
    pub(super) fn closed_line(&self) -> Option<crate::frame::Line> {
        let State::Closed(why) = self.recovering.state() else {
            return None;
        };
        let closed = self.recovering.closed.as_ref()?;
        let text = if closed.partial && *why == Why::FirstRead {
            words::closed_partial(&closed.name, closed.read)
        } else {
            words::closed(why, &closed.name, closed.read)?
        };
        Some(crate::frame::Line {
            text,
            error: *why != Why::Changed,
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
        if let Some(reading) = self.recovering.reading.take() {
            reading.stop.stop(engine);
            drop(engine.query(&crate::csv::drop_sql(reading.open)).1);
        }
    }
}

/// A CSV read again: its tables, its columns as its chunks left them, and
/// why it ended early, if it did.
pub(super) struct Reread {
    chunks: crate::csv::Chunks,
    columns: Vec<seiza_duckdb::sql::ColumnInfo>,
    failed: Option<String>,
}

/// Reads `file` again whole, as its first read did (`crate::csv`), into
/// tables named with `open`. Nothing of it is shown until it ends: the
/// views wait for all of it.
async fn read_again(
    this: &WeakEntity<Workbench>,
    engine: Engine,
    file: web_sys::File,
    open: u64,
    cx: &mut AsyncApp,
) -> Result<Reread, String> {
    use crate::csv::{Chunks, Ingest};

    let stop = crate::csv::Stop::default();
    let bytes = file.size();
    let _ = this.update(cx, |this, cx| {
        this.recovering.reading = Some(Reading {
            stop: stop.clone(),
            open,
            read: 0.0,
            bytes,
            rows: 0,
        });
        cx.notify();
    });
    let started = Ingest::start(
        engine,
        file,
        open,
        stop.clone(),
        crate::read::Corrections::default(),
    );
    crate::targets::gate("open-file:sent");
    let mut ingest = started.await.map_err(|error| error.to_string())?;
    let mut chunks = Chunks::new(ingest.row_column());
    let mut columns = ingest.columns().to_vec();
    let mut failed = None;
    loop {
        match ingest.next().await {
            Some(Ok(chunk)) => {
                for widened in &chunk.widened {
                    chunks.widen(widened);
                    if let Some(column) = columns.iter_mut().find(|column| column.name == *widened)
                    {
                        column.data_type = "VARCHAR".into();
                    }
                }
                let rows = chunk.rows;
                chunks.push(chunk.table, chunk.rows);
                chunks.set_memory(chunk.memory);
                let read = chunk.bytes_read;
                let _ = this.update(cx, |this, cx| this.reading_at(read, rows, cx));
            }
            Some(Err(error)) => {
                failed = Some(error.to_string());
                break;
            }
            None => break,
        }
        if stop.stopped() {
            return Err("it was stopped".into());
        }
    }
    if chunks.is_empty() {
        return Err(failed.unwrap_or_else(|| "it has no rows".into()));
    }
    chunks.finish();
    Ok(Reread {
        chunks,
        columns,
        failed,
    })
}
