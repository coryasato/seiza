//! What a stopped engine means for the open file, as one state machine
//! (`docs/DECISIONS.md`, "Scope", 2026-12-04, "…decided at its design
//! session"). Pure: no GPUI, no engine, no clock. Events come in
//! ([`Recovery::handle`]), effects go out as data ([`Effect`]), and whoever
//! holds the machine only carries them out, in order. One for the page,
//! above the open file's views' machines (`crate::rows`); Running is also
//! the page with no file open.
//!
//! The engine crate owns whether DuckDB can take a call (its status, its
//! `retry`); none of that is kept here. This machine hears the engine's
//! status as events and asks for a retry; it never asks whether the worker
//! is alive.
//!
//! # The states
//!
//! - **Running:** as ever.
//! - **Stopped:** the engine is down, the file and its views kept, and the
//!   visitor is asked first ("Read it again", "Close the file"): the
//!   file's first open was slow ([`SLOW_OPEN_MS`]). A quick file's recovery
//!   never rests here: it begins by itself.
//! - **Starting:** a new engine loads and locks.
//! - **Opening:** the file is registered again, a CSV read again whole.
//! - **Restoring:** the file is back; the shown view's rows are being built
//!   again, every other view's when it is shown.
//! - **Restarting:** the visitor's own restart with no file to recover: a
//!   new engine loads, and a file that was still in its first read is
//!   opened afresh once it's ready.
//! - **Rereading:** a correction to how the CSV is read
//!   ([`Event::Correct`]): the engine is up, the views' tables given up,
//!   and the file read again whole with the correction. It holds the
//!   file's last whole read, if it had one: what a stop of DuckDB
//!   recovers from.
//! - **PuttingBack:** the database the views' tables are in ended, the
//!   engine up ([`Event::Ended`]): it is detached and an empty one attached
//!   in its place, nothing building meanwhile. It holds whose table ran
//!   out, and the stop still being recovered from where it was Restoring.
//! - **Closed:** the file is closed, the first screen saying why.
//!
//! Beside the state, whether the engine's start has **gone silent**
//! ([`Recovery::silent`]): a step of it past the wasm's download (DuckDB's
//! opening, its first query, an extension, the lock) has had no answer
//! for [`SILENT_START_MS`]. Nothing is stopped for it: the page says so and
//! offers Retry, which is a stop the visitor makes.
//!
//! And whether the views have **a database to keep their tables in**
//! ([`Recovery::keeps`]): not where the one that ended couldn't be put back,
//! or ended again with nothing stored in it since. The file's own rows are
//! read as ever; every build is refused at its admission until the engine
//! is started again, which the page offers.
//!
//! What the page says while it isn't Running is read from the state
//! ([`Recovery::state`]: what was running, whose stop it was, how long the
//! first open took) and the silence, never kept beside them.
//!
//! # The rules, by event
//!
//! Every event is defined in every state; one with nothing to do returns
//! no effect. Each cell has its test (`rows/tests/recovering.rs`).
//!
//! - **The engine stopped** ([`Event::Stopped`]), reported once a stop,
//!   when it happens. *Running:* with no file open, Closed with nothing
//!   to close ([`Why::Stopped`]). A file still in its first open or its
//!   first read has no open to estimate from, and closes
//!   ([`Why::FirstRead`]). Else every view loses its rows' tables
//!   ([`Effect::Lose`], naming what was running), the log is marked
//!   ([`Effect::Mark`]), and recovery begins by itself, or where the first
//!   open was slow and the visitor wasn't asked already, waits in Stopped.
//!   *Starting, Opening, Restoring, Restarting:* a second stop, one rule:
//!   the file closes ([`Why::Twice`]); from Restoring the views, back on
//!   the engine that stopped, lose its tables first ([`Effect::Lose`]),
//!   so their closing names none of them; Restarting with no file to open
//!   afresh is Closed with nothing to close ([`Why::Stopped`]), a file
//!   held for the engine still held. *Rereading:* the views lost
//!   their tables when the read began, so the log is marked and recovery
//!   begins, or is offered, by the file's last whole read, the file read
//!   with the correction asked and taken with whatever columns it makes
//!   ([`Stop::corrected`]); a file that was never read whole (corrected in
//!   its first load, or after a read that stopped part way) closes
//!   ([`Why::FirstRead`]). *Stopped:* nothing. *Closed:* the reason
//!   becomes the stop's ([`Why::Stopped`]), nothing else. In every state,
//!   the stop the visitor's own Restart made is none of these (below).
//! - **"Restart DuckDB"** ([`Event::Restart`]; the page asks once in place
//!   before it sends it, so recovery asks nothing more) always restarts,
//!   and always says so: a query that never answers can happen in any
//!   state, and a press gets an answer. Wherever an engine is up or
//!   loading (every state but Stopped, and Closed on one that is down) it
//!   is stopped ([`Effect::StopEngine`]) and nothing else happens here:
//!   the stop it makes is reported as any stop is, and that one report
//!   does the rest. With a file opened: nothing blamed, marked as the
//!   visitor's, begun unasked however slow the file; from Starting,
//!   Opening, or Restoring that is recovery started over, never the file
//!   closed, and the shown view's rows in before that stop is reported
//!   say nothing; from Rereading the same, the file read with the
//!   correction. With no file to recover (none open, the file closed, or
//!   one still in its first read or never read whole under a correction,
//!   which the visitor's own restart never closes): Restarting. *Stopped:* the offer's answer: it begins.
//!   *Closed* on an engine that is down: Restarting, with no stop to wait
//!   for (one whose start went silent is stopped first). Each ends in
//!   [`Effect::Recovered`], the notice's "DuckDB started again", or in the
//!   file closed.
//! - **"Read it again"** ([`Event::ReadAgain`]), the offer's press.
//!   *Stopped:* it begins: Starting, [`Effect::Retry`].
//! - **The engine is ready** ([`Event::Ready`], loaded and locked).
//!   *Starting:* Opening, [`Effect::OpenFile`]. *Restarting:* Running,
//!   said ([`Effect::Recovered`]); a file that was in its first read is
//!   opened afresh first ([`Effect::OpenAfresh`]), as a new open is: a
//!   stop during that read closes it, as any first read's does. *Closed*
//!   on an engine that was down: Running, the first screen with nothing
//!   left to say.
//! - **The engine failed to load or lock** ([`Event::Unstarted`]).
//!   *Starting,* and *Restarting* with a file to open afresh: the file
//!   closes ([`Why::Unstarted`]); Retry is the
//!   engine's own. *Running* (the page's first start, or the engine
//!   started for another file as a recovery was given up), and
//!   *Restarting* with none: Closed the
//!   same with nothing to close, a file held for the engine still held,
//!   so Retry and Restart have an engine that is down to start.
//! - **The file is open again** ([`Event::Opened`], its rows and columns).
//!   *Opening:* as they were, or whatever they are after a correction's
//!   read the stop interrupted, Restoring, [`Effect::Restore`] to every
//!   view; other rows or columns, Closed ([`Why::Changed`]). *Rereading:*
//!   the correction's read ended, whole or part way with its rows kept
//!   (the visitor's Stop, a chunk that failed, the load's limit): Running,
//!   [`Effect::Restore`] to every view, whatever its rows and columns:
//!   never [`Why::Changed`].
//! - **A correction to how the CSV is read** ([`Event::Correct`]; the
//!   holder has checked the file's bytes first, and refuses one while the
//!   file is down as it refuses a step). *Running,* a file open or still
//!   in its first read: every view's tables are dropped on the engine,
//!   which is up, and its rows hear they're gone, nothing blamed and the
//!   log unmarked ([`Effect::GiveUp`]); then the file is read again from
//!   its start with the correction ([`Effect::Read`], which stops a first
//!   load still running and drops the rows there were): Rereading. With
//!   no file, nothing. *Rereading:* the read under way is replaced
//!   ([`Effect::Read`]). Every other state: nothing.
//! - **The file changed** ([`Event::Changed`]: a dropped file's first and
//!   last bytes no longer hash as at its open, or it can't be read; a
//!   remote file's size or `Last-Modified` isn't its open's). *Opening,*
//!   found before it's registered again: Closed ([`Why::Changed`]).
//!   *Running,* a remote file's, found as a read that failed registers it
//!   again (the holder sends it only with a file open): Closed
//!   ([`Why::ChangedOpen`]); the engine is up, so the close drops the
//!   views' tables as the visitor's own close does.
//! - **The file couldn't be opened** ([`Event::Unopened`]). *Opening:*
//!   Closed ([`Why::Unopened`]). *Rereading:* the same: its old rows were
//!   given up, and the correction's read made none.
//! - **The shown view's rows are in, or ended** ([`Event::Settled`]:
//!   landed, refused, unmade, stopped). *Restoring:* Running, and the
//!   notice says what happened ([`Effect::Recovered`]).
//! - **Another file is opened, or this one closed by the visitor**
//!   ([`Event::Replaced`]; the offer's "Close the file" is one). *Stopped:*
//!   recovery is given up and the engine still started ([`Effect::Retry`]).
//!   *Starting, Opening, Restoring, Restarting, Rereading:* given up; the
//!   engine is starting or up already. *Closed* on an engine that is up: Running. On one that is
//!   down, nothing: the open is held until Retry's engine is ready.
//! - **The start has gone silent** ([`Event::Silent`]; the holder has the
//!   clock, and sends it only while the engine loads or locks). Wherever
//!   an engine can be starting (*Running*, the page's first start or one
//!   given up for another file; *Starting; Restarting; Closed* on an engine
//!   that was down, Retry pressed): silent, and nothing else. Every other
//!   state has its engine up or none: nothing. Nor while a stop the
//!   visitor asked for isn't reported yet.
//! - **It answered after all** ([`Event::Answered`], a step of the start):
//!   silent no longer, the answer taken as any. So it is at Ready, at
//!   Unstarted, and at a stop. Unstarted also forgets a press whose stop
//!   isn't reported: the start failed first, so there was none to stop.
//! - **Retry** ([`Event::Retry`], the status bar's). On a start gone
//!   silent, a stop the visitor makes, as Restart's
//!   ([`Effect::StopEngine`]), with nothing to ask first; the silence ends
//!   with the press, so a second before the stop is reported does nothing,
//!   and the new start may go silent in its turn. *Starting:* recovery
//!   started over, as a Restart there. *Running, Closed:* Restarting; a
//!   file held for the engine stays held, and opens once it's ready.
//!   *Restarting:* the same again, a file it was to open afresh still so.
//!   From a first start or from Closed nothing is said once DuckDB is up
//!   but the status bar's own "DuckDB ready" (`said` of
//!   [`State::Restarting`]): nothing was open, so nothing came back; a
//!   Restart it started over still says so. Not silent, *Closed* on an
//!   engine that is down: [`Effect::Retry`]; the file is not opened again.
//! - **The views' database ended** ([`Event::Ended`]: a checkpoint of it had
//!   no memory left, and DuckDB gave up every table in it; no stop, and
//!   never marked in the log). *Running* with a file open or still being
//!   read, and *Restoring:* every view's tables are forgotten, none named
//!   again, and the one whose table ran out rests, never built again unasked
//!   ([`Effect::Empty`]); then the database is put back
//!   ([`Effect::PutBack`]): PuttingBack. The file is neither read again nor
//!   closed, however often it happens. Where nothing was stored in it since
//!   it was last put back (`kept`), an empty one had no room either, and
//!   another would have none: nothing is put back, and the views have no
//!   database ([`Effect::Unkept`]), so nothing loops. Where they had none
//!   already, nothing. *PuttingBack:* nothing, it's the same end heard
//!   twice. *Every other state,* and Running with no file: nothing; no view
//!   has a table then, and the next build's admission meets it again.
//! - **It is put back** ([`Event::PutBack`]). *PuttingBack:*
//!   [`Effect::Restore`] to every view, then Running, the notice saying
//!   whose table ran out ([`Effect::Emptied`]); from a recovery,
//!   Restoring again, whose own end says what happened. Any other state (the
//!   file replaced, or DuckDB stopped, meanwhile): nothing.
//! - **It couldn't be put back** ([`Event::NotPutBack`]). *PuttingBack:* the
//!   views have no database, and are restored all the same, since the
//!   file's own rows need none; the notice offers "Restart DuckDB"
//!   ([`Effect::Unkept`]). *Running, Rereading, Closed* on an engine that is
//!   up (another file, meanwhile): the views have none, and nothing else.
//!   Any other: nothing.
//! - **While it is put back** a stop is as one from where it was: from
//!   Running the same rule by the file, from a recovery the second stop's.
//!   So is Restart. Another file, or this one closed: Running. A
//!   correction, and a remote file found changed: nothing (the holder
//!   refuses the first as it refuses a step, and the next read that fails
//!   finds the second again).
//!
//! **What was running** is the holder's to say with the stop: the task the
//! queue ran when the stop was heard, else nothing. It is passed through to
//! the views ([`Effect::Lose`]) and the log, never read here: the words say
//! it was running, never that it stopped DuckDB, and it is not run again.

use crate::task::TaskId;

pub mod words;

/// A first open at least this long, in ms, is slow: the visitor is asked
/// before the file is read again. Every Parquet file timed (to 1 GB) opens
/// in under 1 s and a 17 MB CSV in 2.2 s, all back by themselves; a 170 MB
/// CSV opens in 11 s and is asked (`docs/DECISIONS.md`, "Scope",
/// 2026-12-05, "The line between quick and slow").
pub const SLOW_OPEN_MS: u32 = 3_000;

/// A running task with no answer for at least this long, in ms, is said in
/// the Engine tab, over "Restart DuckDB": a wedge sends no error, and only
/// a restart cures it. Twice the longest honest build on record (about
/// 30 s: a grouping of the 1 GB file, the groupings matrix's largest)
/// (`docs/DECISIONS.md`, "Scope", 2026-12-05).
pub const UNANSWERED_MS: u32 = 60_000;

/// A step of the engine's start, past the download of its wasm, with no
/// answer for this long, in ms, is said in the status bar, with Retry: a
/// stalled start sends no error, and with no file open nothing else could
/// stop it. Longer than the longest honest step on a slow line (Parquet's
/// extension, 575 KiB: about 12 s at 50 KB/s) (`docs/DECISIONS.md`,
/// "Scope", 2026-12-27, "A start that goes silent…").
pub const SILENT_START_MS: u32 = 20_000;

/// What a file's rows and columns were at its open: the same again, or the
/// file changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub rows: u64,
    /// Each column's name and type, in order.
    pub columns: Vec<(String, String)>,
}

/// A file whose first open finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// How long its first open took, in ms: the offer's estimate.
    pub took_ms: u32,
    pub shape: Shape,
}

impl Opened {
    /// The visitor is asked before it's read again.
    pub fn slow(&self) -> bool {
        self.took_ms >= SLOW_OPEN_MS
    }
}

/// A stop being recovered from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// The task the queue ran when the stop was heard.
    pub blamed: Option<TaskId>,
    /// The visitor's own Restart made it.
    pub by_visitor: bool,
    pub file: Opened,
    /// A correction's read was under way: the file comes back with
    /// whatever rows and columns the correction makes.
    pub corrected: bool,
}

/// What was open when the engine stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum File {
    /// No file.
    None,
    /// One still in its first open, or a CSV in its first read.
    Reading,
    /// One whose first open finished.
    Open(Opened),
}

/// Why the file closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// DuckDB stopped again while it was started again.
    Twice,
    /// DuckDB stopped while the file was still in its first read.
    FirstRead,
    /// The file changed since it was opened, found as DuckDB started
    /// again: "Open it as it is now".
    Changed,
    /// The file changed while it was open, found by a later read (a remote
    /// file's): "Open it as it is now".
    ChangedOpen,
    /// It couldn't be opened again, in these words.
    Unopened(String),
    /// The new engine failed to load or lock.
    Unstarted,
    /// DuckDB stopped with no file open.
    Stopped,
}

impl Why {
    /// The engine is down: the first screen offers Retry.
    pub fn engine_down(&self) -> bool {
        matches!(
            self,
            Self::Twice | Self::FirstRead | Self::Unstarted | Self::Stopped
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Running,
    /// Offered: waiting for "Read it again" or "Close the file".
    Stopped(Stop),
    Starting(Stop),
    Opening(Stop),
    Restoring(Stop),
    /// The visitor's restart, with no file to recover. `reopen`: one was
    /// still in its first read, and is opened afresh once the engine is
    /// ready. `said`: the notice says DuckDB started again once it is; not
    /// for Retry on a start gone silent, where nothing was open.
    Restarting {
        reopen: bool,
        said: bool,
    },
    /// A correction's read, the engine up. The file's last whole read,
    /// none where it was never read whole.
    Rereading(Option<Opened>),
    /// The views' database ended and is being put back, the engine up.
    /// `ran_out`: the task whose table ran out. `recovering`: the stop still
    /// being recovered from, where its rebuilds were what ended it.
    PuttingBack {
        ran_out: Option<TaskId>,
        recovering: Option<Stop>,
    },
    Closed(Why),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The engine stopped. `blamed`: the task the queue was running.
    Stopped { blamed: Option<TaskId>, file: File },
    /// "Restart DuckDB", confirmed in place.
    Restart,
    /// The offer's "Read it again".
    ReadAgain,
    /// The engine is loaded and locked.
    Ready,
    /// The engine failed to load or lock.
    Unstarted,
    /// The file is open again, with these rows and columns.
    Opened(Shape),
    /// The file isn't the one opened: found before it's registered again,
    /// or, for a remote file, as a read that failed registers it again.
    Changed,
    /// The file couldn't be opened again, in these words.
    Unopened(String),
    /// The shown view's rows are in, or ended without them.
    Settled,
    /// Another file is opened, or the visitor closed this one.
    Replaced,
    /// The status bar's Retry: on an engine that is down, or a start gone
    /// silent.
    Retry,
    /// A step of the engine's start has had no answer for
    /// [`SILENT_START_MS`].
    Silent,
    /// A step of the engine's start answered.
    Answered,
    /// A correction to how the open CSV is read, its bytes checked.
    /// `file`: what is open, as a stop is told with.
    Correct { file: File },
    /// A checkpoint ended the views' database, every table in it gone, the
    /// engine up. `ran_out`: the task whose table was being stored; none
    /// for a dropped table's, or one an admission met. `file`: what is open,
    /// as a stop is told with. `kept`: a build was let into it since it was
    /// last put back.
    Ended {
        ran_out: Option<TaskId>,
        file: File,
        kept: bool,
    },
    /// The views' database is back, empty.
    PutBack,
    /// It couldn't be detached, or an empty one attached.
    NotPutBack,
}

/// What the holder carries out, in order. A closed list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Start a new engine (the engine's `retry`).
    Retry,
    /// Stop the worker (the bridge's `stop`): its stop is reported as any.
    StopEngine,
    /// Check the kept file's bytes, then register it again under a new
    /// name, or start a CSV's read.
    OpenFile,
    /// Every view's machine hears `rows::Event::Lost`, blamed where the
    /// task was its build.
    Lose { blamed: Option<TaskId> },
    /// Every view's machine hears `rows::Event::Restored`.
    Restore,
    /// A correction's: every view's tables are dropped on the engine,
    /// which is up, every task stopped, and every view's machine hears
    /// `rows::Event::Lost`, nothing blamed.
    GiveUp,
    /// The kept CSV is read again from its start with the corrections
    /// asked, into a new open's number: a read of it still running (its
    /// first load, an earlier correction's) is stopped first, and the
    /// rows there were dropped.
    Read,
    /// The log's entry for the stop: "DuckDB stopped and was started
    /// again", or "Restarted DuckDB".
    Mark { by_visitor: bool },
    /// The file that was in its first read is opened again from its kept
    /// handle as a new open, replacing what was read of it.
    OpenAfresh,
    /// The file closes, the first screen saying why.
    Close { why: Why },
    /// Running again: the notice says what happened ("DuckDB stopped while
    /// *step* was running, and was started again"; for the visitor's own
    /// restart, "DuckDB started again").
    Recovered {
        blamed: Option<TaskId>,
        by_visitor: bool,
    },
    /// The views' database is gone, the engine up: every task that builds in
    /// it goes, and every view's machine hears `rows::Event::Emptied`, those
    /// whose table `ran_out` told so. No table of it is named again.
    Empty { ran_out: Option<TaskId> },
    /// The database is detached and an empty one attached in its place:
    /// answered with [`Event::PutBack`] or [`Event::NotPutBack`].
    PutBack,
    /// The notice says whose table ran out, and that the other views are
    /// built again as they're opened.
    Emptied { ran_out: Option<TaskId> },
    /// The notice says nothing can be built until DuckDB is restarted, and
    /// offers it.
    Unkept,
}

/// The visitor's press that stopped the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    Restart,
    /// Retry, on a start gone silent.
    Retry,
}

/// One file's recovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    state: State,
    /// A press stopped the engine, and its stop isn't reported yet.
    pressed: Option<Press>,
    /// The engine's start has gone silent.
    silent: bool,
    /// The views have no database: it couldn't be put back, or had no room
    /// empty.
    unkept: bool,
}

impl Default for Recovery {
    fn default() -> Self {
        Self::new()
    }
}

impl Recovery {
    pub fn new() -> Self {
        Self {
            state: State::Running,
            pressed: None,
            silent: false,
            unkept: false,
        }
    }

    /// A machine in `state`, for a test of one cell.
    #[cfg(test)]
    pub(crate) fn in_state(state: State) -> Self {
        Self {
            state,
            pressed: None,
            silent: false,
            unkept: false,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// A press's stop isn't reported yet, for the model's test.
    #[cfg(test)]
    pub(crate) fn pressed(&self) -> bool {
        self.pressed.is_some()
    }

    /// The engine's start has gone silent: Retry stops it and starts
    /// another.
    pub fn silent(&self) -> bool {
        self.silent
    }

    /// The views have a database to keep their tables in: else no build is
    /// let in until the engine is started again.
    pub fn keeps(&self) -> bool {
        !self.unkept
    }

    /// The engine is gone, or the file or the views' database isn't back: a
    /// view takes no step.
    pub fn down(&self) -> bool {
        matches!(
            self.state,
            State::Stopped(_)
                | State::Starting(_)
                | State::Opening(_)
                | State::Restarting { .. }
                | State::Rereading(_)
                | State::PuttingBack { .. }
        )
    }

    /// `event` happened. What to carry out, in order.
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        let mut out = Vec::new();
        let state = std::mem::replace(&mut self.state, State::Running);
        // The stop a press made is the next one reported, whatever it
        // meets.
        let pressed = matches!(event, Event::Stopped { .. })
            .then(|| self.pressed.take())
            .flatten();
        let restarted = pressed.is_some();
        // Only Restart promised to say so.
        let says = pressed == Some(Press::Restart);
        let silent = self.silent;
        if matches!(
            event,
            Event::Answered | Event::Ready | Event::Unstarted | Event::Stopped { .. }
        ) {
            self.silent = false;
        }
        // The start failed as it was pressed: no stop of it is reported, so
        // the press ends here, or it would claim the next start's stop.
        if matches!(event, Event::Unstarted) {
            self.pressed = None;
        }
        // A new engine attaches the views' database as it starts.
        if matches!(event, Event::Stopped { .. } | Event::Ready) {
            self.unkept = false;
        }
        // Where it was before the views' database ended: a stop meanwhile is
        // one from there.
        let state = match (state, &event) {
            (State::PuttingBack { recovering, .. }, Event::Stopped { .. }) => {
                recovering.map_or(State::Running, State::Restoring)
            }
            (state, _) => state,
        };
        self.state = match (state, event) {
            // The engine stopped.
            // The visitor's own restart's stop: never a second stop.
            (State::Running, Event::Stopped { file, .. }) if restarted => match file {
                File::Open(file) => lose(None, true, file, false, &mut out),
                File::Reading => restart(true, says, &mut out),
                File::None => restart(false, says, &mut out),
            },
            (
                State::Starting(stop) | State::Opening(stop) | State::Restoring(stop),
                Event::Stopped { .. },
            ) if restarted => lose(None, true, stop.file, stop.corrected, &mut out),
            (State::Restarting { reopen, said }, Event::Stopped { .. }) if restarted => {
                restart(reopen, said || says, &mut out)
            }
            (State::Rereading(file), Event::Stopped { .. }) if restarted => match file {
                Some(file) => marked(None, true, file, true, &mut out),
                None => restart(true, says, &mut out),
            },
            (State::Closed(_), Event::Stopped { .. }) if restarted => {
                restart(false, says, &mut out)
            }

            (State::Running, Event::Stopped { blamed, file }) => match file {
                File::Open(file) => lose(blamed, false, file, false, &mut out),
                File::Reading => close(Why::FirstRead, &mut out),
                File::None => State::Closed(Why::Stopped),
            },
            // The views were back on the engine that stopped: its tables
            // are forgotten first, so the close drops none of them.
            (State::Restoring(_), Event::Stopped { .. }) => {
                out.push(Effect::Lose { blamed: None });
                close(Why::Twice, &mut out)
            }
            // Nothing of its own to close: a file chosen meanwhile is held
            // for the engine still, as on the page's first start.
            (State::Restarting { reopen: false, .. }, Event::Stopped { .. }) => {
                State::Closed(Why::Stopped)
            }
            (
                State::Starting(_) | State::Opening(_) | State::Restarting { .. },
                Event::Stopped { .. },
            ) => close(Why::Twice, &mut out),
            // The views lost their tables when the read began.
            (State::Rereading(file), Event::Stopped { .. }) => match file {
                Some(file) => marked(None, false, file, true, &mut out),
                None => close(Why::FirstRead, &mut out),
            },
            (State::Closed(_), Event::Stopped { .. }) => State::Closed(Why::Stopped),

            // A correction: the old rows given up, the file read again.
            (State::Running, Event::Correct { file }) => match file {
                File::None => State::Running,
                file => {
                    out.push(Effect::GiveUp);
                    out.push(Effect::Read);
                    State::Rereading(match file {
                        File::Open(file) => Some(file),
                        _ => None,
                    })
                }
            },
            (State::Rereading(file), Event::Correct { .. }) => {
                out.push(Effect::Read);
                State::Rereading(file)
            }
            (State::Rereading(_), Event::Opened(_)) => {
                out.push(Effect::Restore);
                State::Running
            }
            (State::Rereading(_), Event::Unopened(why)) => close(Why::Unopened(why), &mut out),

            // The views' database ended, the engine up.
            (
                state @ (State::Running | State::Restoring(_)),
                Event::Ended {
                    ran_out,
                    file,
                    kept,
                },
            ) if file != File::None && !self.unkept => {
                if kept {
                    out.push(Effect::Empty { ran_out });
                    out.push(Effect::PutBack);
                    State::PuttingBack {
                        ran_out,
                        recovering: match state {
                            State::Restoring(stop) => Some(stop),
                            _ => None,
                        },
                    }
                } else {
                    self.unkept = true;
                    out.push(Effect::Unkept);
                    state
                }
            }
            (
                State::PuttingBack {
                    ran_out,
                    recovering,
                },
                Event::PutBack,
            ) => {
                out.push(Effect::Restore);
                match recovering {
                    // Its own end says what happened.
                    Some(stop) => State::Restoring(stop),
                    None => {
                        out.push(Effect::Emptied { ran_out });
                        State::Running
                    }
                }
            }
            (State::PuttingBack { recovering, .. }, Event::NotPutBack) => {
                self.unkept = true;
                out.push(Effect::Restore);
                out.push(Effect::Unkept);
                recovering.map_or(State::Running, State::Restoring)
            }
            (state @ (State::Running | State::Rereading(_)), Event::NotPutBack) => {
                self.unkept = true;
                state
            }
            (State::Closed(why), Event::NotPutBack) if !why.engine_down() => {
                self.unkept = true;
                State::Closed(why)
            }

            // The engine's start, gone silent.
            (
                state @ (State::Running | State::Starting(_) | State::Restarting { .. }),
                Event::Silent,
            ) if self.pressed.is_none() => {
                self.silent = true;
                state
            }
            (State::Closed(why), Event::Silent) if why.engine_down() && self.pressed.is_none() => {
                self.silent = true;
                State::Closed(why)
            }
            (state, Event::Retry) if silent => self.stop(Press::Retry, state, &mut out),

            // Restart DuckDB: always, from anywhere.
            (State::Stopped(stop), Event::Restart | Event::ReadAgain) => begin(stop, &mut out),
            (State::Closed(why), Event::Restart) if why.engine_down() && !silent => {
                restart(false, true, &mut out)
            }
            (state, Event::Restart) => self.stop(Press::Restart, state, &mut out),

            (State::Restarting { reopen, said }, Event::Ready) => {
                if reopen {
                    out.push(Effect::OpenAfresh);
                }
                if said {
                    out.push(Effect::Recovered {
                        blamed: None,
                        by_visitor: true,
                    });
                }
                State::Running
            }
            (State::Restarting { reopen: false, .. }, Event::Unstarted) => {
                State::Closed(Why::Unstarted)
            }
            (State::Restarting { .. }, Event::Unstarted) => close(Why::Unstarted, &mut out),

            (State::Starting(stop), Event::Ready) => {
                out.push(Effect::OpenFile);
                State::Opening(stop)
            }
            (State::Closed(why), Event::Ready) if why.engine_down() => State::Running,
            (State::Starting(_), Event::Unstarted) => close(Why::Unstarted, &mut out),
            // No recovery under way (the page's first start, or one given
            // up for another file): nothing to close, and a file held for
            // the engine stays held.
            (State::Running, Event::Unstarted) => State::Closed(Why::Unstarted),

            (State::Opening(stop), Event::Opened(shape)) => {
                if stop.corrected || shape == stop.file.shape {
                    out.push(Effect::Restore);
                    State::Restoring(stop)
                } else {
                    close(Why::Changed, &mut out)
                }
            }
            (State::Opening(_), Event::Changed) => close(Why::Changed, &mut out),
            (State::Running, Event::Changed) => close(Why::ChangedOpen, &mut out),
            (State::Opening(_), Event::Unopened(why)) => close(Why::Unopened(why), &mut out),

            // A Restart's stop is on its way: nothing is said to be back.
            (State::Restoring(stop), Event::Settled) if self.pressed.is_some() => {
                State::Restoring(stop)
            }
            (State::Restoring(stop), Event::Settled) => {
                out.push(Effect::Recovered {
                    blamed: stop.blamed,
                    by_visitor: stop.by_visitor,
                });
                State::Running
            }

            // Another file, or this one closed by the visitor.
            (State::Stopped(_), Event::Replaced) => {
                out.push(Effect::Retry);
                State::Running
            }
            (
                State::Starting(_)
                | State::Opening(_)
                | State::Restoring(_)
                | State::Restarting { .. }
                | State::Rereading(_)
                | State::PuttingBack { .. },
                Event::Replaced,
            ) => State::Running,
            (State::Closed(why), Event::Replaced) if !why.engine_down() => State::Running,

            (State::Closed(why), Event::Retry) if why.engine_down() => {
                out.push(Effect::Retry);
                State::Closed(why)
            }

            // Every other cell: nothing.
            (state, _) => state,
        };
        out
    }

    /// `press` stops the engine; the stop's report does the rest.
    fn stop(&mut self, press: Press, state: State, out: &mut Vec<Effect>) -> State {
        // Restart promised to say so: a Retry after it takes nothing back.
        if self.pressed != Some(Press::Restart) {
            self.pressed = Some(press);
        }
        self.silent = false;
        out.push(Effect::StopEngine);
        state
    }
}

/// The views lose their tables and the log is marked; then recovery
/// begins, or is offered where the file is slow to read and the visitor
/// wasn't asked. `corrected`: the recovery started over was a correction's
/// read's.
fn lose(
    blamed: Option<TaskId>,
    by_visitor: bool,
    file: Opened,
    corrected: bool,
    out: &mut Vec<Effect>,
) -> State {
    out.push(Effect::Lose { blamed });
    marked(blamed, by_visitor, file, corrected, out)
}

/// The log is marked; then recovery begins, or is offered. `corrected`: a
/// correction's read was under way, so the file comes back as it reads.
fn marked(
    blamed: Option<TaskId>,
    by_visitor: bool,
    file: Opened,
    corrected: bool,
    out: &mut Vec<Effect>,
) -> State {
    out.push(Effect::Mark { by_visitor });
    let offered = file.slow() && !by_visitor;
    let stop = Stop {
        blamed,
        by_visitor,
        file,
        corrected,
    };
    if offered {
        State::Stopped(stop)
    } else {
        begin(stop, out)
    }
}

fn begin(stop: Stop, out: &mut Vec<Effect>) -> State {
    out.push(Effect::Retry);
    State::Starting(stop)
}

/// The visitor's restart with no file to recover.
fn restart(reopen: bool, said: bool, out: &mut Vec<Effect>) -> State {
    out.push(Effect::Retry);
    State::Restarting { reopen, said }
}

fn close(why: Why, out: &mut Vec<Effect>) -> State {
    out.push(Effect::Close { why: why.clone() });
    State::Closed(why)
}
