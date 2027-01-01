//! The kept list's cases: an entry written and read back, its key, the
//! caps, the list with what is dropped and what is left, the tombstones'
//! bound, and the settings.

use super::*;
use crate::written::{Column, Misfit, Use, read as read_view};

const NAME: &str = "gcat.parquet";

/// A kept view of [`NAME`] under `id`, last changed `at`.
pub(crate) fn view(id: &str, at: u64) -> Written {
    read_view(
        &format!(
            r#"{{"v":1,"id":"{id}","at":{at},"source":{{"kind":"parquet","name":"{NAME}"}}}}"#
        ),
        From::Kept,
    )
    .unwrap()
}

/// A kept view of `sheet` in the workbook `book.xlsx` under `id`, last
/// changed `at`.
pub(crate) fn sheet_view(sheet: &str, id: &str, at: u64) -> Written {
    read_view(
        &format!(
            r#"{{"v":2,"id":"{id}","at":{at},"source":{{"kind":"xlsx","name":"book.xlsx","sheet":"{sheet}"}}}}"#
        ),
        From::Kept,
    )
    .unwrap()
}

/// All rows of `sheet`, as Tycho opens it.
pub(crate) fn sheet_all_rows(sheet: &str) -> Written {
    sheet_view(sheet, &all_rows_id(Some(sheet)), 0)
}

fn book(views: Vec<Written>) -> Entry {
    Entry {
        views,
        ..Entry::new(SourceKind::Xlsx, "book.xlsx", 1_000)
    }
}

/// A workbook is one entry, each view naming its sheet, each sheet's All rows
/// first of its own: under a key and at a version of a workbook's own.
#[test]
fn a_workbook_is_one_entry_with_an_all_rows_a_sheet() {
    let all = all_rows_id(Some("Orders"));
    // Every build and every tab gives one name the same id.
    assert_eq!(all, "all-e87b30a62af9f12c");
    assert_ne!(all, all_rows_id(Some("orders")));
    assert_eq!(all_rows_id(None), ALL_ROWS_ID);
    assert!(is_id(&all) && is_all_rows(&all) && is_all_rows("all"));
    assert!(!is_all_rows("allx") && !is_all_rows("k1"));

    let mut kept = book(vec![
        sheet_all_rows("Orders"),
        sheet_view("Orders", "k1", 3),
        sheet_all_rows("March"),
        sheet_view("Orders", "k2", 4),
        sheet_view("March", "k3", 5),
    ]);
    kept.views[2].source.read = Some(Corrections {
        header: Some(4),
        ..Corrections::default()
    });
    kept.front = Some("k3".into());
    assert_eq!(kept.key(), "tycho:views:workbook:book.xlsx");
    assert!(kept.text().starts_with(r#"{"v":2,"kind":"xlsx","#));
    assert_eq!(stored(&kept), Found::Read(kept.clone()));
    // It opens at the view in front's sheet, as that sheet's All rows is
    // read; one with nothing kept is read as found.
    let read_by = Corrections {
        header: Some(4),
        ..Corrections::default()
    };
    assert_eq!(kept.opens_at(), Some(("March".into(), read_by.clone())));
    assert_eq!(kept.read_of(Some("March")), read_by);
    assert_eq!(kept.read_of(Some("Orders")), Corrections::default());
    assert_eq!(kept.read_of(Some("May")), Corrections::default());
    kept.front = None;
    assert_eq!(kept.opens_at().unwrap().0, "Orders");
    // A file that isn't one opens at no sheet.
    assert_eq!(entry(&[]).opens_at(), None);
}

#[test]
fn a_workbooks_entry_out_of_its_form_is_unreadable() {
    for (views, why) in [
        (vec![], "no view"),
        (
            vec![sheet_all_rows("Orders"), sheet_view("March", "k1", 1)],
            "a sheet with no All rows",
        ),
        (
            vec![sheet_view("Orders", "k1", 1), sheet_all_rows("Orders")],
            "All rows after another",
        ),
        (
            vec![sheet_view("Orders", "all", 0)],
            "a file's All rows, of a sheet",
        ),
        (
            vec![
                sheet_all_rows("Orders"),
                sheet_view("Orders", &all_rows_id(Some("March")), 0),
            ],
            "another sheet's All rows",
        ),
    ] {
        assert_eq!(stored(&book(views)), Found::Unreadable, "{why}");
    }
    // At the version before workbooks, and a sheet's view in a file's entry.
    let kept = book(vec![sheet_all_rows("Orders")]);
    let text = kept.text().replacen(r#"{"v":2,"#, r#"{"v":1,"#, 1);
    assert_eq!(read(&kept.key(), &text), Found::Unreadable);
    let mut mixed = entry(&[]);
    mixed.name = "book.xlsx".into();
    mixed.views = vec![sheet_all_rows("Orders")];
    assert_eq!(stored(&mixed), Found::Unreadable);
}

/// An entry of [`NAME`] holding All rows and `views`.
fn entry(views: &[Written]) -> Entry {
    let mut entry = Entry::new(SourceKind::Parquet, NAME, 1_000);
    entry.views.push(view(ALL_ROWS_ID, 0));
    entry.views.extend_from_slice(views);
    entry
}

fn stored(entry: &Entry) -> Found<Entry> {
    read(&entry.key(), &entry.text())
}

/// A view whose text is `bytes` long, by a long name in its order.
fn sized(id: &str, bytes: usize) -> Written {
    let mut written = view(id, 1);
    written.order = vec![String::new()];
    let bare = written.text().len();
    written.order = vec!["x".repeat(bytes - bare)];
    assert_eq!(written.text().len(), bytes);
    written
}

#[test]
fn an_entry_is_written_and_read_back() {
    let mut kept = entry(&[
        Written {
            name: Some("Heavy ones".into()),
            renamed: true,
            by: Some("t1".into()),
            ..view("k1", 7)
        },
        view("k2", 9),
    ]);
    kept.front = Some("k2".into());
    kept.closed = vec![Tombstone {
        id: "k0".into(),
        at: 5,
    }];
    assert_eq!(kept.key(), "tycho:views:device:gcat.parquet");
    assert_eq!(
        kept.text(),
        concat!(
            r#"{"v":1,"kind":"parquet","name":"gcat.parquet","opened":1000,"front":"k2","views":["#,
            r#"{"v":1,"id":"all","at":0,"source":{"kind":"parquet","name":"gcat.parquet"}},"#,
            r#"{"v":1,"name":"Heavy ones","id":"k1","at":7,"by":"t1","renamed":true,"source":{"kind":"parquet","name":"gcat.parquet"}},"#,
            r#"{"v":1,"id":"k2","at":9,"source":{"kind":"parquet","name":"gcat.parquet"}}],"#,
            r#""closed":[{"id":"k0","at":5}]}"#
        )
    );
    assert_eq!(stored(&kept), Found::Read(kept.clone()));
    assert_eq!(kept.in_front(), kept.view("k2"));
    // A file with nothing but All rows, and no view in front named.
    let alone = entry(&[]);
    assert_eq!(
        alone.text(),
        r#"{"v":1,"kind":"parquet","name":"gcat.parquet","opened":1000,"views":[{"v":1,"id":"all","at":0,"source":{"kind":"parquet","name":"gcat.parquet"}}]}"#
    );
    assert_eq!(stored(&alone), Found::Read(alone.clone()));
    assert_eq!(alone.in_front(), alone.view(ALL_ROWS_ID));
}

#[test]
fn where_a_file_came_from_is_part_of_its_key() {
    assert_eq!(
        key(SourceKind::Sample, NAME),
        "tycho:views:sample:gcat.parquet"
    );
    assert_eq!(key(SourceKind::Url, NAME), "tycho:views:url:gcat.parquet");
    // A Parquet file, a CSV, and a JSON Lines file from the device are
    // told apart by their names alone.
    assert_eq!(
        key(SourceKind::Parquet, "orders"),
        key(SourceKind::Csv, "orders")
    );
    assert_eq!(
        key(SourceKind::Jsonl, "orders"),
        key(SourceKind::Csv, "orders")
    );
    // A name is whole in its key, whatever it holds.
    assert_eq!(
        key(SourceKind::Csv, "a:b url:c.csv"),
        "tycho:views:device:a:b url:c.csv"
    );
    // An entry is read only under the key its own name and kind make: the
    // sample's text under the device's key is nobody's.
    let kept = entry(&[]);
    assert_eq!(
        read(&key(SourceKind::Sample, NAME), &kept.text()),
        Found::Unreadable
    );
    assert_eq!(
        read(&key(SourceKind::Parquet, "other.parquet"), &kept.text()),
        Found::Unreadable
    );
    // And every view in it is that file's: its name, and where it's from.
    for (from, to) in [
        (
            r#""id":"k1","at":1,"source":{"kind":"parquet","name":"gcat.parquet"}"#,
            r#""id":"k1","at":1,"source":{"kind":"parquet","name":"b.parquet"}"#,
        ),
        (
            r#""id":"k1","at":1,"source":{"kind":"parquet","name":"gcat.parquet"}"#,
            r#""id":"k1","at":1,"source":{"kind":"url","name":"gcat.parquet"}"#,
        ),
    ] {
        let kept = entry(&[view("k1", 1)]);
        let text = kept.text().replace(from, to);
        assert_ne!(text, kept.text());
        assert_eq!(read(&kept.key(), &text), Found::Unreadable, "{text}");
    }
    // A CSV's view in an entry last written over the Parquet of its name.
    let text = entry(&[view("k1", 1)]).text().replace(
        r#""id":"k1","at":1,"source":{"kind":"parquet""#,
        r#""id":"k1","at":1,"source":{"kind":"csv""#,
    );
    assert!(matches!(read(&entry(&[]).key(), &text), Found::Read(_)));
}

#[test]
fn what_isnt_an_entry_is_unreadable() {
    let kept = entry(&[view("k1", 1)]);
    let key = kept.key();
    let text = kept.text();
    assert!(matches!(read(&key, &text), Found::Read(_)));
    for (what, changed) in [
        ("not JSON", text[..text.len() - 1].to_owned()),
        ("no version", text.replacen(r#""v":1,"#, "", 1)),
        ("a version of 0", text.replacen(r#""v":1,"#, r#""v":0,"#, 1)),
        (
            "a field no entry has",
            text.replacen(r#""v":1,"#, r#""v":1,"export":"csv","#, 1),
        ),
        (
            "no views",
            text.replace(r#""views":["#, r#""views":[],"x":["#),
        ),
        (
            "a view with a field no state has",
            text.replace(r#""id":"k1","#, r#""id":"k1","sql":"x","#),
        ),
        ("a view with no id", text.replace(r#""id":"k1","#, "")),
        ("a view with no time", text.replace(r#""at":1,"#, "")),
        (
            "an id twice",
            text.replace(r#""id":"k1","#, r#""id":"all","#),
        ),
        (
            "All rows not first",
            text.replacen(r#""id":"all","#, r#""id":"k9","#, 1),
        ),
        (
            "a front that is no id",
            text.replacen(r#""views""#, r#""front":"k 1","views""#, 1),
        ),
        (
            "a tombstone that is no id",
            text.replacen(r#""views""#, r#""closed":[{"id":"","at":1}],"views""#, 1),
        ),
        // A time past any clock: no later change could be later.
        (
            "a view's time past 2^53",
            text.replace(r#""at":1,"#, r#""at":9007199254740993,"#),
        ),
        (
            "a view's time at u64's end",
            text.replace(r#""at":1,"#, r#""at":18446744073709551615,"#),
        ),
        (
            "an opening past 2^53",
            text.replace(r#""opened":1000"#, r#""opened":18446744073709551615"#),
        ),
        (
            "a tombstone's time past 2^53",
            text.replacen(
                r#""views""#,
                r#""closed":[{"id":"k","at":9007199254740993}],"views""#,
                1,
            ),
        ),
        (
            "a tombstone with a field of its own",
            text.replacen(
                r#""views""#,
                r#""closed":[{"id":"k","at":1,"x":1}],"views""#,
                1,
            ),
        ),
    ] {
        assert_ne!(changed, text, "{what}");
        assert_eq!(read(&key, &changed), Found::Unreadable, "{what}: {changed}");
    }
    // 2^53 itself is read.
    let edge = text.replace(r#""at":1,"#, r#""at":9007199254740992,"#);
    assert!(matches!(read(&key, &edge), Found::Read(_)));
    // So is an opening then, and a tombstone's time.
    let mut last = kept.clone();
    last.opened = AT_MOST;
    last.closed = vec![Tombstone {
        id: "k".into(),
        at: AT_MOST,
    }];
    assert_eq!(stored(&last), Found::Read(last));
    // No file's name holds `/`, and none is empty.
    for name in ["a/b.parquet", ""] {
        let mut kept = entry(&[]);
        kept.name = name.into();
        kept.views[0].source.name = name.into();
        assert_eq!(stored(&kept), Found::Unreadable, "{name}");
        // Its own name says so, whatever its views are: one a later
        // version's doesn't make it an entry to leave as it is.
        let newer = kept.text().replace(r#"[{"v":1,"#, r#"[{"v":3,"#);
        assert_ne!(newer, kept.text());
        assert_eq!(read(&kept.key(), &newer), Found::Unreadable, "{name}");
    }
}

#[test]
fn what_a_writer_that_lost_its_place_leaves_is_tidied() {
    let mut kept = entry(&[view("k1", 1)]);
    kept.front = Some("gone".into());
    kept.closed = vec![
        Tombstone {
            id: "k1".into(),
            at: 9,
        },
        Tombstone {
            id: "k2".into(),
            at: 3,
        },
        Tombstone {
            id: "k2".into(),
            at: 8,
        },
        Tombstone {
            id: ALL_ROWS_ID.into(),
            at: 4,
        },
    ];
    let Found::Read(back) = stored(&kept) else {
        panic!("unread");
    };
    // The front names no view: All rows. A tombstone of an open view goes,
    // and an id closed twice keeps its later time.
    assert_eq!(back.front, None);
    assert_eq!(
        back.closed,
        [Tombstone {
            id: "k2".into(),
            at: 8
        }]
    );
    assert_eq!(back.views, kept.views);
}

#[test]
fn a_tombstone_is_dropped_past_thirty_days_and_past_a_hundred() {
    let day = 24 * 60 * 60 * 1000;
    let now = 100 * day;
    let at = |id: &str, at: u64| Tombstone { id: id.into(), at };
    let mut closed = vec![
        at("old", now - 30 * day - 1),
        at("edge", now - 30 * day),
        at("new", now - 1),
        // A clock set back since: later than now is not old.
        at("ahead", now + day),
    ];
    bound(&mut closed, now);
    assert_eq!(
        closed,
        [
            at("edge", now - 30 * day),
            at("new", now - 1),
            at("ahead", now + day)
        ]
    );

    // A loop that closes 250 views leaves the 100 latest, in one order
    // whichever tab writes them.
    let mut many: Vec<Tombstone> = (0..250).map(|n| at(&format!("k{n}"), now - n)).collect();
    let mut again = many.clone();
    again.reverse();
    bound(&mut many, now);
    bound(&mut again, now);
    assert_eq!(many.len(), TOMBSTONES_MOST);
    assert_eq!(many, again);
    assert_eq!(many.first(), Some(&at("k99", now - 99)));
    assert_eq!(many.last(), Some(&at("k0", now)));
    // A hundred are under 2% of an entry.
    let mut kept = entry(&[]);
    let bare = kept.size();
    kept.closed = (0..100)
        .map(|n| at(&format!("AbCdEfGhIjKl{n:04}"), 1_797_638_400_000))
        .collect();
    assert!(
        kept.size() - bare < ENTRY_MOST / 50,
        "{}",
        kept.size() - bare
    );
    assert_eq!(stored(&kept), Found::Read(kept));
}

#[test]
fn the_caps_are_a_view_and_an_entry_in_bytes() {
    // A view to the byte, and one byte past.
    let fits = entry(&[sized("k1", VIEW_MOST)]);
    assert_eq!(fits.fits(), Ok(()));
    assert!(matches!(stored(&fits), Found::Read(_)));
    let past = entry(&[view("k0", 1), sized("k1", VIEW_MOST + 1)]);
    assert_eq!(
        past.fits(),
        Err(Past::View {
            id: "k1".into(),
            bytes: VIEW_MOST + 1
        })
    );
    assert_eq!(stored(&past), Found::Unreadable);

    // An entry to the byte, and one past: four views of 60 KiB and a last
    // that fills it.
    let mut views: Vec<Written> = (0..4).map(|n| sized(&format!("k{n}"), 60 * 1024)).collect();
    views.push(view("last", 1));
    let bare = entry(&views).size();
    *views.last_mut().unwrap() = sized("last", ENTRY_MOST - bare + view("last", 1).text().len());
    let full = entry(&views);
    assert_eq!(full.size(), ENTRY_MOST);
    assert_eq!(full.fits(), Ok(()));
    assert!(matches!(stored(&full), Found::Read(_)));
    let mut over = full.clone();
    over.opened *= 10;
    assert_eq!(over.size(), ENTRY_MOST + 1);
    assert_eq!(
        over.fits(),
        Err(Past::Entry {
            bytes: ENTRY_MOST + 1
        })
    );
    assert_eq!(stored(&over), Found::Unreadable);
}

#[test]
fn a_size_is_the_stored_texts_utf8_bytes() {
    let mut kept = entry(&[Written {
        name: Some("météo ≥ 3 🛰".into()),
        ..view("k1", 1)
    }]);
    kept.name = "données.parquet".into();
    for view in &mut kept.views {
        view.source.name.clone_from(&kept.name);
    }
    let text = kept.text();
    assert_eq!(kept.size(), text.len());
    assert!(text.len() > text.chars().count());
    assert!(text.len() > text.encode_utf16().count());
    assert_eq!(stored(&kept), Found::Read(kept));
    // The estimate before the switch is on is the same count, of the entry
    // that would be written: it grows by a view's text and its comma.
    let one = entry(&[]);
    let two = entry(&[view("k1", 1)]);
    assert_eq!(two.size() - one.size(), view("k1", 1).text().len() + 1);
}

#[test]
fn a_view_its_file_didnt_fit_is_carried_as_it_was_written() {
    let mut written = view("k1", 1);
    written.columns = vec![Column {
        name: "payload".into(),
        width: Some(300.0),
        format: None,
        hidden: false,
    }];
    written.sort = Some(crate::filter::SortView {
        column: "payload".into(),
        direction: crate::filter::Direction::Desc,
    });
    // Over a file without the column the view doesn't open…
    assert_eq!(
        written.over(&crate::written::tests::file()),
        Err(Misfit::Missing(vec![("payload".into(), Use::Sort)]))
    );
    // …and its entry holds it whole all the same.
    let kept = entry(&[written.clone()]);
    let Found::Read(back) = stored(&kept) else {
        panic!("unread");
    };
    assert_eq!(back.view("k1"), Some(&written));
}

/// `count` kept files, `file-0.csv` opened longest ago.
fn files(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|n| {
            let name = format!("file-{n}.csv");
            let mut kept = Entry::new(SourceKind::Csv, &name, 1_000 + n as u64);
            kept.views.push(
                read_view(
                    &format!(
                        r#"{{"v":1,"id":"all","at":0,"source":{{"kind":"csv","name":"{name}"}}}}"#
                    ),
                    From::Kept,
                )
                .unwrap(),
            );
            (kept.key(), kept.text())
        })
        .collect()
}

fn listed(stored: &[(String, String)]) -> List {
    list(
        stored
            .iter()
            .map(|(key, text)| (key.as_str(), text.as_str())),
    )
}

#[test]
fn an_entry_that_fails_is_dropped_alone() {
    let mut stored = files(3);
    let good = entry(&[view("k1", 1)]);
    stored.push((good.key(), good.text()));
    stored.push((
        "tycho:views:device:cut.csv".into(),
        stored[0].1[..40].to_owned(),
    ));
    // Another file's text under this key.
    stored.push(("tycho:views:device:moved.csv".into(), stored[1].1.clone()));
    stored.push((SETTINGS_KEY.into(), r#"{"v":1,"density":"compact"}"#.into()));
    // Nothing of Tycho's.
    stored.push(("theme".into(), "dark".into()));
    let list = listed(&stored);
    assert_eq!(
        list.dropped,
        ["tycho:views:device:cut.csv", "tycho:views:device:moved.csv"]
    );
    // The others are back, the last opened first.
    let names: Vec<&str> = list
        .files
        .iter()
        .map(|file| file.entry.name.as_str())
        .collect();
    // (Two opened at one time, by their keys: one order whoever reads.)
    assert_eq!(
        names,
        ["file-2.csv", "file-1.csv", "file-0.csv", "gcat.parquet"]
    );
    assert_eq!(list.file(&good.key()).map(|file| &file.entry), Some(&good));
    assert_eq!(
        list.file(&good.key()).map(|file| file.bytes),
        Some(good.size())
    );
    assert_eq!(
        list.settings,
        Some((
            Settings {
                density: Density::Compact,
                ..Settings::default()
            },
            27
        ))
    );
    assert!(list.newer.is_empty());
    let kept: usize = stored[..4].iter().map(|(_, text)| text.len()).sum();
    assert_eq!(list.bytes(), kept + 27);
    // Unreadable settings are dropped as an entry is, and read as a first
    // visit's.
    let list = listed(&[(SETTINGS_KEY.into(), r#"{"v":1,"density":"cozy"}"#.into())]);
    assert_eq!(
        (list.settings, list.dropped),
        (None, vec![SETTINGS_KEY.to_owned()])
    );
}

#[test]
fn a_later_versions_entry_is_left_as_it_is_and_never_listed() {
    let kept = entry(&[view("k1", 1)]);
    // The entry's own version, with a field this build doesn't know.
    let newer = kept
        .text()
        .replacen(r#""v":1,"#, r#""v":3,"handles":[1],"#, 1);
    assert_eq!(read(&kept.key(), &newer), Found::Newer);
    // A later version's view inside an entry of this version.
    let inside = kept
        .text()
        .replace(r#"{"v":1,"id":"k1","#, r#"{"v":3,"shade":"new","id":"k1","#);
    assert_ne!(inside, kept.text());
    assert_eq!(read(&kept.key(), &inside), Found::Newer);

    let mut stored = files(2);
    stored.push((kept.key(), newer.clone()));
    stored.push((SETTINGS_KEY.into(), r#"{"v":3,"font":"large"}"#.into()));
    // A kind of key a later build added.
    stored.push(("tycho:handles".into(), "[]".into()));
    let list = listed(&stored);
    assert!(list.dropped.is_empty());
    assert_eq!(list.files.len(), 2);
    assert!(list.file(&kept.key()).is_none());
    assert_eq!(list.settings, None);
    let left: Vec<(&str, usize)> = list
        .newer
        .iter()
        .map(|left| (left.key.as_str(), left.bytes))
        .collect();
    assert_eq!(
        left,
        [
            ("tycho:handles", 2),
            (SETTINGS_KEY, 22),
            (kept.key().as_str(), newer.len())
        ]
    );
    // Its bytes are in the total "Forget everything" removes.
    let listed_bytes: usize = stored[..2].iter().map(|(_, text)| text.len()).sum();
    assert_eq!(list.bytes(), listed_bytes + newer.len() + 22 + 2);
    // It doesn't count toward the ten: this build can't say when it was
    // opened.
    assert!(list.room_for("tycho:views:device:new.csv").is_empty());
}

#[test]
fn whether_a_file_is_kept_is_asked_in_one_place() {
    let kept = entry(&[]);
    assert_eq!(keeps(None), Keeps::No);
    assert_eq!(keeps(Some(&stored(&kept))), Keeps::Yes);
    assert_eq!(keeps(Some(&read(&kept.key(), "{"))), Keeps::No);
    // A newer Tycho's: not this build's to bring back, and never to write
    // over, so the switch is held.
    let newer = kept.text().replacen(r#""v":1,"#, r#""v":3,"#, 1);
    assert_eq!(keeps(Some(&read(&kept.key(), &newer))), Keeps::Newer);
}

#[test]
fn the_eleventh_file_forgets_the_one_opened_longest_ago() {
    let new = key(SourceKind::Csv, "new.csv");
    // Nine kept: room.
    assert!(listed(&files(9)).room_for(&new).is_empty());
    // Ten: the one opened longest ago goes, and is said.
    let ten = listed(&files(10));
    let forgotten: Vec<&str> = ten
        .room_for(&new)
        .iter()
        .map(|file| file.entry.name.as_str())
        .collect();
    assert_eq!(forgotten, ["file-0.csv"]);
    assert_eq!(
        forgotten_said("orders_2025.csv"),
        "orders_2025.csv's views were forgotten to make room."
    );
    // A file kept already takes no one's place.
    assert!(ten.room_for(&key(SourceKind::Csv, "file-3.csv")).is_empty());
    // More than ten there (another build's, or written by hand): back to
    // ten with the new one.
    let twelve = listed(&files(12));
    let forgotten: Vec<&str> = twelve
        .room_for(&new)
        .iter()
        .map(|file| file.entry.name.as_str())
        .collect();
    assert_eq!(forgotten, ["file-0.csv", "file-1.csv", "file-2.csv"]);
    // The same file from a URL is another file.
    assert_eq!(ten.room_for(&key(SourceKind::Url, "file-3.csv")).len(), 1);
    // A name from storage is cleaned where it's said.
    assert_eq!(
        forgotten_said("a\u{202E}b\u{7}.csv"),
        "ab.csv's views were forgotten to make room."
    );
}

#[test]
fn another_tabs_writes_keep_the_list_as_storage_holds_it() {
    let stored = files(10);
    let mut heard = listed(&stored);
    // A file's entry written again: listed once, its new opening first.
    let mut again = Entry::new(SourceKind::Csv, "file-0.csv", 5_000);
    again.views.push(view_of("file-0.csv"));
    heard.heard(&again.key(), Some(&again.text()));
    assert_eq!(heard.files.len(), 10);
    assert_eq!(heard.files[0].entry.name, "file-0.csv");
    assert_eq!(heard.files[0].bytes, again.text().len());
    // An eleventh file's first write, then the forget it makes room with:
    // a forget for room, where a removal heard with ten is a switch off.
    let mut eleventh = Entry::new(SourceKind::Csv, "new.csv", 6_000);
    eleventh.views.push(view_of("new.csv"));
    let oldest = heard.files.last().unwrap().key.clone();
    assert!(!heard.forgot_for_room(&oldest));
    heard.heard(&eleventh.key(), Some(&eleventh.text()));
    assert!(heard.forgot_for_room(&oldest));
    assert!(!heard.forgot_for_room("tycho:views:device:none.csv"));
    heard.heard(&oldest, None);
    assert_eq!(heard.files.len(), 10);
    assert!(heard.file(&oldest).is_none());
    assert!(!heard.forgot_for_room(&heard.files[3].key.clone()));
    // The settings, a newer Tycho's, and text this build can't read.
    let settings = Settings {
        left: false,
        ..Settings::default()
    };
    heard.heard(SETTINGS_KEY, Some(&settings.text()));
    assert_eq!(
        heard.settings.as_ref().map(|(read, _)| read.left),
        Some(false)
    );
    heard.heard(SETTINGS_KEY, None);
    assert_eq!(heard.settings, None);
    heard.heard("tycho:views:device:later.csv", Some(r#"{"v":99}"#));
    assert_eq!(heard.newer.len(), 1);
    heard.heard("tycho:views:device:later.csv", None);
    assert!(heard.newer.is_empty());
    let first = heard.files[0].key.clone();
    heard.heard(&first, Some("not an entry"));
    assert!(heard.file(&first).is_none());
    assert!(heard.dropped.is_empty());
}

/// All rows of the CSV `name`, as Tycho opens it.
fn view_of(name: &str) -> Written {
    read_view(
        &format!(r#"{{"v":1,"id":"all","at":0,"source":{{"kind":"csv","name":"{name}"}}}}"#),
        From::Kept,
    )
    .unwrap()
}

#[test]
fn the_settings_are_kept_as_a_first_visit_has_them_until_changed() {
    let first = Settings::default();
    assert_eq!(first.text(), r#"{"v":1}"#);
    assert_eq!(Settings::read(&first.text()), Found::Read(first));
    let changed = Settings {
        theme: Some(Theme::Dark),
        density: Density::Compact,
        left: false,
        right: false,
        ..Settings::default()
    };
    assert_eq!(
        changed.text(),
        r#"{"v":1,"theme":"dark","density":"compact","left":false,"right":false}"#
    );
    assert_eq!(Settings::read(&changed.text()), Found::Read(changed));
    assert_eq!(
        Settings::read(r#"{"v":1,"theme":"light","right":false}"#),
        Found::Read(Settings {
            theme: Some(Theme::Light),
            right: false,
            ..Settings::default()
        })
    );
    for text in [
        "",
        "null",
        r#"{"theme":"dark"}"#,
        r#"{"v":1,"theme":"system"}"#,
        r#"{"v":1,"density":"Compact"}"#,
        r#"{"v":1,"left":"no"}"#,
        r#"{"v":1,"views":[]}"#,
    ] {
        assert_eq!(Settings::read(text), Found::Unreadable, "{text}");
    }
    assert_eq!(Settings::read(r#"{"v":2,"theme":"sepia"}"#), Found::Newer);
    // Anything long isn't Tycho's settings.
    let long = format!(r#"{{"v":1,"theme":"dark"{}}}"#, " ".repeat(SETTINGS_MOST));
    assert_eq!(Settings::read(&long), Found::Unreadable);
}
