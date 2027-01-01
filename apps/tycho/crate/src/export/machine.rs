//! An export's life as one machine (`docs/DECISIONS.md`, "Scope",
//! 2026-12-13): from its press to its end, every step it takes, every
//! answer it waits for, and what's left once it ends. Pure: no GPUI, no
//! engine, no page. Events come in ([`Exports::handle`] and the holder's
//! other calls), effects go out as data ([`Effect`]), and the workbench
//! only carries them out, in order, and answers each with its event.
//!
//! [`Machine`] is one export; [`Exports`] holds every one under its own
//! [`ExportId`] from the press, since an export lives before its task (the
//! save dialog) and after it (a save DuckDB's stop leaves alone), with
//! what spans them: the one copy kept for "Save again", the page's
//! `writing`, and the one notice for the exports DuckDB's stop failed.
//!
//! # Its stages
//!
//! - **Before its task:** `Picking` (the save dialog open), `Queuing` (its
//!   task asked of the queue, answered at once: queued, its view's sort
//!   held, or refused, the view closed, another file open, or DuckDB
//!   starting again), `SortHeld` (until the hold ends: an event, never a
//!   timer). Ended here it's `Dropped`: nothing logged, the last export's
//!   notice kept, its command answered.
//! - **Its task:** `Queued` until its turn; then, holding its turn to its
//!   end, `Admitting`, `Measuring` (no estimate of its own rows at its
//!   turn: it measures one, then is judged against the room or the cap),
//!   `Reserving` (its size measured: admitted again where the peak that
//!   size gives is over the one it was admitted by),
//!   `Loading` comes before these for an XLSX file (what writes one fetched,
//!   which its measure needs too; a failed fetch ends it with nothing made),
//!   `Counting` (a JSONL file whose columns can hold a NaN or an infinity:
//!   how many it writes as text, read once it's judged, so a Stop leaves no
//!   file; a count that fails is said uncounted and the write goes on),
//!   `Making` (the stored file, named here before the page makes it),
//!   `Registering`, `Copying` (the `COPY`), `ReadingOut` (in DuckDB's
//!   memory, where the window has no storage), `Releasing` (DuckDB lets go
//!   of the file), then `Saving`, past DuckDB.
//! - **A Stop** (its own, its view closed, the file closed, "Stop it?"
//!   answered yes, a correction pressed) **from `Queued` to `Releasing`:**
//!   queued, it ends at once; running, it's `Stopping`: DuckDB's request
//!   in flight canceled where there is one (the measuring read's, the
//!   count's, the `COPY`), else the step in flight awaited, nothing further sent, then
//!   what was made let go (the name DuckDB holds dropped, the stored file
//!   removed). A make the page hasn't answered isn't awaited: its name is
//!   removed at once, and the page removes it as it lands. A page call
//!   that throws stops it the same way and fails it.
//! - **In `Saving` nothing stops it:** a Stop isn't offered, its view's
//!   close, another file, or a correction leave it to its end, and its
//!   file's close or DuckDB's stop ends its turn, the save going on outside
//!   the queue (`docs/DECISIONS.md`, "Scope", 2026-12-13, "Once DuckDB has let
//!   go…").
//! - **Its ends:** `Saved` (to the file picked), `HandedOver` (a download:
//!   the page can't follow it further), `Stopped`, `Failed`, `Dropped`.
//!   Each settles its entry once, says its news once, and, over the file it
//!   was written from, sets the notice (a Stop sets none).
//! - **The table its view's rows were in is gone,** DuckDB up
//!   ([`Exports::rows_lost`]): from `Queued` to `Copying` it's stopped as by a
//!   throw, and fails with why; one whose rows are the file's own isn't
//!   told. From `ReadingOut` on, every row is written.
//! - **A failed answer from DuckDB carries whether DuckDB went down**
//!   ([`Failure::Down`]): down, it ends nothing, and DuckDB's stop
//!   ([`Exports::engine_down`]) ends it with every task, so no next task
//!   starts on a stopped engine.
//! - **The queue tells it, and keeps the turn:** its turn ([`Event::Turn`])
//!   and a Stop come from the queue's callers; the machine keeps no copy of
//!   the queue, and its end of turn is [`Effect::EndTurn`].
//!
//! [`Estimating`] beside it is the shown view's estimates: an answer is
//! kept only for the key it was asked for.
//!
//! Its cases: `machine/tests.rs`; its model test over random sequences:
//! `machine/model.rs`.

use std::collections::BTreeMap;

use super::texts::Texts;
use super::{Copy, Estimate, Format, Room, Said, Saved, Storage, room};
use crate::views::ViewId;

/// An export's id, from its press: never one an earlier export had.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExportId(pub u64);

/// A stored file in the browser's storage, numbered here before the page
/// makes it: the page names it with its tab's own prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stored(pub u64);

/// The file DuckDB writes: a stored file registered by its path, or one
/// of DuckDB's own file system (a window with no storage), by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Name {
    Stored(Stored),
    Built(u64),
}

/// Why nothing can be stored at its turn.
pub const NO_STORAGE: &str = "the browser's storage isn't available in this window";

/// The bar's answer to a save dialog canceled: no entry is logged.
pub const CANCELED: &str = "Canceled: nothing was saved.";

/// What DuckDB's stop fails an export with.
pub const DUCKDB_STOPPED: &str = "DuckDB stopped";

/// The menu's own refusal while DuckDB starts again.
pub const RESTARTING: &str = "DuckDB is starting again: export once it's back.";

/// An export pressed: what it is and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Press {
    pub view: ViewId,
    /// The file's name.
    pub name: String,
    pub format: Format,
    /// Through the browser's storage; else built in DuckDB's memory.
    pub storage: bool,
    /// Whether the browser has a save dialog (only with storage).
    pub pickable: bool,
}

/// The save dialog's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// A file picked, by the name it was picked under.
    File(String),
    /// The browser wouldn't open it: the download's way.
    Download,
    Canceled,
}

/// Why its task wasn't queued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    ViewClosed,
    /// Another file was opened while the dialog was open.
    FileChanged,
    /// DuckDB is starting again.
    Restarting,
    /// Stopped before it was queued.
    Stopped,
}

impl Gone {
    /// The command's answer (words proposed, `docs/DECISIONS.md`, "Scope", 2026-12-13).
    pub fn words(self) -> &'static str {
        match self {
            Gone::ViewClosed => "Nothing was saved: its view was closed.",
            Gone::FileChanged => "Nothing was saved: another file was opened.",
            Gone::Restarting => RESTARTING,
            Gone::Stopped => "Stopped. Nothing was saved.",
        }
    }
}

/// What its admission found: its estimate for its rows as they stand at
/// its turn, where one is known for them, the storage as it is, what
/// becomes of the count of its values written as text, and what it will say
/// of the cells its file's reading emptied (`crate::xlsx`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admission {
    pub estimate: Option<Estimate>,
    pub room: Storage,
    /// Whether its format holds its rows and columns (`super::fits`).
    pub holds: Room,
    pub count: Count,
    pub emptied: Vec<String>,
}

/// Whether an export counts the values it writes as text
/// (`super::texts`; `docs/DECISIONS.md`, "Scope", 2026-12-22, "The values
/// written as text are counted before the write…").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Count {
    /// Nothing to count: not a JSONL file, or no column of it can hold one.
    #[default]
    None,
    /// Read before the write.
    Read,
    /// Left out, and said so: its rows are read from a remote file, whose
    /// columns the count would fetch a second time.
    LeftOut,
}

impl Count {
    /// Of an export whose view `holds` a column that can hold one, its
    /// rows read from a remote file or not (`fetches`).
    pub fn of(holds: bool, fetches: bool) -> Self {
        match (holds, fetches) {
            (false, _) => Count::None,
            (true, false) => Count::Read,
            (true, true) => Count::LeftOut,
        }
    }
}

/// A failed answer from DuckDB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// DuckDB went down: its stop ends the export, not this.
    Down,
    /// Canceled in DuckDB.
    Canceled,
    /// It read the opened file, by its name here, whose bytes aren't those
    /// opened any more.
    Changed(String),
    Error(String),
}

/// What happens to an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The save dialog answered.
    Picked(Pick),
    /// Its task is queued, its entry `entry`; `waiting` behind another.
    Queued {
        entry: u32,
        waiting: bool,
    },
    /// Its view's sort is held before it's queued: it waits for the hold.
    SortHeld,
    /// Its task wasn't queued.
    Unqueued(Gone),
    /// The hold on its view's sort ended (queued, replaced, or dropped).
    SortSettled,
    /// Its turn.
    Turn,
    Admitted(Result<Admission, Failure>),
    /// What writes its format is in, or why it didn't come.
    Loaded(Result<(), String>),
    Measured(Result<Estimate, Failure>),
    /// Admitted by the peak its measured size gives.
    Reserved(Result<(), Failure>),
    /// Its values written as text, counted.
    Counted(Result<Texts, Failure>),
    /// The page made its stored file, or couldn't.
    Made(Result<(), String>),
    Registered(Result<(), Failure>),
    /// The stored file's bytes so far, read through the page's handle:
    /// while it copies, and once more as the `COPY` answers (heard while
    /// DuckDB lets go of the file), so the save says the whole.
    Wrote(u64),
    /// What a workbook's cells couldn't hold, counted as it was written:
    /// before the answer that it's written.
    Told(Texts),
    Copied(Result<(), Failure>),
    /// DuckDB's own file read out (the workbench holds its bytes).
    ReadOut(Result<(), Failure>),
    /// DuckDB let go of the file: however it answered, but down, which
    /// ends nothing.
    Released(Result<(), Failure>),
    /// The save answered: its bytes as saved, or why not.
    Saved(Result<u64, String>),
    /// Its Stop, "Stop it?" answered yes, or a correction pressed.
    Stop,
    ViewClosed,
    FileClosed,
    EngineDown,
    /// The table its view's rows were in is gone, DuckDB up (the views'
    /// database ended, `crate::recovery`): why, in words.
    RowsLost(String),
    /// A page call with no answer of its own threw.
    Threw(String),
}

/// How the page saves the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Save {
    /// The stored file copied to the file picked.
    Picked(Stored),
    /// The stored file downloaded.
    Download(Stored),
    /// The bytes read out of DuckDB's memory downloaded.
    Bytes,
}

/// The command's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Queued: the command's own words.
    Queued,
    Said(String),
}

/// What the workbench does for an export, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Open the save dialog; answered by [`Event::Picked`].
    Pick,
    /// Log its entry and queue its task, or say why not; answered at once
    /// by [`Event::Queued`], [`Event::SortHeld`], or [`Event::Unqueued`].
    Queue,
    /// Admit it by its peak, read its estimate for its rows as they stand
    /// now and the storage's room; answered by [`Event::Admitted`].
    Admit,
    /// Fetch what writes its format; answered by [`Event::Loaded`].
    Load,
    /// Read its size; answered by [`Event::Measured`].
    Measure,
    /// Admit it by its measured size, where its peak is over the one it was
    /// admitted by; answered by [`Event::Reserved`].
    Reserve(Estimate),
    /// Count its values written as text; answered by [`Event::Counted`].
    Count,
    /// The page makes stored file `Stored` under this tab's lock.
    Make(Stored),
    /// DuckDB registers it by its path, or what writes a workbook opens it.
    Register(Stored),
    /// The `COPY`, or a workbook's rows, its request the workbench's, for the cancel.
    Copy(Name),
    /// Read the stored file's bytes as it grows, while it copies.
    Watch(Stored),
    /// DuckDB's own file read out.
    ReadOut(u64),
    /// DuckDB lets go of the file.
    Release(Name),
    Save(Save),
    /// Cancel DuckDB's request in flight.
    Cancel,
    /// Remove stored file `Stored` and let its lock go.
    Remove(Stored),
    /// Keep it for "Save again": the one kept copy, its entry `entry`.
    Keep {
        stored: Stored,
        entry: u32,
    },
    /// No copy is kept for "Save again" any more.
    Unkeep,
    /// Its entry says `said` (an error where it failed).
    Settle {
        entry: u32,
        said: Said,
    },
    /// The live region says it, once.
    News(String),
    /// The notice says its end, over the file it was written from.
    Notice {
        text: String,
        error: bool,
    },
    /// The last export's notice goes: one is queued.
    ClearNotice,
    /// The exports DuckDB's stop failed, one notice, said again with the
    /// recovery's.
    StoppedNotice(String),
    /// The prompt on leaving: on while some export is between its turn and
    /// its end.
    Writing(bool),
    /// Its turn ends: the next task starts.
    EndTurn,
    /// It ended while it waited: its task leaves the queue.
    Dequeue,
    /// The storage's room read again.
    ReadRoom,
    Answer(Answer),
}

/// How an export ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Saved,
    HandedOver,
    Stopped,
    Failed,
    Dropped,
}

/// The step a stopping export waits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Admit,
    Measure,
    Reserve,
    Count,
    Register,
    Copy,
    ReadOut,
    Release,
}

/// What a stopping export ends as once it has let go of what it made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    Stopped,
    Failed(String),
    Unmeasured(String),
    /// The opened file, by its name, changed on disk under it.
    Changed(String),
    /// DuckDB stopped under it.
    Down,
}

/// Where an export is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Picking,
    Queuing,
    SortHeld,
    Queued,
    Admitting,
    Loading,
    Measuring,
    Reserving,
    Counting,
    Making,
    Registering,
    Copying,
    ReadingOut,
    Releasing,
    Saving,
    Stopping { step: Step, ending: Ending },
    Ended(End),
}

/// Gives each export its id and each file its number, across files.
#[derive(Debug, Default)]
pub struct Ids {
    export: u64,
    stored: u64,
    built: u64,
}

impl Ids {
    fn export(&mut self) -> ExportId {
        self.export += 1;
        ExportId(self.export)
    }

    fn stored(&mut self) -> Stored {
        self.stored += 1;
        Stored(self.stored)
    }

    fn built(&mut self) -> u64 {
        self.built += 1;
        self.built
    }
}

/// One export.
#[derive(Debug, Clone)]
pub struct Machine {
    view: ViewId,
    name: String,
    storage: bool,
    /// What writes its format is fetched first.
    loads: bool,
    /// The name picked in the save dialog; none to download.
    picked: Option<String>,
    entry: Option<u32>,
    stage: Stage,
    /// Its stored file, once named.
    stored: Option<Stored>,
    /// Its file in DuckDB's memory, once named.
    built: Option<u64>,
    /// Whether DuckDB holds a name for its file.
    registered: bool,
    /// Whether it holds its turn in the queue.
    turn: bool,
    /// Whether the file it was written from is still open.
    file_open: bool,
    room: Option<Storage>,
    estimate: Option<Estimate>,
    /// Its bytes written so far, where they're counted (0 from its turn).
    done: Option<u64>,
    /// Its bytes as last read through the page's handle: none before a
    /// read has landed.
    read: Option<u64>,
    /// Whether it counts the values it writes as text.
    count: Count,
    /// What it says of them.
    texts: Texts,
    /// What it says of the cells its file's reading emptied.
    emptied: Vec<String>,
    /// Ends with a down failure: DuckDB's stop's notice names it.
    down: bool,
    /// What its entry said as it ended.
    last: Option<Said>,
}

/// Effects of one export, in order.
type Out = Vec<Effect>;

impl Machine {
    fn new(press: Press) -> (Self, Out) {
        let machine = Machine {
            view: press.view,
            name: press.name,
            storage: press.storage,
            loads: press.format == Format::Xlsx,
            picked: None,
            entry: None,
            stage: Stage::Picking,
            stored: None,
            built: None,
            registered: false,
            turn: false,
            file_open: true,
            room: None,
            estimate: None,
            done: None,
            read: None,
            count: Count::None,
            texts: Texts::None,
            emptied: Vec::new(),
            down: false,
            last: None,
        };
        // The dialog opens on the press, before anything is written; one
        // the browser has none of downloads.
        if press.storage && press.pickable {
            (machine, vec![Effect::Pick])
        } else {
            let mut machine = machine;
            machine.stage = Stage::Queuing;
            (machine, vec![Effect::Queue])
        }
    }

    pub fn view(&self) -> ViewId {
        self.view
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn entry(&self) -> Option<u32> {
        self.entry
    }

    /// Whether it's between its turn and its end: the prompt on leaving.
    pub fn writes(&self) -> bool {
        !matches!(
            self.stage,
            Stage::Picking | Stage::Queuing | Stage::SortHeld | Stage::Queued | Stage::Ended(_)
        )
    }

    /// Whether a Stop would stop it (waiting or written, not stopping,
    /// not past DuckDB): Share's views being written, the questions before
    /// a close, its task's Stop.
    pub fn stoppable(&self) -> bool {
        matches!(
            self.stage,
            Stage::Queued
                | Stage::Admitting
                | Stage::Loading
                | Stage::Measuring
                | Stage::Reserving
                | Stage::Counting
                | Stage::Making
                | Stage::Registering
                | Stage::Copying
                | Stage::ReadingOut
                | Stage::Releasing
        )
    }

    /// Whether it holds its turn.
    pub fn holds_turn(&self) -> bool {
        self.turn
    }

    pub fn ended(&self) -> bool {
        matches!(self.stage, Stage::Ended(_))
    }

    /// Its bytes copied, while it copies.
    pub fn copying(&self) -> bool {
        self.stage == Stage::Copying
    }

    fn writing(&self) -> Said {
        Said::Writing {
            name: self.name.clone(),
            done: self.done,
            estimate: self.estimate,
        }
    }

    fn settle(&self, said: Said, out: &mut Out) {
        if let Some(entry) = self.entry {
            out.push(Effect::Settle { entry, said });
        }
    }

    fn handle(&mut self, event: Event, ids: &mut Ids) -> Out {
        let mut out = Vec::new();
        match self.stage.clone() {
            Stage::Picking => self.picking(event, &mut out),
            Stage::Queuing => self.queuing(event, &mut out),
            Stage::SortHeld => self.sort_held(event, &mut out),
            Stage::Queued => self.queued(event, &mut out),
            Stage::Saving => self.saving(event, &mut out),
            Stage::Stopping { step, ending } => self.stopping(step, ending, event, &mut out),
            Stage::Ended(_) => {}
            _ => self.running(event, ids, &mut out),
        }
        out
    }

    /// Ends before its task: its command answered, nothing else.
    fn drop_with(&mut self, words: String, out: &mut Out) {
        self.stage = Stage::Ended(End::Dropped);
        out.push(Effect::Answer(Answer::Said(words)));
    }

    fn picking(&mut self, event: Event, out: &mut Out) {
        match event {
            Event::Picked(Pick::Canceled) => self.drop_with(CANCELED.into(), out),
            Event::Picked(pick) => {
                if let Pick::File(name) = pick {
                    self.picked = Some(name);
                }
                self.stage = Stage::Queuing;
                out.push(Effect::Queue);
            }
            Event::Threw(why) => self.drop_with(self.failed(why).words(), out),
            // Its view, its file, and DuckDB are read as it's queued.
            _ => {}
        }
    }

    fn queuing(&mut self, event: Event, out: &mut Out) {
        match event {
            Event::Queued { entry, waiting: _ } => {
                self.entry = Some(entry);
                self.stage = Stage::Queued;
                self.settle(
                    Said::Waiting {
                        name: self.name.clone(),
                    },
                    out,
                );
                out.push(Effect::ClearNotice);
                out.push(Effect::Answer(Answer::Queued));
            }
            Event::SortHeld => self.stage = Stage::SortHeld,
            Event::Unqueued(gone) => self.drop_with(gone.words().into(), out),
            Event::Threw(why) => self.drop_with(self.failed(why).words(), out),
            _ => {}
        }
    }

    fn sort_held(&mut self, event: Event, out: &mut Out) {
        match event {
            Event::SortSettled => {
                self.stage = Stage::Queuing;
                out.push(Effect::Queue);
            }
            Event::ViewClosed => self.drop_with(Gone::ViewClosed.words().into(), out),
            Event::FileClosed => self.drop_with(Gone::FileChanged.words().into(), out),
            Event::Stop => self.drop_with(Gone::Stopped.words().into(), out),
            Event::Threw(why) => self.drop_with(self.failed(why).words(), out),
            // DuckDB is read as it's queued.
            _ => {}
        }
    }

    fn queued(&mut self, event: Event, out: &mut Out) {
        match event {
            Event::Turn => {
                self.turn = true;
                self.stage = Stage::Admitting;
                if self.storage {
                    self.done = Some(0);
                }
                let writing = self.writing();
                out.extend(writing.news().map(Effect::News));
                self.settle(writing, out);
                out.push(Effect::Admit);
            }
            Event::Stop | Event::ViewClosed => self.end(Ending::Stopped, out),
            Event::FileClosed => {
                self.file_open = false;
                self.end(Ending::Stopped, out);
            }
            Event::EngineDown => self.end(Ending::Down, out),
            Event::Threw(why) | Event::RowsLost(why) => self.end(Ending::Failed(why), out),
            _ => {}
        }
    }

    /// From its admission to DuckDB letting go of the file.
    fn running(&mut self, event: Event, ids: &mut Ids, out: &mut Out) {
        match (self.stage.clone(), event) {
            (_, Event::Stop | Event::ViewClosed) => self.stop(Ending::Stopped, out),
            (_, Event::FileClosed) => {
                self.file_open = false;
                self.stop(Ending::Stopped, out);
            }
            // Its rows are all in the file.
            (Stage::ReadingOut | Stage::Releasing, Event::RowsLost(_)) => {}
            (_, Event::Threw(why) | Event::RowsLost(why)) => {
                self.stop(Ending::Failed(why), out);
            }
            (_, Event::EngineDown) => self.forgotten(out),
            // Down: DuckDB's stop ends it.
            (
                _,
                Event::Admitted(Err(Failure::Down))
                | Event::Measured(Err(Failure::Down))
                | Event::Reserved(Err(Failure::Down))
                | Event::Counted(Err(Failure::Down))
                | Event::Registered(Err(Failure::Down))
                | Event::Copied(Err(Failure::Down))
                | Event::ReadOut(Err(Failure::Down))
                | Event::Released(Err(Failure::Down)),
            ) => {}
            (Stage::Admitting, Event::Admitted(Ok(admission))) => {
                self.room = Some(admission.room);
                self.count = admission.count;
                self.emptied = admission.emptied;
                if self.storage && admission.room == Storage::None {
                    return self.end(Ending::Failed(NO_STORAGE.into()), out);
                }
                if let Some(why) = admission.holds.refusal() {
                    return self.end(Ending::Failed(lowered(&why)), out);
                }
                self.estimate = admission.estimate;
                if self.loads {
                    self.stage = Stage::Loading;
                    self.settle(
                        Said::Loading {
                            name: self.name.clone(),
                        },
                        out,
                    );
                    out.push(Effect::Load);
                    return;
                }
                self.size(ids, out);
            }
            (Stage::Loading, Event::Loaded(Ok(()))) => self.size(ids, out),
            // Nothing of it is made yet.
            (Stage::Loading, Event::Loaded(Err(why))) => self.end(Ending::Failed(why), out),
            (Stage::Measuring, Event::Measured(Ok(estimate))) => {
                if self.judge(estimate, out) {
                    self.stage = Stage::Reserving;
                    out.push(Effect::Reserve(estimate));
                }
            }
            (Stage::Reserving, Event::Reserved(Ok(()))) => self.count_or_write(ids, out),
            (Stage::Measuring, Event::Measured(Err(Failure::Error(why)))) => {
                self.end(Ending::Unmeasured(why), out);
            }
            // A count that fails never fails the export: it's said.
            (Stage::Counting, Event::Counted(counted)) => {
                self.texts = counted.unwrap_or(Texts::Uncounted);
                self.write(ids, out);
            }
            (Stage::Making, Event::Made(Ok(()))) => {
                if let Some(stored) = self.stored {
                    self.stage = Stage::Registering;
                    out.push(Effect::Register(stored));
                }
            }
            (Stage::Making, Event::Made(Err(why))) => self.let_go(Ending::Failed(why), out),
            (Stage::Registering, Event::Registered(Ok(()))) => {
                if let Some(stored) = self.stored {
                    self.registered = true;
                    self.stage = Stage::Copying;
                    out.push(Effect::Copy(Name::Stored(stored)));
                    out.push(Effect::Watch(stored));
                }
            }
            (Stage::Copying, Event::Wrote(bytes)) if self.storage => {
                self.done = Some(bytes);
                self.read = Some(bytes);
                self.settle(self.writing(), out);
            }
            (Stage::Copying, Event::Told(texts)) => self.texts = texts,
            // The last read, as the `COPY` answered: what the save copies.
            (Stage::Releasing, Event::Wrote(bytes)) if self.storage => {
                self.done = Some(bytes);
                self.read = Some(bytes);
            }
            (Stage::Copying, Event::Copied(Ok(()))) => match self.built {
                Some(built) => {
                    self.stage = Stage::ReadingOut;
                    out.push(Effect::ReadOut(built));
                }
                None => self.release(out),
            },
            (Stage::ReadingOut, Event::ReadOut(Ok(()))) => self.release(out),
            (Stage::Releasing, Event::Released(_)) => {
                self.registered = false;
                self.save(out);
            }
            // A failure of the step under way: what was made let go.
            (Stage::Admitting, Event::Admitted(Err(failure)))
            | (Stage::Measuring, Event::Measured(Err(failure)))
            | (Stage::Reserving, Event::Reserved(Err(failure)))
            | (Stage::Registering, Event::Registered(Err(failure)))
            | (Stage::Copying, Event::Copied(Err(failure)))
            | (Stage::ReadingOut, Event::ReadOut(Err(failure))) => {
                let ending = match failure {
                    Failure::Error(why) => Ending::Failed(why),
                    Failure::Changed(file) => Ending::Changed(file),
                    Failure::Canceled | Failure::Down => Ending::Stopped,
                };
                self.let_go(ending, out);
            }
            _ => {}
        }
    }

    /// Judged by its size where it's known, or measured first.
    fn size(&mut self, ids: &mut Ids, out: &mut Out) {
        if let Some(estimate) = self.estimate {
            if self.judge(estimate, out) {
                self.count_or_write(ids, out);
            }
            return;
        }
        self.stage = Stage::Measuring;
        self.settle(
            Said::Measuring {
                name: self.name.clone(),
                in_memory: !self.storage,
            },
            out,
        );
        out.push(Effect::Measure);
    }

    /// Its size known: judged against the room or the cap, and ended where
    /// it's over. Whether it goes on.
    fn judge(&mut self, estimate: Estimate, out: &mut Out) -> bool {
        self.estimate = Some(estimate);
        let storage = self.room.unwrap_or(Storage::None);
        if let Some(why) = room(estimate, storage).refusal() {
            self.end(Ending::Failed(lowered(&why)), out);
            return false;
        }
        true
    }

    /// Judged and admitted: written, its values written as text counted
    /// first where they are.
    fn count_or_write(&mut self, ids: &mut Ids, out: &mut Out) {
        match self.count {
            Count::None => {}
            Count::LeftOut => self.texts = Texts::Uncounted,
            Count::Read => {
                self.stage = Stage::Counting;
                self.settle(
                    Said::Counting {
                        name: self.name.clone(),
                    },
                    out,
                );
                out.push(Effect::Count);
                return;
            }
        }
        self.write(ids, out);
    }

    /// Judged and counted: the file made and written.
    fn write(&mut self, ids: &mut Ids, out: &mut Out) {
        self.settle(self.writing(), out);
        if self.storage {
            // The holder drops a kept copy before the make: the room
            // counted it as free (`Exports::carry`).
            let stored = ids.stored();
            self.stored = Some(stored);
            self.stage = Stage::Making;
            out.push(Effect::Make(stored));
        } else {
            let built = ids.built();
            self.built = Some(built);
            self.registered = true;
            self.stage = Stage::Copying;
            out.push(Effect::Copy(Name::Built(built)));
        }
    }

    /// The name DuckDB writes to.
    fn duckdb_name(&self) -> Option<Name> {
        match (self.stored, self.built) {
            (Some(stored), _) => Some(Name::Stored(stored)),
            (None, Some(built)) => Some(Name::Built(built)),
            (None, None) => None,
        }
    }

    fn release(&mut self, out: &mut Out) {
        self.stage = Stage::Releasing;
        if let Some(name) = self.duckdb_name() {
            out.push(Effect::Release(name));
        }
    }

    /// Past DuckDB: the save, with no Stop.
    fn save(&mut self, out: &mut Out) {
        self.stage = Stage::Saving;
        let save = match (self.stored, &self.picked) {
            (Some(stored), Some(_)) => {
                self.settle(
                    Said::Saving {
                        name: self.name.clone(),
                        bytes: self.read,
                    },
                    out,
                );
                Save::Picked(stored)
            }
            (Some(stored), None) => Save::Download(stored),
            (None, _) => Save::Bytes,
        };
        out.push(Effect::Save(save));
    }

    fn saving(&mut self, event: Event, out: &mut Out) {
        match event {
            Event::Saved(Ok(bytes)) => {
                let name = self.name.clone();
                let texts = self.texts.clone();
                let emptied = self.emptied.clone();
                let said = match (&self.picked, self.stored) {
                    (Some(picked), stored) => {
                        out.extend(stored.map(Effect::Remove));
                        Said::Saved {
                            name,
                            to: Saved::Picked(picked.clone()),
                            bytes,
                            copy: Copy::None,
                            texts,
                            emptied,
                        }
                    }
                    // A download's copy is kept for "Save again", but
                    // not for a file closed since.
                    (None, Some(stored)) if self.file_open => {
                        if let Some(entry) = self.entry {
                            out.push(Effect::Keep { stored, entry });
                        }
                        Said::Sent {
                            name,
                            bytes,
                            copy: Copy::Kept,
                            texts,
                            emptied,
                        }
                    }
                    (None, stored) => {
                        out.extend(stored.map(Effect::Remove));
                        Said::Sent {
                            name,
                            bytes,
                            copy: Copy::None,
                            texts,
                            emptied,
                        }
                    }
                };
                self.stored = None;
                let end = match said {
                    Said::Sent { .. } => End::HandedOver,
                    _ => End::Saved,
                };
                self.close(said, false, end, out);
            }
            Event::Saved(Err(why)) => {
                out.extend(self.stored.take().map(Effect::Remove));
                self.close(self.failed(why), true, End::Failed, out);
            }
            // A save that throws fails as one that answers so.
            Event::Threw(why) => self.saving(Event::Saved(Err(why)), out),
            // Its file closed: its turn ends, so the next file's tasks
            // don't wait for a save of the last one, which goes on.
            Event::FileClosed => {
                self.file_open = false;
                if std::mem::take(&mut self.turn) {
                    out.push(Effect::EndTurn);
                }
            }
            // Its turn ended with every task's; the save goes on.
            Event::EngineDown => self.turn = false,
            _ => {}
        }
    }

    /// A Stop, or a throw, while it runs.
    fn stop(&mut self, ending: Ending, out: &mut Out) {
        let step = match self.stage {
            Stage::Admitting => Step::Admit,
            Stage::Measuring => {
                out.push(Effect::Cancel);
                Step::Measure
            }
            Stage::Reserving => Step::Reserve,
            Stage::Counting => {
                out.push(Effect::Cancel);
                Step::Count
            }
            // Neither the page's fetch nor its make is DuckDB's: a file's name
            // goes now, and the page removes it as it lands.
            Stage::Loading | Stage::Making => return self.let_go(ending, out),
            Stage::Registering => Step::Register,
            Stage::Copying => {
                out.push(Effect::Cancel);
                Step::Copy
            }
            Stage::ReadingOut => Step::ReadOut,
            Stage::Releasing => Step::Release,
            _ => return,
        };
        self.stage = Stage::Stopping { step, ending };
    }

    fn stopping(&mut self, step: Step, ending: Ending, event: Event, out: &mut Out) {
        let answered = match (step, event) {
            (_, Event::EngineDown) => {
                self.turn = false;
                self.registered = false;
                return self.let_go(ending, out);
            }
            (_, Event::FileClosed) => {
                self.file_open = false;
                false
            }
            // Down: DuckDB's stop ends it.
            (
                _,
                Event::Admitted(Err(Failure::Down))
                | Event::Measured(Err(Failure::Down))
                | Event::Reserved(Err(Failure::Down))
                | Event::Counted(Err(Failure::Down))
                | Event::Registered(Err(Failure::Down))
                | Event::Copied(Err(Failure::Down))
                | Event::ReadOut(Err(Failure::Down))
                | Event::Released(Err(Failure::Down)),
            ) => false,
            (Step::Register, Event::Registered(Ok(()))) => {
                self.registered = true;
                true
            }
            (Step::Release, Event::Released(_)) => {
                self.registered = false;
                true
            }
            (Step::Admit, Event::Admitted(_))
            | (Step::Measure, Event::Measured(_))
            | (Step::Reserve, Event::Reserved(_))
            | (Step::Count, Event::Counted(_))
            | (Step::Register, Event::Registered(_))
            | (Step::Copy, Event::Copied(_))
            | (Step::ReadOut, Event::ReadOut(_)) => true,
            _ => false,
        };
        if answered {
            self.let_go(ending, out);
        }
    }

    /// What was made let go, nothing further sent, then its end: the name
    /// DuckDB holds dropped (awaited), then the stored file removed.
    fn let_go(&mut self, ending: Ending, out: &mut Out) {
        if self.registered
            && let Some(name) = self.duckdb_name()
        {
            self.stage = Stage::Stopping {
                step: Step::Release,
                ending,
            };
            out.push(Effect::Release(name));
            return;
        }
        out.extend(self.stored.take().map(Effect::Remove));
        self.end(ending, out);
    }

    /// DuckDB stopped under it: its name in DuckDB went with the worker,
    /// its turn with every task's, and it fails.
    fn forgotten(&mut self, out: &mut Out) {
        self.turn = false;
        self.registered = false;
        self.let_go(Ending::Down, out);
    }

    fn end(&mut self, ending: Ending, out: &mut Out) {
        let (said, end) = match ending {
            Ending::Stopped => (Said::Stopped, End::Stopped),
            Ending::Failed(why) => (self.failed(why), End::Failed),
            Ending::Unmeasured(why) => (
                Said::Unmeasured {
                    name: self.name.clone(),
                    why,
                },
                End::Failed,
            ),
            Ending::Changed(file) => (Said::Changed { file }, End::Failed),
            Ending::Down => {
                self.down = true;
                (self.failed(DUCKDB_STOPPED.into()), End::Failed)
            }
        };
        let error = end == End::Failed;
        self.close(said, error, end, out);
    }

    /// Its failure, `why`, said of its file.
    fn failed(&self, why: String) -> Said {
        Said::Failed {
            name: self.name.clone(),
            why,
        }
    }

    /// Its end, said: its entry, the news, the notice over its file (none
    /// for a Stop, nor DuckDB's stop, whose one notice is the holder's),
    /// its turn ended, the room read again.
    fn close(&mut self, said: Said, error: bool, end: End, out: &mut Out) {
        self.settle(said.clone(), out);
        out.extend(said.news().map(Effect::News));
        if self.file_open
            && !self.down
            && let Some(text) = said.notice()
        {
            out.push(Effect::Notice { text, error });
        }
        if std::mem::take(&mut self.turn) {
            out.push(Effect::EndTurn);
        } else if self.stage == Stage::Queued {
            out.push(Effect::Dequeue);
        }
        if self.entry.is_some() {
            out.push(Effect::ReadRoom);
        }
        self.stage = Stage::Ended(end);
        self.last = Some(said);
    }
}

/// `why` with its first letter lowered, after "Couldn't write x.csv:".
fn lowered(why: &str) -> String {
    let mut chars = why.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The copy kept for "Save again".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub id: ExportId,
    pub stored: Stored,
    pub entry: u32,
    /// What its entry says, its copy kept.
    said: Said,
}

impl Kept {
    /// What its entry says, its copy kept.
    pub fn said(&self) -> &Said {
        &self.said
    }
}

/// Every export, under its id, and what spans them.
#[derive(Debug, Default)]
pub struct Exports {
    machines: BTreeMap<ExportId, Machine>,
    ids: Ids,
    kept: Option<Kept>,
    /// The page's `writing` as last set.
    writing: bool,
}

/// Effects, each with the export it's for.
pub type Effects = Vec<(ExportId, Effect)>;

impl Exports {
    pub fn new() -> Self {
        Self::default()
    }

    /// An export pressed: its id, and what it does first.
    pub fn press(&mut self, press: Press) -> (ExportId, Effects) {
        let id = self.ids.export();
        let (machine, out) = Machine::new(press);
        self.machines.insert(id, machine);
        let mut effects = Vec::new();
        self.carry(id, out, &mut effects);
        self.after(id, &mut effects);
        (id, effects)
    }

    /// Export `id`'s event; nothing for one that has ended.
    pub fn handle(&mut self, id: ExportId, event: Event) -> Effects {
        let mut effects = Vec::new();
        self.send(id, event, &mut effects);
        self.after(id, &mut effects);
        effects
    }

    /// View `view` closed: its exports stop, but one saving.
    pub fn view_closed(&mut self, view: ViewId) -> Effects {
        self.each(|machine| machine.view == view, Event::ViewClosed)
    }

    /// The hold on view `view`'s sort ended.
    pub fn sort_settled(&mut self, view: ViewId) -> Effects {
        self.each(
            |machine| machine.view == view && machine.stage == Stage::SortHeld,
            Event::SortSettled,
        )
    }

    /// Every export of view `view`, or every export, stopped: "Stop it?"
    /// answered yes, a correction pressed.
    pub fn stop(&mut self, view: Option<ViewId>) -> Effects {
        self.each(
            |machine| view.is_none_or(|view| machine.view == view),
            Event::Stop,
        )
    }

    /// The file closed: every export hears it, and the kept copy goes.
    pub fn file_closed(&mut self) -> Effects {
        let mut effects = self.each(|_| true, Event::FileClosed);
        if let Some(kept) = &self.kept {
            let id = kept.id;
            self.drop_kept(id, &mut effects);
        }
        effects
    }

    /// The kept copy gone outside an export: removed by the Connections
    /// section's Remove, or found gone at "Save again" (another tab's
    /// Remove). Its entry says it's no longer kept, as at the next
    /// export's make.
    pub fn forget_kept(&mut self) -> Effects {
        let mut effects = Vec::new();
        if let Some(kept) = &self.kept {
            let id = kept.id;
            self.drop_kept(id, &mut effects);
        }
        effects
    }

    /// DuckDB stopped: every export it fails, one notice for them all, the
    /// one that held its turn named first.
    pub fn engine_down(&mut self) -> Effects {
        let mut failing: Vec<(bool, ExportId, String)> = self
            .machines
            .iter()
            .filter(|(_, machine)| machine.stoppable())
            .map(|(id, machine)| (!machine.turn, *id, machine.name.clone()))
            .collect();
        failing.sort();
        let mut effects = self.each(|_| true, Event::EngineDown);
        let names: Vec<String> = failing.iter().map(|(_, _, name)| name.clone()).collect();
        if let (Some((_, first, _)), Some(text)) = (failing.first(), Said::stopped_notice(&names)) {
            effects.push((*first, Effect::StoppedNotice(text)));
        }
        effects
    }

    /// The tables that exports `lost` were to write from are gone, `why` in
    /// words, DuckDB up: each that hadn't written them fails. Their files'
    /// names, in the order they were asked, for the holder's one notice.
    pub fn rows_lost(&mut self, lost: &[ExportId], why: &str) -> (Vec<String>, Effects) {
        let loses = |id: &ExportId, machine: &Machine| {
            machine.stoppable()
                && !matches!(machine.stage, Stage::ReadingOut | Stage::Releasing)
                && lost.contains(id)
        };
        let (ids, names): (Vec<ExportId>, Vec<String>) = self
            .machines
            .iter()
            .filter(|(id, machine)| loses(id, machine))
            .map(|(id, machine)| (*id, machine.name.clone()))
            .unzip();
        let effects = self.each_of(&ids, Event::RowsLost(why.to_owned()));
        (names, effects)
    }

    /// Export `id`, while it hasn't ended.
    pub fn get(&self, id: ExportId) -> Option<&Machine> {
        self.machines.get(&id)
    }

    /// Every export not ended, by id.
    pub fn list(&self) -> impl Iterator<Item = (ExportId, &Machine)> {
        self.machines.iter().map(|(id, machine)| (*id, machine))
    }

    /// Whether a Stop would stop an export of view `view`, or any: the
    /// questions before a close.
    pub fn asks(&self, view: Option<ViewId>) -> bool {
        self.machines
            .values()
            .any(|machine| machine.stoppable() && view.is_none_or(|view| machine.view == view))
    }

    /// The views an export is being written of, not stopping or saving.
    pub fn writing_views(&self) -> Vec<ViewId> {
        let mut views: Vec<ViewId> = self
            .machines
            .values()
            .filter(|machine| machine.stoppable())
            .map(|machine| machine.view)
            .collect();
        views.sort_unstable();
        views.dedup();
        views
    }

    /// Whether the page prompts on leaving.
    pub fn writing(&self) -> bool {
        self.writing
    }

    /// The copy kept for "Save again".
    pub fn kept(&self) -> Option<&Kept> {
        self.kept.as_ref()
    }

    fn each(&mut self, which: impl Fn(&Machine) -> bool, event: Event) -> Effects {
        let ids: Vec<ExportId> = self
            .machines
            .iter()
            .filter(|(_, machine)| which(machine))
            .map(|(id, _)| *id)
            .collect();
        self.each_of(&ids, event)
    }

    fn each_of(&mut self, ids: &[ExportId], event: Event) -> Effects {
        let mut effects = Vec::new();
        for id in ids {
            self.send(*id, event.clone(), &mut effects);
        }
        if let Some(id) = ids.first() {
            self.after(*id, &mut effects);
        }
        effects
    }

    fn send(&mut self, id: ExportId, event: Event, effects: &mut Effects) {
        let Some(machine) = self.machines.get_mut(&id) else {
            return;
        };
        let out = machine.handle(event, &mut self.ids);
        self.carry(id, out, effects);
    }

    /// A machine's effects, with what spans exports done here: a new
    /// stored file drops the kept copy first, and a kept copy replaces the
    /// last.
    fn carry(&mut self, id: ExportId, out: Out, effects: &mut Effects) {
        for effect in out {
            match effect {
                Effect::Make(_) => {
                    if let Some(kept) = &self.kept {
                        let at = kept.id;
                        self.drop_kept(at, effects);
                    }
                    effects.push((id, effect));
                }
                Effect::Keep { stored, entry } => {
                    if let Some(kept) = &self.kept {
                        let at = kept.id;
                        self.drop_kept(at, effects);
                    }
                    let said = self
                        .machines
                        .get(&id)
                        .and_then(|machine| machine.last.clone())
                        .unwrap_or(Said::Stopped);
                    self.kept = Some(Kept {
                        id,
                        stored,
                        entry,
                        said,
                    });
                    effects.push((id, effect));
                }
                effect => effects.push((id, effect)),
            }
        }
    }

    /// The kept copy removed: its entry loses "Save again".
    fn drop_kept(&mut self, id: ExportId, effects: &mut Effects) {
        let Some(kept) = self.kept.take() else {
            return;
        };
        effects.push((id, Effect::Remove(kept.stored)));
        let said = match kept.said {
            Said::Sent {
                name,
                bytes,
                texts,
                emptied,
                ..
            } => Said::Sent {
                name,
                bytes,
                copy: Copy::Gone,
                texts,
                emptied,
            },
            said => said,
        };
        effects.push((
            id,
            Effect::Settle {
                entry: kept.entry,
                said,
            },
        ));
        effects.push((id, Effect::Unkeep));
    }

    /// After every call: an ended export settles where the kept copy's
    /// entry was written, then goes, and the page's `writing` follows.
    fn after(&mut self, id: ExportId, effects: &mut Effects) {
        self.machines.retain(|_, machine| !machine.ended());
        let writing = self.machines.values().any(Machine::writes);
        if writing != self.writing {
            self.writing = writing;
            effects.push((id, Effect::Writing(writing)));
        }
    }
}

/// The shown view's estimates, or those an export measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Estimates {
    pub csv: Option<Estimate>,
    pub xlsx: Option<Estimate>,
    pub parquet: Option<Estimate>,
    pub jsonl: Option<Estimate>,
    /// No JSONL figure could be told from the rows held, a nested value cut
    /// among them (`super::jsonl::held`): an export of it reads its view's
    /// first rows at its turn, as one with no rows held does.
    pub cut: bool,
    /// What a row holds in DuckDB's memory, which a Parquet file's reserve
    /// goes by (`super::width`, `super::Footer::row`).
    pub row: Option<crate::peak::Row>,
    /// A workbook's sheet's XML, with its size (`super::xlsx::large`).
    pub sheet: Option<u64>,
    /// What a workbook's reserve goes by, read with its size
    /// (`crate::peak::Sheet`).
    pub handed: Option<crate::peak::Handed>,
}

impl Estimates {
    /// `format`'s, where it's known.
    pub fn of(self, format: Format) -> Option<Estimate> {
        match format {
            Format::Csv => self.csv,
            Format::Xlsx => self.xlsx,
            Format::Parquet => self.parquet,
            Format::Jsonl => self.jsonl,
        }
    }
}

/// The shown view's estimates as they're read, by key (`K`: the view, its
/// rows' relation, its columns, its rows): an answer is kept only while
/// its key is the one being read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Estimating<K> {
    #[default]
    Unknown,
    Reading(K),
    Known(K, Estimates),
}

impl<K: PartialEq> Estimating<K> {
    /// `key`'s estimates asked for: whether a read must start, the one
    /// under way for another key dropped; none where `key` is read or
    /// known already.
    pub fn ask(&mut self, key: K) -> bool {
        match self {
            Estimating::Reading(asked) | Estimating::Known(asked, _) if *asked == key => false,
            _ => {
                *self = Estimating::Reading(key);
                true
            }
        }
    }

    /// The read for the key asked can't start: unknown, the read under way
    /// dropped.
    pub fn unread(&mut self) {
        *self = Estimating::Unknown;
    }

    /// The read under way gives way to a build that has no room beside it:
    /// whether there was one to drop, unknown until it's asked again. What
    /// is known stays.
    pub fn give_way(&mut self) -> bool {
        let reading = matches!(self, Estimating::Reading(_));
        if reading {
            self.unread();
        }
        reading
    }

    /// A read for `key` answered: kept only while `key` is the one read.
    pub fn landed(&mut self, key: K, estimates: Estimates) -> bool {
        match self {
            Estimating::Reading(asked) if *asked == key => {
                *self = Estimating::Known(key, estimates);
                true
            }
            _ => false,
        }
    }

    /// The estimates of `key`, where they're known.
    pub fn known(&self, key: &K) -> Option<Estimates> {
        match self {
            Estimating::Known(known, estimates) if known == key => Some(*estimates),
            _ => None,
        }
    }

    /// Whether `key` is being read.
    pub fn reading(&self, key: &K) -> bool {
        matches!(self, Estimating::Reading(asked) if asked == key)
    }
}

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;

/// Where a view's CSV or JSONL figure takes its sample from
/// (`docs/DECISIONS.md`, "Scope", 2026-12-11 and 2026-12-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    /// The rows the table holds (a remote file's, where it holds some).
    Held,
    /// A query of the view's first rows: a file from the device, or an
    /// export measuring at its turn under its own ask.
    Read,
    /// None yet: Share's menu over a remote file whose table holds no
    /// rows, which reads none of them.
    None,
}

impl Sample {
    /// Of a `remote` file's view or not, its table `holding` rows or
    /// not, for an export `measuring` at its turn or for Share's menu.
    pub fn of(remote: bool, holding: bool, measuring: bool) -> Self {
        match (remote, holding, measuring) {
            (true, true, _) => Sample::Held,
            (true, false, false) => Sample::None,
            (false, _, _) | (true, false, true) => Sample::Read,
        }
    }
}

/// Whether an export at its turn measures its size by reading its view's
/// first rows from a remote file, a read its ask counts: no figure
/// `known` for its rows in its `format`, its table `holding` none to
/// sample (for JSONL, with a nested value cut among them:
/// `super::jsonl::cut`), and the `footer` unable to give a Parquet file's figure (a view
/// of rows not the file's own).
pub fn reads_first(
    format: Format,
    remote: bool,
    holding: bool,
    footer: bool,
    known: Option<Estimates>,
) -> bool {
    if !remote || !samples(format, footer) || Sample::of(remote, holding, true) != Sample::Read {
        return false;
    }
    known.and_then(|estimates| estimates.of(format)).is_none()
}

/// Whether measuring an export in `format` takes a sample of its rows:
/// a CSV's, a JSONL file's, and a workbook's always, a Parquet file's only where the
/// `footer` can't give its figure (rows not the file's own), which it's then
/// judged by.
pub fn samples(format: Format, footer: bool) -> bool {
    format != Format::Parquet || !footer
}
