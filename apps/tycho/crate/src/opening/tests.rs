//! The open's cases: each way a file opens, each end, and each event where
//! it has something to do, then where it hasn't.

use super::*;

const UP: Facts = Facts {
    ready: true,
    exporting: false,
    remote_page: true,
    views: 2,
    now: 1_000.0,
};
const DOWN: Facts = Facts { ready: false, ..UP };
const EXPORTING: Facts = Facts {
    exporting: true,
    ..UP
};
const STRICT: Facts = Facts {
    remote_page: false,
    ..UP
};
const FOOTER: Footer = Footer {
    size: 9_000,
    length: 400,
};

fn at(now: f64) -> Facts {
    Facts { now, ..UP }
}

fn url(name: &str) -> Address {
    Address::parse(&format!("https://files.example/{name}")).expect("an address")
}

fn sniffed(open: u64, kind: Kind) -> Event {
    Event::Sniffed {
        open,
        told: Ok(kind),
        corrections: Corrections::default(),
    }
}

fn address(name: &str, through: Through) -> Event {
    Event::Address {
        address: url(name),
        from: Origin::Typed,
        at: 5.0,
        through,
    }
}

fn path(name: &str) -> String {
    crate::engine::path(name)
}

fn gives_up(open: u64, name: Option<&str>) -> Effect {
    Effect::GiveUp {
        open,
        name: name.map(path),
    }
}

fn choose(machine: &mut Machine, name: &str, from: Origin) -> (u64, Out) {
    machine.chosen(name.into(), 100, 0, from, 5.0)
}

/// A file dropped and sniffed as `kind`: its number, and what follows.
fn dropped(machine: &mut Machine, name: &str, kind: Kind, facts: &Facts) -> (u64, Out) {
    let (open, _) = choose(machine, name, Origin::Drop);
    let out = machine.handle(sniffed(open, kind), facts);
    (open, out)
}

/// A machine with `a.parquet` open, its number 1.
fn open() -> Machine {
    let mut machine = Machine::default();
    let (open, _) = dropped(&mut machine, "a.parquet", Kind::Parquet, &UP);
    machine.handle(
        Event::Registered {
            open,
            answer: Ok(None),
        },
        &UP,
    );
    machine.handle(
        Event::Read {
            open,
            answer: Ok(()),
        },
        &UP,
    );
    assert!(matches!(machine.state(), State::Open { .. }));
    machine
}

/// A machine whose address `b.parquet`, number 1, is at DuckDB's read.
fn reading() -> Machine {
    let mut machine = Machine::default();
    machine.handle(address("b.parquet", Through::Typed(0)), &UP);
    machine.handle(
        Event::Registered {
            open: 1,
            answer: Ok(Some(FOOTER)),
        },
        &UP,
    );
    machine.handle(
        Event::FooterAnswered {
            open: 1,
            granted: true,
        },
        &UP,
    );
    assert!(matches!(machine.state(), State::Reading(_)));
    machine
}

/// A machine whose address stalled in DuckDB's read, hold 1.
fn stalled() -> Machine {
    let mut machine = reading();
    machine.handle(Event::Woke { open: 1 }, &at(60_000.0));
    assert!(machine.failed_stalled());
    machine
}

fn failed(machine: &Machine) -> &Unopened {
    match machine.state() {
        State::Failed(unopened) => unopened,
        other => panic!("not failed: {other:?}"),
    }
}

fn what(name: &str, read: ReadAs) -> What {
    What {
        name: name.into(),
        source: Source::Device,
        read,
        from: Origin::Drop,
    }
}

// ---------- A file from the device ----------

#[test]
fn a_dropped_parquet_file_is_sniffed_registered_read_and_shown() {
    let mut machine = Machine::default();
    let (open, out) = choose(&mut machine, "a.parquet", Origin::Drop);
    assert_eq!((open, out), (1, vec![Effect::Sniff { open: 1 }]));
    let file = what("a.parquet", ReadAs::Parquet);
    assert_eq!(
        machine.handle(sniffed(1, Kind::Parquet), &UP),
        vec![
            Effect::ClearNotice,
            Effect::Replace { again: false },
            Effect::Keep {
                open: 1,
                what: file.clone()
            },
            Effect::Started { at: 5.0 },
            Effect::Register {
                open: 1,
                name: path("file-1.parquet"),
                source: Source::Device
            },
        ]
    );
    assert!(machine.in_engine());
    let registered = Event::Registered {
        open: 1,
        answer: Ok(None),
    };
    // A file from the device has no deadline.
    assert_eq!(
        machine.handle(registered, &UP),
        vec![Effect::Read {
            open: 1,
            name: Some(path("file-1.parquet")),
            read: ReadAs::Parquet
        }]
    );
    let read = Event::Read {
        open: 1,
        answer: Ok(()),
    };
    assert_eq!(
        machine.handle(read, &UP),
        vec![Effect::Show(Box::new(File {
            open: 1,
            what: file,
            sql_name: Some(path("file-1.parquet")),
            at: 5.0,
        }))]
    );
    assert!(matches!(machine.state(), State::Open { name } if name == "a.parquet"));
    assert!(machine.job().is_none() && !machine.in_engine());
}

#[test]
fn a_chunked_file_is_read_with_nothing_registered() {
    let corrections = Corrections {
        as_text: vec!["zip".into()],
        ..Corrections::default()
    };
    for (kind, read) in [
        (Kind::Csv, ReadAs::Csv(corrections.clone())),
        (Kind::JsonLines, ReadAs::JsonLines),
    ] {
        let mut machine = Machine::default();
        let (open, _) = choose(&mut machine, "a", Origin::Pick);
        let out = machine.handle(
            Event::Sniffed {
                open,
                told: Ok(kind),
                corrections: corrections.clone(),
            },
            &UP,
        );
        assert_eq!(
            out[3..],
            [
                Effect::Started { at: 5.0 },
                Effect::Read {
                    open,
                    name: None,
                    read: read.clone()
                }
            ]
        );
        let out = machine.handle(
            Event::Read {
                open,
                answer: Ok(()),
            },
            &UP,
        );
        let [Effect::Show(file)] = &out[..] else {
            panic!("{out:?}");
        };
        assert_eq!((&file.what.read, &file.sql_name), (&read, &None));
        assert_eq!(file.what.from, Origin::Pick);
    }
}

#[test]
fn the_first_of_several_says_so() {
    let mut machine = Machine::default();
    let (open, _) = machine.chosen("a.parquet".into(), 9, 2, Origin::Drop, 0.0);
    let out = machine.handle(sniffed(open, Kind::Parquet), &UP);
    assert_eq!(
        out[0],
        Effect::Notice {
            text: "Opened a.parquet, the first of 3 files. Tycho shows one file at a time.".into(),
            error: false
        }
    );
}

#[test]
fn a_file_refused_at_its_sniff_leaves_the_open_one() {
    let mut machine = open();
    for (told, size, says) in [
        (Ok(Kind::Empty), 0, "b.csv is empty."),
        (Err("gone".to_owned()), 9, "Couldn't read b.csv: gone"),
        (Ok(Kind::Csv), u64::MAX, "b.csv is "),
        (Ok(Kind::JsonLines), u64::MAX, "b.csv is "),
        (Ok(Kind::Parquet), u64::MAX, "b.csv is "),
    ] {
        let (open, _) = machine.chosen("b.csv".into(), size, 0, Origin::Drop, 0.0);
        let event = Event::Sniffed {
            open,
            told,
            corrections: Corrections::default(),
        };
        // Refused before an export is asked about: it stops nothing.
        let out = machine.handle(event, &EXPORTING);
        let [given_up, Effect::Notice { text, error: true }] = &out[..] else {
            panic!("{out:?}");
        };
        assert_eq!(*given_up, gives_up(open, None));
        assert!(text.starts_with(says), "{text}");
        assert!(matches!(machine.state(), State::Open { .. }));
        assert!(machine.beside().is_none());
    }
}

#[test]
fn the_limit_is_the_formats_own() {
    // Past what a chunked file may be, and under a Parquet file's limit.
    let size = crate::limits::MAX_COPIED_BYTES + 1;
    for (kind, opens) in [
        (Kind::Parquet, true),
        (Kind::Csv, false),
        (Kind::JsonLines, false),
    ] {
        let read = read_as("a", size, Ok(kind), Corrections::default());
        assert_eq!(read.is_ok(), opens, "{kind:?}");
    }
}

#[test]
fn a_newer_choice_gives_up_the_one_being_sniffed() {
    let mut machine = Machine::default();
    choose(&mut machine, "a.csv", Origin::Drop);
    let (open, out) = choose(&mut machine, "b.csv", Origin::Drop);
    assert_eq!(out, vec![gives_up(1, None), Effect::Sniff { open: 2 }]);
    assert_eq!(open, 2);
    assert_eq!(machine.handle(sniffed(1, Kind::Csv), &UP), vec![]);
    assert!(matches!(machine.beside(), Some(Beside::Sniffing { number, .. }) if number.get() == 2));
}

#[test]
fn a_drop_that_would_stop_an_export_asks_and_a_pick_does_not() {
    let mut machine = open();
    let (open, _) = machine.chosen("b.csv".into(), 9, 3, Origin::Drop, 7.0);
    assert_eq!(
        machine.handle(sniffed(open, Kind::Csv), &EXPORTING),
        vec![Effect::AskExport(Again::File {
            open,
            more: 3,
            at: 7.0
        })]
    );
    assert!(machine.beside().is_none() && matches!(machine.state(), State::Open { .. }));
    // The dialog asked on the page, before it opened.
    let (open, _) = choose(&mut machine, "b.csv", Origin::Pick);
    let out = machine.handle(sniffed(open, Kind::Csv), &EXPORTING);
    assert!(out.contains(&Effect::Replace { again: false }), "{out:?}");
}

#[test]
fn a_file_opening_gives_way_to_the_next_with_an_open_files_place_told() {
    let mut machine = open();
    let (second, _) = dropped(&mut machine, "b.csv", Kind::Csv, &UP);
    assert!(machine.job().is_some_and(Job::over));
    let (_, out) = dropped(&mut machine, "c.csv", Kind::Csv, &UP);
    assert_eq!(out[1], gives_up(second, None));
    // The place it took was the open file's, through the one between.
    assert!(machine.job().is_some_and(Job::over));
    // From the first screen, none was.
    let mut machine = Machine::default();
    dropped(&mut machine, "b.csv", Kind::Csv, &UP);
    dropped(&mut machine, "c.csv", Kind::Csv, &UP);
    assert!(!machine.job().is_some_and(Job::over));
}

// ---------- The first read's failures ----------

#[test]
fn a_file_its_first_read_refuses_is_the_notices() {
    let refused = [
        (Kind::Csv, crate::csv::NOT_UTF8, "a.csv isn't UTF-8 text."),
        (Kind::Csv, "a.csv is cut", "a.csv is cut"),
        (Kind::JsonLines, "a.csv holds lists", "a.csv holds lists"),
    ];
    for (kind, message, says) in refused {
        let mut machine = Machine::default();
        let (open, _) = dropped(&mut machine, "a.csv", kind, &UP);
        let event = Event::Read {
            open,
            answer: Err(Failure::Engine(message.into())),
        };
        let out = machine.handle(event, &UP);
        let [given_up, marked, kept, Effect::Notice { text, error: true }] = &out[..] else {
            panic!("{out:?}");
        };
        assert_eq!(*given_up, gives_up(open, None));
        assert_eq!(*marked, Effect::MarkFailed { at: 5.0 });
        assert_eq!(*kept, Effect::ForgetKept);
        assert!(text.starts_with(says), "{text}");
        assert!(matches!(machine.state(), State::Idle));
    }
}

#[test]
fn any_other_failure_is_the_first_screens() {
    let failures = [
        (Kind::Csv, "Out of memory", "Out of memory"),
        (Kind::JsonLines, "Couldn't open a.csv: it broke", "it broke"),
        // Its own name first is DuckDB's way of saying it, not a refusal.
        (Kind::Parquet, "a.csv: no magic", "a.csv: no magic"),
    ];
    for (kind, message, says) in failures {
        let mut machine = Machine::default();
        let (open, _) = dropped(&mut machine, "a.csv", kind, &UP);
        let answer = Err(Failure::Engine(message.into()));
        let out = if kind == Kind::Parquet {
            machine.handle(
                Event::Registered {
                    open,
                    answer: Err(Failure::Engine(message.into())),
                },
                &UP,
            )
        } else {
            machine.handle(Event::Read { open, answer }, &UP)
        };
        assert_eq!(out.last(), Some(&Effect::ClearNotice));
        assert_eq!(
            *failed(&machine),
            Unopened {
                name: "a.csv".into(),
                why: Why::Words(says.into())
            }
        );
    }
}

// ---------- The sample ----------

#[test]
fn the_sample_downloads_once_and_opens_under_its_name() {
    let mut machine = open();
    assert_eq!(
        machine.handle(Event::Sample { at: 3.0 }, &UP),
        vec![
            Effect::Replace { again: false },
            Effect::ClearNotice,
            Effect::Download { open: 2 },
        ]
    );
    assert_eq!(machine.handle(Event::Sample { at: 4.0 }, &UP), vec![]);
    let job = machine.job().expect("downloading");
    assert!(job.is_sample() && job.over() && job.what().name == THE_SAMPLE);
    assert!(!machine.in_engine());
    let out = machine.handle(
        Event::Downloaded {
            open: 2,
            got: Ok(()),
        },
        &UP,
    );
    assert_eq!(
        out.last(),
        Some(&Effect::Register {
            open: 2,
            name: path("sample-2.parquet"),
            source: Source::Sample
        })
    );
    let job = machine.job().expect("registering");
    assert!(job.over() && job.what().name == crate::dataset::sample::NAME);
    assert_eq!(machine.handle(Event::Sample { at: 4.0 }, &UP), vec![]);
}

#[test]
fn the_sample_pressed_takes_another_files_opening_place() {
    let mut machine = Machine::default();
    let (open, _) = dropped(&mut machine, "a.csv", Kind::Csv, &UP);
    let out = machine.handle(Event::Sample { at: 0.0 }, &UP);
    assert_eq!(out[0], gives_up(open, None));
    assert_eq!(out.last(), Some(&Effect::Download { open: 2 }));
}

#[test]
fn a_file_refused_leaves_the_samples_download_running() {
    let mut machine = Machine::default();
    machine.handle(Event::Sample { at: 0.0 }, &UP);
    dropped(&mut machine, "b.xlsb", Kind::OtherWorkbook, &UP);
    assert!(matches!(machine.state(), State::Downloading(_)));
    let (_, out) = dropped(&mut machine, "b.csv", Kind::Csv, &UP);
    assert!(out.contains(&gives_up(1, None)));
    let late = Event::Downloaded {
        open: 1,
        got: Ok(()),
    };
    assert_eq!(machine.handle(late, &UP), vec![]);
}

#[test]
fn a_file_sniffed_as_the_sample_lands_opens_over_it() {
    let mut machine = Machine::default();
    machine.handle(Event::Sample { at: 0.0 }, &UP);
    let (open, _) = choose(&mut machine, "b.csv", Origin::Drop);
    machine.handle(
        Event::Downloaded {
            open: 1,
            got: Ok(()),
        },
        &UP,
    );
    let out = machine.handle(sniffed(open, Kind::Csv), &UP);
    assert_eq!(out[1], gives_up(1, None));
    assert!(machine.job().is_some_and(|job| job.open() == open));
}

#[test]
fn the_sample_that_does_not_come_says_why() {
    let mut machine = Machine::default();
    machine.handle(Event::Sample { at: 0.0 }, &UP);
    let event = Event::Downloaded {
        open: 1,
        got: Err(Unfetched::Network),
    };
    assert_eq!(machine.handle(event, &UP), vec![gives_up(1, None)]);
    assert_eq!(
        *failed(&machine),
        Unopened {
            name: THE_SAMPLE.into(),
            why: Why::Download(Unfetched::Network)
        }
    );
}

#[test]
fn what_the_first_screen_says_of_a_file_unopened() {
    let said = |why| {
        let unopened = Unopened {
            name: "a.parquet".into(),
            why,
        };
        (unopened.line(), unopened.words())
    };
    let refused = |why| Why::Refused {
        host: "files.example".into(),
        why,
    };
    let whole = |words: &str| (words.to_owned(), words.to_owned());
    let after = |words: &str| {
        (
            format!("Couldn't open a.parquet: {words}"),
            words.to_owned(),
        )
    };
    assert_eq!(
        said(Why::Download(Unfetched::Network)),
        whole(crate::files::SAMPLE_NEEDS_NETWORK)
    );
    assert_eq!(
        said(Why::Download(Unfetched::Answered(500))),
        after("the server answered 500")
    );
    assert_eq!(said(Why::Words("no memory".into())), after("no memory"));
    assert_eq!(
        said(Why::TooLarge("Too large.".into())),
        whole("Too large.")
    );
    let line = |why| {
        let said = remote::refusal(why, "files.example", "a.parquet", false);
        format!("{}. {}", said.title, said.detail)
    };
    let gone = Refused::Host(Refusal::Status(404));
    assert_eq!(
        said(refused(gone)),
        (line(gone), Refusal::Status(404).to_string())
    );
    assert_eq!(
        said(refused(Refused::Stalled)),
        (line(Refused::Stalled), String::new())
    );
}

#[test]
fn the_sample_pressed_gives_up_a_file_being_sniffed() {
    let mut machine = Machine::default();
    choose(&mut machine, "a.csv", Origin::Pick);
    let out = machine.handle(Event::Sample { at: 0.0 }, &UP);
    assert_eq!(out[0], gives_up(1, None));
    assert!(machine.beside().is_none());
}

// ---------- Held for the engine ----------

#[test]
fn a_file_chosen_before_the_engine_is_ready_waits_for_it() {
    let mut machine = open();
    let (open, out) = dropped(&mut machine, "b.csv", Kind::Csv, &DOWN);
    let kept = Effect::Keep {
        open,
        what: what("b.csv", ReadAs::Csv(Corrections::default())),
    };
    assert_eq!(
        out,
        vec![
            Effect::ClearNotice,
            Effect::Replace { again: false },
            kept.clone()
        ]
    );
    assert!(matches!(machine.state(), State::Held(_)) && !machine.in_engine());
    // The engine down again, or up, with it held.
    assert_eq!(machine.handle(Event::EngineDown, &DOWN), vec![]);
    let out = machine.handle(Event::EngineReady, &UP);
    assert_eq!(
        out[..3],
        [
            Effect::Replace { again: false },
            kept,
            Effect::Started { at: 5.0 }
        ]
    );
    assert!(matches!(machine.state(), State::Reading(_)));
    assert!(machine.job().is_some_and(Job::over));
    assert_eq!(machine.handle(Event::EngineReady, &UP), vec![]);
}

#[test]
fn an_address_over_a_file_with_the_engine_down_is_held_with_its_address() {
    let mut machine = open();
    machine.handle(address("b.parquet", Through::Pressed(0)), &DOWN);
    assert!(matches!(machine.state(), State::Held(_)));
    let out = machine.handle(Event::EngineReady, &UP);
    assert_eq!(
        out.last(),
        Some(&Effect::Register {
            open: 2,
            name: path("url-2.parquet"),
            source: Source::Url(url("b.parquet"))
        })
    );
}

// ---------- An address, asked about ----------

#[test]
fn the_strict_page_asks_before_anything_is_asked_of_a_host() {
    let link = Through::Link { asks: false };
    for (file, through, asks, command) in [
        (false, Through::Typed(7), Asks::Allow, 7),
        (true, Through::Typed(7), Asks::Allow, 7),
        (true, link, Asks::AllowLink, 0),
        (false, Through::Link { asks: true }, Asks::AllowLink, 0),
    ] {
        let mut machine = if file { open() } else { Machine::default() };
        assert_eq!(
            machine.handle(address("b.parquet", through), &STRICT),
            vec![]
        );
        let asked = machine.asked().expect("asked");
        assert_eq!((asked.asks, asked.command), (asks, command));
        let over = file.then(|| Replaced {
            name: "a.parquet".into(),
            views: Some(2),
        });
        assert_eq!(asked.over, over);
        // Its press reloads the page: nothing here.
        assert_eq!(machine.handle(Event::AskPressed, &STRICT), vec![]);
        assert!(machine.asked().is_some());
    }
}

#[test]
fn a_links_address_waits_for_a_press_unless_this_tab_opened_it() {
    let mut machine = Machine::default();
    let link = |asks| address("b.parquet", Through::Link { asks });
    assert_eq!(machine.handle(link(true), &UP), vec![]);
    assert_eq!(
        machine.asked().map(|asked| asked.asks),
        Some(Asks::OpenLink)
    );
    let out = machine.handle(Event::AskPressed, &at(9.0));
    assert!(out.contains(&Effect::Started { at: 9.0 }), "{out:?}");
    let mut machine = Machine::default();
    let out = machine.handle(link(false), &UP);
    assert!(out.contains(&Effect::Started { at: 5.0 }));
    assert!(machine.asked().is_none());
}

#[test]
fn an_address_typed_over_a_file_asks_and_its_press_probes_with_the_file_shown() {
    let mut machine = open();
    machine.handle(address("b.parquet", Through::Typed(4)), &UP);
    let asked = machine.asked().expect("asked");
    assert_eq!((asked.asks, asked.command), (Asks::Replace, 4));
    assert_eq!(
        machine.handle(Event::AskPressed, &UP),
        vec![
            Effect::ClearRefusal,
            Effect::Probe {
                open: 2,
                name: path("url-2.parquet"),
                address: url("b.parquet")
            }
        ]
    );
    assert!(machine.asked().is_none());
    assert_eq!(
        machine.beside_line().as_deref(),
        Some("Asking files.example for b.parquet: a.parquet stays open until it answers.")
    );
    // It reads: the file gives way, and nothing is registered twice.
    let out = machine.handle(
        Event::Probed {
            open: 2,
            answer: Ok(FOOTER),
        },
        &UP,
    );
    assert_eq!(out[0], Effect::Replace { again: false });
    assert_eq!(
        out[2..],
        [
            Effect::Started { at: 1_000.0 },
            Effect::AskFooter {
                open: 2,
                address: url("b.parquet"),
                footer: FOOTER
            }
        ]
    );
    assert!(machine.beside_line().is_none());
}

#[test]
fn an_address_typed_over_a_file_still_opening_asks_then_opens_straight() {
    let mut machine = Machine::default();
    dropped(&mut machine, "a.csv", Kind::Csv, &UP);
    machine.handle(address("b.parquet", Through::Typed(4)), &UP);
    let over = machine.asked().and_then(|asked| asked.over.clone());
    assert_eq!(
        over,
        Some(Replaced {
            name: "a.csv".into(),
            views: None
        })
    );
    let out = machine.handle(Event::AskPressed, &UP);
    assert_eq!(out[..2], [Effect::ClearNotice, gives_up(1, None)]);
    assert!(matches!(machine.state(), State::Registering(_)));
}

#[test]
fn an_ask_turned_down_says_what_stays() {
    for (facts, command) in [(&UP, 4), (&STRICT, 6)] {
        let mut machine = open();
        machine.handle(address("b.parquet", Through::Typed(command)), facts);
        assert_eq!(
            machine.handle(Event::AskGone { turned_down: true }, facts),
            vec![
                Effect::AskGone,
                Effect::SayTurnedDown {
                    line: "b.parquet wasn't opened. a.parquet is still open.".into(),
                    command
                }
            ]
        );
        assert_eq!(
            machine.handle(Event::AskGone { turned_down: true }, facts),
            vec![]
        );
    }
    // Over one still opening.
    let mut machine = Machine::default();
    dropped(&mut machine, "a.csv", Kind::Csv, &UP);
    machine.handle(address("b.parquet", Through::Typed(1)), &UP);
    let out = machine.handle(Event::AskGone { turned_down: true }, &UP);
    let Some(Effect::SayTurnedDown { line, .. }) = out.last() else {
        panic!("{out:?}");
    };
    assert_eq!(line, "b.parquet wasn't opened. a.csv is still opening.");
}

#[test]
fn an_ask_let_go_says_nothing_but_to_its_link() {
    // Its text edited; a link's; one with no file to keep.
    let mut machine = open();
    machine.handle(address("b.parquet", Through::Typed(1)), &UP);
    let edited = Event::AskGone { turned_down: false };
    assert_eq!(machine.handle(edited, &UP), vec![Effect::AskGone]);
    machine.handle(address("b.parquet", Through::Link { asks: true }), &UP);
    let down = || Event::AskGone { turned_down: true };
    assert_eq!(machine.handle(down(), &UP), vec![Effect::AskGone]);
    let mut machine = Machine::default();
    machine.handle(address("b.parquet", Through::Typed(1)), &STRICT);
    assert_eq!(machine.handle(down(), &STRICT), vec![Effect::AskGone]);
    // The file it was asked over failed since: nothing stays to be said.
    let mut machine = Machine::default();
    let (open, _) = dropped(&mut machine, "a.csv", Kind::Csv, &UP);
    machine.handle(address("b.parquet", Through::Typed(1)), &UP);
    let answer = Err(Failure::Engine("no".into()));
    machine.handle(Event::Read { open, answer }, &UP);
    assert_eq!(machine.handle(down(), &UP), vec![Effect::AskGone]);
}

#[test]
fn an_open_lets_the_ask_go() {
    let mut machine = open();
    machine.handle(address("b.parquet", Through::Typed(1)), &UP);
    dropped(&mut machine, "c.csv", Kind::Csv, &UP);
    assert!(machine.asked().is_none());
}

// ---------- An address over an export, and over a file ----------

#[test]
fn an_address_waits_for_an_exports_question_and_comes_again_as_it_came() {
    let link = Through::Link { asks: false };
    for (through, again) in [
        (Through::Typed(4), Through::Typed(0)),
        (Through::Pressed(4), Through::Pressed(4)),
        (link, link),
    ] {
        let mut machine = open();
        assert_eq!(
            machine.handle(address("b.parquet", through), &EXPORTING),
            vec![Effect::AskExport(Again::Address {
                address: url("b.parquet"),
                from: Origin::Typed,
                at: 5.0,
                through: again
            })]
        );
        assert!(machine.asked().is_none() && machine.beside().is_none());
    }
}

#[test]
fn an_export_started_while_a_host_is_asked_is_asked_about_first() {
    let mut machine = open();
    machine.handle(address("b.parquet", Through::Pressed(4)), &UP);
    let event = Event::Probed {
        open: 2,
        answer: Ok(FOOTER),
    };
    assert_eq!(
        machine.handle(event, &EXPORTING),
        vec![
            gives_up(2, Some("url-2.parquet")),
            Effect::AskExport(Again::Address {
                address: url("b.parquet"),
                from: Origin::Typed,
                at: 5.0,
                through: Through::Pressed(4)
            })
        ]
    );
    assert!(matches!(machine.state(), State::Open { .. }));
}

#[test]
fn an_address_that_reads_nothing_leaves_the_file_and_says_why() {
    let says = [
        (
            Failure::Told(Refused::Empty),
            "b.parquet is empty. a.parquet is still open.",
        ),
        (
            Failure::TooLarge("Too large.".into()),
            "Too large. a.parquet is still open.",
        ),
        (
            Failure::Engine("broken".into()),
            "Couldn't open b.parquet: broken. a.parquet is still open.",
        ),
    ];
    let host = Refused::Host(Refusal::Status(404));
    let line = remote::refusal(host, "files.example", "b.parquet", false);
    let host = remote::kept_open(&line.title, &line.detail, "a.parquet");
    let says = says
        .into_iter()
        .chain([(Failure::Host(Refusal::Status(404)), host.as_str())]);
    for (failure, says) in says {
        let mut machine = open();
        machine.handle(address("b.parquet", Through::Pressed(4)), &UP);
        let answer = Err(failure);
        // Said with an export written since too: it stops nothing.
        let out = machine.handle(Event::Probed { open: 2, answer }, &EXPORTING);
        let [given_up, Effect::SayKept { line, command: 4 }] = &out[..] else {
            panic!("{out:?}");
        };
        assert_eq!(*given_up, gives_up(2, None));
        assert!(line.starts_with(says), "{line}");
        assert!(matches!(machine.state(), State::Open { .. }));
    }
}

#[test]
fn an_address_refused_is_said_under_the_command_that_typed_it() {
    let mut machine = open();
    machine.handle(address("b.parquet", Through::Typed(4)), &UP);
    machine.handle(Event::AskPressed, &UP);
    let answer = Err(Failure::Told(Refused::Empty));
    let out = machine.handle(Event::Probed { open: 2, answer }, &UP);
    assert!(
        matches!(out.last(), Some(Effect::SayKept { command: 4, .. })),
        "{out:?}"
    );
}

#[test]
fn duckdb_down_under_a_host_being_asked_is_the_recoverys_to_say() {
    let mut machine = open();
    machine.handle(address("b.parquet", Through::Pressed(4)), &UP);
    let event = Event::Probed {
        open: 2,
        answer: Err(Failure::Down),
    };
    assert_eq!(machine.handle(event, &DOWN), vec![gives_up(2, None)]);
    assert!(machine.beside().is_none());
}

#[test]
fn a_host_being_asked_as_duckdb_stops_is_lost_with_it() {
    let lost = || {
        let mut machine = open();
        machine.handle(address("b.parquet", Through::Pressed(4)), &UP);
        assert_eq!(machine.handle(Event::EngineDown, &DOWN), vec![]);
        machine
    };
    // Nothing of an engine that's gone is named, whatever ends it.
    let (_, out) = choose(&mut lost(), "c.csv", Origin::Drop);
    assert_eq!(out[0], gives_up(2, None));
    for event in [Event::Closed, Event::Cancel, Event::Sample { at: 0.0 }] {
        assert_eq!(lost().handle(event, &DOWN)[0], gives_up(2, None));
    }
    // Nor does it open, its registration gone, DuckDB up again or not.
    let mut machine = lost();
    let late = Event::Probed {
        open: 2,
        answer: Ok(FOOTER),
    };
    assert_eq!(machine.handle(late, &UP), vec![gives_up(2, None)]);
    assert!(matches!(machine.state(), State::Open { .. }));
}

#[test]
fn a_host_being_asked_is_given_up_by_a_choice_a_press_and_a_close() {
    let name = Some("url-2.parquet");
    let probing = || {
        let mut machine = open();
        machine.handle(address("b.parquet", Through::Pressed(4)), &UP);
        machine
    };
    let mut machine = probing();
    let (_, out) = choose(&mut machine, "c.csv", Origin::Drop);
    assert_eq!(out[0], gives_up(2, name));
    // Its ×: the file kept.
    let mut machine = probing();
    assert_eq!(machine.handle(Event::Cancel, &UP), vec![gives_up(2, name)]);
    assert!(matches!(machine.state(), State::Open { .. }));
    // The next address.
    let mut machine = probing();
    let out = machine.handle(address("c.parquet", Through::Pressed(5)), &UP);
    assert_eq!(out[0], gives_up(2, name));
    assert!(matches!(machine.beside(), Some(Beside::Probing { job, .. }) if job.open() == 3));
    let late = Event::Probed {
        open: 2,
        answer: Ok(FOOTER),
    };
    assert_eq!(machine.handle(late, &UP), vec![]);
    for event in [Event::Closed, Event::CloseFile, Event::Sample { at: 0.0 }] {
        let mut machine = probing();
        let out = machine.handle(event, &UP);
        assert_eq!(out[0], gives_up(2, name));
        assert!(machine.beside().is_none());
    }
}

// ---------- An address's open ----------

#[test]
fn an_address_keeps_itself_to_the_file_shown() {
    let mut machine = reading();
    let out = machine.handle(
        Event::Read {
            open: 1,
            answer: Ok(()),
        },
        &UP,
    );
    let [Effect::Show(file)] = &out[..] else {
        panic!("{out:?}");
    };
    assert_eq!(file.what.source, Source::Url(url("b.parquet")));
    assert_eq!(file.sql_name, Some(path("url-1.parquet")));
    // The next file has none of it, and its name is the file's to drop.
    let (_, out) = dropped(&mut machine, "c.csv", Kind::Csv, &UP);
    assert!(
        !out.iter()
            .any(|effect| matches!(effect, Effect::GiveUp { .. }))
    );
    assert!(machine.job().is_some_and(|job| job.address().is_none()));
}

#[test]
fn an_addresss_refusals_are_the_first_screens() {
    let refused = |why| Why::Refused {
        host: "files.example".into(),
        why,
    };
    for (failure, why) in [
        (
            Failure::Host(Refusal::Network),
            refused(Refused::Host(Refusal::Network)),
        ),
        (Failure::Told(Refused::Csv), refused(Refused::Csv)),
        (
            Failure::TooLarge("Too large.".into()),
            Why::TooLarge("Too large.".into()),
        ),
        (Failure::Engine("odd".into()), Why::Words("odd".into())),
    ] {
        let mut machine = Machine::default();
        machine.handle(address("b.parquet", Through::Typed(0)), &UP);
        let answer = Err(failure);
        let out = machine.handle(Event::Registered { open: 1, answer }, &UP);
        assert_eq!(
            out,
            vec![
                gives_up(1, None),
                Effect::MarkFailed { at: 5.0 },
                Effect::ForgetKept,
                Effect::ClearNotice
            ]
        );
        assert_eq!(failed(&machine).why, why);
    }
}

#[test]
fn an_open_has_one_deadline_its_clock_stopped_while_the_visitor_is_asked() {
    let mut machine = Machine::default();
    machine.handle(address("b.parquet", Through::Typed(0)), &UP);
    let answered = Event::Registered {
        open: 1,
        answer: Ok(Some(FOOTER)),
    };
    let ask = vec![Effect::AskFooter {
        open: 1,
        address: url("b.parquet"),
        footer: FOOTER,
    }];
    assert_eq!(machine.handle(answered, &at(1_000.0)), ask);
    let footer = |granted| Event::FooterAnswered { open: 1, granted };
    assert_eq!(machine.handle(footer(false), &at(2_000.0)), vec![]);
    assert!(matches!(machine.state(), State::Asking(_)));
    // Ten minutes on the visitor: the clock stood still, a second gone.
    assert_eq!(
        machine.handle(Event::FooterPressed { allow: true }, &at(602_000.0)),
        ask
    );
    let out = machine.handle(footer(true), &at(602_000.0));
    let allowed = f64::from(remote::WAIT_MS) + 400.0 / remote::FOOTER_BYTES_PER_MS;
    let left = allowed - 1_000.0;
    assert_eq!(
        out,
        vec![
            Effect::Read {
                open: 1,
                name: Some(path("url-1.parquet")),
                read: ReadAs::Parquet
            },
            Effect::Wake { open: 1, ms: left }
        ]
    );
    // Woken early, it waits for the rest.
    let woke = || Event::Woke { open: 1 };
    assert_eq!(
        machine.handle(woke(), &at(602_000.0 + left - 5.0)),
        vec![Effect::Wake { open: 1, ms: 5.0 }]
    );
    assert_eq!(
        machine.handle(woke(), &at(602_000.0 + left)),
        vec![
            gives_up(1, None),
            Effect::MarkFailed { at: 5.0 },
            Effect::ForgetKept,
            Effect::ClearNotice,
            Effect::Free {
                hold: 1,
                name: path("url-1.parquet")
            }
        ]
    );
    assert!(machine.failed_stalled());
}

#[test]
fn a_footer_not_allowed_takes_the_open_back() {
    let mut machine = Machine::default();
    machine.handle(address("b.parquet", Through::Typed(0)), &UP);
    let press = || Event::FooterPressed { allow: false };
    assert_eq!(machine.handle(press(), &UP), vec![]);
    let answer = Ok(Some(FOOTER));
    machine.handle(Event::Registered { open: 1, answer }, &UP);
    assert_eq!(
        machine.handle(press(), &UP),
        vec![
            gives_up(1, Some("url-1.parquet")),
            Effect::Replace { again: false },
            Effect::ClearNotice
        ]
    );
    assert!(matches!(machine.state(), State::Idle));
}

#[test]
fn a_stalled_read_refuses_every_open_until_the_worker_lets_go() {
    let mut machine = stalled();
    let refused = |name: &str, why| Unopened {
        name: name.into(),
        why: Why::Refused {
            host: "files.example".into(),
            why,
        },
    };
    let (open, out) = dropped(&mut machine, "c.csv", Kind::Csv, &UP);
    assert_eq!(
        out,
        vec![
            Effect::ClearNotice,
            Effect::Replace { again: false },
            gives_up(open, None),
            Effect::ClearNotice
        ]
    );
    assert_eq!(*failed(&machine), refused("c.csv", Refused::Stalled));
    assert_eq!(machine.handle(Event::Freed { hold: 9 }, &UP), vec![]);
    assert_eq!(machine.handle(Event::Freed { hold: 1 }, &UP), vec![]);
    assert_eq!(*failed(&machine), refused("c.csv", Refused::LetGo));
    assert_eq!(machine.handle(Event::Freed { hold: 1 }, &UP), vec![]);
    dropped(&mut machine, "c.csv", Kind::Csv, &UP);
    assert!(matches!(machine.state(), State::Reading(_)));
}

#[test]
fn a_stalled_read_ends_with_duckdb() {
    let mut machine = stalled();
    // Pressed, the refusal whose way on it was goes.
    assert_eq!(machine.handle(Event::Restarting, &UP), vec![]);
    assert!(matches!(machine.state(), State::Idle));
    machine.handle(Event::EngineDown, &DOWN);
    dropped(&mut machine, "c.csv", Kind::Csv, &DOWN);
    machine.handle(Event::EngineReady, &UP);
    assert!(matches!(machine.state(), State::Reading(_)));
    assert_eq!(machine.handle(Event::Freed { hold: 1 }, &UP), vec![]);
    // Another failure's words stay under a restart, and under a let-go.
    let mut machine = stalled();
    dropped(&mut machine, "c.csv", Kind::Csv, &DOWN);
    machine.handle(Event::Cancel, &UP);
    machine.handle(Event::Sample { at: 0.0 }, &UP);
    let got = Err(Unfetched::Network);
    let open = machine.job().map(Job::open).expect("downloading");
    machine.handle(Event::Downloaded { open, got }, &UP);
    let before = failed(&machine).clone();
    machine.handle(Event::Restarting, &UP);
    machine.handle(Event::Freed { hold: 1 }, &UP);
    assert_eq!(*failed(&machine), before);
}

// ---------- DuckDB's stop, a cancel, a close ----------

#[test]
fn an_open_lost_with_duckdb_waits_for_the_recovery() {
    let stops: [fn(&mut Machine); 2] = [
        |machine| {
            machine.handle(Event::EngineDown, &DOWN);
        },
        |machine| {
            let down = || Err(Failure::Down);
            let registered = Event::Registered {
                open: 1,
                answer: Err(Failure::Down),
            };
            machine.handle(registered, &DOWN);
            let read = Event::Read {
                open: 1,
                answer: down(),
            };
            machine.handle(read, &DOWN);
        },
    ];
    for stop in stops {
        let mut registering = Machine::default();
        registering.handle(address("b.parquet", Through::Typed(0)), &UP);
        for mut machine in [registering, reading()] {
            stop(&mut machine);
            assert!(machine.in_engine());
            let answers = [
                Event::Registered {
                    open: 1,
                    answer: Ok(Some(FOOTER)),
                },
                Event::Read {
                    open: 1,
                    answer: Ok(()),
                },
                Event::Woke { open: 1 },
                Event::EngineReady,
            ];
            for event in answers {
                assert_eq!(machine.handle(event, &at(90_000.0)), vec![]);
            }
            // Nothing of an engine that's gone is named.
            assert_eq!(
                machine.handle(Event::Closed, &DOWN),
                vec![gives_up(1, None)]
            );
            assert!(matches!(machine.state(), State::Idle));
        }
    }
}

#[test]
fn a_footer_pressed_with_duckdb_down_reads_nothing() {
    let mut machine = Machine::default();
    machine.handle(address("b.parquet", Through::Typed(0)), &UP);
    let answer = Ok(Some(FOOTER));
    machine.handle(Event::Registered { open: 1, answer }, &UP);
    let asked = Event::FooterAnswered {
        open: 1,
        granted: false,
    };
    machine.handle(asked, &UP);
    machine.handle(Event::EngineDown, &DOWN);
    let press = |allow| Event::FooterPressed { allow };
    assert_eq!(machine.handle(press(true), &DOWN), vec![]);
    assert!(matches!(machine.state(), State::Asking(_)));
    machine.handle(press(false), &DOWN);
    assert!(matches!(machine.state(), State::Idle));
}

#[test]
fn cancel_takes_back_what_is_opening_alone() {
    let mut machine = reading();
    assert_eq!(
        machine.handle(Event::Cancel, &UP),
        vec![
            gives_up(1, Some("url-1.parquet")),
            Effect::Replace { again: false },
            Effect::ClearNotice
        ]
    );
    assert_eq!(machine.handle(Event::Cancel, &UP), vec![]);
    let mut machine = open();
    assert_eq!(machine.handle(Event::Cancel, &UP), vec![]);
    assert!(matches!(machine.state(), State::Open { .. }));
}

#[test]
fn a_file_closed_leaves_one_being_sniffed_to_open() {
    for event in [Event::CloseFile, Event::Closed] {
        let mut machine = open();
        let (open, _) = choose(&mut machine, "b.csv", Origin::Drop);
        let closes = event == Event::CloseFile;
        let out = machine.handle(event, &UP);
        assert_eq!(out.contains(&Effect::Replace { again: false }), closes);
        assert!(matches!(machine.state(), State::Idle));
        machine.handle(sniffed(open, Kind::Csv), &UP);
        assert!(matches!(machine.state(), State::Reading(_)));
    }
}

// ---------- A kept file opened anew ----------

#[test]
fn a_kept_file_opened_anew_takes_a_number_no_choice_has() {
    let mut machine = open();
    let csv = what("a.csv", ReadAs::Csv(Corrections::default()));
    let (open, out) = machine.anew(csv.clone(), true, 8.0, &UP);
    assert!(open > u64::from(u32::MAX));
    assert_eq!(
        out[..3],
        [
            Effect::ClearNotice,
            Effect::Replace { again: true },
            Effect::Keep { open, what: csv }
        ]
    );
    assert!(machine.number_again() > open);
    assert_eq!(choose(&mut machine, "b.csv", Origin::Drop).0, 2);
}

#[test]
fn an_address_opened_anew_keeps_its_address_and_leaves_the_notice() {
    let mut machine = reading();
    machine.handle(Event::EngineDown, &DOWN);
    let kept = What {
        source: Source::Url(url("b.parquet")),
        ..what("b.parquet", ReadAs::Parquet)
    };
    let (open, out) = machine.anew(kept, false, 8.0, &UP);
    assert_eq!(
        out[..2],
        [gives_up(1, None), Effect::Replace { again: true }]
    );
    assert_eq!(
        out.last(),
        Some(&Effect::Register {
            open,
            name: path(&format!("file-a{open}.parquet")),
            source: Source::Url(url("b.parquet"))
        })
    );
    // Its name is dropped as any address's.
    let out = machine.handle(Event::Cancel, &UP);
    assert_eq!(
        out[0],
        gives_up(open, Some(&format!("file-a{open}.parquet")))
    );
}

// ---------- A workbook ----------

/// A workbook dropped and sniffed: its number, and what follows.
fn workbook(machine: &mut Machine, facts: &Facts) -> (u64, Out) {
    dropped(machine, "b.xlsx", Kind::Workbook, facts)
}

fn listed(open: u64) -> Event {
    Event::Listed {
        open,
        told: Ok(("Orders".into(), Corrections::default())),
    }
}

/// A sheet a link's view is of, or the one its kept views were last in front
/// on, comes with how the visitor reads it: its first read says both.
#[test]
fn a_workbook_opens_read_as_its_listing_says() {
    let corrections = Corrections {
        as_dates: vec!["due".into()],
        header: Some(4),
        ..Corrections::default()
    };
    let mut machine = open();
    let (number, _) = workbook(&mut machine, &UP);
    let event = Event::Listed {
        open: number,
        told: Ok(("March".into(), corrections.clone())),
    };
    let out = machine.handle(event, &UP);
    let read = ReadAs::Sheet("March".into(), corrections);
    assert!(
        matches!(out.last(), Some(Effect::Read { read: reads, .. }) if *reads == read),
        "{out:?}"
    );
    assert!(machine.job().unwrap().what().read == read);
}

/// Nothing open is touched until its sheets are listed; then its first read
/// names the sheet.
#[test]
fn a_workbook_takes_the_files_place_once_its_sheets_are_listed() {
    let mut machine = open();
    let (number, out) = workbook(&mut machine, &UP);
    assert_eq!(out, vec![Effect::List { open: number }]);
    assert!(matches!(machine.state(), State::Open { name } if name == "a.parquet"));
    assert_eq!(machine.listing(), Some("b.xlsx"));
    assert_eq!(
        machine.beside_line().unwrap(),
        "Opening b.xlsx: a.parquet stays open until its sheets are read."
    );
    let out = machine.handle(listed(number), &UP);
    assert_eq!(out[0], Effect::ClearNotice);
    assert!(out.contains(&Effect::Replace { again: false }));
    let read = ReadAs::Sheet("Orders".into(), Corrections::default());
    assert_eq!(
        out.last(),
        Some(&Effect::Read {
            open: number,
            name: None,
            read: read.clone(),
        })
    );
    let job = machine.job().unwrap();
    assert!(job.over() && job.what().read == read);
    assert_eq!(machine.beside_line(), None);
    // Its answer a second time is nobody's.
    assert_eq!(machine.handle(listed(number), &UP), vec![]);
}

#[test]
fn a_workbook_that_cant_be_opened_leaves_the_file_as_it_was() {
    use crate::xlsx::Refused as Why;
    for (why, words) in [
        (
            Why::Password,
            "b.xlsx is protected by a password. Save a copy without the password from your spreadsheet app, then drop that copy here.",
        ),
        (
            Why::Unfetched,
            "Tycho couldn't fetch what reads XLSX files. It is fetched the first time you open a workbook, and nothing answered. Check your connection, then drop the file again.",
        ),
    ] {
        let mut machine = open();
        let (number, _) = workbook(&mut machine, &UP);
        let event = Event::Listed {
            open: number,
            told: Err(why),
        };
        let out = machine.handle(event, &UP);
        let notice = Effect::Notice {
            text: words.into(),
            error: true,
        };
        assert_eq!(out, vec![gives_up(number, None), notice]);
        assert!(matches!(machine.state(), State::Open { .. }));
        assert!(machine.beside().is_none());
    }
}

/// It asks of an export once it's known to open, and of an engine not yet up
/// nothing at all: listed, it's held as any file is.
#[test]
fn a_workbook_asks_of_an_export_and_waits_for_the_engine_once_listed() {
    let exporting = Facts {
        exporting: true,
        ..UP
    };
    let mut machine = open();
    let (number, out) = workbook(&mut machine, &exporting);
    assert_eq!(out, vec![Effect::List { open: number }]);
    let out = machine.handle(listed(number), &exporting);
    assert!(
        matches!(&out[..], [Effect::AskExport(Again::File { open, .. })] if *open == number),
        "{out:?}"
    );

    let down = Facts { ready: false, ..UP };
    let mut machine = Machine::default();
    let (number, _) = workbook(&mut machine, &down);
    assert!(matches!(machine.beside(), Some(Beside::Listing { .. })));
    machine.handle(listed(number), &down);
    assert!(matches!(machine.state(), State::Held(_)));
    let out = machine.handle(Event::EngineReady, &UP);
    assert!(matches!(
        out.last(),
        Some(Effect::Read {
            read: ReadAs::Sheet(..),
            ..
        })
    ));
}

#[test]
fn a_workbook_being_listed_is_given_up_by_a_press_or_a_newer_choice() {
    let mut machine = open();
    let (number, _) = workbook(&mut machine, &UP);
    assert_eq!(
        machine.handle(Event::Cancel, &UP),
        vec![gives_up(number, None)]
    );
    assert!(matches!(machine.state(), State::Open { .. }));
    let (number, _) = workbook(&mut machine, &UP);
    let (_, out) = choose(&mut machine, "c.csv", Origin::Drop);
    assert_eq!(out[0], gives_up(number, None));
    assert_eq!(machine.handle(listed(number), &UP), vec![]);
    // A file closed meanwhile leaves it to open.
    let (number, _) = workbook(&mut machine, &UP);
    machine.handle(Event::CloseFile, &UP);
    assert_eq!(machine.listing(), Some("b.xlsx"));
    assert_eq!(machine.beside_line(), None);
    machine.handle(listed(number), &UP);
    assert!(matches!(machine.state(), State::Reading(_)));
}

/// Too large by itself, it's refused before anything reads it.
#[test]
fn a_workbook_past_its_most_is_never_listed() {
    let mut machine = Machine::default();
    let size = crate::xlsx::MOST_BYTES + 1;
    let (number, _) = machine.chosen("b.xlsx".into(), size, 0, Origin::Pick, 5.0);
    let out = machine.handle(sniffed(number, Kind::Workbook), &UP);
    assert!(
        matches!(&out[1], Effect::Notice { error: true, .. }),
        "{out:?}"
    );
    assert!(machine.beside().is_none());
}

/// A sheet whose first read is refused is said whole; any other failure is
/// after its name.
#[test]
fn a_sheets_first_read_failing_is_said_once() {
    let read = ReadAs::Sheet("Orders".into(), Corrections::default());
    let of = |message: &str| first_chunk(&read, "b.xlsx", message.into());
    let refused = crate::xlsx::Refused::Damaged.words("b.xlsx");
    assert_eq!(of(&refused), Err(refused.clone()));
    let unfetched = crate::xlsx::Refused::Unfetched.words("b.xlsx");
    assert_eq!(of(&unfetched), Err(unfetched.clone()));
    assert_eq!(of("no memory"), Ok("no memory".into()));
}

/// A pick's question is the page's, before its dialog, so one running then
/// isn't asked of twice; an export begun while the sheets were listed is, and
/// goes on until it's answered.
#[test]
fn an_export_begun_while_a_picked_workbook_is_listed_is_asked_of() {
    let exporting = Facts {
        exporting: true,
        ..UP
    };
    let told = |open: u64| Event::Sniffed {
        open,
        told: Ok(Kind::Workbook),
        corrections: Corrections::default(),
    };
    for (then, asked) in [(&UP, true), (&exporting, false)] {
        let mut machine = open();
        let (number, _) = machine.chosen("b.xlsx".into(), 100, 0, Origin::Pick, 0.0);
        machine.handle(told(number), then);
        let out = machine.handle(listed(number), &exporting);
        let asks =
            matches!(&out[..], [Effect::AskExport(Again::File { open, .. })] if *open == number);
        assert_eq!(asks, asked, "{out:?}");
        assert_eq!(out.contains(&Effect::Replace { again: false }), !asked);
    }
}

/// The sheet "March" of the workbook shown, its header in row 5.
fn march() -> What {
    let read = Corrections {
        header: Some(5),
        ..Corrections::default()
    };
    What {
        name: "b.xlsx".into(),
        source: Source::Device,
        read: ReadAs::Sheet("March".into(), read),
        from: Origin::Typed,
    }
}

/// [`march`] listed, to be read as it was asked.
fn marched(open: u64) -> Event {
    let ReadAs::Sheet(sheet, read) = march().read else {
        unreachable!("a sheet");
    };
    Event::Listed {
        open,
        told: Ok((sheet, read)),
    }
}

/// Another sheet of the workbook shown, or the same under another header's
/// row, is a choice beside it: the file shown gives way only once the
/// sheet's start is read.
#[test]
fn a_sheet_of_the_workbook_shown_takes_its_place_once_its_start_is_read() {
    let mut machine = open();
    let (number, out) = machine.sheet(march(), 9.0);
    assert_eq!(out, vec![Effect::List { open: number }]);
    assert!(matches!(machine.state(), State::Open { name } if name == "a.parquet"));
    // It is no other file's: nothing is said over the one shown.
    assert_eq!(machine.beside_line(), None);
    let out = machine.handle(marched(number), &UP);
    assert_eq!(out[0], Effect::ClearNotice);
    assert!(out.contains(&Effect::Replace { again: true }));
    assert!(out.contains(&Effect::Keep {
        open: number,
        what: march(),
    }));
    assert_eq!(
        out.last(),
        Some(&Effect::Read {
            open: number,
            name: None,
            read: march().read,
        })
    );
    assert_eq!(machine.job().unwrap().what(), &march());
    // Shown, it is handed over as asked.
    let out = machine.handle(
        Event::Read {
            open: number,
            answer: Ok(()),
        },
        &UP,
    );
    assert!(
        matches!(&out[..], [Effect::Show(file)] if file.what == march() && file.open == number)
    );
}

/// A header's row that only came along, and holds nothing in this file, is
/// let go as the sheet is listed: it is read as its listing says, then, and
/// not as it was asked. Held behind an export's question, it is asked again
/// whole.
#[test]
fn a_sheet_is_read_as_its_listing_says() {
    let found = ("March".to_owned(), Corrections::default());
    let mut machine = open();
    let (open_number, _) = machine.sheet(march(), 9.0);
    let event = |open| Event::Listed {
        open,
        told: Ok(found.clone()),
    };
    machine.handle(event(open_number), &UP);
    let read = ReadAs::Sheet(found.0.clone(), found.1.clone());
    assert!(machine.job().unwrap().what().read == read);

    let exporting = Facts {
        exporting: true,
        ..UP
    };
    let mut machine = open();
    let (number, _) = machine.sheet(march(), 9.0);
    let out = machine.handle(event(number), &exporting);
    assert!(
        matches!(&out[..], [Effect::AskExport(Again::Sheet { what, .. })] if **what == march()),
        "{out:?}"
    );
}

#[test]
fn a_sheet_that_cant_be_read_leaves_the_one_shown() {
    use crate::xlsx::Refused as Why;
    for why in [Why::NoHeader, Why::Damaged, Why::Gone, Why::Unfetched] {
        let mut machine = open();
        let (number, _) = machine.sheet(march(), 9.0);
        let event = Event::Listed {
            open: number,
            told: Err(why),
        };
        let out = machine.handle(event, &UP);
        let notice = Effect::Notice {
            text: why.words("b.xlsx"),
            error: true,
        };
        assert_eq!(out, vec![gives_up(number, None), notice]);
        assert!(matches!(machine.state(), State::Open { .. }));
        assert!(machine.beside().is_none());
    }
}

/// It stops an export as any open does, so it asks first, whenever the
/// export began, and is held whole to be asked again; a newer choice gives it
/// up, and it gives up a file being sniffed.
#[test]
fn a_sheet_asks_of_an_export_and_is_one_choice_among_the_newest() {
    let exporting = Facts {
        exporting: true,
        ..UP
    };
    let mut machine = open();
    let (number, _) = machine.sheet(march(), 9.0);
    let out = machine.handle(listed(number), &exporting);
    assert_eq!(
        out,
        vec![Effect::AskExport(Again::Sheet {
            open: number,
            what: Box::new(march()),
            at: 9.0,
        })]
    );
    assert!(machine.beside().is_none());
    assert!(matches!(machine.state(), State::Open { .. }));
    // A newer choice.
    let (number, _) = machine.sheet(march(), 9.0);
    let (dropped, out) = choose(&mut machine, "c.csv", Origin::Drop);
    assert_eq!(out[0], gives_up(number, None));
    assert_eq!(machine.handle(listed(number), &UP), vec![]);
    let (_, out) = machine.sheet(march(), 10.0);
    assert_eq!(out[0], gives_up(dropped, None));
    // A press on Cancel.
    let (number, _) = machine.sheet(march(), 11.0);
    assert_eq!(
        machine.handle(Event::Cancel, &UP),
        vec![gives_up(number, None)]
    );
}

/// The workbook closed, or replaced, while a sheet of it is asked: the sheet
/// goes with it, and its answer brings nothing back.
#[test]
fn a_sheet_asked_goes_with_its_workbook() {
    let mut machine = open();
    let (number, _) = machine.sheet(march(), 9.0);
    let out = machine.handle(Event::CloseFile, &UP);
    assert!(out.contains(&gives_up(number, None)), "{out:?}");
    assert!(machine.beside().is_none());
    assert_eq!(machine.handle(listed(number), &UP), vec![]);
    assert!(matches!(machine.state(), State::Idle));
    // The recovery closing it is the same.
    let mut machine = open();
    let (number, _) = machine.sheet(march(), 9.0);
    let out = machine.handle(Event::Closed, &UP);
    assert!(out.contains(&gives_up(number, None)), "{out:?}");
    assert_eq!(machine.handle(listed(number), &UP), vec![]);
    // A workbook dropped and still listed is another file's, and stays.
    let mut machine = open();
    workbook(&mut machine, &UP);
    machine.handle(Event::CloseFile, &UP);
    assert_eq!(machine.listing(), Some("b.xlsx"));
}
