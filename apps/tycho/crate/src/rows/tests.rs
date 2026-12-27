//! The machine's cases, each a named sequence over a fake log, controller,
//! and table that only carry its effects out ([`World`]). After every
//! event the world checks what must always hold ([`World::check`]).
//!
//! The first fourteen are the sequences the machine was built to get
//! right, each as what must hold after it; then the cells the owner
//! decided (`docs/DECISIONS.md`, "Scope", 2026-12-03), one each; then what
//! the model test found, each shortened to its fewest events; what the
//! browser runs found of a refusal's line and its fallback; the older
//! cells the model test found once its engine could stop; filters as a set
//! (`docs/DECISIONS.md`, "Scope", 2026-12-06); last, what a mutation run
//! found no case for (`perf/CLAUDE.md`, "Mutation testing, by hand").
//!
//! The engine stopped and started again, with the file's recovery above
//! the views: `tests/recovering.rs`.

use std::collections::BTreeSet;

use super::*;
use crate::filter::{Direction, Op, Values};

pub(super) fn filter(column: &str) -> Filter {
    Filter {
        column: column.into(),
        period: None,
        op: Op::NotNull,
        value: Values::None,
    }
}

pub(super) fn by(column: &str) -> SortView {
    SortView {
        column: column.into(),
        direction: Direction::Asc,
    }
}

fn rows(filters: &[&str], sort: Option<&str>) -> Rows {
    Rows {
        filters: filters.iter().map(|column| filter(column)).collect(),
        sort: sort.map(by),
    }
}

/// An entry's reply in the fake log.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Reply {
    /// Not written yet.
    None,
    Said(Said),
    Ended(End),
    /// A step the machine added.
    Added(Added),
    /// A stop's mark: an entry of no view (`rows/model/recovering.rs`).
    Mark,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Logged {
    pub(super) reply: Reply,
    /// None once it ended: no way back.
    pub(super) state: Option<Rows>,
    pub(super) from: Option<EntryId>,
    /// Times a step the machine added was written again.
    pub(super) rewritten: u32,
}

/// How the World's controller refuses a state ([`World::refuses`]).
const REFUSED: &str = "Couldn't go back: a column is gone.";

/// A line saying something was refused: a filter, a sort, a way back.
pub(super) fn refusal(notice: &Notice) -> bool {
    matches!(
        notice,
        Notice::CouldntFilter(_) | Notice::CouldntSort(_) | Notice::Back(_)
    )
}

/// The frame's line after `notice`, as the workbench keeps it: a refusal's
/// until the visitor's clear, "no row matches" until rows land.
pub(super) fn keep_line(line: &mut Option<Notice>, notice: &Notice) {
    match notice {
        Notice::Cleared if line.as_ref().is_some_and(refusal) => *line = None,
        Notice::Landed if *line == Some(Notice::NoRows) => *line = None,
        Notice::NoRows if line.is_none() => *line = Some(Notice::NoRows),
        Notice::Cleared | Notice::Landed | Notice::NoRows => {}
        refused => *line = Some(refused.clone()),
    }
}

/// The fake log carries out an effect on its entries: `log` every view's,
/// ids their indices, `current` the view's own.
pub(super) fn write(log: &mut Vec<Logged>, current: &mut Option<EntryId>, effect: &Effect) {
    match effect {
        Effect::Says { entry, said } => {
            log[*entry as usize].reply = Reply::Said(said.clone());
        }
        Effect::Ended { entry, how } => {
            let ended = &mut log[*entry as usize];
            ended.reply = Reply::Ended(how.clone());
            ended.state = None;
            // As `Log::ended`: every `from` and the current entry go
            // back past the entries with no state.
            let past = |log: &[Logged], mut at: Option<EntryId>| {
                while let Some(id) = at
                    && log[id as usize].state.is_none()
                {
                    at = log[id as usize].from;
                }
                at
            };
            for index in 0..log.len() {
                log[index].from = past(log, log[index].from);
            }
            *current = past(log, *current);
        }
        Effect::Rebased { entry, rows } => {
            log[*entry as usize].state = Some(rows.clone());
        }
        Effect::StepAdded {
            id,
            again,
            from,
            step,
            rows,
            ..
        } => {
            let from = match from {
                From::Current => *current,
                From::Before(entry) => log[*entry as usize].from,
            };
            if *again {
                let entry = &mut log[*id as usize];
                entry.reply = Reply::Added(step.clone());
                entry.rewritten += 1;
            } else {
                assert_eq!(*id as usize, log.len(), "the machine's id for its step");
                log.push(Logged {
                    reply: Reply::Added(step.clone()),
                    state: Some(rows.clone()),
                    from,
                    rewritten: 0,
                });
            }
            *current = Some(*id);
        }
        _ => {}
    }
}

/// The fake log, controller, table, and engine around one machine.
struct World {
    machine: Machine,
    /// Entry ids are indices.
    log: Vec<Logged>,
    current: Option<EntryId>,
    controller: Rows,
    /// What the table draws, and the index it reads.
    table: Rows,
    table_index: Option<JobId>,
    /// Jobs started and not ended.
    running: BTreeSet<JobId>,
    /// Every job started, with what it builds.
    started: Vec<Effect>,
    /// Indexes built and not dropped.
    tables: BTreeSet<JobId>,
    /// The lines said, but the clears.
    notices: Vec<Notice>,
    /// The frame's line.
    line: Option<Notice>,
    closed: bool,
    /// A state the controller would refuse to restore.
    refuses: Option<Rows>,
    /// The holder's ids: the jobs' counter is one for every machine.
    ids: Ids,
    /// The table draws rows: none since a `Forgotten`, until it takes
    /// some.
    drawn: bool,
    /// Every job and table the old engine had.
    forgotten: BTreeSet<JobId>,
}

impl World {
    /// A file just opened: entry 0, every row.
    fn file() -> Self {
        Self::around(
            Machine::file(0),
            vec![Logged {
                reply: Reply::Said(Said::Rows(None)),
                state: Some(Rows::default()),
                from: None,
                rewritten: 0,
            }],
            Some(0),
        )
    }

    /// A view opened with `rows`, then shown.
    fn view(conditioned: bool, making: bool, opening: Rows) -> Self {
        let mut world = Self::around(Machine::view(conditioned, making), Vec::new(), None);
        world.log.push(Logged {
            reply: Reply::None,
            state: Some(opening.clone()),
            from: None,
            rewritten: 0,
        });
        world.current = Some(0);
        world.controller = opening.clone();
        world.send(Event::Opened {
            entry: 0,
            rows: opening,
        });
        world.send(Event::Shown);
        world
    }

    fn around(machine: Machine, log: Vec<Logged>, current: Option<EntryId>) -> Self {
        Self {
            machine,
            log,
            current,
            controller: Rows::default(),
            table: Rows::default(),
            table_index: None,
            running: BTreeSet::new(),
            started: Vec::new(),
            tables: BTreeSet::new(),
            notices: Vec::new(),
            line: None,
            closed: false,
            refuses: None,
            ids: Ids::default(),
            drawn: true,
            forgotten: BTreeSet::new(),
        }
    }

    fn send(&mut self, event: Event) -> Vec<Effect> {
        // A job's answer ends it.
        match &event {
            Event::IndexIn { job, .. } => {
                self.running.remove(job);
                self.tables.insert(*job);
            }
            Event::CopyIn { job } | Event::Failed { job, .. } => {
                self.running.remove(job);
            }
            _ => {}
        }
        self.ids.entry = self.log.len() as EntryId;
        let effects = self.machine.handle(event, &mut self.ids);
        for effect in &effects {
            self.carry_out(effect);
        }
        self.check();
        effects
    }

    fn carry_out(&mut self, effect: &Effect) {
        // No effect names a job of an engine that's gone.
        let names = match effect {
            Effect::StartIndex { job, .. } | Effect::GiveUp { job } | Effect::DropTable { job } => {
                vec![*job]
            }
            Effect::StartCopy { job, index, .. } => std::iter::once(*job).chain(*index).collect(),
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
            assert!(
                !self.forgotten.contains(&job),
                "{job:?} was the old engine's"
            );
        }
        match effect {
            Effect::StartIndex { job, .. } | Effect::StartCopy { job, .. } => {
                assert!(self.running.is_empty(), "a build started beside another");
                self.running.insert(*job);
                self.started.push(effect.clone());
            }
            Effect::GiveUp { job } => {
                assert!(self.running.remove(job), "a job given up twice");
            }
            Effect::DropTable { job } => {
                self.tables.remove(job);
            }
            Effect::TableTakes { rows, from, .. } => {
                self.table = rows.clone();
                self.drawn = true;
                match from {
                    RowsFrom::OnScreen => {}
                    RowsFrom::Index(job) => {
                        // The table drops the index it read.
                        if let Some(old) = self.table_index.replace(*job) {
                            self.tables.remove(&old);
                        }
                    }
                    RowsFrom::EveryRow => {
                        if let Some(old) = self.table_index.take() {
                            self.tables.remove(&old);
                        }
                    }
                }
            }
            Effect::Says { .. }
            | Effect::Ended { .. }
            | Effect::Rebased { .. }
            | Effect::StepAdded { .. } => write(&mut self.log, &mut self.current, effect),
            Effect::Controller { rows, back_to } => {
                if let Some(entry) = back_to {
                    assert_eq!(self.current, Some(*entry), "the log fell back there too");
                }
                self.controller = rows.clone();
            }
            Effect::ViewClosed => self.closed = true,
            Effect::Forgotten => {
                // As the table's source forgets: no `DROP`, no cancel.
                self.forgotten.extend(self.running.iter().copied());
                self.forgotten.extend(self.tables.iter().copied());
                self.running.clear();
                self.tables.clear();
                self.table_index = None;
                self.drawn = false;
            }
            Effect::Notice(notice) => {
                if !matches!(notice, Notice::Cleared | Notice::Landed) {
                    self.notices.push(notice.clone());
                }
                keep_line(&mut self.line, notice);
            }
        }
    }

    /// What holds after every event.
    fn check(&self) {
        if self.machine.is_closed() {
            assert!(self.running.is_empty(), "a closed view's job runs on");
            return;
        }
        assert_eq!(
            *self.machine.asked(),
            self.controller,
            "asked is the controller's"
        );
        assert_eq!(self.machine.current(), self.current, "one current entry");
        let state = self
            .current
            .and_then(|id| self.log[id as usize].state.clone());
        assert_eq!(
            state,
            Some(self.controller.clone()),
            "the log says what's asked"
        );
        let job: BTreeSet<JobId> = self.machine.job().into_iter().collect();
        assert_eq!(self.running, job, "the job out is the one running");
        // No entry counts unless the machine holds it.
        for (id, entry) in self.log.iter().enumerate() {
            if entry.reply == Reply::Said(Said::Counting) {
                assert!(
                    self.machine
                        .pending()
                        .any(|waiting| waiting.entry == id as EntryId),
                    "entry {id} counts with nothing to count it"
                );
            }
        }
        // Every index is its view's rows' or its machine's.
        let held = self
            .machine
            .held()
            .iter()
            .filter_map(|effect| match effect {
                Effect::TableTakes {
                    from: RowsFrom::Index(job),
                    ..
                } => Some(*job),
                _ => None,
            });
        let owned: BTreeSet<JobId> = self
            .table_index
            .into_iter()
            .chain(self.machine.in_hand())
            .chain(held)
            .collect();
        assert_eq!(
            self.tables, owned,
            "an index with no owner, or an owner with none"
        );
    }

    /// A step that leaves the view on `rows`: its entry.
    fn step(&mut self, rows: Rows) -> EntryId {
        self.asks(rows, |entry, rows| Event::Step { entry, rows })
    }

    /// An entry that leaves the view on `rows`, and `event` of it.
    fn asks(&mut self, rows: Rows, event: impl FnOnce(EntryId, Rows) -> Event) -> EntryId {
        let entry = self.log.len() as EntryId;
        self.log.push(Logged {
            reply: Reply::None,
            state: Some(rows.clone()),
            from: self.current,
            rewritten: 0,
        });
        self.current = Some(entry);
        self.controller = rows.clone();
        self.send(event(entry, rows));
        entry
    }

    /// `undo`: back to the entry the current one was taken from.
    fn undo(&mut self) -> Option<EntryId> {
        let target = self.log[self.current? as usize].from?;
        self.back(target);
        Some(target)
    }

    /// The way back on `entry`.
    fn back(&mut self, entry: EntryId) {
        let rows = self.log[entry as usize]
            .state
            .clone()
            .expect("an entry with a way back");
        self.current = Some(entry);
        self.controller = rows.clone();
        self.send(Event::Back { entry, rows });
    }

    /// Why the controller would refuse the state of the entry `stop`
    /// makes current, as the workbench checks a Stop before it sends it
    /// (`Workbench::falls_back_refused`): tried on a copy of the machine.
    fn refused(&self, stop: Event) -> Option<String> {
        let mut ids = self.ids;
        ids.entry = self.log.len() as EntryId;
        let back_to = self
            .machine
            .clone()
            .handle(stop, &mut ids)
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Controller { back_to, .. } => back_to,
                _ => None,
            })?;
        let state = self.log[back_to as usize].state.clone();
        (state.is_some() && state == self.refuses).then(|| REFUSED.to_owned())
    }

    /// A filter's row's Stop, as the workbench sends it: checked first
    /// against a state the controller would refuse.
    fn stop_filter(&mut self, column: &str) {
        let filter = filter(column);
        let refused = self.refused(Event::StopFilter {
            filter: filter.clone(),
            refused: None,
        });
        self.send(Event::StopFilter { filter, refused });
    }

    /// A header arrow's press, as the workbench sends it: a step over the
    /// same filters, none where nothing changes or nothing can be sorted.
    /// Its entry.
    fn arrow(&mut self, sort: Option<SortView>) -> Option<EntryId> {
        if self.machine.is_unmade() || self.machine.down() || self.controller.sort == sort {
            return None;
        }
        let filters = self.controller.filters.clone();
        Some(self.step(Rows { filters, sort }))
    }

    /// The table cleared a sort it refused.
    fn unsorted(&mut self) {
        let filters = self.controller.filters.clone();
        self.asks(
            Rows {
                filters,
                sort: None,
            },
            |entry, rows| Event::Unsorted { entry, rows },
        );
    }

    /// The sort's Stop, as the workbench sends it: asked of the machine
    /// first, and the visitor's own step where it would end none; else
    /// checked against a state the controller would refuse. That step's
    /// entry.
    fn stop_sort(&mut self) -> Option<EntryId> {
        match self.machine.sort_step() {
            Some(sort) => {
                let rows = Rows {
                    filters: self.controller.filters.clone(),
                    sort,
                };
                Some(self.step(rows))
            }
            None => {
                let refused = self.refused(Event::StopSort { refused: None });
                self.send(Event::StopSort { refused });
                None
            }
        }
    }

    fn job(&self) -> JobId {
        self.machine.job().expect("a job out")
    }

    /// The job out is in: an index keeping `count` rows.
    fn index_in(&mut self, count: u64) {
        let job = self.job();
        self.send(Event::IndexIn { job, count });
    }

    fn copy_in(&mut self) {
        let job = self.job();
        self.send(Event::CopyIn { job });
    }

    fn fail(&mut self, why: &str) {
        let job = self.job();
        self.send(Event::Failed {
            job,
            why: why.into(),
        });
    }

    fn reply(&self, entry: EntryId) -> &Reply {
        &self.log[entry as usize].reply
    }

    fn counted(&self, entry: EntryId, count: Option<u64>) -> bool {
        *self.reply(entry) == Reply::Said(Said::Rows(count))
    }

    fn says(&self, entry: EntryId, said: Said) -> bool {
        *self.reply(entry) == Reply::Said(said)
    }

    fn stopped(&self, entry: EntryId) -> bool {
        *self.reply(entry) == Reply::Ended(End::Stopped)
    }

    /// The steps saying a going back stopped.
    fn stopped_back(&self) -> usize {
        self.log
            .iter()
            .filter(|entry| entry.reply == Reply::Added(Added::StoppedBack))
            .count()
    }

    /// The filters' index the job out builds.
    fn building(&self) -> Option<Vec<Filter>> {
        let job = self.machine.job()?;
        self.started.iter().find_map(|effect| match effect {
            Effect::StartIndex { job: id, filters } if *id == job => Some(filters.drawn().to_vec()),
            _ => None,
        })
    }

    /// Filters `[A]` landed keeping 10 rows, then `[A, B]` keeping 5:
    /// entries 1 and 2.
    fn two_filters_landed() -> Self {
        let mut world = Self::file();
        world.step(rows(&["A"], None));
        world.index_in(10);
        world.step(rows(&["A", "B"], None));
        world.index_in(5);
        assert_eq!(world.table, rows(&["A", "B"], None));
        world
    }

    /// A view sorted by `s`, its copy landed: entry 1.
    fn sorted() -> Self {
        let mut world = Self::file();
        world.step(rows(&[], Some("s")));
        world.copy_in();
        assert_eq!(world.table, rows(&[], Some("s")));
        world
    }

    /// Sorted by `s`, filtered by `A` (500 rows) and landed, then `undo`
    /// back to the sort alone, a step adding `B` over that going back, and
    /// a step changing no rows after it: entries 1 (the going back's), 3,
    /// and 4.
    fn a_filter_over_a_going_back() -> Self {
        let mut world = Self::file();
        world.step(rows(&[], Some("s")));
        world.step(rows(&["A"], Some("s")));
        world.index_in(500);
        world.copy_in();
        assert_eq!(world.table, rows(&["A"], Some("s")));
        assert_eq!(world.undo(), Some(1));
        world.step(rows(&["B"], Some("s")));
        world.step(rows(&["B"], Some("s")));
        world
    }
}

mod recovering;

// The fourteen cases.

#[test]
fn case_1_a_stop_of_one_filter_of_a_shared_build() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let b = world.step(rows(&["A", "B"], None));
    assert!(world.says(a, Said::NotCounted));
    assert!(world.says(b, Said::Counting));

    world.stop_filter("A");
    // A gone, its step stopped; B's step kept, its index built alone.
    assert!(world.stopped(a));
    assert_eq!(world.controller, rows(&["B"], None));
    assert_eq!(world.building(), Some(vec![filter("B")]));
    assert!(world.says(b, Said::Counting));
    world.index_in(7);
    assert!(world.counted(b, Some(7)));
    assert_eq!(world.table, rows(&["B"], None));
}

#[test]
fn case_2_a_parked_views_rows_copy_stopped() {
    let mut world = World::sorted();
    let a = world.step(rows(&["A"], Some("s")));
    world.index_in(5);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    world.send(Event::Parked);

    // No waiting step set the sort: the Stop is the visitor's own step,
    // "Clear the sort".
    let clear = world.stop_sort().expect("the sort's Stop as a step");
    // The log, the controller, and its table at once: a table not drawn
    // takes its rows as they come.
    assert_eq!(world.controller, rows(&["A"], None));
    assert!(world.counted(a, Some(5)));
    assert!(world.counted(clear, Some(5)));
    assert_eq!(world.table, rows(&["A"], None));

    let shown = world.send(Event::Shown);
    // The filter, no sort, nothing built again.
    assert_eq!(world.table, rows(&["A"], None));
    assert!(world.running.is_empty());
    assert!(
        !shown
            .iter()
            .any(|effect| matches!(effect, Effect::StartIndex { .. } | Effect::StartCopy { .. }))
    );
}

#[test]
fn case_3_a_stop_leaving_no_filter_over_rows_that_keep_one() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.index_in(10);
    let b = world.step(rows(&["A", "B"], None));
    let clear = world.step(rows(&["B"], None));

    world.stop_filter("B");
    // No filter, the clear's step counted with every row, at once.
    assert!(world.stopped(b));
    assert_eq!(world.table, Rows::default());
    assert!(world.counted(clear, None));
    assert!(world.running.is_empty());
}

#[test]
fn case_3_the_same_sorted_counts_the_clear_once_its_copy_lands() {
    let mut world = World::sorted();
    world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    world.copy_in();
    world.step(rows(&["A", "B"], Some("s")));
    let clear = world.step(rows(&["B"], Some("s")));

    world.stop_filter("B");
    // Every row through the sort's copy of them: counting until it lands.
    assert!(world.says(clear, Said::Counting));
    assert_eq!(world.table, rows(&["A"], Some("s")));
    world.copy_in();
    assert!(world.counted(clear, None));
    assert_eq!(world.table, rows(&[], Some("s")));
}

#[test]
fn case_4_a_refused_sort_brings_the_rows_without_it() {
    let mut world = World::sorted();
    world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    world.copy_in();
    world.step(rows(&["A", "B"], Some("s")));
    let clear = world.step(rows(&["B"], Some("s")));
    world.stop_filter("B");

    world.fail("it needs more memory than is free");
    // Every row unsorted, the clear's step counted, a step saying the
    // sort couldn't be kept: its state the filters with no sort.
    assert_eq!(world.table, Rows::default());
    assert!(world.counted(clear, None));
    assert_eq!(world.controller, Rows::default());
    let said = world.log.last().expect("a step");
    assert_eq!(
        said.reply,
        Reply::Added(Added::CouldntKeepSort {
            sort: by("s"),
            why: "it needs more memory than is free".into()
        })
    );
    assert_eq!(said.state, Some(Rows::default()));
    // The clear's step keeps the state it asked, sort and all.
    assert_eq!(world.log[clear as usize].state, Some(rows(&[], Some("s"))));
    assert!(world.notices.contains(&Notice::CouldntSort(
        "it needs more memory than is free".into()
    )));
}

#[test]
fn case_5_a_going_back_refused_during_a_stop_is_said() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let b = world.step(rows(&["A", "B"], None));
    // The controller would refuse the state B's Stop goes back to.
    world.refuses = Some(rows(&["A"], None));

    world.stop_filter("B");
    // The whole build stopped, the refusal said, log and controller agree
    // (the world checks that after every event).
    assert!(world.stopped(a));
    assert!(world.stopped(b));
    assert!(
        world
            .notices
            .iter()
            .any(|notice| matches!(notice, Notice::Back(_)))
    );
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
}

#[test]
fn case_6_a_clears_step_counts_while_its_copy_waits() {
    let mut world = World::sorted();
    world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    world.copy_in();
    let clear = world.step(rows(&[], Some("s")));
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    let b = world.step(rows(&["B"], Some("s")));
    assert!(world.says(clear, Said::NotCounted));

    world.stop_filter("B");
    // The stopped step was current: the clear's is again, counting until
    // its copy lands.
    assert!(world.stopped(b));
    assert_eq!(world.current, Some(clear));
    assert!(world.says(clear, Said::Counting));
    world.copy_in();
    assert!(world.counted(clear, None));
}

#[test]
fn case_7_a_parked_views_stop_of_the_build_undo_asked() {
    let mut world = World::two_filters_landed();
    let a = world.undo().expect("an entry to go back to");
    let hide = world.step(rows(&["A"], None));
    world.send(Event::Parked);

    world.send(Event::StopBuild { refused: None });
    // Rows stay [A, B]; a step says the going back stopped; the hide's
    // step is counted over them.
    assert_eq!(world.stopped_back(), 1);
    assert_eq!(world.controller, rows(&["A", "B"], None));
    assert!(world.counted(hide, Some(5)));
    assert_eq!(
        world.log[hide as usize].state,
        Some(rows(&["A", "B"], None))
    );
    assert!(world.counted(a, Some(10)));

    // Nothing built on show.
    let shown = world.send(Event::Shown);
    assert!(shown.is_empty());
    assert_eq!(world.table, rows(&["A", "B"], None));
}

#[test]
fn case_8_a_step_between_two_filters() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let hide = world.step(rows(&["A"], None));
    let b = world.step(rows(&["A", "B"], None));
    assert!(world.says(a, Said::NotCounted));
    assert!(world.says(hide, Said::NotCounted));

    world.stop_filter("B");
    assert!(world.stopped(b));
    assert_eq!(world.current, Some(hide));
    assert!(world.says(a, Said::Counting));
    assert!(world.says(hide, Said::Counting));
    // A's own step counted once its index is in, and the hide's.
    world.index_in(9);
    assert!(world.counted(a, Some(9)));
    assert!(world.counted(hide, Some(9)));
}

#[test]
fn case_9_a_stop_with_the_visitors_own_step_waiting_behind_a_later_one() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let hide = world.step(rows(&["A"], None));
    world.step(rows(&["A", "B"], None));
    world.stop_filter("B");

    world.send(Event::StopBuild { refused: None });
    // A's step stopped, the hide's kept over every row; nothing went
    // back, so no step says it stopped.
    assert!(world.stopped(a));
    assert!(world.counted(hide, None));
    assert_eq!(world.stopped_back(), 0);
    assert_eq!(world.current, Some(hide));
    assert_eq!(world.controller, Rows::default());
}

#[test]
fn case_10_undos_entry_is_never_a_builds_own() {
    let mut world = World::two_filters_landed();
    let a = world.undo().expect("an entry to go back to");
    let c = world.step(rows(&["A", "C"], None));
    world.stop_filter("C");
    assert!(world.stopped(c));
    assert_eq!(world.building(), Some(vec![filter("A")]));

    world.send(Event::StopBuild { refused: None });
    // Rows stay [A, B]; one step says the going back stopped; A's step
    // keeps its count.
    assert_eq!(world.table, rows(&["A", "B"], None));
    assert_eq!(world.controller, rows(&["A", "B"], None));
    assert_eq!(world.stopped_back(), 1);
    assert!(world.counted(a, Some(10)));
    assert!(world.running.is_empty());
}

#[test]
fn case_11_the_same_where_a_was_never_counted() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    world.step(rows(&["A", "B"], None));
    world.index_in(5);
    // Said not counted for good when B landed, and no longer pending.
    assert!(world.says(a, Said::NotCounted));
    assert_eq!(world.machine.pending().count(), 0);

    world.undo();
    // How it came is kept, not read from its reply.
    let came: Vec<Came> = world.machine.pending().map(|entry| entry.came).collect();
    assert_eq!(came, [Came::Back]);
    let c = world.step(rows(&["A", "C"], None));
    world.stop_filter("C");
    assert!(world.stopped(c));

    world.send(Event::StopBuild { refused: None });
    assert_eq!(world.table, rows(&["A", "B"], None));
    assert_eq!(world.controller, rows(&["A", "B"], None));
    assert_eq!(world.stopped_back(), 1);
    // Left as it was: never said stopped.
    assert!(world.says(a, Said::NotCounted));
}

#[test]
fn case_12_a_refusal_is_said_whatever_notice_is_up() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.fail("the value isn't a number");
    assert_eq!(
        world.notices,
        [Notice::CouldntFilter("the value isn't a number".into())]
    );

    // An old line about the rows still up, a Stop's way back refused: no
    // transition reads the notice, so the refusal is its own effect.
    world.step(rows(&["B"], None));
    world.step(rows(&["B", "C"], None));
    world.refuses = Some(rows(&["B"], None));
    world.stop_filter("C");
    assert!(matches!(world.notices.last(), Some(Notice::Back(_))));
    assert_eq!(world.notices.len(), 2);
}

#[test]
fn case_13_a_going_back_refused_is_a_step() {
    let mut world = World::two_filters_landed();
    let a = world.undo().expect("an entry to go back to");

    world.fail("it needs about 2,040 MiB, and 310 MiB is free");
    // A step names the entry it couldn't reach; the rows stayed.
    let step = world.log.last().expect("a step");
    assert_eq!(
        step.reply,
        Reply::Added(Added::CouldntGoBack {
            to: a,
            why: "it needs about 2,040 MiB, and 310 MiB is free".into()
        })
    );
    assert_eq!(step.state, Some(rows(&["A", "B"], None)));
    assert_eq!(world.table, rows(&["A", "B"], None));
    assert_eq!(world.controller, rows(&["A", "B"], None));
    assert!(world.counted(a, Some(10)));
    assert_eq!(world.machine.stage(), Stage::AtRest);
}

#[test]
fn case_14_a_sorts_stop_over_undos_build() {
    let mut world = World::file();
    let sort_a = world.step(rows(&[], Some("a")));
    world.copy_in();
    world.step(rows(&[], Some("b")));
    world.copy_in();
    world.undo();
    assert_eq!(world.machine.stage(), Stage::SortCopy);

    world.stop_sort();
    // The rows keep sort b; one step says the going back stopped; sort
    // a's step is as it was.
    assert_eq!(world.table, rows(&[], Some("b")));
    assert_eq!(world.controller, rows(&[], Some("b")));
    assert_eq!(world.stopped_back(), 1);
    assert!(world.counted(sort_a, None));
    assert!(world.log[sort_a as usize].state.is_some());
    assert!(world.running.is_empty());
}

// The decided cells.

#[test]
fn a_going_back_refused_again_rewrites_its_step() {
    let mut world = World::two_filters_landed();
    let a = world.undo().expect("an entry to go back to");
    world.fail("no memory");
    let entries = world.log.len();
    let step = world.current.expect("the refusal's step");

    // Tried again, the way back on the refused entry, from that step.
    world.back(a);
    world.fail("still no memory");
    assert_eq!(world.log.len(), entries);
    assert_eq!(world.current, Some(step));
    assert_eq!(world.log[step as usize].rewritten, 1);
    assert_eq!(
        *world.reply(step),
        Reply::Added(Added::CouldntGoBack {
            to: a,
            why: "still no memory".into()
        })
    );
}

#[test]
fn undo_from_a_refusals_step_goes_to_the_entry_before_the_one_refused() {
    let mut world = World::two_filters_landed();
    let a = world.undo().expect("an entry to go back to");
    world.fail("no memory");

    // Not A again: the entry A was taken from, so `undo` always moves.
    let target = world.undo().expect("an entry to go back to");
    assert_ne!(target, a);
    assert_eq!(target, 0);
    assert_eq!(world.table, Rows::default());
    assert_eq!(world.undo(), None);
}

#[test]
fn a_parked_view_starts_nothing_until_it_is_shown() {
    let mut world = World::sorted();
    world.step(rows(&["A"], Some("s")));
    world.send(Event::Parked);

    // Its index runs on and lands; the copy it needs isn't asked.
    world.index_in(5);
    assert!(world.running.is_empty());
    assert_eq!(world.machine.stage(), Stage::RowsCopy);

    let shown = world.send(Event::Shown);
    assert!(shown.iter().any(|effect| matches!(
        effect,
        Effect::StartCopy {
            over: Over::ToCome,
            ..
        }
    )));
    world.copy_in();
    assert_eq!(world.table, rows(&["A"], Some("s")));
}

#[test]
fn a_parked_sorts_stop_is_said_at_once() {
    let mut world = World::file();
    let sort = world.step(rows(&[], Some("a")));
    world.send(Event::Parked);

    world.stop_sort();
    assert!(world.stopped(sort));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.current, Some(0));
}

#[test]
fn a_parked_sorts_failure_is_said_at_once_and_its_notice_on_show() {
    let mut world = World::file();
    let sort = world.step(rows(&[], Some("a")));
    world.send(Event::Parked);

    world.fail("no memory");
    assert_eq!(
        *world.reply(sort),
        Reply::Ended(End::Failed("no memory".into()))
    );
    assert_eq!(world.controller, Rows::default());
    assert!(world.notices.is_empty());

    world.send(Event::Shown);
    assert_eq!(world.notices, [Notice::CouldntSort("no memory".into())]);
}

#[test]
fn a_stale_jobs_answer_changes_nothing() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    let stale = world.job();
    world.step(rows(&["A", "B"], None));
    assert_ne!(world.job(), stale);
    let before = world.machine.clone();

    // In, or failed, after it was replaced: only what it made goes.
    let effects = world.send(Event::IndexIn {
        job: stale,
        count: 3,
    });
    assert_eq!(effects, [Effect::DropTable { job: stale }]);
    assert_eq!(world.machine, before);
    let effects = world.send(Event::Failed {
        job: stale,
        why: "late".into(),
    });
    assert!(effects.is_empty());
    assert_eq!(world.machine, before);
    let effects = world.send(Event::CopyIn { job: stale });
    assert_eq!(effects, [Effect::DropTable { job: stale }]);
    assert_eq!(world.machine, before);
}

#[test]
fn a_stop_of_the_whole_build_stops_every_waiting_step() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let b = world.step(rows(&["A", "B"], None));

    let effects = world.send(Event::StopBuild { refused: None });
    // Both said stopped, the rows as they were, nothing built again.
    assert!(world.stopped(a));
    assert!(world.stopped(b));
    assert_eq!(world.current, Some(0));
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::StartIndex { .. }))
    );
    assert_eq!(world.stopped_back(), 0);
}

#[test]
fn rest_settles_a_step_left_behind_as_a_land_does() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    // Cleared before it landed: the view is at rest, and nothing waits.
    world.step(Rows::default());
    assert!(world.says(a, Said::NotCounted));
    assert_eq!(world.machine.pending().count(), 0);

    // The same filter typed afresh has its own count on its own line;
    // the old step's line doesn't change.
    let again = world.step(rows(&["A"], None));
    assert!(world.says(a, Said::NotCounted));
    assert!(world.says(again, Said::Counting));
    world.index_in(10);
    assert!(world.counted(again, Some(10)));
    assert!(world.says(a, Said::NotCounted));
}

#[test]
fn the_same_with_a_land_between() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    world.step(rows(&["B"], None));
    world.index_in(5);
    assert!(world.says(a, Said::NotCounted));
    world.step(Rows::default());

    let again = world.step(rows(&["A"], None));
    world.index_in(10);
    assert!(world.counted(again, Some(10)));
    assert!(world.says(a, Said::NotCounted));
}

#[test]
fn a_step_left_at_rest_and_gone_back_to_came_back() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    world.undo();
    assert!(world.says(a, Said::NotCounted));
    let b = world.step(rows(&["B"], None));

    world.send(Event::StopBuild { refused: None });
    // B's step stopped; A's wasn't waiting, and keeps its way back.
    assert!(world.stopped(b));
    assert!(world.says(a, Said::NotCounted));
    assert!(world.log[a as usize].state.is_some());

    // Gone back to, it came back: its line stays as it was, and a Stop
    // says the going back stopped, never that its step did.
    world.back(a);
    let came: Vec<Came> = world.machine.pending().map(|entry| entry.came).collect();
    assert_eq!(came, [Came::Back]);
    assert!(world.says(a, Said::NotCounted));
    world.send(Event::StopBuild { refused: None });
    assert!(world.says(a, Said::NotCounted));
    assert_eq!(world.stopped_back(), 1);
}

#[test]
fn a_step_gone_back_to_while_it_still_waits_is_its_own() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let b = world.step(rows(&["A", "B"], None));
    // Its build replaced, never at rest since: it is pending still.
    world.back(a);
    assert!(world.says(a, Said::Counting));
    assert!(world.says(b, Said::NotCounted));

    world.send(Event::StopBuild { refused: None });
    assert!(world.stopped(a));
    assert_eq!(world.stopped_back(), 0);
    // At rest, B's step is not counted for good.
    assert!(world.says(b, Said::NotCounted));
    assert_eq!(world.machine.pending().count(), 0);
}

#[test]
fn an_entry_a_stop_leaves_current_came_back() {
    let mut world = World::two_filters_landed();
    let d = world.step(rows(&["A", "B", "D"], None));
    world.index_in(2);
    let b = world.undo().expect("an entry to go back to");
    let c = world.step(rows(&["A", "B", "C"], None));
    // Away to A's entry (its index asked), and back to C's step while it
    // still waits: B's entry no longer does.
    world.back(1);
    world.back(c);
    let waiting: Vec<EntryId> = world.machine.pending().map(|entry| entry.entry).collect();
    assert_eq!(waiting, [c]);

    // C stopped from its row: B's entry is current again, over rows that
    // aren't on screen, so it came back.
    world.stop_filter("C");
    assert!(world.stopped(c));
    assert_eq!(world.current, Some(b));
    assert_eq!(world.building(), Some(vec![filter("A"), filter("B")]));
    let came: Vec<Came> = world.machine.pending().map(|entry| entry.came).collect();
    assert_eq!(came, [Came::Back]);

    // Its index refused: a going back refused, a step naming it.
    world.fail("no memory");
    assert_eq!(
        world.log.last().map(|entry| entry.reply.clone()),
        Some(Reply::Added(Added::CouldntGoBack {
            to: b,
            why: "no memory".into()
        }))
    );
    assert_eq!(world.controller, rows(&["A", "B", "D"], None));
    assert!(world.counted(b, Some(5)));
    assert!(world.counted(d, Some(2)));
    assert_eq!(world.machine.stage(), Stage::AtRest);
}

#[test]
fn two_machines_never_give_the_same_job_id() {
    let mut first = World::file();
    first.step(rows(&["A"], None));
    let stale = first.job();
    // Another machine (another view, or the next file's), on the holder's
    // same counter.
    let mut second = World::file();
    second.ids = first.ids;
    second.step(rows(&["A"], None));
    assert_ne!(second.job(), stale);
    let before = second.machine.clone();

    // The first's answer, brought to the wrong machine: stale, dropped.
    let effects = second.send(Event::IndexIn {
        job: stale,
        count: 3,
    });
    assert_eq!(effects, [Effect::DropTable { job: stale }]);
    assert_eq!(second.machine, before);
}

#[test]
fn a_failed_filter_leaves_an_earlier_step_to_count() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let b = world.step(rows(&["A", "B"], None));

    world.fail("the value isn't a number");
    // B's step is the refusal; A's index is asked again, its step
    // counting.
    assert_eq!(
        *world.reply(b),
        Reply::Ended(End::Failed("the value isn't a number".into()))
    );
    assert_eq!(world.current, Some(a));
    assert_eq!(world.building(), Some(vec![filter("A")]));
    assert!(world.says(a, Said::Counting));
    world.index_in(4);
    assert!(world.counted(a, Some(4)));
}

#[test]
fn a_failed_filter_over_a_going_back_rests_and_leaves_the_going_back_as_it_was() {
    // Its step fails, the step after it counts over the rows on screen,
    // and the going back under it, to rows nothing asks now, is left as
    // it was: nothing waits. A failure that leaves the rows on screen still
    // to come answers it the same (`rows/tests/recovering.rs`).
    let full = "it needs more memory than is free";
    let mut view = World::a_filter_over_a_going_back();
    view.fail(full);
    assert_eq!(*view.reply(3), Reply::Ended(End::Failed(full.into())));
    assert!(view.says(1, Said::NotCounted) && view.counted(4, Some(500)));
    assert_eq!(view.controller, rows(&["A"], Some("s")));
    assert_eq!(view.machine.stage(), Stage::AtRest);
    assert!(view.machine.pending().next().is_none());
}

#[test]
fn a_view_whose_first_rows_fail_closes() {
    let mut world = World::view(false, false, rows(&["A"], None));
    assert!(world.says(0, Said::Counting));

    world.fail("DuckDB's memory is full");
    assert!(world.closed);
    assert!(world.machine.is_closed());
    assert_eq!(
        *world.reply(0),
        Reply::Ended(End::Failed("DuckDB's memory is full".into()))
    );
    assert_eq!(
        world.notices,
        [Notice::CouldntFilter("DuckDB's memory is full".into())]
    );
}

#[test]
fn a_view_whose_first_rows_are_stopped_closes() {
    let mut world = World::view(false, false, rows(&["A"], None));

    world.send(Event::StopBuild { refused: None });
    assert!(world.closed);
    assert!(world.says(0, Said::Closed));
    assert!(world.running.is_empty());
}

#[test]
fn a_view_opened_on_its_tables_rows_is_answered_at_once() {
    let world = World::view(false, false, Rows::default());
    assert!(world.counted(0, None));
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert!(world.started.is_empty());
}

#[test]
fn a_view_a_task_makes_builds_once_its_rows_are_in() {
    // `duplicates`: its count's filter asked from its opening.
    let mut world = World::view(false, true, rows(&["count"], None));
    assert!(world.started.is_empty());
    // Its reply is its task's.
    assert_eq!(*world.reply(0), Reply::None);

    world.send(Event::Made { count: None });
    assert_eq!(world.building(), Some(vec![filter("count")]));
    world.index_in(3);
    assert_eq!(world.table, rows(&["count"], None));
    assert_eq!(*world.reply(0), Reply::None);
}

/// A pivot's values are read: its log's entries and its controller take
/// what its opening was written with, then its machine hears of it.
fn spread(world: &mut World, filters: &[&str], sort: Option<&str>) -> Vec<Effect> {
    let given = rows(filters, sort);
    world
        .controller
        .take_spread(&given.filters, given.sort.as_ref());
    for state in world
        .log
        .iter_mut()
        .filter_map(|entry| entry.state.as_mut())
    {
        state.take_spread(&given.filters, given.sort.as_ref());
    }
    world.send(Event::Spread {
        filters: given.filters,
        sort: given.sort,
    })
}

#[test]
fn a_kept_pivots_filter_and_sort_on_its_values_are_built_once_its_rows_are_in() {
    // Kept with its count's filter, and one on a value, sorted by it: the
    // value's wait for the read, then are asked beside the count's.
    let mut world = World::view(false, true, rows(&["count"], Some("count")));
    assert_eq!(spread(&mut world, &["GEO"], Some("GEO")), []);
    assert_eq!(*world.machine.asked(), rows(&["count", "GEO"], Some("GEO")));
    assert!(world.started.is_empty(), "its task still makes its rows");
    world.send(Event::Made { count: Some(123) });
    assert_eq!(world.building(), Some(vec![filter("count"), filter("GEO")]));
    world.index_in(5);
    world.copy_in();
    assert_eq!(world.table, rows(&["count", "GEO"], Some("GEO")));
    assert_eq!(world.machine.stage(), Stage::AtRest);
    // Its reply is its task's.
    assert_eq!(*world.reply(0), Reply::None);
    // A filter cleared, then `undo`: the opening asks both again.
    world.step(rows(&["count"], Some("GEO")));
    world.undo();
    assert_eq!(*world.machine.asked(), rows(&["count", "GEO"], Some("GEO")));
}

#[test]
fn a_kept_pivot_opened_on_every_row_waits_for_its_values_filter_as_its_opening() {
    // It asked nothing as it opened, so nothing of it waited. Its filter
    // refused closes it, as any view's first rows do; and stopped.
    for stops in [false, true] {
        let mut world = World::view(false, true, Rows::default());
        assert_eq!(world.machine.pending().count(), 0);
        spread(&mut world, &["GEO"], None);
        let waits: Vec<_> = world.machine.pending().collect();
        assert_eq!((waits.len(), waits[0].came), (1, Came::Opened));
        world.send(Event::Made { count: Some(123) });
        if stops {
            world.send(Event::StopBuild { refused: None });
        } else {
            world.fail("no room");
        }
        assert!(world.closed);
    }
}

#[test]
fn a_step_taken_before_a_kept_pivots_values_are_read_is_over_its_filter_too() {
    let mut world = World::view(false, true, Rows::default());
    let hid = world.step(Rows::default());
    assert!(world.says(hid, Said::Counting));
    spread(&mut world, &["GEO"], None);
    // The opening waits under the step, and the step changed no rows.
    let waits: Vec<(EntryId, Came)> = world
        .machine
        .pending()
        .map(|waiting| (waiting.entry, waiting.came))
        .collect();
    assert_eq!(waits, [(hid, Came::Later), (0, Came::Opened)]);
    world.send(Event::Made { count: Some(123) });
    world.index_in(5);
    assert!(world.says(hid, Said::Rows(Some(5))));
    assert_eq!(*world.reply(0), Reply::None);
    assert_eq!(world.table, rows(&["GEO"], None));
}

#[test]
fn what_a_step_changed_is_read_again_as_a_pivots_values_are_read() {
    // The step's own filter stays its own beside the value's, so its Stop
    // takes it alone.
    let mut world = World::view(false, true, Rows::default());
    let step = world.step(rows(&["count"], None));
    spread(&mut world, &["GEO"], None);
    world.send(Event::Made { count: Some(123) });
    world.send(Event::StopFilter {
        filter: filter("count"),
        refused: None,
    });
    assert_eq!(*world.reply(step), Reply::Ended(End::Stopped));
    assert_eq!(world.building(), Some(vec![filter("GEO")]));

    // One whose whole change the opening was written with too changed
    // nothing: the view's opening asks it, and a Stop closes the view.
    let mut world = World::view(false, true, Rows::default());
    world.step(rows(&["GEO"], Some("GEO")));
    spread(&mut world, &["GEO"], Some("GEO"));
    let came: Vec<Came> = world.machine.pending().map(|waits| waits.came).collect();
    assert_eq!(came, [Came::Later, Came::Opened]);
    world.send(Event::Made { count: Some(123) });
    world.send(Event::StopBuild { refused: None });
    assert!(world.closed);
}

#[test]
fn a_kept_pivots_sort_on_a_value_that_cant_be_had_leaves_it_unsorted() {
    let mut world = World::view(false, true, rows(&[], Some("count")));
    spread(&mut world, &[], Some("GEO"));
    world.send(Event::Made { count: Some(123) });
    world.fail("no room");
    assert!(!world.closed);
    assert_eq!(world.table, Rows::default());
    assert!(matches!(
        world.log.last().map(|entry| &entry.reply),
        Some(Reply::Added(Added::CouldntKeepSort { .. }))
    ));
}

#[test]
fn a_pivots_values_change_nothing_once_its_rows_are_made_or_its_engine_is_gone() {
    let given = || Event::Spread {
        filters: [filter("GEO")].into_iter().collect(),
        sort: Some(by("GEO")),
    };
    let mut made = World::view(false, true, Rows::default());
    made.send(Event::Made { count: Some(123) });
    let mut again = World::view(false, true, Rows::default());
    again.send(Event::Made { count: Some(123) });
    again.send(Event::Lost { blamed: None });
    again.send(Event::Restored);
    assert!(again.machine.making());
    let mut down = World::view(false, true, Rows::default());
    down.send(Event::Lost { blamed: None });
    for mut world in [made, again, down, World::file()] {
        assert_eq!(world.send(given()), []);
        assert_eq!(*world.machine.asked(), Rows::default());
    }
}

#[test]
fn a_view_whose_task_fails_has_no_rows_and_builds_nothing() {
    // From the code review of the rows' machine: "Show all rows" whose
    // task fails. Before the fix the machine never heard, so an arrow's
    // sort waited for good and a step said "Counting the rows…" for good.
    let mut world = World::view(true, true, Rows::default());
    world.send(Event::Unmade);
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert!(!world.machine.making);
    // Its opening's reply is its task's (the workbench writes the error).
    assert_eq!(*world.reply(0), Reply::None);
    assert_eq!(world.machine.pending().count(), 0);

    // An arrow does nothing: nothing to sort, nothing waits.
    world.arrow(Some(by("s")));
    assert!(!world.machine.sort_waits());
    assert_eq!(world.controller, Rows::default());
    // A drag's step is answered at once, with no number: nothing was
    // counted.
    let drag = world.step(Rows::default());
    assert!(world.says(drag, Said::Unmade));
    // And `undo` back to the opening asks nothing.
    world.undo();
    assert_eq!(world.machine.stage(), Stage::AtRest);
    world.send(Event::Shown);
    assert!(world.started.is_empty());
    assert!(world.running.is_empty());
}

#[test]
fn a_step_taken_while_a_task_makes_the_rows_is_answered_when_it_fails() {
    // A drag while the task runs waits for its rows; the task fails: its
    // step says it wasn't counted, never "Counting" for good, nor a count.
    let mut world = World::view(false, true, rows(&["count"], None));
    let drag = world.step(rows(&["count"], None));
    assert!(world.says(drag, Said::Counting));
    // So does an arrow pressed meanwhile.
    let sort = world.arrow(Some(by("s"))).expect("an entry");
    assert!(world.says(sort, Said::Counting));
    world.send(Event::Unmade);
    assert!(world.says(drag, Said::Unmade) && world.says(sort, Said::Unmade));
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert!(world.started.is_empty());
    // A late `Made` changes nothing: the task's answer came once.
    world.send(Event::Made { count: None });
    assert!(world.started.is_empty());
}

#[test]
fn an_arrow_back_to_the_order_on_screen_while_a_task_makes_the_rows_counts_nothing() {
    // The model test's seed 51018: a view a task makes, opened sorted; a
    // step that changes no rows, then an arrow back to no sort, which puts
    // the asked rows at those on screen. Before the fix the plan's first
    // rule settled the step with a count of rows not made yet, and the
    // task's failure then said it not counted.
    let mut world = World::view(false, true, rows(&[], Some("t")));
    let hide = world.step(rows(&[], Some("t")));
    let clear = world.arrow(None).expect("an entry");
    assert!(world.says(hide, Said::Counting) && world.says(clear, Said::Counting));
    world.send(Event::Unmade);
    assert!(world.says(hide, Said::Unmade) && world.says(clear, Said::Unmade));

    // Made instead: both are counted with the task's rows.
    let mut world = World::view(false, true, rows(&[], Some("t")));
    let hide = world.step(rows(&[], Some("t")));
    let clear = world.arrow(None).expect("an entry");
    world.send(Event::Made { count: Some(40) });
    assert!(world.counted(hide, Some(40)) && world.counted(clear, Some(40)));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.machine.stage(), Stage::AtRest);
}

#[test]
fn a_step_that_changes_no_rows_while_a_task_makes_them_waits_for_their_count() {
    // Opened on the rows the table already draws (a grouping's): a drag
    // at once had said a count no task had made.
    let mut world = World::view(false, true, Rows::default());
    let drag = world.step(Rows::default());
    assert!(world.says(drag, Said::Counting));
    world.send(Event::Made { count: Some(12) });
    assert!(world.counted(drag, Some(12)));
}

#[test]
fn going_back_to_a_failed_views_opening_keeps_its_error() {
    // From the code review of the fix above: `duplicates` fails, the
    // visitor clears its count's filter (a step that changes the rows),
    // then `undo`. The opening's reply is its task's error: the way back
    // answers nothing, so it isn't written over with a count.
    let mut world = World::view(false, true, rows(&["count"], None));
    world.send(Event::Unmade);
    let clear = world.step(Rows::default());
    assert!(world.says(clear, Said::Unmade));
    assert_eq!(world.undo(), Some(0));
    assert_eq!(*world.reply(0), Reply::None);
    // The way back to the clear: its reply kept too.
    world.back(clear);
    assert!(world.says(clear, Said::Unmade));
    assert_eq!(*world.reply(0), Reply::None);
    assert!(world.started.is_empty());
}

#[test]
fn a_sorts_copy_building_over_the_rows_on_screen_leaves_their_count_known() {
    // From the code review of the rows' machine: the views list and a
    // grouping's estimate read the table's count once the filters on
    // screen are the ones asked, whatever the sort waits for.
    let mut world = World::two_filters_landed();
    assert!(world.machine.count_known());
    world.step(rows(&["A", "B"], Some("s")));
    assert_eq!(world.machine.stage(), Stage::SortCopy);
    assert!(world.machine.count_known());
    // An index building: the rows on screen aren't the ones asked.
    world.step(rows(&["A"], Some("s")));
    assert!(!world.machine.count_known());
}

#[test]
fn a_duplicate_of_every_groups_rows_builds_their_index_with_no_filter() {
    let mut world = World::view(true, false, Rows::default());
    // No filter asked, and still an index: their grouping's condition.
    assert_eq!(world.building(), Some(Vec::new()));
    assert!(world.says(0, Said::Counting));
    world.index_in(40);
    assert!(world.counted(0, Some(40)));
    assert_eq!(world.machine.stage(), Stage::AtRest);
}

#[test]
fn an_arrows_sort_has_its_entry_where_it_was_pressed() {
    let mut world = World::file();
    let entries = world.log.len();

    let sort = world.arrow(Some(by("a"))).expect("an entry");
    assert_eq!(world.controller, rows(&[], Some("a")));
    // Above the step taken while its copy builds, and left there as it
    // lands (an export asked then stood above it).
    let hide = world.step(rows(&[], Some("a")));
    assert_eq!((sort, hide), (entries as EntryId, entries as EntryId + 1));
    world.copy_in();
    assert_eq!(world.log.len(), entries + 2);
    assert!(world.counted(sort, None) && world.counted(hide, None));
    assert_eq!(world.table, rows(&[], Some("a")));
}

#[test]
fn an_arrows_sort_stopped_says_its_step_stopped() {
    let mut world = World::file();
    let sort = world.arrow(Some(by("a"))).expect("an entry");

    world.stop_sort();
    assert!(world.stopped(sort));
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
}

#[test]
fn an_arrow_pressed_while_an_index_builds_goes_with_its_rows() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let index = world.job();

    world.arrow(Some(by("a")));
    // The index builds on; the copy is asked over it once it's in.
    assert_eq!(world.job(), index);
    world.index_in(6);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    world.copy_in();
    assert_eq!(world.table, rows(&["A"], Some("a")));
    assert!(world.counted(a, Some(6)));
}

#[test]
fn a_sorts_stop_says_its_step_stopped_and_keeps_the_steps_after() {
    let mut world = World::sorted();
    let sort = world.step(rows(&[], Some("x")));
    let hide = world.step(rows(&[], Some("x")));

    world.stop_sort();
    assert!(world.stopped(sort));
    // The hide keeps its step over the sort on screen.
    assert_eq!(world.current, Some(hide));
    assert_eq!(world.log[hide as usize].state, Some(rows(&[], Some("s"))));
    assert_eq!(world.controller, rows(&[], Some("s")));
    assert_eq!(world.table, rows(&[], Some("s")));
}

#[test]
fn a_sort_cleared_before_the_one_stopped_stays_cleared() {
    let mut world = World::sorted();
    world.step(rows(&["B"], Some("s")));
    let clear = world.step(rows(&["B"], None));
    let sort = world.step(rows(&["B"], Some("t")));
    let every = world.step(rows(&[], Some("t")));
    assert_eq!(world.machine.stage(), Stage::SortCopy);

    world.stop_sort();
    assert!(world.stopped(sort));
    // The clear and the step after it stand: every row, in the file's
    // order, at once.
    assert!(!world.stopped(clear));
    assert_eq!(world.current, Some(every));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.table, Rows::default());
    assert!(world.counted(every, None));
    assert!(world.running.is_empty());
}

#[test]
fn a_sorts_stop_inside_an_action_goes_back_whole() {
    let mut world = World::file();
    // `filter A; sort x`, one action.
    let action = world.step(rows(&["A"], Some("x")));
    world.index_in(5);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);

    world.stop_sort();
    assert!(world.stopped(action));
    assert_eq!(world.current, Some(0));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.table, Rows::default());
    assert!(world.tables.is_empty());
}

#[test]
fn rows_waiting_under_another_sort_wait_on_with_the_one_on_screen() {
    let mut world = World::sorted();
    let a = world.step(rows(&["A"], Some("s")));
    let sort = world.step(rows(&["A"], Some("x")));
    world.index_in(5);

    world.stop_sort();
    // The sort's step stopped; the filter's rows wait on for their copy
    // in the order on screen.
    assert!(world.stopped(sort));
    assert_eq!(world.current, Some(a));
    assert_eq!(world.controller, rows(&["A"], Some("s")));
    assert!(matches!(
        world.started.last(),
        Some(Effect::StartCopy { sort, over: Over::ToCome, .. }) if *sort == by("s")
    ));
    world.copy_in();
    assert!(world.counted(a, Some(5)));
    assert_eq!(world.table, rows(&["A"], Some("s")));
}

#[test]
fn a_step_that_set_a_sort_that_cant_be_had_fails() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let sort = world.step(rows(&["A"], Some("x")));
    world.index_in(5);

    world.fail("no memory");
    // The sort's step fails with the reason; the rows land without it,
    // the filter's step counted. No step says a sort was lost: none was.
    assert_eq!(
        *world.reply(sort),
        Reply::Ended(End::Failed("no memory".into()))
    );
    assert_eq!(world.current, Some(a));
    assert_eq!(world.table, rows(&["A"], None));
    assert!(world.counted(a, Some(5)));
    assert!(
        !world
            .log
            .iter()
            .any(|entry| matches!(entry.reply, Reply::Added(Added::CouldntKeepSort { .. })))
    );
}

#[test]
fn a_sort_on_screen_that_fails_is_its_steps_refusal() {
    let mut world = World::sorted();
    let sort = world.step(rows(&[], Some("x")));

    world.fail("no memory");
    assert_eq!(
        *world.reply(sort),
        Reply::Ended(End::Failed("no memory".into()))
    );
    assert_eq!(world.controller, rows(&[], Some("s")));
    assert_eq!(world.table, rows(&[], Some("s")));
    assert_eq!(world.machine.stage(), Stage::AtRest);
}

#[test]
fn a_filter_cleared_and_typed_back_is_answered_with_the_rows_on_screen() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.index_in(10);
    let clear = world.step(Rows::default());
    assert_eq!(world.table, Rows::default());
    assert!(world.counted(clear, None));

    // Asked, then asked back before it lands.
    let a = world.step(rows(&["A"], None));
    let back = world.step(Rows::default());
    assert!(world.counted(back, None));
    assert!(world.says(a, Said::NotCounted));
    assert!(world.running.is_empty());
}

#[test]
fn a_view_closed_while_it_counts_says_so() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    world.index_in(10);
    let b = world.step(rows(&["A", "B"], None));
    world.send(Event::Parked);
    let held = world.job();
    world.index_in(5);
    // Landed while parked: its table takes its index at once, and only
    // the notice's line waits for its showing.
    assert_eq!(world.machine.held().len(), 1);
    assert_eq!(world.table_index, Some(held));

    world.send(Event::Closed);
    assert!(world.counted(a, Some(10)));
    assert!(world.counted(b, Some(5)));
    // The index it reads is its table's to drop.
    assert_eq!(
        world.tables,
        world.table_index.into_iter().collect::<BTreeSet<_>>()
    );
    assert!(world.running.is_empty());
}

#[test]
fn a_filter_stopped_under_an_arrows_sort_says_no_going_back() {
    let mut world = World::file();
    world.arrow(Some(by("x")));
    // Typed while the arrow's copy builds: its state carries the sort.
    let a = world.step(rows(&["A"], Some("x")));

    world.send(Event::StopBuild { refused: None });
    // The step stopped, the view back on the opening's rows: the arrow's
    // sort, which no entry before it had, goes with the step.
    assert!(world.stopped(a));
    assert_eq!(world.current, Some(0));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.stopped_back(), 0);
    assert!(world.running.is_empty());
}

#[test]
fn a_sorts_stop_over_a_going_back_and_a_sort_typed_after_builds_nothing() {
    let mut world = World::file();
    let sort_a = world.step(rows(&[], Some("a")));
    world.copy_in();
    world.step(rows(&[], Some("b")));
    world.copy_in();
    world.undo();
    let sort_c = world.step(rows(&[], Some("c")));

    let effects = world.send(Event::StopSort { refused: None });
    // c's step stopped, and the going back with it: sort b stays, and no
    // copy of a is started where one was just stopped.
    assert!(world.stopped(sort_c));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::StartCopy { .. }))
    );
    assert_eq!(world.table, rows(&[], Some("b")));
    assert_eq!(world.controller, rows(&[], Some("b")));
    assert_eq!(world.stopped_back(), 1);
    assert!(world.counted(sort_a, None));
}

#[test]
fn a_view_closed_mid_build_gives_its_job_up() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], None));
    let job = world.job();

    let effects = world.send(Event::Closed);
    assert!(effects.contains(&Effect::GiveUp { job }));
    assert!(world.says(a, Said::Closed));
    // Its answer, late: only its table goes.
    let effects = world.send(Event::IndexIn { job, count: 1 });
    assert_eq!(effects, [Effect::DropTable { job }]);
}

// What the model test found (`model.rs`), each as its shortest sequence.

#[test]
fn a_going_back_refused_is_said_where_its_stop_closes_a_parked_view() {
    let mut world = World::view(false, false, rows(&[], Some("s")));
    world.send(Event::Parked);
    world.step(rows(&["Z"], Some("s")));
    world.step(rows(&["Z", "A"], Some("s")));
    // The controller would refuse the state A's Stop goes back to.
    world.refuses = Some(rows(&["Z"], Some("s")));

    world.stop_filter("A");
    // The view's first rows never came, so the Stop closes it; the refusal
    // is said at once, on the view shown in its place, never held for a
    // view that won't be shown.
    assert!(world.closed);
    assert!(
        world
            .notices
            .iter()
            .any(|notice| matches!(notice, Notice::Back(_)))
    );
}

#[test]
fn a_sorts_stop_over_a_going_back_and_a_filter_typed_after_clears_the_sort() {
    let mut world = World::file();
    let sort = world.step(rows(&[], Some("t")));
    world.undo();
    world.back(sort);
    let c = world.step(rows(&["C"], Some("t")));
    world.index_in(10);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);

    // No waiting step set the sort (the way back asked it), so the Stop
    // ends none: it is the visitor's own step, "Clear the sort", and the
    // rows to come come unsorted. The filter's step keeps what it asked.
    let clear = world.stop_sort().expect("the sort's Stop as a step");
    assert_eq!(world.table, rows(&["C"], None));
    assert!(world.counted(c, Some(10)));
    assert!(world.counted(clear, Some(10)));
    assert_eq!(world.log[c as usize].state, Some(rows(&["C"], Some("t"))));
    assert_eq!(world.log[clear as usize].state, Some(rows(&["C"], None)));
    assert_eq!(world.log[sort as usize].state, Some(rows(&[], Some("t"))));
    assert!(world.running.is_empty());
    assert_eq!(world.stopped_back(), 0);
    // `undo` from it asks the sort again.
    assert_eq!(world.undo(), Some(c));
    assert_eq!(world.controller, rows(&["C"], Some("t")));
}

#[test]
fn a_sorts_stop_that_would_leave_the_going_backs_sort_asked_stops_it_whole() {
    let mut world = World::file();
    let a = world.step(rows(&["A"], Some("t")));
    world.index_in(10);
    world.copy_in();
    world.undo();
    assert_eq!(world.table, Rows::default());
    world.back(a);
    world.index_in(10);
    let s = world.step(rows(&["A"], Some("s")));
    let t = world.step(rows(&["A"], Some("t")));

    world.stop_sort();
    // Both steps set a sort and end; the entry gone back to would be
    // current, asking the sort just stopped. The going back stops too.
    assert!(world.stopped(s));
    assert!(world.stopped(t));
    assert_eq!(world.stopped_back(), 1);
    assert_eq!(world.table, Rows::default());
    assert!(world.counted(a, Some(10)));
    assert!(world.running.is_empty());
}

#[test]
fn an_arrows_sort_goes_with_a_filter_that_fails() {
    let mut world = World::file();
    let s = world.step(rows(&[], Some("s")));
    world.step(rows(&["C"], Some("s")));
    world.arrow(Some(by("t")));

    world.fail("it needs more memory than is free");
    // The filter's step failed; the sort's step is current, its copy
    // asked again, and no arrow's sort is left asked.
    assert_eq!(world.controller, rows(&[], Some("s")));
    // So the sort's Stop stops that step, as it would have.
    world.stop_sort();
    assert!(world.stopped(s));
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
}

#[test]
fn an_openings_sort_that_cant_be_kept_is_a_step_taken_from_nothing() {
    let mut world = World::view(false, false, rows(&["C"], Some("t")));
    world.index_in(10);
    world.fail("it needs more memory than is free");
    // The view's first rows come unsorted, and a step says so.
    assert_eq!(world.table, rows(&["C"], None));
    assert!(world.counted(0, Some(10)));
    let said = world.current.expect("a current entry");
    assert!(matches!(
        world.log[said as usize].reply,
        Reply::Added(Added::CouldntKeepSort { .. })
    ));
    // No entry is before the opening: `undo` from the step has nowhere
    // in the view to go, as from the view's first step, and never asks
    // the opening's sort again.
    assert_eq!(world.log[said as usize].from, None);
    assert_eq!(world.undo(), None);
    assert!(world.running.is_empty());
}

#[test]
fn the_same_with_a_step_that_changed_no_rows_since_the_opening() {
    let mut world = World::view(false, false, rows(&["C"], Some("t")));
    let hide = world.step(rows(&["C"], Some("t")));
    world.index_in(10);
    world.fail("it needs more memory than is free");
    assert_eq!(world.table, rows(&["C"], None));
    assert!(world.counted(hide, Some(10)));
    // The step is taken from before the first entry that asked the sort,
    // the opening, not from before the one left current: `undo` never
    // asks the opening's sort again.
    let said = world.current.expect("a current entry");
    assert_eq!(world.log[said as usize].from, None);
    assert_eq!(world.undo(), None);
}

#[test]
fn a_going_back_is_kept_while_a_step_taken_from_it_is_gone_back_to() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.index_in(10);
    let b = world.step(rows(&["A", "B"], None));
    world.step(rows(&["A"], None));
    // Back to B's entry, said not counted for good: a going back.
    world.back(b);
    let hide = world.step(rows(&["A", "B"], None));
    world.step(rows(&["A", "B"], Some("t")));
    // `undo` to the hide, taken from B's entry and waiting on it still.
    assert_eq!(world.undo(), Some(hide));

    world.stop_filter("B");
    // No step added B: the going back is what's built, so it stops, and
    // a step says so. The hide keeps its step over the rows on screen.
    assert_eq!(world.stopped_back(), 1);
    assert!(world.says(b, Said::NotCounted));
    assert!(world.counted(hide, Some(10)));
    assert_eq!(world.table, rows(&["A"], None));
    assert!(world.running.is_empty());
}

// A refusal's line, and the fallback a refused sort goes back to, as the
// browser runs found them (`docs/DECISIONS.md`, "Scope", 2026-12-04).

#[test]
fn a_refusals_line_stays_while_its_fallbacks_rows_land() {
    // Parked: a duplicate sorted by `a`, `sort b` refused, shown.
    let mut world = World::view(false, false, rows(&[], Some("a")));
    let b = world.step(rows(&[], Some("b")));
    world.send(Event::Parked);
    world.fail("no memory");
    assert_eq!(
        *world.reply(b),
        Reply::Ended(End::Failed("no memory".into()))
    );
    assert_eq!(world.line, None, "held while parked");
    world.send(Event::Shown);
    let refused = Some(Notice::CouldntSort("no memory".into()));
    assert_eq!(world.line, refused);
    // Back to its opening's sort, whose copy is built again and lands in
    // an event of its own: the line stays.
    assert_eq!(world.controller, rows(&[], Some("a")));
    world.copy_in();
    assert_eq!(world.table, rows(&[], Some("a")));
    assert_eq!(world.line, refused);

    // Shown throughout, the same.
    let mut world = World::view(false, false, rows(&[], Some("a")));
    world.step(rows(&[], Some("b")));
    world.fail("no memory");
    world.copy_in();
    assert_eq!(world.table, rows(&[], Some("a")));
    assert_eq!(world.line, refused);
    // The visitor's next action clears it.
    world.step(rows(&["A"], Some("a")));
    assert_eq!(world.line, None);
}

#[test]
fn an_unfiltered_openings_sort_that_cant_be_kept_is_a_step_taken_from_nothing() {
    let mut world = World::view(false, false, rows(&[], Some("a")));
    let b = world.step(rows(&[], Some("b")));
    world.send(Event::Parked);
    world.fail("no memory for b");
    world.send(Event::Shown);
    world.fail("no memory for a");
    // The rows stay unsorted, the sort's step failed, and a step says the
    // opening's sort couldn't be kept, taken from nothing.
    assert_eq!(world.table, Rows::default());
    assert_eq!(world.controller, Rows::default());
    assert_eq!(
        *world.reply(b),
        Reply::Ended(End::Failed("no memory for b".into()))
    );
    let said = world.current.expect("a current entry");
    assert_eq!(
        world.log[said as usize].reply,
        Reply::Added(Added::CouldntKeepSort {
            sort: by("a"),
            why: "no memory for a".into()
        })
    );
    assert_eq!(world.log[said as usize].from, None);
    assert_eq!(
        world.line,
        Some(Notice::CouldntSort("no memory for a".into()))
    );
    // The opening keeps its sort: the way back on it asks it again.
    assert_eq!(world.log[0].state, Some(rows(&[], Some("a"))));
    assert_eq!(world.undo(), None);
    world.back(0);
    assert_eq!(world.controller, rows(&[], Some("a")));
    assert!(!world.running.is_empty());
}

#[test]
fn a_held_refusal_outlasts_a_stop_on_its_parked_view() {
    let mut world = World::view(false, false, rows(&[], Some("a")));
    world.step(rows(&[], Some("b")));
    world.send(Event::Parked);
    world.fail("no memory");
    // A Stop from the Engine tab, the view still parked: nothing seen is
    // cleared.
    world.stop_sort();
    assert_eq!(world.line, None);
    world.send(Event::Shown);
    assert_eq!(world.line, Some(Notice::CouldntSort("no memory".into())));
}

#[test]
fn only_the_visitors_action_that_meets_something_clears_a_refusals_line() {
    let mut world = World::view(false, false, rows(&[], Some("a")));
    world.step(rows(&[], Some("b")));
    world.fail("no memory");
    world.copy_in();
    let refused = Some(Notice::CouldntSort("no memory".into()));
    assert_eq!(world.line, refused);
    // The table's own clear of a sort it refused: no press.
    world.unsorted();
    assert_eq!(world.table, Rows::default());
    assert_eq!(world.line, refused);
    // Presses and Stops that meet nothing.
    world.arrow(None);
    world.send(Event::StopSort { refused: None });
    world.send(Event::StopBuild { refused: None });
    world.send(Event::StopFilter {
        filter: filter("A"),
        refused: None,
    });
    assert_eq!(world.line, refused);
    world.arrow(Some(by("c")));
    assert_eq!(world.line, None);
}

#[test]
fn the_way_back_clears_a_refused_way_backs_line() {
    // A Stop's way back refused, said in the line.
    let mut world = World::file();
    world.step(rows(&["B"], None));
    let b_and_c = world.step(rows(&["B", "C"], None));
    world.refuses = Some(rows(&["B"], None));
    world.stop_filter("C");
    assert!(matches!(world.line, Some(Notice::Back(_))));
    // The way back is the visitor's: its event clears the line first,
    // the one place that does.
    world.back(0);
    assert_eq!(world.line, None);
    assert_ne!(world.current, Some(b_and_c));
}

// What the review of the machine's contract found (2026-12-04): every
// Stop checked as the others are, a task's rows' count the machine's, and
// a state refused as the log falls back said by the machine.

#[test]
fn a_sorts_stop_whose_way_back_is_refused_stops_the_whole_build() {
    let mut world = World::file();
    let b = world.step(rows(&["B"], None));
    let sorted = world.step(rows(&["B"], Some("s")));
    world.index_in(10);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    // The sort's Stop alone would make B's step current again, whose state
    // the controller would refuse.
    world.refuses = Some(rows(&["B"], None));

    world.stop_sort();
    // The whole build stopped in its place, as one filter's Stop does:
    // both steps, the rows on screen kept, the refusal said.
    assert!(world.stopped(b));
    assert!(world.stopped(sorted));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.table, Rows::default());
    assert!(world.running.is_empty());
    assert_eq!(world.line, Some(Notice::Back(REFUSED.into())));
}

#[test]
fn a_sorts_stop_whose_way_back_is_taken_stops_the_sort_alone() {
    // As above, with nothing refused: the sort's step alone stops, and B's
    // rows come.
    let mut world = World::file();
    let b = world.step(rows(&["B"], None));
    let sorted = world.step(rows(&["B"], Some("s")));
    world.index_in(10);

    world.stop_sort();
    assert!(world.stopped(sorted));
    assert!(world.counted(b, Some(10)));
    assert_eq!(world.table, rows(&["B"], None));
    assert_eq!(world.line, None);
}

#[test]
fn a_view_a_task_makes_counts_the_rows_it_was_made_with() {
    // Every group's rows: their index is the task's, so the machine knows
    // their count only as it's told.
    let mut world = World::view(true, true, Rows::default());
    world.send(Event::Made { count: Some(700) });
    assert_eq!(world.machine.stage(), Stage::AtRest);
    // A step that changes no rows, and a sort over the rows on screen:
    // each counted with the task's rows.
    let hide = world.step(Rows::default());
    assert!(world.counted(hide, Some(700)));
    let sorted = world.step(rows(&[], Some("s")));
    world.copy_in();
    assert!(world.counted(sorted, Some(700)));
}

#[test]
fn a_state_refused_as_the_log_falls_back_is_said_held_while_parked() {
    let mut world = World::file();
    world.send(Event::BackRefused {
        why: REFUSED.into(),
    });
    assert_eq!(world.line, Some(Notice::Back(REFUSED.into())));

    // Parked: held until it's shown, as every line about its rows is.
    let mut world = World::file();
    world.send(Event::Parked);
    world.send(Event::BackRefused {
        why: REFUSED.into(),
    });
    assert!(world.notices.is_empty());
    world.send(Event::Shown);
    assert_eq!(world.line, Some(Notice::Back(REFUSED.into())));
}

#[test]
fn a_sorts_stop_takes_what_its_action_added_from_the_steps_after() {
    // From the model test (seed 36900): an action adding a filter and
    // setting the sort, the same action again (a step that changes no
    // rows), the filter's index in. The sort's Stop says the action
    // stopped, whole: the step after it keeps its step over the rows on
    // screen, never the filter of a step said stopped.
    let mut world = World::file();
    let action = world.step(rows(&["Z"], Some("s")));
    let again = world.step(rows(&["Z"], Some("s")));
    world.index_in(0);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);

    world.stop_sort();
    assert!(world.stopped(action));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.table, Rows::default());
    assert!(world.running.is_empty());
    assert!(world.counted(again, None));
}

#[test]
fn a_sorts_stop_gives_the_steps_after_what_its_action_cleared() {
    // An action clearing the filter on screen and setting the sort, then a
    // step that changes no rows: the sort's Stop gives that step the
    // filter back, the rows on screen.
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.index_in(10);
    let action = world.step(rows(&[], Some("s")));
    let again = world.step(rows(&[], Some("s")));
    assert_eq!(world.machine.stage(), Stage::RowsCopy);

    world.stop_sort();
    assert!(world.stopped(action));
    assert_eq!(world.controller, rows(&["A"], None));
    assert_eq!(world.table, rows(&["A"], None));
    assert!(world.running.is_empty());
    assert!(world.counted(again, Some(10)));
}

#[test]
fn a_sorts_failure_takes_what_its_action_changed_from_the_steps_after() {
    // From the model test (seed 40360): an action adding a filter and
    // setting the sort, then a step that changes no rows (a hide), and the
    // sort's copy refused. The action fails whole: the step after it keeps
    // its own step over the rows the action was taken from, never a filter
    // only the failed step asked.
    let mut world = World::sorted();
    let action = world.step(rows(&["B"], Some("x")));
    let hide = world.step(rows(&["B"], Some("x")));
    world.index_in(5);
    world.fail("it needs more memory than is free");

    assert!(matches!(world.reply(action), Reply::Ended(End::Failed(_))));
    assert_eq!(world.controller, rows(&[], Some("s")));
    assert_eq!(world.table, rows(&[], Some("s")));
    assert!(world.running.is_empty());
    assert_eq!(world.log[hide as usize].state, Some(rows(&[], Some("s"))));
}

#[test]
fn a_sorts_failure_keeps_the_steps_after_their_own_filters() {
    // As above, with a filter typed after the action: it keeps its own
    // filter over the rows the action was taken from, built again.
    let mut world = World::sorted();
    world.step(rows(&["B"], Some("x")));
    let c = world.step(rows(&["B", "C"], Some("x")));
    world.index_in(5);
    world.fail("it needs more memory than is free");

    assert_eq!(world.controller, rows(&["C"], Some("s")));
    assert_eq!(world.building(), Some(vec![filter("C")]));
    world.index_in(7);
    world.copy_in();
    assert_eq!(world.table, rows(&["C"], Some("s")));
    assert!(world.counted(c, Some(7)));
}

impl World {
    /// From the model test (seed 106887): a hide taken while the way
    /// back's build runs, the way back elsewhere (the going back it waited
    /// behind left behind), then the way back on the hide, whose build is
    /// that going back's now. The hide's entry.
    fn lone_later() -> (Self, EntryId) {
        let mut world = World::file();
        world.step(rows(&["C"], None));
        world.step(rows(&["C"], None));
        world.step(rows(&["C", "B"], None));
        world.fail("the value isn't a number");
        world.back(0);
        world.back(2);
        let hide = world.step(rows(&["C"], None));
        world.back(1);
        world.back(hide);
        assert_eq!(world.machine.stage(), Stage::Index);
        assert!(
            world
                .machine
                .pending()
                .all(|waiting| waiting.came == Came::Later)
        );
        (world, hide)
    }
}

#[test]
fn a_stop_where_only_a_later_step_gone_back_to_waits_stops_going_back() {
    let (mut world, hide) = World::lone_later();
    world.send(Event::StopBuild { refused: None });
    // Its build was the going back's: the hide is left as it was, as a
    // going back is, said never counted, and a step says the going back
    // stopped, the rows as they were.
    assert_eq!(world.stopped_back(), 1);
    assert!(world.says(hide, Said::GoingBackStopped));
    assert_eq!(world.log[hide as usize].state, Some(rows(&["C"], None)));
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
    // Its way back tries again.
    world.back(hide);
    assert_eq!(world.building(), Some(vec![filter("C")]));
}

#[test]
fn a_failure_where_only_a_later_step_gone_back_to_waits_is_a_going_back_refused() {
    let (mut world, hide) = World::lone_later();
    world.fail("it needs more memory than is free");
    // As any going back refused (Q1 of the table): a step names the entry
    // it couldn't reach, the rows as they were; the hide left as it was.
    let said = world.log.last().expect("a step");
    assert_eq!(
        said.reply,
        Reply::Added(Added::CouldntGoBack {
            to: hide,
            why: "it needs more memory than is free".into()
        })
    );
    assert!(world.says(hide, Said::GoingBackFailed));
    assert_eq!(world.log[hide as usize].state, Some(rows(&["C"], None)));
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
}

#[test]
fn a_sorts_failure_gives_the_steps_after_the_filters_on_screen_in_their_order() {
    // From the code review of the fix above: the rows on screen are
    // [N, B]; a step clearing N waits; an action clears B, adds C, and
    // sets the sort; steps after it add N, then B. The sort's copy fails:
    // the last step's own filters, without C, are the ones on screen
    // (rebuilt as [B, N]: the same filters), so nothing is built and it's
    // counted, and they keep the screen's order, so no chip moves.
    let mut world = World::file();
    world.step(rows(&["N"], None));
    world.index_in(10);
    world.step(rows(&["N", "B"], None));
    world.index_in(5);
    world.step(rows(&["B"], None));
    world.step(rows(&["C"], Some("s")));
    world.step(rows(&["C", "N"], Some("s")));
    let last = world.step(rows(&["C", "N", "B"], Some("s")));
    world.index_in(5);
    world.fail("it needs more memory than is free");

    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert_eq!(world.controller, rows(&["N", "B"], None));
    assert_eq!(drawn(&world.controller), ["N", "B"]);
    assert_eq!(
        world.log[last as usize].state.as_ref().map(drawn),
        Some(vec!["N", "B"])
    );
    assert!(world.running.is_empty());
    assert!(world.counted(last, Some(5)));
}

// What the model test found once its engine could stop
// (`rows/model/recovering.rs`), in cells older than that: none needs a
// stop.

#[test]
fn a_refused_index_under_a_going_back_and_a_step_refuses_both_at_once() {
    let mut world = World::file();
    let z = world.step(rows(&["Z"], None));
    world.back(0);
    world.back(z);
    let sort = world.step(rows(&["Z"], Some("s")));
    let started = world.started.len();
    world.fail("no memory");
    // The step ends, and the going back under it asked the same index:
    // refused with it, never asked once more.
    assert_eq!(
        *world.reply(sort),
        Reply::Ended(End::Failed("no memory".into()))
    );
    assert!(matches!(
        world.log.last().map(|entry| &entry.reply),
        Some(Reply::Added(Added::CouldntGoBack { to, .. })) if *to == z
    ));
    assert_eq!(world.started.len(), started);
    assert!(world.running.is_empty());
    assert_eq!(world.controller, Rows::default());
}

#[test]
fn a_refused_sort_goes_back_to_the_arrows_it_was_asked_over() {
    let mut world = World::file();
    let both = world.step(rows(&["Z"], Some("s")));
    let clear = world.step(rows(&[], Some("s")));
    let arrow = world.arrow(Some(by("t"))).expect("an entry");
    let again = world.step(rows(&[], Some("s")));
    world.fail("no memory");
    assert_eq!(
        *world.reply(again),
        Reply::Ended(End::Failed("no memory".into()))
    );
    // The arrow's is a step too: its copy is what's asked now.
    assert_eq!(world.controller, rows(&[], Some("t")));
    assert_eq!(world.current, Some(arrow));
    world.copy_in();
    assert_eq!(world.table, rows(&[], Some("t")));
    assert!(world.says(both, Said::NotCounted));
    assert!(world.counted(clear, None) && world.counted(arrow, None));
}

#[test]
fn a_sorts_stop_never_drops_the_sort_the_rows_on_screen_have() {
    let mut world = World::file();
    world.step(rows(&["B"], Some("t")));
    world.index_in(10);
    world.copy_in();
    let s = world.step(rows(&["B"], Some("s")));
    let hide = world.step(rows(&["B"], Some("s")));
    // Clears the filter and sets the sort the rows on screen have.
    let clear = world.step(rows(&[], Some("t")));
    assert_eq!(world.stop_sort(), None);
    assert!(world.stopped(s) && world.stopped(clear));
    // The hide is kept over the rows on screen, under the sort they
    // have: nothing is built for it, whichever sort was stopped.
    assert_eq!(
        world.log[hide as usize].state,
        Some(rows(&["B"], Some("t")))
    );
    assert_eq!(world.table, rows(&["B"], Some("t")));
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert!(world.counted(hide, Some(10)));
}

#[test]
fn a_later_step_over_rows_never_chosen_is_kept_over_the_step_before_the_one_that_failed() {
    // Every group's rows, opened filtered and sorted: no rows are chosen
    // until their index is in.
    let mut world = World::view(true, false, rows(&["C"], Some("t")));
    let clear = world.step(rows(&[], Some("t")));
    let hide = world.step(rows(&[], Some("t")));
    world.fail("no memory");
    assert_eq!(
        *world.reply(clear),
        Reply::Ended(End::Failed("no memory".into()))
    );
    // Kept over the opening's rows, whose index is asked: over rows
    // nobody chose it would ask the refused index again, for good.
    assert_eq!(
        world.log[hide as usize].state,
        Some(rows(&["C"], Some("t")))
    );
    assert_eq!(world.building(), Some(vec![filter("C")]));
    // Refused too, the view's first rows couldn't be had: it closes.
    world.fail("no memory");
    assert!(world.closed && world.running.is_empty());
}

#[test]
fn a_sorts_stop_keeps_no_stopped_sort_over_rows_that_never_had_it() {
    // From the code review of the fix above: the rows on screen keep a
    // sort through its Stop only where it is the one they have. Here they
    // have none: a going back asks `s`, a step over it changes nothing, a
    // step adds a filter, and two steps set `t`, then `s` again.
    let mut world = World::file();
    world.step(rows(&["B"], None));
    world.index_in(10);
    let sorted = world.step(rows(&["B"], Some("s")));
    world.copy_in();
    world.step(rows(&["B"], None));
    world.back(sorted);
    let hide = world.step(rows(&["B"], Some("s")));
    let more = world.step(rows(&["B", "C"], Some("s")));
    let other = world.step(rows(&["B", "C"], Some("t")));
    let again = world.step(rows(&["B", "C"], Some("s")));
    // Their index is in: the sort's copy is what builds.
    world.index_in(5);
    assert_eq!(world.stop_sort(), None);
    assert!(world.stopped(other) && world.stopped(again));
    // Neither step left keeps the sort that was stopped, so `undo` from
    // the filter's step asks no copy for it.
    assert_eq!(world.log[hide as usize].state, Some(rows(&["B"], None)));
    assert_eq!(
        world.log[more as usize].state,
        Some(rows(&["B", "C"], None))
    );
    assert_eq!(world.controller, rows(&["B", "C"], None));
}

// Filters as a set (`docs/DECISIONS.md`, "Scope", 2026-12-06): the same
// filters in another order are the same rows.

/// Each filter's column, in the order drawn.
fn drawn(rows: &Rows) -> Vec<&str> {
    rows.filters
        .iter()
        .map(|filter| filter.column.as_str())
        .collect()
}

#[test]
fn going_back_to_the_filters_on_screen_in_another_order_builds_nothing() {
    // [A, B] landed keeping 5; A is cleared, then added again: [B, A].
    let mut world = World::two_filters_landed();
    let both = world.current.unwrap();
    world.step(rows(&["B"], None));
    world.index_in(7);
    let again = world.step(rows(&["B", "A"], None));
    world.index_in(5);
    let started = world.started.len();

    // The way back to [A, B]: the rows on screen, written the other way.
    world.back(both);
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert_eq!(world.started.len(), started, "no build for the same rows");
    assert!(world.running.is_empty());
    assert!(world.counted(both, Some(5)) && world.counted(again, Some(5)));
    // The order is what draws: the entry's, from the controller on.
    assert_eq!(drawn(&world.controller), ["A", "B"]);
    assert_eq!(drawn(world.machine.shown()), ["A", "B"]);
    assert_eq!(drawn(world.machine.asked()), ["A", "B"]);
}

#[test]
fn a_step_asking_the_filters_on_screen_in_another_order_is_answered_at_once() {
    let mut world = World::two_filters_landed();
    let started = world.started.len();
    let other = world.step(rows(&["B", "A"], None));
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert_eq!(world.started.len(), started);
    assert!(world.counted(other, Some(5)));
    assert_eq!(drawn(world.machine.shown()), ["B", "A"]);
}

#[test]
fn a_step_that_brings_back_the_filters_on_screen_gives_up_the_build() {
    // [A, B] on screen; A cleared, its index building; A added again.
    let mut world = World::two_filters_landed();
    let cleared = world.step(rows(&["B"], None));
    assert_eq!(world.building(), Some(vec![filter("B")]));
    let added = world.step(rows(&["B", "A"], None));
    // The rows on screen are the ones asked: nothing is built for them.
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert!(world.running.is_empty());
    assert!(world.says(cleared, Said::NotCounted));
    assert!(world.counted(added, Some(5)));
    assert_eq!(world.table, rows(&["A", "B"], None));
}

#[test]
fn a_build_out_for_the_same_filters_in_another_order_is_kept() {
    let mut world = World::file();
    let first = world.step(rows(&["A", "B"], None));
    world.step(rows(&["B"], None));
    let other = world.step(rows(&["B", "A"], None));
    let started = world.started.len();

    // The way back to [A, B] while [B, A]'s index builds: the same index.
    world.back(first);
    assert_eq!(world.started.len(), started, "one index for one set");
    assert_eq!(world.building(), Some(vec![filter("B"), filter("A")]));
    world.index_in(5);
    assert!(world.counted(first, Some(5)));
    assert!(world.counted(other, Some(5)));
    assert_eq!(world.table, rows(&["A", "B"], None));
    assert_eq!(drawn(&world.table), ["A", "B"]);
}

#[test]
fn an_index_in_hand_fits_the_same_filters_in_another_order() {
    // [B, A] under a sort: their index is in, their copy builds.
    let mut world = World::file();
    let first = world.step(rows(&["A", "B"], Some("s")));
    world.step(rows(&["B"], Some("s")));
    world.step(rows(&["B", "A"], Some("s")));
    world.index_in(5);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    let (started, held) = (world.started.len(), world.machine.in_hand());

    // Going back to [A, B] keeps the index, and the copy over it.
    world.back(first);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    assert_eq!(world.machine.in_hand(), held);
    assert_eq!(world.started.len(), started);
    world.copy_in();
    assert!(world.counted(first, Some(5)));
    assert_eq!(world.table, rows(&["A", "B"], Some("s")));
}

#[test]
fn a_failed_index_ends_the_steps_that_asked_its_filters_in_any_order() {
    // Two steps wait for one set of filters, written two ways.
    let mut world = World::file();
    let first = world.step(rows(&["A", "B"], None));
    world.step(rows(&["B"], None));
    let other = world.step(rows(&["B", "A"], None));
    world.back(first);
    world.fail("no memory");
    // The step gone back to still waited as its own: it ends with the
    // index, whichever way its filters were written when it was asked.
    assert_eq!(
        *world.reply(first),
        Reply::Ended(End::Failed("no memory".into()))
    );
    assert!(world.running.is_empty());
    assert_eq!(world.controller, Rows::default());
    assert!(world.says(other, Said::NotCounted));
}

/// "Show rows", a duplicate of a filtered view, a kept or a linked one:
/// nothing of the file's is drawn before its filters' rows are in.
#[test]
fn a_view_opened_with_filters_draws_no_rows_until_theirs_are_in() {
    let mut view = World::view(false, false, rows(&["status"], None));
    assert!(view.machine.rows_to_come() && view.machine.counting());
    view.index_in(12);
    assert!(!view.machine.rows_to_come());
    assert!(view.counted(0, Some(12)));
    assert_eq!(view.table, rows(&["status"], None));

    // With a sort, they wait for its copy too.
    let mut view = World::view(false, false, rows(&["status"], Some("name")));
    view.index_in(12);
    assert!(view.machine.rows_to_come());
    view.copy_in();
    assert!(!view.machine.rows_to_come());

    // With none, its source's rows are its own from the start.
    let view = World::view(false, false, rows(&[], None));
    assert!(!view.machine.rows_to_come());
}

/// Its filters taken off before their rows are in: every row lands, never
/// "at rest" over a table that has none.
#[test]
fn every_row_lands_on_a_view_that_has_drawn_none() {
    let mut view = World::view(false, false, rows(&["status"], None));
    let clear = view.step(rows(&[], None));
    assert!(!view.machine.rows_to_come());
    assert!(view.counted(clear, None));
    assert!(
        view.started
            .iter()
            .any(|effect| matches!(effect, Effect::StartIndex { .. }))
    );

    // Its build failing gives the same: the file's rows, and why.
    let mut view = World::view(false, false, rows(&["status"], None));
    view.fail("Out of memory.");
    assert!(!view.machine.rows_to_come());
    assert!(view.machine.job().is_none());
}

// What a mutation run found no case for: each fails on a change to the
// machine that no test noticed before.

#[test]
fn a_view_just_made_builds_nothing_until_it_is_shown() {
    let mut ids = Ids::default();
    let mut machine = Machine::view(false, false);
    let opened = Event::Opened {
        entry: 0,
        rows: rows(&["A"], None),
    };
    let starts = |effect: &Effect| matches!(effect, Effect::StartIndex { .. });
    assert!(!machine.handle(opened, &mut ids).iter().any(starts));
    assert_eq!(machine.job(), None);
    assert!(machine.handle(Event::Shown, &mut ids).iter().any(starts));
}

#[test]
fn a_view_is_being_made_until_its_task_answers() {
    assert!(!World::file().machine.making());
    for (answer, unmade) in [
        (Event::Made { count: Some(7) }, false),
        (Event::Unmade, true),
    ] {
        let mut view = World::view(false, true, Rows::default());
        assert!(view.machine.making());
        view.send(answer);
        assert!(!view.machine.making());
        assert_eq!(view.machine.is_unmade(), unmade);
    }
}

/// The sort's chip waits for its own copy, never for its filter's index,
/// nor for a copy of rows under the sort already on screen.
#[test]
fn a_sort_waits_only_while_its_own_copy_builds() {
    let mut world = World::file();
    world.step(rows(&[], Some("s")));
    assert!(world.machine.sort_waits());
    world.copy_in();
    assert!(!world.machine.sort_waits());

    world.step(rows(&["A"], Some("s")));
    assert!(!world.machine.sort_waits());
    world.index_in(10);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    assert!(!world.machine.sort_waits());
    world.copy_in();

    world.step(rows(&["B"], Some("t")));
    assert_eq!(world.machine.stage(), Stage::Index);
    assert!(!world.machine.sort_waits());
    world.index_in(5);
    assert!(world.machine.sort_waits());
    world.copy_in();
    assert!(!world.machine.sort_waits());
}

#[test]
fn rows_to_come_are_counted_once_their_index_is_in() {
    let mut world = World::file();
    assert_eq!(world.machine.counted(), None);
    world.step(rows(&["A"], Some("s")));
    assert_eq!(world.machine.counted(), None);
    world.index_in(10);
    assert_eq!(world.machine.counted(), Some(Some(10)));
    world.copy_in();
    assert_eq!(world.machine.counted(), None);
    // Every row needs no index: its count is the source's.
    world.step(rows(&[], Some("s")));
    assert_eq!(world.machine.counted(), Some(None));
}

/// Its step did more than add it, so the action goes back whole, with the
/// step after it.
#[test]
fn a_filters_stop_whose_step_set_a_sort_too_stops_the_whole_build() {
    let mut world = World::file();
    let both = world.step(rows(&["A"], Some("s")));
    let after = world.step(rows(&["A", "B"], Some("s")));
    world.stop_filter("A");
    assert!(world.stopped(both) && world.stopped(after));
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
}

/// The filters left are those on screen, so nothing is left to build for
/// the filter's step alone: the whole build stops, the sort asked with it.
#[test]
fn a_filters_stop_that_leaves_the_filters_on_screen_stops_the_whole_build() {
    let mut world = World::file();
    let filtered = world.step(rows(&["A"], None));
    let sorted = world.step(rows(&["A"], Some("s")));
    world.stop_filter("A");
    assert!(world.stopped(filtered) && world.stopped(sorted));
    assert_eq!(world.controller, Rows::default());
    assert!(world.running.is_empty());
}

#[test]
fn a_filters_stop_with_nothing_waiting_for_it_does_nothing() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    let before = world.machine.clone();
    let effects = world.send(Event::StopFilter {
        filter: filter("B"),
        refused: Some(REFUSED.into()),
    });
    assert!(effects.is_empty());
    assert_eq!(world.machine, before);
}

/// Its filters' index builds first: the sort has no build to stop.
#[test]
fn a_sort_has_no_stop_while_its_filters_index_builds() {
    let mut world = World::sorted();
    world.step(rows(&["A"], Some("s")));
    assert_eq!(world.machine.stage(), Stage::Index);
    assert_eq!(world.machine.sort_step(), None);
    world.index_in(10);
    assert_eq!(world.machine.sort_step(), Some(None));
}

#[test]
fn a_stop_that_meets_a_build_clears_a_refusals_line() {
    let line = Some(Notice::CouldntFilter("no memory".into()));
    // `C` refused, the filters before it build: a Stop of all of them, or
    // of one.
    for stop in [
        Event::StopBuild { refused: None },
        Event::StopFilter {
            filter: filter("B"),
            refused: None,
        },
    ] {
        let mut world = World::file();
        world.step(rows(&["A"], None));
        world.step(rows(&["A", "B"], None));
        world.step(rows(&["A", "B", "C"], None));
        world.fail("no memory");
        assert!(world.machine.job().is_some());
        assert_eq!(world.line, line);
        world.send(stop);
        assert_eq!(world.line, None);
    }
    // A refused sort, the one before it building.
    let mut world = World::file();
    world.step(rows(&[], Some("s")));
    world.step(rows(&[], Some("t")));
    world.fail("no memory");
    assert!(world.machine.job().is_some());
    assert_eq!(world.line, Some(Notice::CouldntSort("no memory".into())));
    world.send(Event::StopSort { refused: None });
    assert_eq!(world.line, None);
}

/// Its source's rows are drawn in the file's order until its copy is in.
#[test]
fn a_view_opened_with_a_sort_alone_draws_its_sources_rows_meanwhile() {
    let mut view = World::view(false, false, rows(&[], Some("s")));
    assert!(!view.machine.rows_to_come());
    assert_eq!(view.machine.stage(), Stage::SortCopy);
    view.copy_in();
    assert_eq!(view.table, rows(&[], Some("s")));
}

/// Gone back elsewhere since, it is a new going back: refused, a step of
/// its own.
#[test]
fn a_going_back_refused_again_from_another_entry_adds_a_step() {
    let mut world = World::two_filters_landed();
    let first = world.undo().expect("an entry to go back to");
    world.fail("no memory");
    let refusal = world.current.expect("the refusal's step");
    world.back(2);
    world.back(first);
    world.fail("no memory");
    assert_ne!(world.current, Some(refusal));
    assert_eq!(world.log[refusal as usize].rewritten, 0);
}

/// A going back's sort, over the filters on screen since a step after it:
/// it can't be had, so that step keeps the sort the rows have.
#[test]
fn a_going_backs_sort_refused_over_the_rows_on_screen_leaves_them_theirs() {
    let mut world = World::file();
    world.step(rows(&["B"], Some("t")));
    world.index_in(5);
    world.copy_in();
    world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    world.copy_in();
    world.undo();
    let after = world.step(rows(&["A"], Some("t")));
    assert_eq!(world.machine.stage(), Stage::SortCopy);
    let entries = world.log.len();
    world.fail("no memory");
    assert_eq!(world.table, rows(&["A"], Some("s")));
    assert_eq!(world.controller, rows(&["A"], Some("s")));
    assert!(world.counted(after, Some(10)));
    assert_eq!(world.log.len(), entries);
    assert!(world.running.is_empty());
}

/// Kept over the rows on screen: the way back to it asks nothing refused.
#[test]
fn a_later_step_over_a_going_back_refused_keeps_the_rows_on_screen() {
    let mut world = World::two_filters_landed();
    world.undo();
    let later = world.step(rows(&["A"], None));
    world.fail("no memory");
    let kept = Some(rows(&["A", "B"], None));
    assert_eq!(world.log[later as usize].state, kept);
}

/// A step that changed no rows doesn't make the going back's sort its own.
#[test]
fn a_sorts_stop_over_a_going_back_and_a_step_that_changed_no_rows_stops_it_whole() {
    let mut world = World::file();
    world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    world.copy_in();
    world.step(Rows::default());
    world.undo();
    let later = world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    assert_eq!(world.machine.stage(), Stage::RowsCopy);
    assert_eq!(world.stop_sort(), None);
    assert_eq!(world.stopped_back(), 1);
    assert_eq!(world.log[later as usize].state, Some(Rows::default()));
    assert!(world.running.is_empty());
}

/// The filter's step set no sort, so the Stop leaves it and the step after
/// it: their rows come unsorted.
#[test]
fn a_sorts_stop_keeps_a_filter_typed_after_it_with_a_step_over_that() {
    let mut world = World::file();
    let sorted = world.step(rows(&[], Some("s")));
    let filtered = world.step(rows(&["A"], Some("s")));
    let later = world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    assert_eq!(world.stop_sort(), None);
    assert!(world.stopped(sorted));
    assert!(world.counted(filtered, Some(10)) && world.counted(later, Some(10)));
    assert_eq!(world.table, rows(&["A"], None));
}

/// The entry gone back to is left as it was, its sort asked again by the
/// next way back to it.
#[test]
fn a_sorts_stop_over_a_going_back_leaves_its_entry_as_it_was() {
    let mut world = World::file();
    let sorted = world.step(rows(&["A"], Some("s")));
    world.index_in(10);
    world.copy_in();
    world.step(Rows::default());
    world.undo();
    world.step(rows(&["A", "B"], Some("s")));
    world.index_in(5);
    world.send(Event::StopSort { refused: None });
    assert_eq!(world.table, rows(&["A", "B"], None));
    let left = Some(rows(&["A"], Some("s")));
    assert_eq!(world.log[sorted as usize].state, left);
}

#[test]
fn a_sort_cleared_stays_cleared_when_the_one_after_it_is_stopped() {
    let mut world = World::sorted();
    let cleared = world.step(rows(&["A"], None));
    let again = world.step(rows(&["A"], Some("t")));
    world.index_in(10);
    assert_eq!(world.stop_sort(), None);
    assert!(world.stopped(again));
    assert!(world.counted(cleared, Some(10)));
    assert_eq!(world.table, rows(&["A"], None));
}

/// The same with a sort over the rows on screen: the later step gone back
/// to is a going back refused, never a sort that couldn't be kept.
#[test]
fn a_refused_sort_only_a_later_step_gone_back_to_waits_for_is_a_going_back_refused() {
    let mut world = World::file();
    let sorted = world.step(rows(&[], Some("s")));
    let after = world.step(rows(&[], Some("s")));
    world.back(0);
    world.back(after);
    let hide = world.step(rows(&[], Some("s")));
    world.back(sorted);
    world.back(hide);
    world.fail("no memory");
    assert_eq!(
        world.log.last().map(|entry| &entry.reply),
        Some(&Reply::Added(Added::CouldntGoBack {
            to: hide,
            why: "no memory".into()
        }))
    );
    assert_eq!(world.table, Rows::default());
}

/// The rows on screen are its own: nothing is asked by it, so its reply
/// stays what it said.
#[test]
fn a_step_stopped_over_a_refusals_step_leaves_what_that_said() {
    let mut world = World::two_filters_landed();
    world.undo();
    world.fail("no memory");
    let refusal = world.current.expect("the refusal's step");
    let said = world.reply(refusal).clone();
    assert!(matches!(said, Reply::Added(Added::CouldntGoBack { .. })));
    let filtered = world.step(rows(&["C"], None));
    world.send(Event::StopBuild { refused: None });
    assert!(world.stopped(filtered));
    assert_eq!(world.current, Some(refusal));
    assert_eq!(*world.reply(refusal), said);
}

/// The holder's next entry is the one after it.
#[test]
fn a_step_the_machine_adds_counts_off_its_entry() {
    let mut world = World::two_filters_landed();
    world.undo();
    world.send(Event::StopBuild { refused: None });
    assert_eq!(world.stopped_back(), 1);
    assert_eq!(world.ids.entry as usize, world.log.len());
}

#[test]
fn a_line_that_refuses_is_a_filters_a_sorts_or_a_way_backs() {
    let why = || "it needs more memory than is free".to_owned();
    for refused in [
        Notice::CouldntFilter(why()),
        Notice::CouldntSort(why()),
        Notice::Back(why()),
    ] {
        assert!(refused.refuses(), "{refused:?}");
    }
    // A Stop on the view shown always clears a line: no refusal.
    for other in [Notice::Cleared, Notice::Landed, Notice::NoRows] {
        assert!(!other.refuses(), "{other:?}");
    }
}

#[test]
fn a_view_stopped_as_it_opens_closes_with_no_refusal() {
    let mut world = World::view(false, false, rows(&["A"], None));
    let effects = world.send(Event::StopBuild { refused: None });
    assert!(effects.contains(&Effect::ViewClosed));
    assert!(effects.contains(&Effect::Notice(Notice::Cleared)));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Notice(notice) if notice.refuses()))
    );
}

#[test]
fn an_openings_sort_refused_is_lost() {
    let mut world = World::view(false, false, rows(&["A"], Some("s")));
    world.index_in(5);
    let job = world.job();
    let effects = world.send(Event::Failed {
        job,
        why: "too big".into(),
    });
    assert_eq!(lost(&effects), Some(Lost::Sort(by("s"))));
}

#[test]
fn a_sort_its_own_step_set_is_not_lost() {
    let mut world = World::file();
    world.step(rows(&[], Some("s")));
    let job = world.job();
    let effects = world.send(Event::Failed {
        job,
        why: "too big".into(),
    });
    assert_eq!(lost(&effects), None);
}

#[test]
fn the_rows_of_an_entry_gone_back_to_are_lost_refused_or_stopped() {
    // As a kept version is given to a view open already: an entry of its
    // own, gone back to.
    let kept = || {
        let mut world = World::file();
        let entry = world.log.len() as EntryId;
        world.log.push(Logged {
            reply: Reply::Said(Said::NotCounted),
            state: Some(rows(&["A"], Some("s"))),
            from: None,
            rewritten: 0,
        });
        world.back(entry);
        (world, entry)
    };
    let (mut world, entry) = kept();
    let job = world.job();
    let effects = world.send(Event::Failed {
        job,
        why: "too big".into(),
    });
    assert_eq!(lost(&effects), Some(Lost::Back(Some(entry))));

    let (mut world, _) = kept();
    let effects = world.send(Event::StopBuild { refused: None });
    assert_eq!(lost(&effects), Some(Lost::Back(None)));
}

#[test]
fn rows_wait_on_the_entry_asked_and_those_it_was_taken_from() {
    let mut world = World::two_filters_landed();
    let back = world.undo().expect("an entry to go back to");
    let hide = world.step(rows(&["A"], None));
    let waits = |world: &World, entry| world.machine.waits_on(entry);
    assert!(waits(&world, back) && waits(&world, hide));
    // Back to the first, then the way back to the step taken from it.
    world.back(back);
    assert!(waits(&world, back));
    world.back(hide);
    assert!(waits(&world, back) && waits(&world, hide));
    // Elsewhere, it is left; landed, nothing waits.
    world.back(0);
    assert!(!waits(&world, back));
}

fn failed(why: &str) -> Reply {
    Reply::Ended(End::Failed(why.into()))
}

#[test]
fn every_step_that_set_a_refused_sort_over_the_same_rows_fails_with_it() {
    let mut world = World::file();
    let first = world.step(rows(&[], Some("s")));
    let other = world.step(rows(&[], Some("t")));
    let again = world.step(rows(&[], Some("s")));
    world.fail("no memory");
    assert_eq!(*world.reply(again), failed("no memory"));
    assert_eq!(*world.reply(first), failed("no memory"));
    // The one between is asked now, taken from the file's opening.
    assert_eq!(world.current, Some(other));
    assert_eq!(world.log[other as usize].from, Some(0));
    let started = world.started.len();

    world.fail("too big");
    assert_eq!(*world.reply(other), failed("too big"));
    assert_eq!(world.current, Some(0));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.started.len(), started);
    assert_eq!(world.machine.stage(), Stage::AtRest);
}

#[test]
fn a_step_that_set_a_refused_sort_over_other_rows_keeps_it() {
    let mut world = World::file();
    world.step(rows(&[], Some("s")));
    world.step(rows(&[], Some("t")));
    let filtered = world.step(rows(&["A"], Some("s")));
    let clear = world.step(rows(&[], Some("t")));
    world.step(rows(&[], Some("s")));
    world.fail("no memory");
    assert_eq!(world.current, Some(clear));
    world.fail("too big");
    // Back at the filter's: its rows under that sort weren't refused.
    assert_eq!(world.current, Some(filtered));
    assert_eq!(world.controller, rows(&["A"], Some("s")));
    world.index_in(5);
    world.copy_in();
    assert_eq!(world.table, rows(&["A"], Some("s")));
}

#[test]
fn a_step_that_carried_a_refused_sort_goes_on_without_it() {
    let mut world = World::file();
    let first = world.step(rows(&[], Some("s")));
    let filtered = world.step(rows(&["A"], Some("s")));
    world.step(rows(&["A"], Some("t")));
    let clear = world.step(rows(&[], Some("t")));
    world.step(rows(&[], Some("s")));
    world.fail("no memory");
    assert_eq!(*world.reply(first), failed("no memory"));
    assert_eq!(world.log[filtered as usize].state, Some(rows(&["A"], None)));

    // The other sort refused too: the clear falls back to no sort, never
    // to the one refused before it.
    let said = world.log.len();
    world.fail("too big");
    assert_eq!(world.current, Some(clear));
    assert_eq!(world.controller, Rows::default());
    assert_eq!(world.log.len(), said);
    assert!(world.counted(clear, None));
}

#[test]
fn a_going_back_to_a_sort_refused_since_is_refused_with_nothing_built() {
    let mut world = World::sorted();
    world.step(Rows::default());
    let to = world.undo().expect("the sort's step");
    world.step(rows(&[], Some("t")));
    world.step(rows(&[], Some("s")));
    world.fail("no memory");
    let started = world.started.len();
    world.fail("too big");
    let refused = Reply::Added(Added::CouldntGoBack {
        to,
        why: "no memory".into(),
    });
    assert_eq!(world.log.last().map(|entry| &entry.reply), Some(&refused));
    assert_eq!(world.started.len(), started);
    assert_eq!(world.controller, Rows::default());
    // The visitor's own way back to it asks again.
    world.back(to);
    world.copy_in();
    assert_eq!(world.table, rows(&[], Some("s")));
}

/// A view opened sorted by `s`, that sort asked again over `t` and
/// refused: `t` is being built.
fn an_openings_sort_refused_under_another() -> World {
    let mut world = World::view(false, false, rows(&[], Some("s")));
    world.step(rows(&[], Some("t")));
    world.step(rows(&[], Some("s")));
    world.fail("no memory");
    assert_eq!(world.controller, rows(&[], Some("t")));
    world
}

#[test]
fn an_openings_sort_refused_since_is_lost_with_nothing_built() {
    let mut world = an_openings_sort_refused_under_another();
    let started = world.started.len();
    let job = world.job();
    let effects = world.send(Event::Failed {
        job,
        why: "too big".into(),
    });
    assert_eq!(lost(&effects), Some(Lost::Sort(by("s"))));
    assert_eq!(world.started.len(), started);
    assert_eq!(world.table, Rows::default());
    assert!(world.counted(0, None));
}

#[test]
fn a_step_asks_a_refused_sort_again() {
    let mut world = an_openings_sort_refused_under_another();
    let sort = world.step(rows(&[], Some("s")));
    world.copy_in();
    assert_eq!(world.table, rows(&[], Some("s")));
    assert!(world.counted(sort, None));
}

#[test]
fn a_correction_asks_a_refused_sort_again() {
    let mut world = an_openings_sort_refused_under_another();
    world.send(Event::Lost { blamed: None });
    world.send(Event::Reread {
        dropped: Vec::new(),
    });
    world.send(Event::Restored);
    world.fail("too big");
    assert_eq!(world.controller, rows(&[], Some("s")));
    world.copy_in();
    assert_eq!(world.table, rows(&[], Some("s")));
}

#[test]
fn a_sorts_stop_that_falls_back_to_one_refused_lands_the_rows_unsorted() {
    let mut world = World::sorted();
    let filtered = world.step(rows(&["A"], Some("s")));
    let other = world.step(rows(&["A"], Some("t")));
    world.step(rows(&["A"], Some("s")));
    world.index_in(5);
    world.fail("no memory");
    assert_eq!(world.controller, rows(&["A"], Some("t")));
    let started = world.started.len();
    assert_eq!(world.stop_sort(), None);
    // `check` holds that the copy stopped was given up.
    assert!(world.stopped(other));
    assert_eq!(world.started.len(), started);
    assert_eq!(world.table, rows(&["A"], None));
    assert!(world.counted(filtered, Some(5)));
    assert_eq!(
        world.log.last().map(|entry| &entry.reply),
        Some(&Reply::Added(Added::CouldntKeepSort {
            sort: by("s"),
            why: "no memory".into()
        }))
    );
}

#[test]
fn a_filter_added_again_since_outlives_the_sorts_step_that_added_it_first() {
    // The sort asked twice, the filter cleared and added again between.
    let mut world = World::file();
    let first = world.step(rows(&["A"], Some("s")));
    world.step(rows(&[], Some("t")));
    let filtered = world.step(rows(&["A"], Some("t")));
    world.step(rows(&["A"], Some("s")));
    world.index_in(5);
    world.fail("no memory");
    assert_eq!(*world.reply(first), failed("no memory"));
    assert_eq!(world.current, Some(filtered));
    assert_eq!(world.controller, rows(&["A"], Some("t")));

    // The same with the sort asked once, and carried.
    let mut world = World::file();
    let first = world.step(rows(&["A"], Some("s")));
    let clear = world.step(rows(&[], Some("s")));
    let filtered = world.step(rows(&["A"], Some("s")));
    world.index_in(5);
    world.fail("no memory");
    assert_eq!(*world.reply(first), failed("no memory"));
    assert_eq!(world.log[clear as usize].state, Some(Rows::default()));
    assert_eq!(world.table, rows(&["A"], None));
    assert!(world.counted(filtered, Some(5)));
}

#[test]
fn a_filter_cleared_again_since_stays_cleared_when_the_sorts_step_fails() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.index_in(5);
    let first = world.step(rows(&[], Some("s")));
    let filtered = world.step(rows(&["A"], Some("s")));
    let clear = world.step(rows(&[], Some("s")));
    world.fail("no memory");
    assert_eq!(*world.reply(first), failed("no memory"));
    assert_eq!(world.log[filtered as usize].state, Some(rows(&["A"], None)));
    assert_eq!(world.current, Some(clear));
    assert_eq!(world.table, Rows::default());
}

#[test]
fn a_filter_a_refused_sorts_step_cleared_comes_back_for_the_steps_after() {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.index_in(5);
    let both = world.step(rows(&[], Some("s")));
    let hide = world.step(rows(&[], Some("s")));
    let more = world.step(rows(&["B"], Some("s")));
    world.index_in(3);
    world.fail("no memory");
    assert_eq!(*world.reply(both), failed("no memory"));
    assert_eq!(world.log[hide as usize].state, Some(rows(&["A"], None)));
    assert_eq!(world.current, Some(more));
    assert_eq!(world.controller, rows(&["A", "B"], None));
    world.index_in(2);
    assert_eq!(world.table, rows(&["A", "B"], None));
    assert!(world.counted(more, Some(2)));
}
