//! Slow tasks, one at a time (the research's "A task under way";
//! `docs/DECISIONS.md`, "Scope", 2026-11-27 and 2026-11-30): every build in
//! DuckDB, each reading every row in view: a grouping, "Show all rows"
//! (`rows all`), and `duplicates`, which make a view's rows, and a sort's
//! copy and a filter's index, which the engine builds when the queue gives
//! them their turn (`crate::view_rows::Turn`); and an export, the first
//! that is no build in `tycho_view`: the view written as a file, which
//! takes its turn because it reads every row in view, and the first whose
//! progress is known (its bytes written, the bar; every other draws the
//! ring).
//!
//! - **One runs across views,** the next waiting its turn and saying what
//!   it waits for: DuckDB-Wasm runs on one thread, so two at once would
//!   each take twice as long, and a build peaks at many times what it
//!   keeps. A view's rows are sent in the engine's background lane, so
//!   page reads go ahead of them.
//! - **The shown view's builds go first** among those waiting
//!   (`docs/DECISIONS.md`, "Scope", 2026-12-26): what the visitor looks at
//!   never waits for a build of a view they left that hasn't started. One
//!   running is never interrupted, and an export keeps its turn: no build
//!   of its own view asked after it passes it, so it writes the rows it
//!   was asked for.
//! - **Within a view the latest step wins:** a task asked for a view that
//!   has one already replaces it; but an export, which is no step: a second
//!   export of a view waits for the first.
//! - **Stop, closing its view, or closing the file** cancels it, waiting or
//!   running; the workbench cancels a running one in DuckDB.
//! - **A task on a remote file that would read past the line asks first**
//!   ([`Asks`]; `docs/DECISIONS.md`, "Scope", 2026-12-10, "A step that would
//!   read more than 32 MB…"): it waits for the visitor's press, and the
//!   tasks behind it go ahead of it meanwhile.
//!
//! [`Tasks`] is the queue alone, natively tested; what each task sends and
//! holds is the workbench's. [`TaskFacts`] is what the page draws (the
//! task component, `web/src/frame/tasks.tsx`: a view's haze, the top bar's
//! list) and the probe publishes, with every word of it; [`Tasks::head`]
//! the list's head.

use serde::Serialize;

use crate::views::ViewId;

/// A task's id: counts across the file's tasks.
pub type TaskId = u32;

/// What a task does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A grouping's table, for its view.
    Group,
    /// "Show all rows": every group's rows, as a filter's index, for its
    /// view.
    AllRows,
    /// `duplicates`' answer and table, for the view it was asked in; its
    /// own view opens once it's known there are some.
    Duplicates,
    /// A sort's copy, for its view: Stop gives back the sort its rows
    /// show, as the sort's chip's × does.
    Sort,
    /// A filter's index, for its view: Stop gives back the filters its
    /// rows show, as a waiting filter chip's × does.
    Filter,
    /// A grouped view's totals read from the rows (`crate::totals`): it
    /// makes no rows, and its Stop leaves the folded totals.
    Totals,
    /// The view written as a file (`crate::export`): no build in
    /// `tycho_view`, nothing kept in DuckDB, and the first task whose
    /// progress is known (its bytes written). Never replaced by a later
    /// export of its view: an export is no step.
    Export,
}

impl Kind {
    /// Whether it makes its view's rows: the view reads nothing until
    /// they're in, under the haze. A sort or a filter changes rows the
    /// view has.
    pub fn makes_rows(self) -> bool {
        matches!(self, Kind::Group | Kind::AllRows | Kind::Duplicates)
    }

    /// Whether the engine builds it at the turn the queue gives, and ends
    /// the turn itself: a running one stopped keeps the queue until
    /// DuckDB has answered its cancel.
    pub fn engine_built(self) -> bool {
        matches!(self, Kind::Sort | Kind::Filter)
    }

    /// Whether one running, stopped or replaced, keeps its place until
    /// DuckDB answers its cancel: an engine's build, and the totals' read,
    /// which stores nothing to drop after.
    pub fn holds_turn(self) -> bool {
        self.engine_built() || matches!(self, Kind::Totals | Kind::Export)
    }
    /// Whether it keeps a table in DuckDB: all but the totals' read,
    /// which "What DuckDB holds" counts nothing for, not even what it
    /// takes while it runs (`docs/DECISIONS.md`, "Scope", 2026-12-07).
    pub fn stores(self) -> bool {
        !matches!(self, Kind::Totals | Kind::Export)
    }

    /// Whether a later one of its kind for its view replaces it: every
    /// kind but an export, which is no step (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-09: a second export of a view waits for the first).
    fn replaced_by_latest(self) -> bool {
        self != Kind::Export
    }
}

/// How far an export has written (`Kind::Export`): its bytes so far and
/// the bar's whole, the estimate (`crate::export::Estimate::bar`); none
/// while its file is built in DuckDB's memory, which draws the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u64,
    pub whole: u64,
}

/// A task in the queue.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: TaskId,
    pub kind: Kind,
    /// The view it fills (a grouping's, "Show all rows"'), or, for
    /// `duplicates`, the view it was asked in.
    pub view: ViewId,
    /// What the component and the list say: "Grouping by orbit".
    pub label: String,
    /// It as the next task's wait says it: "the grouping by orbit".
    pub noun: String,
    /// The rows it reads, where they're known.
    pub rows: Option<u64>,
    /// Its estimated peak in DuckDB's memory, in bytes (`crate::peak`): it
    /// starts only if it fits beside what's held.
    pub estimate: u64,
    /// ms from `timeOrigin` it started; none while it waits.
    pub started: Option<f64>,
    /// Replaced, stopped, or its view or file closed while the engine
    /// builds it: listed, still running, until DuckDB answers its cancel
    /// and the workbench removes it.
    pub stopping: bool,
    /// The table it builds, where views may share it (a sort's copy,
    /// `crate::view_rows::Copies`): its task is the first view's in the
    /// list reading it, handed on as that changes ([`Tasks::hand_over`]).
    pub table: Option<String>,
    /// An export's bytes written of its bar's whole, once it writes to the
    /// browser's storage ([`Tasks::set_progress`]); none for every other.
    pub progress: Option<Progress>,
    /// What it reads, where its kind's own words don't say it (an export's
    /// file and size: `crate::export::task_reads`).
    pub reads: Option<String>,
    /// What it has spilled to the tab's memory, in bytes, at its last reading
    /// ([`Tasks::set_spilled`]).
    pub spilled: u64,
    /// When that line last changed, in ms from `timeOrigin`: bytes moving
    /// on it speak for a task DuckDB hasn't answered yet.
    pub moved: Option<f64>,
    /// What it would fetch of a remote file, asked before it starts; none
    /// once allowed, and for any task under the line.
    pub asks: Option<Asks>,
    /// Past its Stop: an export saving past DuckDB, which nothing stops
    /// (`crate::export::machine`); it keeps its turn to its end.
    pub past_stop: bool,
}

/// A task's ask before it reads past the line of a remote file
/// (`crate::remote::cost`): it starts only once the visitor allows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asks {
    /// The ledger's ask (`crate::consent::AskId`): what a press answers.
    /// Zero until the ledger has asked.
    pub ask: u64,
    /// What it fetches, in bytes.
    pub bytes: u64,
    /// "This filter reads response whole: 318 MB from huggingface.co."
    pub line: String,
    /// "Read 318 MB".
    pub button: String,
}

impl Asks {
    /// What a press on it carries back.
    pub fn named(&self) -> AskRef {
        AskRef {
            ask: self.ask,
            bytes: self.bytes,
        }
    }

    /// Whether a press carrying `pressed` answers this ask: its id, and
    /// the bytes it showed.
    pub fn answered_by(&self, pressed: AskRef) -> bool {
        self.named() == pressed
    }
}

/// Whether the notice says `now`, the ask asking now, afresh: where its
/// asker is new (`asker_changed`), or where the notice draws an ask of the
/// same asker (`said`) that isn't `now` (asked again under a new id, or for
/// other bytes), so its press names the ask that asks. A notice said over
/// it since (`said` none, the same asker) keeps its place: each ask is said
/// once, as it comes.
pub fn notice_says(said: Option<&Asks>, now: &Asks, asker_changed: bool) -> bool {
    asker_changed || said.is_some_and(|said| said != now)
}

/// An ask as a press names it: the ledger's id, and the bytes the page drew
/// (`crate::consent::Consent::answer`). A press on one that is gone, or
/// whose bytes changed under the pointer, changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AskRef {
    pub ask: u64,
    pub bytes: u64,
}

/// A task running that DuckDB has long not answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Silent {
    id: TaskId,
    /// For how long.
    seconds: u32,
    /// Nothing on its own line has moved for long either.
    still: bool,
}

/// What the shown view has waiting to start ([`Tasks::start_next`]).
enum ShownNext {
    /// A build, at its place in the list: it starts first.
    Build(usize),
    /// An export, asked before any build that could start: it keeps its
    /// turn, and what its view asked since waits behind it.
    Export,
    None,
}

/// The queue: the running task first, then the waiting, in the order
/// asked, which is the order they start in but for the shown view's builds
/// ([`Tasks::start_next`]).
#[derive(Debug, Clone, Default)]
pub struct Tasks {
    list: Vec<Task>,
    next: TaskId,
    revision: u64,
    /// The task running with no answer for long ([`Tasks::set_silent`]).
    silent: Option<Silent>,
    /// The page's copy, as last written, and the revision it was written
    /// at (`written`).
    written: std::cell::RefCell<Option<(u64, Written)>>,
}

/// The tasks as the frame carries them: shared, so the frame's comparison
/// every render (every frame of a scroll) is a pointer's while the queue
/// is unchanged.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Written {
    #[serde(rename = "tasks")]
    pub facts: std::rc::Rc<[TaskFacts]>,
    /// The top bar's list's head ([`Tasks::head`]).
    #[serde(rename = "tasksHead")]
    pub head: std::rc::Rc<str>,
}

impl Tasks {
    /// Asks for a task: it waits behind any running or waiting. A task
    /// of the same kind for the same view goes (the latest step wins):
    /// its id, if one did, for the workbench to cancel; one the engine is
    /// building stays, stopping, its view's new sort or filter having
    /// canceled it. The new task's id first.
    pub fn add(
        &mut self,
        kind: Kind,
        view: ViewId,
        label: String,
        noun: String,
        rows: Option<u64>,
        estimate: u64,
    ) -> (TaskId, Option<TaskId>) {
        let replaced = self
            .list
            .iter()
            .position(|task| {
                task.view == view
                    && task.kind == kind
                    && kind.replaced_by_latest()
                    && !task.stopping
            })
            .and_then(|at| {
                if self.list[at].kind.holds_turn() && self.list[at].started.is_some() {
                    self.list[at].stopping = true;
                    None
                } else {
                    Some(self.list.remove(at).id)
                }
            });
        let id = self.next;
        self.next += 1;
        self.list.push(Task {
            id,
            kind,
            view,
            label,
            noun,
            rows,
            estimate,
            started: None,
            stopping: false,
            table: None,
            progress: None,
            reads: None,
            spilled: 0,
            moved: None,
            asks: None,
            past_stop: false,
        });
        self.revision += 1;
        (id, replaced)
    }

    /// Task `id`, waiting, asks before it starts: it waits for
    /// [`Tasks::allow`], the tasks behind it starting meanwhile.
    pub fn ask(&mut self, id: TaskId, asks: Asks) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id)
            && task.started.is_none()
        {
            task.asks = Some(asks);
            self.revision += 1;
        }
    }

    /// Task `id`, just started, asks again at its turn (its figure
    /// reckoned again passed what was allowed): it waits as one asking,
    /// in its place, the tasks behind it starting meanwhile.
    pub fn ask_again(&mut self, id: TaskId, asks: Asks) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id) {
            task.started = None;
            task.asks = Some(asks);
            self.revision += 1;
        }
    }

    /// Task `id` asked, and the visitor allowed it: it waits its turn.
    /// Whether it was asking.
    pub fn allow(&mut self, id: TaskId) -> bool {
        match self.list.iter_mut().find(|task| task.id == id) {
            Some(task) if task.asks.is_some() => {
                task.asks = None;
                self.revision += 1;
                true
            }
            _ => false,
        }
    }

    /// The first task asking before it starts.
    pub fn asking(&self) -> Option<&Task> {
        self.list.iter().find(|task| task.asks.is_some())
    }

    /// Task `id`'s progress and its line under its name, as it writes
    /// (an export's, `Kind::Export`) or fetches; `now` in ms from
    /// `timeOrigin`.
    pub fn set_progress(
        &mut self,
        id: TaskId,
        progress: Option<Progress>,
        reads: String,
        now: f64,
    ) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id)
            && (task.progress != progress || task.reads.as_deref() != Some(reads.as_str()))
        {
            task.progress = progress;
            task.reads = Some(reads);
            task.moved = Some(now);
            if let Some(silent) = self.silent.as_mut().filter(|silent| silent.id == id) {
                silent.still = false;
            }
            self.revision += 1;
        }
    }

    /// Task `id` has spilled `bytes` to the tab's memory, as DuckDB was last
    /// read: its line says so as it runs. The queue moves only where the
    /// line's words do, since it's read twice a second.
    pub fn set_spilled(&mut self, id: TaskId, bytes: u64) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id) {
            let was = std::mem::replace(&mut task.spilled, bytes);
            if spilling(was) != spilling(bytes) {
                self.revision += 1;
            }
        }
    }

    /// Task `id`, if it runs, has had no answer from DuckDB since it
    /// started, at `now` in ms from `timeOrigin`: counted once that is
    /// `long` ms (`crate::recovery::UNANSWERED_MS`). Its own line says so
    /// where nothing on it has moved for as long either. Whether it runs.
    pub fn set_silent(&mut self, id: TaskId, now: f64, long: f64) -> bool {
        let Some(task) = self.running().filter(|task| task.id == id) else {
            return false;
        };
        let Some(started) = task.started else {
            return false;
        };
        let silent = (now - started >= long).then(|| Silent {
            id,
            seconds: ((now - started) / 1000.0) as u32,
            // Saving is the browser's, not DuckDB's.
            still: !task.past_stop && now - task.moved.unwrap_or(started) >= long,
        });
        if silent.is_some() && self.silent != silent {
            self.silent = silent;
            self.revision += 1;
        }
        true
    }

    /// The task running that has long had no answer, and for how many
    /// seconds.
    pub fn silent(&self) -> Option<(&Task, u32)> {
        let silent = self.silent?;
        let task = self.running().filter(|task| task.id == silent.id)?;
        Some((task, silent.seconds))
    }

    /// The task whose own line says its silence, nothing on it moving, and
    /// the line.
    pub fn silence(&self) -> Option<(&Task, String)> {
        let (task, seconds) = self.silent()?;
        self.silent?.still.then(|| {
            let line = crate::recovery::words::silent(seconds, task.stopping);
            (task, line)
        })
    }

    /// Task `id`, running, is past its Stop (an export saving): its Stop
    /// isn't offered.
    pub fn past_stop(&mut self, id: TaskId) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id)
            && task.started.is_some()
            && !task.past_stop
        {
            task.past_stop = true;
            self.revision += 1;
        }
    }

    /// Task `id` builds `table`, which other views may read too.
    pub fn name_table(&mut self, id: TaskId, table: String) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id) {
            task.table = Some(table);
        }
    }

    /// Task `id` is view `view`'s from now on: its own view no longer reads
    /// what it builds, and `view` does. Its place in the queue is kept.
    pub fn hand_over(&mut self, id: TaskId, view: ViewId) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id)
            && task.view != view
        {
            task.view = view;
            self.revision += 1;
        }
    }

    /// Whether the waiting task at `at` may start: not asking, nor behind
    /// one of its own view's that is.
    fn ready(&self, at: usize) -> bool {
        let task = &self.list[at];
        task.asks.is_none()
            && !self.list[..at]
                .iter()
                .any(|before| before.asks.is_some() && before.view == task.view)
    }

    /// What the shown view has to start among `shown`, its waiting tasks.
    fn shown_next(&self, shown: &[TaskId]) -> ShownNext {
        for (at, task) in self.list.iter().enumerate() {
            if !shown.contains(&task.id) {
                continue;
            }
            if task.kind == Kind::Export {
                return ShownNext::Export;
            }
            if self.ready(at) {
                return ShownNext::Build(at);
            }
        }
        ShownNext::None
    }

    /// Whether a sort the shown view is about to queue is the next to
    /// start: none of its waiting tasks (`shown`) goes ahead of it, so a
    /// build of another view started now would be one it waits out.
    pub fn waits_for_shown(&self, shown: &[TaskId]) -> bool {
        matches!(self.shown_next(shown), ShownNext::None)
    }

    /// The task to start, if none is running and one is waiting that
    /// isn't asking, nor behind one of its own view's that is (an export
    /// never writes ahead of the filter it waits on): the first build among
    /// `shown`, the tasks the shown view waits for, else the first of any.
    /// An export among `shown` keeps its turn, and those of `shown` asked
    /// after it wait behind it. It's running from `now`, first in the list.
    pub fn start_next(&mut self, now: f64, shown: &[TaskId]) -> Option<TaskId> {
        if self.list.first()?.started.is_some() {
            return None;
        }
        let at = match self.shown_next(shown) {
            ShownNext::Build(at) => at,
            ShownNext::Export | ShownNext::None => {
                (0..self.list.len()).find(|&at| self.ready(at))?
            }
        };
        let mut task = self.list.remove(at);
        task.started = Some(now);
        let id = task.id;
        self.list.insert(0, task);
        self.revision += 1;
        Some(id)
    }

    /// Task `id`, just started, waits again at the back: an export whose
    /// view has a build asked after it, whose rows it writes.
    pub fn to_back(&mut self, id: TaskId) {
        if let Some(at) = self.list.iter().position(|task| task.id == id) {
            let mut task = self.list.remove(at);
            task.started = None;
            self.list.push(task);
            self.revision += 1;
        }
    }

    /// The task running.
    pub fn running(&self) -> Option<&Task> {
        self.list.first().filter(|task| task.started.is_some())
    }

    /// Task `id`'s estimated peak is `estimate` now: a pivot's, known once
    /// its values are read.
    pub fn set_estimate(&mut self, id: TaskId, estimate: u64) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id) {
            task.estimate = estimate;
            self.revision += 1;
        }
    }

    pub fn get(&self, id: TaskId) -> Option<&Task> {
        self.list.iter().find(|task| task.id == id)
    }

    /// Task `id` is done, or stopped: it leaves the queue. Whether it was
    /// in it (a task stopped since answers into nothing).
    pub fn remove(&mut self, id: TaskId) -> Option<Task> {
        let at = self.list.iter().position(|task| task.id == id)?;
        self.revision += 1;
        Some(self.list.remove(at))
    }

    /// Every task for view `view`, which closed: they leave, the running
    /// one among them for the workbench to cancel, but one the engine is
    /// building, which stays, stopping.
    pub fn remove_view(&mut self, view: ViewId) -> Vec<Task> {
        self.take_where(|task| task.view == view)
    }

    /// Every task: the file closed. One the engine is building stays,
    /// stopping: the next file's first build waits for it.
    pub fn clear(&mut self) -> Vec<Task> {
        self.take_where(|_| true)
    }

    /// Task `id`, running, was stopped: it stays, stopping, until the
    /// workbench removes it.
    pub fn stop(&mut self, id: TaskId) {
        if let Some(task) = self.list.iter_mut().find(|task| task.id == id)
            && task.started.is_some()
            && !task.stopping
        {
            task.stopping = true;
            self.revision += 1;
        }
    }

    /// The tasks `gone` picks, taken out, but a running one the engine is
    /// building, marked stopping.
    fn take_where(&mut self, gone: impl Fn(&Task) -> bool) -> Vec<Task> {
        let before = self.list.len();
        let mut taken = Vec::new();
        let mut kept = Vec::new();
        let mut marked = false;
        for mut task in std::mem::take(&mut self.list) {
            if !gone(&task) {
                kept.push(task);
            } else if task.kind.holds_turn() && task.started.is_some() {
                // An export past its Stop goes on to its end, not stopping.
                if !task.past_stop {
                    marked |= !task.stopping;
                    task.stopping = true;
                }
                kept.push(task);
            } else {
                taken.push(task);
            }
        }
        self.list = kept;
        if self.list.len() != before || marked {
            self.revision += 1;
        }
        taken
    }

    /// The tasks, the running one first.
    pub fn list(&self) -> &[Task] {
        &self.list
    }

    /// The task making view `view`'s rows, if one is.
    pub fn making(&self, view: ViewId) -> Option<&Task> {
        self.list
            .iter()
            .find(|task| task.view == view && task.kind.makes_rows() && !task.stopping)
    }

    /// Whether task `id` runs after a build of view `view`'s filter or sort,
    /// so it was asked over the rows that build makes. One not in the queue
    /// comes after any.
    pub fn follows_build(&self, id: Option<TaskId>, view: ViewId) -> bool {
        self.list
            .iter()
            .take_while(|task| Some(task.id) != id)
            .any(|task| task.view == view && task.kind.engine_built() && !task.stopping)
    }

    /// Moves whenever the queue does: the frame's copy is compared by it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The facts and the head as the frame carries them, written again
    /// only when the queue has moved.
    pub fn written(&self) -> Written {
        if let Some((revision, written)) = &*self.written.borrow()
            && *revision == self.revision
        {
            return written.clone();
        }
        let written = Written {
            facts: self.facts().into(),
            head: self.head().into(),
        };
        *self.written.borrow_mut() = Some((self.revision, written.clone()));
        written
    }

    /// Each task as the page reads it.
    pub fn facts(&self) -> Vec<TaskFacts> {
        let running = self.running().map(|task| {
            if task.stopping {
                format!("{} to stop", task.noun)
            } else {
                task.noun.clone()
            }
        });
        let silence = self.silence().map(|(task, line)| (task.id, line));
        self.list
            .iter()
            .map(|task| TaskFacts {
                id: task.id,
                kind: task.kind,
                view: task.view,
                label: task.label.clone(),
                rows: task.rows,
                estimate: task.estimate,
                running: task.started.is_some(),
                started: task.started,
                waiting: match (&running, task.started) {
                    (_, Some(_)) => None,
                    _ if task.asks.is_some() => Some(ASKING.into()),
                    (Some(noun), None) => Some(format!("Waiting for {noun}.")),
                    (None, None) => Some("Waiting its turn.".into()),
                },
                reads: {
                    let line = match (&silence, &task.reads, &task.asks, task.stopping) {
                        (Some((id, line)), ..) if *id == task.id => line.clone(),
                        (_, _, _, true) => STOPPING.into(),
                        (_, _, Some(asks), false) => asks.line.clone(),
                        (_, Some(reads), None, false) => reads.clone(),
                        (_, None, None, false) => reads(task.kind, task.rows),
                    };
                    // A canceled one's spill goes with it.
                    match spilling(task.spilled) {
                        Some(spilling) if task.started.is_some() && !task.stopping => {
                            format!("{} · {spilling}", line.trim_end_matches('.'))
                        }
                        _ => line,
                    }
                },
                progress: task.progress.filter(|_| !task.stopping),
                asks: task.asks.as_ref().map(|asks| asks.button.clone()),
                asked: task.asks.as_ref().map(Asks::named),
                making: task.kind.makes_rows() && !task.stopping,
                stoppable: !task.stopping && !task.past_stop,
                stopping: task.stopping,
            })
            .collect()
    }

    /// The top bar's list's head: "1 running · 1 waiting, one at a time";
    /// empty with none.
    pub fn head(&self) -> String {
        let running = self
            .list
            .iter()
            .filter(|task| task.started.is_some())
            .count();
        let waiting = self.list.len() - running;
        match (running, waiting) {
            (0, 0) => String::new(),
            (running, 0) => format!("{running} running"),
            (0, waiting) => format!("{waiting} waiting, one at a time"),
            (running, waiting) => format!("{running} running · {waiting} waiting, one at a time"),
        }
    }
}

/// What a task asking before it starts waits for.
const ASKING: &str = "Waiting for your press: it reads past the page of a file on another site.";

/// What a task that has spilled `bytes` says after what it reads; none under
/// a MiB (`docs/DECISIONS.md`, "Scope", 2026-12-29).
fn spilling(bytes: u64) -> Option<String> {
    const GIB: u64 = 1 << 30;
    let size = match bytes {
        0..crate::holds::MIB => return None,
        crate::holds::MIB..GIB => crate::holds::size_text(bytes),
        _ => crate::dataset::format_bytes(bytes),
    };
    Some(format!("using {size} more of the tab's memory"))
}

/// What a stopping task says in place of what it reads.
const STOPPING: &str = "Stopping: DuckDB is canceling it, and the next starts after.";

/// What a task reads, in the ring's line where how far it has read isn't
/// known (every task here: DuckDB tells nothing of a query's progress;
/// `docs/DECISIONS.md`, "Scope", 2026-11-29).
fn reads(kind: Kind, rows: Option<u64>) -> String {
    let count = |rows: u64| {
        let unit = if rows == 1 { "row" } else { "rows" };
        format!("{} {unit}", crate::dataset::format_count(rows))
    };
    match (kind, rows) {
        (Kind::Group, Some(rows)) => {
            format!("Reads the {} in view; the groups open here.", count(rows))
        }
        (Kind::Group, None) => "Reads every row in view; the groups open here.".into(),
        (Kind::AllRows, Some(rows)) => format!(
            "Reads the file's {}; every group's rows open here.",
            count(rows)
        ),
        (Kind::AllRows, None) => {
            "Reads every row of the file; every group's rows open here.".into()
        }
        (Kind::Duplicates, Some(rows)) => format!(
            "Reads the {} in view; the values that repeat open here.",
            count(rows)
        ),
        (Kind::Duplicates, None) => {
            "Reads every row in view; the values that repeat open here.".into()
        }
        (Kind::Sort, Some(rows)) => {
            format!("Copies the {} in view in its order.", count(rows))
        }
        (Kind::Sort, None) => "Copies every row in view in its order.".into(),
        (Kind::Filter, Some(rows)) => {
            format!("Reads the {} for the ones it keeps.", count(rows))
        }
        (Kind::Filter, None) => "Reads every row for the ones it keeps.".into(),
        (Kind::Totals, Some(rows)) => {
            format!(
                "Reads the {} in view; the totals row fills here.",
                count(rows)
            )
        }
        (Kind::Totals, None) => "Reads every row in view; the totals row fills here.".into(),
        // Its own line is set as it's asked (`Tasks::set_progress`).
        (Kind::Export, Some(rows)) => format!("Writes the {} in view.", count(rows)),
        (Kind::Export, None) => "Writes every row in view.".into(),
    }
}

/// A task as the page draws it (`web/src/frame/state.ts`, `TaskFacts`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFacts {
    pub id: TaskId,
    pub kind: Kind,
    pub view: ViewId,
    pub label: String,
    /// The rows it reads, where they're known: "of 71,431 rows".
    pub rows: Option<u64>,
    /// Its estimated peak in DuckDB's memory, in bytes: what its admission
    /// counts (`crate::peak`).
    pub estimate: u64,
    pub running: bool,
    /// ms from `timeOrigin` it started: the component draws nothing under
    /// about 0.4 s.
    pub started: Option<f64>,
    /// What a waiting task waits for.
    pub waiting: Option<String>,
    /// What it reads, under its name: "Reads the 71,431 rows in view; the
    /// groups open here."
    pub reads: String,
    /// It makes its view's rows: the view's haze is its (a sort or a
    /// filter has none: the view isn't new).
    pub making: bool,
    /// Its Stop does something.
    pub stoppable: bool,
    /// Stopped while the engine builds it: it holds the queue until
    /// DuckDB answers its cancel, with no Stop and no view of its own.
    pub stopping: bool,
    /// An export's bytes written of its bar's whole: the bar in place of
    /// the ring. None for every other task, and for an export built in
    /// DuckDB's memory.
    pub progress: Option<Progress>,
    /// The press that lets a task asking before it starts go ("Read 318
    /// MB"); none for any other.
    pub asks: Option<String>,
    /// What that press names (`App.task_allow`).
    pub asked: Option<AskRef>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_drawing_an_ask_asked_again_says_the_new_one() {
        let asks = |ask, bytes| Asks {
            ask,
            bytes,
            line: "This filter reads e whole.".into(),
            button: "Read about 74 MB".into(),
        };
        // The same task asked again under a new id: said again, so its
        // press names ask 9, not 5.
        assert!(notice_says(Some(&asks(5, 74)), &asks(9, 74), false));
        // Or for other bytes under its id.
        assert!(notice_says(Some(&asks(5, 74)), &asks(5, 80), false));
        // The ask it draws: nothing to say.
        assert!(!notice_says(Some(&asks(5, 74)), &asks(5, 74), false));
        // A notice said over it keeps its place; a new asker is said.
        assert!(!notice_says(None, &asks(9, 74), false));
        assert!(notice_says(None, &asks(9, 74), true));
    }

    fn add(tasks: &mut Tasks, kind: Kind, view: ViewId, noun: &str) -> (TaskId, Option<TaskId>) {
        tasks.add(
            kind,
            view,
            format!("Grouping {noun}"),
            format!("the grouping {noun}"),
            Some(10),
            0,
        )
    }

    #[test]
    fn one_runs_and_the_next_waits() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Group, 1, "by orbit");
        let (b, _) = add(&mut tasks, Kind::Group, 2, "by owner");
        assert_eq!(tasks.start_next(5.0, &[]), Some(a));
        // One at a time: nothing else starts while it runs.
        assert_eq!(tasks.start_next(6.0, &[]), None);
        let facts = tasks.facts();
        assert!(facts[0].running && facts[0].started == Some(5.0));
        assert_eq!(
            facts[1].waiting.as_deref(),
            Some("Waiting for the grouping by orbit.")
        );
        assert!(!facts[1].running);
        // Done: the next starts.
        assert!(tasks.remove(a).is_some());
        assert_eq!(tasks.start_next(7.0, &[]), Some(b));
        assert_eq!(tasks.running().map(|task| task.id), Some(b));
        // A task stopped since answers into nothing.
        assert!(tasks.remove(a).is_none());
        assert!(tasks.remove(b).is_some());
        assert_eq!(tasks.start_next(8.0, &[]), None);
    }

    #[test]
    fn an_export_follows_only_a_build_of_its_view_asked_before_it() {
        let mut tasks = Tasks::default();
        add(&mut tasks, Kind::Sort, 2, "by mass");
        let (export, _) = add(&mut tasks, Kind::Export, 1, "a.csv");
        assert!(!tasks.follows_build(Some(export), 1));
        // Another view's build is ahead of it, its own behind.
        add(&mut tasks, Kind::Sort, 1, "by name");
        assert!(!tasks.follows_build(Some(export), 1));
        let (later, _) = add(&mut tasks, Kind::Export, 1, "b.csv");
        assert!(tasks.follows_build(Some(later), 1));
        assert!(tasks.follows_build(None, 1));
        assert!(!tasks.follows_build(None, 3));
    }

    #[test]
    fn a_shared_build_is_handed_over_not_replaced() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Sort, 1, "by H");
        tasks.name_table(a, "f1_w1_v0".into());
        tasks.start_next(1.0, &[]);
        assert_eq!(tasks.get(a).unwrap().table.as_deref(), Some("f1_w1_v0"));
        // View 1 re-sorted while view 2 reads its copy: the copy's task is
        // view 2's, still running, and view 1's next sort is its own.
        let revision = tasks.revision();
        tasks.hand_over(a, 2);
        assert!(tasks.revision() > revision);
        let (b, replaced) = add(&mut tasks, Kind::Sort, 1, "by name");
        assert_eq!(replaced, None);
        let a = tasks.get(a).unwrap();
        assert!((a.view, a.started.is_some(), a.stopping) == (2, true, false));
        assert_eq!(tasks.list()[1].id, b);
        // Closing view 1 leaves view 2's.
        assert_eq!(tasks.remove_view(1).len(), 1);
        assert_eq!(tasks.list().len(), 1);
    }

    #[test]
    fn the_latest_step_in_a_view_wins() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Duplicates, 0, "of name");
        tasks.start_next(1.0, &[]);
        let (b, replaced) = add(&mut tasks, Kind::Duplicates, 0, "of owner");
        assert_eq!(replaced, Some(a));
        assert_eq!(tasks.list().len(), 1);
        // The replaced one was running: the new one starts.
        assert_eq!(tasks.start_next(2.0, &[]), Some(b));
        // Another kind in the same view waits its turn.
        let (_, replaced) = add(&mut tasks, Kind::Group, 0, "by orbit");
        assert_eq!(replaced, None);
        assert_eq!(tasks.list().len(), 2);
    }

    #[test]
    fn closing_a_view_or_the_file_stops_its_tasks() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Group, 1, "by orbit");
        let (b, _) = add(&mut tasks, Kind::AllRows, 2, "rows of by orbit");
        let (c, _) = add(&mut tasks, Kind::Group, 3, "by owner");
        tasks.start_next(0.0, &[]);
        let revision = tasks.revision();
        let gone = tasks.remove_view(1);
        assert_eq!(gone.iter().map(|task| task.id).collect::<Vec<_>>(), [a]);
        assert!(
            gone[0].started.is_some(),
            "the running one, for the workbench to cancel"
        );
        assert!(tasks.revision() > revision);
        assert_eq!(tasks.making(2).map(|task| task.id), Some(b));
        assert_eq!(tasks.start_next(1.0, &[]), Some(b));
        let gone = tasks.clear();
        assert_eq!(gone.iter().map(|task| task.id).collect::<Vec<_>>(), [b, c]);
        assert!(tasks.list().is_empty());
        assert!(tasks.remove_view(9).is_empty());
    }

    #[test]
    fn the_facts_read_as_the_page_reads_them() {
        let mut tasks = Tasks::default();
        add(&mut tasks, Kind::AllRows, 4, "x");
        let json = serde_json::to_value(tasks.facts()).unwrap();
        assert_eq!(json[0]["kind"], "allRows");
        assert_eq!(json[0]["waiting"], "Waiting its turn.");
        assert_eq!(json[0]["rows"], 10);
        assert_eq!(
            json[0]["reads"],
            "Reads the file's 10 rows; every group's rows open here."
        );
    }

    #[test]
    fn the_list_says_how_many_run_and_wait() {
        let mut tasks = Tasks::default();
        assert_eq!(tasks.head(), "");
        add(&mut tasks, Kind::Group, 1, "by orbit");
        assert_eq!(tasks.head(), "1 waiting, one at a time");
        tasks.start_next(0.0, &[]);
        assert_eq!(tasks.head(), "1 running");
        add(&mut tasks, Kind::Group, 2, "by owner");
        assert_eq!(tasks.head(), "1 running · 1 waiting, one at a time");
        // The frame's copy is the same allocation until the queue moves.
        let first = tasks.written();
        assert!(std::rc::Rc::ptr_eq(&first.facts, &tasks.written().facts));
        tasks.start_next(1.0, &[]);
        assert!(std::rc::Rc::ptr_eq(&first.facts, &tasks.written().facts));
        add(&mut tasks, Kind::Group, 3, "by country");
        assert!(!std::rc::Rc::ptr_eq(&first.facts, &tasks.written().facts));
        assert_eq!(
            &*tasks.written().head,
            "1 running · 2 waiting, one at a time"
        );
        assert_eq!(
            reads(Kind::Group, Some(71_431)),
            "Reads the 71,431 rows in view; the groups open here."
        );
        assert_eq!(
            reads(Kind::Duplicates, None),
            "Reads every row in view; the values that repeat open here."
        );
    }

    #[test]
    fn sorts_and_filters_take_turns_with_the_rest() {
        let mut tasks = Tasks::default();
        let sort = |tasks: &mut Tasks, view, column: &str| {
            tasks.add(
                Kind::Sort,
                view,
                format!("Sorting by {column}"),
                format!("the sort by {column}"),
                Some(4_700_000),
                2 << 30,
            )
        };
        // A grouping and a sort asked together: one runs, one waits.
        let (group, _) = add(&mut tasks, Kind::Group, 1, "by orbit");
        let (first, _) = sort(&mut tasks, 0, "H");
        assert_eq!(tasks.start_next(0.0, &[]), Some(group));
        assert_eq!(tasks.start_next(0.0, &[]), None);
        let facts = tasks.facts();
        assert!(facts[0].running && facts[0].making);
        assert_eq!(
            facts[1].waiting.as_deref(),
            Some("Waiting for the grouping by orbit.")
        );
        assert!(!facts[1].making && facts[1].stoppable);
        assert_eq!(
            facts[1].reads,
            "Copies the 4,700,000 rows in view in its order."
        );
        // A view's sort doesn't make its rows: it reads on meanwhile.
        assert!(tasks.making(0).is_none());
        assert_eq!(tasks.making(1).map(|task| task.id), Some(group));
        // Sorted again while it waits: the latest wins.
        let (second, replaced) = sort(&mut tasks, 0, "e");
        assert_eq!(replaced, Some(first));
        // A filter's index in the same view waits too, with its Stop.
        let (filter, replaced) = tasks.add(
            Kind::Filter,
            0,
            "Filtering All rows".into(),
            "the filter of All rows".into(),
            None,
            0,
        );
        assert_eq!(replaced, None);
        assert!(tasks.facts()[2].stoppable);
        assert_eq!(tasks.head(), "1 running · 2 waiting, one at a time");
        tasks.remove(group);
        assert_eq!(tasks.start_next(1.0, &[]), Some(second));
        tasks.remove(second);
        assert_eq!(tasks.start_next(2.0, &[]), Some(filter));
        let json = serde_json::to_value(tasks.facts()).unwrap();
        assert_eq!(json[0]["kind"], "filter");
        assert_eq!(json[0]["making"], false);
        assert_eq!(json[0]["estimate"], 0);
    }

    #[test]
    fn a_totals_read_makes_no_rows_and_keeps_its_place_until_canceled() {
        let mut tasks = Tasks::default();
        let totals = |tasks: &mut Tasks, view| {
            tasks.add(
                Kind::Totals,
                view,
                "Totals of by country".into(),
                "the totals of by country".into(),
                Some(10),
                0,
            )
        };
        let (first, _) = totals(&mut tasks, 1);
        assert!(tasks.making(1).is_none(), "its view reads on meanwhile");
        assert_eq!(tasks.start_next(0.0, &[]), Some(first));
        let facts = tasks.facts();
        assert!(!facts[0].making && facts[0].stoppable);
        assert_eq!(
            facts[0].reads,
            "Reads the 10 rows in view; the totals row fills here."
        );
        // A filter's totals replace it: it stays, stopping, until DuckDB
        // answers its cancel, and the next waits.
        let (second, replaced) = totals(&mut tasks, 1);
        assert_eq!(replaced, None);
        assert!(tasks.get(first).is_some_and(|task| task.stopping));
        assert_eq!(tasks.start_next(1.0, &[]), None);
        assert!(tasks.remove(first).is_some());
        assert_eq!(tasks.start_next(2.0, &[]), Some(second));
        // Its Stop marks it; closing its view leaves it stopping too.
        tasks.stop(second);
        assert!(tasks.get(second).is_some_and(|task| task.stopping));
        assert!(tasks.remove_view(1).is_empty());
        assert_eq!(tasks.list().len(), 1);
        // A waiting one goes at once.
        let (third, _) = totals(&mut tasks, 2);
        assert_eq!(
            tasks
                .remove_view(2)
                .iter()
                .map(|task| task.id)
                .collect::<Vec<_>>(),
            [third]
        );
    }

    #[test]
    fn the_shown_views_builds_start_first_and_an_export_keeps_its_turn() {
        let mut tasks = Tasks::default();
        let (running, _) = add(&mut tasks, Kind::Group, 1, "by orbit");
        assert_eq!(tasks.start_next(0.0, &[]), Some(running));
        // View 1's and view 2's, then the shown view 3's: its filter, its
        // export, and a sort asked after it.
        let (left, _) = add(&mut tasks, Kind::Sort, 1, "by size");
        let (written, _) = add(&mut tasks, Kind::Export, 2, "as CSV");
        let (filter, _) = add(&mut tasks, Kind::Filter, 3, "by size");
        let (export, _) = add(&mut tasks, Kind::Export, 3, "as CSV");
        let (sort, _) = add(&mut tasks, Kind::Sort, 3, "by size");
        let shown = [filter, export, sort];
        // The one running is never interrupted.
        assert_eq!(tasks.start_next(1.0, &shown), None);
        let mut started = Vec::new();
        let mut last = running;
        for now in 2..7 {
            tasks.remove(last);
            last = tasks.start_next(f64::from(now), &shown).unwrap();
            started.push(last);
        }
        // The sort never passes its own view's export, whose rows it would
        // change; it passes another view's.
        assert_eq!(started, [filter, left, written, export, sort]);
        let (other, _) = add(&mut tasks, Kind::Export, 2, "as CSV");
        let (next, _) = add(&mut tasks, Kind::Sort, 3, "by name");
        tasks.remove(last);
        assert_eq!(tasks.start_next(7.0, &[next]), Some(next));
        tasks.remove(next);
        assert_eq!(tasks.start_next(8.0, &[]), Some(other));
    }

    /// A sort the shown view is about to queue holds other views' builds
    /// back, but where a task of its own goes ahead of it anyway.
    #[test]
    fn a_sort_about_to_queue_waits_behind_its_own_views_tasks_alone() {
        let mut tasks = Tasks::default();
        assert!(tasks.waits_for_shown(&[]));
        let (left, _) = add(&mut tasks, Kind::Sort, 1, "by size");
        assert!(tasks.waits_for_shown(&[]), "another view's: {left:?}");
        let (filter, _) = add(&mut tasks, Kind::Filter, 3, "by size");
        assert!(!tasks.waits_for_shown(&[filter]));
        tasks.remove(filter);
        let (export, _) = add(&mut tasks, Kind::Export, 3, "as CSV");
        assert!(!tasks.waits_for_shown(&[export]), "it keeps its turn");
    }

    #[test]
    fn a_shown_views_build_asking_or_behind_one_that_asks_isnt_started_first() {
        let mut tasks = Tasks::default();
        let (left, _) = add(&mut tasks, Kind::Sort, 1, "by size");
        let (filter, _) = add(&mut tasks, Kind::Filter, 2, "by size");
        let (sort, _) = add(&mut tasks, Kind::Sort, 2, "by size");
        let asks = Asks {
            ask: 1,
            bytes: 318_000_000,
            line: "This filter reads size whole: 318 MB from example.com.".into(),
            button: "Read 318 MB".into(),
        };
        tasks.ask(filter, asks);
        let shown = [filter, sort];
        assert_eq!(tasks.start_next(0.0, &shown), Some(left));
        tasks.remove(left);
        assert_eq!(tasks.start_next(1.0, &shown), None);
        assert!(tasks.allow(filter));
        assert_eq!(tasks.start_next(2.0, &shown), Some(filter));
    }

    #[test]
    fn a_totals_read_queued_for_a_parked_view_runs_at_its_turn_and_stores_nothing() {
        let mut tasks = Tasks::default();
        // View 1's totals queued behind view 1's sort; view 2's sort after
        // them. None of them is the shown view's: in the order asked.
        let (sort, _) = tasks.add(
            Kind::Sort,
            1,
            "Sorting by H".into(),
            "the sort by H".into(),
            Some(10),
            0,
        );
        let (totals, _) = tasks.add(
            Kind::Totals,
            1,
            "Totals of by country".into(),
            "the totals of by country".into(),
            Some(10),
            0,
        );
        let (other, _) = tasks.add(
            Kind::Sort,
            2,
            "Sorting by a".into(),
            "the sort by a".into(),
            Some(10),
            0,
        );
        assert_eq!(tasks.start_next(0.0, &[]), Some(sort));
        assert!(tasks.remove(sort).is_some());
        assert_eq!(
            tasks.start_next(1.0, &[]),
            Some(totals),
            "parked, it runs on"
        );
        assert!(tasks.remove(totals).is_some());
        assert_eq!(tasks.start_next(2.0, &[]), Some(other));
        // What DuckDB holds counts every build's table but the totals'.
        assert!(!Kind::Totals.stores());
        for kind in [
            Kind::Group,
            Kind::AllRows,
            Kind::Duplicates,
            Kind::Sort,
            Kind::Filter,
        ] {
            assert!(kind.stores(), "{kind:?}");
        }
    }

    #[test]
    fn a_build_the_engine_runs_stays_stopping_until_removed() {
        let mut tasks = Tasks::default();
        let sort = |tasks: &mut Tasks, view, column: &str| {
            tasks.add(
                Kind::Sort,
                view,
                format!("Sorting by {column}"),
                format!("the sort by {column}"),
                Some(10),
                0,
            )
        };
        let (first, _) = sort(&mut tasks, 0, "H");
        assert_eq!(tasks.start_next(0.0, &[]), Some(first));
        // Re-sorted while it builds: it stays, stopping, and holds the
        // queue; the workbench has nothing to cancel (the engine did).
        let (second, replaced) = sort(&mut tasks, 0, "e");
        assert_eq!(replaced, None);
        assert_eq!(tasks.start_next(1.0, &[]), None);
        let facts = tasks.facts();
        assert!(facts[0].running && facts[0].stopping && !facts[0].stoppable);
        assert_eq!(
            facts[1].waiting.as_deref(),
            Some("Waiting for the sort by H to stop.")
        );
        assert_eq!(tasks.head(), "1 running · 1 waiting, one at a time");
        // A third re-sort replaces the waiting one, never the stopping.
        let (third, replaced) = sort(&mut tasks, 0, "a");
        assert_eq!(replaced, Some(second));
        // Its turn ended: removed, the next starts.
        assert!(tasks.remove(first).is_some());
        assert_eq!(tasks.start_next(2.0, &[]), Some(third));
        // Its view closed, or the file: it stays, stopping; a waiting one
        // and a grouping go.
        let (group, _) = add(&mut tasks, Kind::Group, 0, "by orbit");
        let gone = tasks.remove_view(0);
        assert_eq!(gone.iter().map(|task| task.id).collect::<Vec<_>>(), [group]);
        assert!(tasks.get(third).is_some_and(|task| task.stopping));
        assert!(tasks.clear().is_empty());
        assert_eq!(tasks.list().len(), 1);
        // A Stop marks a running one; a waiting one isn't marked.
        let mut tasks = Tasks::default();
        let (a, _) = sort(&mut tasks, 1, "H");
        let (b, _) = sort(&mut tasks, 2, "H");
        tasks.start_next(0.0, &[]);
        tasks.stop(b);
        tasks.stop(a);
        assert!(tasks.get(a).is_some_and(|task| task.stopping));
        assert!(tasks.get(b).is_some_and(|task| !task.stopping));
    }

    #[test]
    fn a_task_long_unanswered_says_so_on_its_own_line() {
        const LONG: f64 = 60_000.0;
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Sort, 1, "the sort by mass");
        let (b, _) = add(&mut tasks, Kind::Sort, 2, "the sort by name");
        // One that waits has asked DuckDB nothing.
        assert!(!tasks.set_silent(a, 60_000.0, LONG));
        tasks.start_next(1_000.0, &[]);
        let before = tasks.revision();
        assert!(!tasks.set_silent(b, 61_000.0, LONG));
        assert!(tasks.set_silent(a, 60_999.0, LONG), "it runs");
        assert!(tasks.silent().is_none(), "not long yet");
        assert_eq!(tasks.revision(), before);
        tasks.set_silent(a, 61_000.0, LONG);
        assert!(
            tasks.revision() > before,
            "the page's copy is written again"
        );
        let said = tasks.revision();
        tasks.set_silent(a, 61_400.0, LONG);
        assert_eq!(tasks.revision(), said, "the same second says nothing new");
        assert_eq!(
            tasks.silent().map(|(task, for_)| (task.id, for_)),
            Some((a, 60))
        );
        assert_eq!(tasks.silence().map(|(task, _)| task.id), Some(a));
        let facts = tasks.facts();
        assert!(
            facts[0]
                .reads
                .starts_with("No answer from DuckDB for 60 s.")
        );
        assert!(facts[1].reads.starts_with("Copies the 10 rows"));
        // Stopped, and still nothing.
        tasks.stop(a);
        assert!(tasks.facts()[0].reads.starts_with("Stopped, and DuckDB"));
        // The next one's silence is its own.
        tasks.remove(a);
        tasks.start_next(70_000.0, &[]);
        assert!(tasks.silent().is_none() && tasks.silence().is_none());
        assert!(tasks.facts()[0].reads.starts_with("Copies the 10 rows"));
    }

    #[test]
    fn a_task_that_spills_says_so_after_what_it_reads() {
        const MIB: u64 = 1 << 20;
        let line = |tasks: &Tasks, at: usize| tasks.facts()[at].reads.clone();
        let mut tasks = Tasks::default();
        let (group, _) = add(&mut tasks, Kind::Group, 1, "the grouping by key");
        let (export, _) = add(&mut tasks, Kind::Export, 2, "the export of x.csv");
        let whole = "Reads the 10 rows in view; the groups open here.";
        tasks.start_next(0.0, &[]);
        let before = tasks.revision();
        tasks.set_spilled(group, MIB - 1);
        assert_eq!(
            (line(&tasks, 0).as_str(), tasks.revision()),
            (whole, before)
        );
        tasks.set_spilled(group, 812 * MIB);
        assert_eq!(
            line(&tasks, 0),
            "Reads the 10 rows in view; the groups open here · using 812 MiB more of the tab's memory"
        );
        tasks.set_spilled(group, 1229 * MIB);
        assert!(line(&tasks, 0).ends_with(" · using 1.2 GiB more of the tab's memory"));
        // The page's copy is written again only for other words.
        let said = tasks.revision();
        assert!(said > before);
        tasks.set_spilled(group, 1230 * MIB);
        assert_eq!(tasks.revision(), said);
        // Long unanswered, both are said; stopping, neither.
        tasks.set_silent(group, 60_000.0, 60_000.0);
        let silent = line(&tasks, 0);
        assert!(silent.starts_with("No answer from DuckDB for 60 s."));
        assert!(silent.ends_with("Engine tab · using 1.2 GiB more of the tab's memory"));
        tasks.remove(group);
        // An export's own line is kept, and one that waits has spilled
        // nothing.
        tasks.set_spilled(export, 5 * MIB);
        assert_eq!(line(&tasks, 0), "Writes the 10 rows in view.");
        tasks.start_next(70_000.0, &[]);
        tasks.set_progress(export, None, "3.4 of about 8 MB".into(), 70_500.0);
        assert_eq!(
            line(&tasks, 0),
            "3.4 of about 8 MB · using 5 MiB more of the tab's memory"
        );
        tasks.stop(export);
        assert_eq!(line(&tasks, 0), STOPPING);
    }

    #[test]
    fn a_line_that_moves_speaks_for_a_silent_task_until_it_stops_moving() {
        const LONG: f64 = 60_000.0;
        let line = |tasks: &Tasks| tasks.facts()[0].reads.clone();
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Export, 1, "the export of x.csv");
        tasks.start_next(0.0, &[]);
        tasks.set_progress(a, None, "3 MB so far".into(), 50_000.0);
        tasks.set_silent(a, 60_000.0, LONG);
        assert_eq!(line(&tasks), "3 MB so far");
        assert!(tasks.silent().is_some(), "the Engine tab says it");
        assert!(tasks.silence().is_none());
        // The same line again is no move.
        tasks.set_progress(a, None, "3 MB so far".into(), 100_000.0);
        tasks.set_silent(a, 109_000.0, LONG);
        assert_eq!(line(&tasks), "3 MB so far");
        tasks.set_silent(a, 110_000.0, LONG);
        assert!(line(&tasks).starts_with("No answer from DuckDB for 110 s."));
        // It moves again: its line is back at once.
        tasks.set_progress(a, None, "4 MB so far".into(), 110_500.0);
        assert_eq!(line(&tasks), "4 MB so far");
        // Saving, it waits for the browser, not DuckDB.
        tasks.past_stop(a);
        tasks.set_silent(a, 300_000.0, LONG);
        assert_eq!(line(&tasks), "4 MB so far");
    }

    #[test]
    fn a_task_asking_first_waits_for_its_press_and_the_rest_go_ahead() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Filter, 1, "by size");
        let (b, _) = add(&mut tasks, Kind::Group, 2, "by orbit");
        tasks.ask(
            a,
            Asks {
                ask: 0,
                bytes: 318_000_000,
                line: "This filter reads size whole: 318 MB from example.com.".into(),
                button: "Read 318 MB".into(),
            },
        );
        assert_eq!(tasks.asking().map(|task| task.id), Some(a));
        let facts = tasks.facts();
        assert_eq!(facts[0].asks.as_deref(), Some("Read 318 MB"));
        assert_eq!(facts[0].waiting.as_deref(), Some(ASKING));
        assert_eq!(
            facts[0].reads,
            "This filter reads size whole: 318 MB from example.com."
        );
        assert_eq!(facts[1].asks, None);
        // The one behind it starts, and runs first in the list.
        assert_eq!(tasks.start_next(1.0, &[]), Some(b));
        assert_eq!(tasks.running().map(|task| task.id), Some(b));
        assert_eq!(tasks.list()[1].id, a);
        assert_eq!(tasks.start_next(2.0, &[]), None);
        // One of its own view's waits behind it.
        let (e, _) = add(&mut tasks, Kind::Export, 1, "as CSV");
        // Allowed, it waits its turn, and takes it once the running ends.
        assert!(tasks.allow(a));
        assert!(!tasks.allow(a));
        assert_eq!(tasks.asking(), None);
        assert_eq!(tasks.start_next(3.0, &[]), None);
        tasks.remove(b);
        assert_eq!(tasks.start_next(4.0, &[]), Some(a));
        tasks.remove(a);
        assert_eq!(tasks.start_next(5.0, &[]), Some(e));
        // A running task is never asked.
        tasks.ask(
            e,
            Asks {
                ask: 0,
                bytes: 1,
                line: String::new(),
                button: String::new(),
            },
        );
        assert_eq!(tasks.asking(), None);
        // Alone and asking, nothing starts.
        let mut alone = Tasks::default();
        let (c, _) = add(&mut alone, Kind::Sort, 1, "by size");
        alone.ask(
            c,
            Asks {
                ask: 0,
                bytes: 1,
                line: String::new(),
                button: String::new(),
            },
        );
        assert_eq!(alone.start_next(1.0, &[]), None);
        assert_eq!(alone.head(), "1 waiting, one at a time");
        // Replaced by the latest step, its ask goes with it.
        let (d, replaced) = add(&mut alone, Kind::Sort, 1, "by name");
        assert_eq!(replaced, Some(c));
        assert_eq!(alone.asking(), None);
        assert_eq!(alone.start_next(2.0, &[]), Some(d));
    }

    #[test]
    fn a_task_started_asks_again_in_its_place_and_the_rest_go_ahead() {
        let mut tasks = Tasks::default();
        let (a, _) = add(&mut tasks, Kind::Export, 1, "as CSV");
        let (b, _) = add(&mut tasks, Kind::Group, 2, "by orbit");
        assert_eq!(tasks.start_next(1.0, &[]), Some(a));
        // Its figure at its turn passed what was allowed: it asks again.
        tasks.ask_again(
            a,
            Asks {
                ask: 7,
                bytes: 318_000_000,
                line: "This export reads every column: 318 MB from example.com.".into(),
                button: "Read 318 MB".into(),
            },
        );
        assert_eq!(tasks.running(), None);
        assert_eq!(tasks.asking().map(|task| task.id), Some(a));
        assert_eq!(tasks.start_next(2.0, &[]), Some(b));
        tasks.remove(b);
        assert_eq!(tasks.start_next(3.0, &[]), None);
        assert!(tasks.allow(a));
        assert_eq!(tasks.start_next(4.0, &[]), Some(a));
    }

    /// An export past DuckDB goes on to its end when its view or the file
    /// closes (`crate::export::machine`, Saving): kept, holding the queue,
    /// never listed as stopping; one still writing is.
    #[test]
    fn an_export_past_its_stop_is_not_stopped_by_a_close() {
        let mut tasks = Tasks::default();
        let (saving, _) = add(&mut tasks, Kind::Export, 0, "as CSV");
        assert_eq!(tasks.start_next(0.0, &[]), Some(saving));
        tasks.past_stop(saving);
        assert!(tasks.remove_view(0).is_empty());
        let facts = tasks.facts();
        assert!(!facts[0].stopping && !facts[0].stoppable);
        tasks.remove(saving);
        let (writing, _) = add(&mut tasks, Kind::Export, 0, "as CSV");
        assert_eq!(tasks.start_next(1.0, &[]), Some(writing));
        assert!(tasks.clear().is_empty());
        assert!(tasks.facts()[0].stopping);
    }

    #[test]
    fn an_export_is_never_replaced_and_shows_its_bytes() {
        let mut tasks = Tasks::default();
        let export = |tasks: &mut Tasks| {
            tasks.add(
                Kind::Export,
                0,
                "Writing gcat-all-rows.csv".into(),
                "the export of gcat-all-rows.csv".into(),
                Some(10),
                0,
            )
        };
        let (first, _) = export(&mut tasks);
        let (second, replaced) = export(&mut tasks);
        assert_eq!(replaced, None, "a second export of a view waits");
        assert_eq!(tasks.start_next(0.0, &[]), Some(first));
        assert!(tasks.making(0).is_none(), "its view's rows stay in use");
        assert!(Kind::Export.holds_turn() && !Kind::Export.stores());
        let revision = tasks.revision();
        tasks.set_progress(
            first,
            Some(Progress {
                done: 3_400_000,
                whole: 8_000_000,
            }),
            "Writes gcat-all-rows.csv · 3.4 of about 8 MB".into(),
            0.0,
        );
        assert!(tasks.revision() > revision);
        let facts = tasks.facts();
        assert_eq!(
            facts[0].reads,
            "Writes gcat-all-rows.csv · 3.4 of about 8 MB"
        );
        assert_eq!(facts[0].progress.map(|bar| bar.done), Some(3_400_000));
        assert_eq!(facts[1].progress, None);
        assert_eq!(facts[1].reads, "Writes the 10 rows in view.");
        assert_eq!(
            facts[1].waiting.as_deref(),
            Some("Waiting for the export of gcat-all-rows.csv.")
        );
        // The same progress again moves nothing.
        let revision = tasks.revision();
        tasks.set_progress(
            first,
            Some(Progress {
                done: 3_400_000,
                whole: 8_000_000,
            }),
            "Writes gcat-all-rows.csv · 3.4 of about 8 MB".into(),
            0.0,
        );
        assert_eq!(tasks.revision(), revision);
        // Past DuckDB, saving, it has no Stop, and still holds the queue;
        // one waiting is never past its Stop.
        assert!(tasks.facts()[0].stoppable);
        tasks.past_stop(second);
        tasks.past_stop(first);
        let facts = tasks.facts();
        assert!(!facts[0].stoppable && !facts[0].stopping && facts[1].stoppable);
        assert_eq!(tasks.start_next(0.5, &[]), None);
        // Stopped, it holds the queue until DuckDB answers, its bar gone.
        tasks.stop(first);
        assert_eq!(tasks.facts()[0].progress, None);
        assert_eq!(tasks.start_next(1.0, &[]), None);
        tasks.remove(first);
        assert_eq!(tasks.start_next(2.0, &[]), Some(second));
        let json = serde_json::to_value(tasks.facts()).unwrap();
        assert_eq!(json[0]["kind"], "export");
        // A build of its view asked after it: it waits behind it.
        tasks.remove(second);
        let (export, _) = export(&mut tasks);
        let (sort, _) = tasks.add(
            Kind::Sort,
            0,
            "Sorting by H".into(),
            "the sort by H".into(),
            Some(10),
            0,
        );
        assert_eq!(tasks.start_next(3.0, &[]), Some(export));
        tasks.to_back(export);
        assert_eq!(tasks.start_next(4.0, &[]), Some(sort));
        assert_eq!(tasks.list()[1].id, export);
        assert_eq!(tasks.list()[1].started, None);
    }
}
