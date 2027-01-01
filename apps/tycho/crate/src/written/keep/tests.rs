//! The keep row's words, the first screen's list, and what is said as
//! views come back.

use super::*;
use crate::written::entry::{Entry, File, list};
use crate::written::{From, Use, read as read_view};

const DAY: u64 = 86_400_000;
/// 2026-12-19, noon UTC.
const NOW: u64 = 1_797_681_600_000;

#[test]
fn a_size_is_said_in_kb() {
    assert_eq!(kb(0), "0 KB");
    assert_eq!(kb(1), "0.1 KB");
    assert_eq!(kb(410), "0.4 KB");
    assert_eq!(kb(10_188), "9.9 KB");
    assert_eq!(kb(10_240), "10 KB");
    assert_eq!(kb(ENTRY_MOST), "256 KB");
    assert_eq!(kb(2_600_000), "2,539 KB");
}

#[test]
fn the_row_off_says_an_estimate_and_on_says_what_it_means() {
    let off = keep_view(
        None,
        1_230,
        5,
        SourceKind::Parquet,
        "gcat.parquet",
        None,
        None,
    );
    assert!(!off.on);
    assert_eq!(off.label, "Keep on this device");
    assert_eq!(off.size, "about 1.2 KB");
    assert_eq!(off.note, None);
    assert_eq!(off.limit, LIMIT);
    let on = keep_view(
        Some(1_400),
        1_230,
        5,
        SourceKind::Parquet,
        "gcat.parquet",
        None,
        None,
    );
    assert_eq!(on.label, "Kept on this device");
    assert_eq!(on.size, "1.4 KB");
    assert_eq!(
        on.note.as_deref(),
        Some(
            "These 5 views are kept in this browser. Their names, filters, sorts, and hidden \
             columns. Never the file or its rows. Drop gcat.parquet here again and they come \
             back. Turning this off forgets them."
        )
    );
    // One view, the sample, a file from a URL.
    assert!(note(1, SourceKind::Sample, "gcat.parquet").starts_with(
        "This view is kept in this browser. Its name, filters, sort, and hidden columns."
    ));
    assert!(
        note(1, SourceKind::Sample, "gcat.parquet")
            .ends_with("Open the sample again and they come back. Turning this off forgets it.")
    );
    assert!(note(2, SourceKind::Url, "x.parquet").contains("Open its address again"));
    // A workbook's holds its sheets' names too.
    assert_eq!(
        note(3, SourceKind::Xlsx, "book.xlsx"),
        "These 3 views are kept in this browser. Their names, sheets, filters, sorts, and hidden \
         columns. Never the file or its rows. Drop book.xlsx here again and they come back. \
         Turning this off forgets them."
    );
    assert!(
        note(1, SourceKind::Xlsx, "book.xlsx")
            .contains("Its name, sheet, filters, sort, and hidden")
    );
    // A file's name with hidden characters is said without them.
    assert!(note(2, SourceKind::Csv, "a\u{202e}b.csv").contains("Drop ab.csv here"));
}

#[test]
fn a_write_that_couldnt_land_is_said_on_the_switch() {
    let row = keep_view(
        None,
        9,
        1,
        SourceKind::Csv,
        "a.csv",
        Some(&Failed::Full),
        None,
    );
    assert_eq!(
        row.line.as_deref(),
        Some("Couldn't keep these views: this browser's storage is full.")
    );
    assert!(!row.held);
    let row = keep_view(
        Some(9),
        9,
        1,
        SourceKind::Csv,
        "a.csv",
        Some(&Failed::Off),
        None,
    );
    assert_eq!(
        row.line.as_deref(),
        Some("Couldn't keep the latest changes: this browser's storage is turned off.")
    );
    assert_eq!(
        Failed::Past { bytes: 300_000 }.line(true),
        "These views are past what can be kept (256 KB): 293 KB now, so the latest changes \
         aren't kept."
    );
    assert_eq!(
        Failed::Past { bytes: 300_000 }.line(false),
        "These views are too large to keep: 293 KB, and a file's views can hold 256 KB."
    );
    assert_eq!(
        Failed::PastView {
            name: "by orbit".into(),
            bytes: 70_000
        }
        .line(false),
        "The view \"by orbit\" is too large to keep: 68 KB, and a view can hold 64 KB."
    );
    let held = keep_view(
        None,
        9,
        1,
        SourceKind::Csv,
        "a.csv",
        Some(&Failed::Newer),
        None,
    );
    assert!(held.held);
    assert_eq!(
        held.line.as_deref(),
        Some("A newer Tycho kept this file's views. Reload this page to keep them here.")
    );
    assert_eq!(
        Failed::of(
            &entry::Past::View {
                id: "k1".into(),
                bytes: 3
            },
            |id| format!("view {id}")
        ),
        Failed::PastView {
            name: "view k1".into(),
            bytes: 3
        }
    );
}

#[test]
fn when_a_file_was_opened_is_said_in_the_visitors_clock() {
    assert_eq!(when(NOW, NOW, 0), "today");
    assert_eq!(when(NOW + DAY, NOW, 0), "today");
    assert_eq!(when(NOW - DAY, NOW, 0), "yesterday");
    assert_eq!(when(NOW - 6 * DAY, NOW, 0), "6 days ago");
    assert_eq!(when(NOW - 17 * DAY, NOW, 0), "on Dec 2");
    assert_eq!(when(NOW - 400 * DAY, NOW, 0), "on Nov 14, 2025");
    // 23:30 the evening before, in a clock 8 hours behind UTC, is today
    // there at 04:00, but 11 hours before noon UTC is today in UTC too;
    // 13 hours before noon is yesterday in UTC and today 9 hours ahead.
    let before = NOW - 13 * 3_600_000;
    assert_eq!(when(before, NOW, 0), "yesterday");
    assert_eq!(when(before, NOW, -9 * 60), "today");
    assert_eq!(when(NOW - 11 * 3_600_000, NOW, 8 * 60), "yesterday");
}

fn kept(kind: SourceKind, name: &str, opened: u64, views: usize) -> File {
    let mut entry = Entry::new(kind, name, opened);
    for n in 0..views {
        let id = if n == 0 {
            "all".to_owned()
        } else {
            format!("k{n}")
        };
        entry.views.push(
            read_view(
                &format!(
                    r#"{{"v":1,"id":"{id}","at":0,"source":{{"kind":"{}","name":"{name}"}}}}"#,
                    serde_json::to_value(kind).unwrap().as_str().unwrap()
                ),
                From::Kept,
            )
            .unwrap(),
        );
    }
    File {
        key: entry.key(),
        bytes: entry.size(),
        entry,
    }
}

#[test]
fn the_first_screen_lists_each_kept_file_with_its_count_and_its_day() {
    let empty = list_view(&List::default(), NOW, 0, None);
    assert_eq!(empty.head, None);
    assert!(empty.files.is_empty());
    let stored = [
        kept(SourceKind::Parquet, "gcat.parquet", NOW - 2 * DAY, 5),
        kept(SourceKind::Sample, "gcat.parquet", NOW, 1),
        kept(SourceKind::Url, "big.parquet", NOW - 30 * DAY, 2),
    ];
    let texts: Vec<(String, String)> = stored
        .iter()
        .map(|file| (file.key.clone(), file.entry.text()))
        .collect();
    let read = list(
        texts
            .iter()
            .map(|(key, text)| (key.as_str(), text.as_str())),
    );
    let view = list_view(&read, NOW, 0, Some("said".into()));
    assert_eq!(view.head, Some(LIST_HEAD));
    let rows: Vec<(&str, &str, &str)> = view
        .files
        .iter()
        .map(|file| (file.name.as_str(), file.from, file.line.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("gcat.parquet", "sample", "1 view · opened today"),
            ("gcat.parquet", "device", "5 views · opened 2 days ago"),
            ("big.parquet", "url", "2 views · opened on Nov 19"),
        ]
    );
    assert_eq!(view.files[1].key, "tycho:views:device:gcat.parquet");
    assert_eq!(view.said.as_deref(), Some("said"));
}

/// A workbook is one row, its views of every sheet counted, its press the
/// file dialog as any file of the device's.
#[test]
fn a_kept_workbook_is_one_row_of_the_devices() {
    use crate::written::entry::tests::{sheet_all_rows, sheet_view};
    let mut entry = Entry::new(SourceKind::Xlsx, "book.xlsx", NOW);
    entry.views = vec![
        sheet_all_rows("Orders"),
        sheet_view("Orders", "k1", 1),
        sheet_all_rows("March"),
    ];
    let (key, text) = (entry.key(), entry.text());
    let view = list_view(&list([(key.as_str(), text.as_str())]), NOW, 0, None);
    let [row] = &view.files[..] else {
        panic!("{:?}", view.files);
    };
    assert_eq!((&*row.name, row.from), ("book.xlsx", "device"));
    assert_eq!(row.line, "3 views · opened today");
    assert_eq!(name_of_key(&row.key), "book.xlsx");
}

/// What a kept workbook's file lacks now: the sheet its views were last in
/// front on, its header's row, and a view's sheet.
#[test]
fn what_a_kept_workbooks_file_lacks_is_said() {
    let (words, reply) = sheet_gone("March");
    assert_eq!(words, r#"The sheet "March" isn't in this file"#);
    assert!(reply.contains("another sheet opened"));
    let (words, reply) = header_gone("March", 1_204);
    assert_eq!(
        words,
        r#"Row 1,204 of the sheet "March" holds nothing in this file"#
    );
    assert!(reply.contains("found again"));
    let (text, button) = unfit(&[("late".into(), Misfit::Sheet("March".into()))]).unwrap();
    assert_eq!(
        text,
        r#"The kept view "late" isn't open. This file doesn't have the sheet "March", or it has no cells."#
    );
    assert_eq!(button, FORGET_IT);
}

#[test]
fn what_is_said_as_views_come_back() {
    assert_eq!(brought_back(5), "5 views brought back from this device");
    assert_eq!(brought_back(1), "1 view brought back from this device");
    assert_eq!(name_of_key("tycho:views:device:a:b.csv"), "a:b.csv");
    assert_eq!(dropped(&[]), None);
    assert_eq!(
        dropped(&["tycho:views:device:orders.csv".into()]).as_deref(),
        Some("The views kept for \"orders.csv\" couldn't be read, so they were forgotten.")
    );
    assert_eq!(
        dropped(&["tycho:settings".into()]).as_deref(),
        Some("The settings kept on this device couldn't be read, so they were reset.")
    );
    assert_eq!(
        dropped(&["a".into(), "b".into()]).as_deref(),
        Some("The views kept for 2 files couldn't be read, so they were forgotten.")
    );
    let gone = Misfit::Missing(vec![("mass".into(), Use::Filter)]);
    assert_eq!(
        all_rows_unfit(&gone.to_string()),
        "All rows opened without what was kept of it. This file doesn't have the column \
         \"mass\", which the view filters by."
    );
    assert_eq!(unfit(&[]), None);
    assert_eq!(
        unfit(&[("heavy".into(), gone.clone())]),
        Some((
            "The kept view \"heavy\" isn't open. This file doesn't have the column \"mass\", \
             which the view filters by."
                .into(),
            FORGET_IT
        ))
    );
    let (text, button) = unfit(&[
        ("heavy".into(), gone.clone()),
        ("b".into(), gone.clone()),
        ("c".into(), gone),
    ])
    .unwrap();
    assert_eq!(button, FORGET_THEM);
    assert!(text.starts_with("3 kept views aren't open. \"heavy\" isn't: This file"));
    assert!(text.ends_with(" 2 more don't fit this file either."));
}

#[test]
fn a_setting_is_taken_only_by_its_words() {
    let mut settings = entry::Settings::default();
    assert_eq!(setting(&mut settings, "theme", "dark"), Some(()));
    assert_eq!(setting(&mut settings, "density", "compact"), Some(()));
    assert_eq!(setting(&mut settings, "left", "closed"), Some(()));
    let view = SettingsView::of(&settings);
    assert_eq!(
        serde_json::to_string(&view).unwrap(),
        r#"{"theme":"dark","density":"compact","left":false,"right":true}"#
    );
    assert_eq!(setting(&mut settings, "theme", "system"), Some(()));
    assert_eq!(settings.theme, None);
    // A word it doesn't know changes nothing.
    let before = settings.clone();
    assert_eq!(setting(&mut settings, "theme", "sepia"), None);
    assert_eq!(setting(&mut settings, "density", "cozy"), None);
    assert_eq!(setting(&mut settings, "left", "ajar"), None);
    assert_eq!(setting(&mut settings, "top", "open"), None);
    assert_eq!(settings, before);
    assert_eq!(
        serde_json::to_string(&SettingsView::of(&entry::Settings::default())).unwrap(),
        r#"{"theme":null,"density":"comfortable","left":true,"right":true}"#
    );
}

#[test]
fn what_another_tab_did_is_said_in_one_line_a_burst() {
    let mut there = There {
        changed: vec!["heavy".into()],
        ..There::default()
    };
    assert_eq!(there.line(), r#"Changed in another tab: "heavy""#);
    // A burst joins the line, each name once.
    there.join(There {
        changed: vec!["heavy".into(), "recent".into()],
        made: vec!["by year".into()],
        closed: vec!["old".into()],
    });
    assert_eq!(
        there.line(),
        r#"Changed in another tab: "heavy", "recent"; made there: "by year"; closed there: "old""#
    );
    assert_eq!(
        There {
            closed: vec!["old".into()],
            ..There::default()
        }
        .line(),
        r#"Closed in another tab: "old""#
    );
    assert!(There::default().is_empty());
    // The view shown, held.
    assert_eq!(
        held("heavy", true),
        r#""heavy" was changed in another tab. Leave it and it takes that version."#
    );
    assert_eq!(
        held("heavy", false),
        r#""heavy" was closed in another tab. It stays here until you leave it."#
    );
    // Another tab's version the view shown can't take.
    assert_eq!(
        version_refused(
            "heavy",
            "This file doesn't have the column \"mass\", which the view filters by."
        ),
        r#""heavy" was changed in another tab, and that version can't open here. This file doesn't have the column "mass", which the view filters by."#
    );
    assert_eq!(
        version_refused("heavy", ""),
        r#""heavy" was changed in another tab, and that version can't open here."#
    );
    // The switch off there, and the file forgotten for another's room.
    assert_eq!(
        Failed::OffThere.line(false),
        "Turned off in another tab. The views open here stay until this tab closes."
    );
    assert_eq!(
        Failed::Room {
            name: "gcat.parquet".into()
        }
        .line(false),
        "gcat.parquet's views were forgotten to make room. The views open here stay until \
         this tab closes."
    );
}

#[test]
fn the_row_says_a_short_head_and_the_note_the_whole_line() {
    let row = keep_view(
        None,
        9,
        1,
        SourceKind::Csv,
        "a.csv",
        Some(&Failed::Full),
        None,
    );
    assert_eq!(row.head, Some("Couldn't keep these views"));
    assert!(row.error);
    let row = keep_view(
        Some(9),
        9,
        1,
        SourceKind::Csv,
        "a.csv",
        Some(&Failed::Off),
        None,
    );
    assert_eq!(row.head, Some("Couldn't keep the latest changes"));
    assert_eq!(
        Failed::Past { bytes: 300_000 }.head(true),
        "Couldn't keep the latest changes"
    );
    assert_eq!(
        Failed::Past { bytes: 300_000 }.head(false),
        "Too large to keep"
    );
    let past = Failed::PastView {
        name: "x".into(),
        bytes: 70_000,
    };
    assert_eq!(past.head(false), "Too large to keep");
    assert_eq!(past.head(true), "Couldn't keep the latest changes");
    // What another tab or a newer Tycho did is no refusal.
    for (failed, head) in [
        (Failed::Newer, "Kept by a newer Tycho"),
        (Failed::OffThere, "Turned off in another tab"),
        (
            Failed::Room {
                name: "b.csv".into(),
            },
            "Forgotten to make room",
        ),
    ] {
        let row = keep_view(None, 9, 1, SourceKind::Csv, "a.csv", Some(&failed), None);
        assert_eq!(row.head, Some(head));
        assert!(!row.error);
    }
    let row = keep_view(None, 9, 1, SourceKind::Csv, "a.csv", None, None);
    assert_eq!((row.head, row.error), (None, false));
}

#[test]
fn the_live_region_names_the_file_and_the_view() {
    assert_eq!(
        kept_said(5, "gcat.parquet"),
        "gcat.parquet's 5 views are kept on this device."
    );
    assert_eq!(
        kept_said(1, "gcat.parquet"),
        "gcat.parquet's view is kept on this device."
    );
    assert_eq!(
        forgotten_here("gcat.parquet"),
        "gcat.parquet's views were forgotten. The views open here stay until this tab closes."
    );
    assert_eq!(
        forgotten("orders.csv"),
        "orders.csv's views were forgotten."
    );
    assert_eq!(
        forgotten("a\u{202e}b.csv"),
        "ab.csv's views were forgotten."
    );
    assert_eq!(moved("heavy", 3, 5), "\"heavy\" moved to 3 of 5.");
}

#[test]
fn a_rows_forget_is_asked_with_its_count() {
    assert_eq!(
        forget_ask("support-replies.parquet", 3),
        "Forget support-replies.parquet's 3 views?"
    );
    assert_eq!(forget_ask("a.csv", 1), "Forget a.csv's view?");
}

#[test]
fn the_file_forgotten_for_room_is_said_in_the_note_while_kept() {
    let said = crate::written::entry::forgotten_said("orders_2025.csv");
    let on = keep_view(
        Some(900),
        900,
        2,
        SourceKind::Csv,
        "a.csv",
        None,
        Some(&said),
    );
    assert_eq!(
        on.room.as_deref(),
        Some("orders_2025.csv's views were forgotten to make room.")
    );
    // Off (the switch turned off since), it's no longer this row's to say.
    let off = keep_view(None, 900, 2, SourceKind::Csv, "a.csv", None, Some(&said));
    assert_eq!(off.room, None);
}

#[test]
fn a_kept_view_whose_rows_failed_is_said_still_kept() {
    assert_eq!(
        still_kept("heavy"),
        "The view \"heavy\" is still kept, and opens again with the file."
    );
}

#[test]
fn a_view_past_its_cap_while_kept_says_the_latest_changes_arent() {
    assert_eq!(
        Failed::PastView {
            name: "by orbit".into(),
            bytes: 70_000
        }
        .line(true),
        "The view \"by orbit\" is past what can be kept (64 KB): 68 KB now, so the latest \
         changes aren't kept."
    );
}

#[test]
fn what_another_tab_did_is_empty_only_with_no_name_in_any_list() {
    let one = || vec!["heavy".to_owned()];
    for (there, what) in [
        (
            There {
                changed: one(),
                ..There::default()
            },
            "changed",
        ),
        (
            There {
                made: one(),
                ..There::default()
            },
            "made",
        ),
        (
            There {
                closed: one(),
                ..There::default()
            },
            "closed",
        ),
    ] {
        assert!(!there.is_empty(), "{what}");
    }
}

#[test]
fn a_day_since_the_epoch_is_its_civil_date() {
    for (day, date) in [
        (0, (1970, 1, 1)),
        (-1, (1969, 12, 31)),
        (58, (1970, 2, 28)),
        (59, (1970, 3, 1)),
        // A leap day each fourth year, and the last day of 400 years.
        (12_477, (2004, 2, 29)),
        (19_782, (2024, 2, 29)),
        (19_783, (2024, 3, 1)),
        (11_016, (2000, 2, 29)),
        (11_017, (2000, 3, 1)),
        (11_322, (2000, 12, 31)),
        (11_323, (2001, 1, 1)),
        // None in a century's year that 400 doesn't divide.
        (-25_509, (1900, 2, 28)),
        (-25_508, (1900, 3, 1)),
        (47_540, (2100, 2, 28)),
        (47_541, (2100, 3, 1)),
        // A month's last day and the next's first, the year round.
        (20_484, (2026, 1, 31)),
        (20_485, (2026, 2, 1)),
        (20_574, (2026, 5, 1)),
        (20_665, (2026, 7, 31)),
        (20_727, (2026, 10, 1)),
        (20_818, (2026, 12, 31)),
    ] {
        assert_eq!(civil(day), date, "{day}");
    }
    // A file opened in January, said in December and the January after.
    let opened = 20_458 * DAY;
    assert_eq!(when(opened, NOW, 0), "on Jan 5");
    assert_eq!(when(opened, NOW + 30 * DAY, 0), "on Jan 5, 2026");
}

#[test]
fn the_light_theme_is_a_setting() {
    let mut settings = entry::Settings::default();
    assert_eq!(setting(&mut settings, "theme", "light"), Some(()));
    assert_eq!(settings.theme, Some(entry::Theme::Light));
    assert_eq!(
        serde_json::to_string(&SettingsView::of(&settings)).unwrap(),
        r#"{"theme":"light","density":"comfortable","left":true,"right":true}"#
    );
}
