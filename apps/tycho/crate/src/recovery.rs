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
//! - **Closed:** the file is closed, the first screen saying why.
//!
//! What the page says while it isn't Running is read from the state
//! ([`Recovery::state`]: what was running, whose stop it was, how long the
//! first open took), never kept beside it.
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
//!   so their closing names none of them. *Rereading:* the views lost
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
//!   for. Each ends in [`Effect::Recovered`], the notice's "DuckDB started
//!   again", or in the file closed.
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
//!   *Starting, Restarting:* Closed ([`Why::Unstarted`]); Retry is the
//!   engine's own. *Running* (the page's first start, or the engine
//!   started for another file as a recovery was given up): Closed the
//!   same with nothing to close, a file held for the engine still held,
//!   so Retry and Restart have an engine that is down to start.
//! - **The file is open again** ([`Event::Opened`], its rows and columns).
//!   *Opening:* as they were, or whatever they are after a correction's
//!   read the stop interrupted, Restoring, [`Effect::Restore`] to every
//!   view; other rows or columns, Closed ([`Why::Changed`]). *Rereading:*
//!   the correction's read ended, whole or part way with its rows kept
//!   (the visitor's Stop, a chunk that failed, the budget): Running,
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
//! - **Retry** ([`Event::Retry`], the first screen's). *Closed* on an
//!   engine that is down: [`Effect::Retry`]; the file is not opened again.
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
    /// ready.
    Restarting {
        reopen: bool,
    },
    /// A correction's read, the engine up. The file's last whole read,
    /// none where it was never read whole.
    Rereading(Option<Opened>),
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
    /// The first screen's Retry.
    Retry,
    /// A correction to how the open CSV is read, its bytes checked.
    /// `file`: what is open, as a stop is told with.
    Correct { file: File },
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
}

/// One file's recovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    state: State,
    /// Restart stopped the engine, and its stop isn't reported yet.
    restarting: bool,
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
            restarting: false,
        }
    }

    /// A machine in `state`, for a test of one cell.
    #[cfg(test)]
    pub(crate) fn in_state(state: State) -> Self {
        Self {
            state,
            restarting: false,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// The engine is gone or the file isn't back: a view takes no step.
    pub fn down(&self) -> bool {
        matches!(
            self.state,
            State::Stopped(_)
                | State::Starting(_)
                | State::Opening(_)
                | State::Restarting { .. }
                | State::Rereading(_)
        )
    }

    /// `event` happened. What to carry out, in order.
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        let mut out = Vec::new();
        let state = std::mem::replace(&mut self.state, State::Running);
        // A Restart's stop is the next one reported, whatever it meets.
        let restarted =
            matches!(event, Event::Stopped { .. }) && std::mem::take(&mut self.restarting);
        self.state = match (state, event) {
            // The engine stopped.
            // The visitor's own restart's stop: never a second stop.
            (State::Running, Event::Stopped { file, .. }) if restarted => match file {
                File::Open(file) => lose(None, true, file, &mut out),
                File::Reading => restart(true, &mut out),
                File::None => restart(false, &mut out),
            },
            (
                State::Starting(stop) | State::Opening(stop) | State::Restoring(stop),
                Event::Stopped { .. },
            ) if restarted => lose(None, true, stop.file, &mut out),
            (State::Restarting { reopen }, Event::Stopped { .. }) if restarted => {
                restart(reopen, &mut out)
            }
            (State::Rereading(file), Event::Stopped { .. }) if restarted => match file {
                Some(file) => marked(None, true, file, true, &mut out),
                None => restart(true, &mut out),
            },
            (State::Closed(_), Event::Stopped { .. }) if restarted => restart(false, &mut out),

            (State::Running, Event::Stopped { blamed, file }) => match file {
                File::Open(file) => lose(blamed, false, file, &mut out),
                File::Reading => close(Why::FirstRead, &mut out),
                File::None => State::Closed(Why::Stopped),
            },
            // The views were back on the engine that stopped: its tables
            // are forgotten first, so the close drops none of them.
            (State::Restoring(_), Event::Stopped { .. }) => {
                out.push(Effect::Lose { blamed: None });
                close(Why::Twice, &mut out)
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

            // Restart DuckDB: always, from anywhere.
            (State::Stopped(stop), Event::Restart | Event::ReadAgain) => begin(stop, &mut out),
            (State::Closed(why), Event::Restart) if why.engine_down() => restart(false, &mut out),
            (state, Event::Restart) => {
                self.restarting = true;
                out.push(Effect::StopEngine);
                state
            }

            (State::Restarting { reopen }, Event::Ready) => {
                if reopen {
                    out.push(Effect::OpenAfresh);
                }
                out.push(Effect::Recovered {
                    blamed: None,
                    by_visitor: true,
                });
                State::Running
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
            (State::Restoring(stop), Event::Settled) if self.restarting => State::Restoring(stop),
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
                | State::Rereading(_),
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
}

/// The views lose their tables and the log is marked; then recovery
/// begins, or is offered where the file is slow to read and the visitor
/// wasn't asked.
fn lose(blamed: Option<TaskId>, by_visitor: bool, file: Opened, out: &mut Vec<Effect>) -> State {
    out.push(Effect::Lose { blamed });
    marked(blamed, by_visitor, file, false, out)
}

/// The log is marked; then recovery begins, or is offered. `corrected`: a
/// correction's read was under way, the views' tables gone already.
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
fn restart(reopen: bool, out: &mut Vec<Effect>) -> State {
    out.push(Effect::Retry);
    State::Restarting { reopen }
}

fn close(why: Why, out: &mut Vec<Effect>) -> State {
    out.push(Effect::Close { why: why.clone() });
    State::Closed(why)
}
