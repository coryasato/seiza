//! The export's machine, case by case: each of the audit's findings on an
//! export's end, each transition the module's header names, and what its
//! model test found.

use super::*;

const VIEW: ViewId = 0;
const NAME: &str = "gcat-all-rows.csv";

/// Its failure, `why`, as its entry says it.
fn failure(why: String) -> Said {
    Said::Failed {
        name: NAME.into(),
        why,
    }
}
const ROOM: Storage = Storage::Room {
    free: 1_000_000_000,
    kept: 0,
};

fn press(exports: &mut Exports, storage: bool, pickable: bool) -> (ExportId, Vec<Effect>) {
    let (id, effects) = exports.press(Press {
        view: VIEW,
        name: NAME.into(),
        format: Format::Csv,
        storage,
        pickable,
    });
    (id, only(effects))
}

/// The effects alone, whichever export they're for.
fn only(effects: Effects) -> Vec<Effect> {
    effects.into_iter().map(|(_, effect)| effect).collect()
}

fn on(exports: &mut Exports, id: ExportId, event: Event) -> Vec<Effect> {
    only(exports.handle(id, event))
}

fn queued(exports: &mut Exports, id: ExportId, entry: u32) -> Vec<Effect> {
    on(
        exports,
        id,
        Event::Queued {
            entry,
            waiting: false,
        },
    )
}

fn admitted(estimate: Option<u64>, room: Storage) -> Event {
    admitted_to(estimate, room, Count::None)
}

fn admitted_to(estimate: Option<u64>, room: Storage, count: Count) -> Event {
    Event::Admitted(Ok(Admission {
        estimate: estimate.map(Estimate::Bytes),
        room,
        count,
        holds: Room::Fits,
        emptied: Vec::new(),
    }))
}

/// What a sheet's reading emptied is said as the file is saved, each line
/// under the entry's words and never in the notice, and stays once the copy
/// kept for "Save again" goes.
#[test]
fn what_a_reading_emptied_is_said_under_a_saved_files_entry() {
    let mut exports = Exports::new();
    let line = r#""due": 1 cell of the file was read as empty ("TBD")"#;
    let mut sent = Said::Sent {
        name: NAME.into(),
        bytes: 5_003,
        copy: Copy::Kept,
        texts: Texts::None,
        emptied: vec![line.into()],
    };
    assert_eq!(sent.lines(), [line]);
    assert!(!sent.notice().unwrap().contains("TBD"));
    let (mut machine, _) = Machine::new(Press {
        view: VIEW,
        name: NAME.into(),
        format: Format::Csv,
        storage: true,
        pickable: false,
    });
    machine.stage = Stage::Admitting;
    let admission = Admission {
        estimate: Some(Estimate::Bytes(5_000)),
        room: Storage::Room {
            free: 1 << 30,
            kept: 0,
        },
        count: Count::None,
        holds: Room::Fits,
        emptied: vec![line.into()],
    };
    machine.handle(Event::Admitted(Ok(admission)), &mut exports.ids);
    assert_eq!(machine.emptied, [line]);
    // The first ten, then how many more.
    if let Said::Sent { emptied, .. } = &mut sent {
        *emptied = (0..12).map(|n| format!("{n}")).collect();
    }
    let lines = sent.lines();
    assert_eq!((lines.len(), &*lines[10]), (11, "and 2 more columns"));
}

/// What a count found: one column with 45 infinities.
fn found() -> Texts {
    Texts::Counted(vec![super::super::texts::Written {
        column: "apogee_km".into(),
        values: 45,
        words: vec!["Infinity"],
    }])
}

fn sends(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Admit
                | Effect::Measure
                | Effect::Count
                | Effect::Make(_)
                | Effect::Register(_)
                | Effect::Copy(_)
                | Effect::ReadOut(_)
                | Effect::Save(_)
        )
    })
}

fn settled(effects: &[Effect]) -> Vec<Said> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Settle { said, .. } => Some(said.clone()),
            _ => None,
        })
        .collect()
}

/// A download through the storage, queued with entry 7 and at its turn,
/// copying into stored file 1.
fn copying(exports: &mut Exports) -> ExportId {
    let (id, _) = press(exports, true, false);
    queued(exports, id, 7);
    on(exports, id, Event::Turn);
    on(exports, id, admitted(Some(5_000), ROOM));
    on(exports, id, Event::Made(Ok(())));
    on(exports, id, Event::Registered(Ok(())));
    id
}

#[test]
fn a_canceled_dialog_answers_its_command_and_keeps_the_last_notice() {
    let mut exports = Exports::new();
    let (id, first) = press(&mut exports, true, true);
    assert_eq!(first, [Effect::Pick]);
    let canceled = on(&mut exports, id, Event::Picked(Pick::Canceled));
    assert_eq!(canceled, [Effect::Answer(Answer::Said(CANCELED.into()))]);
    assert!(exports.get(id).is_none());
}

#[test]
fn the_last_notice_goes_once_it_is_queued() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, true);
    assert_eq!(
        on(
            &mut exports,
            id,
            Event::Picked(Pick::File("mine.csv".into()))
        ),
        [Effect::Queue]
    );
    let effects = queued(&mut exports, id, 7);
    assert_eq!(
        effects,
        [
            Effect::Settle {
                entry: 7,
                said: Said::Waiting { name: NAME.into() }
            },
            Effect::ClearNotice,
            Effect::Answer(Answer::Queued),
        ]
    );
}

#[test]
fn a_view_closed_while_its_dialog_is_open_answers_its_command() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, true);
    assert!(only(exports.view_closed(VIEW)).is_empty());
    on(&mut exports, id, Event::Picked(Pick::Download));
    let effects = on(&mut exports, id, Event::Unqueued(Gone::ViewClosed));
    assert_eq!(
        effects,
        [Effect::Answer(Answer::Said(
            "Nothing was saved: its view was closed.".into()
        ))]
    );
}

#[test]
fn a_sort_held_waits_for_its_hold_to_end_not_a_timer() {
    let mut exports = Exports::new();
    let (id, first) = press(&mut exports, true, false);
    assert_eq!(first, [Effect::Queue]);
    assert!(on(&mut exports, id, Event::SortHeld).is_empty());
    assert!(only(exports.sort_settled(VIEW + 1)).is_empty());
    assert_eq!(only(exports.sort_settled(VIEW)), [Effect::Queue]);
}

#[test]
fn a_view_closed_during_its_sort_hold_drops_it_unlogged() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    on(&mut exports, id, Event::SortHeld);
    let effects = only(exports.view_closed(VIEW));
    assert_eq!(
        effects,
        [Effect::Answer(Answer::Said(
            "Nothing was saved: its view was closed.".into()
        ))]
    );
    assert!(exports.get(id).is_none());
}

#[test]
fn a_download_through_the_storage_from_its_turn_to_its_end() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    let turn = on(&mut exports, id, Event::Turn);
    assert_eq!(
        turn,
        [
            Effect::News(format!("Writing {NAME}.")),
            Effect::Settle {
                entry: 7,
                said: Said::Writing {
                    name: NAME.into(),
                    done: Some(0),
                    estimate: None
                }
            },
            Effect::Admit,
            Effect::Writing(true),
        ]
    );
    let admitted = on(&mut exports, id, admitted(Some(5_000), ROOM));
    assert_eq!(admitted.last(), Some(&Effect::Make(Stored(1))));
    assert_eq!(
        on(&mut exports, id, Event::Made(Ok(()))),
        [Effect::Register(Stored(1))]
    );
    assert_eq!(
        on(&mut exports, id, Event::Registered(Ok(()))),
        [
            Effect::Copy(Name::Stored(Stored(1))),
            Effect::Watch(Stored(1))
        ]
    );
    assert_eq!(
        settled(&on(&mut exports, id, Event::Wrote(2_000))),
        [Said::Writing {
            name: NAME.into(),
            done: Some(2_000),
            estimate: Some(Estimate::Bytes(5_000))
        }]
    );
    assert_eq!(
        on(&mut exports, id, Event::Copied(Ok(()))),
        [Effect::Release(Name::Stored(Stored(1)))]
    );
    assert_eq!(
        on(&mut exports, id, Event::Released(Ok(()))),
        [Effect::Save(Save::Download(Stored(1)))]
    );
    let sent = Said::Sent {
        name: NAME.into(),
        bytes: 5_003,
        copy: Copy::Kept,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    let saved = on(&mut exports, id, Event::Saved(Ok(5_003)));
    assert_eq!(
        saved,
        [
            Effect::Keep {
                stored: Stored(1),
                entry: 7
            },
            Effect::Settle {
                entry: 7,
                said: sent.clone()
            },
            Effect::News(sent.words()),
            Effect::Notice {
                text: sent.words(),
                error: false
            },
            Effect::EndTurn,
            Effect::ReadRoom,
            Effect::Writing(false),
        ]
    );
    assert_eq!(
        sent.words(),
        r#"Sent "gcat-all-rows.csv" to your downloads · 5 kB"#
    );
    assert_eq!(exports.kept().map(|kept| kept.stored), Some(Stored(1)));
}

#[test]
fn a_save_to_the_file_picked_has_no_stop_and_removes_its_stored_copy() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, true);
    on(
        &mut exports,
        id,
        Event::Picked(Pick::File("mine.csv".into())),
    );
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    on(&mut exports, id, Event::Made(Ok(())));
    on(&mut exports, id, Event::Registered(Ok(())));
    on(&mut exports, id, Event::Wrote(5_000));
    on(&mut exports, id, Event::Copied(Ok(())));
    let saving = on(&mut exports, id, Event::Released(Ok(())));
    assert_eq!(
        saving,
        [
            Effect::Settle {
                entry: 7,
                said: Said::Saving {
                    name: NAME.into(),
                    bytes: Some(5_000)
                }
            },
            Effect::Save(Save::Picked(Stored(1))),
        ]
    );
    // No Stop, no question before a close.
    assert!(!exports.asks(None));
    assert!(exports.writing_views().is_empty());
    assert!(only(exports.stop(None)).is_empty());
    assert!(only(exports.view_closed(VIEW)).is_empty());
    let saved = on(&mut exports, id, Event::Saved(Ok(5_003)));
    assert_eq!(saved.first(), Some(&Effect::Remove(Stored(1))));
    assert_eq!(
        settled(&saved),
        [Said::Saved {
            name: NAME.into(),
            to: Saved::Picked("mine.csv".into()),
            bytes: 5_003,
            copy: Copy::None,
            texts: Texts::None,
            emptied: Vec::new(),
        }]
    );
}

#[test]
fn a_save_that_fails_removes_its_stored_copy_and_says_so() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    on(&mut exports, id, Event::Copied(Ok(())));
    on(&mut exports, id, Event::Released(Ok(())));
    let failed = on(
        &mut exports,
        id,
        Event::Saved(Err("the disk is full".into())),
    );
    assert_eq!(failed.first(), Some(&Effect::Remove(Stored(1))));
    assert_eq!(settled(&failed), [failure("the disk is full".into())]);
    assert!(failed.contains(&Effect::EndTurn));
}

#[test]
fn a_save_to_the_file_picked_says_the_last_size_read_or_none() {
    let mut exports = Exports::new();
    // A copy too quick for the watch: the size read as it answered.
    let (id, _) = press(&mut exports, true, true);
    on(
        &mut exports,
        id,
        Event::Picked(Pick::File("mine.csv".into())),
    );
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    on(&mut exports, id, Event::Made(Ok(())));
    on(&mut exports, id, Event::Registered(Ok(())));
    on(&mut exports, id, Event::Copied(Ok(())));
    on(&mut exports, id, Event::Wrote(4_900));
    let saving = on(&mut exports, id, Event::Released(Ok(())));
    assert_eq!(
        settled(&saving),
        [Said::Saving {
            name: NAME.into(),
            bytes: Some(4_900)
        }]
    );
    // No read landed: no size said, never "0 B".
    let (id, _) = press(&mut exports, true, true);
    on(
        &mut exports,
        id,
        Event::Picked(Pick::File("mine.csv".into())),
    );
    queued(&mut exports, id, 8);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    on(&mut exports, id, Event::Made(Ok(())));
    on(&mut exports, id, Event::Registered(Ok(())));
    on(&mut exports, id, Event::Copied(Ok(())));
    let saving = on(&mut exports, id, Event::Released(Ok(())));
    assert_eq!(
        settled(&saving)[0].words(),
        r#"Saving "gcat-all-rows.csv" · copying it to the file you picked"#
    );
}

#[test]
fn a_save_that_throws_fails_and_ends_its_turn() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), Storage::None));
    on(&mut exports, id, Event::Copied(Ok(())));
    on(&mut exports, id, Event::ReadOut(Ok(())));
    on(&mut exports, id, Event::Released(Ok(())));
    let failed = on(&mut exports, id, Event::Threw("no Blob".into()));
    assert_eq!(settled(&failed), [failure("no Blob".into())]);
    assert!(failed.contains(&Effect::EndTurn));
    assert_eq!(failed.last(), Some(&Effect::Writing(false)));
    assert!(exports.get(id).is_none());
}

/// The table its view's rows were in is gone, DuckDB up: waiting it ends at
/// once, copying it's canceled and lets go of what it made, and with every
/// row written it goes on. Another isn't told.
#[test]
fn an_export_whose_views_table_is_gone_fails_with_why() {
    const WHY: &str = "DuckDB ran out of memory storing the sort by mass";
    let lost = |exports: &mut Exports, ids: &[ExportId]| {
        let (names, effects) = exports.rows_lost(ids, WHY);
        (names, only(effects))
    };
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    assert_eq!(
        lost(&mut exports, &[ExportId(id.0 + 1)]),
        (Vec::new(), Vec::new())
    );
    let (names, failed) = lost(&mut exports, &[id]);
    assert_eq!(names, [NAME]);
    assert_eq!(settled(&failed), [failure(WHY.into())]);
    assert!(failed.contains(&Effect::Dequeue));

    let mut exports = Exports::new();
    let id = copying(&mut exports);
    let (names, stopping) = lost(&mut exports, &[id]);
    assert_eq!(
        (names.as_slice(), stopping),
        (&[NAME.to_owned()][..], vec![Effect::Cancel])
    );
    // Told twice, it's one failure.
    assert_eq!(lost(&mut exports, &[id]), (Vec::new(), Vec::new()));
    let released = on(&mut exports, id, Event::Copied(Err(Failure::Canceled)));
    assert!(matches!(released[..], [Effect::Release(_)]));
    let failed = on(&mut exports, id, Event::Released(Ok(())));
    assert_eq!(settled(&failed), [failure(WHY.into())]);
    assert!(failed.contains(&Effect::EndTurn));

    let mut exports = Exports::new();
    let id = copying(&mut exports);
    on(&mut exports, id, Event::Copied(Ok(())));
    assert_eq!(lost(&mut exports, &[id]), (Vec::new(), Vec::new()));
    // Nor would the machine, told itself.
    assert_eq!(on(&mut exports, id, Event::RowsLost(WHY.into())), []);
    assert!(sends(&on(&mut exports, id, Event::Released(Ok(())))));
}

/// A save past DuckDB doesn't hold the queue for the next file: its
/// file's close ends its turn, and the save goes on to its own end; its
/// view's close leaves it holding its turn.
#[test]
fn a_file_closed_under_a_save_ends_its_turn_and_leaves_the_save() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, true);
    on(
        &mut exports,
        id,
        Event::Picked(Pick::File("mine.csv".into())),
    );
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    on(&mut exports, id, Event::Made(Ok(())));
    on(&mut exports, id, Event::Registered(Ok(())));
    on(&mut exports, id, Event::Copied(Ok(())));
    on(&mut exports, id, Event::Released(Ok(())));
    assert!(only(exports.view_closed(VIEW)).is_empty());
    assert_eq!(only(exports.file_closed()), [Effect::EndTurn]);
    assert!(exports.writing());
    let saved = on(&mut exports, id, Event::Saved(Ok(5_003)));
    assert!(matches!(settled(&saved)[..], [Said::Saved { .. }]));
    assert!(!saved.contains(&Effect::EndTurn));
    assert!(
        !saved
            .iter()
            .any(|effect| matches!(effect, Effect::Notice { .. }))
    );
}

#[test]
fn duckdb_stopping_leaves_a_save_past_it_alone() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, true);
    on(
        &mut exports,
        id,
        Event::Picked(Pick::File("mine.csv".into())),
    );
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    on(&mut exports, id, Event::Made(Ok(())));
    on(&mut exports, id, Event::Registered(Ok(())));
    on(&mut exports, id, Event::Copied(Ok(())));
    on(&mut exports, id, Event::Released(Ok(())));
    // Not removed under the copy, not named in the notice.
    assert!(only(exports.engine_down()).is_empty());
    assert!(exports.writing());
    let saved = on(&mut exports, id, Event::Saved(Ok(5_003)));
    assert!(matches!(settled(&saved)[..], [Said::Saved { .. }]));
    // Its turn ended with every task's.
    assert!(!saved.contains(&Effect::EndTurn));
    assert_eq!(saved.last(), Some(&Effect::Writing(false)));
}

#[test]
fn a_failure_with_duckdb_down_ends_nothing_and_its_stop_ends_it() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    assert!(on(&mut exports, id, Event::Copied(Err(Failure::Down))).is_empty());
    let down = only(exports.engine_down());
    assert!(!down.contains(&Effect::EndTurn));
    assert_eq!(down.first(), Some(&Effect::Remove(Stored(1))));
    assert_eq!(settled(&down), [failure(DUCKDB_STOPPED.into())]);
    assert!(down.contains(&Effect::StoppedNotice(
        "Couldn't write gcat-all-rows.csv: DuckDB stopped. Nothing was saved.".into()
    )));
    // One notice, the stop's: none of its own.
    assert!(
        !down
            .iter()
            .any(|effect| matches!(effect, Effect::Notice { .. }))
    );
}

#[test]
fn duckdb_stopping_names_the_running_export_first() {
    let mut exports = Exports::new();
    let (waiting, _) = press(&mut exports, true, false);
    queued(&mut exports, waiting, 6);
    let running = copying(&mut exports);
    let down = only(exports.engine_down());
    assert!(down.contains(&Effect::StoppedNotice(
        "Couldn't write gcat-all-rows.csv and 1 more: DuckDB stopped. Nothing was saved.".into()
    )));
    assert!(exports.get(waiting).is_none() && exports.get(running).is_none());
}

#[test]
fn a_stop_while_its_stored_file_is_made_removes_the_name_given() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    let stopped = only(exports.stop(None));
    assert_eq!(stopped.first(), Some(&Effect::Remove(Stored(1))));
    assert_eq!(settled(&stopped), [Said::Stopped]);
    assert!(stopped.contains(&Effect::EndTurn));
    // The make landing late changes nothing: the page removes it.
    assert!(on(&mut exports, id, Event::Made(Ok(()))).is_empty());
}

#[test]
fn a_stop_while_it_copies_cancels_awaits_lets_go_and_sends_nothing_more() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    assert_eq!(only(exports.stop(Some(VIEW))), [Effect::Cancel]);
    assert!(exports.writing());
    assert!(!exports.asks(None));
    // Finished before the cancel landed: still nothing is saved.
    let answered = on(&mut exports, id, Event::Copied(Ok(())));
    assert_eq!(answered, [Effect::Release(Name::Stored(Stored(1)))]);
    let released = on(&mut exports, id, Event::Released(Ok(())));
    assert!(!sends(&released));
    assert_eq!(released.first(), Some(&Effect::Remove(Stored(1))));
    assert_eq!(settled(&released), [Said::Stopped]);
    assert!(released.contains(&Effect::EndTurn));
}

#[test]
fn a_stop_while_it_registers_awaits_the_registration_then_lets_go() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    on(&mut exports, id, Event::Made(Ok(())));
    assert!(only(exports.stop(None)).is_empty());
    assert_eq!(
        on(&mut exports, id, Event::Registered(Ok(()))),
        [Effect::Release(Name::Stored(Stored(1)))]
    );
}

#[test]
fn a_throw_stops_it_and_fails_it() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    assert_eq!(
        on(&mut exports, id, Event::Threw("no Blob".into())),
        [Effect::Cancel]
    );
    on(&mut exports, id, Event::Copied(Err(Failure::Canceled)));
    let ended = on(&mut exports, id, Event::Released(Ok(())));
    assert_eq!(settled(&ended), [failure("no Blob".into())]);
    assert!(ended.contains(&Effect::Notice {
        text: r#"Couldn't write "gcat-all-rows.csv": no Blob. Nothing was saved."#.into(),
        error: true
    }));
}

#[test]
fn duckdb_stopping_under_a_stopping_export_ends_it_quietly() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    exports.stop(None);
    let down = only(exports.engine_down());
    assert_eq!(down.first(), Some(&Effect::Remove(Stored(1))));
    assert_eq!(settled(&down), [Said::Stopped]);
    assert!(!down.iter().any(|effect| matches!(
        effect,
        Effect::StoppedNotice(_) | Effect::EndTurn | Effect::Release(_)
    )));
    assert!(exports.get(id).is_none());
}

#[test]
fn a_waiting_export_stopped_ends_with_no_turn_to_end() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    assert!(exports.asks(Some(VIEW)));
    assert!(!exports.writing());
    let stopped = on(&mut exports, id, Event::Stop);
    assert_eq!(settled(&stopped), [Said::Stopped]);
    assert!(!stopped.contains(&Effect::EndTurn));
    assert!(
        !stopped
            .iter()
            .any(|effect| matches!(effect, Effect::Notice { .. }))
    );
}

#[test]
fn in_memory_with_no_size_known_it_measures_first_and_is_refused_past_the_cap() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    let turn = on(&mut exports, id, Event::Turn);
    assert!(turn.contains(&Effect::Settle {
        entry: 7,
        said: Said::Writing {
            name: NAME.into(),
            done: None,
            estimate: None
        }
    }));
    let measuring = on(&mut exports, id, admitted(None, Storage::None));
    assert_eq!(
        measuring,
        [
            Effect::Settle {
                entry: 7,
                said: Said::Measuring {
                    name: NAME.into(),
                    in_memory: true
                }
            },
            Effect::Measure
        ]
    );
    let over = on(
        &mut exports,
        id,
        Event::Measured(Ok(Estimate::Bytes(480_000_000))),
    );
    assert!(!sends(&over));
    assert_eq!(
        settled(&over)[0].words(),
        "Couldn't write \"gcat-all-rows.csv\": a private window keeps no files, and a file built in memory \
         is kept under 100 MB: this one is about 480 MB. Nothing was saved."
    );
    assert!(over.contains(&Effect::EndTurn));
}

#[test]
fn in_memory_it_copies_reads_out_lets_go_then_downloads() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(None, Storage::None));
    let measured = Estimate::Bytes(5_000);
    assert_eq!(
        on(&mut exports, id, Event::Measured(Ok(measured))),
        [Effect::Reserve(measured)]
    );
    let copy = on(&mut exports, id, Event::Reserved(Ok(())));
    assert_eq!(copy.last(), Some(&Effect::Copy(Name::Built(1))));
    assert_eq!(
        on(&mut exports, id, Event::Copied(Ok(()))),
        [Effect::ReadOut(1)]
    );
    assert_eq!(
        on(&mut exports, id, Event::ReadOut(Ok(()))),
        [Effect::Release(Name::Built(1))]
    );
    assert_eq!(
        on(&mut exports, id, Event::Released(Ok(()))),
        [Effect::Save(Save::Bytes)]
    );
    let sent = on(&mut exports, id, Event::Saved(Ok(5_003)));
    assert_eq!(
        settled(&sent),
        [Said::Sent {
            name: NAME.into(),
            bytes: 5_003,
            copy: Copy::None,
            texts: Texts::None,
            emptied: Vec::new(),
        }]
    );
    assert!(exports.kept().is_none());
}

#[test]
fn one_whose_measured_size_needs_more_memory_than_is_free_is_refused_unwritten() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(None, ROOM));
    on(
        &mut exports,
        id,
        Event::Measured(Ok(Estimate::Bytes(5_000))),
    );
    let why = "it needs about 1,555 MiB of DuckDB's memory while it builds, and 200 MiB is free";
    let ended = on(
        &mut exports,
        id,
        Event::Reserved(Err(Failure::Error(why.into()))),
    );
    assert!(!sends(&ended));
    assert!(ended.contains(&Effect::EndTurn));
    assert!(settled(&ended)[0].words().contains(why));
}

#[test]
fn a_stop_while_it_measures_cancels_the_read() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(None, Storage::None));
    assert_eq!(only(exports.stop(None)), [Effect::Cancel]);
    let ended = on(&mut exports, id, Event::Measured(Err(Failure::Canceled)));
    assert_eq!(settled(&ended), [Said::Stopped]);
    assert!(!sends(&ended));
}

/// A download through the storage at its turn, counting before it writes.
fn counting(exports: &mut Exports) -> (ExportId, Vec<Effect>) {
    let (id, _) = press(exports, true, false);
    queued(exports, id, 7);
    on(exports, id, Event::Turn);
    let admitted = on(exports, id, admitted_to(Some(5_000), ROOM, Count::Read));
    (id, admitted)
}

/// It, counted and written to its end: what its entry says.
fn written(exports: &mut Exports, id: ExportId) -> Said {
    on(exports, id, Event::Made(Ok(())));
    on(exports, id, Event::Registered(Ok(())));
    on(exports, id, Event::Copied(Ok(())));
    on(exports, id, Event::Released(Ok(())));
    let saved = on(exports, id, Event::Saved(Ok(5_000)));
    settled(&saved).remove(0)
}

#[test]
fn it_counts_once_judged_before_anything_is_made_and_says_so_at_its_end() {
    let mut exports = Exports::new();
    let (id, admitted) = counting(&mut exports);
    assert_eq!(
        admitted,
        [
            Effect::Settle {
                entry: 7,
                said: Said::Counting { name: NAME.into() }
            },
            Effect::Count,
        ]
    );
    let counted = on(&mut exports, id, Event::Counted(Ok(found())));
    assert_eq!(
        counted,
        [
            Effect::Settle {
                entry: 7,
                said: Said::Writing {
                    name: NAME.into(),
                    done: Some(0),
                    estimate: Some(Estimate::Bytes(5_000))
                }
            },
            Effect::Make(Stored(1)),
        ]
    );
    let sent = written(&mut exports, id);
    assert_eq!(
        sent.lines(),
        [r#""apogee_km": 45 values written as text (Infinity)"#]
    );
    // Its kept copy gone, the lines stay.
    let gone = settled(&only(exports.forget_kept())).remove(0);
    assert_eq!(gone.lines(), sent.lines());
}

#[test]
fn it_counts_after_it_measured_and_never_what_has_no_room() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    let measuring = on(
        &mut exports,
        id,
        admitted_to(None, Storage::None, Count::Read),
    );
    assert_eq!(measuring.last(), Some(&Effect::Measure));
    on(
        &mut exports,
        id,
        Event::Measured(Ok(Estimate::Bytes(5_000))),
    );
    let reserved = on(&mut exports, id, Event::Reserved(Ok(())));
    assert_eq!(reserved.last(), Some(&Effect::Count));
    let counted = on(&mut exports, id, Event::Counted(Ok(found())));
    assert_eq!(counted.last(), Some(&Effect::Copy(Name::Built(1))));

    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    let over = on(
        &mut exports,
        id,
        admitted_to(Some(480_000_000), Storage::None, Count::Read),
    );
    assert!(!sends(&over));
}

#[test]
fn a_count_that_fails_is_said_uncounted_and_the_file_is_written() {
    let mut exports = Exports::new();
    let (id, _) = counting(&mut exports);
    let failed = on(
        &mut exports,
        id,
        Event::Counted(Err(Failure::Error("Out of memory".into()))),
    );
    assert_eq!(failed.last(), Some(&Effect::Make(Stored(1))));
    assert_eq!(
        written(&mut exports, id).lines(),
        ["Any NaN or infinity was written as text. They weren't counted."]
    );
}

#[test]
fn a_count_left_out_is_said_with_no_read() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    let admitted = on(
        &mut exports,
        id,
        admitted_to(Some(5_000), ROOM, Count::LeftOut),
    );
    assert_eq!(admitted.last(), Some(&Effect::Make(Stored(1))));
    assert_eq!(
        written(&mut exports, id).lines(),
        ["Any NaN or infinity was written as text. They weren't counted."]
    );
    assert_eq!(Count::of(false, true), Count::None);
    assert_eq!(Count::of(true, true), Count::LeftOut);
    assert_eq!(Count::of(true, false), Count::Read);
}

#[test]
fn a_stop_while_it_counts_cancels_the_read_and_leaves_no_file() {
    let mut exports = Exports::new();
    let (id, _) = counting(&mut exports);
    assert!(exports.asks(None));
    assert_eq!(only(exports.stop(None)), [Effect::Cancel]);
    // Its answer landed before the cancel did: nothing further is sent.
    let ended = on(&mut exports, id, Event::Counted(Ok(found())));
    assert_eq!(settled(&ended), [Said::Stopped]);
    assert!(!sends(&ended));
}

#[test]
fn duckdb_stopping_while_it_counts_fails_the_export() {
    let mut exports = Exports::new();
    let (id, _) = counting(&mut exports);
    assert!(on(&mut exports, id, Event::Counted(Err(Failure::Down))).is_empty());
    let down = only(exports.engine_down());
    assert_eq!(settled(&down), [failure(DUCKDB_STOPPED.into())]);
    assert!(!sends(&down));
}

#[test]
fn a_measuring_read_that_fails_fails_the_export_in_its_words() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(None, Storage::None));
    let failed = on(
        &mut exports,
        id,
        Event::Measured(Err(Failure::Error("Out of memory".into()))),
    );
    assert_eq!(
        settled(&failed)[0].words(),
        r#"Couldn't measure the size of "gcat-all-rows.csv": Out of memory. Nothing was saved."#
    );
}

#[test]
fn a_file_changed_on_disk_is_said_and_nothing_is_left() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    let changed = Failure::Changed("gcat.parquet".into());
    let released = on(&mut exports, id, Event::Copied(Err(changed.clone())));
    assert_eq!(released, [Effect::Release(Name::Stored(Stored(1)))]);
    let ended = on(&mut exports, id, Event::Released(Ok(())));
    assert_eq!(ended.first(), Some(&Effect::Remove(Stored(1))));
    let words = r#""gcat.parquet" changed since it was opened, so it can't be exported: open it as it is now."#;
    assert_eq!(settled(&ended)[0].words(), words);
    assert!(ended.contains(&Effect::Notice {
        text: words.into(),
        error: true
    }));
    assert!(ended.contains(&Effect::EndTurn));

    // As it measures, before anything is made.
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 8);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(None, ROOM));
    let ended = on(&mut exports, id, Event::Measured(Err(changed)));
    assert_eq!(settled(&ended)[0].words(), words);
    assert!(!sends(&ended));
}

#[test]
fn no_storage_at_its_turn_fails_a_storage_export() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    let failed = on(&mut exports, id, admitted(Some(5_000), Storage::None));
    assert_eq!(settled(&failed), [failure(NO_STORAGE.into())]);
    assert!(!sends(&failed));
}

#[test]
fn a_second_download_replaces_the_kept_copy() {
    let mut exports = Exports::new();
    let first = copying(&mut exports);
    on(&mut exports, first, Event::Copied(Ok(())));
    on(&mut exports, first, Event::Released(Ok(())));
    on(&mut exports, first, Event::Saved(Ok(10)));
    // The next export's make drops it first: the room counted it as free.
    let (next, _) = press(&mut exports, true, false);
    queued(&mut exports, next, 8);
    on(&mut exports, next, Event::Turn);
    let made = on(&mut exports, next, admitted(Some(10), ROOM));
    let gone = Said::Sent {
        name: NAME.into(),
        bytes: 10,
        copy: Copy::Gone,
        texts: Texts::None,
        emptied: Vec::new(),
    };
    let at = made
        .iter()
        .position(|effect| *effect == Effect::Remove(Stored(1)))
        .unwrap();
    assert_eq!(
        made[at..],
        [
            Effect::Remove(Stored(1)),
            Effect::Settle {
                entry: 7,
                said: gone.clone()
            },
            Effect::Unkeep,
            Effect::Make(Stored(2)),
        ]
    );
    assert!(gone.words().ends_with(crate::export::COPY_GONE));
    assert!(exports.kept().is_none());
}

#[test]
fn a_file_closed_drops_the_kept_copy() {
    let mut exports = Exports::new();
    let first = copying(&mut exports);
    on(&mut exports, first, Event::Copied(Ok(())));
    on(&mut exports, first, Event::Released(Ok(())));
    on(&mut exports, first, Event::Saved(Ok(10)));
    let closed = only(exports.file_closed());
    assert_eq!(closed[0], Effect::Remove(Stored(1)));
    assert!(closed.contains(&Effect::Unkeep));
    assert!(exports.kept().is_none());
}

#[test]
fn a_kept_copy_forgotten_is_removed_and_its_entry_says_so() {
    let mut exports = Exports::new();
    assert!(exports.forget_kept().is_empty());
    let first = copying(&mut exports);
    on(&mut exports, first, Event::Copied(Ok(())));
    on(&mut exports, first, Event::Released(Ok(())));
    on(&mut exports, first, Event::Saved(Ok(10)));
    assert_eq!(
        only(exports.forget_kept()),
        [
            Effect::Remove(Stored(1)),
            Effect::Settle {
                entry: 7,
                said: Said::Sent {
                    name: NAME.into(),
                    bytes: 10,
                    copy: Copy::Gone,
                    texts: Texts::None,
                    emptied: Vec::new(),
                },
            },
            Effect::Unkeep,
        ]
    );
    assert!(exports.kept().is_none());
    assert!(exports.forget_kept().is_empty());
}

#[test]
fn a_download_saving_as_its_file_closes_keeps_no_copy_and_says_no_notice() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    on(&mut exports, id, Event::Copied(Ok(())));
    on(&mut exports, id, Event::Released(Ok(())));
    assert_eq!(only(exports.file_closed()), [Effect::EndTurn]);
    let saved = on(&mut exports, id, Event::Saved(Ok(10)));
    assert_eq!(saved.first(), Some(&Effect::Remove(Stored(1))));
    assert!(
        !saved
            .iter()
            .any(|effect| matches!(effect, Effect::Keep { .. } | Effect::Notice { .. }))
    );
    assert!(exports.kept().is_none());
}

#[test]
fn writing_is_on_only_between_a_turn_and_an_end() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    assert!(!exports.writing());
    on(&mut exports, id, Event::Turn);
    assert!(exports.writing());
    let stopped = only(exports.stop(None));
    assert!(exports.writing(), "stopping still writes: {stopped:?}");
    let ended = on(&mut exports, id, admitted(Some(5), ROOM));
    assert_eq!(ended.last(), Some(&Effect::Writing(false)));
}

#[test]
fn an_estimate_lands_only_for_the_key_being_read() {
    let mut estimating = Estimating::default();
    let estimates = Estimates {
        csv: Some(Estimate::Bytes(5)),
        ..Default::default()
    };
    assert!(estimating.ask("a"));
    assert!(!estimating.ask("a"));
    assert!(estimating.reading(&"a") && !estimating.reading(&"b"));
    assert!(estimating.ask("b"));
    assert!(!estimating.landed("a", estimates));
    assert_eq!(estimating.known(&"a"), None);
    assert!(estimating.landed("b", estimates));
    assert_eq!(estimating.known(&"b"), Some(estimates));
    assert!(!estimating.ask("b"));
    // A read that can't start leaves nothing known, the old read dropped.
    assert!(estimating.ask("c"));
    estimating.unread();
    assert!(!estimating.landed("c", estimates));
    assert_eq!(estimating, Estimating::Unknown);
}

#[test]
fn an_estimate_being_read_gives_way_and_one_known_stays() {
    let mut estimating = Estimating::default();
    assert!(!estimating.give_way());
    assert!(estimating.ask("a"));
    assert!(estimating.give_way());
    assert!(!estimating.landed("a", Estimates::default()));
    // Asked again for the same rows, it's read.
    assert!(estimating.ask("a"));
    assert!(estimating.landed("a", Estimates::default()));
    assert!(!estimating.give_way());
    assert_eq!(estimating.known(&"a"), Some(Estimates::default()));
}

/// What the workbench reads of an export as it goes: its name, its entry,
/// whether it holds its turn, whether its bytes are read, and the views
/// Share marks as being written.
#[test]
fn an_export_says_where_it_is() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    let machine = exports.get(id).unwrap();
    assert_eq!((machine.name(), machine.entry()), (NAME, None));
    assert!(!machine.holds_turn() && !machine.copying());
    assert!(exports.writing_views().is_empty());
    queued(&mut exports, id, 7);
    let machine = exports.get(id).unwrap();
    assert_eq!(machine.entry(), Some(7));
    assert!(!machine.holds_turn());
    assert_eq!(exports.writing_views(), [VIEW]);

    let mut exports = Exports::new();
    let id = copying(&mut exports);
    let machine = exports.get(id).unwrap();
    assert!(machine.holds_turn() && machine.copying());
    // Another view's, and a second of one view's, in the views' order.
    let of = |exports: &mut Exports, view: ViewId, entry: u32| {
        let (id, _) = exports.press(Press {
            view,
            name: NAME.into(),
            format: Format::Csv,
            storage: true,
            pickable: false,
        });
        queued(exports, id, entry);
    };
    of(&mut exports, VIEW + 2, 8);
    of(&mut exports, VIEW + 1, 9);
    of(&mut exports, VIEW, 10);
    assert_eq!(exports.writing_views(), [VIEW, VIEW + 1, VIEW + 2]);
    on(&mut exports, id, Event::Copied(Ok(())));
    assert!(!exports.get(id).unwrap().copying());
}

/// A page call that throws before its task is queued answers its command
/// with why, whichever step it threw in, and logs nothing.
#[test]
fn a_throw_before_it_is_queued_answers_its_command_and_logs_nothing() {
    let dropped = [Effect::Answer(Answer::Said(
        r#"Couldn't write "gcat-all-rows.csv": no dialog. Nothing was saved."#.into(),
    ))];
    let threw = || Event::Threw("no dialog".into());
    // The save dialog open.
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, true);
    assert_eq!(on(&mut exports, id, threw()), dropped);
    assert!(exports.get(id).is_none());
    // Its task asked of the queue.
    let (id, _) = press(&mut exports, true, false);
    assert_eq!(on(&mut exports, id, threw()), dropped);
    assert!(exports.get(id).is_none());
    // Its view's sort held.
    let (id, _) = press(&mut exports, true, false);
    on(&mut exports, id, Event::SortHeld);
    assert_eq!(on(&mut exports, id, threw()), dropped);
    assert!(exports.get(id).is_none());
}

/// Stopped, or its file closed, while its view's sort is held, it's
/// dropped there: it isn't queued once the hold ends.
#[test]
fn a_stop_or_another_file_during_its_sort_hold_drops_it() {
    let held = |exports: &mut Exports| {
        let (id, _) = press(exports, true, false);
        on(exports, id, Event::SortHeld);
        id
    };
    let mut exports = Exports::new();
    held(&mut exports);
    assert_eq!(
        only(exports.stop(None)),
        [Effect::Answer(Answer::Said(
            "Stopped. Nothing was saved.".into()
        ))]
    );
    assert!(only(exports.sort_settled(VIEW)).is_empty());
    held(&mut exports);
    assert_eq!(
        only(exports.file_closed()),
        [Effect::Answer(Answer::Said(
            "Nothing was saved: another file was opened.".into()
        ))]
    );
    assert!(only(exports.sort_settled(VIEW)).is_empty());
}

/// A file built in DuckDB's memory has no bytes to count as it goes: its
/// entry says none.
#[test]
fn in_memory_no_bytes_are_said_as_it_copies() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, false, false);
    queued(&mut exports, id, 7);
    on(&mut exports, id, Event::Turn);
    on(&mut exports, id, admitted(Some(5_000), Storage::None));
    assert!(exports.get(id).unwrap().copying());
    assert!(on(&mut exports, id, Event::Wrote(2_000)).is_empty());
}

/// Two files built in DuckDB's memory are never one name.
#[test]
fn in_memory_each_export_writes_a_file_of_its_own() {
    let mut exports = Exports::new();
    for built in 1..=2 {
        let (id, _) = press(&mut exports, false, false);
        queued(&mut exports, id, 7);
        on(&mut exports, id, Event::Turn);
        let copy = on(&mut exports, id, admitted(Some(5_000), Storage::None));
        assert_eq!(copy.last(), Some(&Effect::Copy(Name::Built(built))));
    }
}

/// Of two exports DuckDB's stop fails, the one that held its turn is the
/// one named, though the other was pressed first.
#[test]
fn duckdb_stopping_names_the_one_that_was_running() {
    let mut exports = Exports::new();
    let (waiting, _) = exports.press(Press {
        view: VIEW,
        name: "waiting.csv".into(),
        format: Format::Csv,
        storage: true,
        pickable: false,
    });
    queued(&mut exports, waiting, 6);
    let running = copying(&mut exports);
    let down = exports.engine_down();
    assert_eq!(
        down.last(),
        Some(&(
            running,
            Effect::StoppedNotice(
                "Couldn't write gcat-all-rows.csv and 1 more: DuckDB stopped. Nothing was saved."
                    .into()
            )
        ))
    );
}

/// How it ended: a file picked is saved, and a download handed over,
/// which the page can't follow further. Read of the machine itself, since
/// its holder lets go of one that ended.
#[test]
fn a_file_picked_ends_saved_and_a_download_handed_over_once() {
    let ends = |pick: Pick| {
        let mut ids = Ids::default();
        let (mut machine, _) = Machine::new(Press {
            view: VIEW,
            name: NAME.into(),
            format: Format::Csv,
            storage: true,
            pickable: true,
        });
        for event in [
            Event::Picked(pick),
            Event::Queued {
                entry: 7,
                waiting: false,
            },
            Event::Turn,
            admitted(Some(5_000), ROOM),
            Event::Made(Ok(())),
            Event::Registered(Ok(())),
            Event::Copied(Ok(())),
            Event::Released(Ok(())),
            Event::Saved(Ok(5_000)),
        ] {
            machine.handle(event, &mut ids);
        }
        let ended = machine.stage().clone();
        // Nothing that happens after ends it again.
        assert!(machine.handle(Event::EngineDown, &mut ids).is_empty());
        assert_eq!(*machine.stage(), ended);
        ended
    };
    assert_eq!(
        ends(Pick::File("mine.csv".into())),
        Stage::Ended(End::Saved)
    );
    assert_eq!(ends(Pick::Download), Stage::Ended(End::HandedOver));
}

// Found by the model test.

/// DuckDB's `drop_file` failing because DuckDB went down ends nothing: a
/// stopping export ended its turn before the stop was heard, and the next
/// task started on a stopped engine.
#[test]
fn found_a_release_failing_down_under_a_stop_ends_nothing() {
    let mut exports = Exports::new();
    let id = copying(&mut exports);
    exports.stop(None);
    on(&mut exports, id, Event::Copied(Err(Failure::Canceled)));
    assert!(on(&mut exports, id, Event::Released(Err(Failure::Down))).is_empty());
    let down = only(exports.engine_down());
    assert!(!down.contains(&Effect::EndTurn));
    assert_eq!(settled(&down), [Said::Stopped]);
}

/// An export that ends while it waits (a throw, a Stop, its view or file
/// closed) leaves the queue: its task was left to be given a turn.
#[test]
fn found_an_export_ended_while_it_waits_leaves_the_queue() {
    let mut exports = Exports::new();
    let (id, _) = press(&mut exports, true, false);
    queued(&mut exports, id, 7);
    let failed = on(&mut exports, id, Event::Threw("no lock".into()));
    assert!(failed.contains(&Effect::Dequeue));
    assert!(!failed.contains(&Effect::EndTurn));
}

#[test]
fn a_remote_views_csv_figure_waits_for_rows_in_the_menu_and_reads_them_at_a_turn() {
    // A file from the device reads its first rows either way.
    assert_eq!(Sample::of(false, false, false), Sample::Read);
    // A remote file samples the rows its table holds.
    assert_eq!(Sample::of(true, true, false), Sample::Held);
    assert_eq!(Sample::of(true, true, true), Sample::Held);
    // Holding none, Share's menu reads nothing; an export at its turn
    // reads its first rows under its own ask.
    assert_eq!(Sample::of(true, false, false), Sample::None);
    assert_eq!(Sample::of(true, false, true), Sample::Read);
}

#[test]
fn an_exports_ask_counts_a_read_of_its_first_rows_only_where_it_makes_one() {
    let csv = Estimate::Bytes(8_000_000);
    let known = |csv, parquet| {
        Some(Estimates {
            csv: Some(csv),
            parquet,
            ..Default::default()
        })
    };
    // A remote CSV export with no figure, holding no rows: it reads.
    assert!(reads_first(Format::Csv, true, false, true, None));
    // Its figure known, rows held to sample, or a file from the device:
    // no read of the file's rows counted.
    assert!(!reads_first(
        Format::Csv,
        true,
        false,
        true,
        known(csv, None)
    ));
    assert!(!reads_first(Format::Csv, true, true, true, None));
    assert!(!reads_first(Format::Csv, false, false, true, None));
    // Parquet reads its footer, unasked, where it gives the figure, and
    // takes no sample of its rows then.
    assert!(!reads_first(Format::Parquet, true, false, true, None));
    assert!(!samples(Format::Parquet, true));
    assert!(samples(Format::Parquet, false));
    assert!(samples(Format::Csv, true));
    // A JSONL file's figure is its own lines', whatever the footer gives:
    // the CSV's known isn't its.
    assert!(samples(Format::Jsonl, true));
    assert!(reads_first(
        Format::Jsonl,
        true,
        false,
        true,
        known(csv, Some(csv))
    ));
    assert!(!reads_first(Format::Jsonl, true, true, true, None));
    // Of rows not the file's own, it's judged on the CSV's sample.
    assert!(reads_first(Format::Parquet, true, false, false, None));
    assert!(!reads_first(
        Format::Parquet,
        true,
        false,
        false,
        known(csv, Some(Estimate::Unknown { csv: 8_000_000 }))
    ));
}

const BOOK: &str = "gcat-all-rows.xlsx";

/// An XLSX file's export, queued and at its turn, `storage` or in memory.
fn book(exports: &mut Exports, storage: bool) -> ExportId {
    let (id, _) = exports.press(Press {
        view: VIEW,
        name: BOOK.into(),
        format: Format::Xlsx,
        storage,
        pickable: false,
    });
    queued(exports, id, 7);
    on(exports, id, Event::Turn);
    id
}

#[test]
fn a_workbooks_writer_is_fetched_before_it_is_measured_or_made() {
    let mut exports = Exports::new();
    let id = book(&mut exports, true);
    let effects = on(&mut exports, id, admitted(None, ROOM));
    assert_eq!(
        effects,
        [
            Effect::Settle {
                entry: 7,
                said: Said::Loading { name: BOOK.into() }
            },
            Effect::Load,
        ]
    );
    assert!(exports.get(id).unwrap().stoppable());
    let effects = on(&mut exports, id, Event::Loaded(Ok(())));
    assert_eq!(effects.last(), Some(&Effect::Measure));
    let effects = on(
        &mut exports,
        id,
        Event::Measured(Ok(Estimate::Bytes(5_000))),
    );
    assert_eq!(effects, [Effect::Reserve(Estimate::Bytes(5_000))]);
    let effects = on(&mut exports, id, Event::Reserved(Ok(())));
    assert_eq!(effects.last(), Some(&Effect::Make(Stored(1))));
    // With its size known, straight to the file.
    let mut exports = Exports::new();
    let id = book(&mut exports, true);
    assert_eq!(
        on(&mut exports, id, admitted(Some(5_000), ROOM)).last(),
        Some(&Effect::Load)
    );
    let effects = on(&mut exports, id, Event::Loaded(Ok(())));
    assert_eq!(effects.last(), Some(&Effect::Make(Stored(1))));
}

#[test]
fn a_writer_that_doesnt_come_fails_it_with_nothing_made() {
    let mut exports = Exports::new();
    let id = book(&mut exports, true);
    on(&mut exports, id, admitted(Some(5_000), ROOM));
    let why = super::super::xlsx::UNFETCHED;
    let effects = on(&mut exports, id, Event::Loaded(Err(why.into())));
    let [said] = &settled(&effects)[..] else {
        panic!("{effects:?}");
    };
    assert_eq!(
        said.words(),
        "Couldn't write \"gcat-all-rows.xlsx\": XLSX support couldn't be loaded, and it needs the \
         network the first time it's used. Nothing was saved."
    );
    assert!(effects.contains(&Effect::EndTurn));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Remove(_)))
    );
    assert!(exports.get(id).is_none());
}

#[test]
fn a_stop_while_its_writer_is_fetched_ends_it_at_once() {
    for stop in [Event::Stop, Event::ViewClosed, Event::FileClosed] {
        let mut exports = Exports::new();
        let id = book(&mut exports, true);
        on(&mut exports, id, admitted(Some(5_000), ROOM));
        let effects = on(&mut exports, id, stop);
        assert_eq!(settled(&effects), [Said::Stopped]);
        assert!(!effects.contains(&Effect::Cancel));
        // The fetch lands on nothing.
        assert!(on(&mut exports, id, Event::Loaded(Ok(()))).is_empty());
    }
}

#[test]
fn a_view_over_a_sheet_at_its_turn_is_refused_before_anything_is_fetched() {
    let mut exports = Exports::new();
    let id = book(&mut exports, true);
    let admission = Admission {
        estimate: None,
        room: ROOM,
        holds: Room::OverRows { rows: 4_705_186 },
        count: Count::None,
        emptied: Vec::new(),
    };
    let effects = on(&mut exports, id, Event::Admitted(Ok(admission)));
    assert!(!sends(&effects) && !effects.contains(&Effect::Load));
    assert_eq!(
        settled(&effects)[0].words(),
        "Couldn't write \"gcat-all-rows.xlsx\": 4,705,186 rows, more than the 1,048,575 a sheet \
         holds. Nothing was saved."
    );
}

#[test]
fn what_its_cells_couldnt_hold_is_said_as_it_is_saved() {
    let told = Texts::Cells(vec![super::super::xlsx::Cells {
        column: "tracking_id".into(),
        digits: 1_996,
        ..Default::default()
    }]);
    for storage in [true, false] {
        let mut exports = Exports::new();
        let id = book(&mut exports, storage);
        let room = if storage { ROOM } else { Storage::None };
        on(&mut exports, id, admitted(Some(5_000), room));
        let effects = on(&mut exports, id, Event::Loaded(Ok(())));
        if storage {
            on(&mut exports, id, Event::Made(Ok(())));
            on(&mut exports, id, Event::Registered(Ok(())));
        } else {
            assert_eq!(effects.last(), Some(&Effect::Copy(Name::Built(1))));
        }
        assert!(on(&mut exports, id, Event::Told(told.clone())).is_empty());
        let effects = on(&mut exports, id, Event::Copied(Ok(())));
        if !storage {
            assert_eq!(effects, [Effect::ReadOut(1)]);
            on(&mut exports, id, Event::ReadOut(Ok(())));
        }
        on(&mut exports, id, Event::Released(Ok(())));
        let saved = settled(&on(&mut exports, id, Event::Saved(Ok(5_000))));
        let [Said::Sent { texts, .. }] = &saved[..] else {
            panic!("{saved:?}");
        };
        assert_eq!(*texts, told);
    }
}
