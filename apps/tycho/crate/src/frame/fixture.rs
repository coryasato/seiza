//! The frame's two sides held to each other: every JSON value the crate
//! sends the page, written to a committed TypeScript file that the page's
//! types take under `tsc` (`web/src/frame/fixture.ts`, each value
//! `satisfies` its type: a key missing, added, or spelled otherwise, a
//! null where the page takes none, or an enum's word it doesn't name fails
//! `just tycho lint`). Each value has every option set and every list
//! filled, which [`complete`] checks, so no field crosses unseen; every
//! key is camelCase, one spelling, but a map's (a column's name); and
//! where a field is a Rust enum, each of its variants is written
//! ([`every`]: a variant added and not listed fails to compile). A value
//! the page answers and the crate reads by its keys (the storage's room)
//! is written here too: `satisfies` takes no key the page's type lacks and
//! misses none it has, so a key renamed on either side fails.
//!
//! The file is the test's output, never edited by hand: this test fails
//! while it differs, and `TYCHO_FIXTURE=write cargo test -p tycho --lib
//! frame::fixture` writes it again (then `just tycho lint` reads it).

use std::rc::Rc;

use serde_json::Value;

use super::*;
use crate::nested::tree::{self, Level, Shown, Step, What};
use crate::nested::whole::{LongText, NestedField, NestedValue, NestedValues};

/// Every variant of a unit enum, `$type` with `$variant`s: the match
/// fails to compile when one is added and not listed here.
macro_rules! every {
    ($type:ty: $($variant:path),+ $(,)?) => {{
        let _listed = |value: $type| match value {
            $($variant)|+ => (),
        };
        vec![$($variant),+]
    }};
}

/// A line's value in a nested value's tree, each kind.
fn nested_shown() -> Vec<Shown> {
    let _listed = |shown: Shown| match shown {
        Shown::Null | Shown::Leaf { .. } | Shown::Empty { .. } | Shown::Closed { .. } => (),
    };
    vec![
        Shown::Leaf {
            text: "Classify the ticket".into(),
            quoted: true,
            more: Some("Show all 1,012 characters".into()),
        },
        Shown::Empty {
            counted: "no items",
        },
        Shown::Closed {
            counted: "3 fields".into(),
        },
        Shown::Null,
    ]
}

/// A nested value as its field draws it, each kind.
fn nested_values() -> Vec<NestedValue> {
    let _listed = |value: NestedValue| match value {
        NestedValue::Plain | NestedValue::Tree { .. } | NestedValue::Text { .. } => (),
    };
    vec![
        NestedValue::Text {
            lines: vec![Line {
                text: "Couldn't read this value whole: IO Error.".into(),
                error: true,
            }],
            press: Some(crate::nested::whole::Press {
                label: "Read about 22 MB".into(),
                bytes: Some(22_000_000),
            }),
        },
        NestedValue::Tree {
            level: Level {
                what: What::Object,
                counted: "768 numbers".into(),
                opens: true,
                from: 100,
                lines: nested_shown()
                    .into_iter()
                    .enumerate()
                    .map(|(at, value)| tree::Line {
                        at,
                        key: Some("role".into()),
                        step: Step::Key("role".into(), 0),
                        value,
                    })
                    .collect(),
                more: Some("Show all 768".into()),
                ends: Some(("-0.412".into(), "0.388".into())),
            },
        },
        NestedValue::Plain,
    ]
}

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/frame/fixture.ts");

fn entry(id: u32) -> crate::log::EntryView {
    crate::log::EntryView {
        id,
        command: Some("filter mass_kg >= 1000".into()),
        words: "Filter mass_kg to at least 1,000".into(),
        reply: "29,118 rows".into(),
        reply_kind: "rows",
        values: vec![top_value()],
        origin: crate::log::Origin::Typed,
        at: 1_765_000_000_000.0,
        back: true,
        rereads: true,
        view: 1,
        said: vec![crate::read::Said {
            column: "postal_code".into(),
            text: "postal_code is a column of zeros read as text.".into(),
            button: "Read as numbers",
            action: "numbers",
        }],
        read: vec!["postal_code read as numbers.".into()],
        wrote: vec!["\"apogee_km\": 51 values written as text (Infinity)".into()],
        save_again: Some("Kept for this session."),
    }
}

fn top_value() -> crate::catalog::TopValue {
    crate::catalog::TopValue {
        value: "Payload".into(),
        count: "12,031".into(),
        share: "16.8%".into(),
    }
}

fn asks() -> crate::task::Asks {
    crate::task::Asks {
        ask: 4,
        bytes: 318_000_000,
        line: "Reading every row fetches about 318 MB.".into(),
        button: "Read 318 MB".into(),
    }
}

fn ask_ref() -> crate::task::AskRef {
    crate::task::AskRef {
        ask: 4,
        bytes: 318_000_000,
    }
}

fn column() -> ColumnFacts {
    ColumnFacts {
        index: 2,
        name: "mass kg".into(),
        drawn: "mass kg".into(),
        typed: "\"mass kg\"".into(),
        kind: "number",
        data_type: "DOUBLE".into(),
        pinned: true,
        hidden: false,
        unsortable: Some("tags holds lists: there's no order to sort them by.".into()),
    }
}

fn shown() -> crate::panel::TopShown {
    crate::panel::TopShown {
        value: "Payload".into(),
        shown: "Payload".into(),
        count: 12_031,
        words: "12,031 · 16.8%".into(),
    }
}

fn profile(held: crate::panel::HeldShown) -> crate::panel::PanelProfile {
    crate::panel::PanelProfile {
        column: "mass kg".into(),
        stage: "exact",
        line: "every row".into(),
        error: true,
        reading: true,
        bins: Some(vec![3, 9, 4]),
        sampled: true,
        range: Some(("0".into(), "22,000".into())),
        top: Some(vec![shown()]),
        top_line: Some("the 6 most common of 1,985 values".into()),
        held: Some(held),
        figures: vec![crate::panel::Figure {
            label: "Nulls",
            value: "0.3%".into(),
        }],
        note: Some("Read from a sample.".into()),
        lead: Some(crate::panel::Lead {
            text: "87 values repeat · find duplicates".into(),
            repeats: true,
        }),
        preview_line: "from the profile of the 29,118 rows in view".into(),
        preview_range: Some(("1957".into(), "2026".into())),
        values: Some(vec![shown()]),
        ask: Some(asks()),
        first: Some("First appears at row 48,201; empty before.".into()),
    }
}

fn item(name: &str) -> crate::export::Item {
    crate::export::Item {
        name: name.into(),
        line: "29,118 rows · about 8 MB · A spreadsheet opens it".into(),
        refused: Some("Not enough room on this device.".into()),
        facts: vec!["29,118 rows".into()],
        refusal: Some(crate::export::Refusal {
            line: "Too large for this window".into(),
            title: "Too large to save here".into(),
            body: "A private window keeps at most 1 GB.".into(),
        }),
    }
}

fn editor() -> crate::read::Editor {
    use crate::read::{DateOrder, Delimiter, FirstRow, Numbers, Settings};
    crate::read::Editor {
        title: "Read orders.csv differently".into(),
        settings: Settings {
            delimiter: Some(Delimiter::Semicolon),
            first_row: FirstRow::Names,
            dates: Some(DateOrder::Day),
            numbers: Some(Numbers::DecimalComma),
            as_text: vec!["order_id".into()],
            as_numbers: vec!["postal_code".into()],
        },
        columns: vec![crate::read::EditorColumn {
            name: "order_id".into(),
            text: true,
            kind: "text",
        }],
        dates_hint: "Day first reads 03/10/2026 as 3 October.".into(),
        numbers_hint: "1.234,5 is one thousand and more.".into(),
        text_hint: "For a column read as another type.".into(),
        as_numbers_hint: "For a column of numbers Tycho kept as text.".into(),
        anew_columns: "Chosen again after the read.".into(),
        cost: "Reads the whole file again.".into(),
        anew_delimiter: "A new delimiter reads every column again.".into(),
        anew_first_row: "The first row read as data renames the columns.".into(),
    }
}

/// The frame with every option set and every list filled.
fn frame() -> FrameView {
    let address = crate::remote::Address::parse("https://example.com/data/launches.parquet")
        .expect("an address");
    FrameView {
        engine: EngineView {
            state: "ready",
            text: "DuckDB ready".into(),
            retry: true,
        },
        file: Some(FileView {
            name: "launches.parquet".into(),
            sample: true,
            facts: "Parquet · 71,431 rows · 46 columns · 1.8 MB".into(),
            rows: 71_431,
            load: Some("Read 3 of 9 chunks".into()),
            credit: Some("GCAT, Jonathan McDowell".into()),
            remote: Some(RemoteView {
                host: "example.com".into(),
                shown: "example.com/data/launches.parquet".into(),
                read: 6_200_000,
                size: 412_000_000,
                status: "Read from example.com · 6.2 MB · the file is 412 MB".into(),
                so_far: "6.2 MB so far · the file is 412 MB".into(),
                fragment: "#url=https://example.com/data/launches.parquet".into(),
                learns: "example.com learns your address.".into(),
                footer: Some(1_200_000),
            }),
            notes: vec![Line {
                text: "A column shown as text".into(),
                error: true,
            }],
            read: Some(crate::read::Facts {
                rows: vec![crate::read::Fact {
                    label: "Dates".into(),
                    value: "Day first · by you".into(),
                }],
                foot: "Read 71,431 rows.".into(),
            }),
            editor: Some(editor()),
            sheet: Some(SheetView {
                name: "Orders".into(),
                place: "1 of 4".into(),
                sheets: vec![SheetItem {
                    name: "Returns".into(),
                    note: "3 views".into(),
                    open: true,
                    pressable: true,
                    command: "read sheet \"Returns\"".into(),
                }],
                foot: "One sheet is open at a time.".into(),
            }),
            sheet_editor: Some(std::rc::Rc::new(crate::xlsx::Editor {
                title: "Read the sheet \"Orders\" with".into(),
                header: 4,
                header_label: "Header row, by the sheet's row number".into(),
                heads: vec![crate::xlsx::Head {
                    row: 4,
                    text: "Row 4 holds: order_id, region".into(),
                }],
                listed: 70,
                last: Some(2_000),
                head_empty: "That row holds nothing.".into(),
                head_far: "Read when you press.".into(),
                no_header: "Every row is data.".into(),
                as_text: vec!["zip".into()],
                as_numbers: vec!["amount".into()],
                as_dates: vec!["due".into()],
                columns: vec![crate::xlsx::EditorColumn {
                    name: "due".into(),
                    kind: "text",
                    numbers_hint: "\"due\" holds no numbers.".into(),
                    dates_hint: "1 of the 1,996 cells of \"due\" isn't a date.".into(),
                }],
                text_hint: "Text keeps every value as written.".into(),
                loading_hint: "Known once the sheet is read.".into(),
                anew_columns: "After the new header row is read".into(),
                cost: "Reads the sheet again.".into(),
                anew: "Reads the sheet anew.".into(),
            })),
        }),
        busy: Some("url"),
        coming: Some("launches.parquet".into()),
        ask: Some(AskView::of(&crate::opening::Asked {
            asks: crate::opening::Asks::AllowLink,
            address: address.clone(),
            from: crate::log::Origin::Link,
            command: 0,
            over: None,
        })),
        footer: Some(FooterAskView {
            ask: 2,
            bytes: 1_200_000,
            title: "Read its footer?",
            detail: "Its footer is 1.2 MB.".into(),
            allow: "Read about 1.2 MB".into(),
            not_now: "Not now",
            foot: "example.com learns your address.".into(),
        }),
        opening: Some("Opening launches.parquet from example.com".into()),
        refused: Some(RefusedView {
            title: "Couldn't open it".into(),
            detail: "The host refused.".into(),
            detail_phone: "Refused.".into(),
            restart: true,
        }),
        message: Some(Line {
            text: "Loading".into(),
            error: true,
        }),
        notice: Some(NoticeView {
            id: 3,
            text: "Not enough memory.".into(),
            tone: "error",
            button: Some("What it holds".into()),
            restart: true,
            fetch: true,
            asked: Some(ask_ref()),
            try_now: true,
            trying: true,
            probe: true,
            forget: true,
            held: true,
            link: true,
            read: true,
            quiet: true,
        }),
        panel: true,
        log: crate::log::LogView {
            revision: 1,
            entries: Rc::new(vec![entry(1)]),
            opening: Some(1),
            current: Some(1),
            undo: Some("Undo: Read mag as text. The file is read again.".into()),
        },
        answer: Some(Answer {
            seq: 1,
            ask: 1,
            kind: "answer",
            text: "The most common values".into(),
            steps: vec!["Filter".into()],
            error: true,
            values: vec![top_value()],
            sentence: Some(crate::command::plan::SENTENCE),
            out: true,
            entry: Some(1),
            notice: Some(4),
        }),
        active: Some(ActiveCell { row: 5, column: 2 }),
        rows: Some("4294967297.3".into()),
        row_count: 1_200,
        columns: Rc::from(vec![column()]),
        tools: Tools {
            filters: vec![FilterFacts {
                column: 2,
                op: ">=",
                words: "is at least",
                period: Some("year"),
                values: vec!["1000".into()],
                line: "filter \"mass kg\" >= 1000".into(),
                remove: "clear filter \"mass kg\"".into(),
                waiting: true,
            }],
            sort: Some(SortFacts {
                column: 2,
                direction: "asc",
                words: "smallest first",
                waiting: true,
            }),
            shown: Some(29_118),
            counting: true,
            rebuilding: true,
            unsortable: Some("A file still loading can't be sorted.".into()),
            grouped: Some(Grouped {
                keys: "launch_date by year · country".into(),
                key_count: 2,
                values: "count · sum(mass_kg)".into(),
                across: Some("orbit".into()),
                shade: Some(true),
                from: Some("from All rows, 1 filter".into()),
                groups: 10,
                reading: true,
                show_all: true,
                behind: Some(71_431),
            }),
            groupable: true,
            failed: true,
            waiting: true,
            unbuilt: true,
            to_come: true,
            rest: Some(RestView {
                label: "Not rebuilt".into(),
                note: "Try again".into(),
            }),
            rebuild: Some(RestView {
                label: "Rebuilding".into(),
                note: "DuckDB stopped".into(),
            }),
        },
        find: crate::find::FindFacts {
            term: Some("Soyuz".into()),
            text: Some("3 of 18".into()),
            error: true,
            stepping: true,
            landed: true,
            opens: 1,
        },
        profiles: Rc::from(vec![
            profile(crate::panel::HeldShown::Lengths {
                line: "0 to 12 items, half have 3 or fewer".into(),
            }),
            profile(crate::panel::HeldShown::Keys {
                keys: vec![shown()],
                rows: 71_431,
                line: "its 4 keys, by the rows that hold them".into(),
            }),
        ]),
        null_shares: Rc::new([("mass_kg".to_owned(), "0.3% null".to_owned())].into()),
        views: vec![crate::views::ViewFacts {
            id: 1,
            name: "by orbit 2".into(),
            number: Some(2),
            kind: crate::views::Kind::Group,
            pivot: true,
            fixed: true,
            renamed: true,
            current: true,
            from: Some(0),
            error: Some("Couldn't make its rows.".into()),
            reading: true,
            line: "10 groups · from object_type = Payload".into(),
            rows: "1,364 rows".into(),
            size: Some("948 MiB".into()),
            answer: Some(crate::views::ViewAnswer {
                head: "No value repeats".into(),
                code: "duplicates name".into(),
                text: "Every name is its own.".into(),
            }),
            waiting: true,
            clock: true,
        }],
        holds: Rc::new(crate::holds::HoldsFacts {
            memory: Some(crate::holds::MemoryFacts {
                used: "1,204".into(),
                of: "2,918 MiB".into(),
                text: "1,204 of 2,918 MiB".into(),
                share: 0.41,
                full: true,
                note: "What fits in what's left is built.".into(),
            }),
            built: vec![crate::holds::BuiltFacts {
                id: 1,
                name: "by orbit".into(),
                kind: crate::views::Kind::Rows,
                pivot: true,
                what: "its groups".into(),
                size: Some("948 MiB".into()),
                fixed: true,
            }],
            built_total: Some("948 MiB".into()),
            rows: vec![crate::holds::RowFacts {
                label: "The file",
                value: "1.7 MiB".into(),
                note: Some("Read where it lies."),
            }],
            freeing: "Close a view to free its memory.",
            freeing_restart: Some("Restarting DuckDB frees everything."),
        }),
        tasks: crate::task::Written {
            facts: Rc::from(vec![crate::task::TaskFacts {
                id: 1,
                kind: crate::task::Kind::Export,
                view: 1,
                label: "Export launches.csv".into(),
                rows: Some(71_431),
                estimate: 64_000_000,
                running: true,
                started: Some(1200.5),
                waiting: Some("Waits for the sort".into()),
                reads: "Reads the 71,431 rows in view.".into(),
                making: true,
                stoppable: true,
                stopping: true,
                progress: Some(crate::task::Progress { done: 4, whole: 8 }),
                asks: Some("Read 318 MB".into()),
                asked: Some(ask_ref()),
            }]),
            head: Rc::from("1 running · 1 waiting, one at a time"),
        },
        recovery: Some(RecoveryView {
            state: "reading",
            label: "Reading the file again".into(),
            note: "DuckDB stopped.".into(),
            progress: Some(ProgressView {
                share: 0.4,
                read: "40 of 100 MB".into(),
            }),
        }),
        read_news: Some(ReadNews {
            id: 2,
            text: "Reading the file again.".into(),
        }),
        reopen: Some("fetch"),
        restart: Some(RestartView {
            asks: "Restart DuckDB?".into(),
            starting: Some("Starting DuckDB"),
            unanswered: Some("The sort hasn't answered for 30 s.".into()),
        }),
        totals: Some(Rc::from(vec![crate::totals::Written {
            text: "1.2e9".into(),
            exact: Some("1234567890.5".into()),
            rounded: true,
            end: true,
            muted: true,
        }])),
        row_height: 30.0,
        readout: Some(crate::summary::readout::ReadoutView {
            head: "3 rows · 99 cells".into(),
            steady: "3 rows".into(),
            cell: Some("Payload, object_type, row 6".into()),
            counts: vec!["16 numbers".into()],
            figures: vec![crate::summary::readout::FigureView {
                name: "Sum",
                text: "1.2e9".into(),
                exact: Some("1234567890.5".into()),
            }],
            reading: true,
            wait: Some("Read once the file is loaded"),
            ask: Some(asks()),
        }),
        export: Rc::new(crate::export::ExportView {
            csv: Some(item("launches.csv")),
            xlsx: Some(item("launches.xlsx")),
            parquet: Some(item("launches.parquet")),
            jsonl: Some(item("launches.jsonl")),
            refused: Some("DuckDB is restarting.".into()),
            writing: vec![1],
            asking: Some("An export is being written. Stop it?".into()),
            news: Some((1, "Saved launches.csv".into())),
        }),
        rows_ask: Some(RowsAskView {
            ask: 5,
            line: "Showing these rows fetches about 70 MB.".into(),
            screen: Some("This screen (about 70 MB)".into()),
            screen_bytes: 70_000_000,
            view_bytes: 980_000_000,
            view: "Scroll freely (up to about 980 MB)".into(),
            top: 120.0,
            at: 160.0,
        }),
        trust: Rc::new(trust()),
        keep: Some(crate::written::keep::keep_view(
            Some(1_400),
            1_200,
            5,
            crate::view::SourceKind::Parquet,
            "gcat.parquet",
            Some(&crate::written::keep::Failed::Newer),
            Some("orders_2025.csv's views were forgotten to make room."),
        )),
        kept: crate::written::keep::ListView {
            head: Some(crate::written::keep::LIST_HEAD),
            files: vec![crate::written::keep::KeptFileView {
                key: "tycho:views:device:gcat.parquet".into(),
                name: "gcat.parquet".into(),
                from: "device",
                line: "5 views · opened 2 days ago".into(),
                ask: crate::written::keep::forget_ask("gcat.parquet", 5),
            }],
            note: crate::written::keep::FORGET_NOTE,
            forget: crate::written::keep::FORGET,
            keep: crate::written::keep::KEEP_THEM,
            said: Some("orders_2025.csv's views were forgotten to make room.".into()),
        },
        settings: Some(crate::written::keep::SettingsView {
            theme: Some(crate::written::entry::Theme::Dark),
            density: crate::table::Density::Compact,
            left: false,
            right: true,
        }),
        link: Some(crate::written::link::LinkView {
            fragment: "#view=aeJw".into(),
            block: Some(crate::written::link::LinkBlock {
                lead: crate::written::link::LEAD,
                name: "Geostationary pioneers".into(),
                what: "Filters on \"orbit\", sorted by \"launch_date\".".into(),
                file: Some("gcat.parquet".into()),
                over: Some(crate::written::link::MADE_OVER),
                hint: Some(
                    ": choose that file or drop it here, or one with the same columns.".into(),
                ),
                from: "device",
                choose: Some(crate::written::link::CHOOSE),
                dismiss: crate::written::link::DISMISS,
                foot: crate::written::link::FOOT,
            }),
            refused: Some(crate::written::UNREADABLE),
        }),
        copy_link: Some(crate::written::link::CopyLinkView {
            line: crate::written::link::COPY_LINE.into(),
            refused: true,
        }),
        kept_news: Some(ReadNews {
            id: 2,
            text: crate::written::keep::kept_said(5, "gcat.parquet"),
        }),
    }
}

/// The Connections section with every option set: written from counts
/// that fill each of its lines, the page in its remote state with a file
/// from the web and one from the device both named.
fn trust() -> crate::trust::TrustView {
    let mut view = crate::trust::written(
        &counts(),
        crate::trust::Context {
            remote: true,
            engine_ready: true,
            sample_path: "/assets/gcat.parquet",
            device: Some(("orders.csv", 64_000_000)),
            remote_read: Some(("huggingface.co", "6.2 MB · the file is 412 MB")),
            stored: crate::trust::Stored {
                files: &[crate::trust::KeptViews {
                    key: "tycho:views:device:gcat.parquet".into(),
                    name: "gcat.parquet".into(),
                    views: 5,
                    not_open: 1,
                    bytes: 1_400,
                    opened: "opened 2 days ago".into(),
                }],
                settings: Some(40),
                newer: 600,
            },
        },
        Some(crate::trust::News {
            id: 3,
            text: "Blocked a connection to example.com.".into(),
        }),
    );
    view.blocked.more = Some("and 2 more sites, 2 connections".into());
    // Options no one state sets: a row's note, and every row's file and
    // Remove.
    view.fetched.note = Some("Counted by address.".into());
    for row in &mut view.kept {
        row.note.get_or_insert_with(|| "Kept.".into());
        row.file.get_or_insert_with(|| "k3j2-1.csv".into());
        row.remove.get_or_insert_with(|| "k3j2-1.csv".into());
        row.forget
            .get_or_insert_with(|| "tycho:views:device:gcat.parquet".into());
        row.forget_all = true;
    }
    view
}

/// What the page counted, every option set.
fn counts() -> crate::trust::Counts {
    use crate::trust::{Blocked, Counts, Fetched, Kept};
    Counts {
        host: "tycho.seiza.io".into(),
        fetched: vec![Fetched {
            path: "/assets/gcat.parquet".into(),
            size: 1_800_000.0,
            worker: false,
        }],
        blocked: vec![Blocked {
            host: "example.com".into(),
            directive: "connect-src".into(),
            count: 26.0,
        }],
        kept: Some(vec![Kept {
            file: "k3j2-2.csv".into(),
            name: Some("gcat-all-rows.csv".into()),
            size: Some(20_606_493.0),
            mine: true,
            busy: false,
        }]),
        note: true,
        loaded: true,
        duckdb: 12_000_000.0,
        duckdb_in: false,
        webkit: true,
        worker_refused: false,
        rule: Some("default-src 'none'; connect-src 'self'".into()),
        xlsx: crate::trust::Support::Failed,
        xlsx_bytes: 199_680.0,
    }
}

/// The other values the page reads from a call or the sink, each with its
/// TypeScript type.
fn others() -> Vec<(&'static str, &'static str, Value)> {
    let json = |value: &dyn erased::Json| value.json();
    vec![
        (
            "press",
            "TablePress",
            json(&Press {
                kind: "cell",
                rows: "4294967297.3".into(),
                column: column(),
                row: Some(5),
                value: Some("Soyuz".into()),
                cut: false,
                at: Some(Rect {
                    x: 10.0,
                    y: 20.0,
                    width: 30.0,
                    height: 40.0,
                }),
            }),
        ),
        (
            "sheetSettings",
            "SheetSettings",
            json(&crate::xlsx::Settings {
                header: 4,
                as_text: vec!["zip".into()],
                as_numbers: vec!["amount".into()],
                as_dates: vec!["due".into()],
            }),
        ),
        (
            "footing",
            "Footing",
            json(&Footing {
                left: 48.0,
                cells_width: 900.0,
                pad: 8.0,
                text_size: 13.0,
                pinned: 1,
                columns: vec![FootingColumn {
                    index: 2,
                    x: 0.0,
                    width: 120.0,
                    budget: 14,
                }],
                advances: Vec::new(),
            }),
        ),
        (
            "completion",
            "Completion",
            json(&crate::command::Completion {
                part: crate::command::complete::Part::Column,
                from: 7,
                to: 9,
                items: vec![crate::command::complete::Item {
                    text: "\"mass kg\"".into(),
                    label: "mass kg".into(),
                    detail: "DOUBLE".into(),
                    later: true,
                    kind: Some("number"),
                    space: true,
                }],
                preview: crate::command::complete::Preview {
                    kind: "command",
                    steps: vec!["Filter".into()],
                    text: Some("Filter mass kg".into()),
                    error: true,
                    json: Some("{\"filter\":{}}".into()),
                    opens: true,
                    runs_in: Some(crate::command::complete::RunsIn {
                        view: 2,
                        line: "Runs in \"All rows\": this view is a grouping.".into(),
                    }),
                    holds: Some("The view \"All rows\" holds a filter on \"orbit\".".into()),
                    sentence: Some(crate::command::plan::SENTENCE),
                },
                slots: vec![crate::command::complete::Slot {
                    text: "column".into(),
                    state: "now",
                }],
            }),
        ),
        (
            "rowValues",
            "RowValues",
            json(&crate::row::RowValues {
                rows: "4294967297.3".into(),
                row: 5,
                fields: vec![crate::row::Field {
                    index: 2,
                    name: "launch_date".into(),
                    drawn: "launch_date".into(),
                    kind: "time",
                    data_type: "DATE".into(),
                    hidden: true,
                    value: Some("2025-01-01".into()),
                    length: 10,
                    cut: false,
                    whole: true,
                    shown: Some("2025".into()),
                }],
            }),
        ),
        (
            "nestedValues",
            "NestedValues",
            json(&NestedValues {
                rows: "4294967297.3".into(),
                row: 5,
                fields: vec![NestedField {
                    index: 2,
                    value: nested_values().remove(1),
                }],
            }),
        ),
        (
            "nestedText",
            "NestedText",
            json(&LongText {
                text: "Classify the ticket".into(),
                line: Some("The first 10,000 of 12,400 characters.".into()),
            }),
        ),
        (
            "nestedPath",
            "NestedStep[]",
            json(&vec![Step::Key("role".into(), 0), Step::At(3)]),
        ),
        (
            "cellRows",
            "CellRows",
            json(&crate::group::CellRows::words(
                "rows country = China",
                "Show 1,964 rows",
                "country = China · orbit = Low Earth",
                "1,964",
                "Opens a view of its own.",
            )),
        ),
        (
            "spreadLine",
            "SpreadLine",
            json(&crate::group_editor::SpreadLine {
                text: "24 of 402 values".into(),
                over: true,
                reading: true,
                read: true,
                held: true,
            }),
        ),
        (
            "periodWords",
            "PeriodWords[]",
            json(&vec![crate::group_editor::PeriodWords {
                period: "year",
                label: "by year".into(),
                detail: "1957 to 2026".into(),
                cyclic: true,
                suggested: true,
            }]),
        ),
        (
            "groupWords",
            "GroupWords",
            json(&crate::group_editor::EditorWords {
                count: "count of rows",
                // Every one: between them they take each type a column has.
                functions: crate::group_editor::functions(),
                reads: crate::group_editor::Reads {
                    before: "Reads the 1,364 rows of ".into(),
                    view: "All rows".into(),
                    after: ", and opens as a view of its own.",
                },
                repeats: crate::group_editor::Reads {
                    before: "Reads ".into(),
                    view: "All rows".into(),
                    after: "; the values that repeat open as a view of their own.",
                },
                one_value: "A pivot takes one value.".into(),
            }),
        ),
        ("counts", "PageCounts", json(&counts())),
        (
            "room",
            "Room",
            json(&crate::export::RoomAnswer {
                free: 5_000_000_000.0,
                kept: 12_000_000.0,
            }),
        ),
        (
            "viewSql",
            "ReturnType<App['view_sql']>[]",
            json(&vec![
                ViewSql::Sql("SELECT 1".into()),
                ViewSql::Refused("DuckDB is restarting.".into()),
            ]),
        ),
        (
            "contextCopy",
            "ReturnType<App['context']>[]",
            json(&vec![
                ContextCopy::Context {
                    text: "From Tycho, for your assistant.".into(),
                    confirmation: "Context copied: 36 columns, no cell text.".into(),
                    unwritten: crate::instructions::context::UNWRITTEN.into(),
                },
                ContextCopy::Refused("No file is open.".into()),
            ]),
        ),
        (
            "linkCopy",
            "ReturnType<App['copy_link']>[]",
            json(&vec![
                crate::frame::LinkCopy::Link {
                    text: "https://tycho.seiza.io/#view=aeJw".into(),
                    confirmation: crate::written::link::COPIED.into(),
                    unwritten: crate::written::link::UNWRITTEN.into(),
                },
                crate::frame::LinkCopy::Refused("No file is open.".into()),
            ]),
        ),
    ]
}

/// Each Rust enum that crosses, every variant, with the page's type for
/// its list.
fn variants() -> Vec<(&'static str, &'static str, Value)> {
    use crate::command::complete::Part;
    use crate::log::Origin;
    use crate::read::{DateOrder, Delimiter, FirstRow, Numbers};
    let json = |value: &dyn erased::Json| value.json();
    vec![
        (
            "delimiter",
            "NonNullable<ReadSettings['delimiter']>[]",
            json(
                &every!(Delimiter: Delimiter::Comma, Delimiter::Semicolon, Delimiter::Tab, Delimiter::Pipe),
            ),
        ),
        (
            "support",
            "PageCounts['xlsx'][]",
            json(&{
                use crate::trust::Support;
                every!(Support: Support::None, Support::Loading, Support::Failed, Support::In)
            }),
        ),
        (
            "firstRow",
            "ReadSettings['firstRow'][]",
            json(&every!(FirstRow: FirstRow::Names, FirstRow::Data)),
        ),
        (
            "dates",
            "NonNullable<ReadSettings['dates']>[]",
            json(&every!(DateOrder: DateOrder::Day, DateOrder::Month, DateOrder::Year)),
        ),
        (
            "numbers",
            "NonNullable<ReadSettings['numbers']>[]",
            json(&every!(Numbers: Numbers::DecimalPoint, Numbers::DecimalComma)),
        ),
        (
            "theme",
            "NonNullable<SettingsView['theme']>[]",
            json(&every!(crate::written::entry::Theme:
                crate::written::entry::Theme::Light,
                crate::written::entry::Theme::Dark,
            )),
        ),
        (
            "nestedWhat",
            "NestedLevel['what'][]",
            json(&every!(What: What::Object, What::List, What::Numbers)),
        ),
        ("nestedShown", "NestedShown[]", json(&nested_shown())),
        ("nestedValue", "NestedValue[]", json(&nested_values())),
        (
            "origin",
            "Origin[]",
            json(&every!(Origin:
                Origin::Drop,
                Origin::Pick,
                Origin::Sample,
                Origin::Typed,
                Origin::Pasted,
                Origin::Click,
                Origin::Tycho,
                Origin::Link,
                Origin::Device,
                Origin::Tab,
            )),
        ),
        (
            "taskKind",
            "TaskFacts['kind'][]",
            json(&every!(crate::task::Kind:
                crate::task::Kind::Group,
                crate::task::Kind::AllRows,
                crate::task::Kind::Duplicates,
                crate::task::Kind::Sort,
                crate::task::Kind::Filter,
                crate::task::Kind::Totals,
                crate::task::Kind::Export,
            )),
        ),
        (
            "viewKind",
            "ViewFacts['kind'][]",
            json(&every!(crate::views::Kind: crate::views::Kind::Rows, crate::views::Kind::Group)),
        ),
        (
            "part",
            "Completion['part'][]",
            json(&every!(Part:
                Part::None,
                Part::Verb,
                Part::Column,
                Part::Row,
                Part::Operator,
                Part::Value,
                Part::Direction,
                Part::Clear,
                Part::Text,
                Part::Count,
                Part::Period,
                Part::Summary,
            )),
        ),
    ]
}

/// A value as JSON, through a trait object so the lists above take any.
mod erased {
    pub trait Json {
        fn json(&self) -> serde_json::Value;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> serde_json::Value {
            serde_json::to_value(self).expect("serializes")
        }
    }
}

/// Where `value` has a null, an empty list or object, or a key that isn't
/// camelCase: each as its path. A map keyed by data (`nullShares`, a
/// column's name) is let through by `maps`.
fn incomplete(value: &Value, path: &str, maps: &[&str], out: &mut Vec<String>) {
    match value {
        Value::Null => out.push(format!("{path}: null")),
        Value::Array(items) if items.is_empty() => out.push(format!("{path}: an empty list")),
        Value::Array(items) => {
            for (at, item) in items.iter().enumerate() {
                incomplete(item, &format!("{path}[{at}]"), maps, out);
            }
        }
        Value::Object(map) if map.is_empty() => out.push(format!("{path}: an empty object")),
        Value::Object(map) => {
            let keyed_by_data = maps.contains(&path);
            for (key, item) in map {
                let camel = key.starts_with(|c: char| c.is_ascii_lowercase())
                    && key.chars().all(|c| c.is_ascii_alphanumeric());
                if !keyed_by_data && !camel {
                    out.push(format!("{path}.{key}: not camelCase"));
                }
                incomplete(item, &format!("{path}.{key}"), maps, out);
            }
        }
        _ => {}
    }
}

/// The file the page's `tsc` reads.
fn written() -> String {
    let frame = serde_json::to_value(frame()).expect("serializes");
    let mut text = String::from(
        "// Written by the crate's fixture test (`crate/src/frame/fixture.rs`); never\n\
         // edit it by hand. Every JSON value the app sends the page, each option\n\
         // set and each Rust enum's every variant, held to the page's types by\n\
         // `tsc` (`just tycho lint`). Written again with\n\
         // `TYCHO_FIXTURE=write cargo test -p tycho --lib frame::fixture`.\n\
         // Nothing imports it: it is read by the type check alone.\n\n\
         import type { App } from './core.ts';\n\
         import type { PageCounts } from '../trust.ts';\n\
         import type { Room } from './export.ts';\n\
         import type { CellRows, Completion, Footing, FrameState, GroupWords, NestedLevel, NestedShown, NestedStep, NestedText, NestedValue, NestedValues, Origin, PeriodWords, ReadSettings, RowValues, SettingsView, SheetSettings, SpreadLine, TablePress, TaskFacts, ViewFacts } from './state.ts';\n\n",
    );
    let pretty = |value: &Value| serde_json::to_string_pretty(value).expect("writes");
    text.push_str(&format!(
        "export const frame = {} satisfies FrameState;\n",
        pretty(&frame)
    ));
    for (name, kind, value) in others() {
        text.push_str(&format!(
            "\nexport const {name} = {} satisfies {kind};\n",
            pretty(&value)
        ));
    }
    let variants: serde_json::Map<String, Value> = variants()
        .into_iter()
        .map(|(name, _, value)| (name.to_owned(), value))
        .collect();
    text.push_str("\nexport const variants = {\n");
    for (name, kind, _) in self::variants() {
        text.push_str(&format!(
            "  {name}: {} satisfies {kind},\n",
            serde_json::to_string(&variants[name]).expect("writes")
        ));
    }
    text.push_str("};\n");
    text
}

#[test]
fn every_option_is_set_and_every_key_is_camel_case() {
    let mut out = Vec::new();
    incomplete(
        &serde_json::to_value(frame()).expect("serializes"),
        "frame",
        &["frame.nullShares"],
        &mut out,
    );
    for (name, _, value) in others().into_iter().chain(variants()) {
        incomplete(&value, name, &[], &mut out);
    }
    assert!(
        out.is_empty(),
        "fill these in, or name a map keyed by data:\n{}",
        out.join("\n")
    );
}

#[test]
fn the_page_fixture_is_the_crates() {
    let text = written();
    if std::env::var("TYCHO_FIXTURE").as_deref() == Ok("write") {
        std::fs::write(FILE, &text).expect("writes the fixture");
        return;
    }
    let committed = std::fs::read_to_string(FILE).unwrap_or_default();
    assert!(
        committed == text,
        "web/src/frame/fixture.ts isn't what the crate writes: run \
         `TYCHO_FIXTURE=write cargo test -p tycho --lib frame::fixture`, \
         then `just tycho lint` (its tsc holds the page's types to it)"
    );
}
