//! The file's recovery (`crate::recovery`) and its views' machines
//! together, over the fakes of `rows/tests.rs`: a [`Bench`] carries out the
//! recovery's effects on one [`World`] a view, as the workbench will.
//!
//! First the ten cases the research traced, in its order; then each cell
//! decided at the design session (`docs/DECISIONS.md`, "Scope",
//! 2026-12-04); the recovery's cells that do nothing; last, what the
//! model test found once its engine could stop
//! (`rows/model/recovering.rs`), each shortened to its fewest events.

use super::*;
use crate::recovery::{self, File, Opened, Recovery, SLOW_OPEN_MS, Shape, State, Why};

/// What a blamed build fails with.
const STOPPED: &str = "DuckDB stopped while it was built";
const FULL: &str = "it needs more memory than is free";
/// What rows whose table ran out rest with.
const RAN_OUT: &str = "DuckDB ran out of memory storing it";

fn shape(rows: u64) -> Shape {
    Shape {
        rows,
        columns: vec![("A".into(), "BIGINT".into())],
    }
}

/// A file whose first open took `took_ms`.
fn opened(took_ms: u32) -> Opened {
    Opened {
        took_ms,
        shape: shape(100),
    }
}

/// The recovery above its views. A view's build is blamed by its place in
/// `views`, which stands for its task's id.
struct Bench {
    recovery: Recovery,
    views: Vec<World>,
    file: Opened,
    /// Every effect of the recovery's, as carried out.
    done: Vec<recovery::Effect>,
}

impl Bench {
    /// A quick file, with these views.
    fn new(views: Vec<World>) -> Self {
        Self {
            recovery: Recovery::new(),
            views,
            file: opened(400),
            done: Vec::new(),
        }
    }

    fn slow(views: Vec<World>) -> Self {
        Self {
            file: opened(15_000),
            ..Self::new(views)
        }
    }

    /// Sends the recovery `event` and carries out what it answers: its
    /// effects.
    fn send(&mut self, event: recovery::Event) -> Vec<recovery::Effect> {
        let effects = self.recovery.handle(event);
        for effect in &effects {
            match effect {
                recovery::Effect::Lose { blamed } => {
                    for (at, view) in self.views.iter_mut().enumerate() {
                        let blamed = (*blamed == Some(at as u32)).then(|| STOPPED.to_owned());
                        view.send(Event::Lost { blamed });
                    }
                }
                recovery::Effect::GiveUp => {
                    for view in &mut self.views {
                        view.send(Event::Lost { blamed: None });
                    }
                }
                recovery::Effect::Empty { ran_out } => {
                    for (at, view) in self.views.iter_mut().enumerate() {
                        let ran_out = (*ran_out == Some(at as u32)).then(|| RAN_OUT.to_owned());
                        view.send(Event::Emptied { ran_out });
                    }
                }
                recovery::Effect::Restore => {
                    for view in &mut self.views {
                        view.send(Event::Restored);
                    }
                }
                _ => {}
            }
            self.done.push(effect.clone());
        }
        effects
    }

    /// The engine stopped under the open file, view `blamed`'s build the
    /// one running.
    fn stop(&mut self, blamed: Option<usize>) -> Vec<recovery::Effect> {
        self.send(recovery::Event::Stopped {
            blamed: blamed.map(|view| view as u32),
            file: File::Open(self.file.clone()),
        })
    }

    /// The views' database ended as view `ran_out`'s table was stored, or
    /// at a checkpoint that stored none.
    fn ended(&mut self, ran_out: Option<usize>) -> Vec<recovery::Effect> {
        self.send(recovery::Event::Ended {
            ran_out: ran_out.map(|view| view as u32),
            file: File::Open(self.file.clone()),
            kept: true,
        })
    }

    /// The new engine is ready and the file open again as it was.
    fn back(&mut self) {
        assert_eq!(
            self.send(recovery::Event::Ready),
            [recovery::Effect::OpenFile]
        );
        assert_eq!(
            self.send(recovery::Event::Opened(self.file.shape.clone())),
            [recovery::Effect::Restore]
        );
        assert!(matches!(self.recovery.state(), State::Restoring(_)));
    }

    /// A stop blaming nothing, recovered up to the views restored.
    fn restarted(&mut self) {
        self.stop(None);
        self.back();
    }

    fn count(&self, effect: &recovery::Effect) -> usize {
        self.done.iter().filter(|done| *done == effect).count()
    }

    fn closed(&self) -> Option<&Why> {
        match self.recovery.state() {
            State::Closed(why) => Some(why),
            _ => None,
        }
    }
}

/// A view filtered by `A` (10 rows) and sorted by `s`, landed: a
/// duplicate's opening, entry 0.
fn filtered_and_sorted() -> World {
    let mut world = World::view(false, false, rows(&["A"], Some("s")));
    world.index_in(10);
    world.copy_in();
    assert_eq!(world.table, rows(&["A"], Some("s")));
    world
}

/// A grouping, its 7 rows made.
fn grouping() -> World {
    let mut world = World::view(false, true, Rows::default());
    world.send(Event::Made { count: Some(7) });
    world
}

/// The file's view filtered by `A`, 10 rows on screen: entry 1.
fn filtered() -> World {
    let mut world = World::file();
    world.step(rows(&["A"], None));
    world.index_in(10);
    world
}

/// The file's view filtered by `A`, the engine stopped and back: its rows'
/// index is building again.
fn rebuilding() -> Bench {
    let mut bench = Bench::new(vec![filtered()]);
    bench.restarted();
    let view = &bench.views[0];
    assert!(view.machine.forgot() && !view.drawn);
    assert_eq!(view.building(), Some(vec![filter("A")]));
    bench
}

// The ten cases.

#[test]
fn case_1_a_stop_at_rest() {
    let mut duplicate = filtered_and_sorted();
    duplicate.send(Event::Parked);
    let mut grouping = grouping();
    grouping.send(Event::Parked);
    let mut bench = Bench::new(vec![World::file(), duplicate, grouping]);
    let logs: Vec<Vec<Logged>> = bench.views.iter().map(|view| view.log.clone()).collect();

    // A quick file: recovery begins by itself, blaming nothing.
    assert_eq!(
        bench.stop(None),
        [
            recovery::Effect::Lose { blamed: None },
            recovery::Effect::Mark { by_visitor: false },
            recovery::Effect::Retry,
        ]
    );
    assert!(matches!(bench.recovery.state(), State::Starting(_)));
    for view in &bench.views {
        assert!(view.machine.down() && !view.drawn);
        assert!(view.running.is_empty() && view.tables.is_empty());
    }

    bench.back();
    // The shown view of every row lands at once, nothing built.
    assert!(bench.views[0].drawn && bench.views[0].started.is_empty());
    assert_eq!(
        bench.send(recovery::Event::Settled),
        [recovery::Effect::Recovered {
            blamed: None,
            by_visitor: false
        }]
    );
    assert_eq!(*bench.recovery.state(), State::Running);

    // Each other view waits to be shown: its rows kept, no table.
    let duplicate = &mut bench.views[1];
    assert!(duplicate.machine.forgot() && !duplicate.drawn);
    assert_eq!(duplicate.started.len(), 2);
    duplicate.send(Event::Shown);
    assert_eq!(duplicate.building(), Some(vec![filter("A")]));
    duplicate.index_in(10);
    duplicate.copy_in();
    assert!(duplicate.drawn && !duplicate.machine.forgot());
    assert_eq!(duplicate.table, rows(&["A"], Some("s")));
    assert_eq!(duplicate.machine.stage(), Stage::AtRest);

    // The grouping is being made again: its task is the holder's to queue.
    let grouping = &mut bench.views[2];
    grouping.send(Event::Shown);
    assert!(grouping.machine.making && grouping.started.is_empty());
    grouping.send(Event::Made { count: Some(7) });
    assert_eq!(grouping.machine.stage(), Stage::AtRest);
    assert_eq!(grouping.machine.count, Some(7));

    // The log is as it was in every view.
    for (view, log) in bench.views.iter().zip(&logs) {
        assert_eq!(view.log, *log);
    }
}

#[test]
fn case_2_with_a_build_out_its_step_fails_once_and_is_not_run_again() {
    let mut view = filtered();
    let step = view.step(rows(&["A", "B"], None));
    assert!(view.says(step, Said::Counting));
    let mut bench = Bench::new(vec![view]);

    bench.stop(Some(0));
    let view = &bench.views[0];
    assert_eq!(*view.reply(step), Reply::Ended(End::Failed(STOPPED.into())));
    assert_eq!(view.line, Some(Notice::CouldntFilter(STOPPED.into())));
    // What the entry left current asks, and nothing lands yet.
    assert_eq!(view.controller, rows(&["A"], None));
    assert!(!view.drawn && view.running.is_empty());

    bench.back();
    // The rows before the step are built again; the step isn't.
    let view = &mut bench.views[0];
    assert_eq!(view.building(), Some(vec![filter("A")]));
    view.index_in(10);
    assert_eq!(view.table, rows(&["A"], None));
    assert_eq!(view.machine.stage(), Stage::AtRest);
    assert!(view.counted(1, Some(10)));
    assert_eq!(*view.reply(step), Reply::Ended(End::Failed(STOPPED.into())));
    assert!(
        view.started
            .iter()
            .filter(|started| matches!(started, Effect::StartIndex { filters, .. } if filters.len() == 2))
            .count()
            == 1
    );
    assert_eq!(
        bench.send(recovery::Event::Settled),
        [recovery::Effect::Recovered {
            blamed: Some(0),
            by_visitor: false
        }]
    );
}

#[test]
fn case_3_steps_waiting_wait_on_and_are_answered_after_restored() {
    // A filter, then a hide, wait on one index; a grouping's task in
    // another view was the one running.
    let mut view = World::file();
    let filter_step = view.step(rows(&["A"], None));
    let hide = view.step(rows(&["A"], None));
    view.send(Event::Parked);
    let grouping = World::view(false, true, Rows::default());
    let mut bench = Bench::new(vec![view, grouping]);

    bench.stop(Some(1));
    let view = &bench.views[0];
    assert!(view.says(filter_step, Said::Counting) && view.says(hide, Said::Counting));
    assert!(view.running.is_empty() && view.line.is_none());
    assert!(bench.views[1].machine.unmade);

    bench.back();
    // Parked: nothing starts until it is shown.
    let view = &mut bench.views[0];
    assert_eq!(view.started.len(), 1);
    assert!(view.says(filter_step, Said::Counting));
    view.send(Event::Shown);
    assert_eq!(view.building(), Some(vec![filter("A")]));
    view.index_in(10);
    assert!(view.counted(filter_step, Some(10)) && view.counted(hide, Some(10)));
    assert_eq!(view.table, rows(&["A"], None));
}

#[test]
fn case_4_a_view_parked_mid_build_and_blamed_holds_its_line() {
    let mut view = World::file();
    let sort = view.step(rows(&[], Some("s")));
    view.send(Event::Parked);
    assert!(!view.running.is_empty());
    let mut bench = Bench::new(vec![view]);

    bench.stop(Some(0));
    let view = &mut bench.views[0];
    assert_eq!(*view.reply(sort), Reply::Ended(End::Failed(STOPPED.into())));
    assert!(view.notices.is_empty() && !view.machine.held().is_empty());

    bench.back();
    let view = &mut bench.views[0];
    view.send(Event::Shown);
    assert_eq!(view.notices, [Notice::CouldntSort(STOPPED.into())]);
    assert!(view.drawn && view.table == Rows::default());
    assert_eq!(view.started.len(), 1);
}

#[test]
fn case_5_a_csv_stopped_in_its_first_read_closes() {
    let mut bench = Bench::new(vec![World::file()]);
    let effects = bench.send(recovery::Event::Stopped {
        blamed: None,
        file: File::Reading,
    });
    assert_eq!(
        effects,
        [recovery::Effect::Close {
            why: Why::FirstRead
        }]
    );
    assert_eq!(bench.closed(), Some(&Why::FirstRead));
    // Retry starts DuckDB and opens nothing.
    assert_eq!(
        bench.send(recovery::Event::Retry),
        [recovery::Effect::Retry]
    );
    assert!(bench.send(recovery::Event::Ready).is_empty());
    assert_eq!(*bench.recovery.state(), State::Running);
}

#[test]
fn case_6_a_stop_during_a_groupings_task_leaves_its_view_unmade() {
    let mut file = filtered();
    file.send(Event::Parked);
    // `duplicates`, a drag taken while its task runs.
    let mut grouping = World::view(false, true, rows(&["count"], None));
    let drag = grouping.step(rows(&["count"], None));
    assert!(grouping.says(drag, Said::Counting));
    let mut bench = Bench::new(vec![file, grouping]);

    bench.stop(Some(1));
    let grouping = &bench.views[1];
    assert!(grouping.machine.unmade && !grouping.machine.down());
    assert!(grouping.says(drag, Said::Unmade));

    bench.back();
    // It builds nothing, then or ever; every other view is restored.
    let grouping = &mut bench.views[1];
    grouping.send(Event::Made { count: Some(7) });
    assert!(grouping.machine.unmade && grouping.started.is_empty());
    let file = &mut bench.views[0];
    file.send(Event::Shown);
    file.index_in(10);
    assert_eq!(file.table, rows(&["A"], None));
}

#[test]
fn case_7_a_second_stop_during_any_step_of_recovery_closes_the_file() {
    for steps in 0..3 {
        let mut bench = Bench::new(vec![filtered()]);
        bench.stop(None);
        if steps >= 1 {
            bench.send(recovery::Event::Ready);
        }
        if steps >= 2 {
            bench.send(recovery::Event::Opened(shape(100)));
        }
        let before = bench.recovery.state().clone();
        assert!(matches!(
            (steps, &before),
            (0, State::Starting(_)) | (1, State::Opening(_)) | (2, State::Restoring(_))
        ));
        // From Restoring the views are back on the engine that stopped:
        // they forget its tables first, so the close names none of them.
        let close = recovery::Effect::Close { why: Why::Twice };
        let lose = recovery::Effect::Lose { blamed: None };
        let closes = if steps == 2 {
            vec![lose, close]
        } else {
            vec![close]
        };
        assert_eq!(bench.stop(Some(0)), closes, "from {before:?}");
        assert_eq!(bench.closed(), Some(&Why::Twice));
        let view = &mut bench.views[0];
        assert!(view.running.is_empty() && view.tables.is_empty());
        assert!(view.send(Event::Replaced).is_empty());
        // Nothing opens the file again but the visitor: Retry starts
        // DuckDB alone.
        assert_eq!(
            bench.send(recovery::Event::Retry),
            [recovery::Effect::Retry]
        );
        assert!(bench.send(recovery::Event::Ready).is_empty());
        assert_eq!(bench.count(&recovery::Effect::OpenFile), steps.min(1));
    }
}

#[test]
fn case_8_a_restart_by_hand_blames_nothing() {
    // A sort's copy runs in the shown view; a filter waits in a parked one.
    let mut sorting = World::file();
    let sort = sorting.step(rows(&[], Some("s")));
    let mut waiting = World::file();
    waiting.send(Event::Parked);
    let filter_step = waiting.step(rows(&["A"], None));
    assert!(waiting.started.is_empty());
    // A slow file: Restart asked in place, so recovery asks nothing more.
    let mut bench = Bench::slow(vec![sorting, waiting]);

    assert_eq!(
        bench.send(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    assert_eq!(*bench.recovery.state(), State::Running);
    assert!(!bench.views[0].machine.down());
    // Its stop, reported as any: the copy the queue ran isn't blamed.
    assert_eq!(
        bench.stop(Some(0)),
        [
            recovery::Effect::Lose { blamed: None },
            recovery::Effect::Mark { by_visitor: true },
            recovery::Effect::Retry,
        ]
    );
    // Both wait on, their replies unchanged: the sort's rows keep their
    // count.
    assert!(bench.views[0].counted(sort, None));
    assert!(bench.views[1].says(filter_step, Said::Counting));

    bench.back();
    let sorting = &mut bench.views[0];
    assert_eq!(sorting.started.len(), 2);
    sorting.copy_in();
    assert!(sorting.counted(sort, None));
    assert_eq!(sorting.table, rows(&[], Some("s")));
    assert_eq!(
        bench.send(recovery::Event::Settled),
        [recovery::Effect::Recovered {
            blamed: None,
            by_visitor: true
        }]
    );
    let waiting = &mut bench.views[1];
    waiting.send(Event::Shown);
    waiting.index_in(10);
    assert!(waiting.counted(filter_step, Some(10)));
}

#[test]
fn case_9_a_wedge_is_cured_by_restart_and_its_late_answers_change_nothing() {
    // A filter's index that never answers.
    let mut view = World::file();
    let step = view.step(rows(&["A"], None));
    let wedged = view.job();
    let mut bench = Bench::new(vec![view]);
    // Nothing is heard: nothing recovers.
    assert_eq!(*bench.recovery.state(), State::Running);

    bench.send(recovery::Event::Restart);
    bench.stop(None);
    // The old engine's answer, while down and after: nothing, and nothing
    // dropped.
    let late = Event::IndexIn {
        job: wedged,
        count: 10,
    };
    assert!(
        bench.views[0]
            .machine
            .clone()
            .handle(late.clone(), &mut Ids::default())
            .is_empty()
    );
    bench.back();
    let view = &mut bench.views[0];
    let again = view.job();
    assert_ne!(again, wedged);
    for late in [
        late,
        Event::CopyIn { job: wedged },
        Event::Failed {
            job: wedged,
            why: FULL.into(),
        },
    ] {
        let mut ids = view.ids;
        assert!(view.machine.clone().handle(late, &mut ids).is_empty());
    }
    view.index_in(10);
    assert!(view.counted(step, Some(10)));
}

#[test]
fn case_10_a_file_changed_on_disk_closes_and_is_never_rebuilt_over() {
    // Its bytes, found before it's registered; or its rows, after.
    for changed in [
        recovery::Event::Changed,
        recovery::Event::Opened(shape(101)),
        recovery::Event::Opened(Shape {
            rows: 100,
            columns: vec![("A".into(), "VARCHAR".into())],
        }),
    ] {
        let mut bench = Bench::new(vec![filtered()]);
        bench.stop(None);
        bench.send(recovery::Event::Ready);
        assert_eq!(
            bench.send(changed),
            [recovery::Effect::Close { why: Why::Changed }]
        );
        assert_eq!(bench.count(&recovery::Effect::Restore), 0);
        assert!(bench.views[0].machine.down() && bench.views[0].started.len() == 1);
        // DuckDB is back: no Retry, and "Open it as it is now" is another
        // file opened.
        assert!(bench.send(recovery::Event::Retry).is_empty());
        bench.send(recovery::Event::Replaced);
        assert_eq!(*bench.recovery.state(), State::Running);
    }
}

#[test]
fn a_remote_file_changed_while_open_closes_with_duckdb_up() {
    // Found as a read that failed registers it again: nothing stopped, so
    // nothing is lost, marked, or started; the close is the visitor's
    // own close's, and "Open it as it is now" another open.
    let mut bench = Bench::new(vec![filtered()]);
    assert_eq!(
        bench.send(recovery::Event::Changed),
        [recovery::Effect::Close {
            why: Why::ChangedOpen
        }]
    );
    assert_eq!(bench.closed(), Some(&Why::ChangedOpen));
    assert!(!Why::ChangedOpen.engine_down());
    assert!(bench.send(recovery::Event::Retry).is_empty());
    assert!(bench.send(recovery::Event::Ready).is_empty());
    bench.send(recovery::Event::Replaced);
    assert_eq!(*bench.recovery.state(), State::Running);
}

// The cells decided at the design session.

#[test]
fn a_slow_file_is_offered_and_read_again_on_its_press() {
    let mut bench = Bench::slow(vec![filtered()]);
    // The views lose their tables and the log is marked at the stop;
    // nothing starts until the press.
    assert_eq!(
        bench.stop(Some(0)),
        [
            recovery::Effect::Lose { blamed: Some(0) },
            recovery::Effect::Mark { by_visitor: false },
        ]
    );
    let State::Stopped(stop) = bench.recovery.state() else {
        panic!("offered");
    };
    assert_eq!((stop.blamed, stop.file.took_ms), (Some(0), 15_000));
    // The same stop reported again: nothing.
    assert!(bench.stop(None).is_empty());

    assert_eq!(
        bench.send(recovery::Event::ReadAgain),
        [recovery::Effect::Retry]
    );
    assert!(matches!(bench.recovery.state(), State::Starting(_)));
    bench.back();
    bench.views[0].index_in(10);
    assert!(bench.views[0].drawn);
}

#[test]
fn the_offers_close_the_file_gives_recovery_up_and_still_starts_the_engine() {
    let mut bench = Bench::slow(vec![filtered()]);
    bench.stop(None);
    assert_eq!(
        bench.send(recovery::Event::Replaced),
        [recovery::Effect::Retry]
    );
    assert_eq!(*bench.recovery.state(), State::Running);
    // The engine ready opens nothing.
    assert!(bench.send(recovery::Event::Ready).is_empty());
}

#[test]
fn a_quick_file_is_begun_unasked_up_to_the_line() {
    for (took_ms, offered) in [(SLOW_OPEN_MS - 1, false), (SLOW_OPEN_MS, true)] {
        let mut bench = Bench::new(vec![World::file()]);
        bench.file = opened(took_ms);
        bench.stop(None);
        assert_eq!(matches!(bench.recovery.state(), State::Stopped(_)), offered);
        assert_eq!(bench.count(&recovery::Effect::Retry), usize::from(!offered));
    }
}

#[test]
fn restart_during_restoring_starts_over_and_never_closes() {
    let mut bench = Bench::slow(vec![filtered()]);
    bench.send(recovery::Event::Restart);
    bench.restarted();
    assert_eq!(bench.views[0].started.len(), 2);

    assert_eq!(
        bench.send(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    assert!(matches!(bench.recovery.state(), State::Restoring(_)));
    // The shown view's rows in before that stop is reported: not said to
    // be back, with the engine about to go.
    assert!(bench.send(recovery::Event::Settled).is_empty());
    assert!(matches!(bench.recovery.state(), State::Restoring(_)));
    // Its stop, blaming the rebuild the queue ran: stopped by the visitor
    // again, and begun again unasked.
    assert_eq!(
        bench.stop(Some(0)),
        [
            recovery::Effect::Lose { blamed: None },
            recovery::Effect::Mark { by_visitor: true },
            recovery::Effect::Retry,
        ]
    );
    assert!(matches!(bench.recovery.state(), State::Starting(_)));
    assert_eq!(bench.closed(), None);
    bench.back();
    let view = &mut bench.views[0];
    view.index_in(10);
    assert_eq!(view.table, rows(&["A"], None));
    // A stop that isn't the visitor's, from there on, is a second one.
    bench.stop(None);
    assert_eq!(bench.closed(), Some(&Why::Twice));
}

#[test]
fn a_view_that_is_down_answers_a_step_with_nothing() {
    let mut bench = Bench::slow(vec![filtered()]);
    bench.stop(None);
    let view = &bench.views[0];
    let entry = view.log.len() as EntryId;
    for event in [
        Event::Step {
            entry,
            rows: rows(&["B"], None),
        },
        Event::Unsorted {
            entry,
            rows: Rows::default(),
        },
        Event::Back {
            entry: 0,
            rows: Rows::default(),
        },
        Event::TryAgain,
        Event::Made { count: None },
        Event::Unmade,
        Event::Lost { blamed: None },
    ] {
        let mut tried = view.machine.clone();
        let mut ids = view.ids;
        assert!(
            tried.handle(event.clone(), &mut ids).is_empty(),
            "{event:?}"
        );
        assert_eq!(tried, view.machine, "{event:?}");
    }
    // Restored with no Lost before it: nothing.
    let mut world = filtered();
    assert!(world.send(Event::Restored).is_empty());
    // Closed while down: nothing is dropped in DuckDB.
    assert!(bench.views[0].send(Event::Closed).is_empty());
}

#[test]
fn a_refused_rebuild_rests_with_its_filters_until_try_again() {
    let mut bench = rebuilding();
    let view = &mut bench.views[0];
    view.fail(FULL);
    // Its filters and its count kept, no rows, saying why where the task
    // was; nothing asked again.
    assert_eq!(view.machine.rest(), Some(&Rest::Failed(FULL.into())));
    assert!(!view.drawn && view.running.is_empty() && view.line.is_none());
    assert_eq!(view.controller, rows(&["A"], None));
    assert_eq!(view.machine.count, Some(10));
    assert!(view.counted(1, Some(10)));
    view.send(Event::Parked);
    view.send(Event::Shown);
    assert_eq!(view.started.len(), 2);
    assert_eq!(
        bench.send(recovery::Event::Settled),
        [recovery::Effect::Recovered {
            blamed: None,
            by_visitor: false
        }]
    );

    let view = &mut bench.views[0];
    let effects = view.send(Event::TryAgain);
    assert_eq!(effects[0], Effect::Notice(Notice::Cleared));
    assert_eq!(view.machine.rest(), None);
    assert_eq!(view.building(), Some(vec![filter("A")]));
    // Refused again, tried again, built.
    view.fail(FULL);
    assert_eq!(view.started.len(), 3);
    view.send(Event::TryAgain);
    view.index_in(10);
    assert!(view.drawn && view.machine.rest().is_none() && !view.machine.forgot());
    assert_eq!(view.table, rows(&["A"], None));
    // At rest, Try again is nothing.
    assert!(view.send(Event::TryAgain).is_empty());
}

#[test]
fn nothing_counts_while_the_engine_is_down() {
    // A filtered view at rest, its rows counted; the engine stops under
    // it.
    let mut bench = rebuilding();
    let view = &mut bench.views[0];
    assert!(view.machine.counting() && !view.machine.unbuilt_down());
    view.send(Event::Lost { blamed: None });
    // Down: its rows keep their filters and have no table, nothing is
    // sent to DuckDB, and the page is told they aren't rebuilt, not that
    // they're being counted.
    assert!(view.machine.down() && view.machine.forgot());
    assert!(view.machine.job().is_none());
    assert!(!view.machine.counting());
    assert!(view.machine.unbuilt_down());
    assert_eq!(view.controller, rows(&["A"], None));
}

#[test]
fn a_rebuild_stopped_rests_the_same() {
    let mut bench = rebuilding();
    let view = &mut bench.views[0];
    // Being built again, its rows are counted; at rest, nothing is.
    assert!(view.machine.counting());
    assert_eq!(view.machine.building_stage(), Stage::Index);
    view.send(Event::StopBuild { refused: None });
    assert_eq!(view.machine.rest(), Some(&Rest::Stopped));
    assert_eq!(view.machine.building_stage(), Stage::AtRest);
    assert!(!view.machine.counting());
    assert!(!view.drawn && view.running.is_empty());
    assert_eq!(view.controller, rows(&["A"], None));
    assert_eq!(view.log.len(), 2);
    view.send(Event::TryAgain);
    view.index_in(10);
    assert!(view.drawn);
}

#[test]
fn try_again_while_a_task_makes_the_rows_again_waits_for_it_then_builds() {
    // Seed 270065068. A task's view opened sorted, landed, and lost with
    // the engine: its sort's Stop rests it while its task still makes its
    // table again. "Try again" has nothing to ask DuckDB yet, so the view
    // waits again, and the sort is built once the table is made.
    let mut view = World::view(false, true, rows(&[], Some("s")));
    view.send(Event::Made { count: None });
    view.copy_in();
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    let view = &mut bench.views[0];
    assert!(view.machine.making && view.running.is_empty());
    assert_eq!(view.stop_sort(), None);
    assert_eq!(view.machine.rest(), Some(&Rest::Stopped));
    assert!(!view.machine.waits());
    view.send(Event::TryAgain);
    assert_eq!(view.machine.rest(), None);
    assert!(view.machine.waits() && view.running.is_empty());
    view.send(Event::Made { count: None });
    view.copy_in();
    assert!(view.drawn);
    assert_eq!(view.table, rows(&[], Some("s")));
}

#[test]
fn a_sorts_stop_over_rows_built_again_is_the_builds() {
    let mut bench = Bench::new(vec![World::sorted()]);
    bench.restarted();
    let view = &mut bench.views[0];
    assert!(!view.running.is_empty());
    // No step in its place: the sort is kept.
    assert_eq!(view.stop_sort(), None);
    assert_eq!(view.machine.rest(), Some(&Rest::Stopped));
    assert_eq!(view.controller, rows(&[], Some("s")));
    assert!(!view.drawn && view.running.is_empty());
    view.send(Event::TryAgain);
    view.copy_in();
    assert_eq!(view.table, rows(&[], Some("s")));
}

#[test]
fn a_rebuilds_sort_refused_lands_the_rows_unsorted_with_a_step() {
    let mut duplicate = filtered_and_sorted();
    let mut bench = Bench::new(vec![{
        duplicate.step(rows(&["A"], Some("s")));
        duplicate
    }]);
    bench.restarted();
    let view = &mut bench.views[0];
    view.index_in(10);
    view.fail(FULL);
    assert_eq!(view.table, rows(&["A"], None));
    assert!(view.drawn && view.machine.rest().is_none());
    assert!(matches!(
        view.log.last().map(|entry| &entry.reply),
        Some(Reply::Added(Added::CouldntKeepSort { .. }))
    ));
}

#[test]
fn a_step_while_rows_are_built_again_keeps_their_count_or_fails_alone() {
    let mut bench = rebuilding();
    let view = &mut bench.views[0];
    // One that changes no rows: answered at once.
    let hide = view.step(rows(&["A"], None));
    assert!(view.counted(hide, Some(10)));
    // One that does: it waits, fails alone, and the rows before it are
    // asked again, once.
    let more = view.step(rows(&["A", "B"], None));
    view.fail(FULL);
    assert_eq!(*view.reply(more), Reply::Ended(End::Failed(FULL.into())));
    assert_eq!(view.building(), Some(vec![filter("A")]));
    view.fail(FULL);
    assert_eq!(view.machine.rest(), Some(&Rest::Failed(FULL.into())));
    assert!(view.running.is_empty());
    // Going back to the rows that were on screen waits for nothing, and
    // asks them again.
    view.back(1);
    assert_eq!(view.machine.pending().count(), 0);
    view.index_in(10);
    assert_eq!(view.table, rows(&["A"], None));
}

#[test]
fn a_task_made_view_with_rows_of_its_own_builds_them_over_the_task_again() {
    // `duplicates`: its count's filter over the task's table.
    let mut world = World::view(false, true, rows(&["count"], None));
    world.send(Event::Made { count: None });
    world.index_in(3);
    let mut bench = Bench::new(vec![world]);
    bench.restarted();
    let view = &mut bench.views[0];
    assert!(view.machine.making && view.started.len() == 1);
    view.send(Event::Made { count: None });
    assert_eq!(view.building(), Some(vec![filter("count")]));
    assert_eq!(view.machine.count, Some(3));
    view.index_in(3);
    assert_eq!(view.table, rows(&["count"], None));
}

#[test]
fn a_copy_of_a_task_made_view_is_made_again_as_its_original_is() {
    // The workbench's duplicate of a grouping's view reads the table a
    // task stored: its rows are told made before its opening, so a stop
    // has them made again, never read off a table that went with it.
    let mut machine = Machine::view(false, true);
    let made = machine.handle(Event::Made { count: None }, &mut Ids::default());
    assert_eq!(made, [], "made before its opening: nothing to carry out");
    let mut world = World::around(machine, Vec::new(), None);
    world.log.push(Logged {
        reply: Reply::None,
        state: Some(rows(&[], None)),
        from: None,
        rewritten: 0,
    });
    world.current = Some(0);
    world.send(Event::Opened {
        entry: 0,
        rows: rows(&[], None),
    });
    world.send(Event::Shown);
    // Its opening is its own, answered at once: every row of the table.
    assert_eq!(world.machine.stage(), Stage::AtRest);
    assert_eq!(*world.reply(0), Reply::Said(Said::Rows(None)));
    assert!(!world.machine.making && world.started.is_empty());
    let mut bench = Bench::new(vec![world]);
    bench.restarted();
    let view = &mut bench.views[0];
    // Being made again: it waits for its task, and builds nothing.
    assert!(view.machine.making && view.machine.waits());
    assert!(view.started.is_empty());
    view.send(Event::Made { count: None });
    assert!(!view.machine.waits());
    assert_eq!(view.machine.stage(), Stage::AtRest);
}

#[test]
fn a_task_made_view_whose_task_fails_again_is_unmade_with_nothing_to_rebuild() {
    // From the code review: `forgot` outlived the failure, so the view was
    // said to wait for a rebuild for good.
    let mut world = World::view(false, true, rows(&["count"], None));
    world.send(Event::Made { count: None });
    world.index_in(3);
    let mut bench = Bench::new(vec![world]);
    bench.restarted();
    let view = &mut bench.views[0];
    assert!(view.machine.forgot());
    view.send(Event::Unmade);
    assert!(view.machine.unmade && !view.machine.forgot());
    assert_eq!(view.machine.rest(), None);
    assert_eq!(view.machine.stage(), Stage::AtRest);
    assert!(view.running.is_empty());
}

#[test]
fn a_blamed_copy_no_step_asked_ends_the_steps_that_asked_its_rows() {
    // Sorted rows on screen; a filter's index in, its rows' copy under the
    // same sort running when the engine stops.
    let mut view = World::sorted();
    let step = view.step(rows(&["A"], Some("s")));
    view.index_in(10);
    assert_eq!(view.machine.stage(), Stage::RowsCopy);
    let mut bench = Bench::new(vec![view]);
    bench.stop(Some(0));
    let view = &bench.views[0];
    assert_eq!(*view.reply(step), Reply::Ended(End::Failed(STOPPED.into())));
    // The sort an earlier step set is kept.
    assert_eq!(view.controller, rows(&[], Some("s")));
    assert_eq!(view.log.len(), 3);
    bench.back();
    let view = &mut bench.views[0];
    view.copy_in();
    assert_eq!(view.table, rows(&[], Some("s")));
}

// The recovery's own cells.

#[test]
fn a_stop_with_no_file_open_closes_nothing_and_a_restart_there_starts_again() {
    let mut recovery = Recovery::new();
    let none = recovery::Event::Stopped {
        blamed: None,
        file: File::None,
    };
    assert!(recovery.handle(none.clone()).is_empty());
    assert_eq!(*recovery.state(), State::Closed(Why::Stopped));
    assert_eq!(
        recovery.handle(recovery::Event::Retry),
        [recovery::Effect::Retry]
    );
    recovery.handle(recovery::Event::Ready);
    assert_eq!(*recovery.state(), State::Running);

    assert_eq!(
        recovery.handle(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    // Its stop is no failure: DuckDB starts again, and the page says so.
    assert_eq!(recovery.handle(none), [recovery::Effect::Retry]);
    assert_eq!(
        *recovery.state(),
        State::Restarting {
            reopen: false,
            said: true
        }
    );
    assert_eq!(
        recovery.handle(recovery::Event::Ready),
        [recovery::Effect::Recovered {
            blamed: None,
            by_visitor: true
        }]
    );
    assert_eq!(*recovery.state(), State::Running);
}

#[test]
fn restart_during_a_files_first_read_reads_it_again_and_never_closes_it() {
    let reading = recovery::Event::Stopped {
        blamed: None,
        file: File::Reading,
    };
    let mut recovery = Recovery::new();
    recovery.handle(recovery::Event::Restart);
    assert_eq!(recovery.handle(reading.clone()), [recovery::Effect::Retry]);
    assert_eq!(
        *recovery.state(),
        State::Restarting {
            reopen: true,
            said: true
        }
    );
    assert_eq!(
        recovery.handle(recovery::Event::Ready),
        [
            recovery::Effect::OpenAfresh,
            recovery::Effect::Recovered {
                blamed: None,
                by_visitor: true
            }
        ]
    );
    // A new open, as any: a stop during that read closes it.
    assert_eq!(*recovery.state(), State::Running);
    assert_eq!(
        recovery.handle(reading),
        [recovery::Effect::Close {
            why: Why::FirstRead
        }]
    );
}

#[test]
fn restart_from_the_first_screen_after_a_close_restarts_and_says_so() {
    let said = [recovery::Effect::Recovered {
        blamed: None,
        by_visitor: true,
    }];
    // DuckDB down: nothing to stop.
    let mut recovery = Recovery::in_state(State::Closed(Why::Twice));
    assert_eq!(
        recovery.handle(recovery::Event::Restart),
        [recovery::Effect::Retry]
    );
    assert_eq!(recovery.handle(recovery::Event::Ready), said);
    assert_eq!(*recovery.state(), State::Running);

    // DuckDB up (the file changed): stopped first, its stop no failure.
    let mut recovery = Recovery::in_state(State::Closed(Why::Changed));
    assert_eq!(
        recovery.handle(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    assert_eq!(*recovery.state(), State::Closed(Why::Changed));
    let none = recovery::Event::Stopped {
        blamed: None,
        file: File::None,
    };
    assert_eq!(recovery.handle(none.clone()), [recovery::Effect::Retry]);
    // A stop that isn't the visitor's while it starts has nothing to
    // close; a restart pressed again there starts it again.
    let mut again = recovery.clone();
    assert!(again.handle(none.clone()).is_empty());
    assert_eq!(*again.state(), State::Closed(Why::Stopped));
    recovery.handle(recovery::Event::Restart);
    assert_eq!(recovery.handle(none), [recovery::Effect::Retry]);
    assert_eq!(recovery.handle(recovery::Event::Ready), said);
}

#[test]
fn restart_while_duckdb_starts_or_the_file_opens_starts_over() {
    // A new engine that never answers, or a read that never ends.
    for steps in 0..2 {
        let mut bench = Bench::new(vec![filtered()]);
        bench.stop(Some(0));
        if steps == 1 {
            bench.send(recovery::Event::Ready);
        }
        let before = bench.recovery.state().clone();
        assert_eq!(
            bench.send(recovery::Event::Restart),
            [recovery::Effect::StopEngine]
        );
        assert_eq!(*bench.recovery.state(), before);
        assert_eq!(
            bench.stop(None),
            [
                recovery::Effect::Lose { blamed: None },
                recovery::Effect::Mark { by_visitor: true },
                recovery::Effect::Retry,
            ]
        );
        assert!(matches!(bench.recovery.state(), State::Starting(_)));
        bench.back();
        bench.views[0].index_in(10);
        assert_eq!(bench.views[0].table, rows(&["A"], None));
    }
}

#[test]
fn an_engine_that_wont_start_or_a_file_that_wont_open_closes() {
    let mut bench = Bench::new(vec![filtered()]);
    bench.stop(None);
    assert_eq!(
        bench.send(recovery::Event::Unstarted),
        [recovery::Effect::Close {
            why: Why::Unstarted
        }]
    );
    // The engine's own retry, failing again, then loading.
    bench.send(recovery::Event::Retry);
    assert!(bench.send(recovery::Event::Unstarted).is_empty());
    assert_eq!(bench.closed(), Some(&Why::Unstarted));
    bench.send(recovery::Event::Retry);
    bench.send(recovery::Event::Ready);
    assert_eq!(*bench.recovery.state(), State::Running);

    let mut bench = Bench::new(vec![filtered()]);
    bench.stop(None);
    bench.send(recovery::Event::Ready);
    let why = Why::Unopened("it can't be read".into());
    assert_eq!(
        bench.send(recovery::Event::Unopened("it can't be read".into())),
        [recovery::Effect::Close { why: why.clone() }]
    );
    // DuckDB is up: a stop from here is a plain one, with Retry.
    assert!(bench.stop(None).is_empty());
    assert_eq!(bench.closed(), Some(&Why::Stopped));
}

#[test]
fn another_file_opened_during_recovery_gives_it_up() {
    for steps in 0..3 {
        let mut bench = Bench::new(vec![filtered()]);
        bench.stop(None);
        if steps >= 1 {
            bench.send(recovery::Event::Ready);
        }
        if steps >= 2 {
            bench.send(recovery::Event::Opened(shape(100)));
        }
        // The engine is starting or up already.
        assert!(bench.send(recovery::Event::Replaced).is_empty());
        assert_eq!(*bench.recovery.state(), State::Running);
    }
}

#[test]
fn every_other_cell_of_the_recoverys_table_is_nothing() {
    let stop = recovery::Stop {
        blamed: None,
        by_visitor: false,
        file: opened(15_000),
        corrected: false,
    };
    let stopped = recovery::Event::Stopped {
        blamed: None,
        file: File::Open(opened(400)),
    };
    use recovery::Event as E;
    let correct = E::Correct {
        file: File::Open(opened(400)),
    };
    let ended = E::Ended {
        ran_out: Some(0),
        file: File::Open(opened(400)),
        kept: true,
    };
    // The views' database, ended or put back, is nothing to these.
    for state in [
        State::Stopped(stop.clone()),
        State::Starting(stop.clone()),
        State::Opening(stop.clone()),
        State::Restarting {
            reopen: true,
            said: true,
        },
        State::Closed(Why::Twice),
    ] {
        for event in [ended.clone(), E::PutBack, E::NotPutBack] {
            let mut recovery = Recovery::in_state(state.clone());
            assert!(recovery.handle(event.clone()).is_empty(), "{event:?}");
            assert_eq!(*recovery.state(), state, "{event:?}");
            assert!(recovery.keeps(), "{event:?} in {state:?}");
        }
    }
    let cells: Vec<(State, Vec<E>)> = vec![
        (
            State::Running,
            vec![
                E::ReadAgain,
                E::Ready,
                E::Opened(shape(100)),
                E::Unopened(FULL.into()),
                E::Settled,
                E::Replaced,
                E::Retry,
                E::Answered,
                E::Correct { file: File::None },
                E::PutBack,
                E::Ended {
                    ran_out: None,
                    file: File::None,
                    kept: true,
                },
            ],
        ),
        (
            State::PuttingBack {
                ran_out: Some(1),
                recovering: None,
            },
            vec![
                correct.clone(),
                ended.clone(),
                E::ReadAgain,
                E::Ready,
                E::Unstarted,
                E::Opened(shape(100)),
                E::Changed,
                E::Unopened(FULL.into()),
                E::Settled,
                E::Retry,
                E::Silent,
                E::Answered,
            ],
        ),
        (
            State::Rereading(Some(opened(400))),
            vec![
                ended.clone(),
                E::PutBack,
                E::ReadAgain,
                E::Ready,
                E::Unstarted,
                E::Changed,
                E::Settled,
                E::Retry,
                E::Silent,
                E::Answered,
            ],
        ),
        (
            State::Stopped(stop.clone()),
            vec![
                correct.clone(),
                stopped.clone(),
                E::Ready,
                E::Unstarted,
                E::Opened(shape(100)),
                E::Changed,
                E::Unopened(FULL.into()),
                E::Settled,
                E::Retry,
                E::Silent,
                E::Answered,
            ],
        ),
        (
            State::Starting(stop.clone()),
            vec![
                correct.clone(),
                E::ReadAgain,
                E::Opened(shape(100)),
                E::Changed,
                E::Unopened(FULL.into()),
                E::Settled,
                E::Retry,
                E::Answered,
            ],
        ),
        (
            State::Opening(stop.clone()),
            vec![
                correct.clone(),
                E::ReadAgain,
                E::Ready,
                E::Unstarted,
                E::Settled,
                E::Retry,
                E::Silent,
                E::Answered,
            ],
        ),
        (
            State::Restoring(stop),
            vec![
                E::PutBack,
                E::NotPutBack,
                correct.clone(),
                E::ReadAgain,
                E::Ready,
                E::Unstarted,
                E::Opened(shape(100)),
                E::Changed,
                E::Unopened(FULL.into()),
                E::Retry,
                E::Silent,
                E::Answered,
            ],
        ),
        (
            State::Restarting {
                reopen: true,
                said: true,
            },
            vec![
                correct.clone(),
                E::ReadAgain,
                E::Opened(shape(100)),
                E::Changed,
                E::Unopened(FULL.into()),
                E::Settled,
                E::Retry,
                E::Answered,
            ],
        ),
        (
            State::Closed(Why::Twice),
            vec![
                correct.clone(),
                E::ReadAgain,
                E::Unstarted,
                E::Opened(shape(100)),
                E::Changed,
                E::Unopened(FULL.into()),
                E::Settled,
                E::Replaced,
                E::Answered,
            ],
        ),
        (
            State::Closed(Why::Changed),
            vec![
                ended.clone(),
                E::PutBack,
                correct.clone(),
                E::ReadAgain,
                E::Ready,
                E::Settled,
                E::Retry,
                E::Silent,
                E::Answered,
            ],
        ),
        (
            State::Closed(Why::ChangedOpen),
            vec![
                correct,
                E::ReadAgain,
                E::Ready,
                E::Changed,
                E::Settled,
                E::Retry,
                E::Silent,
                E::Answered,
            ],
        ),
    ];
    for (state, events) in cells {
        for event in events {
            let mut recovery = Recovery::in_state(state.clone());
            assert!(
                recovery.handle(event.clone()).is_empty(),
                "{event:?} in {state:?}"
            );
            assert_eq!(*recovery.state(), state, "{event:?} in {state:?}");
            assert!(!recovery.silent(), "{event:?} in {state:?}");
        }
    }
}

// The engine's start gone silent (`docs/DECISIONS.md`, "Scope",
// 2026-12-27, "A start that goes silent…").

/// The engine's stop, with nothing open.
fn stopped_bare() -> recovery::Event {
    recovery::Event::Stopped {
        blamed: None,
        file: File::None,
    }
}

/// Sends `recovery` the silence, which starts and stops nothing.
fn goes_silent(recovery: &mut Recovery) {
    let state = recovery.state().clone();
    assert!(recovery.handle(recovery::Event::Silent).is_empty());
    assert!(recovery.silent(), "not silent in {state:?}");
    assert_eq!(*recovery.state(), state);
}

#[test]
fn retry_on_a_first_start_gone_silent_starts_another_and_says_nothing_after() {
    // No file open, or one chosen and held for the start (which a stop is
    // told of as none open), in either state of the page.
    let mut page = Recovery::new();
    goes_silent(&mut page);
    assert_eq!(
        page.handle(recovery::Event::Retry),
        [recovery::Effect::StopEngine]
    );
    assert!(!page.silent());
    // A second press before the stop is reported, or the clock's.
    assert!(page.handle(recovery::Event::Retry).is_empty());
    assert!(page.handle(recovery::Event::Silent).is_empty());
    assert!(!page.silent());
    // The stop is the visitor's: never "DuckDB stopped".
    assert_eq!(page.handle(stopped_bare()), [recovery::Effect::Retry]);
    assert_eq!(
        *page.state(),
        State::Restarting {
            reopen: false,
            said: false
        }
    );
    // A second press while the new one starts, with nothing silent.
    assert!(page.handle(recovery::Event::Retry).is_empty());
    // It goes silent in its turn, and again.
    for _ in 0..2 {
        goes_silent(&mut page);
        assert_eq!(
            page.handle(recovery::Event::Retry),
            [recovery::Effect::StopEngine]
        );
        assert_eq!(page.handle(stopped_bare()), [recovery::Effect::Retry]);
    }
    // Up: the status bar's own words, and no notice.
    assert!(page.handle(recovery::Event::Ready).is_empty());
    assert_eq!(*page.state(), State::Running);
}

#[test]
fn a_restart_that_fails_closes_only_a_file_it_was_to_open_afresh() {
    // `reopen`: false with no file open, or one held for the engine, which
    // a close would let go: it waits on for the next Retry.
    for (event, why, closes) in [
        (recovery::Event::Unstarted, Why::Unstarted, Why::Unstarted),
        (stopped_bare(), Why::Stopped, Why::Twice),
    ] {
        for said in [false, true] {
            let restarting = |reopen| Recovery::in_state(State::Restarting { reopen, said });
            let mut held = restarting(false);
            assert!(held.handle(event.clone()).is_empty());
            assert_eq!(*held.state(), State::Closed(why.clone()));
            assert_eq!(
                held.handle(recovery::Event::Retry),
                [recovery::Effect::Retry]
            );
            assert!(held.handle(recovery::Event::Ready).is_empty());
            assert_eq!(*held.state(), State::Running);

            let mut afresh = restarting(true);
            assert_eq!(
                afresh.handle(event.clone()),
                [recovery::Effect::Close {
                    why: closes.clone()
                }]
            );
            assert_eq!(*afresh.state(), State::Closed(closes.clone()));
        }
    }
}

#[test]
fn a_silent_start_that_ends_by_itself_is_taken_as_any() {
    // A slow answer, unpressed.
    let mut page = Recovery::new();
    goes_silent(&mut page);
    assert!(page.handle(recovery::Event::Answered).is_empty());
    assert!(!page.silent());
    assert!(page.handle(recovery::Event::Retry).is_empty());
    goes_silent(&mut page);
    assert!(page.handle(recovery::Event::Ready).is_empty());
    assert!(!page.silent());
    assert_eq!(*page.state(), State::Running);

    // It failed: Retry is a failed start's, and stops nothing.
    let mut page = Recovery::new();
    goes_silent(&mut page);
    page.handle(recovery::Event::Unstarted);
    assert!(!page.silent());
    assert_eq!(
        page.handle(recovery::Event::Retry),
        [recovery::Effect::Retry]
    );

    // It stopped, unasked: the same.
    let mut page = Recovery::new();
    goes_silent(&mut page);
    assert!(page.handle(stopped_bare()).is_empty());
    assert!(!page.silent());
    assert_eq!(*page.state(), State::Closed(Why::Stopped));
}

#[test]
fn a_press_as_the_start_fails_is_forgotten_with_it() {
    for press in [recovery::Event::Retry, recovery::Event::Restart] {
        let mut page = Recovery::new();
        goes_silent(&mut page);
        assert_eq!(page.handle(press), [recovery::Effect::StopEngine]);
        // The load failed first: its stop is never reported.
        assert!(page.handle(recovery::Event::Unstarted).is_empty());
        assert_eq!(*page.state(), State::Closed(Why::Unstarted));
        assert_eq!(
            page.handle(recovery::Event::Retry),
            [recovery::Effect::Retry]
        );
        // The next start goes silent in its turn, and says so.
        goes_silent(&mut page);
        assert!(page.handle(recovery::Event::Ready).is_empty());
        // A stop later is DuckDB's own, never the visitor's.
        assert!(page.handle(stopped_bare()).is_empty());
        assert_eq!(*page.state(), State::Closed(Why::Stopped));
    }
}

#[test]
fn retry_on_a_silent_start_from_closed_stops_it_first() {
    // Retry pressed after a close, and that start goes silent.
    for press in [recovery::Event::Retry, recovery::Event::Restart] {
        let mut page = Recovery::in_state(State::Closed(Why::Twice));
        assert_eq!(
            page.handle(recovery::Event::Retry),
            [recovery::Effect::Retry]
        );
        goes_silent(&mut page);
        assert_eq!(
            page.handle(press.clone()),
            [recovery::Effect::StopEngine],
            "{press:?}"
        );
        assert!(!page.silent());
        assert_eq!(page.handle(stopped_bare()), [recovery::Effect::Retry]);
        // Restart says so once DuckDB is up; Retry doesn't.
        let said = press == recovery::Event::Restart;
        assert_eq!(
            *page.state(),
            State::Restarting {
                reopen: false,
                said
            }
        );
        assert_eq!(page.handle(recovery::Event::Ready).len(), usize::from(said));
    }
}

#[test]
fn retry_on_a_silent_restart_keeps_what_the_restart_promised() {
    // Restart during a file's first read: opened afresh, and said.
    let mut page = Recovery::new();
    page.handle(recovery::Event::Restart);
    page.handle(recovery::Event::Stopped {
        blamed: None,
        file: File::Reading,
    });
    goes_silent(&mut page);
    page.handle(recovery::Event::Retry);
    assert_eq!(page.handle(stopped_bare()), [recovery::Effect::Retry]);
    assert_eq!(
        page.handle(recovery::Event::Ready),
        [
            recovery::Effect::OpenAfresh,
            recovery::Effect::Recovered {
                blamed: None,
                by_visitor: true
            }
        ]
    );

    // Restart pressed over a Retry not reported yet, or the other way:
    // one stop, and Restart's word is kept.
    for presses in [
        [recovery::Event::Retry, recovery::Event::Restart],
        [recovery::Event::Restart, recovery::Event::Retry],
    ] {
        let mut page = Recovery::new();
        goes_silent(&mut page);
        for press in presses {
            page.handle(press);
        }
        page.handle(stopped_bare());
        assert_eq!(
            *page.state(),
            State::Restarting {
                reopen: false,
                said: true
            }
        );
    }
}

#[test]
fn retry_while_recovery_starts_silently_starts_it_over_and_keeps_the_file() {
    // Slow to open too: the press asks nothing more.
    let mut bench = Bench::slow(vec![filtered()]);
    bench.stop(None);
    bench.send(recovery::Event::ReadAgain);
    goes_silent(&mut bench.recovery);
    assert_eq!(
        bench.send(recovery::Event::Retry),
        [recovery::Effect::StopEngine]
    );
    assert_eq!(
        bench.stop(None),
        [
            recovery::Effect::Lose { blamed: None },
            recovery::Effect::Mark { by_visitor: true },
            recovery::Effect::Retry,
        ]
    );
    bench.back();
    bench.views[0].index_in(10);
    assert_eq!(bench.views[0].table, rows(&["A"], None));
    assert_eq!(
        bench.send(recovery::Event::Settled),
        [recovery::Effect::Recovered {
            blamed: None,
            by_visitor: true
        }]
    );
}

#[test]
fn another_file_opened_as_a_start_is_silent_leaves_it_silent() {
    let mut bench = Bench::new(vec![filtered()]);
    bench.stop(None);
    goes_silent(&mut bench.recovery);
    // The file is held for the same start, which hasn't answered.
    assert!(bench.send(recovery::Event::Replaced).is_empty());
    assert_eq!(*bench.recovery.state(), State::Running);
    assert!(bench.recovery.silent());
    assert_eq!(
        bench.send(recovery::Event::Retry),
        [recovery::Effect::StopEngine]
    );
    assert_eq!(bench.send(stopped_bare()), [recovery::Effect::Retry]);
    assert!(bench.send(recovery::Event::Ready).is_empty());
}

// A correction to how the CSV is read (`docs/DECISIONS.md`, "Scope",
// 2026-12-08, "A read again's edges").

impl Bench {
    /// The visitor corrects how the open file is read.
    fn correct(&mut self) -> Vec<recovery::Effect> {
        self.send(recovery::Event::Correct {
            file: File::Open(self.file.clone()),
        })
    }

    /// The correction's read ended with these columns' filters gone: each
    /// view hears the file was read again, then that it is back.
    fn reread(&mut self, dropped: &[&str]) {
        let dropped: Vec<Filter> = dropped.iter().map(|column| filter(column)).collect();
        for view in &mut self.views {
            // The controller dropped them itself (`Controller::retype`).
            view.controller
                .filters
                .retain(|filter| !dropped.contains(filter));
            // The read's entry, the view's current, is written with what
            // the view kept (`Log::reread`).
            if let Some(state) = view
                .current
                .and_then(|entry| view.log[entry as usize].state.as_mut())
            {
                state.filters.retain(|filter| !dropped.contains(filter));
            }
            view.send(Event::Reread {
                dropped: dropped.clone(),
            });
        }
        assert_eq!(
            self.send(recovery::Event::Opened(shape(77))),
            [recovery::Effect::Restore]
        );
        assert_eq!(*self.recovery.state(), State::Running);
    }
}

#[test]
fn a_correction_gives_the_rows_up_and_reads_the_file_again() {
    let mut duplicate = filtered_and_sorted();
    duplicate.send(Event::Parked);
    let mut grouping = grouping();
    grouping.send(Event::Parked);
    let mut bench = Bench::new(vec![filtered(), duplicate, grouping]);
    let logs: Vec<Vec<Logged>> = bench.views.iter().map(|view| view.log.clone()).collect();

    // Nothing blamed, the log unmarked, the engine never started again.
    assert_eq!(
        bench.correct(),
        [recovery::Effect::GiveUp, recovery::Effect::Read]
    );
    assert_eq!(*bench.recovery.state(), State::Rereading(Some(opened(400))));
    assert!(bench.recovery.down());
    for view in &bench.views {
        assert!(view.machine.down() && !view.drawn);
    }

    // Read with other rows and columns: the file's, never a changed file.
    bench.reread(&[]);
    for (view, log) in bench.views.iter().zip(&logs) {
        assert!(!view.machine.down());
        assert_eq!(view.log, *log);
    }
    // The shown view's rows are built again over the new tables.
    let shown = &mut bench.views[0];
    assert_eq!(shown.building(), Some(vec![filter("A")]));
    shown.index_in(8);
    assert!(shown.drawn && shown.table == rows(&["A"], None));
    // Each other view when it is shown, a grouping made again.
    let grouping = &mut bench.views[2];
    grouping.send(Event::Shown);
    assert!(grouping.machine.making && grouping.started.is_empty());
    grouping.send(Event::Made { count: Some(9) });
    assert_eq!(grouping.machine.stage(), Stage::AtRest);
    assert_eq!(grouping.machine.count, Some(9));
}

#[test]
fn a_filter_the_new_types_cant_write_leaves_the_rows() {
    let mut view = World::two_filters_landed();
    let sorted = view.step(rows(&["A", "B"], Some("s")));
    view.copy_in();
    let mut bench = Bench::new(vec![view]);
    bench.correct();
    // `B` compared numbers, and its column is text now: the controller
    // dropped it, and the rows are `A`'s, their sort kept.
    bench.reread(&["B"]);
    let view = &mut bench.views[0];
    assert_eq!(view.building(), Some(vec![filter("A")]));
    view.index_in(6);
    view.copy_in();
    assert_eq!(view.table, rows(&["A"], Some("s")));
    assert_eq!(view.machine.stage(), Stage::AtRest);
    // The step is its entry still: what it asked is kept for the way back.
    assert_eq!(view.current, Some(sorted));
}

#[test]
fn a_view_whose_task_failed_is_made_again_by_a_read() {
    // A grouping by a period of a column read as text: its task fails.
    let mut failed = World::view(false, true, Rows::default());
    failed.send(Event::Unmade);
    assert!(failed.machine.is_unmade());
    let mut bench = Bench::new(vec![failed]);
    // The column is read as found again: the new reading may write it.
    bench.correct();
    assert!(bench.views[0].machine.is_unmade() && !bench.views[0].machine.down());
    bench.reread(&[]);
    let view = &mut bench.views[0];
    assert!(!view.machine.is_unmade() && view.machine.making && !view.machine.down());
    view.send(Event::Made { count: Some(7) });
    assert!(!view.machine.making);
    assert_eq!(view.machine.stage(), Stage::AtRest);
    assert_eq!(view.machine.count, Some(7));
}

#[test]
fn a_reread_heard_with_no_read_under_way_changes_nothing() {
    let mut view = filtered();
    let before = view.machine.clone();
    assert!(
        view.send(Event::Reread {
            dropped: vec![filter("A")]
        })
        .is_empty()
    );
    assert_eq!(view.machine, before);
}

#[test]
fn a_second_correction_replaces_the_read() {
    let mut bench = Bench::new(vec![World::file()]);
    bench.correct();
    assert_eq!(bench.correct(), [recovery::Effect::Read]);
    assert_eq!(*bench.recovery.state(), State::Rereading(Some(opened(400))));
}

#[test]
fn a_correction_of_a_file_in_its_first_read_reads_it_from_its_start() {
    let mut bench = Bench::new(vec![World::file()]);
    assert_eq!(
        bench.send(recovery::Event::Correct {
            file: File::Reading
        }),
        [recovery::Effect::GiveUp, recovery::Effect::Read]
    );
    assert_eq!(*bench.recovery.state(), State::Rereading(None));
    // It was never read whole: a stop of DuckDB closes it, as a first
    // read's does.
    assert_eq!(
        bench.stop(None),
        [recovery::Effect::Close {
            why: Why::FirstRead
        }]
    );
}

#[test]
fn a_correction_with_no_file_open_does_nothing() {
    let mut recovery = Recovery::new();
    assert!(
        recovery
            .handle(recovery::Event::Correct { file: File::None })
            .is_empty()
    );
    assert_eq!(*recovery.state(), State::Running);
}

#[test]
fn a_stop_during_a_corrections_read_recovers_with_the_correction() {
    for slow in [false, true] {
        let mut bench = if slow {
            Bench::slow(vec![filtered()])
        } else {
            Bench::new(vec![filtered()])
        };
        bench.correct();
        // The views lost their tables when the read began: marked, then
        // begun or offered by the file's last whole read.
        let effects = bench.stop(None);
        if slow {
            assert_eq!(effects, [recovery::Effect::Mark { by_visitor: false }]);
            assert!(matches!(bench.recovery.state(), State::Stopped(_)));
            bench.send(recovery::Event::ReadAgain);
        } else {
            assert_eq!(
                effects,
                [
                    recovery::Effect::Mark { by_visitor: false },
                    recovery::Effect::Retry
                ]
            );
        }
        assert!(matches!(bench.recovery.state(), State::Starting(stop) if stop.corrected));
        assert_eq!(
            bench.send(recovery::Event::Ready),
            [recovery::Effect::OpenFile]
        );
        // Whatever columns the correction makes are the file's.
        for view in &mut bench.views {
            view.send(Event::Reread {
                dropped: Vec::new(),
            });
        }
        assert_eq!(
            bench.send(recovery::Event::Opened(shape(77))),
            [recovery::Effect::Restore]
        );
        assert!(matches!(bench.recovery.state(), State::Restoring(_)));
        bench.views[0].index_in(8);
        assert_eq!(
            bench.send(recovery::Event::Settled),
            [recovery::Effect::Recovered {
                blamed: None,
                by_visitor: false
            }]
        );
    }
}

#[test]
fn a_second_stop_after_a_corrections_read_stopped_closes_the_file() {
    let mut bench = Bench::new(vec![filtered()]);
    bench.correct();
    bench.stop(None);
    assert_eq!(
        bench.stop(None),
        [recovery::Effect::Close { why: Why::Twice }]
    );
}

#[test]
fn restart_during_a_corrections_read_reads_with_the_correction() {
    // A file read whole once: recovered unasked, however slow.
    let mut bench = Bench::slow(vec![filtered()]);
    bench.correct();
    assert_eq!(
        bench.send(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    assert_eq!(
        bench.stop(None),
        [
            recovery::Effect::Mark { by_visitor: true },
            recovery::Effect::Retry
        ]
    );
    assert!(matches!(bench.recovery.state(), State::Starting(stop) if stop.corrected));

    // One never read whole: opened afresh, never closed.
    let mut recovery = Recovery::in_state(State::Rereading(None));
    assert_eq!(
        recovery.handle(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    let stopped = recovery::Event::Stopped {
        blamed: None,
        file: File::Reading,
    };
    assert_eq!(recovery.handle(stopped), [recovery::Effect::Retry]);
    assert_eq!(
        *recovery.state(),
        State::Restarting {
            reopen: true,
            said: true
        }
    );
}

#[test]
fn a_press_while_a_corrections_read_is_recovered_keeps_the_correction() {
    // While DuckDB starts, as the file opens, and as its rows are built:
    // the file comes back with the columns the correction makes, never as
    // one that changed.
    for steps in 0..3 {
        let mut bench = Bench::new(vec![filtered()]);
        bench.correct();
        bench.stop(None);
        if steps >= 1 {
            bench.send(recovery::Event::Ready);
        }
        if steps >= 2 {
            bench.send(recovery::Event::Opened(shape(90)));
        }
        if steps == 0 {
            goes_silent(&mut bench.recovery);
            bench.send(recovery::Event::Retry);
        } else {
            bench.send(recovery::Event::Restart);
        }
        bench.stop(None);
        assert!(
            matches!(bench.recovery.state(), State::Starting(stop) if stop.corrected && stop.by_visitor),
            "after {steps} steps"
        );
        bench.send(recovery::Event::Ready);
        assert_eq!(
            bench.send(recovery::Event::Opened(shape(90))),
            [recovery::Effect::Restore]
        );
    }
}

#[test]
fn a_corrections_read_that_makes_no_rows_closes_the_file() {
    let mut bench = Bench::new(vec![filtered()]);
    bench.correct();
    assert_eq!(
        bench.send(recovery::Event::Unopened(FULL.into())),
        [recovery::Effect::Close {
            why: Why::Unopened(FULL.into())
        }]
    );
}

#[test]
fn another_file_opened_gives_a_corrections_read_up() {
    let mut bench = Bench::new(vec![filtered()]);
    bench.correct();
    assert!(bench.send(recovery::Event::Replaced).is_empty());
    assert_eq!(*bench.recovery.state(), State::Running);
}

// What the model test found (`rows/model/recovering.rs`), each shortened
// to its fewest events.

#[test]
fn a_step_waiting_on_its_sorts_copy_keeps_its_count_through_a_stop() {
    let mut view = World::file();
    let sort = view.step(rows(&[], Some("s")));
    assert!(view.counted(sort, None));
    let mut bench = Bench::new(vec![view]);
    // Blamed for nothing, its reply doesn't change: down, back, landed.
    bench.stop(None);
    assert!(bench.views[0].counted(sort, None));
    bench.back();
    assert!(bench.views[0].counted(sort, None));
    bench.views[0].copy_in();
    assert!(bench.views[0].counted(sort, None));
    assert_eq!(bench.views[0].table, rows(&[], Some("s")));
}

#[test]
fn a_going_back_refused_is_still_the_one_rewritten_after_its_rows_are_built_again() {
    let mut view = World::two_filters_landed();
    let a = view.undo().expect("an entry to go back to");
    view.fail(FULL);
    let step = view.current.expect("the refusal's step");
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    let view = &mut bench.views[0];
    view.index_in(5);
    assert_eq!(view.table, rows(&["A", "B"], None));

    // The same going back, refused again from that step: rewritten.
    let entries = view.log.len();
    view.back(a);
    view.fail(FULL);
    assert_eq!(view.log.len(), entries);
    assert_eq!(view.current, Some(step));
    assert_eq!(view.log[step as usize].rewritten, 1);
}

#[test]
fn a_stop_pressed_while_duckdb_is_down_with_nothing_waiting_does_nothing() {
    let mut bench = Bench::new(vec![World::sorted()]);
    bench.stop(None);
    let view = &mut bench.views[0];
    let before = (view.log.clone(), view.controller.clone());
    assert_eq!(view.machine.sort_step(), None);
    assert!(view.send(Event::StopSort { refused: None }).is_empty());
    assert!(view.send(Event::StopBuild { refused: None }).is_empty());
    assert_eq!((view.log.clone(), view.controller.clone()), before);
    assert_eq!(view.machine.rest(), None);
    // Back, its sort is built again as it was.
    bench.back();
    bench.views[0].copy_in();
    assert_eq!(bench.views[0].table, rows(&[], Some("s")));
}

#[test]
fn a_second_stop_of_the_build_while_down_meets_only_a_step_that_changed_no_rows() {
    let mut view = World::file();
    let filter_step = view.step(rows(&["A"], None));
    let hide = view.step(rows(&["A"], None));
    let mut bench = Bench::new(vec![view]);
    bench.stop(None);
    let view = &mut bench.views[0];
    view.send(Event::StopBuild { refused: None });
    assert!(view.stopped(filter_step));
    let log = view.log.clone();
    assert!(view.send(Event::StopBuild { refused: None }).is_empty());
    assert_eq!(view.log, log);
    // Back, every row lands at once, and the hide is counted over it.
    bench.back();
    assert!(bench.views[0].drawn);
    assert!(bench.views[0].counted(hide, None));
}

/// The file's view shown, and a second view parked, the engine stopped
/// and back: Running again, the second view not yet built again.
fn back_with_a_view_parked(mut parked: World) -> Bench {
    parked.send(Event::Parked);
    let mut bench = Bench::new(vec![World::file(), parked]);
    bench.restarted();
    bench.send(recovery::Event::Settled);
    assert_eq!(*bench.recovery.state(), State::Running);
    assert!(bench.views[1].machine.forgot() && bench.views[1].running.is_empty());
    bench
}

#[test]
fn a_rebuild_that_was_running_when_duckdb_stopped_again_rests() {
    // Its index.
    let mut bench = back_with_a_view_parked(filtered());
    bench.views[1].send(Event::Shown);
    assert_eq!(bench.views[1].building(), Some(vec![filter("A")]));
    bench.stop(Some(1));
    let started = bench.views[1].started.len();
    bench.back();
    let view = &mut bench.views[1];
    // What was running is not run again: where the task was says why.
    assert_eq!(view.machine.rest(), Some(&Rest::Failed(STOPPED.into())));
    assert_eq!(view.started.len(), started);
    assert!(view.line.is_none() && !view.drawn);
    view.send(Event::TryAgain);
    view.index_in(10);
    assert_eq!(view.table, rows(&["A"], None));

    // Their sort's copy, with nothing else asked.
    let mut bench = back_with_a_view_parked(filtered_and_sorted());
    bench.views[1].send(Event::Shown);
    bench.views[1].index_in(10);
    bench.stop(Some(1));
    let started = bench.views[1].started.len();
    bench.back();
    let view = &mut bench.views[1];
    assert_eq!(view.machine.rest(), Some(&Rest::Failed(STOPPED.into())));
    assert_eq!(view.started.len(), started);
    assert!(view.line.is_none());
    assert_eq!(view.controller, rows(&["A"], Some("s")));
}

#[test]
fn an_engine_that_wont_start_with_no_recovery_under_way_closes_nothing_and_leaves_retry() {
    // The page's first start.
    let mut page = Recovery::new();
    assert!(page.handle(recovery::Event::Unstarted).is_empty());
    assert_eq!(*page.state(), State::Closed(Why::Unstarted));
    assert_eq!(
        page.handle(recovery::Event::Retry),
        [recovery::Effect::Retry]
    );
    assert!(page.handle(recovery::Event::Ready).is_empty());
    assert_eq!(*page.state(), State::Running);

    // Started for another file as a recovery was given up: Restart has
    // an engine that is down to start, and stops none.
    let mut bench = Bench::slow(vec![filtered()]);
    bench.stop(None);
    assert_eq!(
        bench.send(recovery::Event::Replaced),
        [recovery::Effect::Retry]
    );
    assert!(bench.send(recovery::Event::Unstarted).is_empty());
    assert_eq!(bench.closed(), Some(&Why::Unstarted));
    assert_eq!(
        bench.send(recovery::Event::Restart),
        [recovery::Effect::Retry]
    );
    assert_eq!(
        *bench.recovery.state(),
        State::Restarting {
            reopen: false,
            said: true
        }
    );
}

#[test]
fn a_stop_over_every_row_of_the_file_stops_the_steps_and_never_rests_them() {
    let mut view = World::file();
    let both = view.step(rows(&["A"], Some("s")));
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    let view = &mut bench.views[0];
    let clear = view.step(rows(&[], Some("s")));
    view.send(Event::StopBuild { refused: None });
    assert!(view.stopped(both) && view.stopped(clear));
    // Every row needs no build: it lands, and nothing waits for a press.
    assert_eq!(view.machine.rest(), None);
    assert!(view.drawn && view.running.is_empty());
    assert_eq!(view.table, Rows::default());
    assert_eq!(view.machine.stage(), Stage::AtRest);
}

#[test]
fn a_rebuilds_sort_refused_under_a_step_that_changed_no_rows_lands_them_unsorted_once() {
    let mut view = World::file();
    view.step(rows(&[], Some("t")));
    view.copy_in();
    let more = view.step(rows(&["A"], Some("t")));
    let hide = view.step(rows(&["A"], Some("t")));
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    let view = &mut bench.views[0];
    view.fail(FULL);
    assert_eq!(*view.reply(more), Reply::Ended(End::Failed(FULL.into())));
    // The rows that were on screen are built again: their sort's copy,
    // refused. No going back asked it, and it is not asked again.
    let started = view.started.len();
    view.fail(FULL);
    assert_eq!(view.started.len(), started);
    assert!(view.running.is_empty() && view.drawn);
    assert_eq!(view.table, Rows::default());
    assert!(matches!(
        view.log.last().map(|entry| &entry.reply),
        Some(Reply::Added(Added::CouldntKeepSort { .. }))
    ));
    assert!(view.counted(hide, None));
    assert_eq!(view.machine.stage(), Stage::AtRest);
}

#[test]
fn a_sorts_stop_over_rows_to_be_built_again_ends_what_waits_while_down() {
    let mut bench = Bench::new(vec![World::sorted()]);
    bench.restarted();
    let view = &mut bench.views[0];
    let more = view.step(rows(&["B"], Some("s")));
    let clear = view.step(rows(&[], Some("s")));
    // Stopped again, by the visitor's own restart.
    bench.send(recovery::Event::Restart);
    bench.stop(None);
    let view = &mut bench.views[0];
    assert!(view.machine.down());
    // The build's: the steps end, and the rows' own sort stays theirs.
    assert_eq!(view.stop_sort(), None);
    assert!(view.stopped(more) && view.stopped(clear));
    assert_eq!(view.controller, rows(&[], Some("s")));
    assert_eq!(view.current, Some(1));
    assert_eq!(view.machine.rest(), None);
    bench.back();
    bench.views[0].copy_in();
    assert_eq!(bench.views[0].table, rows(&[], Some("s")));
}

#[test]
fn rows_that_cant_be_built_again_rest_only_while_nothing_else_is_asked() {
    let mut view = World::two_filters_landed();
    view.undo().expect("an entry to go back to");
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    let view = &mut bench.views[0];
    assert_eq!(view.building(), Some(vec![filter("A")]));
    // A step asks the rows that were on screen, and their index is
    // refused: the going back under it asks other rows, which are built.
    let again = view.step(rows(&["A", "B"], None));
    view.fail(FULL);
    assert_eq!(*view.reply(again), Reply::Ended(End::Failed(FULL.into())));
    assert_eq!(view.machine.rest(), None);
    assert_eq!(view.building(), Some(vec![filter("A")]));
    view.index_in(10);
    assert!(view.drawn && !view.machine.forgot());
    assert_eq!(view.table, rows(&["A"], None));
}

#[test]
fn an_arrows_sort_goes_with_rows_that_cant_be_built_again() {
    // Pressed while they're built again.
    let mut bench = Bench::new(vec![filtered_and_sorted()]);
    bench.restarted();
    let view = &mut bench.views[0];
    view.arrow(None);
    view.fail(FULL);
    assert_eq!(view.machine.rest(), Some(&Rest::Failed(FULL.into())));
    assert_eq!(view.controller, rows(&["A"], Some("s")));
    assert!(view.running.is_empty());

    // Carried by a step that changed no rows: kept over them as they
    // were.
    let mut bench = Bench::new(vec![filtered_and_sorted()]);
    bench.restarted();
    let view = &mut bench.views[0];
    view.arrow(None);
    let hide = view.step(rows(&["A"], None));
    view.fail(FULL);
    assert_eq!(view.machine.rest(), Some(&Rest::Failed(FULL.into())));
    assert_eq!(view.log[hide as usize].state, Some(rows(&["A"], Some("s"))));
    assert_eq!(view.controller, rows(&["A"], Some("s")));
    assert!(view.counted(hide, Some(10)) && view.running.is_empty());
}

#[test]
fn a_blamed_copy_fails_as_it_would_have_over_rows_that_had_their_table() {
    // A sort step taken after an arrow's press of the same sort: its
    // copy's failure is read as it is with no stop, the rows not yet
    // marked without a table.
    let stopped = |blamed: bool| {
        let mut view = World::file();
        view.arrow(Some(by("t")));
        view.step(rows(&[], Some("t")));
        if blamed {
            let mut bench = Bench::new(vec![view]);
            bench.stop(Some(0));
            bench.views.remove(0)
        } else {
            view.fail(STOPPED);
            view
        }
    };
    let (with, without) = (stopped(true), stopped(false));
    assert_eq!(with.log, without.log);
    assert_eq!(with.controller, without.controller);
    assert_eq!(with.line, without.line);
}

#[test]
fn a_blamed_filter_over_a_going_back_answers_it_as_a_failure_at_rest_does() {
    // The engine stops under `B`'s index: its step fails as it would, and
    // nothing is asked beyond the rows on screen. The going back to entry
    // 1 is answered as an ordinary failure's rest answers it (left as it
    // was), not left waiting for rows nothing asks.
    let mut bench = Bench::new(vec![World::a_filter_over_a_going_back()]);
    bench.stop(Some(0));
    let mut without = World::a_filter_over_a_going_back();
    without.fail(STOPPED);
    let view = &mut bench.views[0];
    assert!(view.machine.down());
    assert_eq!(view.log, without.log);
    assert_eq!(view.controller, rows(&["A"], Some("s")));
    assert_eq!(*view.reply(3), Reply::Ended(End::Failed(STOPPED.into())));
    assert!(view.says(1, Said::NotCounted) && view.counted(4, Some(500)));
    let waiting: Vec<EntryId> = view.machine.pending().map(|entry| entry.entry).collect();
    assert_eq!(waiting, [4]);
    // A Stop meets nothing: only a step that changed no rows waits over
    // rows that aren't built yet.
    let log = view.log.clone();
    assert!(view.send(Event::StopBuild { refused: None }).is_empty());
    assert_eq!(view.log, log);
    // Back, they're built again, and the step after counts over them.
    bench.back();
    let view = &mut bench.views[0];
    view.index_in(500);
    view.copy_in();
    assert_eq!(view.table, rows(&["A"], Some("s")));
    assert!(view.counted(4, Some(500)) && view.machine.pending().next().is_none());
}

/// Filtered by `A` (10 rows) and landed; then `B` added, then `C` and the
/// sort by `s`, and a step changing no rows after it: entries 2, 3, and 4.
/// The engine stopped and back: their index is the one out, the rows on
/// screen to be built again.
fn steps_over_rows_built_again() -> Bench {
    let mut view = World::file();
    view.step(rows(&["A"], None));
    view.index_in(10);
    view.step(rows(&["A", "B"], None));
    view.step(rows(&["A", "B", "C"], Some("s")));
    view.step(rows(&["A", "B", "C"], Some("s")));
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    assert!(bench.views[0].machine.forgot());
    bench
}

#[test]
fn a_failure_while_rows_are_built_again_answers_the_steps_for_other_rows() {
    let mut bench = steps_over_rows_built_again();
    let view = &mut bench.views[0];
    view.fail(FULL);
    assert_eq!(*view.reply(3), Reply::Ended(End::Failed(FULL.into())));
    assert_eq!(view.controller, rows(&["A"], None));
    // Entry 2 asked `[A, B]`, which nothing asks now: "Not counted" for
    // good, as at rest, and no Stop says it stopped.
    assert!(view.says(2, Said::NotCounted));
    let waiting: Vec<EntryId> = view.machine.pending().map(|entry| entry.entry).collect();
    assert_eq!(waiting, [4]);
    view.send(Event::StopBuild { refused: None });
    assert!(view.says(2, Said::NotCounted));
    assert!(view.machine.rest().is_some());
}

#[test]
fn a_step_over_the_rows_on_screen_that_changed_them_keeps_its_way_back_through_a_failure() {
    // `[Z]` landed; `B` added, the sort by `t` set, then `B` cleared: the
    // last step asks the rows on screen sorted, its copy blamed. That step
    // changed rows and waits on, so the steps it was taken from wait with
    // it: a failure of the rows on screen goes back through them.
    let mut view = World::file();
    view.step(rows(&["Z"], None));
    view.index_in(0);
    view.step(rows(&["Z", "B"], None));
    view.step(rows(&["Z", "B"], Some("t")));
    let clear = view.step(rows(&["Z"], Some("t")));
    let mut bench = Bench::new(vec![view]);
    bench.stop(Some(0));
    let view = &bench.views[0];
    assert_eq!(view.controller, rows(&["Z"], None));
    assert!(view.machine.pending().any(|entry| entry.entry == clear));
    assert!(
        view.machine
            .pending()
            .any(|entry| entry.rows.filters != view.table.filters)
    );
    bench.back();
    // The rows on screen can't be built again: what the log goes back to
    // is what's asked (`World::check`, after every event).
    let view = &mut bench.views[0];
    view.fail(FULL);
    assert_eq!(*view.reply(clear), Reply::Ended(End::Failed(FULL.into())));
}

#[test]
fn an_undo_to_a_task_views_every_row_while_its_task_makes_them_again_waits_for_it() {
    // Seed 74810. A task's view opened sorted, its sort's Stop, then `Z`
    // landed: rows a step chose over the task's table. "Restart DuckDB"
    // takes that table with it, so the task makes it again, and `undo` to
    // every row of it (no filter, no sort) waits for the task: every row
    // is its table's, and there is none to land on until it's made.
    let mut view = World::view(false, true, rows(&[], Some("s")));
    view.send(Event::Made { count: None });
    let cleared = view.stop_sort().expect("the sort's Stop is a step");
    view.step(rows(&["Z"], None));
    view.index_in(0);
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    let view = &mut bench.views[0];
    assert!(view.machine.making && view.machine.forgot());
    let table = view.table.clone();
    assert_eq!(view.undo(), Some(cleared));
    // Nothing lands: the table still draws `Z`'s rows, without a table,
    // and the view waits for its task.
    assert_eq!(view.table, table);
    assert!(view.machine.making && view.machine.forgot() && view.machine.waits());
    assert!(view.running.is_empty());
    assert!(view.machine.pending().any(|entry| entry.entry == cleared));
    // The task's rows are in: every row of them lands, the going back
    // answered with them.
    view.send(Event::Made { count: None });
    assert_eq!(view.table, rows(&[], None));
    assert!(!view.machine.making && !view.machine.forgot());
    assert_eq!(view.machine.stage(), Stage::AtRest);
    assert_eq!(*view.reply(cleared), Reply::Said(Said::Rows(None)));
    assert!(view.machine.pending().next().is_none());
}

#[test]
fn a_going_back_to_other_rows_left_below_a_failure_over_rows_built_again_is_answered() {
    // Seed 362748254454667. Sorted by `s`, then `t`, then `undo`: a going
    // back to `s` waits under `C` added and a step changing no rows. A
    // correction's read takes the rows on screen's table, and `C`'s index
    // fails: what's asked is the rows on screen, sorted by `t`, which
    // nothing went back to. The going back is answered then, and when
    // their copy is refused it isn't read as the going back's: the rows
    // land unsorted, once, and nothing is asked again.
    let mut view = World::file();
    view.step(rows(&[], Some("s")));
    view.copy_in();
    view.step(rows(&[], Some("t")));
    view.copy_in();
    let back = view.undo().expect("a going back to the sort by `s`");
    let added = view.step(rows(&["C"], Some("s")));
    let hide = view.step(rows(&["C"], Some("s")));
    let mut bench = Bench::new(vec![view]);
    bench.correct();
    bench.reread(&[]);
    let view = &mut bench.views[0];
    assert!(view.machine.forgot());
    view.fail(FULL);
    assert_eq!(*view.reply(added), Reply::Ended(End::Failed(FULL.into())));
    assert_eq!(view.controller, rows(&[], Some("t")));
    let waiting: Vec<EntryId> = view.machine.pending().map(|entry| entry.entry).collect();
    assert_eq!(waiting, [hide]);
    // Its filters are the rows on screen's: counted with them.
    assert!(view.counted(back, None));
    let started = view.started.len();
    view.fail(FULL);
    assert_eq!(view.started.len(), started);
    assert!(view.running.is_empty() && view.drawn);
    assert_eq!(view.table, Rows::default());
    assert!(matches!(
        view.log.last().map(|entry| &entry.reply),
        Some(Reply::Added(Added::CouldntKeepSort { .. }))
    ));
    assert!(view.counted(hide, None));
    assert_eq!(view.machine.stage(), Stage::AtRest);
}

#[test]
fn a_sort_step_left_by_undo_over_rows_built_again_is_answered_by_their_failure() {
    // The engine stops with a sort by `t` waiting over `A`'s rows sorted
    // by `s`, and `undo` goes back to them: the step by `t` is no one's
    // way back now. Their index refused, it is answered as the rest
    // answers it, its count kept; the way back on it is then a going
    // back, refused as one, never the step said failed after its count.
    let mut view = World::file();
    view.step(rows(&["A"], Some("s")));
    view.index_in(10);
    view.copy_in();
    let sorted = view.step(rows(&["A"], Some("t")));
    let mut bench = Bench::new(vec![view]);
    bench.restarted();
    let view = &mut bench.views[0];
    view.undo();
    assert!(view.machine.forgot());
    view.fail(FULL);
    assert!(view.machine.rest().is_some());
    assert!(view.machine.pending().next().is_none());
    assert!(view.counted(sorted, Some(10)));
    view.back(sorted);
    view.fail(FULL);
    assert!(view.counted(sorted, Some(10)));
    assert!(matches!(
        view.log.last().map(|entry| &entry.reply),
        Some(Reply::Added(Added::CouldntGoBack { to, .. })) if *to == sorted
    ));
}

/// The rows on screen under the sort asked are forgotten, and no step
/// waiting set it: its Stop is a step that clears it, as over rows to come
/// at any time.
#[test]
fn a_sorts_stop_over_other_rows_than_those_forgotten_clears_the_sort() {
    let mut bench = Bench::new(vec![filtered_and_sorted()]);
    bench.restarted();
    let view = &mut bench.views[0];
    view.step(rows(&["B"], Some("s")));
    view.index_in(5);
    assert!(view.machine.forgot());
    let clear = view.stop_sort().expect("a step");
    assert!(view.counted(clear, Some(5)));
    assert_eq!(view.table, rows(&["B"], None));
}

/// The count held is the old read's until the rows land: a step that
/// changes no rows waits for the new one.
#[test]
fn a_step_after_a_corrections_read_waits_for_the_new_count() {
    let mut bench = Bench::new(vec![filtered()]);
    bench.correct();
    bench.reread(&[]);
    let view = &mut bench.views[0];
    let hide = view.step(rows(&["A"], None));
    assert!(view.counted(hide, Some(10)));
    view.index_in(8);
    assert!(view.counted(hide, Some(8)));
}

/// A stop that fails none of the view's builds leaves a step for other rows
/// waiting, though none are asked now: gone back to, it is its own step.
#[test]
fn a_stop_blamed_on_nothing_leaves_a_step_for_other_rows_waiting() {
    let mut bench = rebuilding();
    let view = &mut bench.views[0];
    let other = view.step(rows(&["B"], None));
    view.undo();
    assert_eq!(view.building(), Some(vec![filter("A")]));
    view.send(Event::Lost { blamed: None });
    view.send(Event::Restored);
    view.back(other);
    view.send(Event::StopBuild { refused: None });
    assert!(view.stopped(other));
    assert_eq!(view.stopped_back(), 0);
}

/// Made again by a read, its opening waits for its rows as it first did:
/// they can't be had, or are stopped, so the view closes.
#[test]
fn a_view_made_again_by_a_read_closes_if_its_first_rows_dont_come() {
    let made_again = |conditioned, opening| {
        let mut failed = World::view(conditioned, true, opening);
        failed.send(Event::Unmade);
        let mut bench = Bench::new(vec![failed]);
        bench.correct();
        bench.reread(&[]);
        bench.views.remove(0)
    };
    // `duplicates`: its count's filter is built over its task's rows.
    let mut view = made_again(false, rows(&["count"], None));
    view.send(Event::Made { count: Some(7) });
    view.fail("no memory");
    assert!(view.closed);
    assert_eq!(
        *view.reply(0),
        Reply::Ended(End::Failed("no memory".into()))
    );
    // Every group's rows: the index is its task's.
    let mut view = made_again(true, Rows::default());
    view.send(Event::StopBuild { refused: None });
    assert!(view.closed);
}

/// The build blamed was a step's, not that of the rows on screen: the step
/// fails, and they are built again.
#[test]
fn a_steps_build_blamed_while_rows_are_built_again_never_rests_them() {
    let mut bench = rebuilding();
    let view = &mut bench.views[0];
    let other = view.step(rows(&["B"], None));
    view.send(Event::Lost {
        blamed: Some(STOPPED.into()),
    });
    assert_eq!(
        *view.reply(other),
        Reply::Ended(End::Failed(STOPPED.into()))
    );
    view.send(Event::Restored);
    assert_eq!(view.machine.rest(), None);
    assert_eq!(view.building(), Some(vec![filter("A")]));
}

/// The copy blamed is of the rows on screen, and a step that went away and
/// came back to them asked it too: the step fails with it.
#[test]
fn a_blamed_copy_of_rows_built_again_fails_the_step_that_came_back_to_them() {
    let mut bench = Bench::new(vec![filtered_and_sorted()]);
    bench.restarted();
    let view = &mut bench.views[0];
    let other = view.step(rows(&["B"], Some("s")));
    let again = view.step(rows(&["A"], Some("s")));
    view.index_in(10);
    assert_eq!(view.machine.stage(), Stage::RowsCopy);
    view.send(Event::Lost {
        blamed: Some(STOPPED.into()),
    });
    assert_eq!(
        *view.reply(again),
        Reply::Ended(End::Failed(STOPPED.into()))
    );
    assert_eq!(view.current, Some(other));

    // The other's filter fails too: the rows rest, and "Try again" builds
    // them, their copy refused before or not.
    view.send(Event::Restored);
    view.fail("no memory");
    assert_eq!(view.machine.rest(), Some(&Rest::Failed(STOPPED.into())));
    view.send(Event::TryAgain);
    view.index_in(10);
    view.copy_in();
    assert_eq!(view.table, rows(&["A"], Some("s")));
}

// The views' database ended by a checkpoint, the engine up.

/// What the end of the database is answered with, `ran_out`'s table the one
/// being stored.
fn emptied(ran_out: Option<u32>) -> [recovery::Effect; 2] {
    [
        recovery::Effect::Empty { ran_out },
        recovery::Effect::PutBack,
    ]
}

#[test]
fn a_filters_index_that_ran_out_rests_and_the_other_views_come_back() {
    let mut sorted = filtered_and_sorted();
    sorted.send(Event::Parked);
    let mut grouping = grouping();
    grouping.send(Event::Parked);
    let mut bench = Bench::new(vec![filtered(), sorted, grouping, World::file()]);
    assert_eq!(bench.ended(Some(0)), emptied(Some(0)));
    assert!(bench.recovery.down());
    for view in &bench.views {
        // No step is taken, nothing builds, and nothing of it is named.
        assert!(view.machine.down() && !view.drawn);
        assert!(view.running.is_empty() && view.tables.is_empty());
    }
    assert_eq!(
        bench.send(recovery::Event::PutBack),
        [
            recovery::Effect::Restore,
            recovery::Effect::Emptied { ran_out: Some(0) }
        ]
    );
    assert_eq!(*bench.recovery.state(), State::Running);
    assert!(bench.recovery.keeps());

    // Its step had landed: the reply stands, and its rows rest.
    let view = &mut bench.views[0];
    assert!(view.counted(1, Some(10)));
    assert_eq!(view.machine.rest(), Some(&Rest::RanOut(RAN_OUT.into())));
    assert_eq!(view.controller, rows(&["A"], None));
    assert!(!view.drawn && view.running.is_empty());
    // Shown again, or ended again under another's table: never unasked.
    view.send(Event::Parked);
    view.send(Event::Shown);
    assert_eq!(bench.views[0].started.len(), 1);
    // The file's own rows need no table; the others wait to be shown.
    assert!(bench.views[3].drawn);
    bench.views[1].send(Event::Shown);
    assert_eq!(bench.views[1].building(), Some(vec![filter("A")]));
    bench.views[2].send(Event::Shown);
    assert!(bench.views[2].machine.making() && bench.views[2].machine.waits());
    bench.views[2].send(Event::Made { count: Some(7) });

    bench.ended(None);
    bench.send(recovery::Event::PutBack);
    let view = &mut bench.views[0];
    assert_eq!(view.machine.rest(), Some(&Rest::RanOut(RAN_OUT.into())));
    assert_eq!(view.started.len(), 1);
    view.send(Event::TryAgain);
    view.index_in(10);
    assert!(view.drawn && view.machine.rest().is_none());
    assert_eq!(view.table, rows(&["A"], None));
}

#[test]
fn an_index_that_ran_out_as_it_waited_for_its_sort_rests_with_both() {
    // Counted as its index came in, before its checkpoint.
    let mut view = World::view(false, false, rows(&["A"], Some("s")));
    view.index_in(10);
    let step = view.step(rows(&["A", "B"], Some("s")));
    view.index_in(4);
    assert!(view.says(step, Said::Rows(Some(4))) || view.says(step, Said::Counting));
    let mut bench = Bench::new(vec![view]);
    bench.ended(Some(0));
    bench.send(recovery::Event::PutBack);
    let view = &mut bench.views[0];
    assert!(!view.closed && view.counted(step, Some(4)));
    assert_eq!(view.machine.rest(), Some(&Rest::RanOut(RAN_OUT.into())));
    assert_eq!(*view.machine.shown(), rows(&["A", "B"], Some("s")));
    assert_eq!(view.machine.pending().count(), 0);
    assert!(view.running.is_empty());
    view.send(Event::TryAgain);
    view.index_in(4);
    view.copy_in();
    assert_eq!(view.table, rows(&["A", "B"], Some("s")));
    assert!(view.drawn && view.machine.rest().is_none());
}

#[test]
fn a_view_opened_on_an_index_that_ran_out_stays_open() {
    let mut view = World::view(false, false, rows(&["A"], Some("s")));
    view.index_in(10);
    let mut bench = Bench::new(vec![view]);
    bench.ended(Some(0));
    bench.send(recovery::Event::PutBack);
    let view = &bench.views[0];
    assert!(!view.closed && view.counted(0, Some(10)));
    assert_eq!(view.machine.rest(), Some(&Rest::RanOut(RAN_OUT.into())));
    assert!(!view.drawn && !view.machine.rows_to_come());
}

#[test]
fn rows_asked_since_the_table_that_ran_out_are_built() {
    // The filter landed, and another was asked while its table was stored.
    let mut view = filtered();
    let more = view.step(rows(&["A", "B"], None));
    let mut bench = Bench::new(vec![view]);
    bench.ended(Some(0));
    bench.send(recovery::Event::PutBack);
    let view = &mut bench.views[0];
    assert_eq!(view.machine.rest(), None);
    assert_eq!(view.building(), Some(vec![filter("A"), filter("B")]));
    // They can't be had: the ones that ran out aren't asked again.
    view.fail(FULL);
    assert_eq!(*view.reply(more), Reply::Ended(End::Failed(FULL.into())));
    assert!(view.running.is_empty());
    assert!(view.machine.rest().is_some());
}

#[test]
fn a_tasks_own_table_that_ran_out_rests_and_try_again_makes_it() {
    for made in [false, true] {
        let mut view = World::view(false, true, Rows::default());
        if made {
            view.send(Event::Made { count: Some(7) });
            view.send(Event::Lost { blamed: None });
            view.send(Event::Restored);
        }
        let step = view.step(Rows::default());
        let mut bench = Bench::new(vec![view]);
        bench.ended(Some(0));
        bench.send(recovery::Event::PutBack);
        let view = &mut bench.views[0];
        assert!(!view.machine.is_unmade() && view.machine.making());
        assert_eq!(view.machine.rest(), Some(&Rest::Unmade(RAN_OUT.into())));
        // Nothing waits, so nothing makes it again by itself.
        assert!(!view.machine.waits() && !view.machine.counting());
        assert!(!view.says(step, Said::Counting));
        view.send(Event::TryAgain);
        assert!(view.machine.rest().is_none() && view.machine.waits());
        view.send(Event::Made { count: Some(7) });
        assert!(view.counted(step, Some(7)));
        assert_eq!(view.machine.stage(), Stage::AtRest);
        assert_eq!(view.machine.rest(), None);
    }
}

#[test]
fn a_tasks_table_with_nowhere_to_be_kept_rests_until_duckdb_starts_again() {
    const NOWHERE: &str = "nowhere to keep it";
    let refused = || Event::Unstored {
        why: NOWHERE.into(),
    };
    let mut view = World::view(false, true, Rows::default());
    view.send(Event::Made { count: Some(7) });
    let step = view.step(Rows::default());
    let mut bench = Bench::new(vec![view]);
    bench.ended(None);
    bench.send(recovery::Event::NotPutBack);
    let view = &mut bench.views[0];
    assert!(view.machine.waits());
    view.send(refused());
    // It rests, never failed, and nothing asks it again by itself.
    assert!(!view.machine.is_unmade() && view.machine.making());
    assert_eq!(view.machine.rest(), Some(&Rest::Unmade(NOWHERE.into())));
    assert!(!view.machine.waits());
    // Asked again with nowhere still, it rests again.
    view.send(Event::TryAgain);
    assert!(view.machine.rest().is_none() && view.machine.waits());
    view.send(refused());
    // Restart DuckDB makes it, with no press on the view.
    bench.stop(None);
    bench.back();
    let view = &mut bench.views[0];
    assert!(view.machine.rest().is_none() && view.machine.waits());
    view.send(Event::Made { count: Some(7) });
    assert!(view.counted(step, Some(7)));
    assert_eq!(view.machine.stage(), Stage::AtRest);
    // One with no task to refuse isn't told anything by it.
    view.send(refused());
    assert_eq!(view.machine.rest(), None);
}

#[test]
fn only_the_rows_drawn_say_whether_a_view_reads_a_stored_table() {
    let mut view = World::file();
    assert!(!view.machine.shows_stored());
    // A filter asked and not landed: the file's rows are still drawn.
    view.step(rows(&["A"], None));
    assert!(!view.machine.shows_stored());
    view.index_in(5);
    assert!(view.machine.shows_stored());
    view.send(Event::Emptied { ran_out: None });
    assert!(view.machine.shows_stored());
    // What a task makes is a table, made or to be made.
    let mut view = World::view(false, true, Rows::default());
    assert!(view.machine.shows_stored());
    view.send(Event::Made { count: Some(7) });
    assert!(view.machine.shows_stored());
}

#[test]
fn a_task_asked_by_another_reader_ends_the_rest_of_each() {
    let mut bench = Bench::new(vec![World::view(false, true, Rows::default())]);
    bench.ended(Some(0));
    bench.send(recovery::Event::PutBack);
    let view = &mut bench.views[0];
    view.send(Event::Made { count: Some(7) });
    assert_eq!(view.machine.rest(), None);
    assert_eq!(view.machine.stage(), Stage::AtRest);
    // And it is gone for good, not only hidden.
    view.send(Event::Emptied { ran_out: None });
    view.send(Event::Restored);
    assert_eq!(view.machine.rest(), None);
}

#[test]
fn the_database_ended_with_no_table_to_name_builds_what_waited() {
    // Met at an admission: the step waiting goes on, its reply unchanged.
    let mut view = World::file();
    let step = view.step(rows(&["A"], None));
    let mut bench = Bench::new(vec![view]);
    assert_eq!(bench.ended(None), emptied(None));
    assert!(bench.views[0].says(step, Said::Counting));
    assert_eq!(
        bench.send(recovery::Event::PutBack),
        [
            recovery::Effect::Restore,
            recovery::Effect::Emptied { ran_out: None }
        ]
    );
    let view = &mut bench.views[0];
    assert_eq!(view.building(), Some(vec![filter("A")]));
    view.index_in(10);
    assert!(view.counted(step, Some(10)));
}

#[test]
fn a_rebuild_that_ends_the_database_rests_that_view_and_closes_nothing() {
    let mut other = filtered();
    other.send(Event::Parked);
    let mut bench = Bench::new(vec![filtered(), other]);
    bench.restarted();
    bench.views[0].index_in(10);
    // In a recovery, then in this one's own rebuild, then once more.
    assert_eq!(bench.ended(Some(0)), emptied(Some(0)));
    assert_eq!(
        bench.send(recovery::Event::PutBack),
        [recovery::Effect::Restore]
    );
    assert!(matches!(bench.recovery.state(), State::Restoring(_)));
    // The recovery's own end is still said.
    assert_eq!(
        bench.send(recovery::Event::Settled),
        [recovery::Effect::Recovered {
            blamed: None,
            by_visitor: false
        }]
    );
    bench.views[1].send(Event::Shown);
    bench.views[1].index_in(10);
    for _ in 0..2 {
        assert_eq!(bench.ended(Some(1)), emptied(Some(1)));
        bench.send(recovery::Event::PutBack);
        assert_eq!(*bench.recovery.state(), State::Running);
        for view in &bench.views {
            assert_eq!(view.machine.rest(), Some(&Rest::RanOut(RAN_OUT.into())));
            assert!(view.running.is_empty() && !view.closed);
        }
        bench.views[1].send(Event::TryAgain);
        bench.views[1].index_in(10);
    }
    assert_eq!(bench.closed(), None);
}

#[test]
fn a_database_that_ends_empty_isnt_put_back_again() {
    let mut bench = Bench::new(vec![filtered()]);
    let bare = recovery::Event::Ended {
        ran_out: None,
        file: File::Open(bench.file.clone()),
        kept: false,
    };
    assert_eq!(bench.send(bare.clone()), [recovery::Effect::Unkept]);
    assert_eq!(*bench.recovery.state(), State::Running);
    assert!(!bench.recovery.keeps());
    // Said once.
    assert!(bench.send(bare).is_empty());
    assert!(bench.ended(None).is_empty());
    // DuckDB started again has one.
    bench.stop(None);
    assert!(bench.recovery.keeps());

    // Met in a recovery, which still ends.
    let mut bench = rebuilding();
    let effects = bench.send(recovery::Event::Ended {
        ran_out: None,
        file: File::Open(opened(400)),
        kept: false,
    });
    assert_eq!(effects, [recovery::Effect::Unkept]);
    assert!(matches!(bench.recovery.state(), State::Restoring(_)));
}

#[test]
fn a_database_that_cant_be_put_back_leaves_the_files_rows_and_offers_restart() {
    let mut bench = Bench::new(vec![World::file(), filtered()]);
    bench.ended(Some(1));
    assert_eq!(
        bench.send(recovery::Event::NotPutBack),
        [recovery::Effect::Restore, recovery::Effect::Unkept]
    );
    assert_eq!(*bench.recovery.state(), State::Running);
    assert!(!bench.recovery.keeps());
    assert!(bench.views[0].drawn);
    assert!(bench.views[1].machine.rest().is_some());
    assert_eq!(
        bench.send(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    bench.stop(None);
    bench.back();
    assert!(bench.recovery.keeps());

    // From a recovery, whose end is still to come.
    let mut bench = rebuilding();
    bench.ended(None);
    assert_eq!(
        bench.send(recovery::Event::NotPutBack),
        [recovery::Effect::Restore, recovery::Effect::Unkept]
    );
    assert!(matches!(bench.recovery.state(), State::Restoring(_)));

    // Answered under another file, or a correction's read.
    for state in [
        State::Running,
        State::Rereading(None),
        State::Closed(Why::Changed),
    ] {
        let mut recovery = Recovery::in_state(state.clone());
        assert!(recovery.handle(recovery::Event::NotPutBack).is_empty());
        assert_eq!(*recovery.state(), state);
        assert!(!recovery.keeps());
        recovery.handle(recovery::Event::Stopped {
            blamed: None,
            file: File::None,
        });
        assert!(recovery.keeps());
    }
}

#[test]
fn a_stop_while_the_database_is_put_back_is_one_from_where_it_was() {
    // From Running: the file comes back, and the rows that ran out rest.
    let mut bench = Bench::new(vec![filtered(), filtered()]);
    bench.ended(Some(0));
    assert_eq!(
        bench.stop(None),
        [
            recovery::Effect::Lose { blamed: None },
            recovery::Effect::Mark { by_visitor: false },
            recovery::Effect::Retry,
        ]
    );
    // An answer of the old engine's.
    assert!(bench.send(recovery::Event::PutBack).is_empty());
    assert!(bench.send(recovery::Event::NotPutBack).is_empty());
    assert!(bench.recovery.keeps());
    bench.back();
    assert!(bench.views[0].machine.rest().is_some());
    assert!(bench.views[0].running.is_empty());
    assert_eq!(bench.views[1].building(), Some(vec![filter("A")]));

    // A file never read whole: closed, as from Running.
    let mut bench = Bench::new(vec![filtered()]);
    bench.ended(Some(0));
    bench.send(recovery::Event::Stopped {
        blamed: None,
        file: File::Reading,
    });
    assert_eq!(bench.closed(), Some(&Why::FirstRead));

    // From a recovery: a second stop, or the visitor's own.
    let mut bench = rebuilding();
    bench.ended(None);
    bench.stop(None);
    assert_eq!(bench.closed(), Some(&Why::Twice));
    let mut bench = rebuilding();
    bench.ended(None);
    assert_eq!(
        bench.send(recovery::Event::Restart),
        [recovery::Effect::StopEngine]
    );
    bench.stop(None);
    assert!(matches!(
        bench.recovery.state(),
        State::Starting(stop) if stop.by_visitor
    ));
}

#[test]
fn another_file_while_the_database_is_put_back() {
    let mut bench = Bench::new(vec![filtered()]);
    bench.ended(None);
    assert!(bench.send(recovery::Event::Replaced).is_empty());
    assert_eq!(*bench.recovery.state(), State::Running);
    assert!(bench.send(recovery::Event::PutBack).is_empty());
}

#[test]
fn a_task_made_views_sort_that_ran_out_rests_and_a_step_since_is_built() {
    // The task's table went with it, and is made again for the step.
    let mut view = World::view(false, true, rows(&[], Some("s")));
    view.send(Event::Made { count: None });
    view.copy_in();
    let mut resting = Bench::new(vec![view]);
    resting.ended(Some(0));
    resting.send(recovery::Event::PutBack);
    let view = &resting.views[0];
    assert!(view.machine.making());
    assert_eq!(view.machine.rest(), Some(&Rest::RanOut(RAN_OUT.into())));

    let mut view = World::view(false, true, rows(&[], Some("s")));
    view.send(Event::Made { count: None });
    view.copy_in();
    let step = view.step(rows(&["A"], None));
    let mut bench = Bench::new(vec![view]);
    bench.ended(Some(0));
    bench.send(recovery::Event::PutBack);
    let view = &mut bench.views[0];
    assert!(view.machine.rest().is_none() && view.machine.making());
    view.send(Event::Made { count: None });
    view.index_in(10);
    assert!(view.counted(step, Some(10)) && view.drawn);
}

#[test]
fn a_stop_that_falls_back_to_rows_that_ran_out_gives_up_the_build() {
    // Seed 20001: a sort asked since, stopped: the rows that ran out are
    // asked again by nothing, and rest.
    let mut view = filtered();
    view.step(rows(&[], Some("s")));
    let mut bench = Bench::new(vec![view]);
    bench.ended(Some(0));
    bench.send(recovery::Event::PutBack);
    let view = &mut bench.views[0];
    assert!(!view.running.is_empty() && view.machine.rest().is_none());
    view.stop_sort();
    assert!(view.running.is_empty());
    assert_eq!(view.controller, rows(&["A"], None));
    assert_eq!(view.machine.rest(), Some(&Rest::RanOut(RAN_OUT.into())));
}
