//! The export's machine's model test: random sequences of what the
//! visitor, the queue, DuckDB, and the page do (`Do`), sent to an
//! [`Exports`] while a fake workbench carries out its effects and answers
//! them as the real one would ([`Model`]), with what must hold checked
//! as each effect comes out and after every event ([`Model::check`]).
//!
//! A sequence is plain data, made from a seed ([`sequence`]) and defined
//! whatever came before it: an answer when nothing awaits one, or a Stop
//! with no export, does nothing. So a sequence that fails is shortened by
//! deleting its events one at a time while it still fails ([`shorten`]),
//! and printed as a test to paste below ([`pasted`]). Every sequence ends
//! with a drain: DuckDB up, every hold ended, every other task done, and
//! everything awaited answered, until nothing is left.
//!
//! What is held of every sequence:
//!
//! - **Every end settles its entry once,** and nothing after it but the
//!   kept copy's "no longer kept"; an export never queued settles nothing
//!   and says no notice, so a press that queues nothing leaves the last
//!   export's notice; every command is answered once.
//! - **A stored name once given is removed or kept by its export's end,
//!   never both, never twice,** a kept one removed once later; at most
//!   one is kept, and DuckDB writes to none removed.
//! - **`writing` is exactly "an export is between its turn and its end".**
//! - **No turn ends while DuckDB is down, nor any other export's,** and an
//!   export DuckDB's stop forgot ends none: no next task starts on a
//!   stopped engine. Every other export given its turn ends it once.
//! - **Nothing is sent after a Stop** (a measure, a count, a make, a registration,
//!   a `COPY`, a read out, a save), nor to DuckDB while it's down.
//! - **Nothing of a workbook is measured or made before what writes it is
//!   in,** and what it said its cells couldn't hold is what's said.
//! - **What was counted is what's said:** an export saved or handed over
//!   says its count's answer, that it wasn't counted where the count
//!   failed or was left out, or nothing where nothing was to count, and
//!   its kept copy's "no longer kept" says the same.
//! - **A stop after DuckDB let go of the file leaves the save alone:**
//!   nothing removed, settled, or ended until the save answers, and its
//!   end is the save's.
//! - **An estimate is kept only for the key asked,** against a model of
//!   [`Estimating`] kept beside it.
//!
//! `cargo test -p tycho export::machine::model` runs [`COUNT`] seeds from
//! 1; `EXPORT_MODEL_SEED` and `EXPORT_MODEL_COUNT` set the first and how
//! many.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use super::*;

/// The seeds an ordinary run tries.
const COUNT: u64 = 3_000;
/// Events a sequence.
const LENGTH: u64 = 90;

const VIEWS: ViewId = 3;
/// What a file written measures: small, and past the memory's cap.
const SMALL: u64 = 5_000;
const LARGE: u64 = 480_000_000;
const ROOM: Storage = Storage::Room {
    free: 1_000_000_000,
    kept: 0,
};

/// One thing that happens. Exports and awaited answers are picked by
/// their place (modulo how many there are).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    /// An export of a view pressed: through the storage or not, with a
    /// save dialog or not, as a workbook or not.
    Press(ViewId, bool, bool, bool),
    /// The n-th answer awaited, given as the n-th way it can answer.
    Answer(usize, u8),
    /// The n-th export's bytes read.
    Wrote(usize),
    /// The n-th export's own Stop, through the queue.
    Stop(usize),
    /// Every export stopped: "Stop it?" answered yes, a correction.
    StopAll,
    CloseView(ViewId),
    CloseFile,
    /// DuckDB stops: `true`, an answer in flight fails first, down.
    EngineStops(bool),
    EngineUp,
    /// The table a view's rows were in is gone, DuckDB up.
    RowsLost(ViewId),
    /// A view's sort held before it's queued, or its hold ended.
    Sort(ViewId, bool),
    /// Another task queued.
    Other,
    /// The other task running ends.
    OtherEnds,
    /// A page call of the n-th export throws.
    Throw(usize),
    /// The estimate's state: a key asked, an answer for a key, a read
    /// that can't start.
    Ask(u8),
    Land(u8, u8),
    Unread,
}

impl Do {
    fn word(self) -> &'static str {
        match self {
            Do::Press(..) => "press",
            Do::Answer(..) => "answer",
            Do::Wrote(_) => "wrote",
            Do::Stop(_) => "stop",
            Do::StopAll => "stop_all",
            Do::CloseView(_) => "close_view",
            Do::CloseFile => "close_file",
            Do::EngineStops(_) => "down",
            Do::EngineUp => "up",
            Do::RowsLost(_) => "rows_lost",
            Do::Sort(..) => "sort",
            Do::Other => "other",
            Do::OtherEnds => "other_ends",
            Do::Throw(_) => "throw",
            Do::Ask(_) => "ask",
            Do::Land(..) => "land",
            Do::Unread => "unread",
        }
    }
}

/// A task in the fake queue.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Task {
    Export(ExportId),
    Other,
}

/// What an export waits on the workbench for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Await {
    Pick,
    Admit,
    Load,
    Measure,
    Reserve,
    Count,
    Make,
    Register,
    Copy,
    ReadOut,
    Release,
    Save,
}

impl Await {
    /// DuckDB's: answered down once DuckDB stopped under it.
    fn duckdb(self) -> bool {
        !matches!(self, Await::Pick | Await::Load | Await::Make | Await::Save)
    }
}

/// An answer awaited.
#[derive(Debug, Clone, Copy)]
struct Awaited {
    id: ExportId,
    what: Await,
    /// Sent to a DuckDB that stopped since: it can only fail, down.
    dead: bool,
}

/// What a stored name has been through.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Life {
    Given,
    Removed,
    Kept,
    /// Kept, then removed.
    Gone,
}

/// What the fake workbench saw of one export.
#[derive(Debug, Clone, Default)]
struct Seen {
    view: ViewId,
    file: u64,
    storage: bool,
    /// A workbook; and what writes it is in.
    xlsx: bool,
    loaded: bool,
    entry: Option<u32>,
    turned: bool,
    /// Its turn ended by DuckDB's stop.
    forgotten: bool,
    end_turns: u32,
    /// Final settles of its entry.
    finals: u32,
    answers: u32,
    cleared: u32,
    /// Stopped while a Stop stops it: nothing may be sent after.
    stopped: bool,
    /// Its save sent; and how it answered.
    saving: bool,
    saved: Option<bool>,
    canceled: bool,
    stored: Vec<Stored>,
    /// Its kept copy's entry said gone.
    gone: bool,
    /// DuckDB holds a name of its file: registered, or written in its
    /// memory, and not let go.
    duckdb: bool,
    /// Stopped with a measuring read, a count, or a `COPY` in flight: a
    /// cancel is due.
    cancel_due: bool,
    /// What it must say of its values written as text.
    texts: Texts,
    /// What it must say of the cells its file's reading emptied.
    emptied: Vec<String>,
}

impl Seen {
    fn ended(&self) -> bool {
        self.finals > 0 || (self.entry.is_none() && self.answers > 0)
    }
}

struct Model {
    exports: Exports,
    open: [bool; VIEWS as usize],
    file: u64,
    up: bool,
    sort_held: [bool; VIEWS as usize],
    queue: VecDeque<Task>,
    running: Option<Task>,
    entries: u32,
    awaiting: Vec<Awaited>,
    seen: BTreeMap<ExportId, Seen>,
    stored: BTreeMap<Stored, Life>,
    writing: bool,
    /// While DuckDB's stop is carried out: its one notice may come.
    stopping_engine: bool,
    stopped_notices: u32,
    estimating: Estimating<u8>,
    reading: Option<u8>,
    known: Option<(u8, Estimates)>,
}

fn estimates(value: u8) -> Estimates {
    Estimates {
        csv: Some(Estimate::Bytes(u64::from(value) + 1)),
        ..Default::default()
    }
}

impl Model {
    fn new() -> Self {
        Model {
            exports: Exports::new(),
            open: [true; VIEWS as usize],
            file: 1,
            up: true,
            sort_held: [false; VIEWS as usize],
            queue: VecDeque::new(),
            running: None,
            entries: 0,
            awaiting: Vec::new(),
            seen: BTreeMap::new(),
            stored: BTreeMap::new(),
            writing: false,
            stopping_engine: false,
            stopped_notices: 0,
            estimating: Estimating::default(),
            reading: None,
            known: None,
        }
    }

    /// Every event, then the drain, then what must hold at rest.
    fn always(events: &[Do]) {
        let mut model = Model::new();
        for (at, event) in events.iter().enumerate() {
            let held = catch_unwind(AssertUnwindSafe(|| {
                model.event(*event);
                model.check();
            }));
            if let Err(panic) = held {
                let why = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|why| (*why).to_owned()))
                    .unwrap_or_default();
                panic!("at {at} ({event:?}): {why}");
            }
        }
        model.drain();
        model.at_rest();
    }

    fn live(&self, at: usize) -> Option<ExportId> {
        let ids: Vec<ExportId> = self.exports.list().map(|(id, _)| id).collect();
        (!ids.is_empty()).then(|| ids[at % ids.len()])
    }

    fn event(&mut self, event: Do) {
        match event {
            Do::Press(view, storage, pickable, xlsx) => {
                let view = view % VIEWS;
                if !self.open[view as usize] {
                    return;
                }
                let (id, effects) = self.exports.press(Press {
                    view,
                    name: "v.csv".into(),
                    format: if xlsx { Format::Xlsx } else { Format::Csv },
                    storage,
                    pickable,
                });
                self.seen.insert(
                    id,
                    Seen {
                        view,
                        file: self.file,
                        storage,
                        xlsx,
                        ..Seen::default()
                    },
                );
                self.carry(effects);
            }
            Do::Answer(at, how) => self.answer(at, how),
            Do::Wrote(at) => {
                if let Some(id) = self.live(at) {
                    let effects = self.exports.handle(id, Event::Wrote(1_000));
                    self.carry(effects);
                }
            }
            Do::Stop(at) => {
                // The queue's Stop: a waiting task removed, a running one
                // left holding its turn.
                let Some(id) = self.live(at) else { return };
                if !self.exports.get(id).is_some_and(Machine::stoppable) {
                    return;
                }
                self.mark_stopped(|machine| machine.stoppable(), Some(id));
                self.queue.retain(|task| *task != Task::Export(id));
                let effects = self.exports.handle(id, Event::Stop);
                self.carry(effects);
            }
            Do::StopAll => {
                self.mark_stopped(|_| true, None);
                self.drop_waiting(|_| true);
                let effects = self.exports.stop(None);
                self.carry(effects);
            }
            Do::CloseView(view) => {
                let view = view % VIEWS;
                if !self.open[view as usize] {
                    return;
                }
                self.open[view as usize] = false;
                self.sort_held[view as usize] = false;
                self.mark_stopped(|machine| machine.view() == view, None);
                self.drop_waiting(|seen| seen.view == view);
                let effects = self.exports.view_closed(view);
                self.carry(effects);
            }
            Do::CloseFile => {
                self.file += 1;
                self.open = [true; VIEWS as usize];
                self.sort_held = [false; VIEWS as usize];
                self.mark_stopped(|_| true, None);
                self.drop_waiting(|_| true);
                let effects = self.exports.file_closed();
                self.carry(effects);
            }
            Do::EngineStops(early) => {
                if !self.up {
                    return;
                }
                // A failure that lands before the stop is heard: down, it
                // ends nothing.
                if early
                    && let Some(at) = self
                        .awaiting
                        .iter()
                        .position(|awaited| awaited.what.duckdb())
                {
                    let awaited = self.awaiting.remove(at);
                    let event = down(awaited.what);
                    let effects = self.exports.handle(awaited.id, event);
                    assert!(
                        effects.is_empty(),
                        "a failure with DuckDB down did something: {effects:?}"
                    );
                }
                self.up = false;
                for seen in self.seen.values_mut() {
                    seen.duckdb = false;
                }
                for awaited in &mut self.awaiting {
                    if awaited.what.duckdb() {
                        awaited.dead = true;
                    }
                }
                // The queue forgets every task.
                for task in self.queue.drain(..).chain(self.running.take()) {
                    if let Task::Export(id) = task
                        && let Some(seen) = self.seen.get_mut(&id)
                    {
                        seen.forgotten = true;
                    }
                }
                self.stopping_engine = true;
                let effects = self.exports.engine_down();
                self.carry(effects);
                self.stopping_engine = false;
            }
            Do::EngineUp => {
                self.up = true;
                self.start_tasks();
            }
            Do::RowsLost(view) => {
                let view = view % VIEWS;
                if !self.up {
                    return;
                }
                let unwritten = |machine: &Machine| {
                    machine.view() == view
                        && !matches!(machine.stage(), Stage::ReadingOut | Stage::Releasing)
                };
                let failing = (self.exports.list())
                    .filter(|(_, machine)| unwritten(machine) && machine.stoppable())
                    .count();
                self.mark_stopped(unwritten, None);
                self.drop_waiting(|seen| seen.view == view);
                let lost: Vec<ExportId> = (self.exports.list())
                    .filter(|(_, machine)| machine.view() == view)
                    .map(|(id, _)| id)
                    .collect();
                let (names, effects) = self.exports.rows_lost(&lost, "it ran out");
                assert_eq!(names.len(), failing, "names every export it fails");
                self.carry(effects);
            }
            Do::Sort(view, held) => {
                let view = view % VIEWS;
                if held {
                    self.sort_held[view as usize] = self.open[view as usize];
                } else if std::mem::take(&mut self.sort_held[view as usize]) {
                    let effects = self.exports.sort_settled(view);
                    self.carry(effects);
                }
            }
            Do::Other => {
                self.queue.push_back(Task::Other);
                self.start_tasks();
            }
            Do::OtherEnds => {
                if self.running == Some(Task::Other) {
                    self.running = None;
                    self.start_tasks();
                }
            }
            Do::Throw(at) => {
                let Some(id) = self.live(at) else { return };
                self.mark_stopped(|machine| machine.stoppable(), Some(id));
                // A save that throws has failed: its answer won't come.
                if self
                    .exports
                    .get(id)
                    .is_some_and(|machine| *machine.stage() == Stage::Saving)
                {
                    self.awaiting.retain(|awaited| awaited.id != id);
                    if let Some(seen) = self.seen.get_mut(&id) {
                        seen.saved = Some(false);
                    }
                }
                let effects = self.exports.handle(id, Event::Threw("it threw".into()));
                self.carry(effects);
            }
            Do::Ask(key) => {
                let key = key % 3;
                let starts = self.reading != Some(key) && self.known.map(|(k, _)| k) != Some(key);
                assert_eq!(self.estimating.ask(key), starts, "asked {key}");
                if starts {
                    self.reading = Some(key);
                    self.known = None;
                }
            }
            Do::Land(key, value) => {
                let key = key % 3;
                let kept = self.reading == Some(key);
                assert_eq!(
                    self.estimating.landed(key, estimates(value)),
                    kept,
                    "landed {key}"
                );
                if kept {
                    self.reading = None;
                    self.known = Some((key, estimates(value)));
                }
            }
            Do::Unread => {
                self.estimating.unread();
                self.reading = None;
                self.known = None;
            }
        }
    }

    /// Marks stopped the exports a Stop stops now (`only` one, or each
    /// that `which` takes): nothing may be sent for them after.
    fn mark_stopped(&mut self, which: impl Fn(&Machine) -> bool, only: Option<ExportId>) {
        let ids: Vec<ExportId> = self
            .exports
            .list()
            .filter(|(id, machine)| {
                only.is_none_or(|only| only == *id)
                    && which(machine)
                    && (machine.stoppable() || matches!(machine.stage(), Stage::Stopping { .. }))
            })
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            let in_flight = self.awaiting.iter().any(|awaited| {
                awaited.id == id
                    && matches!(awaited.what, Await::Measure | Await::Count | Await::Copy)
            });
            if let Some(seen) = self.seen.get_mut(&id) {
                seen.stopped = true;
                seen.cancel_due |= in_flight && !seen.canceled && self.up;
            }
        }
    }

    /// The queue drops the waiting exports `which` takes.
    fn drop_waiting(&mut self, which: impl Fn(&Seen) -> bool) {
        let seen = &self.seen;
        self.queue.retain(|task| match task {
            Task::Export(id) => !seen.get(id).is_some_and(&which),
            Task::Other => true,
        });
    }

    /// The n-th answer awaited, the n-th way.
    fn answer(&mut self, at: usize, how: u8) {
        if self.awaiting.is_empty() {
            return;
        }
        let awaited = self.awaiting.remove(at % self.awaiting.len());
        let id = awaited.id;
        let seen = self.seen.get(&id).cloned().unwrap_or_default();
        let failure = || {
            if awaited.dead || !self.up {
                Failure::Down
            } else if how == 6 && seen.canceled {
                Failure::Canceled
            } else if how == 7 && matches!(awaited.what, Await::Measure | Await::Copy) {
                Failure::Changed("gcat.parquet".into())
            } else {
                Failure::Error("it failed".into())
            }
        };
        // Answered well the first six ways of eight, unless DuckDB died
        // under it.
        let ok = how < 6 && !(awaited.dead || (awaited.what.duckdb() && !self.up));
        // A storage export finds none at its turn now and then.
        let room = if seen.storage && !(how == 1 && seen.entry.is_some_and(|entry| entry % 2 == 1))
        {
            ROOM
        } else {
            Storage::None
        };
        let event = match awaited.what {
            Await::Pick => Event::Picked(match how % 3 {
                0 => Pick::File("picked.csv".into()),
                1 => Pick::Download,
                _ => Pick::Canceled,
            }),
            Await::Admit if ok => Event::Admitted(Ok(Admission {
                emptied: {
                    let emptied = vec![format!("{id:?} emptied")];
                    if let Some(seen) = self.seen.get_mut(&id) {
                        seen.emptied.clone_from(&emptied);
                    }
                    emptied
                },
                count: {
                    let count = if seen.xlsx {
                        Count::None
                    } else {
                        [Count::Read, Count::None, Count::LeftOut][(id.0 as usize) % 3]
                    };
                    if count == Count::LeftOut
                        && let Some(seen) = self.seen.get_mut(&id)
                    {
                        seen.texts = Texts::Uncounted;
                    }
                    count
                },
                estimate: match how % 3 {
                    0 => Some(Estimate::Bytes(SMALL)),
                    1 => None,
                    _ => Some(Estimate::Bytes(LARGE)),
                },
                room,
                holds: if seen.xlsx && how == 3 {
                    Room::OverRows { rows: 2_000_000 }
                } else {
                    Room::Fits
                },
            })),
            Await::Load if how < 7 => {
                if let Some(seen) = self.seen.get_mut(&id) {
                    seen.loaded = true;
                }
                Event::Loaded(Ok(()))
            }
            Await::Load => Event::Loaded(Err("it didn't come".into())),
            Await::Admit => Event::Admitted(Err(failure())),
            Await::Measure if ok => Event::Measured(Ok(Estimate::Bytes(if how % 3 == 2 {
                LARGE
            } else {
                SMALL
            }))),
            Await::Measure => Event::Measured(Err(failure())),
            Await::Reserve if ok => Event::Reserved(Ok(())),
            Await::Reserve => Event::Reserved(Err(failure())),
            Await::Count => {
                let counted = if ok {
                    Ok(Texts::Counted(vec![super::super::texts::Written {
                        column: "x".into(),
                        values: u64::from(how) + 1,
                        words: vec!["NaN"],
                    }]))
                } else {
                    Err(failure())
                };
                if let Some(seen) = self.seen.get_mut(&id) {
                    seen.texts = counted.clone().unwrap_or(Texts::Uncounted);
                }
                Event::Counted(counted)
            }
            Await::Make if how < 7 => Event::Made(Ok(())),
            Await::Make => Event::Made(Err("no room".into())),
            Await::Register if ok => {
                if let Some(seen) = self.seen.get_mut(&id) {
                    seen.duckdb = true;
                }
                Event::Registered(Ok(()))
            }
            Await::Register => Event::Registered(Err(failure())),
            Await::Copy if ok => {
                if seen.xlsx && self.exports.get(id).is_some_and(Machine::copying) {
                    let told = Texts::Cells(vec![super::super::xlsx::Cells {
                        column: "x".into(),
                        digits: u64::from(how) + 1,
                        ..Default::default()
                    }]);
                    if let Some(seen) = self.seen.get_mut(&id) {
                        seen.texts = told.clone();
                    }
                    let effects = self.exports.handle(id, Event::Told(told));
                    assert!(
                        effects.is_empty(),
                        "what was told did something: {effects:?}"
                    );
                }
                Event::Copied(Ok(()))
            }
            Await::Copy => Event::Copied(Err(failure())),
            Await::ReadOut if ok => Event::ReadOut(Ok(())),
            Await::ReadOut => Event::ReadOut(Err(failure())),
            Await::Release if ok || how == 7 => Event::Released(Ok(())),
            Await::Release => Event::Released(Err(failure())),
            Await::Save => {
                let saved = how < 7;
                if let Some(seen) = self.seen.get_mut(&id)
                    && self.exports.get(id).is_some()
                {
                    seen.saved = Some(saved);
                }
                if saved {
                    Event::Saved(Ok(SMALL))
                } else {
                    Event::Saved(Err("the disk is full".into()))
                }
            }
        };
        let known = self.exports.get(id).is_some();
        let effects = self.exports.handle(id, event);
        assert!(
            known || effects.is_empty(),
            "an export that ended did something: {effects:?}"
        );
        self.carry(effects);
    }

    /// Starts the next task while DuckDB is up and none runs.
    fn start_tasks(&mut self) {
        while self.running.is_none() && self.up {
            let Some(task) = self.queue.pop_front() else {
                return;
            };
            self.running = Some(task);
            if let Task::Export(id) = task {
                if let Some(seen) = self.seen.get_mut(&id) {
                    seen.turned = true;
                }
                let effects = self.exports.handle(id, Event::Turn);
                self.carry(effects);
            }
        }
    }

    /// The workbench: each effect checked, then carried out.
    fn carry(&mut self, effects: Effects) {
        let mut ended_turn = false;
        for (id, effect) in effects {
            self.effect(id, effect, &mut ended_turn);
        }
        if ended_turn {
            self.start_tasks();
        }
    }

    fn seen(&mut self, id: ExportId) -> &mut Seen {
        self.seen
            .get_mut(&id)
            .unwrap_or_else(|| panic!("an effect for {id:?}, never pressed"))
    }

    fn wait(&mut self, id: ExportId, what: Await) {
        assert!(
            !self.awaiting.iter().any(|awaited| awaited.id == id),
            "{what:?} for {id:?} while it awaits another answer"
        );
        let seen = self.seen(id);
        assert!(
            !seen.xlsx || seen.loaded || matches!(what, Await::Pick | Await::Admit | Await::Load),
            "{what:?} for a workbook whose writer isn't in"
        );
        if what != Await::Release {
            assert!(!seen.stopped, "{what:?} sent after a Stop");
        }
        assert!(
            !(what.duckdb() && !self.up),
            "{what:?} sent to DuckDB while it's down"
        );
        self.awaiting.push(Awaited {
            id,
            what,
            dead: false,
        });
    }

    fn effect(&mut self, id: ExportId, effect: Effect, ended_turn: &mut bool) {
        let up = self.up;
        match effect {
            Effect::Pick => self.wait(id, Await::Pick),
            Effect::Queue => {
                let seen = self.seen(id).clone();
                let event = if !self.open[seen.view as usize] {
                    Event::Unqueued(Gone::ViewClosed)
                } else if seen.file != self.file {
                    Event::Unqueued(Gone::FileChanged)
                } else if !up {
                    Event::Unqueued(Gone::Restarting)
                } else if self.sort_held[seen.view as usize] {
                    Event::SortHeld
                } else {
                    self.entries += 1;
                    let entry = self.entries;
                    let waiting = self.running.is_some() || !self.queue.is_empty();
                    self.queue.push_back(Task::Export(id));
                    self.seen(id).entry = Some(entry);
                    Event::Queued { entry, waiting }
                };
                let effects = self.exports.handle(id, event);
                self.carry(effects);
                self.start_tasks();
            }
            Effect::Admit => self.wait(id, Await::Admit),
            Effect::Load => {
                assert!(self.seen(id).xlsx, "{id:?} fetches what it doesn't need");
                self.wait(id, Await::Load);
            }
            Effect::Measure => self.wait(id, Await::Measure),
            Effect::Reserve(_) => self.wait(id, Await::Reserve),
            Effect::Count => {
                assert!(
                    self.seen(id).stored.is_empty() && !self.seen(id).duckdb,
                    "{id:?} counts with its file made"
                );
                self.wait(id, Await::Count);
            }
            Effect::Make(stored) => {
                assert!(
                    !self.stored.values().any(|life| *life == Life::Kept),
                    "a stored file made while a copy is kept: the room counted it as free"
                );
                assert!(
                    self.stored.insert(stored, Life::Given).is_none(),
                    "{stored:?} given twice"
                );
                self.seen(id).stored.push(stored);
                self.wait(id, Await::Make);
            }
            Effect::Register(stored) | Effect::Copy(Name::Stored(stored)) => {
                assert_eq!(
                    self.stored.get(&stored),
                    Some(&Life::Given),
                    "DuckDB writes to {stored:?}, not given or let go"
                );
                let what = if matches!(effect, Effect::Register(_)) {
                    Await::Register
                } else {
                    Await::Copy
                };
                self.wait(id, what);
            }
            Effect::Copy(Name::Built(_)) => {
                self.seen(id).duckdb = true;
                self.wait(id, Await::Copy);
            }
            Effect::ReadOut(_) => self.wait(id, Await::ReadOut),
            Effect::Release(_) => {
                self.seen(id).duckdb = false;
                self.wait(id, Await::Release);
            }
            Effect::Watch(_) => assert!(!self.seen(id).stopped, "watched after a Stop"),
            Effect::Save(_) => {
                self.wait(id, Await::Save);
                self.seen(id).saving = true;
            }
            Effect::Cancel => {
                assert!(
                    self.awaiting
                        .iter()
                        .any(|awaited| awaited.id == id && awaited.what.duckdb()),
                    "a cancel with nothing of DuckDB's in flight"
                );
                let seen = self.seen(id);
                seen.canceled = true;
                seen.cancel_due = false;
            }
            Effect::Remove(stored) => {
                let seen = self.seen(id);
                assert!(
                    !(seen.saving && seen.saved.is_none() && seen.stored.contains(&stored)),
                    "{stored:?} removed under its save"
                );
                let life = self
                    .stored
                    .get_mut(&stored)
                    .expect("removes a name never given");
                *life = match life {
                    Life::Given => Life::Removed,
                    Life::Kept => Life::Gone,
                    _ => panic!("{stored:?} removed twice"),
                };
            }
            Effect::Keep { stored, entry } => {
                assert_eq!(self.seen(id).entry, Some(entry), "kept under another entry");
                let life = self
                    .stored
                    .get_mut(&stored)
                    .expect("keeps a name never given");
                assert_eq!(*life, Life::Given, "{stored:?} kept after it went");
                *life = Life::Kept;
                let kept = self
                    .stored
                    .values()
                    .filter(|life| **life == Life::Kept)
                    .count();
                assert_eq!(kept, 1, "two copies kept");
            }
            Effect::Unkeep => {}
            Effect::Settle { entry, said } => {
                let (owner, seen) = self
                    .seen
                    .iter_mut()
                    .find(|(_, seen)| seen.entry == Some(entry))
                    .unwrap_or_else(|| panic!("settles entry {entry}, never logged"));
                let last = matches!(
                    said,
                    Said::Saved { .. }
                        | Said::Sent { .. }
                        | Said::Stopped
                        | Said::Failed { .. }
                        | Said::Unmeasured { .. }
                        | Said::Changed { .. }
                );
                if let Said::Saved { texts, emptied, .. } | Said::Sent { texts, emptied, .. } =
                    &said
                {
                    assert_eq!(*texts, seen.texts, "{owner:?} says what wasn't counted");
                    assert_eq!(*emptied, seen.emptied, "{owner:?} says another's cells");
                }
                if seen.finals > 0 {
                    assert!(
                        matches!(
                            said,
                            Said::Sent {
                                copy: Copy::Gone,
                                ..
                            }
                        ) && !seen.gone,
                        "{owner:?}'s entry settled again after its end: {said:?}"
                    );
                    seen.gone = true;
                    return;
                }
                if !last {
                    return;
                }
                assert!(!seen.duckdb, "{owner:?} ended with DuckDB holding its file");
                if seen.saving {
                    match seen.saved {
                        None => panic!("{owner:?} ended under its save: {said:?}"),
                        Some(true) => assert!(
                            matches!(said, Said::Saved { .. } | Said::Sent { .. }),
                            "a save that answered ends {said:?}"
                        ),
                        Some(false) => assert!(
                            matches!(said, Said::Failed { .. }),
                            "a save that failed ends {said:?}"
                        ),
                    }
                }
                seen.finals += 1;
            }
            Effect::News(_) | Effect::ReadRoom => {}
            Effect::Notice { .. } => {
                let file = self.file;
                let seen = self.seen(id);
                assert!(
                    seen.entry.is_some(),
                    "a press that queued nothing said a notice"
                );
                assert_eq!(seen.file, file, "a notice over another file");
            }
            Effect::ClearNotice => {
                let seen = self.seen(id);
                assert!(
                    seen.entry.is_some(),
                    "the notice cleared before it's queued"
                );
                seen.cleared += 1;
                assert_eq!(seen.cleared, 1, "the notice cleared twice");
            }
            Effect::StoppedNotice(_) => {
                assert!(self.stopping_engine, "DuckDB's notice with DuckDB up");
                self.stopped_notices += 1;
            }
            Effect::Writing(on) => {
                assert_ne!(on, self.writing, "writing set to what it was");
                self.writing = on;
            }
            Effect::EndTurn => {
                assert!(
                    up,
                    "a turn ended while DuckDB is down: the next starts on it"
                );
                assert_eq!(
                    self.running,
                    Some(Task::Export(id)),
                    "{id:?} ended a turn it doesn't hold"
                );
                let seen = self.seen(id);
                assert!(!seen.forgotten, "a turn DuckDB's stop forgot ended again");
                seen.end_turns += 1;
                self.running = None;
                *ended_turn = true;
            }
            Effect::Dequeue => {
                assert_ne!(
                    self.running,
                    Some(Task::Export(id)),
                    "dequeued while it runs"
                );
                assert!(!self.seen(id).turned, "dequeued after its turn");
                self.queue.retain(|task| *task != Task::Export(id));
            }
            Effect::Answer(_) => {
                let seen = self.seen(id);
                seen.answers += 1;
                assert_eq!(seen.answers, 1, "a command answered twice");
            }
        }
    }

    /// What must hold after every event.
    fn check(&self) {
        let writes = self.seen.values().any(|seen| seen.turned && !seen.ended());
        assert_eq!(
            self.writing, writes,
            "writing isn't 'an export between its turn and its end'"
        );
        assert_eq!(self.exports.writing(), self.writing);
        for (id, seen) in &self.seen {
            assert_eq!(
                self.exports.get(*id).is_none(),
                seen.ended(),
                "{id:?} listed against its end"
            );
            assert!(seen.finals <= 1);
            assert!(
                !seen.cancel_due,
                "{id:?} stopped with DuckDB's request uncanceled"
            );
            if seen.ended() {
                for stored in &seen.stored {
                    assert_ne!(
                        self.stored[stored],
                        Life::Given,
                        "{stored:?} neither removed nor kept at its end"
                    );
                }
            }
        }
        for seen in self.seen.values() {
            for stored in &seen.stored {
                assert!(
                    self.stored[stored] != Life::Kept || seen.file == self.file,
                    "{stored:?} kept past its file's close"
                );
            }
        }
        for key in 0..3 {
            let known = self.known.filter(|(k, _)| *k == key).map(|(_, e)| e);
            assert_eq!(self.estimating.known(&key), known, "estimate of {key}");
        }
    }

    /// DuckDB up, every hold ended, every other task done, everything
    /// awaited answered, until nothing is left.
    fn drain(&mut self) {
        for _ in 0..1_000 {
            if !self.up {
                self.event(Do::EngineUp);
            }
            for view in 0..VIEWS {
                if self.sort_held[view as usize] {
                    self.event(Do::Sort(view, false));
                }
            }
            if self.running == Some(Task::Other) {
                self.event(Do::OtherEnds);
            }
            if !self.awaiting.is_empty() {
                // The first, answered well (a dialog: a download).
                self.answer(
                    0,
                    if self.awaiting[0].what == Await::Pick {
                        1
                    } else {
                        0
                    },
                );
            } else if self.running.is_none() && self.queue.is_empty() {
                break;
            }
            self.check();
        }
    }

    /// What must hold once nothing is left.
    fn at_rest(&self) {
        assert!(
            self.awaiting.is_empty(),
            "the drain didn't end: {:?}",
            self.awaiting
        );
        assert_eq!(self.exports.list().count(), 0, "an export never ended");
        assert!(!self.writing);
        for (id, seen) in &self.seen {
            assert_eq!(
                seen.answers, 1,
                "{id:?}'s command answered {} times",
                seen.answers
            );
            assert_eq!(seen.finals, u32::from(seen.entry.is_some()));
            assert_eq!(
                seen.end_turns,
                u32::from(seen.turned && !seen.forgotten),
                "{id:?} ended its turn {} times",
                seen.end_turns
            );
        }
        let kept = self
            .stored
            .values()
            .filter(|life| **life == Life::Kept)
            .count();
        assert!(kept <= 1);
        assert_eq!(self.exports.kept().is_some(), kept == 1);
    }
}

/// A failed answer with DuckDB down.
fn down(what: Await) -> Event {
    match what {
        Await::Admit => Event::Admitted(Err(Failure::Down)),
        Await::Measure => Event::Measured(Err(Failure::Down)),
        Await::Reserve => Event::Reserved(Err(Failure::Down)),
        Await::Count => Event::Counted(Err(Failure::Down)),
        Await::Register => Event::Registered(Err(Failure::Down)),
        Await::Copy => Event::Copied(Err(Failure::Down)),
        Await::ReadOut => Event::ReadOut(Err(Failure::Down)),
        Await::Release => Event::Released(Err(Failure::Down)),
        Await::Pick | Await::Load | Await::Make | Await::Save => unreachable!("not DuckDB's"),
    }
}

// The sequences.

/// A seed's numbers (xorshift).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn at(&mut self) -> usize {
        self.below(4) as usize
    }

    fn event(&mut self) -> Do {
        let view = self.below(u64::from(VIEWS)) as ViewId;
        match self.below(100) {
            0..12 => Do::Press(
                view,
                self.below(4) != 0,
                self.below(2) == 0,
                self.below(3) == 0,
            ),
            12..57 => Do::Answer(self.at(), self.below(8) as u8),
            57..59 => Do::Wrote(self.at()),
            59..62 => Do::Stop(self.at()),
            62..63 => Do::StopAll,
            63..65 => Do::CloseView(view),
            65..66 => Do::CloseFile,
            66..68 => Do::EngineStops(self.below(2) == 0),
            68..72 => Do::EngineUp,
            72..78 => Do::Sort(view, self.below(2) == 0),
            78..82 => Do::Other,
            82..86 => Do::OtherEnds,
            86..87 => Do::Throw(self.at()),
            87..88 => Do::RowsLost(view),
            88..93 => Do::Ask(self.below(3) as u8),
            93..98 => Do::Land(self.below(3) as u8, self.below(4) as u8),
            _ => Do::Unread,
        }
    }
}

fn sequence(seed: u64) -> Vec<Do> {
    let mut rng = Rng::new(seed);
    (0..LENGTH).map(|_| rng.event()).collect()
}

// What a failure prints.

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Runs `run`, a panic caught and unsaid: its message.
fn quietly<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let said = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            if !QUIET.get() {
                said(panic);
            }
        }));
    });
    QUIET.set(true);
    let ran = catch_unwind(AssertUnwindSafe(run));
    QUIET.set(false);
    ran.map_err(|panic| {
        panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|why| (*why).to_owned()))
            .unwrap_or_else(|| "a panic with no words".to_owned())
    })
}

/// What kind of failure `why` is: its words after the event's place, up
/// to the detail.
fn kind(why: &str) -> &str {
    let why = why.split_once("): ").map_or(why, |(_, rest)| rest);
    why.split([':', '(', '\n']).next().unwrap_or(why)
}

/// `events` with every event taken out that can be while they still fail.
fn shorten(mut events: Vec<Do>, fails: impl Fn(&[Do]) -> bool) -> Vec<Do> {
    loop {
        let mut cut = false;
        let mut at = 0;
        while at < events.len() {
            let mut without = events.clone();
            without.remove(at);
            if fails(&without) {
                events = without;
                cut = true;
            } else {
                at += 1;
            }
        }
        if !cut {
            return events;
        }
    }
}

/// A failing sequence as a test to paste, named for its events.
fn pasted(events: &[Do]) -> String {
    let mut name = String::from("found");
    for event in events.iter().take(8) {
        name.push('_');
        name.push_str(event.word());
    }
    if events.len() > 8 {
        name.push_str("_and_more");
    }
    let mut test = format!("#[test]\nfn {name}() {{\n    Model::always(&[\n");
    for event in events {
        let _ = writeln!(test, "        Do::{event:?},");
    }
    test.push_str("    ]);\n}");
    test
}

fn from_env(name: &str, or: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|set| set.parse().ok())
        .unwrap_or(or)
}

/// How a sequence's exports ended, for the tally.
#[derive(Debug, Default)]
struct Tally {
    /// Saved or handed over.
    sent: u64,
    stopped: u64,
    failed: u64,
    /// Failed by DuckDB's stop.
    down: u64,
    dropped: u64,
    /// A Stop, a close, or DuckDB's stop met an export saving.
    saving_at_a_stop: u64,
    /// Failed or stopping as its view's table went.
    rows_lost: u64,
}

#[test]
fn random_sequences_hold_what_must_always_hold() {
    let first = from_env("EXPORT_MODEL_SEED", 1);
    let count = from_env("EXPORT_MODEL_COUNT", COUNT);
    let mut tally = Tally::default();
    for seed in first..first.saturating_add(count) {
        let events = sequence(seed);
        if let Err(why) = quietly(|| Model::always(&events)) {
            let short = shorten(events, |events| {
                quietly(|| Model::always(events)).is_err_and(|other| kind(&other) == kind(&why))
            });
            let why = quietly(|| Model::always(&short)).err().unwrap_or(why);
            panic!(
                "seed {seed}: {why}\n\nThe shortest sequence that still fails, as a test to \
                 paste into export/machine/model.rs:\n\n{}\n",
                pasted(&short)
            );
        }
        // A tally of the ends reached, so a generator that stops
        // reaching one is seen.
        let mut model = Model::new();
        for event in &events {
            let saving: Vec<ExportId> = model
                .exports
                .list()
                .filter(|(_, machine)| *machine.stage() == Stage::Saving)
                .map(|(id, _)| id)
                .collect();
            let finals: BTreeMap<ExportId, u32> = model
                .seen
                .iter()
                .map(|(id, seen)| (*id, seen.finals))
                .collect();
            let answered: BTreeMap<ExportId, u32> = model
                .seen
                .iter()
                .map(|(id, seen)| (*id, seen.answers))
                .collect();
            let unwritten = |model: &Model| {
                (model.exports.list())
                    .filter(|(_, machine)| machine.stoppable())
                    .count()
            };
            let before = unwritten(&model);
            model.event(*event);
            if matches!(event, Do::RowsLost(_)) && unwritten(&model) < before {
                tally.rows_lost += 1;
            }
            if matches!(
                event,
                Do::Stop(_) | Do::StopAll | Do::CloseView(_) | Do::CloseFile | Do::EngineStops(_)
            ) && !saving.is_empty()
            {
                tally.saving_at_a_stop += 1;
            }
            for (id, seen) in &model.seen {
                if seen.entry.is_none() && seen.answers > answered.get(id).copied().unwrap_or(0) {
                    tally.dropped += 1;
                }
                if seen.finals > finals.get(id).copied().unwrap_or(0) {
                    match (seen.saved, seen.forgotten, seen.stopped) {
                        (Some(true), ..) => tally.sent += 1,
                        (_, true, false) => tally.down += 1,
                        (_, _, true) => tally.stopped += 1,
                        _ => tally.failed += 1,
                    }
                }
            }
        }
    }
    assert!(
        tally.sent > count / 6
            && tally.stopped > count
            && tally.failed > count / 2
            && tally.down > count / 3
            && tally.dropped > count
            && tally.saving_at_a_stop > count / 30
            && tally.rows_lost > count / 15,
        "the generator reaches too little: {tally:?}"
    );
}

#[test]
fn a_failing_sequence_is_shortened_and_printed() {
    let events = [Do::Other, Do::StopAll, Do::Unread];
    let fails = |events: &[Do]| events.contains(&Do::StopAll);
    let short = shorten(events.to_vec(), fails);
    assert_eq!(short, vec![Do::StopAll]);
    assert_eq!(
        pasted(&short),
        "#[test]\nfn found_stop_all() {\n    Model::always(&[\n        Do::StopAll,\n    ]);\n}"
    );
}

#[test]
fn a_violation_is_caught_with_its_words() {
    // A workbench that ends a turn after DuckDB stopped is caught.
    let mut model = Model::new();
    model.event(Do::Press(0, true, false, false));
    let id = model.exports.list().next().map(|(id, _)| id).unwrap();
    model.up = false;
    let why = quietly(|| {
        let mut ended = false;
        model.effect(id, Effect::EndTurn, &mut ended);
    })
    .unwrap_err();
    assert!(why.contains("while DuckDB is down"), "{why}");
}
