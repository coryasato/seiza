//! The model's engine can stop: the file's recovery (`crate::recovery`)
//! above the views' machines, over a fake engine with generations, and the
//! model standing where the workbench will (`workbench/recovering.rs`): it
//! carries out the recovery's effects and decides nothing.
//!
//! # What the fake engine does
//!
//! - **Stops at any event** ([`Do::Stop`]): before a call, with jobs out,
//!   between an answer and the next call, and during each step of
//!   recovery (while it loads, while the file opens, while the shown view
//!   is built again). Everything it had goes with it: jobs, indexes,
//!   copies, tasks, the file's registration.
//! - **Blames:** a stop names the view whose build the queue ran, or none.
//! - **Fails to start or to lock** ([`Do::Unstarted`]), and is retried
//!   ([`Do::Retry`]); with a press's stop asked, that stop is never
//!   reported.
//! - **Goes silent as it starts** ([`Do::Silent`], while it loads), and
//!   answers a step after all ([`Do::Answered`]) or never: a drain presses
//!   Retry on a start still silent.
//! - **Opens the file again** as it was ([`Do::Reopened`]), with other
//!   bytes ([`Do::Changed`]), with other rows ([`Do::Reshaped`]), or not
//!   at all ([`Do::Unopened`]).
//! - **Finds the open file changed on its host** ([`Do::Changed`] with no
//!   reopening under way: a remote
//!   file's later read, with the engine up and the recovery Running): the
//!   file closes, its views' tables dropped on the engine.
//! - **Reads the file again with a correction** ([`Do::Correct`], with
//!   the file open and the recovery Running, or replacing a correction's
//!   read): every view's tables are dropped on the engine, which is up,
//!   and nothing of them answers late; the read ends ([`Do::Reread`]) or
//!   makes no rows ([`Do::Unread`]), and it can stop meanwhile. A
//!   correction of a file still in its first read is the cases' alone
//!   (`rows/tests/recovering.rs`): the file that reads here has no views.
//! - **Refuses a rebuild at its admission,** by kind: an index or a copy
//!   ([`Do::Fail`]), a task ([`Do::Unmade`]).
//! - **Answers late** ([`Do::Late`]): an old generation's answer, in or
//!   failed, after the stop and after the restart.
//! - **Loses the views' database at a checkpoint** ([`Do::Ended`]), itself
//!   still up: as a view's table was stored (the last it built, a sort's
//!   copy every view's that reads it, a task's own table), or with no
//!   table to name; every index, copy, and stored table goes, and what it
//!   was building. It is put back ([`Do::PutBack`]) or not
//!   ([`Do::NotPutBack`]), and one that ended with nothing stored in it
//!   since has no room for another. With none, every build is refused
//!   ([`Model::land`], [`Do::Made`]) until it is started again.
//! - **Doesn't answer** ([`Do::Wedge`]), until it is stopped.
//! - **Names its tables by its jobs' ids,** never given twice, each job
//!   its generation's: one named in another generation is seen.
//!
//! Restart's stop is asked ([`recovery::Effect::StopEngine`]) and reported
//! later ([`Do::Heard`]), so anything can come between. A CSV's read is
//! one step here (a stop while the file opens), not one a chunk.
//!
//! # What must hold
//!
//! Checked after every event ([`Model::agrees`], and beside what each
//! event does), and at the drain ([`Model::mended`]):
//!
//! 1. **After recovery, each view is what it was, less the blamed step**
//!    ([`Model::recovered`]): a stop put anywhere, recovered and drained,
//!    ends where the same events end with no stop, the blamed build
//!    failed in its place. Each view's own entries in the log are
//!    compared, the stop's mark among them; the order two views' entries
//!    interleave in is when their rows landed, which no rule decides
//!    ([`Model::owned_ids`]).
//! 2. **No table of an engine that's gone is named:** no effect names a
//!    job of another generation, or of an engine that is down.
//! 3. **A second stop during recovery always ends closed,** and from
//!    Closed nothing opens the file again but the visitor. The visitor's
//!    own restart is never a second stop.
//! 4. **Every job's outcome reaches its view:** the job out is the one
//!    the engine runs, and none runs on after the drain.
//! 5. **The log marks a stop once,** and no other event marks it. The
//!    stop's words end only the blamed view's steps, and its build is not
//!    run again unasked (a correction asks, as a step does, and so
//!    does a filter's Stop, for the rows left).
//! 6. **The page says what is so:** every view is down while the recovery
//!    is, and none after; a view with no table draws no rows and one with
//!    a table does; an unblamed view's replies don't change at the stop;
//!    while the engine is down the state is never Running.
//! 7. **A press gets an answer:** "Restart DuckDB", Retry (on an engine
//!    that is down, and on a start gone silent), "Read it again", and
//!    "Try again" each change the state or start something;
//!    a step refused while DuckDB is down leaves its line.
//! 8. **Nothing starts while the engine is down:** no build, no task, and
//!    no rows land, before the file is open again in the engine's
//!    generation.
//! 9. **Recovery ends:** with no further stop a drain reaches Running or
//!    Closed, and a rebuild refused is not asked again with no press.
//! 10. **The rows' own invariants hold throughout** ([`Model::check`]).
//! 11. **A changed file is never rebuilt over:** it closes, and no view
//!     is restored; one found changed while open closes with no view
//!     left open.
//! 12. **No step reaches a view's machine while it is down.**
//! 13. **Every stop is said:** by the state while it mends, by the notice
//!     after or the first screen's line, and by the log's mark; but for
//!     Retry's on a start with nothing open, the status bar's alone.
//! 14. **A silent start is only said:** the silence, and its end, start
//!     and stop nothing, and no engine that is up, down, or being stopped
//!     is ever said to be silent.
//! 15. **A press while a correction's read is recovered keeps the
//!     correction.**
//! 16. **The views' database ending closes nothing and fails no step:** the
//!     file and every view stay open, the views whose table ran out rest,
//!     and with none named each view ends where it would have
//!     ([`Model::recovered`]). It is said, once: whose table ran out, or
//!     that there's nowhere to build ([`Recovery::keeps`]).
//! 17. **Nothing is built while it is put back,** and what ran out is
//!     built again only by a press ([`Model::start`]).

use super::*;
use crate::recovery::{self, File, Opened, SLOW_OPEN_MS, Shape, State, Why};

/// What a blamed build fails with.
pub(super) const STOPPED: &str = "DuckDB stopped while it was built";
/// What rows whose table ran out rest with.
const RAN_OUT: &str = "DuckDB ran out of memory storing it";
/// The owner of a log entry no view owns: a stop's mark.
pub(super) const NO_VIEW: usize = usize::MAX;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Up {
    /// Loaded and locked.
    Ready,
    Loading,
    /// Stopped, or failed to load.
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum FileIs {
    Open,
    /// Another file, still in its first read (it never ends here).
    Reading,
    None,
}

/// The fake engine, above its jobs.
pub(super) struct Engine {
    pub(super) up: Up,
    /// Counted up at every start: a job, a table, and the file's
    /// registration are one generation's.
    pub(super) generation: u64,
    /// Restart asked it to stop, and its stop isn't reported yet.
    pub(super) stopping: bool,
    /// It answers nothing until it is stopped.
    pub(super) wedged: bool,
    /// The generation the file is registered in.
    pub(super) file_in: Option<u64>,
    /// The file is being opened again.
    pub(super) opening: bool,
    /// A correction's read of the file is under way.
    pub(super) rereading: bool,
    /// The views' database ended and is being put back.
    pub(super) putting: bool,
    /// Something was stored in it since it was last put back.
    pub(super) kept: bool,
    /// The views whose table ran out as it ended.
    ran_out: Vec<usize>,
    /// Jobs with an id under this were an engine's that's gone, or its
    /// views' database's.
    pub(super) old: u64,
}

impl Engine {
    pub(super) fn new() -> Self {
        Self {
            up: Up::Ready,
            generation: 0,
            stopping: false,
            wedged: false,
            file_in: Some(0),
            opening: false,
            rereading: false,
            putting: false,
            kept: false,
            ran_out: Vec::new(),
            old: 0,
        }
    }

    /// It can be given a build: ready, the file open in it, and the views'
    /// database not being put back.
    pub(super) fn takes(&self) -> bool {
        self.up == Up::Ready && self.file_in == Some(self.generation) && !self.putting
    }

    /// It answers what it was given.
    pub(super) fn answers(&self) -> bool {
        self.up == Up::Ready && !self.wedged
    }
}

/// The build the queue ran when the engine stopped.
pub(super) struct Blamed {
    pub(super) view: usize,
    makes: Makes,
    /// The visitor asked the view for rows since, or corrected how the
    /// file is read.
    asked_again: bool,
}

const EVENTS: [&str; 17] = [
    "stopped",
    "restart",
    "read again",
    "ready",
    "unstarted",
    "opened",
    "changed",
    "unopened",
    "settled",
    "replaced",
    "retry",
    "correct",
    "silent",
    "answered",
    "ended",
    "put back",
    "not put back",
];

const STATES: [&str; 9] = [
    "running",
    "stopped",
    "starting",
    "opening",
    "restoring",
    "restarting",
    "closed",
    "rereading",
    "putting",
];

const WHYS: [&str; 7] = [
    "twice",
    "first read",
    "changed",
    "changed open",
    "unopened",
    "unstarted",
    "stopped",
];

fn state_index(state: &State) -> usize {
    match state {
        State::Running => 0,
        State::Stopped(_) => 1,
        State::Starting(_) => 2,
        State::Opening(_) => 3,
        State::Restoring(_) => 4,
        State::Restarting { .. } => 5,
        State::Closed(_) => 6,
        State::Rereading(_) => 7,
        State::PuttingBack { .. } => 8,
    }
}

/// What a run reached of the engine's stops.
#[derive(Debug, Default, Clone)]
pub(super) struct Reached {
    /// The recovery's events ([`EVENTS`]) by the state they met.
    cells: [[u64; 9]; 17],
    stops: u64,
    blamed: u64,
    /// A stop while it mended, not the visitor's own.
    second: u64,
    /// A Restart's stop, reported.
    restarts: u64,
    /// Retry pressed on a start gone silent.
    silent_retries: u64,
    /// A start that failed with a press's stop asked and not reported.
    presses_overtaken: u64,
    offered: u64,
    marks: u64,
    /// The notice after: "DuckDB … was started again".
    said_after: u64,
    /// The file closed, by why ([`WHYS`]).
    closed: [u64; 7],
    afresh: u64,
    /// A task queued again for a view shown.
    pub(super) requeued: u64,
    /// A step, an arrow, `undo`, or "Try again" refused on a view down.
    pub(super) refused: u64,
    /// Rows that couldn't be built again came to rest.
    pub(super) rested: u64,
    pub(super) tried_again: u64,
    /// An old engine's answer brought to a machine.
    pub(super) late: u64,
    pub(super) wedges: u64,
    /// The views' database ended, by whose table ran out: none's, an
    /// index's, a copy's that views share, a task's.
    emptied: [u64; 4],
    /// The notice said there's nowhere to build: it couldn't be put back,
    /// or ended with nothing stored in it.
    unkept: [u64; 2],
    /// A build refused for want of it.
    pub(super) turned_away: u64,
    /// [`Model::recovered`] compared, and with a build blamed.
    pub(super) compared: u64,
    pub(super) compared_blamed: u64,
}

impl Reached {
    pub(super) fn add(&mut self, other: &Reached) {
        for (mine, theirs) in self.cells.iter_mut().zip(&other.cells) {
            for (mine, theirs) in mine.iter_mut().zip(theirs) {
                *mine += theirs;
            }
        }
        for (mine, theirs) in self.closed.iter_mut().zip(&other.closed) {
            *mine += theirs;
        }
        for (mine, theirs) in self.emptied.iter_mut().zip(&other.emptied) {
            *mine += theirs;
        }
        for (mine, theirs) in self.unkept.iter_mut().zip(&other.unkept) {
            *mine += theirs;
        }
        self.turned_away += other.turned_away;
        self.stops += other.stops;
        self.blamed += other.blamed;
        self.second += other.second;
        self.restarts += other.restarts;
        self.silent_retries += other.silent_retries;
        self.presses_overtaken += other.presses_overtaken;
        self.offered += other.offered;
        self.marks += other.marks;
        self.said_after += other.said_after;
        self.afresh += other.afresh;
        self.requeued += other.requeued;
        self.refused += other.refused;
        self.rested += other.rested;
        self.tried_again += other.tried_again;
        self.late += other.late;
        self.wedges += other.wedges;
        self.compared += other.compared;
        self.compared_blamed += other.compared_blamed;
    }

    pub(super) fn said(&self) -> String {
        let mut said = format!(
            "the engine stopped {} times ({} with a build blamed, {} a second stop, {} the \
             visitor's restart), {} wedged, {} silent starts retried, {} \
             presses overtaken by a failed start; recovery offered {} times, the log marked {}, \"started \
             again\" said {}; a file in its first read opened afresh {} times; tasks queued again \
             {}, steps refused while down {}, rows at rest {} times and tried again {}, an old \
             engine's answers {}; a stop compared with none {} times ({} blamed)\n",
            self.stops,
            self.blamed,
            self.second,
            self.restarts,
            self.wedges,
            self.silent_retries,
            self.presses_overtaken,
            self.offered,
            self.marks,
            self.said_after,
            self.afresh,
            self.requeued,
            self.refused,
            self.rested,
            self.tried_again,
            self.late,
            self.compared,
            self.compared_blamed,
        );
        let _ = writeln!(
            said,
            "the views' database ended {} times with no table to name, {} as an index was \
             stored, {} a copy views share, {} a task's table; not put back {}, with no room \
             empty {}, builds refused for want of it {}",
            self.emptied[0],
            self.emptied[1],
            self.emptied[2],
            self.emptied[3],
            self.unkept[0],
            self.unkept[1],
            self.turned_away,
        );
        let _ = write!(said, "the file closed:");
        for (why, count) in WHYS.iter().zip(&self.closed) {
            let _ = write!(said, " {why} {count},");
        }
        let _ = write!(said, "\n{:<12}", "");
        for state in STATES {
            let _ = write!(said, "{state:>11}");
        }
        said.push('\n');
        for (event, cells) in EVENTS.iter().zip(&self.cells) {
            let _ = write!(said, "{event:<12}");
            for cell in cells {
                let _ = write!(said, "{cell:>11}");
            }
            said.push('\n');
        }
        said
    }

    /// The run reached what it's for: every event of the recovery's, every
    /// state, every way the file closes, and each thing the fake engine
    /// does.
    pub(super) fn all(&self) {
        for (event, cells) in EVENTS.iter().zip(&self.cells) {
            assert!(cells.iter().sum::<u64>() > 0, "never sent: {event}");
        }
        for (at, state) in STATES.iter().enumerate() {
            let met: u64 = self.cells.iter().map(|cells| cells[at]).sum();
            assert!(met > 0, "never reached: {state}");
        }
        // A stop in every state an engine is up or loading in, and
        // Restart in every state.
        for (at, state) in STATES.iter().enumerate() {
            assert!(
                at == 1 || self.cells[0][at] > 0,
                "the engine never stopped in: {state}"
            );
            assert!(self.cells[1][at] > 0, "Restart never pressed in: {state}");
        }
        // A start gone silent in every state one can be under way in.
        for (at, state) in STATES.iter().enumerate() {
            assert!(
                !matches!(at, 0 | 2 | 5 | 6) || self.cells[12][at] > 0,
                "no start went silent in: {state}"
            );
        }
        assert!(
            self.silent_retries > 0,
            "Retry never pressed on a start gone silent"
        );
        assert!(
            self.presses_overtaken > 0,
            "no start failed with a press's stop asked"
        );
        for (why, count) in WHYS.iter().zip(&self.closed) {
            assert!(*count > 0, "the file never closed: {why}");
        }
        assert!(
            self.blamed > 0 && self.second > 0 && self.restarts > 0 && self.wedges > 0,
            "a kind of stop never came"
        );
        assert!(
            self.offered > 0 && self.marks > 0 && self.said_after > 0 && self.afresh > 0,
            "something recovery says or does never came"
        );
        assert!(
            self.requeued > 0
                && self.refused > 0
                && self.rested > 0
                && self.tried_again > 0
                && self.late > 0,
            "something a view meets after a stop never came"
        );
        assert!(
            self.emptied.iter().chain(&self.unkept).all(|&met| met > 0) && self.turned_away > 0,
            "a way the views' database ends, or isn't put back, never came: {:?}, {:?}, {}",
            self.emptied,
            self.unkept,
            self.turned_away
        );
    }
}

fn shape(rows: u64) -> Shape {
    Shape {
        rows,
        columns: vec![("A".into(), "BIGINT".into())],
    }
}

impl Model {
    // The engine.

    /// What is open, as the holder says it with a stop.
    fn file_now(&self) -> File {
        match self.file {
            FileIs::None => File::None,
            FileIs::Reading => File::Reading,
            FileIs::Open => File::Open(Opened {
                took_ms: if self.slow { 5 * SLOW_OPEN_MS } else { 400 },
                shape: shape(1000),
            }),
        }
    }

    /// The engine stops, `blame`'s build the one the queue ran (a view
    /// with none out blames nothing). An engine that is down has nothing
    /// to stop.
    pub(super) fn stops(&mut self, blame: Option<usize>) {
        if self.engine.up == Up::Down {
            return;
        }
        let blamed = blame.filter(|&view| {
            self.open(view) && (self.views[view].machine.job().is_some() || self.views[view].task)
        });
        // Restart's own stop blames nothing.
        let restarts = self.engine.stopping;
        self.blamed = blamed.filter(|_| !restarts).and_then(|view| {
            let job = self.views[view].machine.job()?;
            Some(Blamed {
                view,
                makes: self.jobs[&job].makes.clone(),
                asked_again: false,
            })
        });
        // Everything it had goes with it.
        self.engine.up = Up::Down;
        self.engine.stopping = false;
        self.engine.wedged = false;
        self.engine.opening = false;
        self.engine.rereading = false;
        self.engine.putting = false;
        self.engine.kept = false;
        self.engine.file_in = None;
        self.engine.old = self.ids.job;
        for (id, job) in &mut self.jobs {
            if job.ran == Ran::Running {
                job.ran = Ran::Lost;
                self.views[job.view].late.push(*id);
            }
        }
        self.indexes.clear();
        self.copies.clear();
        for view in &mut self.views {
            view.task = false;
        }
        self.tally.reached.stops += 1;
        self.tally.reached.restarts += u64::from(restarts);
        self.tally.reached.blamed += u64::from(blamed.is_some() && !restarts);
        let file = self.file_now();
        self.recover(
            recovery::Event::Stopped {
                blamed: blamed.map(|view| view as u32),
                file,
            },
            restarts,
        );
    }

    /// The recovery hears `event`, and its effects are carried out.
    /// `restarts`: a stop that is Restart's own.
    pub(super) fn recover(&mut self, event: recovery::Event, restarts: bool) {
        let before = self.recovery.state().clone();
        let open = self.file == FileIs::Open;
        let kind = match &event {
            recovery::Event::Stopped { .. } => 0,
            recovery::Event::Restart => 1,
            recovery::Event::ReadAgain => 2,
            recovery::Event::Ready => 3,
            recovery::Event::Unstarted => 4,
            recovery::Event::Opened(_) => 5,
            recovery::Event::Changed => 6,
            recovery::Event::Unopened(_) => 7,
            recovery::Event::Settled => 8,
            recovery::Event::Replaced => 9,
            recovery::Event::Retry => 10,
            recovery::Event::Correct { .. } => 11,
            recovery::Event::Silent => 12,
            recovery::Event::Answered => 13,
            recovery::Event::Ended { .. } => 14,
            recovery::Event::PutBack => 15,
            recovery::Event::NotPutBack => 16,
        };
        self.tally.reached.cells[kind][state_index(&before)] += 1;
        let effects = self.recovery.handle(event.clone());
        for effect in &effects {
            self.carry_recovery(effect);
        }
        let offered = matches!(self.recovery.state(), State::Stopped(_))
            && !matches!(before, State::Stopped(_));
        self.tally.reached.offered += u64::from(offered);
        if let State::Closed(why) = self.recovery.state()
            && before != *self.recovery.state()
        {
            let at = match why {
                Why::Twice => 0,
                Why::FirstRead => 1,
                Why::Changed => 2,
                Why::ChangedOpen => 3,
                Why::Unopened(_) => 4,
                Why::Unstarted => 5,
                Why::Stopped => 6,
            };
            self.tally.reached.closed[at] += 1;
        }
        let mending = matches!(
            before,
            State::Starting(_)
                | State::Opening(_)
                | State::Restoring(_)
                | State::Restarting { .. }
                | State::PuttingBack {
                    recovering: Some(_),
                    ..
                }
        );
        let second = mending && !restarts && matches!(event, recovery::Event::Stopped { .. });
        self.tally.reached.second += u64::from(second);
        self.recovery_held(&before, &event, &effects, restarts, open);
    }

    fn carry_recovery(&mut self, effect: &recovery::Effect) {
        match effect {
            // The engine's own retry runs only on one that is down.
            recovery::Effect::Retry => {
                if self.engine.up == Up::Down {
                    self.engine.up = Up::Loading;
                    self.engine.generation += 1;
                }
            }
            recovery::Effect::StopEngine => {
                assert!(
                    self.engine.up != Up::Down,
                    "the engine is asked to stop with none up"
                );
                self.engine.stopping = true;
            }
            recovery::Effect::OpenFile => {
                assert!(
                    self.engine.up == Up::Ready && self.file == FileIs::Open,
                    "the file is opened again with no engine ready, or no file kept"
                );
                self.engine.opening = true;
            }
            recovery::Effect::Lose { blamed } => {
                assert!(
                    self.file == FileIs::Open,
                    "views lose their rows with no file open"
                );
                for view in 0..self.views.len() {
                    if !self.open(view) {
                        continue;
                    }
                    let blamed = (*blamed == Some(view as u32)).then(|| STOPPED.to_owned());
                    let blames = blamed.is_some();
                    // A stop asks rows at rest again: a step waiting on a
                    // task's that ran out counts again.
                    let rested = self.views[view].machine.rest().is_some();
                    let effects = self.send(view, Event::Lost { blamed });
                    // The steps waiting wait on, their replies unchanged.
                    assert!(
                        blames
                            || rested
                            || effects.iter().all(|effect| *effect == Effect::Forgotten),
                        "a stop that blames nothing of view {view} did more than forget its \
                         tables: {effects:?}"
                    );
                }
            }
            recovery::Effect::Restore => {
                // (One still in its first read has no view here.)
                assert!(
                    self.engine.takes()
                        || (self.file == FileIs::Reading
                            && self.engine.up == Up::Ready
                            && !self.engine.putting),
                    "the views are restored before the file is open again"
                );
                for view in 0..self.views.len() {
                    if self.open(view) {
                        self.send(view, Event::Restored);
                    }
                }
            }
            recovery::Effect::GiveUp => {
                assert!(
                    self.engine.takes() && self.file == FileIs::Open,
                    "the views' tables are dropped with no engine up, or no file open"
                );
                // Dropped on an engine that is up: none answers late.
                self.engine.old = self.ids.job;
                for job in self.jobs.values_mut() {
                    if job.ran == Ran::Running {
                        job.ran = Ran::GivenUp;
                    }
                }
                self.indexes.clear();
                self.copies.clear();
                for view in 0..self.views.len() {
                    self.views[view].task = false;
                    if !self.open(view) {
                        continue;
                    }
                    // A correction asks rows at rest again, as a stop does: a
                    // step waiting on a task's that ran out counts again.
                    let rested = self.views[view].machine.rest().is_some();
                    let effects = self.send(view, Event::Lost { blamed: None });
                    assert!(
                        effects.iter().all(|effect| match effect {
                            Effect::Forgotten => true,
                            Effect::Says { said, .. } => rested && *said == Said::Counting,
                            _ => false,
                        }),
                        "a correction did more to view {view} than drop its tables: {effects:?}"
                    );
                }
            }
            recovery::Effect::Read => {
                assert!(
                    self.engine.up == Up::Ready && self.file == FileIs::Open,
                    "the file is read again with no engine ready, or no file open"
                );
                self.engine.file_in = None;
                self.engine.rereading = true;
            }
            recovery::Effect::Mark { .. } => {
                assert!(
                    self.file == FileIs::Open,
                    "the log is marked with no file open"
                );
                self.mark();
                self.tally.reached.marks += 1;
            }
            recovery::Effect::OpenAfresh => {
                assert!(
                    self.engine.up == Up::Ready && self.file == FileIs::Reading,
                    "a file is opened afresh with no engine ready, or none in its first read"
                );
                self.tally.reached.afresh += 1;
            }
            recovery::Effect::Close { .. } => {
                assert!(
                    self.file != FileIs::None,
                    "a close with no file open: one held for the engine would go with it"
                );
                self.file_closes(FileIs::None);
            }
            recovery::Effect::Recovered { .. } => self.tally.reached.said_after += 1,
            recovery::Effect::Empty { .. } => {
                assert!(
                    self.engine.up == Up::Ready && !self.engine.putting,
                    "the views' tables are forgotten as the engine's with none up"
                );
                self.engine.old = self.ids.job;
                for (id, job) in &mut self.jobs {
                    if job.ran == Ran::Running {
                        job.ran = Ran::Lost;
                        self.views[job.view].late.push(*id);
                    }
                }
                self.indexes.clear();
                self.copies.clear();
                let ran_out = std::mem::take(&mut self.engine.ran_out);
                for view in 0..self.views.len() {
                    self.views[view].task = false;
                    if !self.open(view) {
                        continue;
                    }
                    let out = ran_out.contains(&view);
                    let event = Event::Emptied {
                        ran_out: out.then(|| RAN_OUT.to_owned()),
                    };
                    let effects = self.send(view, event);
                    let quiet = effects.iter().all(|effect| {
                        *effect == Effect::Forgotten
                            || (out && matches!(effect, Effect::Says { .. }))
                    });
                    assert!(
                        quiet,
                        "the views' database ending did more to view {view} than forget its \
                         tables: {effects:?}"
                    );
                }
            }
            recovery::Effect::PutBack => {
                assert!(
                    self.engine.up == Up::Ready && !self.engine.putting,
                    "the views' database is put back with no engine up, or twice at once"
                );
                self.engine.putting = true;
            }
            recovery::Effect::Emptied { .. } => {}
            recovery::Effect::Unkept => {
                assert!(
                    !self.recovery.keeps(),
                    "nowhere to build is said, and builds are let in"
                );
            }
        }
    }

    /// A checkpoint ends the views' database: as the table `view` last
    /// built was stored, its task's own first, or with none to name.
    pub(super) fn ended(&mut self, view: Option<usize>) {
        if !self.engine.answers() || self.engine.putting {
            return;
        }
        let ran_out = view.filter(|&view| self.open(view));
        let (kind, out) = match ran_out {
            Some(view) if self.views[view].task => {
                // Every view it's made for: the duplicates of one lost.
                let family = self.views[view].family;
                let readers = (0..self.views.len()).filter(|&other| {
                    other == view
                        || (family.is_some()
                            && self.open(other)
                            && self.views[other].family == family
                            && self.views[other].machine.making)
                });
                (3, readers.collect())
            }
            Some(view) if self.views[view].machine.in_hand().is_some() => (1, vec![view]),
            Some(view) if self.views[view].table_copy.is_some() => {
                let reads = |at: usize| self.drawn(at).2;
                let readers = self
                    .copies
                    .iter()
                    .find(|copy| reads(view).is_some_and(|job| copy.holders.contains(&job)));
                let readers = readers.map(|copy| copy.holders.clone()).unwrap_or_default();
                let out = (0..self.views.len())
                    .filter(|&at| reads(at).is_some_and(|job| readers.contains(&job)))
                    .collect();
                (2, out)
            }
            Some(view) if self.views[view].table_index.is_some() => (1, vec![view]),
            _ => (0, Vec::new()),
        };
        // A table that ran out was one let in.
        let kept = self.engine.kept || !out.is_empty();
        let before = self.recovery.state().clone();
        let kept_before = self.recovery.keeps();
        self.engine.ran_out = out;
        let event = recovery::Event::Ended {
            ran_out: self.engine.ran_out.first().map(|&view| view as u32),
            file: self.file_now(),
            kept,
        };
        self.recover(event, false);
        self.engine.ran_out.clear();
        let hears = matches!(before, State::Running | State::Restoring(_))
            && self.file != FileIs::None
            && kept_before;
        assert!(
            hears == (self.engine.putting || !self.recovery.keeps()) || !kept_before,
            "the views' database ended and nothing was done about it: in {before:?}"
        );
        if self.engine.putting {
            self.tally.reached.emptied[kind] += 1;
        } else if hears {
            self.tally.reached.unkept[1] += 1;
        }
    }

    /// The views' database is detached and an empty one attached, or one
    /// of the two is refused.
    pub(super) fn put_back(&mut self, back: bool) {
        if !self.engine.putting || !self.engine.answers() {
            return;
        }
        self.engine.putting = false;
        self.engine.kept = false;
        if back {
            return self.recover(recovery::Event::PutBack, false);
        }
        self.tally.reached.unkept[0] += 1;
        self.recover(recovery::Event::NotPutBack, false);
        assert!(
            !self.recovery.keeps(),
            "the views have no database, and builds are let in: {:?}",
            self.recovery.state()
        );
    }

    /// A stop's mark in the log: an entry of no view, with no way back.
    pub(super) fn mark(&mut self) {
        if self.gone {
            return;
        }
        self.log.push(Logged {
            reply: Reply::Mark,
            state: None,
            from: None,
            rewritten: 0,
        });
        self.owner.push(NO_VIEW);
        self.landed.push(true);
    }

    /// Every view closes with the file, and the log goes.
    fn file_closes(&mut self, after: FileIs) {
        for view in 0..self.views.len() {
            if self.open(view) {
                self.send(view, Event::Replaced);
                self.table_dropped(view);
            }
        }
        self.gone = true;
        self.file = after;
        self.engine.rereading = false;
        self.engine.opening = false;
        self.engine.file_in = None;
    }

    /// The visitor opens another file (`Reading`), or closes this one.
    pub(super) fn replace(&mut self, after: FileIs) {
        if after == FileIs::None && self.file == FileIs::None {
            return;
        }
        self.file_closes(after);
        self.recover(recovery::Event::Replaced, false);
    }

    /// The file's reopening ends: as it was, or not.
    pub(super) fn reopened(&mut self, how: Do) {
        if !std::mem::take(&mut self.engine.opening) || self.engine.up != Up::Ready {
            return;
        }
        // A correction's read the stop interrupted makes its own columns.
        let corrected = matches!(self.recovery.state(), State::Opening(stop) if stop.corrected);
        let event = match how {
            Do::Reopened => {
                self.engine.file_in = Some(self.engine.generation);
                recovery::Event::Opened(shape(1000))
            }
            Do::Reshaped => {
                if corrected {
                    self.engine.file_in = Some(self.engine.generation);
                }
                recovery::Event::Opened(shape(999))
            }
            Do::Changed => recovery::Event::Changed,
            _ => recovery::Event::Unopened("it can't be read".into()),
        };
        self.recover(event, false);
    }

    /// A later read finds the remote file changed on its host: only with
    /// the file open, the recovery Running, and the engine answering, as
    /// the holder sends it (`Workbench::register_again`).
    pub(super) fn moved(&mut self) {
        let finds = self.file == FileIs::Open
            && *self.recovery.state() == State::Running
            && self.engine.up == Up::Ready
            && self.engine.answers();
        if finds {
            self.recover(recovery::Event::Changed, false);
        }
    }

    /// The visitor corrects how the file is read: refused, as a step is,
    /// unless the file is open and up, or a correction's read is under way.
    pub(super) fn correct(&mut self) {
        let takes = self.file == FileIs::Open
            && matches!(self.recovery.state(), State::Running | State::Rereading(_))
            && self.engine.up == Up::Ready
            && !self.engine.wedged;
        if !takes {
            return;
        }
        // A press that reads the whole file again: every view's rows are
        // asked again with it, the build DuckDB stopped on among them.
        if let Some(blamed) = &mut self.blamed {
            blamed.asked_again = true;
        }
        for view in &mut self.views {
            view.copies_refused.clear();
        }
        let file = self.file_now();
        self.recover(recovery::Event::Correct { file }, false);
        assert!(
            matches!(self.recovery.state(), State::Rereading(_)) && self.engine.rereading,
            "a correction read nothing"
        );
    }

    /// The correction's read ends: its rows are the file's, or it made
    /// none. Each view hears the file was read again, then that it's back.
    pub(super) fn reread(&mut self, read: bool) {
        if !self.engine.rereading || !self.engine.answers() {
            return;
        }
        self.engine.rereading = false;
        if !read {
            return self.recover(recovery::Event::Unopened("it has no rows".into()), false);
        }
        self.engine.file_in = Some(self.engine.generation);
        for view in 0..self.views.len() {
            if self.open(view) {
                self.send(
                    view,
                    Event::Reread {
                        dropped: Vec::new(),
                    },
                );
            }
        }
        self.recover(recovery::Event::Opened(shape(1000)), false);
        assert!(
            *self.recovery.state() == State::Running,
            "a correction's read ended, and the file isn't back"
        );
    }

    /// The new engine is loaded and locked, or failed to.
    pub(super) fn started(&mut self, ready: bool) {
        if self.engine.up != Up::Loading {
            return;
        }
        if ready {
            self.engine.up = Up::Ready;
            self.recover(recovery::Event::Ready, false);
        } else {
            self.engine.up = Up::Down;
            // Failed as a press asked its stop: none is reported.
            let pressed = std::mem::take(&mut self.engine.stopping);
            self.tally.reached.presses_overtaken += u64::from(pressed);
            self.recover(recovery::Event::Unstarted, false);
        }
    }

    /// A step of the engine's start has had no answer for long (`silent`),
    /// or has one after all: sent only while it loads, as the holder's
    /// clock runs (`Workbench::start_spoke`).
    pub(super) fn start_word(&mut self, silent: bool) {
        if self.engine.up != Up::Loading {
            return;
        }
        let event = if silent {
            recovery::Event::Silent
        } else {
            recovery::Event::Answered
        };
        self.recover(event, false);
        assert!(
            self.recovery.silent() == (silent && !self.engine.stopping),
            "a start is silent, and the page doesn't say so, or says so of one that answered: \
             {:?}",
            self.recovery.state()
        );
    }

    /// The status bar's Retry. Its button is there while the engine is
    /// down and no recovery is offered or under way, and on a start gone
    /// silent.
    pub(super) fn retry(&mut self) {
        let there = self.engine.up == Up::Down
            && matches!(self.recovery.state(), State::Running | State::Closed(_));
        let silent = self.recovery.silent();
        self.tally.reached.silent_retries += u64::from(silent);
        self.recover(recovery::Event::Retry, false);
        assert!(
            !silent || self.engine.stopping,
            "Retry on a silent start stopped nothing, in {:?}",
            self.recovery.state()
        );
        assert!(
            !there || self.engine.up == Up::Loading,
            "Retry did nothing: the engine is down, in {:?}",
            self.recovery.state()
        );
    }

    // The holder's part, as the workbench will have it.

    /// A step, an arrow, `undo`, the way back, or "Try again" on a view
    /// that is down is refused whole before its machine, with a line.
    pub(super) fn refused_down(&mut self, view: usize) -> bool {
        let down = self.views[view].machine.down();
        if down {
            self.views[view].waiting_said += 1;
            self.tally.reached.refused += 1;
        }
        down
    }

    /// After every event: a view shown whose rows a task makes again has
    /// its task queued, and once no view shown waits for rows the
    /// recovery hears they're settled.
    pub(super) fn holds(&mut self) {
        let takes = self.engine.takes();
        for at in 0..self.views.len() {
            let view = &self.views[at];
            let machine = &view.machine;
            // One task makes a table again for every view that read it:
            // none is queued while another reader's is out
            // (`Workbench::remake`).
            // (A reader closed since has no task: its close stopped it.)
            let shared = view.family.is_some()
                && self.views.iter().any(|other| {
                    other.family == view.family && other.task && !other.machine.is_closed()
                });
            let again = !machine.is_closed()
                && machine.making
                && !machine.down()
                && machine.rest().is_none()
                && !machine.parked
                && !view.task
                && !shared;
            if again && takes {
                self.views[at].task = true;
                self.views[at].queued = self.at;
                self.tally.reached.requeued += 1;
            }
        }
        let settled = self
            .views
            .iter()
            .all(|view| view.machine.parked || !view.machine.waits());
        if matches!(self.recovery.state(), State::Restoring(_)) && settled {
            self.recover(recovery::Event::Settled, false);
        }
    }

    // What holds.

    /// Beside each event of the recovery's: 3, 5, 7, 11, and 13.
    fn recovery_held(
        &self,
        before: &State,
        event: &recovery::Event,
        effects: &[recovery::Effect],
        restarts: bool,
        open: bool,
    ) {
        let after = self.recovery.state();
        let closed = matches!(after, State::Closed(_));
        let marks = effects
            .iter()
            .filter(|effect| matches!(effect, recovery::Effect::Mark { .. }))
            .count();
        let mending = matches!(
            before,
            State::Starting(_)
                | State::Opening(_)
                | State::Restoring(_)
                | State::Restarting { .. }
                | State::PuttingBack {
                    recovering: Some(_),
                    ..
                }
        );
        let views_open = (0..self.views.len()).any(|view| self.open(view));
        match event {
            recovery::Event::Stopped { .. } => {
                assert!(
                    *after != State::Running,
                    "a stop is said nowhere: from {before:?} the state is Running"
                );
                if mending && !restarts {
                    // A file chosen while the engine was down is held for it
                    // still: a restart with nothing to open afresh has none
                    // of its own to close.
                    let held = matches!(before, State::Restarting { reopen: false, .. })
                        && self.file == FileIs::Reading;
                    assert!(
                        closed && !views_open && (held || self.file == FileIs::None),
                        "a second stop during recovery doesn't end closed: from {before:?} to \
                         {after:?}"
                    );
                }
                if mending && restarts {
                    assert!(
                        !closed,
                        "the visitor's own restart closed the file: from {before:?}"
                    );
                }
                if open {
                    assert!(
                        marks == 1 || (closed && marks == 0),
                        "a stop with a file open marks the log {marks} times"
                    );
                } else {
                    assert!(marks == 0, "a stop with no file open marks the log");
                }
            }
            _ => assert!(marks == 0, "the log is marked by no stop: {event:?}"),
        }
        if matches!(event, recovery::Event::Silent | recovery::Event::Answered) {
            assert!(
                effects.is_empty() && before == after,
                "{event:?} did more than be said: {effects:?}, from {before:?} to {after:?}"
            );
        }
        // A press while a correction's read is recovered: still its.
        if let State::Starting(was) | State::Opening(was) | State::Restoring(was) = before
            && matches!(event, recovery::Event::Stopped { .. })
            && restarts
        {
            assert!(
                matches!(after, State::Starting(is) if is.corrected == was.corrected),
                "a restart forgot how the file is read: from {before:?} to {after:?}"
            );
        }
        match event {
            recovery::Event::Restart => assert!(
                !effects.is_empty() || before != after,
                "Restart DuckDB did nothing in {before:?}"
            ),
            recovery::Event::ReadAgain if matches!(before, State::Stopped(_)) => assert!(
                matches!(after, State::Starting(_)),
                "Read it again did nothing"
            ),
            recovery::Event::Changed | recovery::Event::Opened(_)
                if matches!(before, State::Opening(_)) =>
            {
                let same = matches!(event, recovery::Event::Opened(opened) if *opened == shape(1000))
                    || matches!(
                        (before, event),
                        (State::Opening(stop), recovery::Event::Opened(_)) if stop.corrected
                    );
                assert!(
                    same || (*after == State::Closed(Why::Changed) && !views_open),
                    "a changed file is rebuilt over: {after:?}"
                );
            }
            recovery::Event::Changed if *before == State::Running => assert!(
                *after == State::Closed(Why::ChangedOpen) && !views_open,
                "a file changed while open is read on: {after:?}"
            ),
            _ => {}
        }
        // From Closed, nothing opens the file again but the visitor.
        if matches!(before, State::Closed(_)) {
            let reopens = effects.iter().any(|effect| {
                matches!(
                    effect,
                    recovery::Effect::OpenFile
                        | recovery::Effect::OpenAfresh
                        | recovery::Effect::Restore
                        | recovery::Effect::Lose { .. }
                )
            });
            assert!(
                !reopens,
                "from Closed, {event:?} reopens the file: {effects:?}"
            );
        }
        // Back to Running by itself: the notice says what happened.
        let back = matches!(
            before,
            State::Restoring(_) | State::Restarting { said: true, .. }
        ) && *after == State::Running
            && *event != recovery::Event::Replaced;
        if back {
            let said = effects
                .iter()
                .any(|effect| matches!(effect, recovery::Effect::Recovered { .. }));
            assert!(said, "DuckDB is back and nothing says so: from {before:?}");
        }
        // The views' database ending closes nothing, and is said once it's
        // put back or can't be.
        if matches!(
            event,
            recovery::Event::Ended { .. } | recovery::Event::PutBack | recovery::Event::NotPutBack
        ) {
            assert!(
                (closed == matches!(before, State::Closed(_)))
                    && open == (self.file == FileIs::Open),
                "the views' database ending closed the file: from {before:?} to {after:?}"
            );
            let says = effects.iter().any(|effect| {
                matches!(
                    effect,
                    recovery::Effect::Emptied { .. } | recovery::Effect::Unkept
                )
            });
            let over = matches!(before, State::PuttingBack { .. }) && *after == State::Running;
            assert!(
                !over || says,
                "the views' tables are gone and nothing says so: {event:?}"
            );
        }
        if matches!(after, State::Stopped(_)) && !matches!(before, State::Stopped(_)) {
            assert!(self.slow, "a quick file's recovery is offered, not begun");
        }
    }

    /// After every event: 2, 6, 8, and 12, as far as they're read from
    /// where things are.
    pub(super) fn agrees(&self) {
        let state = self.recovery.state();
        let down = self.recovery.down();
        assert!(
            (self.file == FileIs::Open) != self.gone,
            "the log is gone with the file open, or kept with none"
        );
        assert!(
            self.engine.up != Up::Down || *state != State::Running,
            "the engine is down and the state is Running: nothing says so"
        );
        assert!(
            self.recovery.pressed() == self.engine.stopping,
            "a press waits for a stop that isn't coming, or a stop asked has no press: in {:?}",
            self.recovery.state()
        );
        assert!(
            !self.recovery.silent() || (self.engine.up == Up::Loading && !self.engine.stopping),
            "a start is said to be silent with none under way: {state:?}"
        );
        assert!(
            !matches!(state, State::PuttingBack { .. }) || self.engine.putting,
            "the views' database is said to be put back, and nothing puts it back"
        );
        for (at, view) in self.views.iter().enumerate() {
            let machine = &view.machine;
            if machine.is_closed() {
                continue;
            }
            assert!(
                !matches!(state, State::Closed(_) | State::Restarting { .. }),
                "view {at} is open in {state:?}"
            );
            assert!(
                !machine.down() || down,
                "view {at} says DuckDB is down, and the recovery doesn't: {state:?}"
            );
            if machine.unmade {
                continue;
            }
            assert!(
                machine.down() || !down,
                "the recovery says DuckDB is down, and view {at} doesn't: {state:?}"
            );
            // A view with no table draws no rows, and says it waits or
            // why it has none; one that draws rows has their table.
            if view.drawn {
                assert!(
                    !machine.down() && !machine.forgot() && !machine.making,
                    "view {at} draws rows with no table: down {}, forgot {}, making {}",
                    machine.down(),
                    machine.forgot(),
                    machine.making
                );
            } else {
                assert!(
                    machine.down() || machine.waits() || machine.rest().is_some(),
                    "view {at} draws no rows, and nothing says it waits for them"
                );
            }
            assert!(
                !view.task || machine.making,
                "a task makes view {at}'s rows, and its machine doesn't wait for it"
            );
        }
        for (id, job) in &self.jobs {
            assert!(
                job.ran != Ran::Running
                    || (job.generation == self.engine.generation && self.engine.up == Up::Ready),
                "job {} runs on an engine that's gone",
                id.0
            );
        }
    }

    /// An effect names `job`: it is this engine's, and the engine is up.
    pub(super) fn named(&self, view: usize, job: JobId, effect: &Effect) {
        let Some(asked) = self.jobs.get(&job) else {
            return;
        };
        assert!(
            asked.generation == self.engine.generation && self.engine.up != Up::Down,
            "view {view} names a table of an engine that's gone: job {} in {effect:?}",
            job.0
        );
    }

    /// A build starts: on an engine that takes it, and never the one that
    /// was running when the engine stopped, unless the visitor asked.
    pub(super) fn starts(&self, view: usize, makes: &Makes) {
        assert!(
            self.engine.takes(),
            "view {view} starts a build while the engine is down, or before the file is open again"
        );
        if let Some(blamed) = &self.blamed {
            assert!(
                blamed.view != view || blamed.asked_again || blamed.makes != *makes,
                "the build that was running when DuckDB stopped is run again unasked: view \
                 {view}'s {makes:?}"
            );
        }
    }

    /// The visitor asked `view` for rows: a build it was blamed for, and a
    /// sort's copy refused, may be asked again.
    pub(super) fn asked_again(&mut self, view: usize) {
        self.views[view].copies_refused.clear();
        self.pressed(view);
    }

    /// The visitor pressed something of `view`'s that asks for rows: the
    /// build it was blamed for may be asked again.
    pub(super) fn pressed(&mut self, view: usize) {
        if let Some(blamed) = self.blamed.as_mut().filter(|blamed| blamed.view == view) {
            blamed.asked_again = true;
        }
    }

    /// One step toward the engine up and the file back, with no further
    /// stop: whether anything was left to do.
    pub(super) fn mends(&mut self) -> bool {
        let step = if self.engine.stopping {
            Do::Heard
        } else if self.engine.wedged {
            Do::Restart
        } else if matches!(self.recovery.state(), State::Stopped(_)) {
            Do::ReadAgain
        } else if self.recovery.silent() {
            Do::Retry
        } else if self.engine.up == Up::Loading {
            Do::Ready
        } else if self.engine.opening {
            Do::Reopened
        } else if self.engine.rereading {
            Do::Reread
        } else if self.engine.putting {
            Do::PutBack
        } else {
            return false;
        };
        self.apply(step);
        true
    }

    /// At the drain: recovery ended, and the engine is where the state
    /// says.
    pub(super) fn mended(&self) {
        let state = self.recovery.state();
        assert!(
            matches!(state, State::Running | State::Closed(_)),
            "drained: recovery never ended: {state:?}"
        );
        assert!(
            *state != State::Running || self.engine.up == Up::Ready,
            "drained: Running, and the engine isn't ready"
        );
        assert!(
            self.file != FileIs::Open || self.engine.takes(),
            "drained: the file is open, and not in this engine"
        );
    }

    // 1: a stop anywhere, against none.

    /// Each entry's id as its owner's: `owner × 100,000 + its place among
    /// the owner's entries`, the owner a view's place plus one, or 0 for a
    /// stop's mark. Two views' entries interleave in the log in the order
    /// their rows landed, which no rule decides: each view's machine knows
    /// its own entries alone, and after a recovery a view's rows are built
    /// again when it's shown, so which of two views lands first is the
    /// visitor's switches and the engine's timing. A view's own order, and
    /// the mark's place in it, is what an ending holds.
    fn owned_ids(&self) -> Vec<EntryId> {
        let mut counted: BTreeMap<usize, EntryId> = BTreeMap::new();
        self.owner
            .iter()
            .map(|&owner| {
                let place = counted.entry(owner).or_default();
                let named = if owner == NO_VIEW {
                    0
                } else {
                    owner as EntryId + 1
                };
                let id = named * 100_000 + *place;
                *place += 1;
                id
            })
            .collect()
    }

    /// Where everything ended, to compare a stop with none: what each
    /// view's machine holds, its controller, its table, and a refusal's
    /// line, and each view's entries in the log, the stop's marks among
    /// them, every id its owner's ([`Model::owned_ids`]).
    fn outcome(&self) -> String {
        let owned = self.owned_ids();
        let id = |entry: EntryId| owned.get(entry as usize).copied().unwrap_or(entry);
        let mut outcome = String::new();
        for (at, view) in self.views.iter().enumerate() {
            if view.machine.is_closed() {
                let _ = writeln!(outcome, "view {at}: closed");
            } else {
                // The notice's lines it holds while parked keep their
                // ids: a drained view is shown, and holds none.
                let mut machine = facts(&view.machine);
                machine.current = machine.current.map(id);
                if let Some(refusal) = &mut machine.refusal {
                    refusal.step = id(refusal.step);
                    refusal.to = id(refusal.to);
                }
                for pending in &mut machine.pending {
                    pending.id = id(pending.id);
                    pending.from = pending.from.map(id);
                }
                let _ = writeln!(
                    outcome,
                    "view {at}: {machine:?}\n  controller {:?}\n  table {:?}, drawn {}\n  line {:?}",
                    view.controller,
                    super::held(&view.table),
                    view.drawn,
                    // "No row matches" is said again as rows built again
                    // land, where a refusal since cleared had taken its
                    // place: true of them either way.
                    view.line.as_ref().filter(|line| refusal(line))
                );
            }
        }
        for at in 0..self.views.len() {
            for (entry, logged) in self.log.iter().enumerate() {
                let owner = self.owner.get(entry).copied();
                if owner != Some(at) && owner != Some(NO_VIEW) {
                    continue;
                }
                let mut logged = logged.clone();
                logged.from = logged.from.map(id);
                if let Reply::Added(Added::CouldntGoBack { to, .. }) = &mut logged.reply {
                    *to = id(*to);
                }
                let _ = writeln!(
                    outcome,
                    "view {at}'s log, entry {}: {logged:?}",
                    id(entry as EntryId)
                );
            }
        }
        outcome
    }

    /// `events` up to their [`Do::Compared`], then the engine stopped
    /// there (its view's build the one running), recovered, and drained,
    /// ends where they end drained with no stop: the blamed build failed
    /// in the stop's words in its place, and a mark in the log. Held where
    /// the file is open and DuckDB running at the stop, and no view's
    /// rows rest, or would if what's asked since failed (a stop asks those
    /// again); not of a build blamed for rows being built again over a
    /// task's table (they rest either way, and a stop takes that table with
    /// them, made again only once they're asked); and not of a blamed sort no
    /// step asked, which a failure lands without and a stop can't.
    /// Whether it was compared, and with a build blamed.
    pub(super) fn recovered(events: &[Do]) -> (bool, bool) {
        let Some(at) = events
            .iter()
            .position(|event| matches!(event, Do::Compared(_)))
        else {
            return (false, false);
        };
        let Do::Compared(blame) = events[at] else {
            return (false, false);
        };
        let mut with = Self::new();
        with.play(&events[..at]);
        let steady =
            with.file == FileIs::Open && *with.recovery.state() == State::Running && with.steady();
        let rests = with
            .views
            .iter()
            .any(|view| !view.machine.is_closed() && view.machine.rest.is_some());
        if !steady || rests {
            return (false, false);
        }
        let blame = blame.filter(|&view| {
            with.open(view) && (with.views[view].machine.job().is_some() || with.views[view].task)
        });
        if blame.is_some_and(|view| {
            let machine = &with.views[view].machine;
            machine.forgot() && machine.task_made && machine.job().is_some()
        }) {
            return (false, false);
        }
        let mut without = Self::new();
        without.play(&events[..at]);
        if let Some(view) = blame {
            let kept = without.tally.couldnt_keep_sort;
            without.apply(Do::Blamed(view));
            if without.tally.couldnt_keep_sort != kept {
                return (false, false);
            }
        }
        without.apply(Do::Note);
        without.drain();
        with.apply(Do::Stop(blame));
        with.drain();
        Self::same_outcome("stopped and recovered", &with, &without);
        // The views' database ended there instead, no table to name: the
        // same end with nothing in the log for it.
        let mut without = Self::new();
        without.play(&events[..at]);
        without.drain();
        let mut with = Self::new();
        with.play(&events[..at]);
        with.engine.kept = true;
        with.apply(Do::Ended(None));
        with.drain();
        Self::same_outcome("its views' database ended", &with, &without);
        (true, blame.is_some())
    }

    /// `with` ends where `without` does, or it panics with the lines that
    /// differ. `what` happened to `with` alone.
    fn same_outcome(what: &str, with: &Self, without: &Self) {
        let (with, without) = (with.outcome(), without.outcome());
        if with != without {
            // Only the lines that differ: a machine's is long.
            let mut differ = String::new();
            for (with, without) in with.lines().zip(without.lines()) {
                if with != without {
                    let _ = writeln!(differ, "with it\n{with}\nwithout\n{without}");
                }
            }
            let (with, without) = (with.lines().count(), without.lines().count());
            panic!(
                "{what}, a view ends elsewhere: {with} lines with it, {without} \
                 without\n{differ}"
            );
        }
    }
}

/// Two views' sorts land in one order after a stop and in the other
/// without (seed 11598): view 0's copy is built again first as the views
/// are restored, where with no stop view 1's task answers first. The log
/// has them where they were asked either way, and a view's own entries in
/// another order are a difference the comparison sees.
#[test]
fn two_views_sorts_keep_the_logs_order_across_a_stop() {
    let events = [
        Do::Open(false, true, None, None),
        Do::Filter(0, "B"),
        Do::Sort(0, Some("s")),
        Do::Sort(1, Some("t")),
    ];
    let mut with = Model::new();
    with.play(&events);
    with.apply(Do::Stop(None));
    with.drain();
    let mut without = Model::new();
    without.play(&events);
    without.apply(Do::Note);
    without.drain();
    assert_eq!(with.owner, without.owner);
    assert_eq!(with.outcome(), without.outcome());
    let mut compared = events.to_vec();
    compared.push(Do::Compared(None));
    assert_eq!(Model::recovered(&compared), (true, false));
    // A view's own entries in another order are still a difference.
    let first = |model: &Model| model.owner.iter().position(|&owner| owner == 0);
    let last = |model: &Model| model.owner.iter().rposition(|&owner| owner == 0);
    let (Some(a), Some(b)) = (first(&without), last(&without)) else {
        panic!("view 0 has no entries");
    };
    assert_ne!(a, b);
    without.log.swap(a, b);
    assert_ne!(with.outcome(), without.outcome());
}
