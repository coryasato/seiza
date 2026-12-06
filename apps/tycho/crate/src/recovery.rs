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
//!   so their closing names none of them. *Stopped:* nothing. *Closed:* the
//!   reason becomes the stop's ([`Why::Stopped`]), nothing else. In every
//!   state, the stop the visitor's own Restart made is none of these
//!   (below).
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
//!   say nothing. With no file to recover (none open, the file closed, or
//!   one still in its first read, which the visitor's own restart never
//!   closes): Restarting. *Stopped:* the offer's answer: it begins.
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
//!   *Opening:* as they were, Restoring, [`Effect::Restore`] to every view;
//!   other rows or columns, Closed ([`Why::Changed`]).
//! - **The file changed on disk** ([`Event::Changed`]: its first and last
//!   bytes no longer hash as at its open, or it can't be read), found
//!   before it's registered. *Opening:* Closed ([`Why::Changed`]).
//! - **The file couldn't be opened** ([`Event::Unopened`]). *Opening:*
//!   Closed ([`Why::Unopened`]).
//! - **The shown view's rows are in, or ended** ([`Event::Settled`]:
//!   landed, refused, unmade, stopped). *Restoring:* Running, and the
//!   notice says what happened ([`Effect::Recovered`]).
//! - **Another file is opened, or this one closed by the visitor**
//!   ([`Event::Replaced`]; the offer's "Close the file" is one). *Stopped:*
//!   recovery is given up and the engine still started ([`Effect::Retry`]).
//!   *Starting, Opening, Restoring, Restarting:* given up; the engine is
//!   starting or up already. *Closed* on an engine that is up: Running. On one that is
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
    /// The file changed since it was opened: "Open it as it is now".
    Changed,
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
    /// The file's bytes aren't those opened, found before it's registered.
    Changed,
    /// The file couldn't be opened again, in these words.
    Unopened(String),
    /// The shown view's rows are in, or ended without them.
    Settled,
    /// Another file is opened, or the visitor closed this one.
    Replaced,
    /// The first screen's Retry.
    Retry,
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
            State::Stopped(_) | State::Starting(_) | State::Opening(_) | State::Restarting { .. }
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
            (State::Closed(_), Event::Stopped { .. }) => State::Closed(Why::Stopped),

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
                if shape == stop.file.shape {
                    out.push(Effect::Restore);
                    State::Restoring(stop)
                } else {
                    close(Why::Changed, &mut out)
                }
            }
            (State::Opening(_), Event::Changed) => close(Why::Changed, &mut out),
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
                | State::Restarting { .. },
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
    out.push(Effect::Mark { by_visitor });
    let offered = file.slow() && !by_visitor;
    let stop = Stop {
        blamed,
        by_visitor,
        file,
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
