//! A view's rows as one state machine (`docs/DECISIONS.md`, "Scope",
//! 2026-12-03): which filters and sort the rows on screen have, which are
//! asked, the one build out for them, and the log's steps that wait for it.
//! Pure: no GPUI, no engine, no clock. Events come in ([`Machine::handle`]),
//! effects go out as data ([`Effect`]), and whoever holds the machine only
//! carries them out, in order.
//!
//! The same for a shown view and a parked one, but for what needs it shown:
//! a parked view's lines for the frame's notice are held and said when it's
//! shown, and it starts no build until then. What only changes what its
//! table holds is carried out at once: its rows land on its table as they
//! come in, so the tables they replace go then, not at its showing. Every event is defined in every
//! [`Stage`]; one that has nothing to do returns no effect.
//!
//! Five facts, and everything else read from them:
//!
//! - `shown`: the rows the view's table draws;
//! - `asked`: the rows the controller holds;
//! - `job`: the one build out, named by a [`JobId`] the machine gave it. An
//!   answer naming any other job changes nothing and drops what it made;
//! - `in_hand`: an index built for `asked`'s filters whose rows wait for
//!   their sort's copy;
//! - `pending`: the log's entries not answered yet, each with how it came
//!   ([`Came`]), kept for as long as its rows can still be counted.
//!
//! After every event one rule decides what's built ([`Machine::plan`]):
//! nothing where `asked` is `shown`; the filters' index where they differ
//! and none is in hand; the sort's copy once the rows are settled; else the
//! rows land. "Counting the rows…" and "Not counted" are read from the
//! facts and written to the log as they change ([`Said`]), never kept
//! beside them.
//!
//! # The rules, by event
//!
//! The decisions behind each are `docs/DECISIONS.md`, "Scope", 2026-12-01
//! to 2026-12-04; each case has its test in `rows/tests.rs`.
//!
//! - **A view opened with filters** has no rows until theirs are in
//!   (`unbuilt`, as a view of every group's rows before its index): its
//!   table draws none of its source's meanwhile, and the page draws
//!   placeholders ([`Machine::rows_to_come`]). A step that asks every row
//!   before then lands them, never "at rest" on rows not drawn.
//! - **A step** (a command, a click, a drag) makes `asked` its rows: pending
//!   as own if it changed them, as later if it didn't while a job is out,
//!   else answered at once. A header arrow's press is one, its entry
//!   where it was pressed (`docs/DECISIONS.md`, "Scope", 2026-12-22).
//!   So is the table's own clear of a sort it refused (`Unsorted`).
//! - **`undo`, the way back** make `asked` the entry's rows: a pending entry
//!   keeps how it came, any other comes back, unless its rows are on screen.
//! - **A job's index or copy is in:** an index is held in hand; a copy
//!   lands. Rest (`asked` is `shown` again, nothing landed) settles the
//!   pending as a land does: each entry whose filters are those shown is
//!   counted, every other "Not counted" for good, and none waits on.
//! - **A filter's build failed or was refused:** the waiting steps that asked
//!   its filters end, failed with the reason; a view it opened closes. A
//!   going back under them that asked the same filters is refused with
//!   them (its step below), never asked once more.
//! - **Rows whose sort can't be had come without it,** whenever the refusal
//!   comes: the rows land unsorted, their steps counted, and losing a sort
//!   an earlier step or the view's opening set adds "Couldn't keep the
//!   sort by *column*: *why*. The rows are unsorted" (filtered or not; the
//!   opening keeps its sort, for the way back to ask again). A step that
//!   itself set the sort fails, whole: the steps after it lose what it
//!   changed of the filters too (what it added goes, what it cleared comes
//!   back, unless one of them changed that filter again), keeping their own, and what the entry left current asks is
//!   asked again: a duplicate whose own sort is refused goes back to its
//!   opening's. Every other waiting step that set the same sort over the
//!   same rows fails with it, at once, wherever it is among them. One that
//!   asks those rows otherwise (a going back, the view's opening, a step
//!   that carried the sort) may have a step over it that can still be
//!   had: it is answered as its copy's refusal, in the same words, if a
//!   failure or a Stop falls back to it, with nothing built. So a copy refused is
//!   never built again until the visitor asks for rows (a step, `undo`,
//!   the way back, "Try again") or corrects how the file is read.
//! - **Stop of the build** ends every waiting step, stopped; nothing is built
//!   again. A view still counting its first rows closes.
//! - **Stop of the sort:** the step that set it is said stopped, those after
//!   keep theirs over the sort on screen. Where that step changed the
//!   filters too and a step after it waits that sets no sort, the whole
//!   build stops instead: the action goes back whole, and the steps after
//!   it never keep a filter it brought, nor lose one it cleared. A sort a
//!   waiting step cleared stays cleared: with every row asked and nothing
//!   to build, the rows land unsorted at once, over rows on screen that
//!   had a sort (`docs/DECISIONS.md`, "Scope", 2026-12-26). Where no waiting step set it, the
//!   workbench sends "Clear the sort" (or the sort on screen) as a step in
//!   its place ([`Machine::sort_step`]): every Stop that meets something
//!   leaves an answer in the log.
//! - **Stop of one filter:** the step that added it is said stopped, the
//!   entries after it lose it, and the rest are built again (no filter over
//!   rows that keep one: every row, through its sort's copy where sorted).
//!   The whole build stops instead where no pending step added it, its step
//!   opened the view or did more than add, or the rest are on screen
//!   (`Machine::filter_step` says which).
//! - **A Stop whose way back the controller would refuse** (each Stop's
//!   `refused`: the holder tries the Stop on a copy first, and the
//!   controller won't take the state of the entry it makes current): the
//!   whole build stops in its place, the refusal said, as a way back
//!   refused. The build's Stop, the sort's, and one filter's alike.
//! - **A state the controller refused as the log fell back to it**
//!   (`BackRefused`: a failure's, which nothing checks first, or a Stop's
//!   whose whole build falls back there too): it took the rows, and the
//!   refusal is said as a way back refused.
//! - **The rows a task makes are in** (`Made`): their count is the rows on
//!   screen's from then. Until then no step is answered, the first make
//!   or one again after a stop: a step that changes no rows waits, as a
//!   step during a build does, saying "Counting the rows…" (made again,
//!   the count it had); `Made` answers them with its count
//!   (`docs/DECISIONS.md`, "Scope", 2026-12-06).
//! - **A pivot's values are read** (`Spread`, before the first `Made`): what
//!   its opening was written with of the columns they make, its filters on
//!   them and its sort by one, is given to it now, and is asked as if the
//!   opening had asked it. Every entry of the view takes it alike
//!   ([`Rows::take_spread`]; the log's own, `crate::log::Log::spread`), so
//!   `undo` back to the opening keeps it. The rows it asks are built at
//!   `Made`; one that can't be had is answered as the opening's own: a
//!   filter's failure or its Stop closes the view, a sort's leaves the rows
//!   unsorted, said. Heard at any other time it changes nothing.
//! - **The task making them failed** (`Unmade`): the view has no rows, and
//!   never will. Its opening's reply is the task's, as `Made`'s is; a
//!   step taken meanwhile is said not counted ("this view's rows couldn't be made"),
//!   never a count. From then nothing is built:
//!   whatever a step asks is said not counted at once, and `undo` and the
//!   way back answer nothing, so every entry keeps its reply, the opening
//!   its task's error. A task answers once: whichever comes first is its
//!   answer, and the other changes nothing.
//! - **Parked, shown:** the same transitions; a parked view holds the
//!   notice's lines until it's shown and starts no build until then. Its
//!   rows land on its table as they come in.
//! - **Closed, replaced:** every job given up, every table its rows held
//!   dropped; a copy goes with its last reader (the engine's `Copies`).
//! - **The engine stopped** (`Lost`; from the file's recovery,
//!   `crate::recovery`): the view is `down`. Everything its table held of
//!   the old engine is forgotten with no `DROP` (`Forgotten`, the event's
//!   first effect): the job out, an index in hand, the rows' own tables.
//!   No effect after it names a job started before it, and such a job's
//!   late answer changes nothing and drops nothing. The rows on screen
//!   keep their filters, their sort, and their count, and have no table
//!   (`unbuilt`, as a view of every group's rows before its index). A view
//!   whose rows a task made is being made again (`making`); one whose task
//!   failed before has nothing to lose. The steps waiting wait on, their
//!   replies unchanged, unless the view's build was the one running
//!   (`blamed`, in the words it fails with): then it fails as it would
//!   have (the steps that asked it end, a view it opened closes,
//!   a task's view is `Unmade`), but nothing lands
//!   until `Restored`, and where a refused sort would bring the rows
//!   without it, the steps that asked the rows end in its place: the view
//!   is what it was, less the step that was running. Where the build
//!   running was of rows being built again after an earlier stop (their
//!   index, or their sort's copy with nothing else asked), they rest, as
//!   where it fails (below): what was running is not run again.
//! - **While `down`** nothing is built and nothing lands, so nothing
//!   counts: the page is never told the rows are being counted
//!   ([`Machine::counting`]) until the engine is back and their build is
//!   asked; rows forgotten say they aren't rebuilt
//!   ([`Machine::unbuilt_down`]). A step,
//!   `undo`, the way back, and "Try again" are refused whole by the
//!   holder first; here each is defined as nothing. So are `Made` and
//!   `Unmade` (the old engine's task was forgotten), `Lost` again, and
//!   `Restored` with no `Lost` before it. A task's answer names no job,
//!   so only the holder can tell an old engine's from the new one's: it
//!   forgets every task at the stop, and sends none of their answers,
//!   then or after `Restored`. A Stop ends what waits, as ever, and
//!   where nothing is asked beyond the rows that were on screen (no step
//!   waits but ones that changed none) it does nothing: they aren't being
//!   built yet. Parked, shown, and closed are
//!   as ever, and a close drops nothing.
//! - **The engine and the file are back** (`Restored`): the plan runs, by
//!   the rules it has. Every row of the file lands at once, parked or not
//!   (nothing is built for it); rows that need a table have their index,
//!   then their copy, then land, once the view is shown; a view being made
//!   again waits for its task's `Made`, which the holder queues when it is
//!   shown. It is made again whatever its rows are, since every index and
//!   copy of it reads the task's table, so a step meanwhile waits as one
//!   during a build does, `undo` to every row of it too: nothing lands
//!   until `Made`, which lands what's asked then (`docs/DECISIONS.md`,
//!   "Scope", 2026-12-06).
//! - **The file was read again with a correction** (`Reread`, between the
//!   `Lost` its read began with and `Restored`; `crate::recovery`'s
//!   Rereading): the rows are over the file's columns as they are read
//!   now. The filters the new types can't write (`dropped`, the
//!   controller's own answer) leave the rows on screen and the rows
//!   asked, their sort kept; the steps waiting wait on, counted or not as
//!   what lands settles them, and a step taken before they land waits for
//!   their count, which is the old read's until then (the read's own
//!   step, which the holder sends once the file is back). A view whose task had failed is made again
//!   (`making`, down until `Restored`): the new reading may write what the
//!   old couldn't, and a reading set back writes what it did: it starts
//!   over as a view just made, its current entry waiting for its rows as
//!   its opening did. Heard with
//!   no `Lost` before it by any other view, it changes nothing.
//! - **The views' database ended** (`Emptied`; `crate::recovery`'s
//!   PuttingBack): a `Lost` that blames nothing, on an engine that is up:
//!   the view is `down`, its tables forgotten and not named again, until
//!   `Restored`. Two things differ. Rows at rest (below) stay at rest: no
//!   end of it asks them again, so nothing loops. And the view whose table
//!   ran out as it was stored (`ran_out`) rests, saying so
//!   (`Rest::RanOut`), its filters and sort kept: its step had landed, so its reply
//!   stands. An index still in hand, waiting for its sort's copy, had
//!   counted its steps: they are answered with that count, and its rows are
//!   those that rest. A view whose task's own table ran out rests whatever
//!   is asked of it (`Rest::Unmade`), its rows still to be made
//!   ([`Machine::making`]): the holder queues the task again only once the
//!   visitor asks, and a step waiting meanwhile is said not counted. Made
//!   by a press on another view that reads it, it's this one's too, and the
//!   rest is over. Rows asked since the table that ran out landed are built
//!   at `Restored`, as after a stop; if they can't be had, or a Stop falls
//!   back from them, the ones that ran out rest. Heard while `down`, or by
//!   a view whose task had failed, it changes nothing.
//! - **A task's table with nowhere to be kept** (`Unstored`: the views'
//!   database couldn't be put back, so its admission refused it): the task
//!   hasn't failed, and DuckDB started again can make it. The view rests as
//!   where that table ran out (`Rest::Unmade`), until "Try again" or the next
//!   engine's `Restored`.
//! - **Rows that can't be built again** (the build of the rows that were
//!   on screen failed or was refused, or a Stop of the build met it):
//!   whatever waited is answered as that failure or Stop answers it, and
//!   the view rests (`Machine::rest`): its filters and sort kept, no rows,
//!   saying why, nothing asked again until the visitor does: "Try again"
//!   (`TryAgain`), a step, or a correction of how the file is read, which
//!   comes as a `Lost` (`docs/DECISIONS.md`, "Scope", 2026-12-26). A sort's Stop over them is the build's. Their
//!   sort's copy refused is the cell it always was: they land unsorted,
//!   and a step says so. While they're built again a step that changes no
//!   rows is answered at once with the count kept (where a task makes them
//!   again, it waits for `Made`, below it), and going back to them waits
//!   for nothing.
//! - **A failure that leaves the rows on screen still to come** (they
//!   lost their table with the engine: blamed as it stops, or failed while
//!   they're built again), asking nothing beyond them, with no step
//!   waiting over them but ones that changed none (a later step is over
//!   them by their filters; any other only by their rows, so a going back
//!   to their filters under another sort waits for other rows): what
//!   waited for other rows is answered then, as the rest an ordinary
//!   failure comes to answers it (a going back to their filters counted
//!   with them, one to others left as it was, any other step "Not
//!   counted"), and a Stop after it meets nothing (`docs/DECISIONS.md`,
//!   "Scope", 2026-12-06). A step over them that changed rows keeps the
//!   steps it was taken from waiting: its Stop or failure goes back
//!   through them.
//!
//! **Ending the pending** (a Stop, a failure): the steps waiting, back from
//! the current entry through the entries each was taken from while each is
//! pending. Own: said stopped or failed, the current entry going back past
//! it. Later: kept over the rows on screen, counted. Back: left as it was;
//! where one is among them and none is own, nothing went forward, so a
//! step is added: "Stopped going back: the rows stayed as they were", or
//! for a failure "Couldn't go back to *its words*: *why*. The rows stayed
//! as they were" (rewritten, not added again, if refused again). A step
//! saying something couldn't be had is taken from the entry before the one
//! refused (from nothing, for a view's opening), so `undo` from it always
//! moves back. Where only later steps wait (the going back they waited
//! behind left behind by the way back elsewhere, then the way back on one
//! of them), their build is that going back's: the step gone back to is
//! left as it was, as a going back is, its reply "Not counted: going back
//! to it stopped" (or "couldn't go back to it", with the failure's step),
//! and the steps under it are kept over the rows on screen.
//!
//! **The notice's lines:** a refusal's (a filter's, a sort's, a way back's)
//! stays until the visitor's next action on the view shown: each of their
//! events that meets something (a step, `undo` and the way back, a
//! Stop of what builds) clears it first, before any
//! refusal it says itself. What the machine hears of its jobs never clears
//! it, nor does the table's own clear of a sort it refused, so rows that
//! land after a refusal (its fallback's) leave it said. The frame has one
//! line: shown another view, the workbench drops one about the parked
//! view's rows (a refusal, the log keeping it, or "No row matches", no
//! longer true of what's on screen), and keeps one said on the view shown
//! in a closed one's place. "No row matches" describes the rows on screen: set and
//! cleared by their landing. A parked view's lines are held, and an action
//! on it (a Stop from the Engine tab) clears none: a held line was never
//! seen.
//!
//! **What never reaches it:** anything a source refuses before a build is
//! asked (filters that don't compile, a file still loading or that can't
//! be sorted) is checked by the workbench first and refuses the whole
//! action; so is `undo` or the way back to a state the controller won't
//! restore. A state it won't restore as the log falls back (a Stop's, a
//! failure's) reaches it: `refused` on each Stop, and `BackRefused`.
//!
//! **Filters are a set** (`crate::filter::Filters`; `docs/DECISIONS.md`,
//! "Scope", 2026-12-06): every comparison here is of the filters held,
//! never their order, since the rows they keep are the same. `asked` is
//! `shown`, the rows are settled, the index in hand fits, the job out is
//! the one wanted, a step asked the filters that failed: each is true of
//! the same filters in any order. So rows asked with the filters on screen
//! in another order (the way back to an entry that added them the other
//! way round) build nothing and say the count on screen. The order is only
//! what draws: at rest `shown` takes `asked`'s, so a step the machine adds
//! is written as the chips read.
//!
//! **A new way the rows change** (a kind of build, of refusal, of view) is
//! an event or an effect here, its rule written above and its case in
//! `rows/tests.rs` before the code, and the model test (`rows/model.rs`)
//! run over more seeds; never a field or a branch in the workbench.

use crate::filter::{Filter, Filters, SortView};

#[cfg(test)]
mod model;
#[cfg(test)]
mod tests;

/// A log entry's id (`crate::log::Entry::id`).
pub type EntryId = u32;

/// The machine's name for one wait of its view's for a table: an index, or
/// a sort's copy. Two views waiting on one copy have two. Drawn from the
/// holder's one counter ([`Ids::job`]), so no two machines ever give the
/// same id, whichever view or file each is for: an answer brought to the
/// wrong machine is a stale one, and only drops what its job made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JobId(pub u64);

/// The ids a machine takes as it handles an event, the holder's to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ids {
    /// The id the log gives its next entry, set before each event: a step
    /// the machine adds takes it (and the ids after it), so its effects
    /// name their own entries.
    pub entry: EntryId,
    /// The next job's id: one counter for every machine the holder has,
    /// across views and files, never set back.
    pub job: u64,
}

/// A view's rows: the filters that keep them and the order they're read in.
/// Equal with the same filters in any order ([`Filters`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rows {
    pub filters: Filters,
    pub sort: Option<SortView>,
}

impl Rows {
    /// The rows a view state asks.
    pub fn of(state: &crate::view::ViewState) -> Self {
        Self {
            filters: state.filters.clone(),
            sort: state.sort.clone(),
        }
    }

    /// Takes what a pivot was written with of its spread columns, once
    /// they're read ([`Event::Spread`]): `filters` after its own, and
    /// `sort`, if there is one, in place of its own. The one rule for the
    /// rows asked and for every entry of the view, so they agree.
    pub fn take_spread(&mut self, filters: &Filters, sort: Option<&SortView>) {
        for filter in filters {
            self.filters.push(filter.clone());
        }
        if let Some(sort) = sort {
            self.sort = Some(sort.clone());
        }
    }
}

/// How a pending entry came to wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    /// Its step changed the rows.
    Own,
    /// A step taken meanwhile that didn't.
    Later,
    /// `undo` or the way back made it current, and it wasn't pending.
    Back,
    /// It opened its view.
    Opened,
}

/// Where a view's rows are, read from the facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// `shown` is `asked`.
    AtRest,
    /// The asked filters' index builds.
    Index,
    /// The rows are settled (their index in hand, or every row) and their
    /// sort's copy builds, or they're about to land.
    RowsCopy,
    /// The filters are the ones on screen and a sort's copy builds.
    SortCopy,
}

/// The rows a sort's copy is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// Those the table draws.
    OnScreen,
    /// Rows that replace them once the copy is in.
    ToCome,
}

/// What a pending entry's reply reads.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// Its rows' count; none for every row of the source.
    Rows(Option<u64>),
    /// "Counting the rows…".
    Counting,
    /// "Not counted: a later step changed the filters first."
    NotCounted,
    /// "Not counted: its view closed first."
    Closed,
    /// "Not counted: going back to it stopped." A later step the way back
    /// went to, left as it was when that going back's build stopped.
    GoingBackStopped,
    /// "Not counted: couldn't go back to it." The same, the build failed
    /// or refused.
    GoingBackFailed,
    /// "Not counted: this view's rows couldn't be made." A step on a view
    /// whose task failed: nothing was counted, so no number is said.
    Unmade,
}

/// How an entry ended without its rows.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// "Stopped before it was built".
    Stopped,
    /// A refusal, in these words.
    Failed(String),
    /// Its sort's copy was refused before, in these words, and another
    /// step's failure or Stop fell back to it: said of the sort, whatever
    /// the job that ended now was building.
    Unsorted(String),
}

/// Where the rows the table takes come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowsFrom {
    /// Those it draws already: only the sort changes.
    OnScreen,
    /// The index this job built.
    Index(JobId),
    /// Every row of the source.
    EveryRow,
}

/// The entry a step the machine adds is taken from: where `undo` goes
/// from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// The current entry, as any step.
    Current,
    /// The entry this one was taken from: a step saying something couldn't
    /// be had skips the entry that couldn't, so `undo` always moves back.
    Before(EntryId),
}

/// A step the machine adds to the log.
#[derive(Debug, Clone, PartialEq)]
pub enum Added {
    /// A Stop of a build `undo` or the way back asked: "Stopped going
    /// back: the rows stayed as they were".
    StoppedBack,
    /// A going back refused: "Couldn't go back to *its words*: *why*. The
    /// rows stayed as they were".
    CouldntGoBack { to: EntryId, why: String },
    /// Rows that came without the sort an earlier step set: "Couldn't keep
    /// the sort by *column*: *why*. The rows are unsorted".
    CouldntKeepSort { sort: SortView, why: String },
}

/// A line for the frame's notice.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// "Couldn't filter: *why*."
    CouldntFilter(String),
    /// "Couldn't sort: *why*."
    CouldntSort(String),
    /// A way back the controller refused during a Stop.
    Back(String),
    /// "No row matches the filters: undo, or clear one."
    NoRows,
    /// Rows landed: a "no row matches" line goes. A refusal's stays.
    Landed,
    /// The visitor acted on the view shown: a refusal's line (a filter's,
    /// a sort's, a way back's) goes. The event's first effect, before any
    /// refusal it says; never sent for a parked view, whose held lines
    /// wait to be seen.
    Cleared,
}

impl Notice {
    /// Whether it says something couldn't be had: a filter, a sort, a way
    /// back. The rest clear a line, or say what's on screen.
    pub fn refuses(&self) -> bool {
        match self {
            Self::CouldntFilter(_) | Self::CouldntSort(_) | Self::Back(_) => true,
            Self::NoRows | Self::Landed | Self::Cleared => false,
        }
    }
}

/// Rows a view asked and lost with no step of the visitor's saying so
/// ([`lost`]): what is kept of the view on the device keeps them
/// (`docs/DECISIONS.md`, "Scope", 2026-12-26).
#[derive(Debug, Clone, PartialEq)]
pub enum Lost {
    /// The sort an earlier step or the view's opening set.
    Sort(SortView),
    /// The rows of the entry gone back to, by its id where a refusal names
    /// it (a Stop names none): one gone back to by itself (a kept version
    /// taken) lost them; one the visitor went back to is left as it was.
    Back(Option<EntryId>),
}

/// What `effects`, one event's, say the view's rows lost.
pub fn lost(effects: &[Effect]) -> Option<Lost> {
    effects.iter().find_map(|effect| match effect {
        Effect::StepAdded { step, .. } => Some(match step {
            Added::CouldntKeepSort { sort, .. } => Lost::Sort(sort.clone()),
            Added::CouldntGoBack { to, .. } => Lost::Back(Some(*to)),
            Added::StoppedBack => Lost::Back(None),
        }),
        _ => None,
    })
}

/// What happened to a view's rows.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The view opened with `rows`, `entry` its first.
    Opened { entry: EntryId, rows: Rows },
    /// A step (a command, a click, a header arrow's press, a drag): its
    /// entry, the rows after it.
    Step { entry: EntryId, rows: Rows },
    /// The table cleared a sort it refused: a step as any, but not the
    /// visitor's, so it clears no refusal's line.
    Unsorted { entry: EntryId, rows: Rows },
    /// `undo` or the way back made `entry` current, its state `rows`.
    Back { entry: EntryId, rows: Rows },
    /// A job's index is built, keeping `count` rows.
    IndexIn { job: JobId, count: u64 },
    /// A job's copy is built.
    CopyIn { job: JobId },
    /// A job failed, or was refused as it was asked or at its admission.
    Failed { job: JobId, why: String },
    /// Stop of the filter's build (its task, its chip's ×). `refused`, on
    /// every Stop: the controller would refuse the state of the entry the
    /// Stop makes current, in these words (the holder tries the Stop on a
    /// copy first); the whole build stops in its place, the refusal said.
    StopBuild { refused: Option<String> },
    /// Stop of the sort (its task, its chip's ×).
    StopSort { refused: Option<String> },
    /// Stop of one filter (its row's ×).
    StopFilter {
        filter: Filter,
        refused: Option<String>,
    },
    /// The rows a task makes for the view are in (a grouping's table, every
    /// group's rows' index), `count` of them (none: every row of its
    /// source): it may build from now on.
    Made { count: Option<u64> },
    /// A pivot's values are read, its rows not made yet: the filters and
    /// the sort its opening was written with that name their columns.
    Spread {
        filters: Filters,
        sort: Option<SortView>,
    },
    /// The task making the view's rows failed or was refused: it has
    /// none, and never will. Its opening's reply is the task's, as
    /// `Made`'s is.
    Unmade,
    /// The task making the view's rows was refused, in these words, since
    /// nothing can be kept until DuckDB is started again.
    Unstored { why: String },
    /// The controller refused the state of the entry the log fell back to
    /// (an [`Effect::Controller`]'s `back_to`), in these words: it took the
    /// rows, the rest of its state stayed.
    BackRefused { why: String },
    /// Another view is shown in its place.
    Parked,
    /// It is shown again.
    Shown,
    /// The view closes.
    Closed,
    /// The file is replaced or closed: the log goes with it.
    Replaced,
    /// The engine stopped: every table is gone. `blamed`: this view's
    /// build (its job, or the task making its rows) was the one running,
    /// and fails in these words.
    Lost { blamed: Option<String> },
    /// The file was read again with a correction, its columns' types as
    /// they are now: `dropped` are the filters they can't write.
    Reread { dropped: Vec<Filter> },
    /// The views' database ended, the engine up: every table is gone.
    /// `ran_out`: this view's was the one being stored, in the words it
    /// rests with.
    Emptied { ran_out: Option<String> },
    /// The engine and the file are back.
    Restored,
    /// "Try again", on rows that couldn't be built again.
    TryAgain,
}

/// Why rows that were on screen have none, until the visitor asks again.
#[derive(Debug, Clone, PartialEq)]
pub enum Rest {
    /// Their build failed or was refused, in these words.
    Failed(String),
    /// It was stopped.
    Stopped,
    /// They were built, and DuckDB had no memory left to store their table,
    /// in these words.
    RanOut(String),
    /// The same of the table a task makes for the view, which every row of
    /// it is read from, or it had nowhere to be kept: none is to be had
    /// until it's made.
    Unmade(String),
}

/// What the holder carries out, in order. A closed list.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Start `filters`' index as `job`.
    StartIndex {
        job: JobId,
        filters: Filters,
    },
    /// Start (or join) the copy sorted by `sort` as `job`: of the rows on
    /// screen, or of rows to come, those `index` built (none: every row).
    StartCopy {
        job: JobId,
        sort: SortView,
        over: Over,
        index: Option<JobId>,
    },
    /// `job`'s wait is over: canceled if it runs, and whatever it makes
    /// isn't wanted (a copy another view reads stays that view's).
    GiveUp {
        job: JobId,
    },
    /// The table takes `rows` in one update: its rows from `from`, read
    /// through `copy` where they're sorted by one.
    TableTakes {
        rows: Rows,
        from: RowsFrom,
        copy: Option<JobId>,
    },
    /// What `job` made is dropped, unless a view holds it.
    DropTable {
        job: JobId,
    },
    /// `entry`'s reply reads `said`.
    Says {
        entry: EntryId,
        said: Said,
    },
    /// `entry` ended without its rows: no way back, and the log's current
    /// entry goes back past it.
    Ended {
        entry: EntryId,
        how: End,
    },
    /// `entry` keeps its step over `rows`.
    Rebased {
        entry: EntryId,
        rows: Rows,
    },
    /// A step is added as entry `id`, its state `rows` and its reply
    /// their `count`, current from now on. `again`: entry `id` is there
    /// already (the same going back, refused again): rewritten and made
    /// current, none added.
    StepAdded {
        id: EntryId,
        again: bool,
        from: From,
        step: Added,
        rows: Rows,
        count: Option<u64>,
    },
    /// The controller's filters and sort are `rows`. `back_to`: the log's
    /// current entry fell back to this one, whose whole state the
    /// controller takes, with these rows.
    Controller {
        rows: Rows,
        back_to: Option<EntryId>,
    },
    /// The view closes: its first rows were stopped or couldn't be had.
    ViewClosed,
    Notice(Notice),
    /// The engine is gone: everything the view's table held of it (its
    /// index, its copy, a job's handle, a stored table) is forgotten with
    /// no `DROP`, and the table draws no rows until the next
    /// [`Effect::TableTakes`].
    Forgotten,
}

/// A pending entry, as a reader sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting<'a> {
    pub entry: EntryId,
    pub came: Came,
    pub rows: &'a Rows,
}

/// The step one filter's Stop would take out ([`Machine::filter_step`]).
#[derive(Debug, Clone, PartialEq)]
struct FilterStep {
    /// The step that added the filter.
    entry: EntryId,
}

#[derive(Debug, Clone, PartialEq)]
struct Pending {
    id: EntryId,
    rows: Rows,
    came: Came,
    /// The entry it was taken from, and that entry's rows then.
    from: Option<EntryId>,
    before: Rows,
    /// What its step changed: the filters it added, whether it removed
    /// one, whether it changed the sort.
    added: Filters,
    removes: bool,
    sorts: bool,
    /// What its reply reads, as last written.
    said: Option<Said>,
    /// Its reply is a task's (a view whose rows a task makes): none is
    /// written for it here.
    quiet: bool,
}

impl Pending {
    /// What its step changed, read again from the rows before it and its
    /// own.
    fn reads_change(&mut self) {
        let (before, rows) = (&self.before, &self.rows);
        self.added = rows
            .filters
            .iter()
            .filter(|filter| !before.filters.contains(filter))
            .cloned()
            .collect();
        self.removes = before
            .filters
            .iter()
            .any(|filter| !rows.filters.contains(filter));
        self.sorts = rows.sort != before.sort;
    }

    /// The filters its step cleared.
    fn cleared(&self) -> Filters {
        self.before
            .filters
            .iter()
            .filter(|filter| !self.rows.filters.contains(filter))
            .cloned()
            .collect()
    }

    /// `filters`, a later step's, without what this step changed of them
    /// that no step since has changed itself (`added` and `cleared`): the
    /// filters before it that are still there or that it cleared, in their
    /// order, then those added since.
    fn without(&self, filters: &Filters, added: &Filters, cleared: &Filters) -> Filters {
        let before = &self.before.filters;
        before
            .iter()
            .filter(|kept| filters.contains(kept) || cleared.contains(kept))
            .chain(
                filters
                    .iter()
                    .filter(|since| !before.contains(since) && !added.contains(since)),
            )
            .cloned()
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Build {
    Index,
    Copy { sort: SortView, over: Over },
}

#[derive(Debug, Clone, PartialEq)]
struct Job {
    id: JobId,
    filters: Filters,
    build: Build,
}

#[derive(Debug, Clone, PartialEq)]
struct InHand {
    job: JobId,
    filters: Filters,
    count: u64,
}

/// The step that said a going back was refused, while it can be rewritten.
#[derive(Debug, Clone, PartialEq)]
struct Refusal {
    step: EntryId,
    to: EntryId,
    /// The same going back was asked again from it.
    retrying: bool,
}

/// One view's rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Machine {
    shown: Rows,
    /// `shown`'s rows; none for every row of the source.
    count: Option<u64>,
    /// No rows are chosen yet: a view of every group's rows before its
    /// index, which it needs whatever is asked, or a view opened with
    /// filters before theirs.
    unbuilt: bool,
    asked: Rows,
    job: Option<Job>,
    in_hand: Option<InHand>,
    pending: Vec<Pending>,
    /// The log's current entry for this view, and its rows: `asked`,
    /// once an event is heard.
    current: Option<EntryId>,
    logged: Rows,
    refusal: Option<Refusal>,
    /// Every row is an index too (every group's rows keep a condition).
    conditioned: bool,
    /// A task still makes its rows: it starts no build.
    making: bool,
    /// The task that made its rows failed: it has none, and builds
    /// nothing.
    unmade: bool,
    /// Not shown: it starts no build, and its notice's lines wait in
    /// `held`.
    parked: bool,
    held: Vec<Effect>,
    closed: bool,
    /// The holder's next job id and next entry id, for this event
    /// ([`Ids`]).
    jobs: u64,
    next_entry: EntryId,
    /// The current entry fell back in this event.
    fell: bool,
    /// A task makes its rows (a grouping, `duplicates`, every group's
    /// rows): after the engine stops they're made again.
    task_made: bool,
    /// Its task's rows were in once (`Made`): made again, they keep the
    /// count they had.
    made: bool,
    /// The engine is gone or not yet back: nothing is built, nothing
    /// lands.
    down: bool,
    /// The rows on screen lost their table with the engine and haven't
    /// landed since: `unbuilt`, but chosen.
    forgot: bool,
    /// The file was read again since the rows on screen were counted:
    /// their count is the old read's until they land.
    recount: bool,
    /// They couldn't be built again: nothing is asked until the visitor
    /// does.
    rest: Option<Rest>,
    /// The rows whose sort's copy was refused since the visitor last
    /// asked, and why: never built again by a failure's or a Stop's
    /// fallback.
    sorts_refused: Vec<(Rows, String)>,
    /// Jobs with an id under this were the old engine's.
    old: u64,
}

impl Machine {
    /// The file's first view, shown, at rest on every row: `entry` is the
    /// file's opening.
    pub fn file(entry: EntryId) -> Self {
        Self {
            current: Some(entry),
            ..Self::blank()
        }
    }

    /// A view just made, not shown yet, its table on every row of its
    /// source: [`Event::Opened`] gives it its rows. `conditioned`: every
    /// group's rows, an index whatever is asked. `making`: a task makes its
    /// rows, until [`Event::Made`].
    pub fn view(conditioned: bool, making: bool) -> Self {
        Self {
            unbuilt: conditioned,
            conditioned,
            making,
            task_made: making,
            parked: true,
            ..Self::blank()
        }
    }

    fn blank() -> Self {
        Self {
            shown: Rows::default(),
            count: None,
            unbuilt: false,
            asked: Rows::default(),
            job: None,
            in_hand: None,
            pending: Vec::new(),
            current: None,
            logged: Rows::default(),
            refusal: None,
            conditioned: false,
            making: false,
            unmade: false,
            parked: false,
            held: Vec::new(),
            closed: false,
            jobs: 0,
            next_entry: 0,
            fell: false,
            task_made: false,
            made: false,
            down: false,
            forgot: false,
            recount: false,
            rest: None,
            sorts_refused: Vec::new(),
            old: 0,
        }
    }

    /// The engine is gone or not yet back for this view: it takes no step.
    pub fn down(&self) -> bool {
        self.down
    }

    /// The rows that were on screen have no table since the engine
    /// stopped: the view isn't rebuilt yet.
    pub fn forgot(&self) -> bool {
        self.forgot
    }

    /// Why the rows couldn't be built again, while nothing is asked
    /// beyond them. Kept while a failure's fallback asks other rows (a
    /// going back under the step that failed with them): if those can't
    /// be had either, these aren't asked again.
    pub fn rest(&self) -> Option<&Rest> {
        self.rest
            .as_ref()
            .filter(|rest| self.over_again() || (self.making && matches!(rest, Rest::Unmade(_))))
    }

    /// A task makes the view's rows, or makes them again since the engine
    /// stopped: the holder queues it once the view is shown.
    pub fn making(&self) -> bool {
        self.making
    }

    /// The task that made its rows failed: it has none.
    pub fn is_unmade(&self) -> bool {
        self.unmade
    }

    /// The view's rows are still to come: a build is out for them, or
    /// will be once it's shown, or a task makes them. Never while they
    /// rest ([`Machine::rest`]) or its task made none. The file's recovery
    /// is over once the shown view's don't
    /// (`crate::recovery::Event::Settled`).
    pub fn waits(&self) -> bool {
        !self.closed
            && !self.unmade
            && self.rest().is_none()
            && (self.making || self.stage() != Stage::AtRest)
    }

    /// The rows on screen are ones the view chose, with a table or not.
    fn chosen(&self) -> bool {
        !self.unbuilt || self.forgot
    }

    /// Nothing is asked beyond the rows that were on screen, which have
    /// no table since the engine stopped: a step waiting is a later one
    /// over them.
    fn over_again(&self) -> bool {
        self.forgot && self.asked == self.shown
    }

    /// No step waits but later ones, which changed no rows.
    fn only_later_wait(&self) -> bool {
        self.waiting()
            .into_iter()
            .all(|index| self.pending[index].came == Came::Later)
    }

    /// The rows that were on screen are what's being built. Every row of
    /// the file needs no build: a Stop over those stops only what a step
    /// asked, and they land.
    fn rebuilding(&self) -> bool {
        let every_row =
            self.shown.filters.is_empty() && self.shown.sort.is_none() && !self.conditioned;
        self.forgot && !self.down && self.asked.filters == self.shown.filters && !every_row
    }

    /// The rows the table draws.
    pub fn shown(&self) -> &Rows {
        &self.shown
    }

    /// Whether the rows the table draws are read through a table in the
    /// views' database (a filter's index, a sort's copy, what a task made),
    /// or were before it went: never what's asked beyond them.
    pub fn shows_stored(&self) -> bool {
        self.making || self.task_made || !self.shown.filters.is_empty() || self.shown.sort.is_some()
    }

    /// The rows asked: the controller's, after every event.
    pub fn asked(&self) -> &Rows {
        &self.asked
    }

    /// The job out.
    pub fn job(&self) -> Option<JobId> {
        self.job.as_ref().map(|job| job.id)
    }

    /// The job whose index is in hand.
    pub fn in_hand(&self) -> Option<JobId> {
        self.in_hand.as_ref().map(|held| held.job)
    }

    /// The log's current entry for this view.
    pub fn current(&self) -> Option<EntryId> {
        self.current
    }

    /// The entries not answered yet, oldest first.
    pub fn pending(&self) -> impl Iterator<Item = Waiting<'_>> {
        self.pending.iter().map(|entry| Waiting {
            entry: entry.id,
            came: entry.came,
            rows: &entry.rows,
        })
    }

    /// Whether the rows asked wait on `entry`: it's the current one, or
    /// one it was taken from, not answered yet.
    pub fn waits_on(&self, entry: EntryId) -> bool {
        self.waiting()
            .into_iter()
            .any(|index| self.pending[index].id == entry)
    }

    /// The notice's lines waiting for the view to be shown.
    pub fn held(&self) -> &[Effect] {
        &self.held
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The filters are the ones on screen.
    fn settled(&self) -> bool {
        self.asked.filters == self.shown.filters && !self.unbuilt
    }

    /// Every row of the source is asked, with nothing to build for it.
    fn every_row(&self) -> bool {
        self.asked.filters.is_empty() && !self.conditioned
    }

    /// The index in hand is the asked filters'.
    fn in_hand_fits(&self) -> bool {
        self.in_hand
            .as_ref()
            .is_some_and(|held| held.filters == self.asked.filters)
    }

    /// Where the rows are. Read from what's asked, not from the job: a
    /// parked view that hasn't started its build is where a shown one that
    /// has would be, so every event does the same to both.
    pub fn stage(&self) -> Stage {
        if self.asked == self.shown && !self.unbuilt {
            Stage::AtRest
        } else if self.settled() {
            Stage::SortCopy
        } else if self.every_row() || self.in_hand_fits() {
            Stage::RowsCopy
        } else {
            Stage::Index
        }
    }

    /// What the page is told the rows are building: [`Machine::stage`],
    /// but nothing while they rest ([`Machine::rest`]), though the rows
    /// asked (those that were on screen) have no table.
    pub fn building_stage(&self) -> Stage {
        if self.rest().is_some() {
            Stage::AtRest
        } else {
            self.stage()
        }
    }

    /// Whether the page says the rows are being counted: an index is
    /// building, or rows forgotten when the engine stopped have no table
    /// to count until they're built again. Never while they rest, and
    /// never while the engine is down: nothing is sent to DuckDB then.
    pub fn counting(&self) -> bool {
        !self.down
            && (self.building_stage() == Stage::Index
                || (self.forgot && self.rest().is_none() && self.counted().is_none()))
    }

    /// Whether the rows on screen have no table and none is being built:
    /// forgotten when the engine stopped, which isn't back for this view.
    /// The page says they aren't rebuilt, never a count or a counting.
    pub fn unbuilt_down(&self) -> bool {
        self.down && self.forgot
    }

    /// Whether the view has drawn no rows yet, its first being built: the
    /// page draws placeholders in their place. Never while a task makes
    /// them (its own haze says so), nor of rows lost with the engine (the
    /// recovery's).
    pub fn rows_to_come(&self) -> bool {
        self.unbuilt && !self.forgot && !self.making && !self.down && !self.closed
    }

    /// What a step answered with the rows on screen says: their count, or
    /// on a view whose task made none, that nothing was counted.
    fn on_screen(&self) -> Said {
        if self.unmade {
            Said::Unmade
        } else {
            Said::Rows(self.count)
        }
    }

    /// Whether the rows on screen are those the filters asked, so their
    /// table's count is the view's, whatever their sort waits for.
    pub fn count_known(&self) -> bool {
        matches!(self.stage(), Stage::AtRest | Stage::SortCopy)
    }

    /// Whether the sort asked waits for its copy: the sort's chip waits.
    /// Rows asked under the sort they have wait on their filter's chip.
    pub fn sort_waits(&self) -> bool {
        matches!(self.stage(), Stage::RowsCopy | Stage::SortCopy)
            && self.asked.sort.is_some()
            && self.asked.sort != self.shown.sort
    }

    /// The asked filters' rows, known before they're on screen: their
    /// index is in hand, or they're every row (none), and their sort's
    /// copy builds.
    pub fn counted(&self) -> Option<Option<u64>> {
        (self.stage() == Stage::RowsCopy).then(|| self.in_hand.as_ref().map(|held| held.count))
    }

    /// The step one filter's Stop would take out alone, if it can be: a
    /// waiting step that added `filter` and did nothing else, where the
    /// filters left aren't the rows on screen. None: the whole build stops
    /// instead ([`Event::StopBuild`]), or nothing waits for `filter`.
    fn filter_step(&self, filter: &Filter) -> Option<FilterStep> {
        if !self.filter_waits(filter) {
            return None;
        }
        // Back from the current entry while each has the filter: the last
        // is the step that brought it.
        let adder = self
            .waiting()
            .into_iter()
            .map(|index| &self.pending[index])
            .take_while(|entry| entry.rows.filters.contains(filter))
            .last()?;
        let alone = adder.came == Came::Own
            && adder.added.contains(filter)
            && !adder.removes
            && !adder.sorts;
        let rest: Filters = self
            .asked
            .filters
            .iter()
            .filter(|kept| !adder.added.contains(kept))
            .cloned()
            .collect();
        let on_screen = self.chosen() && rest == self.shown.filters;
        (alone && !on_screen).then_some(FilterStep { entry: adder.id })
    }

    /// The step a sort's Stop is, where it would end none: no waiting
    /// step set the sort being built (it is the one on screen under rows
    /// to come, or `undo`, the way back, or the view's opening asked it
    /// and a step since set none). The Stop is then the visitor's own
    /// step, as the sort chip's × at rest is: "Clear the sort", or the
    /// sort this names where the rows on screen keep another. The holder
    /// asks before it sends [`Event::StopSort`], and sends that step in
    /// its place, so every Stop leaves an answer in the log. None: the
    /// Stop says a step stopped or adds one itself, and is sent as it is.
    pub fn sort_step(&self) -> Option<Option<SortView>> {
        if self.closed
            || (self.forgot && self.asked == self.shown)
            || self.asked.sort.is_none()
            || !matches!(self.stage(), Stage::RowsCopy | Stage::SortCopy)
        {
            return None;
        }
        // Tried on a copy: what the Stop would say, and ask.
        let mut tried = self.clone();
        let mut said = Vec::new();
        tried.stop_sort(&mut said);
        let answered = said.iter().any(|effect| {
            matches!(
                effect,
                Effect::Ended { .. } | Effect::StepAdded { .. } | Effect::ViewClosed
            )
        });
        (!answered).then_some(tried.asked.sort)
    }

    /// `filter` is asked and not on screen while its rows are built.
    fn filter_waits(&self, filter: &Filter) -> bool {
        matches!(self.stage(), Stage::Index | Stage::RowsCopy)
            && self.asked.filters.contains(filter)
            && (!self.chosen() || !self.shown.filters.contains(filter))
    }

    /// `event` happened. `ids` are the holder's: the id the log gives its
    /// next entry, and the next job's ([`Ids`]); each one taken is counted
    /// off. What to carry out, in order.
    pub fn handle(&mut self, event: Event, ids: &mut Ids) -> Vec<Effect> {
        self.next_entry = ids.entry;
        self.jobs = ids.job;
        let out = self.heard(event);
        ids.entry = self.next_entry;
        ids.job = self.jobs;
        out
    }

    fn heard(&mut self, event: Event) -> Vec<Effect> {
        let mut out = Vec::new();
        self.fell = false;
        if let Event::Lost { .. } | Event::Emptied { .. } = event {
            self.old = self.jobs;
        }
        // A late answer of the old engine's: nothing, and nothing dropped.
        if let Event::IndexIn { job, .. } | Event::CopyIn { job } | Event::Failed { job, .. } =
            &event
            && job.0 < self.old
        {
            return out;
        }
        if self.down
            && matches!(
                event,
                Event::Step { .. }
                    | Event::Unsorted { .. }
                    | Event::Back { .. }
                    | Event::Made { .. }
                    | Event::Unmade
                    | Event::Unstored { .. }
                    | Event::TryAgain
                    | Event::Lost { .. }
                    | Event::Emptied { .. }
            )
        {
            return out;
        }
        // A Stop while the engine is down ends what waits. Where nothing
        // is asked beyond the rows that were on screen, nothing waits:
        // they aren't being built yet.
        if self.down
            && self.forgot
            && self.asked == self.shown
            && self.only_later_wait()
            && matches!(
                event,
                Event::StopBuild { .. } | Event::StopSort { .. } | Event::StopFilter { .. }
            )
        {
            return out;
        }
        if self.closed {
            // Only a late answer is left to hear: what it made goes.
            if let Event::IndexIn { job, .. } | Event::CopyIn { job } = event {
                out.push(Effect::DropTable { job });
            }
            return out;
        }
        // The visitor's own events, where they meet something: a refusal's
        // line already seen goes.
        let acted = match &event {
            Event::Step { .. } | Event::Back { .. } => true,
            Event::StopBuild { .. } => matches!(self.stage(), Stage::Index | Stage::RowsCopy),
            Event::StopSort { .. } => matches!(self.stage(), Stage::RowsCopy | Stage::SortCopy),
            Event::StopFilter { filter, .. } => self.filter_waits(filter),
            Event::TryAgain => self.rest().is_some(),
            _ => false,
        };
        if acted && !self.parked {
            out.push(Effect::Notice(Notice::Cleared));
        }
        match event {
            Event::Opened { entry, rows } => self.opened(entry, rows, &mut out),
            Event::Step { entry, rows } | Event::Unsorted { entry, rows } => {
                self.step(entry, rows, &mut out);
            }
            Event::Back { entry, rows } => self.back(entry, rows, &mut out),
            Event::IndexIn { job, count } => self.index_in(job, count, &mut out),
            Event::CopyIn { job } => self.copy_in(job, &mut out),
            Event::Failed { job, why } => self.failed(job, why, &mut out),
            Event::StopBuild { refused } => {
                if matches!(self.stage(), Stage::Index | Stage::RowsCopy) {
                    if self.rebuilding() {
                        self.rest = Some(Rest::Stopped);
                    }
                    self.stop_whole(refused, &mut out);
                }
            }
            Event::StopSort { refused } => {
                if matches!(self.stage(), Stage::RowsCopy | Stage::SortCopy) {
                    // Over rows to be built again, it is the build's: they
                    // rest once DuckDB is back, and while it is down the
                    // steps waiting end.
                    let rebuilt = self.over_again() && self.asked.sort.is_some();
                    if rebuilt && self.rebuilding() {
                        self.rest = Some(Rest::Stopped);
                    }
                    match refused {
                        Some(why) => self.stop_whole(Some(why), &mut out),
                        None if rebuilt => self.stop_whole(None, &mut out),
                        None => self.stop_sort(&mut out),
                    }
                }
            }
            Event::StopFilter { filter, refused } => match refused {
                Some(why) if self.filter_waits(&filter) => self.stop_whole(Some(why), &mut out),
                _ => self.stop_filter(&filter, &mut out),
            },
            Event::Made { count } => {
                // The rows on screen are the task's: their count with them.
                // Made again under rows that had a table of their own: those
                // are still to build, their count kept.
                if std::mem::take(&mut self.making) {
                    self.made = true;
                    // What it rested for is made, if by a press on another
                    // view that reads it.
                    if matches!(self.rest, Some(Rest::Unmade(_))) {
                        self.rest = None;
                    }
                    if !self.forgot {
                        self.count = count;
                    }
                }
                self.unbuilt = self.forgot;
                self.plan(&mut out);
            }
            Event::Spread { filters, sort } => {
                if self.making && !self.made && !self.down {
                    self.spread(&filters, sort.as_ref(), &mut out);
                }
            }
            Event::Unmade => {
                if std::mem::take(&mut self.making) {
                    self.unmade(&mut out);
                }
            }
            // Its steps are said not counted, as over a table that ran out.
            Event::Unstored { why } => {
                if self.making {
                    self.rest = Some(Rest::Unmade(why));
                }
            }
            Event::BackRefused { why } => self.notice(Notice::Back(why), &mut out),
            Event::Parked => self.parked = true,
            Event::Shown => {
                self.parked = false;
                out.append(&mut self.held);
                self.plan(&mut out);
            }
            Event::Closed => self.close(&mut out),
            Event::Replaced => {
                self.pending.clear();
                self.close(&mut out);
            }
            Event::Lost { blamed } => self.lost(blamed, &mut out),
            Event::Emptied { ran_out } => self.emptied(ran_out, &mut out),
            Event::Reread { dropped } => self.reread(&dropped, &mut out),
            Event::Restored => {
                if std::mem::take(&mut self.down) {
                    self.plan(&mut out);
                }
            }
            Event::TryAgain => {
                if self.rest().is_some() {
                    self.rest = None;
                    self.sorts_refused.clear();
                    self.plan(&mut out);
                }
            }
        }
        self.say(&mut out);
        out
    }

    // The events.

    fn opened(&mut self, entry: EntryId, rows: Rows, out: &mut Vec<Effect>) {
        self.current = Some(entry);
        self.logged = rows.clone();
        // None of its source's rows are drawn before its filters' are in.
        if !self.making && !rows.filters.is_empty() {
            self.unbuilt = true;
        }
        if rows != self.shown || self.unbuilt {
            self.pending.push(Pending {
                id: entry,
                rows: rows.clone(),
                came: Came::Opened,
                from: None,
                before: self.shown.clone(),
                added: Filters::new(),
                removes: false,
                sorts: false,
                said: None,
                quiet: self.making,
            });
        } else if !self.making {
            out.push(Effect::Says {
                entry,
                said: self.on_screen(),
            });
        }
        self.asked = rows;
        self.plan(out);
    }

    fn step(&mut self, entry: EntryId, rows: Rows, out: &mut Vec<Effect>) {
        self.refusal = None;
        let before = self.asked.clone();
        let came = if rows == before {
            Came::Later
        } else {
            Came::Own
        };
        let from = self.current.replace(entry);
        self.logged = rows.clone();
        // Nothing waits and it changed nothing: answered at once.
        // So is one over rows being built again: their count is kept.
        // Never while a task makes the rows: it waits for their count.
        let rebuilt =
            self.forgot && !self.recount && self.asked == self.shown && self.pending.is_empty();
        if came == Came::Later && !self.making && (self.stage() == Stage::AtRest || rebuilt) {
            out.push(Effect::Says {
                entry,
                said: self.on_screen(),
            });
            // The same rows, in the order the step drew their filters.
            self.asked = rows;
            self.shown = self.asked.clone();
            return;
        }
        let mut step = Pending {
            id: entry,
            came,
            from,
            added: Filters::new(),
            removes: false,
            sorts: false,
            before,
            rows: rows.clone(),
            said: None,
            quiet: false,
        };
        step.reads_change();
        self.pending.push(step);
        self.asked = rows;
        self.rest = None;
        self.sorts_refused.clear();
        self.plan(out);
    }

    fn back(&mut self, entry: EntryId, rows: Rows, out: &mut Vec<Effect>) {
        // The same going back, asked again from the step that said it was
        // refused: refused again, that step is rewritten.
        match &mut self.refusal {
            Some(refusal) if self.current == Some(refusal.step) && refusal.to == entry => {
                refusal.retrying = true;
            }
            _ => self.refusal = None,
        }
        // One gone back to before is left behind, unless the entry gone
        // to now was taken from it and waits on it still.
        self.current = Some(entry);
        let waits: Vec<EntryId> = self
            .waiting()
            .into_iter()
            .map(|index| self.pending[index].id)
            .collect();
        self.pending
            .retain(|waiting| waiting.came != Came::Back || waits.contains(&waiting.id));
        let chosen = self.chosen();
        match self.pending.iter_mut().find(|waiting| waiting.id == entry) {
            // Still pending: it keeps how it came.
            Some(waiting) => waiting.rows = rows.clone(),
            // A view whose task made no rows counts nothing: the entry
            // keeps its reply, the opening its task's error.
            None if self.unmade => {}
            None if rows != self.shown || !chosen => self.pending.push(Pending {
                id: entry,
                rows: rows.clone(),
                came: Came::Back,
                from: None,
                before: rows.clone(),
                added: Filters::new(),
                removes: false,
                sorts: false,
                said: None,
                quiet: false,
            }),
            None => {}
        }
        self.current = Some(entry);
        self.logged = rows.clone();
        self.asked = rows;
        self.rest = None;
        self.sorts_refused.clear();
        self.plan(out);
    }

    fn index_in(&mut self, id: JobId, count: u64, out: &mut Vec<Effect>) {
        match self
            .job
            .take_if(|job| job.id == id && job.build == Build::Index)
        {
            Some(job) => {
                self.in_hand = Some(InHand {
                    job: id,
                    filters: job.filters,
                    count,
                });
                self.plan(out);
            }
            // Not the job out: nothing changes, and what it made goes.
            None => out.push(Effect::DropTable { job: id }),
        }
    }

    fn copy_in(&mut self, id: JobId, out: &mut Vec<Effect>) {
        let ours = self
            .job
            .as_ref()
            .is_some_and(|job| job.id == id && job.build != Build::Index);
        if ours {
            self.land(Some(id), out);
        } else {
            out.push(Effect::DropTable { job: id });
        }
    }

    /// A pivot's values are read while its task makes its rows: what its
    /// opening was written with of their columns is asked, by the opening
    /// and by every step since.
    fn spread(&mut self, filters: &Filters, sort: Option<&SortView>, out: &mut Vec<Effect>) {
        self.asked.take_spread(filters, sort);
        self.logged.take_spread(filters, sort);
        for entry in &mut self.pending {
            entry.rows.take_spread(filters, sort);
            match entry.came {
                // Before it, the view had no rows: no step's.
                Came::Opened => {}
                Came::Back => entry.before = entry.rows.clone(),
                Came::Own | Came::Later => {
                    entry.before.take_spread(filters, sort);
                    entry.reads_change();
                    // A step whose whole change was given to the opening
                    // too changes nothing now.
                    if entry.rows == entry.before {
                        entry.came = Came::Later;
                    }
                }
            }
        }
        self.opening_asks();
        self.plan(out);
    }

    /// The entry the waiting steps were taken from (the current one, where
    /// none waits) waits for the rows asked as the view's opening does,
    /// where those aren't on screen: one opened on its task's own rows
    /// waited for none.
    fn opening_asks(&mut self) {
        if self.asked == self.shown {
            return;
        }
        let first = self.waiting().last().map(|&index| &self.pending[index]);
        let (entry, rows) = match first {
            None => (self.current, self.asked.clone()),
            // One that opened the view, or came back, was taken from none.
            Some(first) => (first.from, first.before.clone()),
        };
        if let Some(entry) = entry {
            self.pending.push(Pending {
                id: entry,
                rows,
                came: Came::Opened,
                from: None,
                before: self.shown.clone(),
                added: Filters::new(),
                removes: false,
                sorts: false,
                said: None,
                quiet: true,
            });
        }
    }

    /// The task making its rows failed: none are on screen, nor ever will
    /// be. The opening's reply is the task's; the steps taken meanwhile
    /// are said not counted.
    fn unmade(&mut self, out: &mut Vec<Effect>) {
        self.unmade = true;
        self.unbuilt = false;
        // Made again and failed: nothing is left to build again.
        self.forgot = false;
        self.rest = None;
        self.pending.retain(|entry| !entry.quiet);
        self.plan(out);
    }

    fn failed(&mut self, id: JobId, why: String, out: &mut Vec<Effect>) {
        let Some(job) = self.job.take_if(|job| job.id == id) else {
            return;
        };
        match job.build {
            Build::Index => {
                // The rows that were on screen can't be built again:
                // whatever waited is answered, and nothing asks again.
                if self.forgot && job.filters == self.shown.filters {
                    self.rest = Some(Rest::Failed(why.clone()));
                }
                self.index_failed(job.filters, why, out);
            }
            Build::Copy { over, .. } => self.sort_failed(over, why, out),
        }
        self.failed_to_screen(out);
    }

    /// A failure left nothing asked beyond the rows on screen, which are
    /// still to come (they lost their table with the engine, and DuckDB
    /// is down or they're built again), and no step over them waits but
    /// ones that changed none: what waited for other rows is answered as
    /// the rest an ordinary failure comes to answers it, and the steps
    /// over them wait for their count. Anywhere else the plan's rest has
    /// answered them already. A task's own rows made again keep no table
    /// to lose (`forgot` stays unset), so this never reads them.
    fn failed_to_screen(&mut self, out: &mut Vec<Effect>) {
        if !self.closed && !self.unmade && self.beyond_settles() {
            self.settle_beyond(out);
        }
    }

    /// Nothing is asked beyond the rows on screen, which have no table,
    /// and every step waiting over them changed none: an entry waiting for
    /// other rows has no step left that could go back to it, and the later
    /// steps left are no going back's (`lone_later` reads none over them).
    fn beyond_settles(&self) -> bool {
        self.forgot
            && self.asked == self.shown
            && self
                .pending
                .iter()
                .filter(|entry| self.over_shown(entry))
                .all(|entry| entry.came == Came::Later)
    }

    /// The entry waits over the rows on screen: a later step by their
    /// filters (it may carry an earlier step's sort over them), any other by its
    /// rows. A going back to their filters under another sort waits for
    /// other rows, which nothing asks once a failure leaves only them.
    fn over_shown(&self, entry: &Pending) -> bool {
        if entry.came == Came::Later {
            entry.rows.filters == self.shown.filters
        } else {
            entry.rows == self.shown
        }
    }

    /// The engine stopped. `blamed`: this view's build was the one
    /// running.
    fn lost(&mut self, blamed: Option<String>, out: &mut Vec<Effect>) {
        // A view whose task made no rows has nothing to lose.
        if self.unmade {
            return;
        }
        out.push(Effect::Forgotten);
        let job = self.job.take();
        // The rows that were on screen were already to be built again.
        let again = self.forgot;
        self.in_hand = None;
        self.rest = None;
        self.down = true;
        // A task was making its rows: it still is, or it was the one
        // running, and the view has none.
        if self.making {
            if blamed.is_some() {
                self.making = false;
                self.down = false;
                self.unmade(out);
            }
            return;
        }
        // Rows chosen have no table now. A task's own rows it makes again,
        // and lands itself; any others are built over them.
        // (Marked after the build that was running is answered: it fails
        // as it would have over rows that had their table.)
        let forgets = (!self.unbuilt).then(|| {
            let plain = self.shown.filters.is_empty() && self.shown.sort.is_none();
            !(self.task_made && plain)
        });
        self.making = self.task_made;
        let failed = blamed.is_some() && job.is_some();
        self.blame(blamed, job, again, out);
        if let Some(forgot) = forgets {
            self.forgot = forgot;
            self.unbuilt = forgot;
        }
        // Read once the rows on screen are marked without a table.
        if failed {
            self.failed_to_screen(out);
        }
    }

    /// The views' database ended under every table. `ran_out`: this view's
    /// was the one being stored.
    fn emptied(&mut self, ran_out: Option<String>, out: &mut Vec<Effect>) {
        if self.unmade {
            return;
        }
        let rest = self.rest.take();
        let own = self.making;
        // Built, and waiting for its sort's copy: its steps were counted.
        let counted = (ran_out.is_some() && !self.making && self.in_hand_fits())
            .then(|| self.in_hand.take())
            .flatten();
        self.lost(None, out);
        self.rest = match ran_out {
            Some(why) if own => Some(Rest::Unmade(why)),
            Some(why) => Some(Rest::RanOut(why)),
            None => rest,
        };
        if let Some(held) = counted {
            self.refusal = None;
            self.sorts_refused.clear();
            self.shown = self.asked.clone();
            self.count = Some(held.count);
            self.forgot = true;
            self.unbuilt = true;
            self.recount = false;
            self.settle(out);
        }
    }

    /// The file was read again: the filters its columns can't write now
    /// are gone from the rows, and a view whose task failed is made again.
    fn reread(&mut self, dropped: &[Filter], out: &mut Vec<Effect>) {
        let again = std::mem::take(&mut self.unmade);
        if again {
            self.making = true;
            self.down = true;
            // As a view just made: its table draws nothing built, and
            // what's asked is built once its task's rows are in.
            self.shown = Rows::default();
            self.count = None;
            self.unbuilt = self.conditioned;
            out.push(Effect::Forgotten);
        }
        if !self.down {
            return;
        }
        self.sorts_refused.clear();
        self.recount = true;
        for rows in [&mut self.shown, &mut self.asked, &mut self.logged] {
            rows.filters.retain(|filter| !dropped.contains(filter));
        }
        // Its current entry waits for those rows, as its opening did: it
        // is counted when they land, and a failure of theirs is its own.
        if again
            && let Some(entry) = self.current
            && (self.asked != self.shown || self.unbuilt)
            && !self.pending.iter().any(|pending| pending.id == entry)
        {
            self.pending.push(Pending {
                id: entry,
                rows: self.asked.clone(),
                came: Came::Opened,
                from: None,
                before: self.shown.clone(),
                added: Filters::new(),
                removes: false,
                sorts: false,
                said: None,
                quiet: true,
            });
        }
    }

    /// The build that was running when the engine stopped fails, in the
    /// stop's words. `again`: the rows on screen were already to be built
    /// again.
    fn blame(
        &mut self,
        blamed: Option<String>,
        job: Option<Job>,
        again: bool,
        out: &mut Vec<Effect>,
    ) {
        if let (Some(why), Some(job)) = (blamed, job) {
            // Their own build was the one running: it isn't run again, so
            // they rest, as where it fails.
            let theirs = again
                && job.filters == self.shown.filters
                && match &job.build {
                    Build::Index => true,
                    Build::Copy { sort, .. } => Some(sort) == self.shown.sort.as_ref(),
                };
            if theirs {
                self.rest = Some(Rest::Failed(why.clone()));
            }
            match job.build {
                Build::Index => self.index_failed(job.filters, why, out),
                // Nothing asked beyond them: where they rest says why.
                Build::Copy { .. }
                    if theirs && self.asked == self.shown && self.only_later_wait() => {}
                Build::Copy { over, .. } => self.sort_failed(over, why, out),
            }
        }
    }

    // The plan, and landing.

    /// What to build for what's asked, run after every event that changes
    /// it.
    fn plan(&mut self, out: &mut Vec<Effect>) {
        if self.closed {
            return;
        }
        // 0. A view whose task made no rows has none whatever is asked:
        // nothing is built, every step said not counted at once.
        if self.unmade {
            self.shown = self.asked.clone();
            self.settle(out);
            return;
        }
        // The engine is down, or the rows couldn't be built again and the
        // visitor hasn't asked since: nothing is built, nothing lands.
        if self.down {
            return;
        }
        if self.rest().is_some() {
            // A Stop, or a step refused, that left them asked: what was
            // being built instead goes.
            self.give_up(out);
            self.drop_in_hand(out);
            return;
        }
        // 1. What's asked is what's shown: nothing is built.
        if self.asked == self.shown && !self.unbuilt {
            // The same filters, in the order asked: what draws.
            self.shown = self.asked.clone();
            self.give_up(out);
            self.drop_in_hand(out);
            // A task still makes them: nothing is counted yet, and what
            // waits is answered when they're made (or not).
            if self.making {
                return;
            }
            // At rest nothing waits: the pending are settled as a land
            // settles them.
            self.sorts_refused.clear();
            self.settle(out);
            return;
        }
        if self.settled() || !self.in_hand_fits() {
            self.drop_in_hand(out);
        }
        // 2. The filters differ and no index for them is in hand.
        if !self.settled() && !self.every_row() && !self.in_hand_fits() {
            let filters = self.asked.filters.clone();
            self.want(filters, Build::Index, out);
            return;
        }
        // 3. The rows are settled and their sort needs its copy.
        if let Some(sort) = self.asked.sort.clone() {
            let over = if self.settled() {
                Over::OnScreen
            } else {
                Over::ToCome
            };
            // Refused already, and a failure or a Stop fell back to it:
            // answered with that refusal, not built once more. (Its rows
            // can't land while a task makes them: answered once they're
            // made.)
            if !self.making
                && let Some(why) = self.sort_refused()
            {
                self.give_up(out);
                return self.sort_gone(over, why, out);
            }
            let filters = self.asked.filters.clone();
            self.want(filters, Build::Copy { sort, over }, out);
            return;
        }
        // 4. Nothing left to build: they land, once the task making the
        // source's rows has made them (every row is its table's).
        self.give_up(out);
        if self.making {
            return;
        }
        self.land(None, out);
    }

    /// The job out is `build` for `filters`: kept if it is already, else
    /// started in place of any other. A view that isn't shown, or whose
    /// rows a task still makes, starts none: the plan runs again then.
    fn want(&mut self, filters: Filters, build: Build, out: &mut Vec<Effect>) {
        if self
            .job
            .as_ref()
            .is_some_and(|job| job.filters == filters && job.build == build)
        {
            return;
        }
        self.give_up(out);
        if self.parked || self.making {
            return;
        }
        let id = JobId(self.jobs);
        self.jobs += 1;
        out.push(match &build {
            Build::Index => Effect::StartIndex {
                job: id,
                filters: filters.clone(),
            },
            Build::Copy { sort, over } => Effect::StartCopy {
                job: id,
                sort: sort.clone(),
                over: *over,
                index: self.in_hand.as_ref().map(|held| held.job),
            },
        });
        self.job = Some(Job { id, filters, build });
    }

    /// The table takes what's asked, through `copy` if its sort has one:
    /// `shown` is `asked`, every pending entry whose filters these are is
    /// answered with their count, and every other is said not counted for
    /// good.
    fn land(&mut self, copy: Option<JobId>, out: &mut Vec<Effect>) {
        self.job = None;
        // Rows built again are the rows that were on screen: a going back
        // refused from them is still the one to rewrite.
        if !(self.forgot && self.asked == self.shown) {
            self.refusal = None;
        }
        let (from, count) = if self.settled() {
            self.drop_in_hand(out);
            (RowsFrom::OnScreen, self.count)
        } else {
            match self.in_hand.take() {
                Some(held) => (RowsFrom::Index(held.job), Some(held.count)),
                None => (RowsFrom::EveryRow, None),
            }
        };
        self.shown = self.asked.clone();
        self.count = count;
        self.unbuilt = false;
        self.forgot = false;
        self.recount = false;
        self.rest = None;
        self.sorts_refused.clear();
        // At once, parked or not: a table not drawn changes nothing a
        // visitor sees, and the tables these rows replace go now.
        out.push(Effect::TableTakes {
            rows: self.shown.clone(),
            from,
            copy,
        });
        self.notice(
            if count == Some(0) {
                Notice::NoRows
            } else {
                Notice::Landed
            },
            out,
        );
        self.settle(out);
    }

    /// Every pending entry is answered for good and leaves, the rows on
    /// screen being what's asked (they landed, or they were asked back):
    /// with their count where its filters are theirs, else not counted.
    /// One that came back to other filters, or on a view whose rows can't
    /// be made, is left as it was. From here an
    /// entry counts again only if `undo` or the way back makes it current.
    fn settle(&mut self, out: &mut Vec<Effect>) {
        for entry in std::mem::take(&mut self.pending) {
            // Its view can't be made: one gone back to is left as it was.
            if self.unmade && entry.came == Came::Back {
                continue;
            }
            let said = if entry.rows.filters == self.shown.filters {
                self.on_screen()
            } else if entry.came == Came::Back {
                continue;
            } else {
                Said::NotCounted
            };
            if !entry.quiet && entry.said.as_ref() != Some(&said) {
                out.push(Effect::Says {
                    entry: entry.id,
                    said,
                });
            }
        }
    }

    /// `settle` for the entries not over the rows on screen
    /// ([`Machine::over_shown`]), while those rows are still to come: the
    /// entries over them wait on.
    fn settle_beyond(&mut self, out: &mut Vec<Effect>) {
        let (over, beyond) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|entry| self.over_shown(entry));
        self.pending = beyond;
        self.settle(out);
        self.pending = over;
    }

    // A build that couldn't be had.

    /// `failed`'s index couldn't be built: the waiting steps that asked
    /// those filters end, and what the entry left current asks is asked
    /// again.
    fn index_failed(&mut self, failed: Filters, why: String, out: &mut Vec<Effect>) {
        self.steps_failed(failed, why, false, out);
    }

    /// The steps waiting for `failed`'s rows end, as their index's failure
    /// ends them. `sort`: it was their sort's copy that couldn't be had,
    /// said already.
    fn steps_failed(&mut self, failed: Filters, why: String, sort: bool, out: &mut Vec<Effect>) {
        let waiting: Vec<(EntryId, Came)> = self
            .waiting()
            .into_iter()
            .map(|index| &self.pending[index])
            .filter(|entry| entry.rows.filters == failed)
            .map(|entry| (entry.id, entry.came))
            .collect();
        // A view's first rows: it closes, its opening a refusal.
        if let Some(&(opening, _)) = waiting.iter().find(|(_, came)| *came == Came::Opened) {
            self.pending.retain(|entry| entry.id != opening);
            out.push(Effect::Ended {
                entry: opening,
                how: End::Failed(why.clone()),
            });
            out.push(Effect::ViewClosed);
            // Said on the view shown in its place, so never held.
            if !sort {
                out.push(Effect::Notice(Notice::CouldntFilter(why)));
            } else if self.parked {
                out.push(Effect::Notice(Notice::CouldntSort(why)));
            }
            self.close(out);
            return;
        }
        // Rows being built again, nothing asked beyond them: where the
        // task was says why ([`Machine::rest`]), and a later step over
        // them keeps their count.
        let later = waiting.iter().all(|(_, came)| *came == Came::Later);
        if self.rest.is_some() && later && self.asked == self.shown {
            return;
        }
        if !sort {
            self.notice(Notice::CouldntFilter(why.clone()), out);
        }
        let own = waiting.iter().any(|(_, came)| *came == Came::Own);
        let back = waiting.iter().any(|(_, came)| *came == Came::Back);
        if (back || self.lone_later().is_some()) && !own {
            self.back_refused(why, out);
        } else {
            // A later step is kept over the rows on screen; where none
            // are chosen yet (every group's rows before their index),
            // over the rows the first step that failed was taken from:
            // kept over rows nobody chose, it would ask the same index
            // again for as long as it's refused.
            let over = if self.chosen() {
                self.shown.clone()
            } else {
                let first = waiting.iter().rev().find(|(_, came)| *came == Came::Own);
                first
                    .and_then(|(id, _)| self.pending.iter().find(|entry| entry.id == *id))
                    .map_or_else(|| self.shown.clone(), |entry| entry.before.clone())
            };
            for &(id, came) in &waiting {
                match came {
                    Came::Own => self.end(id, End::Failed(why.clone()), out),
                    Came::Later => self.rebase(id, over.clone(), out),
                    Came::Back | Came::Opened => {}
                }
            }
            // No step asked them (not expected): said, and nothing is
            // asked again by this failure. The log and the controller stay
            // as they are, agreeing; the next event plans afresh.
            if waiting.is_empty() {
                return;
            }
            self.follow(out);
            // A going back under them asked these filters too: it is
            // refused with them, never asked once more.
            if back {
                self.back_refused(why, out);
            }
        }
        self.plan(out);
    }

    /// A sort's copy couldn't be built, `over` the rows on screen or rows
    /// to come: the step that asked the sort fails, and what the entry
    /// left current asks is asked again; with no such step, rows to come
    /// land without it and a step says the sort couldn't be kept.
    fn sort_failed(&mut self, over: Over, why: String, out: &mut Vec<Effect>) {
        self.notice(Notice::CouldntSort(why.clone()), out);
        self.sort_gone(over, why, out);
    }

    /// Why the copy of the rows asked was refused, if it was since the
    /// visitor last asked.
    fn sort_refused(&self) -> Option<String> {
        self.sorts_refused
            .iter()
            .find(|(rows, _)| *rows == self.asked)
            .map(|(_, why)| why.clone())
    }

    /// The latest waiting step that set a sort and `is` so, as its place in
    /// [`Machine::waiting`].
    fn sort_setter(&self, is: impl Fn(&Rows) -> bool) -> Option<usize> {
        self.waiting().iter().position(|&index| {
            let entry = &self.pending[index];
            entry.came == Came::Own && entry.sorts && is(&entry.rows)
        })
    }

    /// The step at `at` of the waiting ones ends, the sort it set refused:
    /// those after it keep their steps over the rows before it. What it
    /// changed goes from those that carried it: its sort, each filter it
    /// added, each it cleared. From a step that changed one of them again,
    /// that one is that step's own, there and after it.
    fn sort_step_failed(&mut self, at: usize, how: End, out: &mut Vec<Effect>) {
        let waiting = self.waiting();
        let asker = &self.pending[waiting[at]];
        let id = asker.id;
        let mut carried = true;
        let (mut added, mut cleared) = (asker.added.clone(), asker.cleared());
        let after: Vec<(EntryId, Rows)> = waiting[..at]
            .iter()
            .rev()
            .map(|&index| &self.pending[index])
            .map(|entry| {
                carried &= !(entry.came == Came::Own && entry.sorts);
                // Cleared since, or added back.
                added.retain(|filter| entry.rows.filters.contains(filter));
                cleared.retain(|filter| !entry.rows.filters.contains(filter));
                let sort = if carried && entry.rows.sort == asker.rows.sort {
                    asker.before.sort.clone()
                } else {
                    entry.rows.sort.clone()
                };
                // The same filters as the rows on screen keep the order
                // they draw in there: no chip moves for rows that didn't
                // change.
                let filters = Some(asker.without(&entry.rows.filters, &added, &cleared))
                    .filter(|filters| *filters != self.shown.filters)
                    .unwrap_or_else(|| self.shown.filters.clone());
                (entry.id, Rows { filters, sort })
            })
            .collect();
        for (entry, rows) in after {
            self.rebase(entry, rows, out);
        }
        self.end(id, how, out);
    }

    /// [`Machine::sort_failed`], its line said.
    fn sort_gone(&mut self, over: Over, why: String, out: &mut Vec<Effect>) {
        let Some(sort) = self.asked.sort.clone() else {
            return self.plan(out);
        };
        // Refused before, or now.
        let how = if self.sort_refused().is_some() {
            End::Unsorted(why.clone())
        } else {
            self.sorts_refused.push((self.asked.clone(), why.clone()));
            End::Failed(why.clone())
        };
        let waiting = self.waiting();
        let own = waiting
            .iter()
            .any(|&index| self.pending[index].came == Came::Own);
        let back = waiting
            .iter()
            .any(|&index| self.pending[index].came == Came::Back);
        if (back || self.lone_later().is_some()) && !own {
            self.back_refused(why, out);
            return self.plan(out);
        }
        let asker = self.sort_setter(|rows| rows.sort.as_ref() == Some(&sort));
        match (asker, over) {
            (Some(at), _) => {
                // The latest that set this sort, and every other that set
                // it over these same rows. One that asks them otherwise (a
                // going back, the view's opening, a step that carried the
                // sort) is answered if the log falls back to it (the plan).
                let refused = self.asked.clone();
                self.sort_step_failed(at, how.clone(), out);
                while let Some(at) = self.sort_setter(|rows| *rows == refused) {
                    self.sort_step_failed(at, how.clone(), out);
                }
                self.follow(out);
                self.plan(out);
            }
            // The rows on screen keep a sort of their own, which stays;
            // the steps keep theirs over it.
            (None, Over::OnScreen) if self.shown.sort.is_some() => {
                let before = self.shown.sort.clone();
                let carrying: Vec<EntryId> = waiting
                    .iter()
                    .map(|&index| &self.pending[index])
                    .filter(|entry| entry.came != Came::Back)
                    .map(|entry| entry.id)
                    .collect();
                for entry in carrying {
                    self.resort(entry, before.clone(), out);
                }
                if self.logged.sort.as_ref() == Some(&sort) {
                    self.logged.sort = before;
                }
                self.follow(out);
                self.plan(out);
            }
            // An earlier step set it, or the view's opening asked it: the
            // rows come (or stay) without it, their steps counted with the
            // states they asked, and a step says the sort couldn't be
            // kept. It is taken from the entry before the first that asked
            // these rows (the one left current, and any step before it
            // that changed none), so `undo` from it asks other rows. A
            // view's opening has none before it: the step is taken from
            // nothing, and `undo` from it is `undo` of the view's first
            // step; the opening keeps its sort, asked again by the way
            // back on it.
            // The engine stopped under it: nothing can land, and the view
            // is what it was, less the step that was running. The steps
            // that asked these rows end in the sort's place.
            (None, _) if self.down => {
                let filters = self.asked.filters.clone();
                self.steps_failed(filters, why, true, out);
            }
            (None, _) => {
                let first = waiting
                    .iter()
                    .map(|&index| &self.pending[index])
                    .take_while(|entry| entry.rows == self.asked)
                    .last()
                    .map(|entry| entry.id);
                let from = first.or(self.current).map_or(From::Current, From::Before);
                self.asked.sort = None;
                self.land(None, out);
                out.push(Effect::Controller {
                    rows: self.asked.clone(),
                    back_to: None,
                });
                self.add(Added::CouldntKeepSort { sort, why }, from, out);
            }
        }
    }

    /// A build `undo` or the way back alone asked couldn't be had: a step
    /// names the entry it couldn't reach, its state the rows on screen,
    /// taken from the entry before that one. The same going back refused
    /// again from that step rewrites it.
    fn back_refused(&mut self, why: String, out: &mut Vec<Effect>) {
        let waiting: Vec<(EntryId, Came)> = self
            .waiting()
            .into_iter()
            .map(|index| (self.pending[index].id, self.pending[index].came))
            .collect();
        // The entry gone back to: a going back, or the later step the way
        // back went to where only later steps wait.
        let lone = self.lone_later();
        let Some(to) = waiting
            .iter()
            .find(|(_, came)| *came == Came::Back)
            .map(|&(id, _)| id)
            .or(lone)
        else {
            return;
        };
        for &(id, came) in &waiting {
            if came == Came::Later && id != to {
                self.rebase(id, self.shown.clone(), out);
            }
        }
        self.pending.retain(|entry| entry.id != to);
        // Left as it was, as a going back is; a later step's reply, which
        // said it was counting, says why it never will.
        if lone == Some(to) {
            out.push(Effect::Says {
                entry: to,
                said: Said::GoingBackFailed,
            });
        }
        self.give_up(out);
        self.drop_in_hand(out);
        self.logged = self.shown.clone();
        self.follow(out);
        let step = Added::CouldntGoBack { to, why };
        match self
            .refusal
            .take_if(|refusal| refusal.retrying && refusal.to == to)
        {
            Some(refusal) => {
                out.push(Effect::StepAdded {
                    id: refusal.step,
                    again: true,
                    from: From::Before(to),
                    step,
                    rows: self.shown.clone(),
                    count: self.count,
                });
                self.current = Some(refusal.step);
                self.refusal = Some(Refusal {
                    retrying: false,
                    ..refusal
                });
            }
            None => {
                let step = self.add(step, From::Before(to), out);
                self.refusal = Some(Refusal {
                    step,
                    to,
                    retrying: false,
                });
            }
        }
    }

    // The Stops.

    /// Stop of the whole build, a way back the controller would refuse
    /// said first: any Stop whose own would make that state current comes
    /// here in its place.
    fn stop_whole(&mut self, refused: Option<String>, out: &mut Vec<Effect>) {
        if let Some(why) = refused {
            // Always said: where the Stop closes the view, on the view
            // shown in its place, so never held.
            if self.opening_waits() {
                out.push(Effect::Notice(Notice::Back(why)));
            } else {
                self.notice(Notice::Back(why), out);
            }
        }
        self.stop_build(out);
    }

    /// Stop of the whole build: every waiting step ends, and the rows stay
    /// as they are. A view it opened closes.
    fn stop_build(&mut self, out: &mut Vec<Effect>) {
        if self.opening_waits() {
            out.push(Effect::ViewClosed);
            self.close(out);
            return;
        }
        let waiting: Vec<(EntryId, Came)> = self
            .waiting()
            .into_iter()
            .map(|index| (self.pending[index].id, self.pending[index].came))
            .collect();
        let lone = self.lone_later();
        self.give_up(out);
        self.drop_in_hand(out);
        let own = waiting.iter().any(|(_, came)| *came == Came::Own);
        for &(id, came) in &waiting {
            match came {
                Came::Own => self.end(id, End::Stopped, out),
                // The step the way back went to: left as it was, as a
                // going back is.
                Came::Later if Some(id) == lone => {
                    self.pending.retain(|entry| entry.id != id);
                    out.push(Effect::Says {
                        entry: id,
                        said: Said::GoingBackStopped,
                    });
                }
                Came::Later => self.rebase(id, self.shown.clone(), out),
                // Left as it was.
                Came::Back => self.pending.retain(|entry| entry.id != id),
                Came::Opened => {}
            }
        }
        // Nothing went forward (no step of the visitor's own waited: a
        // going back's build, or later steps' whose going back was left
        // behind), or the entry left current isn't the rows on screen: a
        // step says the going back stopped.
        // Never of rows being built again: a later step over them went
        // nowhere, and they rest saying they were stopped.
        let stayed =
            (!own && !waiting.is_empty() && !self.over_again()) || self.logged != self.shown;
        self.logged = self.shown.clone();
        self.follow(out);
        if stayed {
            self.add(Added::StoppedBack, From::Current, out);
        }
        self.plan(out);
    }

    /// Stop of the sort: every waiting step that set a sort is said
    /// stopped (an action that did more goes back whole), the steps after
    /// keep theirs over the sort before, and rows to come wait on with it,
    /// or with none if it's the sort on screen.
    fn stop_sort(&mut self, out: &mut Vec<Effect>) {
        let Some(sort) = self.asked.sort.clone() else {
            return;
        };
        // Oldest first.
        let mut waiting = self.waiting();
        waiting.reverse();
        let own = waiting
            .iter()
            .any(|&index| self.pending[index].came == Came::Own);
        let back = waiting
            .iter()
            .any(|&index| self.pending[index].came == Came::Back);
        // `undo` or the way back alone asked it: the going back stops
        // whole. So does one under steps of the visitor's own over the
        // rows on screen: ending those alone would leave its sort asked,
        // a copy started as one was stopped.
        if back && (!own || self.settled()) {
            return self.stop_build(out);
        }
        let steps: Vec<(EntryId, Came, bool, Option<SortView>)> = waiting
            .iter()
            .map(|&index| &self.pending[index])
            .map(|entry| (entry.id, entry.came, entry.sorts, entry.rows.sort.clone()))
            .collect();
        // Each step's rows are the ones on screen, and the sort stopped is
        // the one they have: they keep it, nothing being built for it.
        let has_it = self.chosen() && self.shown.sort.as_ref() == Some(&sort);
        let on_screen_rows: Vec<bool> = waiting
            .iter()
            .map(|&index| has_it && self.pending[index].rows.filters == self.shown.filters)
            .collect();
        // The sort stopped is the one gone back to, and every step since
        // set a sort: ending those would leave the entry gone back to
        // current, its sort asked again. The going back stops whole.
        let sets = |(_, came, sorts, asked): &(EntryId, Came, bool, Option<SortView>)| {
            *came == Came::Own && *sorts && asked.is_some()
        };
        if let Some((_, Came::Back, _, gone_to)) = steps.first()
            && gone_to.as_ref() == Some(&sort)
            && steps[1..].iter().all(sets)
        {
            return self.stop_build(out);
        }
        // A step it ends that changed the filters too, with a step after
        // it that it doesn't end: the action goes back whole, so that step
        // would ask other filters than it waits for. The whole build stops.
        let ends = |index: usize| {
            let entry = &self.pending[index];
            entry.came == Came::Own && entry.sorts && entry.rows.sort.is_some()
        };
        let kept_over = waiting.iter().enumerate().any(|(at, &index)| {
            let entry = &self.pending[index];
            ends(index)
                && (!entry.added.is_empty() || entry.removes)
                && waiting[at + 1..].iter().any(|&after| !ends(after))
        });
        if kept_over {
            return self.stop_build(out);
        }
        // The sort the first of them started from. Over rows to come the
        // one stopped is never it: the sort the rows on screen have comes
        // in its place, or none where that's the one stopped.
        let on_screen = self.shown.sort.clone().filter(|shown| *shown != sort);
        let unless_stopped = |before: &Option<SortView>, on_screen_rows: bool| match before {
            Some(before) if *before == sort && !on_screen_rows => on_screen.clone(),
            before => before.clone(),
        };
        let mut now = match waiting.first().map(|&index| &self.pending[index]) {
            Some(first) if first.came == Came::Back => first.rows.sort.clone(),
            Some(first) if first.came == Came::Opened => on_screen.clone(),
            Some(first) => first.before.sort.clone(),
            None => on_screen.clone(),
        };
        for ((id, came, sorts, asked), on_screen_rows) in steps.into_iter().zip(on_screen_rows) {
            match came {
                Came::Back => now = asked,
                Came::Own if sorts && asked.is_some() => self.end(id, End::Stopped, out),
                // A sort cleared stays cleared.
                Came::Own if sorts => now = None,
                _ => {
                    let keeps = unless_stopped(&now, on_screen_rows);
                    if asked != keeps {
                        self.resort(id, keeps, out);
                    }
                }
            }
        }
        if waiting.is_empty() {
            self.logged.sort = now;
        }
        self.follow(out);
        self.plan(out);
    }

    /// Stop of one filter: its step is said stopped, the steps after it
    /// lose what it added, and the rest is asked. The whole build stops
    /// instead where that's the same act or its step can't be taken alone
    /// ([`Machine::filter_step`]).
    fn stop_filter(&mut self, filter: &Filter, out: &mut Vec<Effect>) {
        if !self.filter_waits(filter) {
            return;
        }
        let Some(step) = self.filter_step(filter) else {
            return self.stop_build(out);
        };
        let Some(adder) = self.pending.iter().find(|entry| entry.id == step.entry) else {
            return;
        };
        let added = adder.added.clone();
        let after: Vec<(EntryId, Rows)> = self
            .waiting()
            .into_iter()
            .map(|index| &self.pending[index])
            .take_while(|entry| entry.id != step.entry)
            .map(|entry| {
                let mut rows = entry.rows.clone();
                rows.filters.retain(|kept| !added.contains(kept));
                (entry.id, rows)
            })
            .collect();
        for (id, rows) in after {
            self.rebase(id, rows, out);
        }
        self.end(step.entry, End::Stopped, out);
        self.follow(out);
        self.plan(out);
    }

    /// The view closes (or its file does): its wait is given up, what it
    /// holds and never showed goes, and entries still counting never will.
    fn close(&mut self, out: &mut Vec<Effect>) {
        for entry in &self.pending {
            if entry.said == Some(Said::Counting) {
                out.push(Effect::Says {
                    entry: entry.id,
                    said: Said::Closed,
                });
            }
        }
        self.pending.clear();
        self.give_up(out);
        self.drop_in_hand(out);
        self.held.clear();
        self.closed = true;
    }

    // The pieces.

    /// The waiting steps: back from the current entry through the entries
    /// each was taken from, while each is pending, as indices into
    /// `pending`, latest first. One that came back or opened the view is
    /// the last: what it was taken from isn't waiting.
    fn waiting(&self) -> Vec<usize> {
        let mut found = Vec::new();
        let mut at = self.current;
        while let Some(id) = at
            && let Some(index) = self.pending.iter().position(|entry| entry.id == id)
            && !found.contains(&index)
        {
            found.push(index);
            let entry = &self.pending[index];
            if matches!(entry.came, Came::Back | Came::Opened) {
                break;
            }
            at = entry.from;
        }
        found
    }

    /// The later step the way back went to, where only later steps wait:
    /// the going back they waited behind was left behind by the way back
    /// elsewhere, so their build is this going back's. Its id.
    fn lone_later(&self) -> Option<EntryId> {
        // Over rows being built again a later step waits for those rows
        // (under another sort, where a step before it set one): no going
        // back asked them.
        if self.forgot && self.asked.filters == self.shown.filters {
            return None;
        }
        let chain = self.waiting();
        let lone = chain
            .iter()
            .all(|&index| self.pending[index].came == Came::Later);
        let first = *chain.first()?;
        lone.then(|| self.pending[first].id)
    }

    /// The view's opening is among the waiting steps: a Stop of the build
    /// closes it.
    fn opening_waits(&self) -> bool {
        self.waiting()
            .into_iter()
            .any(|index| self.pending[index].came == Came::Opened)
    }

    /// Entry `id` ends without its rows: the entries taken from it are
    /// taken from the one before it, and the current entry falls back
    /// there if it was this one.
    fn end(&mut self, id: EntryId, how: End, out: &mut Vec<Effect>) {
        let Some(at) = self.pending.iter().position(|entry| entry.id == id) else {
            return;
        };
        let ended = self.pending.remove(at);
        out.push(Effect::Ended { entry: id, how });
        for entry in &mut self.pending {
            if entry.from == Some(id) {
                entry.from = ended.from;
                entry.before = ended.before.clone();
            }
        }
        if self.current == Some(id) {
            self.current = ended.from;
            self.logged = self
                .pending
                .iter()
                .find(|entry| Some(entry.id) == ended.from)
                .map_or(ended.before, |entry| entry.rows.clone());
            self.fell = true;
            // Current again without waiting, over rows that aren't on
            // screen: it came back, as one `undo` goes to does, so what
            // it asks is a going back's to stop or to be refused.
            if let Some(from) = ended.from
                && !self.pending.iter().any(|entry| entry.id == from)
                && (self.logged != self.shown || !self.chosen())
            {
                self.pending.push(Pending {
                    id: from,
                    rows: self.logged.clone(),
                    came: Came::Back,
                    from: None,
                    before: self.logged.clone(),
                    added: Filters::new(),
                    removes: false,
                    sorts: false,
                    said: None,
                    quiet: false,
                });
            }
        }
    }

    /// Entry `id` keeps its step over `rows`, and what was taken from it
    /// falls back to them.
    fn rebase(&mut self, id: EntryId, rows: Rows, out: &mut Vec<Effect>) {
        let Some(entry) = self.pending.iter_mut().find(|entry| entry.id == id) else {
            return;
        };
        if entry.rows == rows {
            return;
        }
        entry.rows = rows.clone();
        for next in &mut self.pending {
            if next.from == Some(id) {
                next.before = rows.clone();
            }
        }
        if self.current == Some(id) {
            self.logged = rows.clone();
        }
        out.push(Effect::Rebased { entry: id, rows });
    }

    /// Entry `id` keeps its step over the sort `sort`.
    fn resort(&mut self, id: EntryId, sort: Option<SortView>, out: &mut Vec<Effect>) {
        if let Some(entry) = self.pending.iter().find(|entry| entry.id == id) {
            let rows = Rows {
                filters: entry.rows.filters.clone(),
                sort,
            };
            self.rebase(id, rows, out);
        }
    }

    /// What's asked is the current entry's rows again, and the controller
    /// follows.
    fn follow(&mut self, out: &mut Vec<Effect>) {
        let fell = std::mem::take(&mut self.fell);
        if self.asked != self.logged || fell {
            self.asked = self.logged.clone();
            out.push(Effect::Controller {
                rows: self.asked.clone(),
                back_to: self.current.filter(|_| fell),
            });
        }
    }

    /// Adds a step whose state is the rows on screen: current from now on.
    /// Its id.
    fn add(&mut self, step: Added, from: From, out: &mut Vec<Effect>) -> EntryId {
        let id = self.next_entry;
        self.next_entry += 1;
        out.push(Effect::StepAdded {
            id,
            again: false,
            from,
            step,
            rows: self.shown.clone(),
            count: self.count,
        });
        self.current = Some(id);
        self.logged = self.shown.clone();
        id
    }

    fn give_up(&mut self, out: &mut Vec<Effect>) {
        if let Some(job) = self.job.take() {
            out.push(Effect::GiveUp { job: job.id });
        }
    }

    fn drop_in_hand(&mut self, out: &mut Vec<Effect>) {
        if let Some(held) = self.in_hand.take() {
            out.push(Effect::DropTable { job: held.job });
        }
    }

    /// A line for the frame's notice: at once, or when a parked view is
    /// shown.
    fn hold(&mut self, effect: Effect, out: &mut Vec<Effect>) {
        if self.parked {
            self.held.push(effect);
        } else {
            out.push(effect);
        }
    }

    fn notice(&mut self, notice: Notice, out: &mut Vec<Effect>) {
        self.hold(Effect::Notice(notice), out);
    }

    /// Each pending entry's reply, written where what it reads changed:
    /// counting where its filters are the ones asked and not on screen,
    /// not counted where they aren't the ones asked. One that came back
    /// keeps the reply it has.
    fn say(&mut self, out: &mut Vec<Effect>) {
        // Rows that lost their table with the engine keep their count, as
        // do rows a task makes again; rows it makes the first time have
        // none until they're in.
        let settled = self.asked.filters == self.shown.filters
            && self.chosen()
            && !(self.making && !self.made);
        let on_screen = self.on_screen();
        // Its task's table ran out, and nothing makes it until the visitor
        // asks.
        let unmade = matches!(self.rest(), Some(Rest::Unmade(_)));
        for entry in &mut self.pending {
            if entry.came == Came::Back || entry.quiet {
                continue;
            }
            let said = if entry.rows.filters != self.asked.filters {
                Said::NotCounted
            } else if settled {
                on_screen.clone()
            } else if unmade {
                Said::Unmade
            } else {
                Said::Counting
            };
            if entry.said.as_ref() != Some(&said) {
                out.push(Effect::Says {
                    entry: entry.id,
                    said: said.clone(),
                });
                entry.said = Some(said);
            }
        }
    }
}
