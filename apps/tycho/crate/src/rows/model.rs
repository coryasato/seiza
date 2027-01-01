//! The machine's model test: random sequences of every event it takes,
//! over several views' machines and one fake engine ([`Model`]), with what
//! must always hold checked after every event ([`Model::check`]).
//!
//! A sequence is plain data ([`Do`]), made from a seed ([`sequence`]) and
//! defined whatever came before it: an event for a view that isn't there,
//! or a job that isn't out, does nothing. So a sequence that fails is
//! shortened by deleting its events one at a time while it still fails
//! ([`shorten`]), and printed as a test to paste below ([`pasted`]).
//!
//! The engine can stop at any event, and the file's recovery
//! (`crate::recovery`) sits above the views' machines: what the fake
//! engine does then, and what must hold of it, is `model/recovering.rs`.
//!
//! Four things are held of every sequence:
//!
//! - [`Model::always`]: the invariants after every event, and after a
//!   drain (the engine up and the file back, every view shown, every job
//!   out landed) everything at rest. One is held where it happens
//!   ([`Do::Reorder`]): a view settled on some filters, asked for the
//!   same ones in another order, builds nothing and says the same count
//!   (`docs/DECISIONS.md`, "Scope", 2026-12-06), and one after each
//!   failure ([`Model::failed_to_screen`]): one that leaves the rows on
//!   screen still to come, nothing asked beyond them and no step over
//!   them but ones that changed none, leaves nothing waiting for other
//!   rows. A sort's copy refused is never built again until the visitor
//!   asks the view for rows or corrects the reading ([`Model::start`]);
//! - [`Model::parked`]: a view parked and shown again around any stretch
//!   of it ends where it would have without;
//! - [`Model::undone`]: `undo` pressed again and again goes to an earlier
//!   entry each time and says no going back refused twice;
//! - [`Model::recovered`]: the engine stopped anywhere in it and
//!   recovered ends where the same events end with no stop, less the
//!   build that was running; and the views' database ended there, with no
//!   table to name, ends where they do.
//!
//! `cargo test -p tycho rows::model` runs [`COUNT`] seeds from 1;
//! `ROWS_MODEL_SEED` and `ROWS_MODEL_COUNT` set the first and how many.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use super::tests::{Logged, Reply, by, filter, keep_line, refusal, write};
use super::*;
use crate::recovery::Recovery;
use recovering::{Blamed, Engine, FileIs, NO_VIEW, Reached, STOPPED, Up};

mod recovering;

/// The seeds an ordinary run tries.
const COUNT: u64 = 3_000;

/// `Z` keeps no row.
const FILTERS: [&str; 4] = ["A", "B", "C", "Z"];
const SORTS: [&str; 2] = ["s", "t"];
const MOST_VIEWS: usize = 4;
const WHY: &str = "it needs more memory than is free";
const REFUSED: &str = "Couldn't go back: a column is gone.";
/// Every group's rows a task's index keeps.
const MADE: u64 = 600;

/// One thing that happens. The first field of most is the view, by the
/// order the views opened in (0 is the file's own).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    /// A step adding a filter (one already there: a step changing nothing).
    Filter(usize, &'static str),
    /// A step clearing one.
    Clear(usize, &'static str),
    /// A step setting the sort, or clearing it.
    Sort(usize, Option<&'static str>),
    /// A step that changes no rows.
    Hide(usize),
    /// A step asking the same filters in another order: no rows change.
    Reorder(usize),
    /// An action adding a filter and setting the sort.
    FilterSort(usize, &'static str, &'static str),
    /// A step clearing one filter and adding another.
    Swap(usize, &'static str, &'static str),
    /// An action clearing a filter and setting the sort.
    ClearSort(usize, &'static str, &'static str),
    /// A header arrow's sort.
    /// The table cleared a sort it refused.
    Unsorted(usize),
    Undo(usize),
    /// The way back on the view's n-th entry that has one.
    Back(usize, usize),
    /// The view's job out is in.
    Land(usize),
    /// It failed, or was refused.
    Fail(usize),
    /// The answer of a job the view gave up, its n-th: in (`true`) or
    /// failed.
    Late(usize, usize, bool),
    /// An answer for a job the view never started.
    Stray(usize, bool),
    StopBuild(usize),
    /// The sort's Stop; `true`: the controller would refuse the state it
    /// goes back to.
    StopSort(usize, bool),
    /// A filter's row's Stop; `true`: the controller would refuse the
    /// state it goes back to.
    StopFilter(usize, &'static str, bool),
    /// The controller refused the state the log fell back to.
    Refused(usize),
    /// A view opens, parked: every group's rows, its rows a task's to
    /// make, and the filter and sort it opens with.
    Open(bool, bool, Option<&'static str>, Option<&'static str>),
    /// "Show rows": a view of the file's rows under these filters (one
    /// named twice is one filter) and this sort opens, parked; or, where a
    /// view of the file's rows is open on the same filters in any order,
    /// that one is shown and none opens.
    Rows([&'static str; 3], Option<&'static str>),
    /// A duplicate of a view whose rows a task stored as a table (a
    /// grouping's, a pivot's), made already: it opens, parked, on the same
    /// table with the same filters and sort, and after a stop one task
    /// makes the table again for every view that read it.
    Share(usize),
    /// The rows a task makes for the view are in.
    Made(usize),
    /// A pivot's values are read, its task still making its rows: the
    /// filter and the sort its opening was written with on their columns.
    Spread(usize, Option<&'static str>, Option<&'static str>),
    /// The task making the view's rows failed.
    Unmade(usize),
    Park(usize),
    Show(usize),
    Close(usize),
    /// The file is replaced: another is opened, and stays in its first
    /// read.
    Replace,
    /// The visitor closes the file (the offer's "Close the file" too).
    CloseFile,
    /// The file's first open was slow, said of it from here on: its
    /// recovery is offered, not begun.
    Slow,
    /// The engine stops, the view's build the one the queue ran.
    Stop(Option<usize>),
    /// It stops answering, until it is stopped.
    Wedge,
    /// "Restart DuckDB".
    Restart,
    /// The stop Restart asked for is reported.
    Heard,
    /// The offer's "Read it again".
    ReadAgain,
    /// The new engine is loaded and locked.
    Ready,
    /// It failed to load or lock.
    Unstarted,
    /// The file is open again as it was.
    Reopened,
    /// Its bytes aren't those opened: found as it opens again, or, with
    /// no reopening under way, a remote file's by a later read
    /// ([`Model::moved`]).
    Changed,
    /// It opens with other rows.
    Reshaped,
    /// It can't be opened again.
    Unopened,
    /// The status bar's Retry.
    Retry,
    /// A step of the engine's start goes unanswered for long.
    Silent,
    /// It answered after all.
    Answered,
    /// The visitor corrects how the file is read: it is read again.
    Correct,
    /// The correction's read ends, the file's rows its own.
    Reread,
    /// The correction's read made no rows.
    Unread,
    /// A checkpoint ends the views' database, the engine up: as the
    /// view's table was stored, or with none to name.
    Ended(Option<usize>),
    /// It is put back, empty.
    PutBack,
    /// It can't be.
    NotPutBack,
    /// "Try again" on a view whose rows couldn't be built again.
    TryAgain(usize),
    /// [`Model::recovered`]'s stop, which it leaves out to compare; and
    /// what stands for it there: the view's build failed in the stop's
    /// words, and an entry in the log where the stop's mark would be.
    Compared(Option<usize>),
    Blamed(usize),
    Note,
    /// [`Model::parked`]'s park and show, the pair it leaves out to
    /// compare.
    Away(usize),
    Return(usize),
}

impl Do {
    fn word(&self) -> &'static str {
        match self {
            Do::Filter(..) => "filter",
            Do::Clear(..) => "clear",
            Do::Sort(..) => "sort",
            Do::Hide(..) => "hide",
            Do::Reorder(..) => "reorder",
            Do::FilterSort(..) => "filter_sort",
            Do::Swap(..) => "swap",
            Do::ClearSort(..) => "clear_sort",
            Do::Unsorted(..) => "unsorted",
            Do::Undo(..) => "undo",
            Do::Back(..) => "back",
            Do::Land(..) => "land",
            Do::Fail(..) => "fail",
            Do::Late(..) => "late",
            Do::Stray(..) => "stray",
            Do::StopBuild(..) => "stop_build",
            Do::StopSort(..) => "stop_sort",
            Do::StopFilter(..) => "stop_filter",
            Do::Refused(..) => "refused",
            Do::Open(..) => "open",
            Do::Rows(..) => "rows",
            Do::Share(..) => "share",
            Do::Made(..) => "made",
            Do::Spread(..) => "spread",
            Do::Unmade(..) => "unmade",
            Do::Park(..) | Do::Away(..) => "park",
            Do::Show(..) | Do::Return(..) => "show",
            Do::Close(..) => "close",
            Do::Replace => "replace",
            Do::CloseFile => "close_file",
            Do::Slow => "slow",
            Do::Stop(..) | Do::Compared(..) => "stop",
            Do::Wedge => "wedge",
            Do::Restart => "restart",
            Do::Heard => "heard",
            Do::ReadAgain => "read_again",
            Do::Ready => "ready",
            Do::Unstarted => "unstarted",
            Do::Reopened => "reopened",
            Do::Changed => "changed",
            Do::Reshaped => "reshaped",
            Do::Unopened => "unopened",
            Do::Retry => "retry",
            Do::Silent => "silent",
            Do::Answered => "answered",
            Do::Correct => "correct",
            Do::Reread => "reread",
            Do::Unread => "unread",
            Do::Ended(..) => "ended",
            Do::PutBack => "put_back",
            Do::NotPutBack => "not_put_back",
            Do::TryAgain(..) => "try_again",
            Do::Blamed(..) => "blamed",
            Do::Note => "note",
        }
    }

    /// Something of the engine's stopping, or of its recovery.
    fn engines(&self) -> bool {
        matches!(
            self,
            Do::Stop(_)
                | Do::Compared(_)
                | Do::Wedge
                | Do::Restart
                | Do::Heard
                | Do::ReadAgain
                | Do::Ready
                | Do::Unstarted
                | Do::Reopened
                | Do::Changed
                | Do::Reshaped
                | Do::Unopened
                | Do::Retry
                | Do::Silent
                | Do::Answered
                | Do::Correct
                | Do::Reread
                | Do::Unread
                | Do::Ended(_)
                | Do::PutBack
                | Do::NotPutBack
                | Do::TryAgain(_)
        )
    }
}

/// Which Stop was pressed.
enum Stopped {
    Build,
    /// A sort's or a filter's Stop whose way back the controller refuses:
    /// the whole build stops in its place.
    Whole,
    Sort,
    /// One filter's, and whether the filter waited to be stopped.
    Filter(Filter, bool),
}

/// What a sort's copy is of: views sorted alike over the same rows read
/// one (the engine's `Copies`).
#[derive(Debug, Clone, PartialEq)]
struct Key {
    /// The view whose condition the rows keep (every group's rows); none
    /// for the file's.
    source: Option<usize>,
    filters: Filters,
    sort: SortView,
}

#[derive(Debug, Clone, PartialEq)]
enum Makes {
    Index(Filters),
    Copy(Key),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ran {
    Running,
    GivenUp,
    In,
    Failed,
    /// The engine stopped under it.
    Lost,
}

/// A job the fake engine was asked for.
#[derive(Debug)]
struct Asked {
    view: usize,
    makes: Makes,
    ran: Ran,
    /// The event that started it.
    started: usize,
    /// The engine's generation it was asked of.
    generation: u64,
}

/// A sorted copy in the engine's pool, kept while anything holds it: a
/// view's wait or a view's table, each named by the job that asked.
#[derive(Debug)]
struct Shared {
    key: Key,
    holders: BTreeSet<JobId>,
}

struct View {
    machine: Machine,
    conditioned: bool,
    current: Option<EntryId>,
    controller: Rows,
    /// What its table draws, and the index and the copy it reads.
    table: Rows,
    table_index: Option<JobId>,
    table_copy: Option<JobId>,
    /// The notice's lines it said, but the clears (the visitor's, which a
    /// parked view never sends, and the rows landing).
    notices: Vec<Notice>,
    /// The frame's line, as the workbench keeps it from them.
    line: Option<Notice>,
    /// Jobs given up whose answer may still come.
    late: Vec<JobId>,
    /// A task makes its rows and hasn't answered: the fake engine's, kept
    /// apart from the machine's `making`, so a task's answer the machine
    /// never takes in is seen.
    task: bool,
    /// The event its task was last queued at.
    queued: usize,
    /// Its table draws rows: none since the engine stopped under it, or
    /// before a task has made them.
    drawn: bool,
    /// Times a step was refused on it while DuckDB was down, the line
    /// left in its place.
    waiting_said: u64,
    /// The engine stopped under it at least once.
    lost: bool,
    /// A view of the file's rows, its filters its own ("Show rows"): one
    /// a later "Show rows" of the same filters switches to.
    plain: bool,
    /// The table a task stored that it reads, by the view it was first
    /// made for: its duplicates' too.
    family: Option<usize>,
    /// Its pivot's values were read.
    spread: bool,
    /// The sorts' copies refused since the visitor last asked it for rows.
    copies_refused: Vec<Key>,
}

impl View {
    /// What its table should draw: the rows the machine has as shown, or
    /// none, in no order, since the engine stopped under them.
    fn should_draw(&self) -> Rows {
        if self.drawn {
            self.machine.shown().clone()
        } else {
            Rows::default()
        }
    }
}

/// What a run reached.
#[derive(Debug, Default, Clone)]
struct Tally {
    events: u64,
    /// Events by kind ([`KINDS`]) and the stage they met.
    cells: [[u64; 4]; KINDS.len()],
    jobs: u64,
    /// A view's wait that joined a copy another view held.
    joined: u64,
    /// Events after which two views' tables read one copy.
    together: u64,
    stopped_back: u64,
    couldnt_go_back: u64,
    rewritten: u64,
    couldnt_keep_sort: u64,
    /// Rows that landed under a refusal's line, which stayed.
    refusal_kept: u64,
    closed_itself: u64,
    parked_compared: u64,
    undone: u64,
    /// A view at rest on two filters or more, asked for them in another
    /// order: nothing built, the same count said.
    reordered: u64,
    /// Views opened on two filters or more.
    opened_several: u64,
    /// Views asked with one filter named twice.
    named_twice: u64,
    /// "Show rows" of filters a view was open on, in another order or the
    /// same: switched to.
    switched: u64,
    /// Those whose filters were asked in another order than the view
    /// draws them.
    switched_turned: u64,
    /// Views opened on a table a task stored that another view reads.
    shared: u64,
    /// One of them made again by another reader's task, after a stop.
    shared_made: u64,
    /// A Stop of a build for a view a task makes: never sent.
    task_stops_skipped: u64,
    /// A view closed while its task ran: the task's Stop.
    task_closed: u64,
    /// What it reached of the engine's stops.
    reached: Reached,
}

const KINDS: [&str; 27] = [
    "opened",
    "a step",
    "unsorted",
    "back",
    "index in",
    "copy in",
    "failed",
    "a stale answer",
    "stop build",
    "stop sort",
    "stop filter",
    "made",
    "parked",
    "shown",
    "closed",
    "replaced",
    "back refused",
    "unmade",
    "lost",
    "lost, blamed",
    "restored",
    "try again",
    "reread",
    "spread",
    "emptied",
    "emptied, it ran out",
    "unstored",
];

impl Tally {
    fn add(&mut self, other: &Tally) {
        self.events += other.events;
        for (mine, theirs) in self.cells.iter_mut().zip(&other.cells) {
            for (mine, theirs) in mine.iter_mut().zip(theirs) {
                *mine += theirs;
            }
        }
        self.jobs += other.jobs;
        self.joined += other.joined;
        self.together += other.together;
        self.stopped_back += other.stopped_back;
        self.couldnt_go_back += other.couldnt_go_back;
        self.rewritten += other.rewritten;
        self.couldnt_keep_sort += other.couldnt_keep_sort;
        self.refusal_kept += other.refusal_kept;
        self.closed_itself += other.closed_itself;
        self.parked_compared += other.parked_compared;
        self.undone += other.undone;
        self.reordered += other.reordered;
        self.opened_several += other.opened_several;
        self.named_twice += other.named_twice;
        self.switched += other.switched;
        self.switched_turned += other.switched_turned;
        self.shared += other.shared;
        self.shared_made += other.shared_made;
        self.task_stops_skipped += other.task_stops_skipped;
        self.task_closed += other.task_closed;
        self.reached.add(&other.reached);
    }

    fn said(&self) -> String {
        let mut said = format!(
            "{} events, {} jobs; a copy joined {} times, two tables on one copy after {} events; \
             steps added: {} stopped going back, {} couldn't go back ({} rewritten), {} couldn't \
             keep the sort; rows landed under a refusal's line {} times; {} views \
             closed themselves; parked compared {} times, undo chains {}; filters as sets: {} \
             asked in another order at rest, {} views opened on several, {} with one named \
             twice, {} switched to ({} in another order); a task's table: {} views opened on \
             one another view reads, {} made again by another's task, {} closed while its \
             task ran, {} Stops of a build never sent to a view a task makes\n",
            self.events,
            self.jobs,
            self.joined,
            self.together,
            self.stopped_back,
            self.couldnt_go_back,
            self.rewritten,
            self.couldnt_keep_sort,
            self.refusal_kept,
            self.closed_itself,
            self.parked_compared,
            self.undone,
            self.reordered,
            self.opened_several,
            self.named_twice,
            self.switched,
            self.switched_turned,
            self.shared,
            self.shared_made,
            self.task_closed,
            self.task_stops_skipped,
        );
        let _ = writeln!(
            said,
            "{:<20}{:>13}{:>13}{:>13}{:>13}",
            "", "at rest", "index", "rows' copy", "sort's copy"
        );
        for (kind, cells) in KINDS.iter().zip(&self.cells) {
            let _ = writeln!(
                said,
                "{kind:<20}{:>13}{:>13}{:>13}{:>13}",
                cells[0], cells[1], cells[2], cells[3]
            );
        }
        said.push_str(&self.reached.said());
        said
    }
}

/// Several views' machines, one log, and one fake engine: the indexes it
/// has made (one owner each), its pool of sorted copies (held by waits and
/// tables), and every job asked of it, answered when the sequence says.
struct Model {
    views: Vec<View>,
    /// One log for every view: ids are indices.
    log: Vec<Logged>,
    owner: Vec<usize>,
    /// Entries answered for good with their rows.
    landed: Vec<bool>,
    jobs: BTreeMap<JobId, Asked>,
    /// Indexes built and not dropped.
    indexes: BTreeSet<JobId>,
    copies: Vec<Shared>,
    ids: Ids,
    /// The file was replaced: the log went with it.
    gone: bool,
    /// The event being carried out, counted from 0.
    at: usize,
    /// Each answer a view's job out got, or its task: the event, the view,
    /// the event that started it.
    answers: Vec<(usize, usize, usize)>,
    /// Before each event, whether each view was parked.
    hidden: Vec<Vec<bool>>,
    tally: Tally,
    /// The file's recovery, above the views.
    recovery: Recovery,
    engine: Engine,
    file: FileIs,
    /// The file's first open was slow.
    slow: bool,
    /// The build that was running at the last stop.
    blamed: Option<Blamed>,
    /// Before each event, whether DuckDB ran with the file open and
    /// nothing of a stop under way.
    steady: Vec<bool>,
    /// The event being carried out met rows being built again.
    again: bool,
    /// It met rows at rest, and isn't the visitor asking for rows.
    unasked: bool,
}

fn rows_of(filters: &[&str], sort: Option<&str>) -> Rows {
    Rows {
        filters: filters.iter().map(|column| filter(column)).collect(),
        sort: sort.map(by),
    }
}

/// The rows an index of `filters` keeps: the same whichever job built it.
fn count_of(filters: &Filters) -> u64 {
    if filters.iter().any(|filter| filter.column == "Z") {
        0
    } else {
        1000 >> filters.len()
    }
}

/// A table's rows as text to compare: its filters in their fixed order.
/// Nothing reads the order a table holds them in (its SQL is written in
/// the fixed one), and a table keeps the order of the last rows it took,
/// while the same filters asked in another order give it none to take.
fn held(table: &Rows) -> Rows {
    Rows {
        filters: table.filters.fixed().into_iter().cloned().collect(),
        sort: table.sort.clone(),
    }
}

/// A machine without the ids it was last handed, to compare.
fn facts(machine: &Machine) -> Machine {
    Machine {
        jobs: 0,
        next_entry: 0,
        fell: false,
        old: 0,
        ..machine.clone()
    }
}

fn stage_index(stage: Stage) -> usize {
    match stage {
        Stage::AtRest => 0,
        Stage::Index => 1,
        Stage::RowsCopy => 2,
        Stage::SortCopy => 3,
    }
}

impl Model {
    /// A file just opened: view 0, entry 0, every row, shown.
    fn new() -> Self {
        Self {
            views: vec![View {
                machine: Machine::file(0),
                conditioned: false,
                current: Some(0),
                controller: Rows::default(),
                table: Rows::default(),
                table_index: None,
                table_copy: None,
                notices: Vec::new(),
                line: None,
                late: Vec::new(),
                task: false,
                queued: 0,
                drawn: true,
                waiting_said: 0,
                lost: false,
                plain: false,
                family: None,
                spread: false,
                copies_refused: Vec::new(),
            }],
            log: vec![Logged {
                reply: Reply::Said(Said::Rows(None)),
                state: Some(Rows::default()),
                from: None,
                rewritten: 0,
            }],
            owner: vec![0],
            landed: vec![true],
            jobs: BTreeMap::new(),
            indexes: BTreeSet::new(),
            copies: Vec::new(),
            ids: Ids::default(),
            gone: false,
            at: 0,
            answers: Vec::new(),
            hidden: Vec::new(),
            tally: Tally::default(),
            recovery: Recovery::new(),
            engine: Engine::new(),
            file: FileIs::Open,
            slow: false,
            blamed: None,
            steady: Vec::new(),
            again: false,
            unasked: false,
        }
    }

    /// DuckDB runs with the file open and somewhere to build, and nothing
    /// of a stop is under way.
    fn steady(&self) -> bool {
        *self.recovery.state() == crate::recovery::State::Running
            && self.engine.takes()
            && self.engine.answers()
            && self.recovery.keeps()
            && !self.engine.stopping
    }

    // What's held of a sequence.

    /// The invariants hold after every event, and after a drain
    /// everything is at rest.
    fn always(events: &[Do]) -> Tally {
        let mut model = Self::new();
        model.play(events);
        model.drain();
        model.tally
    }

    /// `events` with one [`Do::Away`] and a [`Do::Return`] after it ends,
    /// drained, where it ends without them. Held only of a stretch the
    /// view is shown through, with no answer in it for a job or a task
    /// started in it (a parked view starts none until it's shown), and with nothing
    /// of a stop in it or after it (the recovery is over when the shown
    /// view's rows are in, so which view is shown changes what a later
    /// stop meets): any other passes. Whether it was compared.
    fn parked(events: &[Do]) -> bool {
        let pair: Vec<(usize, Do)> = events
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, event)| matches!(event, Do::Away(_) | Do::Return(_)))
            .collect();
        let [(from, Do::Away(view)), (to, Do::Return(back))] = pair[..] else {
            return false;
        };
        if view != back {
            return false;
        }
        // The stretch, as indices of the events without the pair.
        let stretch = from..to - 1;
        let plain: Vec<Do> = events
            .iter()
            .copied()
            .filter(|event| !matches!(event, Do::Away(_) | Do::Return(_)))
            .collect();
        let mut without = Self::new();
        without.play(&plain);
        let shown_at_its_start = match without.hidden.get(stretch.start) {
            Some(hidden) => hidden.get(view) == Some(&false),
            None => without
                .views
                .get(view)
                .is_some_and(|view| !view.machine.parked),
        };
        let shown_through = plain[stretch.clone()]
            .iter()
            .all(|event| *event != Do::Park(view) && *event != Do::Show(view));
        let answered_inside = without.answers.iter().any(|&(at, of, started)| {
            of == view && stretch.contains(&at) && started >= stretch.start
        });
        let steady = without
            .steady
            .get(stretch.start)
            .copied()
            .unwrap_or(without.steady())
            && plain[stretch.start..].iter().all(|event| !event.engines());
        if !shown_at_its_start || !shown_through || answered_inside || !steady {
            return false;
        }
        without.drain();
        let mut with = Self::new();
        with.play(events);
        with.drain();
        let (with, without) = (with.ending(), without.ending());
        assert!(
            with == without,
            "parked and shown, a view ends elsewhere: with them\n{with}\nwithout\n{without}"
        );
        true
    }

    /// After `events`, `undo` pressed on `view` again and again, its jobs
    /// landing or failing between as `seed` says and nothing else
    /// happening, goes to an entry earlier in the log each time, so it
    /// ends at the view's first; and no going back is said refused twice.
    fn undone(events: &[Do], view: usize, seed: u64) -> bool {
        let mut model = Self::new();
        model.play(events);
        // On a view that is down `undo` is refused, and goes nowhere.
        if !model.open(view) || !model.steady() {
            return false;
        }
        let mut rng = Rng::new(seed);
        let before = model.log.len();
        let mut last: Option<EntryId> = None;
        while model.open(view) {
            let target = model.views[view]
                .current
                .and_then(|current| model.log[current as usize].from);
            let Some(target) = target else {
                break;
            };
            if let Some(last) = last {
                assert!(
                    target < last,
                    "undo again and again: after entry {last} it asks entry {target}, no earlier"
                );
            }
            last = Some(target);
            model.apply(Do::Undo(view));
            match rng.below(4) {
                0 => {}
                1 => model.apply(Do::Land(view)),
                2 => model.apply(Do::Fail(view)),
                _ => {
                    model.apply(Do::Land(view));
                    model.apply(Do::Land(view));
                }
            }
        }
        let mut refused = Vec::new();
        for entry in &model.log[before..] {
            if let Reply::Added(Added::CouldntGoBack { to, .. }) = &entry.reply {
                assert!(
                    !refused.contains(to),
                    "undo again and again: two steps say going back to entry {to} was refused"
                );
                refused.push(*to);
            }
        }
        true
    }

    fn play(&mut self, events: &[Do]) {
        for event in events {
            self.apply(*event);
        }
    }

    /// Every view shown and every job out landed, until none is; then
    /// what holds at the end.
    fn drain(&mut self) {
        for view in 0..self.views.len() {
            self.apply(Do::Made(view));
            self.apply(Do::Show(view));
        }
        for _ in 0..200 {
            // The engine up and the file back first, with no further
            // stop.
            if self.mends() {
                continue;
            }
            let waiting: Vec<Do> = (0..self.views.len())
                .filter(|&view| self.open(view))
                .flat_map(|view| {
                    let at = &self.views[view];
                    let parked = at.machine.parked.then_some(Do::Show(view));
                    let made = at.task.then_some(Do::Made(view));
                    let job = at.machine.job().map(|_| Do::Land(view));
                    parked.into_iter().chain(made).chain(job)
                })
                .collect();
            if waiting.is_empty() {
                break;
            }
            for event in waiting {
                self.apply(event);
            }
        }
        self.mended();
        for (at, view) in self.views.iter().enumerate() {
            assert!(
                view.machine.is_closed() || !view.machine.making || view.machine.rest().is_some(),
                "drained: view {at}'s task answered, and its rows still wait for it"
            );
        }
        for (id, job) in &self.jobs {
            assert!(
                job.ran != Ran::Running,
                "drained: job {} of view {} never ended",
                id.0,
                job.view
            );
        }
        for (at, view) in self.views.iter().enumerate() {
            if view.machine.is_closed() {
                continue;
            }
            // Rows that couldn't be built again rest until the visitor
            // asks.
            assert!(
                view.machine.stage() == Stage::AtRest || view.machine.rest().is_some(),
                "drained: view {at} isn't at rest"
            );
            // A view whose task made no rows, or whose table ran out, draws
            // none, whatever it asks.
            assert!(
                view.machine.unmade
                    || matches!(view.machine.rest(), Some(Rest::Unmade(_)))
                    || view.table == view.should_draw() && *view.machine.shown() == view.controller,
                "drained: view {at}'s table, rows, and controller differ"
            );
        }
        if !self.gone {
            for (id, entry) in self.log.iter().enumerate() {
                assert!(
                    entry.reply != Reply::Said(Said::Counting),
                    "drained: entry {id} still counts"
                );
            }
        }
    }

    /// Where everything ended, without the jobs' ids, to compare.
    fn ending(&self) -> String {
        let mut ending = String::new();
        for (at, view) in self.views.iter().enumerate() {
            if view.machine.is_closed() {
                let _ = writeln!(ending, "view {at}: closed");
            } else {
                let _ = writeln!(
                    ending,
                    "view {at}: {:?}\n  controller {:?}\n  table {:?}\n  notices {:?}",
                    facts(&view.machine),
                    view.controller,
                    held(&view.table),
                    view.notices
                );
            }
        }
        if !self.gone {
            for (id, entry) in self.log.iter().enumerate() {
                let _ = writeln!(ending, "entry {id}: {entry:?}");
            }
        }
        ending
    }

    // The events.

    fn open(&self, view: usize) -> bool {
        self.views
            .get(view)
            .is_some_and(|view| !view.machine.is_closed())
    }

    fn apply(&mut self, action: Do) {
        self.hidden
            .push(self.views.iter().map(|view| view.machine.parked).collect());
        self.steady.push(self.steady());
        match action {
            Do::Filter(view, column) => self.step(view, |rows| {
                let filter = filter(column);
                if !rows.filters.contains(&filter) {
                    rows.filters.push(filter);
                }
            }),
            Do::Clear(view, column) => {
                self.step(view, |rows| {
                    rows.filters.retain(|kept| kept.column != column)
                });
            }
            Do::Sort(view, sort) => self.step(view, |rows| rows.sort = sort.map(by)),
            Do::Hide(view) => self.step(view, |_| {}),
            Do::Reorder(view) => self.reorder(view),
            Do::FilterSort(view, column, sort) => self.step(view, |rows| {
                let filter = filter(column);
                if !rows.filters.contains(&filter) {
                    rows.filters.push(filter);
                }
                rows.sort = Some(by(sort));
            }),
            Do::Swap(view, out, column) => self.step(view, |rows| {
                rows.filters.retain(|kept| kept.column != out);
                let filter = filter(column);
                if !rows.filters.contains(&filter) {
                    rows.filters.push(filter);
                }
            }),
            Do::ClearSort(view, out, sort) => self.step(view, |rows| {
                rows.filters.retain(|kept| kept.column != out);
                rows.sort = Some(by(sort));
            }),
            Do::Unsorted(view) => {
                // Told only where the table had a sort to clear
                // (`Workbench::arrow_pressed`).
                let sorted = self.views.get(view).is_some_and(|view| {
                    view.machine.asked().sort.is_some() && !view.machine.is_unmade()
                });
                if sorted {
                    self.asks(
                        view,
                        |rows| rows.sort = None,
                        |entry, rows| Event::Unsorted { entry, rows },
                    );
                }
            }
            Do::Undo(view) => {
                if self.open(view) && !self.refused_down(view) {
                    let target = self.views[view]
                        .current
                        .and_then(|current| self.log[current as usize].from);
                    if let Some(target) = target {
                        self.go_back(view, target);
                    }
                }
            }
            Do::Back(view, nth) => {
                if self.open(view) && !self.gone && !self.refused_down(view) {
                    let ways: Vec<EntryId> = (0..self.log.len())
                        .filter(|&id| self.owner[id] == view && self.log[id].state.is_some())
                        .map(|id| id as EntryId)
                        .collect();
                    if !ways.is_empty() {
                        self.go_back(view, ways[nth % ways.len()]);
                    }
                }
            }
            Do::Land(view) => self.land(view),
            Do::Fail(view) => {
                let heard = self.engine.answers() && self.has_job(view);
                self.fail(view);
                if heard {
                    self.failed_to_screen(view);
                }
            }
            Do::Late(view, nth, lands) => self.late(view, nth, lands),
            Do::Stray(view, lands) => self.stray(view, lands),
            Do::StopBuild(view) => {
                // Never sent to a view a task makes: its Stop is its
                // task's, which closes it (`Workbench::stop_task`).
                if self.open(view) && (self.views[view].task || self.views[view].machine.making) {
                    self.tally.task_stops_skipped += 1;
                } else if self.open(view) {
                    self.stop(view, Event::StopBuild { refused: None }, Stopped::Build);
                }
            }
            Do::StopSort(view, refuses) => {
                if self.open(view) {
                    // Asked of the machine first: where the Stop would
                    // end no step, it is the visitor's own step.
                    match self.views[view].machine.sort_step() {
                        Some(sort) => self.step(view, |rows| rows.sort = sort),
                        None => {
                            let stop = Event::StopSort { refused: None };
                            let refused = self.refused(view, &stop, refuses);
                            let stopped = if refused.is_some() {
                                Stopped::Whole
                            } else {
                                Stopped::Sort
                            };
                            let whole = matches!(stopped, Stopped::Whole);
                            let effects = self.stop(view, Event::StopSort { refused }, stopped);
                            if whole {
                                self.said_refused(view, &effects);
                            }
                        }
                    }
                }
            }
            Do::StopFilter(view, column, refuses) => self.stop_filter(view, column, refuses),
            Do::Open(conditioned, making, column, sort) => {
                let rows = Rows {
                    filters: column.map(filter).into_iter().collect(),
                    sort: sort.map(by),
                };
                self.open_view(conditioned, making, rows);
            }
            Do::Rows(columns, sort) => self.show_rows(columns, sort),
            Do::Share(view) => self.share(view),
            // A task answers once, made or not.
            Do::Made(view) => {
                if self.open(view)
                    && self.engine.answers()
                    && std::mem::take(&mut self.views[view].task)
                {
                    self.answers.push((self.at, view, self.views[view].queued));
                    // With nowhere to store it, its admission refuses it.
                    if !self.recovery.keeps() {
                        self.tally.reached.turned_away += 1;
                        let why = "nowhere to keep it".to_owned();
                        self.send(view, Event::Unstored { why });
                        self.holds();
                        self.note_landed();
                        self.check();
                        self.at += 1;
                        return;
                    }
                    self.engine.kept = true;
                    let count = self.views[view].conditioned.then_some(MADE);
                    // The task's rows are the table's, unless the view
                    // had rows of its own to build over them again.
                    self.views[view].drawn = !self.views[view].machine.forgot();
                    self.send(view, Event::Made { count });
                    // Its table is every view's that read the one it's
                    // made again in place of (`Workbench::read_stored`).
                    let family = self.views[view].family;
                    let others: Vec<usize> = (0..self.views.len())
                        .filter(|&other| {
                            other != view
                                && family.is_some()
                                && self.views[other].family == family
                                && self.open(other)
                                && self.views[other].machine.making
                        })
                        .collect();
                    for other in others {
                        self.views[other].drawn = !self.views[other].machine.forgot();
                        self.send(other, Event::Made { count: None });
                        self.tally.shared_made += 1;
                    }
                }
            }
            Do::Unmade(view) => {
                if self.open(view)
                    && self.engine.answers()
                    && std::mem::take(&mut self.views[view].task)
                {
                    self.answers.push((self.at, view, self.views[view].queued));
                    self.send(view, Event::Unmade);
                }
            }
            Do::Refused(view) => {
                if self.open(view) {
                    let why = REFUSED.to_owned();
                    self.send(view, Event::BackRefused { why });
                }
            }
            Do::Park(view) | Do::Away(view) => {
                if self.open(view) {
                    self.send(view, Event::Parked);
                }
            }
            Do::Show(view) | Do::Return(view) => {
                if self.open(view) {
                    self.send(view, Event::Shown);
                }
            }
            Do::Close(view) => {
                // The file's own view closes only with the file.
                if view != 0 && self.open(view) {
                    self.tally.task_closed += u64::from(self.views[view].task);
                    self.send(view, Event::Closed);
                    self.table_dropped(view);
                }
            }
            Do::Replace => self.replace(FileIs::Reading),
            Do::CloseFile => self.replace(FileIs::None),
            Do::Slow => self.slow = true,
            Do::Stop(blame) | Do::Compared(blame) => {
                // A stop while down is nothing, and leaves the last one's
                // blame where it was.
                let heard = self.engine.up != Up::Down;
                self.stops(blame);
                if let Some(view) = self.blamed.as_ref().map(|blamed| blamed.view)
                    && heard
                {
                    self.failed_to_screen(view);
                }
            }
            Do::Wedge => {
                if self.engine.answers() {
                    self.engine.wedged = true;
                    self.tally.reached.wedges += 1;
                }
            }
            Do::Restart => self.recover(crate::recovery::Event::Restart, false),
            Do::Heard => {
                if self.engine.stopping {
                    self.stops(None);
                }
            }
            Do::ReadAgain => self.recover(crate::recovery::Event::ReadAgain, false),
            Do::Ready => self.started(true),
            Do::Unstarted => self.started(false),
            Do::Changed if !self.engine.opening => self.moved(),
            Do::Reopened | Do::Changed | Do::Reshaped | Do::Unopened => self.reopened(action),
            Do::Retry => self.retry(),
            Do::Silent => self.start_word(true),
            Do::Answered => self.start_word(false),
            Do::Correct => self.correct(),
            Do::Reread => self.reread(true),
            Do::Unread => self.reread(false),
            Do::Ended(view) => self.ended(view),
            Do::PutBack => self.put_back(true),
            Do::NotPutBack => self.put_back(false),
            Do::TryAgain(view) => {
                // The shown view's own button.
                if self.open(view) && !self.views[view].machine.parked && !self.refused_down(view) {
                    let rested = self.views[view].machine.rest().is_some();
                    let effects = self.send(view, Event::TryAgain);
                    let asked = effects.iter().any(|effect| {
                        matches!(
                            effect,
                            Effect::StartIndex { .. }
                                | Effect::StartCopy { .. }
                                | Effect::TableTakes { .. }
                        )
                    });
                    // Where a task still makes the view's rows, they are
                    // built once it has: the view waits for them again.
                    let machine = &self.views[view].machine;
                    let waits = machine.making && machine.waits();
                    assert!(
                        !rested || asked || waits,
                        "Try again did nothing: view {view}"
                    );
                    self.tally.reached.tried_again += u64::from(rested);
                }
            }
            Do::Spread(view, filter, sort) => self.spread(view, filter, sort),
            Do::Blamed(view) => {
                if self.open(view) && self.views[view].machine.job().is_some() {
                    let heard = self.engine.answers();
                    self.fail_with(view, STOPPED);
                    if heard {
                        self.failed_to_screen(view);
                    }
                } else if self.open(view) && std::mem::take(&mut self.views[view].task) {
                    self.send(view, Event::Unmade);
                }
            }
            Do::Note => self.mark(),
        }
        self.holds();
        self.note_landed();
        self.check();
        self.at += 1;
    }

    /// A step of the visitor's: its entry, the controller, then the event.
    fn step(&mut self, view: usize, change: impl FnOnce(&mut Rows)) {
        self.asks(view, change, |entry, rows| Event::Step { entry, rows });
    }

    /// A step's entry, and `event` of it to the view's machine.
    fn asks(
        &mut self,
        view: usize,
        change: impl FnOnce(&mut Rows),
        event: impl FnOnce(EntryId, Rows) -> Event,
    ) {
        if !self.open(view) || self.refused_down(view) {
            return;
        }
        let mut rows = self.views[view].controller.clone();
        change(&mut rows);
        let entry = self.log.len() as EntryId;
        self.log.push(Logged {
            reply: Reply::None,
            state: Some(rows.clone()),
            from: self.views[view].current,
            rewritten: 0,
        });
        self.owner.push(view);
        self.landed.push(false);
        self.views[view].current = Some(entry);
        self.views[view].controller = rows.clone();
        self.send(view, event(entry, rows));
    }

    /// A pivot's values are read (`Workbench::spread_read`): once, by the
    /// task still making its rows the first time. The controller and every
    /// entry of the view take what its opening was written with of their
    /// columns, then the view's machine hears of it.
    fn spread(&mut self, view: usize, filtered: Option<&'static str>, sort: Option<&'static str>) {
        let reads = self.open(view)
            && !self.gone
            && self.views[view].task
            && self.views[view].family.is_some()
            && !self.views[view].spread
            && !self.views[view].machine.made
            && !self.views[view].machine.down()
            && self.engine.answers();
        if !reads || (filtered.is_none() && sort.is_none()) {
            return;
        }
        self.views[view].spread = true;
        let filters: Filters = filtered.into_iter().map(filter).collect();
        let sort = sort.map(by);
        self.views[view]
            .controller
            .take_spread(&filters, sort.as_ref());
        for (id, entry) in self.log.iter_mut().enumerate() {
            if self.owner[id] == view
                && let Some(state) = &mut entry.state
            {
                state.take_spread(&filters, sort.as_ref());
            }
        }
        let effects = self.send(view, Event::Spread { filters, sort });
        let builds = effects.iter().any(|effect| {
            !matches!(
                effect,
                Effect::Says {
                    said: Said::Counting | Said::NotCounted,
                    ..
                }
            )
        });
        assert!(
            !builds,
            "a pivot's values did more than say what counts: {effects:?}"
        );
    }

    fn go_back(&mut self, view: usize, entry: EntryId) {
        let rows = self.log[entry as usize]
            .state
            .clone()
            .expect("an entry with a way back");
        self.views[view].current = Some(entry);
        self.views[view].controller = rows.clone();
        self.send(view, Event::Back { entry, rows });
    }

    /// A step asking the view's filters in another order (the last
    /// first). Where the view is at rest, nothing is built for it and its
    /// reply is the rows on screen's, at once; where a task still makes
    /// its rows, it waits for `Made` as any step does, "Counting" the
    /// first time and the count it had when made again.
    fn reorder(&mut self, view: usize) {
        if !self.open(view) || self.refused_down(view) {
            return;
        }
        let machine = &self.views[view].machine;
        let settled = machine.stage() == Stage::AtRest && machine.job().is_none();
        // Rows a task makes the first time have no count yet.
        let first_make = machine.making && !machine.made;
        let before = machine.on_screen();
        let several = machine.asked().filters.len() > 1;
        let jobs = self.jobs.len();
        self.step(view, |rows| {
            rows.filters = rows.filters.drawn().iter().rev().cloned().collect();
        });
        if !settled {
            return;
        }
        let entry = self.views[view].current.expect("the step's entry");
        assert!(
            self.jobs.len() == jobs && self.views[view].machine.job().is_none(),
            "the same filters in another order started a build: view {view}"
        );
        let said = if first_make { Said::Counting } else { before };
        assert!(
            self.log[entry as usize].reply == Reply::Said(said),
            "the same filters in another order say another count: view {view}"
        );
        self.tally.reordered += u64::from(several);
    }

    /// "Show rows" of `columns`' filters, as the workbench opens a group's
    /// rows: one view of the file's rows a set of filters.
    fn show_rows(&mut self, columns: [&'static str; 3], sort: Option<&'static str>) {
        if self.gone || self.recovery.down() {
            return;
        }
        let filters: Filters = columns.into_iter().map(filter).collect();
        let twice = filters.len() < columns.len();
        let open = (0..self.views.len()).find(|&view| {
            self.open(view)
                && self.views[view].plain
                && self.views[view].controller.filters == filters
        });
        if let Some(view) = open {
            self.tally.switched += 1;
            let turned = !self.views[view].controller.filters.drawn_alike(&filters);
            self.tally.switched_turned += u64::from(turned);
            self.send(view, Event::Shown);
            return;
        }
        if self.views.len() == MOST_VIEWS {
            return;
        }
        self.tally.named_twice += u64::from(twice);
        self.tally.opened_several += u64::from(filters.len() > 1);
        let rows = Rows {
            filters,
            sort: sort.map(by),
        };
        self.open_view(false, false, rows);
        if let Some(view) = self.views.last_mut() {
            view.plain = true;
        }
    }

    fn open_view(&mut self, conditioned: bool, making: bool, rows: Rows) {
        // A command that opens a view is refused whole while DuckDB is
        // down, as a step is.
        if self.gone || self.views.len() == MOST_VIEWS || self.recovery.down() {
            return;
        }
        let entry = self.log.len() as EntryId;
        self.log.push(Logged {
            reply: Reply::None,
            state: Some(rows.clone()),
            from: None,
            rewritten: 0,
        });
        let view = self.views.len();
        self.owner.push(view);
        self.landed.push(false);
        self.views.push(View {
            machine: Machine::view(conditioned, making),
            conditioned,
            current: Some(entry),
            controller: rows.clone(),
            table: Rows::default(),
            table_index: None,
            table_copy: None,
            notices: Vec::new(),
            line: None,
            late: Vec::new(),
            task: making,
            queued: self.at,
            drawn: !making,
            waiting_said: 0,
            lost: false,
            plain: false,
            // A grouping's table; every group's rows are an index over
            // the file's, which no view shares.
            family: (making && !conditioned).then_some(view),
            spread: false,
            copies_refused: Vec::new(),
        });
        self.send(view, Event::Opened { entry, rows });
    }

    /// A duplicate of `of`, a view on a table a task stored and has made
    /// (`Workbench::duplicate_view`): refused while its rows are still
    /// being made or DuckDB is down. Told its rows are made before its
    /// opening, so its own filters and sort are built from there.
    fn share(&mut self, of: usize) {
        if self.gone
            || self.views.len() == MOST_VIEWS
            || self.recovery.down()
            || !self.open(of)
            || self.views[of].family.is_none()
            || self.views[of].task
            || self.views[of].machine.making
        {
            return;
        }
        let rows = self.views[of].controller.clone();
        let entry = self.log.len() as EntryId;
        self.log.push(Logged {
            reply: Reply::None,
            state: Some(rows.clone()),
            from: None,
            rewritten: 0,
        });
        let view = self.views.len();
        self.owner.push(view);
        self.landed.push(false);
        self.views.push(View {
            machine: Machine::view(false, true),
            conditioned: false,
            current: Some(entry),
            controller: rows.clone(),
            table: Rows::default(),
            table_index: None,
            table_copy: None,
            notices: Vec::new(),
            line: None,
            late: Vec::new(),
            task: false,
            queued: 0,
            drawn: true,
            waiting_said: 0,
            lost: false,
            plain: false,
            family: self.views[of].family,
            spread: true,
            copies_refused: Vec::new(),
        });
        self.tally.shared += 1;
        self.send(view, Event::Made { count: None });
        self.send(view, Event::Opened { entry, rows });
    }

    /// The view's job out is in.
    fn land(&mut self, view: usize) {
        if !self.engine.answers() {
            return;
        }
        let Some(id) = self.views.get(view).and_then(|view| view.machine.job()) else {
            return;
        };
        // With nowhere to store it, its admission refuses it.
        if !self.recovery.keeps() {
            self.tally.reached.turned_away += 1;
            return self.fail(view);
        }
        self.engine.kept = true;
        let job = self.jobs.get_mut(&id).expect("a job the engine was asked");
        job.ran = Ran::In;
        self.answers.push((self.at, view, job.started));
        match &job.makes {
            Makes::Index(filters) => {
                // Every group's rows with no filter are the task's own.
                let count = if self.views[view].conditioned && filters.is_empty() {
                    MADE
                } else {
                    count_of(filters)
                };
                self.indexes.insert(id);
                self.send(view, Event::IndexIn { job: id, count });
            }
            Makes::Copy(_) => {
                self.send(view, Event::CopyIn { job: id });
            }
        }
    }

    fn has_job(&self, view: usize) -> bool {
        self.views
            .get(view)
            .is_some_and(|view| view.machine.job().is_some())
    }

    /// A failure that left nothing asked beyond the rows on screen, still
    /// to come, leaves nothing waiting for other rows: what an ordinary
    /// failure's rest answers is answered (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-06).
    fn failed_to_screen(&self, view: usize) {
        let machine = &self.views[view].machine;
        // Written from what the machine shows, not its own predicate: the
        // rows on screen have no table, nothing is asked beyond them, and
        // every step waiting over them changed none. A later step waits
        // over them by their filters (it may carry an arrow's sort); any
        // other only where its rows are theirs: a going back to their
        // filters under another sort waits for other rows.
        let shown = machine.shown();
        let over = |entry: &Waiting| match entry.came {
            Came::Later => entry.rows.filters == shown.filters,
            _ => entry.rows == shown,
        };
        let over_later = machine
            .pending()
            .filter(|entry| over(entry))
            .all(|entry| entry.came == Came::Later);
        if machine.is_closed()
            || machine.unmade
            || !machine.forgot()
            || machine.asked() != machine.shown()
            || !over_later
        {
            return;
        }
        let beyond = machine.pending().find(|entry| !over(entry));
        assert!(
            beyond.is_none(),
            "a failure left nothing asked beyond view {view}'s rows on screen, yet entry {:?} \
             waits for other rows",
            beyond.map(|entry| entry.entry)
        );
    }

    /// The view's job out failed or was refused.
    fn fail(&mut self, view: usize) {
        self.fail_with(view, WHY);
    }

    fn fail_with(&mut self, view: usize, why: &str) {
        if !self.engine.answers() {
            return;
        }
        let Some(id) = self.views.get(view).and_then(|view| view.machine.job()) else {
            return;
        };
        // The branch held to be unreachable, but for rows built again: an
        // index failed, and no waiting step asked its filters
        // (`Machine::index_failed`).
        let machine = &self.views[view].machine;
        let again = machine.forgot();
        if let Some(job) = machine.job.as_ref().filter(|job| job.build == Build::Index) {
            let waited = machine
                .waiting()
                .into_iter()
                .any(|index| machine.pending[index].rows.filters == job.filters);
            if !waited && !again {
                panic!(
                    "an index failed with no step waiting: view {view}'s job {}",
                    id.0
                );
            }
        }
        let job = self.jobs.get_mut(&id).expect("a job the engine was asked");
        job.ran = Ran::Failed;
        let makes = job.makes.clone();
        if let Makes::Copy(key) = &makes {
            self.views[view].copies_refused.push(key.clone());
        }
        // It built the rows that were on screen again.
        let shown = self.views[view].machine.shown();
        let rebuilt = again
            && match &makes {
                Makes::Index(filters) => *filters == shown.filters,
                Makes::Copy(key) => {
                    key.filters == shown.filters && Some(&key.sort) == shown.sort.as_ref()
                }
            };
        self.answers.push((self.at, view, job.started));
        self.release(id);
        let changed = self.changed_filters(view);
        self.send(
            view,
            Event::Failed {
                job: id,
                why: why.into(),
            },
        );
        if matches!(makes, Makes::Copy(_)) {
            self.keep_their_filters(&changed);
        }
        // A rebuild refused is not asked again with no press. (Held of
        // rows built again alone: a going back's index refused under a
        // step that keeps its filters is asked once more as that step
        // ends, an older cell.)
        if let Some(next) = self.views[view].machine.job().filter(|_| rebuilt) {
            assert!(
                self.jobs[&next].makes != makes,
                "a rebuild refused is asked again with no press: view {view}'s {makes:?}"
            );
        }
    }

    /// The filters each step waiting on `view` added itself, and those it
    /// cleared.
    fn changed_filters(&self, view: usize) -> Vec<(EntryId, Filters, Filters)> {
        let but = |from: &Filters, not: &Filters| -> Filters {
            let kept = from.iter().filter(|filter| !not.contains(filter));
            kept.cloned().collect()
        };
        let machine = &self.views[view].machine;
        let waiting = machine.waiting().into_iter();
        waiting
            .map(|index| &machine.pending[index])
            .filter(|entry| entry.came == Came::Own)
            .map(|entry| {
                let (before, now) = (&entry.before.filters, &entry.rows.filters);
                (entry.id, but(now, before), but(before, now))
            })
            .collect()
    }

    /// A sort refused takes what its own step changed, never what a step
    /// that outlives it did to the filters itself.
    fn keep_their_filters(&self, changed: &[(EntryId, Filters, Filters)]) {
        for (id, added, cleared) in changed {
            let Some(rows) = &self.log[*id as usize].state else {
                continue;
            };
            assert!(
                added.iter().all(|filter| rows.filters.contains(filter))
                    && !cleared.iter().any(|filter| rows.filters.contains(filter)),
                "a refused sort undid what entry {id} did to the filters itself: added \
                 {added:?}, cleared {cleared:?}, now {:?}",
                rows.filters
            );
        }
    }

    /// The answer of a job the view gave up, arriving after.
    fn late(&mut self, view: usize, nth: usize, lands: bool) {
        let Some(late) = self.views.get(view).map(|view| &view.late) else {
            return;
        };
        if late.is_empty() {
            return;
        }
        let at = nth % late.len();
        let id = late[at];
        // An engine that's gone made nothing that is still there; the one
        // that is up answers only while it answers anything. A closed
        // view's machine is gone with it: the holder has none to tell.
        let old = id.0 < self.engine.old;
        if (!old && !self.engine.answers()) || (old && !self.open(view)) {
            return;
        }
        self.views[view].late.remove(at);
        let event = match (&self.jobs[&id].makes, lands) {
            (_, false) => Event::Failed {
                job: id,
                why: WHY.into(),
            },
            (Makes::Index(filters), true) => {
                // The engine made it all the same.
                if !old {
                    self.indexes.insert(id);
                }
                Event::IndexIn {
                    job: id,
                    count: count_of(filters),
                }
            }
            (Makes::Copy(_), true) => Event::CopyIn { job: id },
        };
        self.tally.reached.late += u64::from(old);
        self.stale(view, event, id, lands && !old, true);
    }

    /// An answer for a job this view's machine never started: another
    /// view's job out, or none's.
    fn stray(&mut self, view: usize, lands: bool) {
        if view >= self.views.len() {
            return;
        }
        let id = self
            .jobs
            .iter()
            .find(|(_, job)| job.view != view && job.ran == Ran::Running)
            .map_or(JobId(self.ids.job + 1000), |(id, _)| *id);
        let event = if lands {
            Event::IndexIn { job: id, count: 7 }
        } else {
            Event::Failed {
                job: id,
                why: WHY.into(),
            }
        };
        // Its effects aren't carried out: the job is another's.
        self.stale(view, event, id, lands, false);
    }

    /// An answer naming a job that isn't the one out changes nothing, and
    /// only drops what the job made.
    fn stale(&mut self, view: usize, event: Event, id: JobId, lands: bool, carry_out: bool) {
        let before = facts(&self.views[view].machine);
        let effects = if carry_out {
            self.send(view, event)
        } else {
            self.count_cell(view, &event);
            self.views[view].machine.handle(event, &mut self.ids)
        };
        assert!(
            facts(&self.views[view].machine) == before,
            "a stale answer changed view {view}'s machine: job {}",
            id.0
        );
        let dropped = if lands {
            vec![Effect::DropTable { job: id }]
        } else {
            Vec::new()
        };
        assert!(
            effects == dropped,
            "a stale answer did more than drop what its job made: {effects:?}"
        );
    }

    /// A filter's row's Stop, as the workbench sends it: asked of the
    /// machine first, and the whole build's Stop where the controller
    /// would refuse the state it goes back to.
    fn stop_filter(&mut self, view: usize, column: &'static str, refuses: bool) {
        if !self.open(view) {
            return;
        }
        let filter = filter(column);
        let waited = self.views[view].machine.filter_waits(&filter);
        let stop = Event::StopFilter {
            filter: filter.clone(),
            refused: None,
        };
        let refused = self.refused(view, &stop, refuses);
        if refused.is_some() {
            // The whole build stops in its place.
            let event = Event::StopFilter { filter, refused };
            let effects = self.stop(view, event, Stopped::Whole);
            self.said_refused(view, &effects);
        } else {
            self.stop(view, stop, Stopped::Filter(filter, waited));
        }
    }

    /// Why the controller refuses the state of the entry `stop` makes
    /// current, where `refuses` says it would: the Stop tried first on a
    /// copy of the view's machine, as the workbench tries it
    /// (`Workbench::falls_back_refused`).
    fn refused(&self, view: usize, stop: &Event, refuses: bool) -> Option<String> {
        let mut ids = self.ids;
        ids.entry = self.log.len() as EntryId;
        let falls_back = self.views[view]
            .machine
            .clone()
            .handle(stop.clone(), &mut ids)
            .iter()
            .any(|effect| {
                matches!(
                    effect,
                    Effect::Controller {
                        back_to: Some(_),
                        ..
                    }
                )
            });
        (refuses && falls_back).then(|| REFUSED.to_owned())
    }

    /// A Stop's way back refused was said, or held for the view's showing.
    fn said_refused(&self, view: usize, effects: &[Effect]) {
        let notice = Effect::Notice(Notice::Back(REFUSED.into()));
        assert!(
            effects.contains(&notice) || self.views[view].machine.held().contains(&notice),
            "a going back refused during a Stop wasn't said"
        );
    }

    /// A Stop of the visitor's, with what's held of every one.
    fn stop(&mut self, view: usize, event: Event, stopped: Stopped) -> Vec<Effect> {
        let before = self.before_stop(view);
        let cleared = Self::clears_sort(&self.views[view].machine);
        let unsortable = self.unsortable(view);
        // Rows with no table since the engine stopped, and nothing asked
        // beyond them: the log holds nothing a Stop could answer in.
        let bare = Self::bare(&self.views[view].machine);
        let effects = self.send(view, event);
        if bare {
            self.stopped_bare(view, &before, &stopped);
            return effects;
        }
        self.answered(view, &before, &stopped, &effects);
        self.after_stop(view, before, cleared, unsortable, stopped);
        effects
    }

    /// The rows that were on screen have no table, and their own sort's
    /// copy was refused since: going back to them lands them without it.
    fn unsortable(&self, view: usize) -> bool {
        let machine = &self.views[view].machine;
        let shown = machine.shown();
        machine.forgot()
            && self.views[view]
                .copies_refused
                .iter()
                .any(|key| key.filters == shown.filters && Some(&key.sort) == shown.sort.as_ref())
    }

    /// A step waiting cleared the sort.
    fn clears_sort(machine: &Machine) -> bool {
        machine
            .waiting()
            .into_iter()
            .map(|index| &machine.pending[index])
            .any(|entry| entry.came == Came::Own && entry.sorts && entry.rows.sort.is_none())
    }

    /// The rows that were on screen have no table, and nothing is asked
    /// beyond them: no step waits but ones that changed none.
    fn bare(machine: &Machine) -> bool {
        machine.forgot() && machine.asked() == machine.shown() && machine.only_later_wait()
    }

    /// A Stop over rows being built again with nothing else asked: the
    /// build's (or the sort's, which is the build's there) leaves them at
    /// rest saying so, once DuckDB is back; nothing else changes.
    fn stopped_bare(&self, view: usize, before: &(Rows, Rows, Stage), stopped: &Stopped) {
        let machine = &self.views[view].machine;
        let (shown, asked, stage) = before;
        assert!(
            machine.shown() == shown && machine.asked() == asked && machine.job().is_none()
                || !matches!(stopped, Stopped::Build | Stopped::Whole),
            "a Stop over rows built again changed them: view {view}"
        );
        let met = match stopped {
            Stopped::Build | Stopped::Whole => matches!(stage, Stage::Index | Stage::RowsCopy),
            _ => false,
        };
        assert!(
            !met || machine.down() || machine.making || machine.rest().is_some(),
            "a Stop of rows built again left nothing said: view {view}"
        );
    }

    /// A Stop that met something to stop leaves an answer in the log: a
    /// step said stopped, or a step added. A view it closes is answered
    /// by its closing, and a sort's Stop that would end no step is sent
    /// as the visitor's own step (`Machine::sort_step`), never as this.
    fn answered(
        &self,
        view: usize,
        before: &(Rows, Rows, Stage),
        stopped: &Stopped,
        effects: &[Effect],
    ) {
        let (_, asked, stage) = before;
        let met = match stopped {
            Stopped::Build => matches!(stage, Stage::Index | Stage::RowsCopy),
            Stopped::Whole => *stage != Stage::AtRest,
            Stopped::Filter(_, waited) => *waited,
            Stopped::Sort => {
                matches!(stage, Stage::RowsCopy | Stage::SortCopy) && asked.sort.is_some()
            }
        };
        if !met || self.views[view].machine.is_closed() {
            return;
        }
        let said = effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::Ended { .. } | Effect::StepAdded { again: false, .. }
            )
        });
        // Rows being built again, stopped, say so where they rest.
        assert!(
            said || self.views[view].machine.rest().is_some(),
            "a Stop left no answer in the log: view {view} asked {asked:?} at {stage:?}"
        );
    }

    /// Nothing is asked beyond the rows on screen: at rest, or, where
    /// they have no table since the engine stopped, only they are built.
    fn back_on_screen(machine: &Machine) -> bool {
        // A step left behind, or one that changed no rows, is answered
        // when they land.
        let over = machine.forgot() && machine.asked() == machine.shown();
        machine.stage() == Stage::AtRest || over
    }

    fn before_stop(&self, view: usize) -> (Rows, Rows, Stage) {
        let machine = &self.views[view].machine;
        (
            machine.shown().clone(),
            machine.asked().clone(),
            machine.stage(),
        )
    }

    /// A Stop stops what it names, and never puts rows on screen the view
    /// hasn't had or doesn't still ask.
    ///
    /// What it names: after the build's Stop nothing is built; after one
    /// filter's, the filter isn't asked; after the sort's, what's asked
    /// isn't what was. (Each where the Stop met something to stop: a
    /// press on a stale control does nothing.)
    ///
    /// The rows: what they were, but where the machine's rules land
    /// them at once, a sort's Stop over rows to come that then need no
    /// copy, or over those on screen where a step waiting had cleared
    /// their sort (`cleared`), and one filter's Stop that leaves every
    /// row asked with no sort; and the whole build's Stop back to rows
    /// that lost their table and whose own sort was refused since
    /// (`unsortable`), which land without it.
    fn after_stop(
        &self,
        view: usize,
        before: (Rows, Rows, Stage),
        cleared: bool,
        unsortable: bool,
        stopped: Stopped,
    ) {
        let machine = &self.views[view].machine;
        if machine.is_closed() {
            return;
        }
        let (shown, asked, stage) = before;
        let now = machine.shown();
        let unsorted = unsortable && now.filters == shown.filters && now.sort.is_none();
        match &stopped {
            Stopped::Build => assert!(
                !matches!(stage, Stage::Index | Stage::RowsCopy)
                    || (Self::back_on_screen(machine) && (*now == shown || unsorted)),
                "the build's Stop left view {view} building: asked {:?}, shown {now:?}",
                machine.asked()
            ),
            Stopped::Whole => assert!(
                stage == Stage::AtRest
                    || (Self::back_on_screen(machine) && (*now == shown || unsorted)),
                "a refused Stop left view {view} building: asked {:?}, shown {now:?}",
                machine.asked()
            ),
            Stopped::Filter(filter, waited) => assert!(
                !waited || !machine.asked().filters.contains(filter),
                "a filter's Stop left view {view} asking it: {:?}",
                machine.asked()
            ),
            // Over rows to be built again it is the build's: their own
            // sort stays theirs, and they rest once DuckDB is back.
            Stopped::Sort => assert!(
                !matches!(stage, Stage::RowsCopy | Stage::SortCopy)
                    || asked.sort.is_none()
                    || *machine.asked() != asked
                    || (machine.forgot() && machine.asked() == machine.shown()),
                "the sort's Stop left view {view} asking what it asked: {asked:?}"
            ),
        }
        if *now == shown {
            return;
        }
        let landed = match &stopped {
            Stopped::Build | Stopped::Whole => unsorted,
            // Rows to come come, unsorted. Those on screen stay, but
            // where the visitor had cleared their sort: it stays cleared.
            Stopped::Sort => {
                (stage == Stage::RowsCopy || (stage == Stage::SortCopy && cleared))
                    && now.filters == asked.filters
                    && now.sort.is_none()
            }
            // Every row, where no sort is asked.
            Stopped::Filter(filter, _) => {
                now.filters.is_empty()
                    && now.sort.is_none()
                    && !self.views[view].conditioned
                    && asked.filters.contains(filter)
            }
        };
        assert!(
            landed && now == machine.asked(),
            "a Stop put rows on screen: view {view} had {shown:?}, asked {asked:?}, has {now:?}"
        );
    }

    // The engine, the log, and the table: effects carried out.

    fn count_cell(&mut self, view: usize, event: &Event) {
        let machine = &self.views[view].machine;
        let own = |job: &JobId| machine.job() == Some(*job);
        let kind = match event {
            Event::Opened { .. } => 0,
            Event::Step { .. } => 1,
            Event::Unsorted { .. } => 2,
            Event::Back { .. } => 3,
            Event::IndexIn { job, .. } if own(job) => 4,
            Event::CopyIn { job } if own(job) => 5,
            Event::Failed { job, .. } if own(job) => 6,
            Event::IndexIn { .. } | Event::CopyIn { .. } | Event::Failed { .. } => 7,
            Event::StopBuild { .. } => 8,
            Event::StopSort { .. } => 9,
            Event::StopFilter { .. } => 10,
            Event::Made { .. } => 11,
            Event::Parked => 12,
            Event::Shown => 13,
            Event::Closed => 14,
            Event::Replaced => 15,
            Event::BackRefused { .. } => 16,
            Event::Unmade => 17,
            Event::Lost { blamed: None } => 18,
            Event::Lost { blamed: Some(_) } => 19,
            Event::Restored => 20,
            Event::TryAgain => 21,
            Event::Reread { .. } => 22,
            Event::Spread { .. } => 23,
            Event::Emptied { ran_out: None } => 24,
            Event::Emptied { ran_out: Some(_) } => 25,
            Event::Unstored { .. } => 26,
        };
        self.tally.events += 1;
        if !machine.is_closed() {
            self.tally.cells[kind][stage_index(machine.stage())] += 1;
        }
    }

    fn send(&mut self, view: usize, event: Event) -> Vec<Effect> {
        self.count_cell(view, &event);
        self.ids.entry = self.log.len() as EntryId;
        let acted = matches!(
            event,
            Event::Step { .. }
                | Event::Back { .. }
                | Event::StopBuild { .. }
                | Event::StopSort { .. }
                | Event::StopFilter { .. }
                | Event::TryAgain
        );
        let refused = self.views[view].line.as_ref().is_some_and(refusal);
        // While it is down, a view's machine is sent no step: the holder
        // refuses first.
        let asks = matches!(
            event,
            Event::Step { .. } | Event::Unsorted { .. } | Event::Back { .. } | Event::TryAgain
        );
        assert!(
            !self.views[view].machine.down()
                || !(asks || matches!(event, Event::Made { .. } | Event::Unmade)),
            "view {view}'s machine is sent a step while it is down: {event:?}"
        );
        if asks {
            self.asked_again(view);
        }
        // A filter's Stop asks for the rows the rest keep.
        if matches!(event, Event::StopFilter { .. }) {
            self.pressed(view);
        }
        let rested = self.views[view].machine.rest().is_some();
        if matches!(event, Event::Lost { .. } | Event::Emptied { .. }) {
            self.views[view].lost = true;
        }
        // Rows at rest are asked again only by the visitor; those that
        // rested for a task's table, once a press on another view that
        // reads it has made it.
        let made = matches!(event, Event::Made { .. })
            && matches!(self.views[view].machine.rest(), Some(Rest::Unmade(_)));
        self.unasked = rested && !asks && !made;
        self.again = self.views[view].machine.forgot();
        let effects = self.views[view].machine.handle(event, &mut self.ids);
        for effect in &effects {
            self.carry_out(view, effect);
        }
        let rests = self.views[view].machine.rest().is_some();
        self.tally.reached.rested += u64::from(rests && !rested);
        // A refusal's line stays until the visitor acts on the view: what
        // the machine hears of its jobs, rows landing among it, never
        // clears it.
        let open = !self.views[view].machine.is_closed();
        if refused && !acted && open {
            assert!(
                self.views[view].line.as_ref().is_some_and(refusal),
                "view {view}: a refusal's line was cleared by no action of the visitor's"
            );
            let landed = effects
                .iter()
                .any(|effect| matches!(effect, Effect::TableTakes { .. }));
            self.tally.refusal_kept += u64::from(landed);
        }
        effects
    }

    fn carry_out(&mut self, at: usize, effect: &Effect) {
        // No effect names a table of an engine that's gone.
        let names: Vec<JobId> = match effect {
            Effect::GiveUp { job } | Effect::DropTable { job } => vec![*job],
            Effect::StartCopy { index, .. } => index.iter().copied().collect(),
            Effect::TableTakes { from, copy, .. } => {
                let index = match from {
                    RowsFrom::Index(job) => Some(*job),
                    _ => None,
                };
                index.into_iter().chain(*copy).collect()
            }
            _ => Vec::new(),
        };
        for job in names {
            self.named(at, job, effect);
        }
        match effect {
            Effect::StartIndex { job, filters } => {
                self.start(at, *job, Makes::Index(filters.clone()));
            }
            Effect::StartCopy {
                job,
                sort,
                over,
                index,
            } => {
                let view = &self.views[at];
                let filters = match (over, index) {
                    (Over::OnScreen, None) => view.table.filters.clone(),
                    (Over::OnScreen, Some(_)) => {
                        panic!("a copy of the rows on screen names an index in hand")
                    }
                    (Over::ToCome, Some(index)) => {
                        assert!(
                            self.indexes.contains(index),
                            "a copy over an index that isn't built: job {}",
                            index.0
                        );
                        match &self.jobs[index].makes {
                            Makes::Index(filters) => filters.clone(),
                            Makes::Copy(_) => panic!("a copy over a copy"),
                        }
                    }
                    (Over::ToCome, None) => {
                        assert!(
                            !view.conditioned,
                            "a copy of every row for a view whose every row is an index"
                        );
                        Filters::new()
                    }
                };
                let key = Key {
                    source: view.conditioned.then_some(at),
                    filters,
                    sort: sort.clone(),
                };
                match self.copies.iter_mut().find(|copy| copy.key == key) {
                    Some(copy) => {
                        self.tally.joined += 1;
                        copy.holders.insert(*job);
                    }
                    None => self.copies.push(Shared {
                        key: key.clone(),
                        holders: BTreeSet::from([*job]),
                    }),
                }
                self.start(at, *job, Makes::Copy(key));
            }
            Effect::GiveUp { job } => {
                let asked = self
                    .jobs
                    .get_mut(job)
                    .expect("a job given up that never was");
                assert!(
                    asked.view == at && asked.ran == Ran::Running,
                    "a job ended twice: view {at} gives up job {}, which {:?}",
                    job.0,
                    asked.ran
                );
                asked.ran = Ran::GivenUp;
                self.views[at].late.push(*job);
                self.release(*job);
            }
            Effect::DropTable { job } => {
                let asked = self.jobs.get(job).expect("a table dropped that never was");
                assert!(
                    asked.view == at,
                    "view {at} drops what view {}'s job made",
                    asked.view
                );
                self.indexes.remove(job);
                self.release(*job);
            }
            Effect::TableTakes { rows, from, copy } => self.table_takes(at, rows, *from, *copy),
            Effect::Says { entry, said } => {
                self.entry_named(at, *entry);
                assert!(
                    matches!(said, Said::Rows(_)) || !self.landed[*entry as usize],
                    "a step that landed is said {said:?}: entry {entry}"
                );
                // Nothing counted is said so only of a view whose task
                // made no rows, or whose table ran out.
                let machine = &self.views[at].machine;
                let ran_out = matches!(machine.rest(), Some(Rest::Unmade(_)));
                assert!(
                    match said {
                        Said::Unmade => machine.unmade || ran_out,
                        Said::Rows(_) => !machine.unmade,
                        _ => true,
                    },
                    "entry {entry} of view {at} is said {said:?}"
                );
                // No count before a task's rows were first in.
                let machine = &self.views[at].machine;
                assert!(
                    !(matches!(said, Said::Rows(_)) && machine.making && !machine.made),
                    "entry {entry} of view {at} is counted before its task's rows are in"
                );
                write(&mut self.log, &mut self.views[at].current, effect);
                if let Said::Rows(count) = said {
                    self.counted(at, *entry, *count);
                }
            }
            Effect::Ended { entry, how } => {
                self.entry_named(at, *entry);
                assert!(
                    !self.landed[*entry as usize],
                    "a step that landed is said {how:?}: entry {entry}"
                );
                write(&mut self.log, &mut self.views[at].current, effect);
            }
            Effect::Rebased { entry, .. } => {
                self.entry_named(at, *entry);
                assert!(
                    !self.landed[*entry as usize],
                    "a step that landed is rebased: entry {entry}"
                );
                write(&mut self.log, &mut self.views[at].current, effect);
            }
            Effect::StepAdded {
                id,
                again,
                from,
                step,
                ..
            } => {
                assert!(!self.gone, "a step added to a log that's gone");
                // No count before a task's rows were first in.
                let machine = &self.views[at].machine;
                assert!(
                    !(machine.making && !machine.made),
                    "a step added to view {at} is counted before its task's rows are in"
                );
                if let From::Before(entry) = from {
                    self.entry_named(at, *entry);
                }
                if *again {
                    self.entry_named(at, *id);
                    self.tally.rewritten += 1;
                } else {
                    self.owner.push(at);
                    self.landed.push(true);
                    match step {
                        Added::StoppedBack => self.tally.stopped_back += 1,
                        Added::CouldntGoBack { .. } => self.tally.couldnt_go_back += 1,
                        Added::CouldntKeepSort { .. } => self.tally.couldnt_keep_sort += 1,
                    }
                }
                write(&mut self.log, &mut self.views[at].current, effect);
                if let Effect::StepAdded {
                    id, count, rows, ..
                } = effect
                {
                    self.counted(at, *id, *count);
                    // `undo` from a sort that couldn't be kept asks other
                    // rows: never the ones just refused.
                    if let Added::CouldntKeepSort { sort, .. } = step {
                        let refused = Rows {
                            filters: rows.filters.clone(),
                            sort: Some(sort.clone()),
                        };
                        let taken_from = self.log[*id as usize]
                            .from
                            .and_then(|from| self.log[from as usize].state.as_ref());
                        // But of rows built again after a stop: no step
                        // waits there, so the machine can't know how far
                        // back their sort was set, and `undo` may ask it
                        // again (refused again, it says so as a going
                        // back refused).
                        assert!(
                            taken_from != Some(&refused) || self.again,
                            "a sort that couldn't be kept is asked again by undo: entry {id}"
                        );
                    }
                }
            }
            Effect::Controller { rows, back_to } => {
                if let Some(entry) = back_to {
                    assert!(
                        self.views[at].current == Some(*entry),
                        "the controller goes back to entry {entry}, the log's current is {:?}",
                        self.views[at].current
                    );
                }
                self.views[at].controller = rows.clone();
            }
            Effect::ViewClosed => {
                self.tally.closed_itself += 1;
                self.table_dropped(at);
            }
            // As the table forgets (`crate::table::lose`): no `DROP`, no
            // cancel, and it draws no rows, in no order. The engine's own
            // tables went with it.
            Effect::Forgotten => {
                let view = &mut self.views[at];
                view.table = Rows::default();
                view.table_index = None;
                view.table_copy = None;
                view.drawn = false;
            }
            Effect::Notice(notice) => {
                let view = &mut self.views[at];
                if !matches!(notice, Notice::Cleared | Notice::Landed) {
                    view.notices.push(notice.clone());
                }
                keep_line(&mut view.line, notice);
            }
        }
    }

    fn start(&mut self, view: usize, job: JobId, makes: Makes) {
        let machine = &self.views[view].machine;
        assert!(
            !machine.parked && !machine.making && !machine.unmade,
            "view {view} starts a build while it's parked, before its rows are made, or with none made"
        );
        assert!(
            !self
                .jobs
                .values()
                .any(|job| job.view == view && job.ran == Ran::Running),
            "view {view} starts a build beside another of its own"
        );
        self.starts(view, &makes);
        assert!(
            !self.unasked,
            "rows at rest are asked again with no press: view {view}'s {makes:?}"
        );
        // Every waiting step that asked a sort's copy is answered by its
        // refusal, so a later failure falls back to none that asks it.
        if let Makes::Copy(key) = &makes {
            assert!(
                !self.views[view].copies_refused.contains(key),
                "a sort refused is asked again with no press: view {view}'s {key:?}"
            );
        }
        self.tally.jobs += 1;
        let again = self.jobs.insert(
            job,
            Asked {
                view,
                makes,
                ran: Ran::Running,
                started: self.at,
                generation: self.engine.generation,
            },
        );
        assert!(again.is_none(), "job {} is named twice", job.0);
    }

    /// `job`'s hold on its copy is over; the copy goes with its last.
    fn release(&mut self, job: JobId) {
        for copy in &mut self.copies {
            copy.holders.remove(&job);
        }
        self.copies.retain(|copy| !copy.holders.is_empty());
    }

    /// The view's table is dropped: what it read goes with it.
    fn table_dropped(&mut self, view: usize) {
        if let Some(index) = self.views[view].table_index.take() {
            self.indexes.remove(&index);
        }
        if let Some(copy) = self.views[view].table_copy.take() {
            self.release(copy);
        }
    }

    /// An entry's count is its own rows': those its filters keep. (Not
    /// checked of every group's rows, whose first index a task may make.)
    fn counted(&self, view: usize, entry: EntryId, count: Option<u64>) {
        if self.views[view].conditioned {
            return;
        }
        let filters = match &self.log[entry as usize].state {
            Some(rows) => &rows.filters,
            None => panic!("entry {entry} is counted with no state"),
        };
        let theirs = (!filters.is_empty()).then(|| count_of(filters));
        assert!(
            count == theirs,
            "entry {entry} is counted with other rows' count: {count:?} for {filters:?}"
        );
    }

    fn entry_named(&self, view: usize, entry: EntryId) {
        assert!(!self.gone, "an entry named in a log that's gone: {entry}");
        assert!(
            self.owner.get(entry as usize) == Some(&view),
            "view {view} names entry {entry}, which isn't its own"
        );
    }

    /// The table takes rows: read from tables that are built, for exactly
    /// those rows. It drops what it read before.
    fn table_takes(&mut self, at: usize, rows: &Rows, from: RowsFrom, copy: Option<JobId>) {
        assert!(
            self.engine.takes(),
            "view {at}'s rows land while the engine is down, or before the file is open again"
        );
        self.views[at].drawn = true;
        match from {
            RowsFrom::OnScreen => assert!(
                rows.filters == self.views[at].table.filters,
                "the table keeps its rows under other filters: {:?}",
                rows.filters
            ),
            RowsFrom::Index(job) => {
                let built = self.indexes.contains(&job)
                    && self.jobs[&job].view == at
                    && self.jobs[&job].makes == Makes::Index(rows.filters.clone());
                assert!(
                    built,
                    "the table takes an index that isn't built for its rows: job {}",
                    job.0
                );
                if let Some(old) = self.views[at].table_index.replace(job) {
                    self.indexes.remove(&old);
                }
            }
            RowsFrom::EveryRow => {
                assert!(
                    rows.filters.is_empty() && !self.views[at].conditioned,
                    "the table takes every row for {:?}",
                    rows.filters
                );
                if let Some(old) = self.views[at].table_index.take() {
                    self.indexes.remove(&old);
                }
            }
        }
        match (copy, &rows.sort) {
            (None, None) => {}
            (Some(job), Some(sort)) => {
                let asked = &self.jobs[&job];
                let fits = matches!(&asked.makes, Makes::Copy(key)
                    if key.sort == *sort && key.filters == rows.filters);
                let held = self
                    .copies
                    .iter()
                    .any(|shared| shared.holders.contains(&job));
                assert!(
                    asked.view == at && asked.ran == Ran::In && fits && held,
                    "the table reads a copy that isn't built for its rows: job {}",
                    job.0
                );
            }
            _ => panic!("the table takes {:?} with copy {copy:?}", rows.sort),
        }
        if let Some(old) = std::mem::replace(&mut self.views[at].table_copy, copy) {
            self.release(old);
        }
        self.views[at].table = rows.clone();
    }

    /// An entry answered with its rows that waits no longer has landed.
    fn note_landed(&mut self) {
        if self.gone {
            return;
        }
        for (id, entry) in self.log.iter().enumerate() {
            if self.owner[id] == NO_VIEW {
                continue;
            }
            let machine = &self.views[self.owner[id]].machine;
            if matches!(entry.reply, Reply::Said(Said::Rows(_)))
                && !machine
                    .pending()
                    .any(|waiting| waiting.entry as usize == id)
            {
                self.landed[id] = true;
            }
        }
    }

    // What holds after every event.

    /// What a view's table draws once the effects held for it are given:
    /// its rows, its index, its copy.
    fn drawn(&self, at: usize) -> (Rows, Option<JobId>, Option<JobId>) {
        let view = &self.views[at];
        let mut drawn = (view.table.clone(), view.table_index, view.table_copy);
        for held in view.machine.held() {
            if let Effect::TableTakes { rows, from, copy } = held {
                drawn.0 = rows.clone();
                match from {
                    RowsFrom::OnScreen => {}
                    RowsFrom::Index(job) => drawn.1 = Some(*job),
                    RowsFrom::EveryRow => drawn.1 = None,
                }
                drawn.2 = *copy;
            }
        }
        drawn
    }

    fn check(&mut self) {
        self.agrees();
        let mut owned = BTreeSet::new();
        let mut holding = BTreeSet::new();
        for (at, view) in self.views.iter().enumerate() {
            let machine = &view.machine;
            let running: Vec<(&JobId, &Asked)> = self
                .jobs
                .iter()
                .filter(|(_, job)| job.view == at && job.ran == Ran::Running)
                .collect();
            if machine.is_closed() {
                assert!(running.is_empty(), "closed, view {at}'s job runs on");
                assert!(
                    view.table_index.is_none() && view.table_copy.is_none(),
                    "closed, view {at}'s table is still there"
                );
                continue;
            }
            // The filters and sort asked are the controller's, and the
            // log's current entry says them.
            assert!(
                *machine.asked() == view.controller,
                "what view {at} asks isn't the controller's: {:?}, {:?}",
                machine.asked(),
                view.controller
            );
            assert!(
                machine.current() == view.current,
                "view {at}'s current entry isn't the log's: {:?}, {:?}",
                machine.current(),
                view.current
            );
            assert!(
                machine.asked == machine.logged,
                "view {at} asks what its current entry doesn't"
            );
            if !self.gone {
                let state = view
                    .current
                    .and_then(|id| self.log[id as usize].state.as_ref());
                assert!(
                    state == Some(&view.controller),
                    "view {at}'s current entry doesn't say what's asked: {state:?}, {:?}",
                    view.controller
                );
            }
            // Nothing is on a table that has drawn no rows.
            assert!(
                !machine.rows_to_come()
                    || (view.table_index.is_none() && view.table_copy.is_none()),
                "view {at} says its first rows are to come over rows its table has"
            );
            // The job out is the one running, and builds what's asked.
            let out: Vec<JobId> = machine.job().into_iter().collect();
            let ran: Vec<JobId> = running.iter().map(|(id, _)| **id).collect();
            assert!(
                out == ran,
                "view {at}'s job out isn't the one running: {out:?}, {ran:?}"
            );
            for (id, job) in &running {
                let gives = match &job.makes {
                    Makes::Index(filters) => *filters == machine.asked().filters,
                    Makes::Copy(key) => {
                        key.filters == machine.asked().filters
                            && Some(&key.sort) == machine.asked().sort.as_ref()
                    }
                };
                assert!(
                    gives,
                    "view {at}'s job {} doesn't build what's asked: {:?} for {:?}",
                    id.0,
                    job.makes,
                    machine.asked()
                );
                if matches!(job.makes, Makes::Copy(_)) {
                    holding.insert(**id);
                }
            }
            // At rest nothing waits; anywhere else a build is out, unless
            // the view starts none yet.
            // A view whose task makes its rows, first or again, isn't at
            // rest: a step over them is answered when they're made.
            if machine.stage() == Stage::AtRest && !machine.down() && !machine.making {
                assert!(
                    machine.pending().next().is_none(),
                    "at rest, view {at} has steps pending"
                );
                assert!(
                    machine.job().is_none() && machine.in_hand().is_none(),
                    "at rest, view {at} holds a build"
                );
            } else if machine.stage() != Stage::AtRest
                && !machine.parked
                && !machine.making
                && !machine.down()
                && machine.rest().is_none()
            {
                assert!(
                    machine.job().is_some(),
                    "view {at} waits for rows with no build out"
                );
            }
            assert!(
                machine.parked || machine.held().is_empty(),
                "shown, view {at} holds effects"
            );
            // A view whose task made no rows is at rest, builds nothing,
            // and its table reads nothing built.
            if machine.unmade {
                let (_, index, copy) = self.drawn(at);
                assert!(
                    machine.stage() == Stage::AtRest
                        && !machine.sort_waits()
                        && index.is_none()
                        && copy.is_none(),
                    "view {at} has no rows made, yet waits or reads a table"
                );
                continue;
            }
            // The table draws what the machine has as shown, through
            // tables built for it.
            let (rows, index, copy) = self.drawn(at);
            let draws = view.should_draw();
            assert!(
                rows == draws,
                "view {at}'s table doesn't draw what's shown: {rows:?}, {draws:?}"
            );
            // Rows with no table since the engine stopped read none.
            if !view.conditioned && view.drawn {
                assert!(
                    index.is_some() != rows.filters.is_empty(),
                    "view {at}'s table reads index {index:?} for {:?}",
                    rows.filters
                );
            }
            assert!(
                copy.is_some() == (rows.sort.is_some() && view.drawn),
                "view {at}'s table reads copy {copy:?} for {:?}",
                rows.sort
            );
            // Every index has one owner, every copy its holders.
            owned.extend(view.table_index);
            owned.extend(machine.in_hand());
            holding.extend(view.table_copy);
            for held in machine.held() {
                if let Effect::TableTakes { from, copy, .. } = held {
                    if let RowsFrom::Index(job) = from {
                        owned.insert(*job);
                    }
                    holding.extend(*copy);
                }
            }
        }
        assert!(
            self.indexes == owned,
            "an index with no owner, or an owner with none: built {:?}, owned {owned:?}",
            self.indexes
        );
        let held: BTreeSet<JobId> = self
            .copies
            .iter()
            .flat_map(|copy| copy.holders.iter().copied())
            .collect();
        assert!(
            held == holding,
            "a copy held by nothing, or a holder with none: held {held:?}, named {holding:?}"
        );
        // No entry counts unless its view's machine holds it.
        if !self.gone {
            for (id, entry) in self.log.iter().enumerate() {
                if entry.reply == Reply::Said(Said::Counting) {
                    let waits = self.views[self.owner[id]]
                        .machine
                        .pending()
                        .any(|waiting| waiting.entry as usize == id);
                    assert!(waits, "entry {id} counts with nothing to count it");
                }
            }
        }
        let together = self.copies.iter().any(|copy| {
            let tables = self
                .views
                .iter()
                .filter(|view| {
                    view.table_copy
                        .is_some_and(|job| copy.holders.contains(&job))
                })
                .count();
            tables > 1
        });
        self.tally.together += u64::from(together);
    }
}

// The generator.

/// splitmix64: a seed's sequence is the same everywhere.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn one_in(&mut self, of: u64) -> bool {
        self.below(of) == 0
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }

    fn sort(&mut self) -> Option<&'static str> {
        (!self.one_in(4)).then(|| self.pick(&SORTS))
    }

    /// A view, the first ones most often.
    fn view(&mut self) -> usize {
        match self.below(20) {
            0..=9 => 0,
            10..=15 => 1,
            16..=18 => 2,
            _ => 3,
        }
    }

    /// "Show rows" of any three filters: often one twice.
    fn rows(&mut self) -> Do {
        let columns = [
            self.pick(&FILTERS),
            self.pick(&FILTERS),
            self.pick(&FILTERS),
        ];
        Do::Rows(columns, self.one_in(3).then(|| self.pick(&SORTS)))
    }

    /// "Show rows" of the filters a view of the file's rows is open on,
    /// in another order (the last first, the first again where it has
    /// fewer than three); of any three where none is.
    fn rows_again(&mut self, model: &Model) -> Do {
        let open: Vec<&View> = model
            .views
            .iter()
            .filter(|view| view.plain && !view.machine.is_closed())
            .filter(|view| !view.controller.filters.is_empty())
            .collect();
        if open.is_empty() {
            return self.rows();
        }
        let view = self.pick(&open);
        // The order it draws them in, turned round.
        let drawn = view.controller.filters.drawn().iter().rev();
        let named: Vec<&'static str> = drawn
            .filter_map(|kept| {
                FILTERS
                    .iter()
                    .copied()
                    .find(|column| kept.column == *column)
            })
            .collect();
        let mut columns = [named[0]; 3];
        for (place, column) in columns.iter_mut().zip(&named) {
            *place = column;
        }
        Do::Rows(columns, None)
    }

    fn open(&mut self) -> Do {
        if self.one_in(3) {
            return self.rows();
        }
        let column = self.one_in(2).then(|| self.pick(&FILTERS));
        let sort = self.one_in(2).then(|| self.pick(&SORTS));
        // A task's view half the time: a grouping's table more often
        // than every group's rows.
        Do::Open(self.one_in(4), self.one_in(2), column, sort)
    }

    /// A pivot's values read, its opening written with a filter on one of
    /// their columns, a sort by one, or both.
    fn spread(&mut self, view: usize) -> Do {
        let filter = (!self.one_in(4)).then(|| self.pick(&FILTERS));
        let sort = (filter.is_none() || self.one_in(2)).then(|| self.pick(&SORTS));
        Do::Spread(view, filter, sort)
    }

    /// Something of the engine's stopping or its recovery, any at all.
    fn engine(&mut self) -> Do {
        let view = self.view();
        match self.below(45) {
            39..=41 => Do::Ended((!self.one_in(4)).then_some(view)),
            42..=43 => Do::PutBack,
            44 => Do::NotPutBack,
            36..=37 => Do::Silent,
            38 => Do::Answered,
            32..=34 => Do::Correct,
            35 => Do::Reread,
            0..=4 => Do::Stop(Some(view)),
            5..=7 => Do::Stop(None),
            8..=10 => Do::Restart,
            11..=12 => Do::Heard,
            13..=14 => Do::ReadAgain,
            15..=17 => Do::Ready,
            18 => Do::Unstarted,
            19..=21 => Do::Reopened,
            22 => Do::Changed,
            23 => Do::Reshaped,
            24 => Do::Unopened,
            25..=26 => Do::Retry,
            27..=28 => Do::TryAgain(view),
            29 => Do::Wedge,
            30 => Do::CloseFile,
            _ => Do::Slow,
        }
    }

    fn event(&mut self) -> Do {
        if self.one_in(12) {
            return self.engine();
        }
        let view = self.view();
        match self.below(100) {
            0..=9 => Do::Filter(view, self.pick(&FILTERS)),
            10..=14 => Do::Clear(view, self.pick(&FILTERS)),
            15..=20 => Do::Sort(view, self.sort()),
            21..=23 => Do::Hide(view),
            24 => Do::Reorder(view),
            25..=26 => Do::FilterSort(view, self.pick(&FILTERS), self.pick(&SORTS)),
            27 => Do::ClearSort(view, self.pick(&FILTERS), self.pick(&SORTS)),
            28..=29 => Do::Swap(view, self.pick(&FILTERS), self.pick(&FILTERS)),
            30 => Do::Unsorted(view),
            31..=33 => Do::Sort(view, self.sort()),
            34..=41 => Do::Undo(view),
            42..=45 => Do::Back(view, self.below(8) as usize),
            46..=59 => Do::Land(view),
            60..=64 => Do::Fail(view),
            65..=67 => Do::Late(view, self.below(4) as usize, !self.one_in(3)),
            68..=69 => Do::Stray(view, self.one_in(2)),
            70..=74 => Do::StopBuild(view),
            75..=79 => Do::StopSort(view, self.one_in(4)),
            80..=85 => Do::StopFilter(view, self.pick(&FILTERS), self.one_in(4)),
            86..=89 => Do::Park(view),
            90..=92 => Do::Show(view),
            93 => Do::Refused(view),
            94 => self.open(),
            95 if self.one_in(2) => Do::Share(view),
            95 => self.open(),
            96 => Do::Made(view),
            97 if self.one_in(2) => self.spread(view),
            97 => Do::Unmade(view),
            98 => Do::Close(view),
            _ if self.one_in(6) => Do::Replace,
            _ => Do::Show(view),
        }
    }
}

impl Rng {
    /// An event that does something where `model` is: a job out is
    /// answered or stopped more often than not, a filter cleared or
    /// stopped is one that's asked, a parked view is shown, and a going
    /// back refused is asked again.
    fn likely(&mut self, model: &Model) -> Do {
        use crate::recovery::State;
        let open: Vec<usize> = (0..model.views.len())
            .filter(|&view| model.open(view))
            .collect();
        // A stop under way goes on more often than not: reported, the
        // engine started, the file opened; else something lands on it (a
        // second stop, Restart, a file that changed), or the views are
        // pressed while they wait.
        let engine = &model.engine;
        let state = model.recovery.state();
        let next = if engine.stopping {
            // Or the start fails before the press reaches it.
            let fails = engine.up == Up::Loading && self.one_in(2);
            Some(if fails { Do::Unstarted } else { Do::Heard })
        } else if matches!(state, State::Stopped(_)) {
            Some(if self.one_in(5) {
                Do::CloseFile
            } else {
                Do::ReadAgain
            })
        } else if engine.up == Up::Loading {
            Some(match self.below(17) {
                0..=1 => Do::Unstarted,
                2..=3 => Do::Silent,
                4..=9 if model.recovery.silent() => Do::Retry,
                10..=11 if model.recovery.silent() => Do::Answered,
                // Its first start, or one with nothing open: seldom met.
                12..=14 if *state == State::Running => Do::Silent,
                _ => Do::Ready,
            })
        } else if engine.opening {
            Some(match self.below(12) {
                0 => Do::Changed,
                1 => Do::Reshaped,
                2 => Do::Unopened,
                _ => Do::Reopened,
            })
        } else if engine.rereading {
            Some(match self.below(12) {
                0 => Do::Unread,
                1 => Do::Correct,
                _ => Do::Reread,
            })
        } else if engine.putting {
            Some(if self.one_in(8) {
                Do::NotPutBack
            } else {
                Do::PutBack
            })
        } else if engine.up == Up::Down {
            Some(Do::Retry)
        } else {
            None
        };
        if let Some(next) = next {
            match self.below(20) {
                0..=14 => return next,
                15 => return Do::Stop(self.one_in(2).then(|| self.view())),
                16 => return Do::Restart,
                _ => {}
            }
        }
        if open.is_empty() {
            return if self.one_in(2) {
                self.engine()
            } else {
                self.event()
            };
        }
        // The engine stops under whatever is there: a build blamed more
        // often than not, where one is out.
        let mending = matches!(state, State::Restoring(_));
        if self.one_in(if mending { 8 } else { 40 }) {
            let out: Vec<usize> = open
                .iter()
                .copied()
                .filter(|&view| model.views[view].machine.job().is_some() || model.views[view].task)
                .collect();
            return match self.below(8) {
                0..=3 if !out.is_empty() => Do::Stop(Some(self.pick(&out))),
                0..=4 => Do::Stop(None),
                5..=6 => Do::Restart,
                _ => Do::Wedge,
            };
        }
        // A checkpoint ends the views' database: as a table was stored
        // more often than not, in a recovery's rebuilds too. With none
        // left, DuckDB is started again.
        if !model.recovery.keeps() && self.one_in(3) {
            return Do::Restart;
        }
        let often = if mending { 8 } else { 40 };
        if self.one_in(if engine.kept { often } else { 10 * often }) {
            let stored: Vec<usize> = open
                .iter()
                .copied()
                .filter(|&view| {
                    let at = &model.views[view];
                    at.task
                        || at.table_index.is_some()
                        || at.table_copy.is_some()
                        || at.machine.in_hand().is_some()
                })
                .collect();
            let named = !stored.is_empty() && !self.one_in(4);
            return Do::Ended(named.then(|| self.pick(&stored)));
        }
        let resting: Vec<usize> = open
            .iter()
            .copied()
            .filter(|&view| model.views[view].machine.rest().is_some())
            .collect();
        if !resting.is_empty() && self.one_in(3) {
            return Do::TryAgain(self.pick(&resting));
        }
        let building: Vec<usize> = open
            .iter()
            .copied()
            .filter(|&view| model.views[view].machine.job().is_some())
            .collect();
        let view = if !building.is_empty() && self.one_in(2) {
            self.pick(&building)
        } else {
            self.pick(&open)
        };
        let machine = &model.views[view].machine;
        let asked: Vec<&'static str> = FILTERS
            .iter()
            .copied()
            .filter(|column| {
                let asked = &machine.asked().filters;
                asked.iter().any(|filter| filter.column == *column)
            })
            .collect();
        let one_asked = |rng: &mut Rng| {
            if !asked.is_empty() && !rng.one_in(4) {
                rng.pick(&asked)
            } else {
                rng.pick(&FILTERS)
            }
        };
        if machine.parked && self.one_in(3) {
            return Do::Show(view);
        }
        // Filters as a set: the same ones asked in another order, more
        // often where that's all the step is; a view's own asked again
        // as "Show rows".
        let rests = machine.stage() == Stage::AtRest && machine.job().is_none();
        if rests && machine.asked().filters.len() > 1 && self.one_in(8) {
            return Do::Reorder(view);
        }
        if model.views[view].plain && self.one_in(12) {
            return self.rows_again(model);
        }
        // A task's view: answered, or stopped mid-build, which is its
        // close (the task's Stop); once made, duplicated onto its table.
        if model.views[view].task && !model.views[view].spread && self.one_in(4) {
            return self.spread(view);
        }
        if model.views[view].task && self.one_in(3) {
            return match self.below(10) {
                0..=1 => Do::Close(view),
                2..=4 => Do::Unmade(view),
                5 => Do::Ended(Some(view)),
                _ => Do::Made(view),
            };
        }
        if model.views[view].family.is_some()
            && !model.views[view].task
            && !machine.making
            && self.one_in(3)
        {
            return Do::Share(view);
        }
        if let Some(refusal) = &machine.refusal
            && self.one_in(2)
        {
            let nth = (0..model.log.len())
                .filter(|&id| model.owner[id] == view && model.log[id].state.is_some())
                .position(|id| id as EntryId == refusal.to);
            if let Some(nth) = nth {
                return Do::Back(view, nth);
            }
        }
        // The same going back, asked again from its refusal's step, is
        // refused again more often than chance has it.
        let retrying = machine
            .refusal
            .as_ref()
            .is_some_and(|refusal| refusal.retrying);
        if retrying && machine.job().is_some() && self.one_in(2) {
            return Do::Fail(view);
        }
        if machine.job().is_some() {
            match self.below(100) {
                0..=29 => Do::Land(view),
                30..=39 => Do::Fail(view),
                40..=47 => Do::StopBuild(view),
                48..=55 => Do::StopSort(view, self.one_in(5)),
                56..=65 => Do::StopFilter(view, one_asked(self), self.one_in(5)),
                66..=75 => Do::Filter(view, self.pick(&FILTERS)),
                76..=78 => Do::Clear(view, one_asked(self)),
                79 => Do::ClearSort(view, one_asked(self), self.pick(&SORTS)),
                80..=83 => Do::Sort(view, self.sort()),
                84..=85 => Do::Hide(view),
                86 => Do::Reorder(view),
                87..=91 => Do::Undo(view),
                92..=93 => Do::Back(view, self.below(8) as usize),
                94 => Do::Unsorted(view),
                95 => Do::Sort(view, self.sort()),
                96..=97 => Do::Park(view),
                _ => Do::Late(view, self.below(4) as usize, !self.one_in(3)),
            }
        } else {
            match self.below(100) {
                0..=24 => Do::Filter(view, self.pick(&FILTERS)),
                25..=32 => Do::Clear(view, one_asked(self)),
                33..=44 => Do::Sort(view, self.sort()),
                45..=47 => Do::Hide(view),
                48..=49 => Do::Reorder(view),
                50..=52 => Do::FilterSort(view, self.pick(&FILTERS), self.pick(&SORTS)),
                53 => Do::ClearSort(view, one_asked(self), self.pick(&SORTS)),
                54..=56 => Do::Swap(view, one_asked(self), self.pick(&FILTERS)),
                57 => Do::Unsorted(view),
                58..=62 => Do::Sort(view, self.sort()),
                63..=76 => Do::Undo(view),
                77..=82 => Do::Back(view, self.below(8) as usize),
                83..=86 => Do::Park(view),
                87..=89 => Do::Show(view),
                90..=92 if self.one_in(3) => self.rows_again(model),
                90..=92 => self.open(),
                93..=94 => Do::Late(view, self.below(4) as usize, !self.one_in(3)),
                95 => Do::Stray(view, self.one_in(2)),
                96 => Do::Close(view),
                97 => Do::StopBuild(view),
                98 => Do::StopSort(view, self.one_in(5)),
                _ => Do::StopFilter(view, one_asked(self), self.one_in(5)),
            }
        }
    }
}

/// The sequence a seed makes. Most events are chosen knowing where the
/// ones before left things ([`Rng::likely`]), so a run reaches the
/// machine's far corners; one in five is any event at all
/// ([`Rng::event`]), since a late answer and a press on a stale control
/// arrive in states that didn't ask for them. The sequence itself is
/// plain data, and means something with any of its events deleted.
fn sequence(seed: u64) -> Vec<Do> {
    let mut rng = Rng::new(seed);
    let mut model = Model::new();
    let mut events = Vec::new();
    if rng.one_in(3) {
        events.push(Do::Slow);
        model.apply(Do::Slow);
    }
    for _ in 0..6 + rng.below(50) {
        let event = if rng.one_in(5) {
            rng.event()
        } else {
            rng.likely(&model)
        };
        events.push(event);
        // It fails here: the sequence so far is the one to report.
        if quietly(|| model.apply(event)).is_err() {
            break;
        }
    }
    events
}

/// `events` up to a place `rng` chooses, and the engine stopped there, a
/// view's build the one running or none: [`Model::recovered`] says whether
/// it holds anything of it.
fn with_a_stop(events: &[Do], rng: &mut Rng) -> Vec<Do> {
    let at = rng.below(events.len() as u64 + 1) as usize;
    let blame = (!rng.one_in(3)).then(|| rng.view());
    let mut with = events[..at].to_vec();
    with.push(Do::Compared(blame));
    with
}

/// `events` with a view parked and shown again around a stretch of them,
/// chosen by `rng`: [`Model::parked`] says whether the stretch is one it
/// holds anything of.
fn with_a_view_away(events: &[Do], rng: &mut Rng) -> Vec<Do> {
    let view = rng.view();
    let from = rng.below(events.len() as u64 + 1) as usize;
    let to = (from + rng.below(12) as usize).min(events.len());
    let mut with = events.to_vec();
    with.insert(to, Do::Return(view));
    with.insert(from, Do::Away(view));
    with
}

// A failure, shortened and printed.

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

/// What kind of failure `why` is: its words up to the detail.
fn kind(why: &str) -> &str {
    why.split([':', '\n']).next().unwrap_or(why)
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

/// A failing sequence as a test to paste: named for its events, `call`
/// what's held of it (`Model::always(&[`, `]);`).
fn pasted(events: &[Do], call: (&str, &str)) -> String {
    let mut name = String::from("found");
    for event in events.iter().take(8) {
        name.push('_');
        name.push_str(event.word());
    }
    if events.len() > 8 {
        name.push_str("_and_more");
    }
    let mut test = format!("#[test]\nfn {name}() {{\n    {}\n", call.0);
    for event in events {
        let _ = writeln!(test, "        Do::{event:?},");
    }
    let _ = write!(test, "    {}\n}}", call.1);
    test
}

/// `run` holds of `events`, or the test fails with the shortest sequence
/// that fails the same way.
fn hold<T>(seed: u64, events: &[Do], call: (&str, &str), run: impl Fn(&[Do]) -> T) -> T {
    match quietly(|| run(events)) {
        Ok(ran) => ran,
        Err(why) => {
            let short = shorten(events.to_vec(), |events| {
                quietly(|| run(events)).is_err_and(|other| kind(&other) == kind(&why))
            });
            let why = quietly(|| run(&short)).err().unwrap_or(why);
            panic!(
                "seed {seed}: {why}\n\nThe shortest sequence that still fails, as a test to \
                 paste into rows/model.rs:\n\n{}\n",
                pasted(&short, call)
            );
        }
    }
}

fn from_env(name: &str, or: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|set| set.parse().ok())
        .unwrap_or(or)
}

#[test]
fn random_sequences_hold_what_must_always_hold() {
    let first = from_env("ROWS_MODEL_SEED", 1);
    let count = from_env("ROWS_MODEL_COUNT", COUNT);
    let mut tally = Tally::default();
    let end = first.saturating_add(count);
    for seed in first..end {
        let events = sequence(seed);
        let ran = hold(seed, &events, ("Model::always(&[", "]);"), Model::always);
        tally.add(&ran);

        let mut rng = Rng::new(seed ^ 0x5EED);
        let away = with_a_view_away(&events, &mut rng);
        let compared = hold(seed, &away, ("Model::parked(&[", "]);"), Model::parked);
        tally.parked_compared += u64::from(compared);

        let (view, chain) = (rng.view(), rng.below(1000));
        let close = format!("], {view}, {chain});");
        let pressed = hold(seed, &events, ("Model::undone(&[", &close), |events| {
            Model::undone(events, view, chain)
        });
        tally.undone += u64::from(pressed);

        let stopped = with_a_stop(&events, &mut rng);
        let call = ("Model::recovered(&[", "]);");
        let (compared, blamed) = hold(seed, &stopped, call, Model::recovered);
        tally.reached.compared += u64::from(compared);
        tally.reached.compared_blamed += u64::from(blamed);
    }
    println!(
        "seeds from {first}, {} of them: {}",
        end - first,
        tally.said()
    );
    // The run reached what it's for: views sharing a copy, every step
    // the machine adds, and every kind of event. Held of the seeds an
    // ordinary run tries, and any run that starts with them.
    if first == 1 && count >= COUNT {
        assert!(
            tally.joined > 0 && tally.together > 0,
            "no two views read one copy"
        );
        assert!(
            tally.stopped_back > 0
                && tally.couldnt_go_back > 0
                && tally.rewritten > 0
                && tally.couldnt_keep_sort > 0
                && tally.refusal_kept > 0
                && tally.closed_itself > 0,
            "a step the machine adds was never added"
        );
        assert!(tally.parked_compared > count / 10 && tally.undone > count / 10);
        assert!(
            tally.reordered > count / 20
                && tally.opened_several > count / 10
                && tally.named_twice > count / 20
                && tally.switched > count / 50
                && tally.switched_turned > count / 100,
            "filters as sets were reached too seldom"
        );
        assert!(
            tally.shared > count / 100 && tally.shared_made > 0 && tally.task_closed > count / 300,
            "a task's table was reached too seldom: {} shared, {} made again by another's \
             task, {} closed while its task ran",
            tally.shared,
            tally.shared_made,
            tally.task_closed
        );
        assert!(
            tally.reached.compared > count / 10 && tally.reached.compared_blamed > count / 50,
            "a stop was compared with none too seldom"
        );
        tally.reached.all();
        for (kind, cells) in KINDS.iter().zip(&tally.cells) {
            assert!(cells.iter().sum::<u64>() > 0, "never sent: {kind}");
        }
    }
}

#[test]
fn a_failing_sequence_is_shortened_by_deleting_events() {
    // Fails while an undo comes somewhere after a filter of A.
    let fails = |events: &[Do]| {
        let filtered = events.iter().position(|event| *event == Do::Filter(0, "A"));
        let undone = events.iter().rposition(|event| *event == Do::Undo(0));
        matches!((filtered, undone), (Some(filtered), Some(undone)) if filtered < undone)
    };
    let events = sequence(7)
        .into_iter()
        .chain([Do::Filter(0, "A"), Do::Hide(1), Do::Land(0), Do::Undo(0)])
        .chain(sequence(8))
        .collect();
    let short = shorten(events, fails);
    assert_eq!(short.len(), 2);
    assert!(fails(&short));
}

#[test]
fn a_failing_sequence_is_printed_as_a_test_to_paste() {
    let events = [
        Do::Open(false, true, Some("A"), None),
        Do::Sort(0, Some("s")),
        Do::StopFilter(1, "B", false),
        Do::Late(0, 2, true),
    ];
    assert_eq!(
        pasted(&events, ("Model::undone(&[", "], 1, 17);")),
        r#"#[test]
fn found_open_sort_stop_filter_late() {
    Model::undone(&[
        Do::Open(false, true, Some("A"), None),
        Do::Sort(0, Some("s")),
        Do::StopFilter(1, "B", false),
        Do::Late(0, 2, true),
    ], 1, 17);
}"#
    );
}

/// A view whose task failed, opened with a sort, is made again by a read
/// as a view just made: its table draws no sort until its copy lands.
#[test]
fn found_open_unmade_correct() {
    Model::always(&[
        Do::Open(true, true, None, Some("s")),
        Do::Unmade(1),
        Do::Correct,
    ]);
}

/// A sort cleared while a filter's rows were built stays cleared when the
/// sort asked after it is stopped: every row asked again, they land
/// unsorted, though the rows on screen had a sort
/// (`docs/DECISIONS.md`, "Scope", 2026-12-26).
#[test]
fn found_sort_cleared_stop_sort() {
    Model::always(&[
        Do::Sort(0, Some("s")),
        Do::Land(0),
        Do::Filter(0, "B"),
        Do::Unsorted(0),
        Do::Sort(0, Some("t")),
        Do::FilterSort(0, "A", "t"),
        Do::Fail(0),
        Do::ClearSort(0, "B", "t"),
        Do::StopSort(0, true),
    ]);
}

/// A correction is the visitor asking again: the copy DuckDB stopped on
/// is built again after it (`docs/DECISIONS.md`, "Scope", 2026-12-26).
#[test]
fn found_correct_stop_correct() {
    Model::always(&[
        Do::Sort(0, Some("t")),
        Do::Land(0),
        Do::Correct,
        Do::Reread,
        Do::Stop(Some(0)),
        Do::Ready,
        Do::Reopened,
        Do::Correct,
    ]);
}

/// A sort asked twice with another between: the copy DuckDB stopped on is
/// both's, so the one between, refused in its turn, doesn't fall back to a
/// step that asks it again (`docs/DECISIONS.md`, "Scope", 2026-12-05).
#[test]
fn found_sort_asked_twice_stop_fail() {
    Model::always(&[
        Do::Sort(0, Some("s")),
        Do::Sort(0, Some("t")),
        Do::Sort(0, Some("s")),
        Do::Stop(Some(0)),
        Do::Ready,
        Do::Reopened,
        Do::Fail(0),
    ]);
}

/// The same, the first a going back.
#[test]
fn found_sort_gone_back_to_and_asked_again_stop_fail() {
    Model::always(&[
        Do::Sort(0, Some("s")),
        Do::Land(0),
        Do::Sort(0, None),
        Do::Undo(0),
        Do::Sort(0, Some("t")),
        Do::Sort(0, Some("s")),
        Do::Stop(Some(0)),
        Do::Ready,
        Do::Reopened,
        Do::Fail(0),
    ]);
}

/// The same, the first the view's opening.
#[test]
fn found_openings_sort_asked_again_stop_fail() {
    Model::always(&[
        Do::Open(false, false, None, Some("s")),
        Do::Show(1),
        Do::Sort(1, Some("t")),
        Do::Sort(1, Some("s")),
        Do::Stop(Some(1)),
        Do::Ready,
        Do::Reopened,
        Do::Fail(1),
    ]);
}

/// A sort's Stop falls back to one refused before it: its rows land
/// unsorted, the copy stopped given up first.
#[test]
fn found_sort_stopped_over_one_refused() {
    Model::always(&[
        Do::Sort(0, Some("t")),
        Do::Land(0),
        Do::Swap(0, "A", "A"),
        Do::Sort(0, Some("s")),
        Do::FilterSort(0, "A", "t"),
        Do::Land(0),
        Do::Fail(0),
        Do::StopSort(0, false),
    ]);
}

/// A filter's Stop asks for the rest: rows DuckDB stopped on under another
/// step are built after it (`docs/DECISIONS.md`, "Scope", 2026-12-26).
#[test]
fn found_filter_stopped_leaves_the_rows_duckdb_stopped_on() {
    Model::always(&[
        Do::Filter(0, "A"),
        Do::Filter(0, "B"),
        Do::ClearSort(0, "A", "t"),
        Do::Stop(Some(0)),
        Do::StopFilter(0, "A", false),
    ]);
}

/// A view a task made, sorted, whose task fails as it is made again: a
/// correction starts it over, its table drawing no sort since DuckDB
/// stopped (`crate::table::lose`).
#[test]
fn found_sorted_view_unmade_after_a_stop_correct() {
    Model::always(&[
        Do::Open(true, true, None, Some("s")),
        Do::Made(1),
        Do::Show(1),
        Do::Land(1),
        Do::Stop(Some(0)),
        Do::Ready,
        Do::Reopened,
        Do::Unmade(1),
        Do::Correct,
    ]);
}

/// A step's Stop rewrites the steps after it, and what each falls back to:
/// the filter stopped doesn't come back with a sort refused later.
#[test]
fn found_filter_stopped_under_a_sort_that_fails() {
    Model::always(&[
        Do::Filter(0, "C"),
        Do::Reorder(0),
        Do::Sort(0, Some("s")),
        Do::Filter(0, "A"),
        Do::StopFilter(0, "C", false),
        Do::Land(0),
        Do::Fail(0),
    ]);
}

/// A counted step gone back to while its view is made again keeps its
/// reply where the view can't be.
#[test]
fn found_gone_back_to_as_its_view_cant_be_made_again() {
    Model::always(&[
        Do::Open(true, true, None, Some("s")),
        Do::Clear(1, "Z"),
        Do::Made(1),
        Do::Unsorted(1),
        Do::Show(1),
        Do::Stop(Some(1)),
        Do::Ready,
        Do::Reopened,
        Do::Back(1, 1),
        Do::Unmade(1),
    ]);
}

/// A grouping's table that ran out, made again by a press on its
/// duplicate: the grouping's own filter, asked before, is built over it
/// (seed 64088).
#[test]
fn found_shared_table_ran_out_try_again_on_its_duplicate() {
    Model::always(&[
        Do::Open(false, true, None, None),
        Do::Made(1),
        Do::Share(1),
        Do::Show(2),
        Do::Ended(None),
        Do::PutBack,
        Do::Filter(1, "Z"),
        Do::Ended(Some(2)),
        Do::PutBack,
        Do::TryAgain(2),
    ]);
}

/// A grouping whose table ran out, its sort said not counted: a correction
/// of how the file is read asks its rows again, so the sort counts again.
#[test]
fn found_database_ended_then_read_again_under_a_sort() {
    Model::always(&[
        Do::Open(false, true, Some("B"), None),
        Do::Sort(1, Some("t")),
        Do::Ended(Some(1)),
        Do::PutBack,
        Do::Correct,
    ]);
}

/// A file chosen after recovery ended closed, held for the engine through a
/// restart that stops too.
#[test]
fn found_held_file_kept_as_the_restart_it_waits_for_stops() {
    Model::always(&[
        Do::Stop(None),
        Do::Stop(Some(0)),
        Do::Replace,
        Do::Restart,
        Do::Stop(Some(1)),
    ]);
}

/// A refused Stop back to rows that lost their table, whose own sort's copy
/// was refused since: they land without the sort, and a step says so.
#[test]
fn found_refused_stop_back_to_rows_whose_sort_was_refused() {
    Model::always(&[
        Do::Sort(0, Some("t")),
        Do::Land(0),
        Do::Ended(None),
        Do::PutBack,
        Do::Sort(0, Some("s")),
        Do::Sort(0, Some("t")),
        Do::Fail(0),
        Do::StopSort(0, true),
    ]);
}

/// A table that ran out, asked for again by a step: its task is queued
/// once the view is shown, so a stretch with its answer isn't compared
/// (seed 165753834645918).
#[test]
fn found_task_queued_as_its_view_is_parked_isnt_compared() {
    assert!(!Model::parked(&[
        Do::Open(false, true, Some("A"), Some("s")),
        Do::Show(1),
        Do::Ended(Some(1)),
        Do::PutBack,
        Do::Away(1),
        Do::Clear(1, "Z"),
        Do::Made(1),
        Do::Return(1),
        Do::Fail(1),
    ]));
}

/// A filter's index built again after a correction, over a table a task
/// made again: a stop takes that table, a failure leaves it
/// (seed 165753834942644).
#[test]
fn found_rows_built_again_over_a_tasks_table_arent_compared() {
    let (compared, _) = Model::recovered(&[
        Do::Open(true, true, None, None),
        Do::Show(1),
        Do::Made(1),
        Do::Swap(1, "B", "B"),
        Do::Land(1),
        Do::Correct,
        Do::Reread,
        Do::Made(1),
        Do::Compared(Some(1)),
    ]);
    assert!(!compared);
}

#[test]
fn a_violation_is_caught_with_its_words() {
    let caught = quietly(|| {
        let mut model = Model::new();
        model.play(&[Do::Filter(0, "A")]);
        // The table takes rows the machine never gave it.
        model.views[0].table = rows_of(&["B"], None);
        model.apply(Do::Hide(0));
    });
    assert_eq!(
        caught.as_ref().map_err(|why| kind(why)),
        Err("view 0's table doesn't draw what's shown")
    );
}
