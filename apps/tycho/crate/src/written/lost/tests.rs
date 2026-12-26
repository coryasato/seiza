//! What stays kept of a view that lost rows: each way it comes back to
//! what it draws since, and each change that ends it.

use super::*;
use crate::filter::Direction;
use crate::written::{From, read};

const VIEW: ViewId = 3;
const OTHER: ViewId = 4;

fn sort(column: &str) -> Option<crate::filter::SortView> {
    Some(crate::filter::SortView {
        column: column.into(),
        direction: Direction::Asc,
    })
}

fn filter(value: &str) -> Filter {
    serde_json::from_str(&format!(
        r#"{{"column":"kind","op":"=","value":"{value}"}}"#
    ))
    .unwrap()
}

fn rows(filters: &[&str], by: Option<&str>) -> Rows {
    Rows {
        filters: filters.iter().map(|value| filter(value)).collect(),
        sort: by.and_then(sort),
    }
}

/// The view written with `rows`, named `name`.
fn named(rows: &Rows, name: &str) -> Written {
    let text = format!(
        r#"{{"v":1,"id":"x","at":5,"name":"{name}","source":{{"kind":"parquet","name":"a.parquet"}}}}"#
    );
    let mut written = read(&text, From::Kept).unwrap();
    written.filters = serde_json::from_str(&serde_json::to_string(&rows.filters).unwrap()).unwrap();
    written.sort = rows.sort.clone();
    written
}

fn written(rows: &Rows) -> Written {
    named(rows, "Big")
}

/// A view that lost its sort by `s`, drawn unsorted since.
fn unsorted() -> LostRows {
    let mut lost = LostRows::default();
    let now = rows(&["A"], None);
    let had = lost
        .kept_rows(VIEW, Lost::Sort(sort("s").unwrap()), &now)
        .expect("a sort lost");
    assert_eq!(had, rows(&["A"], Some("s")));
    lost.lose(VIEW, now.clone(), written(&now), written(&had));
    lost
}

/// What the tab is given of a view drawing `now`.
fn given(lost: &mut LostRows, now: &Rows, rests: bool) -> Written {
    lost.given(VIEW, written(now), rests)
}

#[test]
fn a_view_drawn_as_since_its_loss_is_given_as_it_was() {
    let mut lost = unsorted();
    let (now, had) = (rows(&["A"], None), rows(&["A"], Some("s")));
    assert_eq!(given(&mut lost, &now, true), written(&had));
    assert_eq!(given(&mut lost, &now, false), written(&had));
    // Under the id it's fed by, whatever the record was written under.
    let fresh = Written {
        id: Some("new".into()),
        ..written(&now)
    };
    let answered = lost.given(VIEW, fresh, true);
    assert_eq!(answered.id.as_deref(), Some("new"));
    assert_eq!(answered.sort, had.sort);
    // Another view's is its own.
    assert_eq!(lost.given(OTHER, written(&now), true), written(&now));
    assert_eq!(given(&mut lost, &now, true), written(&had));
}

#[test]
fn a_retry_that_fails_too_loses_nothing() {
    let mut lost = unsorted();
    let (now, had) = (rows(&["A"], None), rows(&["A"], Some("s")));
    // The same sort asked again, written while its copy builds.
    lost.stepped(VIEW, &now, &had);
    assert_eq!(given(&mut lost, &had, false), written(&had));
    assert_eq!(given(&mut lost, &now, true), written(&had));
    // Another sort, the same.
    let other = rows(&["A"], Some("t"));
    lost.stepped(VIEW, &now, &other);
    assert_eq!(given(&mut lost, &other, false), written(&other));
    assert_eq!(given(&mut lost, &now, true), written(&had));
}

#[test]
fn rows_that_land_end_it_but_the_ones_drawn_since() {
    let now = rows(&["A"], None);
    // Built again after DuckDB stopped: the rows drawn since.
    let mut lost = unsorted();
    lost.landed(VIEW, &now);
    lost.landed(OTHER, &rows(&[], None));
    assert_eq!(
        given(&mut lost, &now, true),
        written(&rows(&["A"], Some("s")))
    );
    // Sorted by another column, then cleared: the visitor's own clear.
    lost.landed(VIEW, &rows(&["A"], Some("t")));
    assert_eq!(given(&mut lost, &now, true), written(&now));
}

#[test]
fn a_step_that_asks_for_the_rows_drawn_since_ends_it() {
    let now = rows(&["A"], None);
    let retried = rows(&["A"], Some("s"));
    // A step that changes no rows isn't one, nor another view's.
    let mut lost = unsorted();
    lost.stepped(VIEW, &now, &now);
    lost.stepped(OTHER, &retried, &now);
    assert_eq!(given(&mut lost, &now, true), written(&retried));
    // "Clear the sort" while the sort asked again builds.
    lost.stepped(VIEW, &retried, &now);
    assert_eq!(given(&mut lost, &now, true), written(&now));
}

#[test]
fn a_view_changed_at_rest_is_kept_as_it_is() {
    let now = rows(&["A"], None);
    let mut lost = unsorted();
    let renamed = named(&now, "Small");
    assert_eq!(lost.given(VIEW, renamed.clone(), true), renamed);
    // Named back, it is the view without its sort.
    assert_eq!(given(&mut lost, &now, true), written(&now));
}

#[test]
fn a_kept_version_loses_its_rows_only_while_they_wait_on_it() {
    let had = rows(&["A"], Some("s"));
    let every = rows(&[], None);
    let mut lost = LostRows::default();
    lost.comes(VIEW, 7, &had);
    lost.heard(OTHER, |_| false);
    lost.heard(VIEW, |entry| entry == 7);
    // Refused by its name, or stopped with none.
    for to in [Some(7), None] {
        assert_eq!(
            lost.kept_rows(VIEW, Lost::Back(to), &every),
            Some(had.clone())
        );
    }
    // Another entry's going back, or another view's, is the visitor's.
    assert_eq!(lost.kept_rows(VIEW, Lost::Back(Some(6)), &every), None);
    assert_eq!(lost.kept_rows(OTHER, Lost::Back(None), &every), None);
    lost.heard(VIEW, |_| false);
    assert_eq!(lost.kept_rows(VIEW, Lost::Back(Some(7)), &every), None);
}

#[test]
fn a_kept_version_loses_the_filters_a_correction_dropped() {
    let every = rows(&[], None);
    let mut lost = LostRows::default();
    lost.comes(VIEW, 7, &rows(&["A", "B"], Some("s")));
    lost.reread(OTHER, &[filter("A")]);
    lost.reread(VIEW, &[filter("B")]);
    assert_eq!(
        lost.kept_rows(VIEW, Lost::Back(None), &every),
        Some(rows(&["A"], Some("s")))
    );
}

#[test]
fn another_version_given_or_nothing_kept_ends_it() {
    let now = rows(&["A"], None);
    let mut lost = unsorted();
    lost.comes(OTHER, 8, &now);
    lost.comes(VIEW, 9, &now);
    assert_eq!(given(&mut lost, &now, true), written(&now));
    // Given again, the later version is the one that waits.
    lost.comes(VIEW, 10, &rows(&["C"], None));
    assert_eq!(lost.kept_rows(VIEW, Lost::Back(Some(9)), &now), None);
    assert!(lost.kept_rows(OTHER, Lost::Back(Some(8)), &now).is_some());

    let mut lost = unsorted();
    lost.clear();
    assert_eq!(given(&mut lost, &now, true), written(&now));
}
