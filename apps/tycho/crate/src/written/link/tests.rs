//! The link's words: Share's line and its refusal, the first screen's
//! block for each kind of file, the view in plain words, a line that
//! can't be read, and what is said as a link's view opens or doesn't.

use super::*;
use crate::filter::{Direction, Filter, Op, Value, Values};
use crate::view::Controller;
use crate::written::tests::{file, source};

fn filter(column: &str, op: Op, value: Value) -> Filter {
    Filter {
        column: column.into(),
        period: None,
        op,
        value: Values::One(value),
    }
}

fn launches() -> Written {
    let mut view = Controller::of_file(source(), &file());
    view.add_filter(filter("orbit", Op::Eq, Value::Text("GEO".into())))
        .unwrap();
    view.add_filter(filter("mass", Op::Ge, Value::Number(90.into())))
        .unwrap();
    view.add_filter(filter("orbit", Op::Ne, Value::Text("LEO".into())))
        .unwrap();
    let at = file()
        .iter()
        .position(|info| info.name == "launched")
        .unwrap();
    view.set_sort(Some((at, Direction::Asc)));
    let name = crate::views::Name::written("Geostationary pioneers", true, false).unwrap();
    Written::linked(&view, Some(&name))
}

#[test]
fn shares_line_says_what_a_link_holds_or_why_the_view_has_none() {
    let line = CopyLinkView::of(&Ok("https://tycho.seiza.io/#view=a".into()));
    assert_eq!(line.line, COPY_LINE);
    assert!(!line.refused);
    let refused = CopyLinkView::of(&Err(NoLink::TooLong { chars: 3_338 }));
    assert_eq!(
        refused.line,
        "This view is too large for a link: 3,338 characters, and a link holds 2,000."
    );
    assert!(refused.refused);
}

#[test]
fn the_view_is_said_in_plain_words_each_column_once_and_quoted() {
    assert_eq!(
        what(&launches()),
        r#"Filters on "orbit" and "mass", sorted by "launched"."#
    );
    let plain = Written::linked(&Controller::of_file(source(), &file()), None);
    assert_eq!(what(&plain), "All of the file's rows, as it has them.");
    // A grouping first, its spread named.
    let mut grouped = plain.clone();
    grouped.of = Some(WrittenOf::Grouping(crate::written::WrittenGrouping {
        keys: vec![crate::group::Key {
            column: "country".into(),
            period: None,
        }],
        summaries: Vec::new(),
        filters: Default::default(),
        share: true,
        across: Some(crate::written::Spread {
            column: "orbit".into(),
            period: None,
        }),
    }));
    assert_eq!(what(&grouped), r#"Grouped by "country" across "orbit"."#);
    // A column's name is the link writer's text: its hidden characters
    // escaped, its quotes doubled, as a reply says one.
    let mut odd = plain;
    odd.sort = Some(crate::filter::SortView {
        column: "a\u{202e}\"b".into(),
        direction: Direction::Desc,
    });
    assert_eq!(what(&odd), r#"Sorted by "a\u202e""b"."#);
}

#[test]
fn the_block_names_the_file_as_a_hint_and_its_presses_by_where_it_came_from() {
    let written = launches();
    let link = LinkView::read("#view=abc", &written);
    let block = link.block.unwrap();
    assert_eq!(link.fragment, "#view=abc");
    assert_eq!(link.refused, None);
    assert_eq!(block.name, "Geostationary pioneers");
    // The file's name is drawn as data, apart from Tycho's words.
    assert_eq!(
        (block.over, block.file.as_deref(), block.hint.as_deref()),
        (
            Some("It was made over"),
            Some("gcat.parquet"),
            Some(": choose that file or drop it here, or one with the same columns.")
        )
    );
    assert_eq!((block.from, block.choose), ("device", Some(CHOOSE)));
    let mut sample = written.clone();
    sample.source.kind = SourceKind::Sample;
    let block = LinkView::read("#view=abc", &sample).block.unwrap();
    assert_eq!((block.from, block.choose), ("sample", Some(OPEN_SAMPLE)));
    assert_eq!((block.over, block.file), (None, None));
    // A remote file's view is named in the ask, which opens the file.
    let mut remote = written;
    remote.source.kind = SourceKind::Url;
    let block = LinkView::read("#https://h.example/a.parquet#view=abc", &remote)
        .block
        .unwrap();
    assert_eq!((block.from, block.choose, block.hint), ("url", None, None));
    // Under the ask's address: "With a view of it: …" (Link 4).
    assert_eq!(block.lead, REMOTE_LEAD);
    // No name of its own.
    let mut unnamed = sample;
    unnamed.name = None;
    assert_eq!(name(&unnamed), "A view");
}

/// A view of a workbook's sheet: the block names the sheet beside the file,
/// and a view of every row says whose.
#[test]
fn a_sheets_view_names_its_sheet() {
    let written = sheet("March \"26\"");
    let block = LinkView::read("#view=a", &written).block.unwrap();
    assert_eq!(block.file.as_deref(), Some("book.xlsx"));
    assert_eq!(
        block.hint.as_deref(),
        Some(
            r#", its sheet "March ""26""": choose that file or drop it here, or one with the same columns."#
        )
    );
    assert_eq!(block.what, "All of the sheet's rows, as it has them.");
    assert_eq!((block.from, block.choose), ("device", Some(CHOOSE)));
}

fn sheet(name: &str) -> Written {
    let mut written = crate::written::entry::tests::sheet_all_rows("x");
    written.source.sheet = Some(name.into());
    written
}

/// Over an open workbook a link's view opens on its own sheet: the one shown,
/// another, or none of it. A file with no sheets, or a view of none, is the
/// columns' to settle.
#[test]
fn a_links_sheet_is_here_there_or_nowhere() {
    let listed = |name: &str, cells| crate::xlsx::Sheet {
        name: name.into(),
        hidden: false,
        chart: !cells,
        cells,
    };
    let sheets = [
        listed("Orders", true),
        listed("March", true),
        listed("Chart", false),
    ];
    for (name, on) in [
        ("Orders", OnSheet::Here),
        ("March", OnSheet::There),
        ("Chart", OnSheet::Nowhere),
        ("march", OnSheet::Nowhere),
        ("May", OnSheet::Nowhere),
    ] {
        assert_eq!(on_sheet(&sheet(name), &sheets, "Orders"), on, "{name}");
        assert_eq!(on_sheet(&sheet(name), &[], ""), OnSheet::Here, "{name}");
    }
    assert_eq!(on_sheet(&launches(), &sheets, "Orders"), OnSheet::Here);
    assert_eq!(
        offer_there("region = North", "Returns"),
        r#"The link's view "region = North" is of the sheet "Returns"."#
    );
    assert_eq!(
        no_sheet("region = North", "May", "budget.xlsx"),
        r#"The link's view "region = North" is of the sheet "May", and budget.xlsx has no cells on a sheet of that name."#
    );
}

#[test]
fn a_link_that_cant_be_read_is_one_line_and_no_block() {
    let link = LinkView::unread("#view=a!!", crate::written::UNREADABLE);
    assert_eq!(link.block, None);
    assert_eq!(
        link.refused,
        Some("This link can't be read. It may have been cut short.")
    );
}

#[test]
fn whats_said_as_the_links_view_opens_or_doesnt() {
    assert_eq!(
        opened("Geostationary pioneers"),
        r#"Opened the link's view "Geostationary pioneers"."#
    );
    assert_eq!(
        unfit(&Misfit::Missing(vec![(
            "orbit".into(),
            crate::written::Use::Filter
        )])),
        r#"This file doesn't have the column "orbit", which the view filters by. It's open as All rows."#
    );
    assert_eq!(
        offer("Geostationary pioneers", "gcat.parquet"),
        r#"A link brought the view "Geostationary pioneers". Open it over gcat.parquet?"#
    );
}

#[test]
fn a_links_corrections_over_an_open_csv_are_said_where_they_differ() {
    let mut file = Corrections::default();
    file.read_as_text("pdes");
    // The same reading, or less of it: nothing to say.
    assert_eq!(not_read(&Corrections::default(), &file), None);
    assert_eq!(not_read(&file, &file), None);
    let mut link = file.clone();
    link.read_as_text("orbit");
    link.dates = Some(crate::read::DateOrder::Day);
    assert_eq!(
        not_read(&link, &file).as_deref(),
        Some(
            r#"The link's view reads "orbit" as text, dates day first. This file stays as it's read now."#
        )
    );
}

/// A sheet's: its dates and its header's row, each only where it differs.
#[test]
fn a_links_reading_of_a_sheet_is_said_where_it_differs() {
    let mut file = Corrections {
        header: Some(4),
        ..Corrections::default()
    };
    file.read_as_dates("due");
    assert_eq!(not_read(&file, &file), None);
    assert_eq!(not_read(&Corrections::default(), &file), None);
    let said = |link: &Corrections| {
        let said = not_read(link, &file).unwrap();
        let said = said.strip_prefix("The link's view reads ").unwrap();
        said.strip_suffix(". This file stays as it's read now.")
            .unwrap()
            .to_owned()
    };
    let mut dates = file.clone();
    dates.read_as_dates("paid");
    assert_eq!(said(&dates), r#""paid" as dates"#);
    let header = |header| Corrections {
        header: Some(header),
        ..file.clone()
    };
    assert_eq!(said(&header(2)), "the header in row 2");
    assert_eq!(said(&header(0)), "no header row");
}

#[test]
fn the_offer_pressed_while_a_csv_loads_says_to_wait() {
    assert_eq!(
        loading(),
        "Still loading. You can open the link's view when it's done."
    );
}

#[test]
fn each_of_a_links_corrections_alone_is_a_difference() {
    use crate::read::{DateOrder, Delimiter, FirstRow, Numbers};
    // The file reads one column as text and one as numbers, and each
    // setting its own way.
    let mut file = Corrections {
        delimiter: Some(Delimiter::Semicolon),
        first_row: Some(FirstRow::Names),
        dates: Some(DateOrder::Month),
        numbers: Some(Numbers::DecimalPoint),
        ..Corrections::default()
    };
    file.read_as_text("pdes");
    file.read_as_numbers("mass");
    let said = |link: &Corrections| {
        let said = not_read(link, &file)?;
        let said = said.strip_prefix("The link's view reads ")?;
        Some(
            said.strip_suffix(". This file stays as it's read now.")?
                .to_owned(),
        )
    };
    // A link that asks nothing, or only what the file is read with.
    assert_eq!(said(&Corrections::default()), None);
    assert_eq!(said(&file), None);
    for same in [
        Corrections {
            delimiter: file.delimiter,
            ..Corrections::default()
        },
        Corrections {
            first_row: file.first_row,
            ..Corrections::default()
        },
        Corrections {
            dates: file.dates,
            ..Corrections::default()
        },
        Corrections {
            numbers: file.numbers,
            ..Corrections::default()
        },
        Corrections {
            as_text: vec!["pdes".into()],
            ..Corrections::default()
        },
        Corrections {
            as_numbers: vec!["mass".into()],
            ..Corrections::default()
        },
    ] {
        assert_eq!(said(&same), None, "{same:?}");
    }
    // One difference each, said alone: never a column the file reads its
    // own way as one "as found".
    for (link, words) in [
        (
            Corrections {
                as_text: vec!["orbit".into()],
                ..Corrections::default()
            },
            r#""orbit" as text"#,
        ),
        (
            Corrections {
                as_numbers: vec!["apogee".into()],
                ..Corrections::default()
            },
            r#""apogee" as numbers"#,
        ),
        (
            Corrections {
                delimiter: Some(Delimiter::Tab),
                ..Corrections::default()
            },
            "split at each tab",
        ),
        (
            Corrections {
                first_row: Some(FirstRow::Data),
                ..Corrections::default()
            },
            "the first row as data",
        ),
        (
            Corrections {
                dates: Some(DateOrder::Day),
                ..Corrections::default()
            },
            "dates day first",
        ),
        (
            Corrections {
                numbers: Some(Numbers::DecimalComma),
                ..Corrections::default()
            },
            "numbers as 1.234,56",
        ),
    ] {
        assert_eq!(said(&link).as_deref(), Some(words), "{link:?}");
    }
    // Over a file read as found, a setting the link asks is one too.
    let found = Corrections::default();
    let link = Corrections {
        numbers: Some(Numbers::DecimalComma),
        as_numbers: vec!["mass".into()],
        ..Corrections::default()
    };
    assert_eq!(
        not_read(&link, &found).as_deref(),
        Some(
            r#"The link's view reads "mass" as numbers, numbers as 1.234,56. This file stays as it's read now."#
        )
    );
}
