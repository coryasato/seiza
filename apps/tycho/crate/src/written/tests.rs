//! The written form's cases: every kind of view written and read back
//! over the same file, the check against another file with its words, and
//! each refusal of text from outside. How it rides an address is
//! `address/tests.rs`; the model over generated states, `model.rs`.

use seiza_duckdb::sql::ColumnInfo;

use super::*;
use crate::filter::{Direction, Op, Value, Values};
use crate::group::{Across, ValuesRead};
use crate::views::{ALL_ROWS, Views};

/// A table at or over the phone breakpoint, and one under it.
const WIDE: f32 = 1200.0;

/// A page whose table is all its width: a phone's under the breakpoint.
fn room(table: f32) -> crate::view::Room {
    crate::view::Room {
        table,
        phone: table < crate::view::NARROW_TABLE,
    }
}
const NARROW: f32 = 390.0;

fn column(name: &str, data_type: &str) -> ColumnInfo {
    ColumnInfo::new(name, data_type)
}

pub(super) fn file() -> Vec<ColumnInfo> {
    vec![
        column("id", "BIGINT"),
        column("name", "VARCHAR"),
        column("country", "VARCHAR"),
        column("orbit", "VARCHAR"),
        column("mass", "DOUBLE"),
        column("launched", "DATE"),
        column("active", "BOOLEAN"),
    ]
}

fn at(name: &str) -> usize {
    file().iter().position(|info| info.name == name).unwrap()
}

pub(super) fn source() -> SourceView {
    SourceView {
        kind: SourceKind::Parquet,
        name: "gcat.parquet".into(),
        rows: 71_413,
        read: None,
        sheet: None,
    }
}

fn filter(column: &str, op: Op, value: Values) -> Filter {
    Filter {
        column: column.into(),
        period: None,
        op,
        value,
    }
}

fn number(value: i64) -> Value {
    Value::Number(value.into())
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn plain() -> Controller {
    Controller::of_file(source(), &file())
}

/// A view's name as the list holds one made from `base`.
fn named(base: &str) -> Name {
    let mut views = Views::new(());
    let id = views
        .add(base, crate::views::Kind::Rows, ALL_ROWS, ())
        .unwrap();
    views.get(id).unwrap().name.clone()
}

/// What a pivot's values' read answers with.
fn orbits() -> ValuesRead {
    ValuesRead {
        values: vec![("LEO".into(), 900), ("GEO".into(), 80), ("MEO".into(), 20)],
        nulls: 3,
        of: 3,
        groups: 40,
    }
}

/// A pivot's view as the workbench opens one: its keys and its count,
/// fitted to its table, then its spread columns once `read` is in.
fn pivot_opened(
    mut grouping: Grouping,
    file: &[ColumnInfo],
    width: f32,
    read: &ValuesRead,
) -> Controller {
    let columns = grouping.columns(file).unwrap();
    let mut view = Controller::made_of(source(), &columns, Of::Grouping(grouping.clone()));
    view.fit_to_table(room(width));
    spread(&mut view, &mut grouping, file, read);
    view
}

/// The values' read lands in `view`, a pivot's.
fn spread(view: &mut Controller, grouping: &mut Grouping, file: &[ColumnInfo], read: &ValuesRead) {
    let across = grouping.across.as_mut().unwrap();
    let spread_column = file
        .iter()
        .find(|info| info.name == across.column)
        .unwrap()
        .clone();
    across.take(read, &spread_column);
    let columns = grouping.columns(file).unwrap();
    let labels = grouping.labels(file).unwrap();
    assert!(view.spread(&columns, labels, grouping.clone()));
}

fn by_country_across_orbit() -> Grouping {
    Grouping {
        across: Some(Across::new("orbit", None)),
        ..Grouping::new(vec![Key::column("country")], Vec::new(), Vec::new())
    }
}

/// `written` opened over `file` as the workbench will open one: made,
/// fitted where it's a pivot, settled, and for a pivot its values read
/// and settled once more.
fn opened(
    written: &Written,
    file: &[ColumnInfo],
    width: f32,
    read: &ValuesRead,
) -> Result<Controller, Misfit> {
    let opening = written.over(file)?;
    let mut view = opening.made(source());
    if opening.is_pivot() {
        view.fit_to_table(room(width));
    }
    opening.settle(&mut view)?;
    if let Some(Of::Grouping(grouping)) = &opening.of
        && opening.is_pivot()
    {
        let mut grouping = grouping.clone();
        spread(&mut view, &mut grouping, file, read);
        opening.settle_spread(&mut view)?;
    }
    Ok(view)
}

/// `view` written as a link's, read as one, and opened over the same
/// file: the text it was written as, and the view it reads back to.
fn round_trip(view: &Controller, width: f32) -> (String, Controller) {
    let written = Written::linked(view, None);
    let text = written.text();
    let read = read(&text, From::Link).unwrap_or_else(|why| panic!("{why:?}: {text}"));
    assert_eq!(read, written, "{text}");
    let back = opened(&read, &file(), width, &orbits()).unwrap_or_else(|why| panic!("{why}"));
    (text, back)
}

#[track_caller]
fn reads_back(view: &Controller) -> String {
    let (text, back) = round_trip(view, WIDE);
    assert_eq!(back, *view, "{text}");
    assert!(back.drawn_alike(view), "{text}");
    text
}

#[test]
fn every_kind_of_view_reads_back_as_it_was() {
    // Plain: nothing of the file is in it, whatever its width.
    assert_eq!(
        reads_back(&plain()),
        r#"{"v":1,"source":{"kind":"parquet","name":"gcat.parquet"}}"#
    );

    let mut filtered = plain();
    for f in [
        filter("mass", Op::Ge, Values::One(number(90))),
        filter(
            "orbit",
            Op::In,
            Values::Many(vec![text("LEO"), Value::Null, text("GEO")]),
        ),
        filter("name", Op::IsNull, Values::None),
        filter("active", Op::Eq, Values::One(Value::Bool(true))),
        filter(
            "launched",
            Op::Between,
            Values::Many(vec![text("2020-01-01"), text("2023-06-30")]),
        ),
    ] {
        assert_eq!(filtered.add_filter(f), Ok(true));
    }
    let text_of = reads_back(&filtered);
    assert!(text_of.contains(r#""filters":[{"column":"mass","op":">=","value":90}"#));
    assert!(!text_of.contains("columns"), "{text_of}");

    // "Show rows" of a group or of a pivot's cell: the file's rows under
    // its keys' filters, a period's among them (`Grouping::group_rows`).
    let by_year = Grouping::new(
        vec![Key::by("launched", Period::Year), Key::column("orbit")],
        Vec::new(),
        vec![filter("active", Op::Eq, Values::One(Value::Bool(true)))],
    );
    let mut shown = plain();
    for f in by_year
        .group_rows(&[Some(text("2023-01-01")), None])
        .unwrap()
    {
        shown.add_filter(f).unwrap();
    }
    let text_of = reads_back(&shown);
    assert!(
        text_of.contains(r#"{"column":"launched","period":"year","op":"=","value":"2023-01-01"}"#),
        "{text_of}"
    );
    assert!(
        text_of.contains(r#"{"column":"orbit","op":"is null"}"#),
        "{text_of}"
    );

    let mut sorted = plain();
    sorted.set_sort(Some((at("mass"), Direction::Desc)));
    assert!(reads_back(&sorted).ends_with(r#""sort":{"column":"mass","direction":"desc"}}"#));

    let mut hidden = plain();
    hidden.hide(at("country")).unwrap();
    hidden.hide(at("active")).unwrap();
    assert!(reads_back(&hidden).contains(
        r#""columns":[{"name":"country","hidden":true},{"name":"active","hidden":true}]"#
    ));

    // A column dragged to the front is its own name; one dragged back is
    // the columns it passed, and nothing pinned is said as none.
    let mut front = plain();
    front.set_order(&[at("mass")], 0);
    assert!(reads_back(&front).contains(r#""order":["mass"],"pinned":0"#));
    let mut back = plain();
    back.set_order(&[at("name"), at("country"), at("orbit")], 0);
    assert_eq!(back.order(), [1, 2, 3, 0, 4, 5, 6]);
    assert!(reads_back(&back).contains(r#""order":["name","country","orbit"],"pinned":0"#));
    let mut last = plain();
    last.set_order(&[1, 2, 3, 4, 5, 6], 0);
    assert_eq!(last.order(), [1, 2, 3, 4, 5, 6, 0]);
    reads_back(&last);

    // A pin names what it pins, even where nothing moved.
    let mut first_pinned = plain();
    first_pinned.pin(at("id")).unwrap();
    assert!(reads_back(&first_pinned).contains(r#""order":["id"],"pinned":1"#));
    let mut pinned = plain();
    pinned.pin(at("mass")).unwrap();
    pinned.pin(at("name")).unwrap();
    assert!(reads_back(&pinned).contains(r#""order":["mass","name"],"pinned":2"#));

    let mut formatted = plain();
    formatted.set_column(at("name"), Some(240.0), None, false);
    formatted.set_column(
        at("mass"),
        Some(88.5),
        Some(Format {
            decimals: Some(2),
            grouping: true,
            always_sign: true,
            suffix: Some(SUFFIX.into()),
        }),
        false,
    );
    assert!(reads_back(&formatted).contains(
        r#"{"name":"mass","width":88.5,"format":{"decimals":2,"always_sign":true,"grouping":true,"suffix":"%"}}"#
    ));

    // Everything at once.
    let mut all = filtered.clone();
    all.set_sort(Some((at("launched"), Direction::Asc)));
    all.hide(at("active")).unwrap();
    all.set_column(at("orbit"), Some(64.0), None, false);
    all.pin(at("orbit")).unwrap();
    reads_back(&all);
}

#[test]
fn a_grouped_view_writes_its_grouping_and_nothing_tycho_set() {
    let made_with = vec![filter("active", Op::Eq, Values::One(Value::Bool(true)))];
    let grouping = Grouping::new(
        vec![Key::by("launched", Period::Year), Key::column("orbit")],
        vec![Summary::Sum("mass".into()), Summary::Count],
        made_with,
    );
    let columns = grouping.columns(&file()).unwrap();
    let grouped = Controller::made_of(source(), &columns, Of::Grouping(grouping.clone()));
    // Its count's and its share's formats and its sort are how it opens:
    // the sort is written as today, the formats aren't.
    let written = reads_back(&grouped);
    assert_eq!(
        written,
        r#"{"v":1,"source":{"kind":"parquet","name":"gcat.parquet"},"sort":{"column":"count","direction":"desc"},"of":{"grouping":{"keys":[{"column":"launched","period":"year"},{"column":"orbit"}],"summaries":["sum(mass)","count"],"filters":[{"column":"active","op":"=","value":true}]}}}"#
    );

    // What the visitor did since: a filter and the sort on the grouped
    // table's own columns, a width, a column hidden, the sort cleared.
    let mut arranged = grouped.clone();
    assert_eq!(
        arranged.add_filter(filter("count", Op::Gt, Values::One(number(5)))),
        Ok(true)
    );
    let sum = columns
        .iter()
        .position(|info| info.name == "sum(mass)")
        .unwrap();
    arranged.set_sort(Some((sum, Direction::Asc)));
    arranged.set_column(sum, Some(140.0), None, false);
    arranged.hide(2).unwrap();
    reads_back(&arranged);
    let mut unsorted = grouped.clone();
    unsorted.set_sort(None);
    assert!(!reads_back(&unsorted).contains("sort"));

    // "Show all rows": the file's columns, the grouping, and the grouped
    // view's own filters.
    let all = Controller::made_of(
        source(),
        &file(),
        Of::AllRows {
            grouping: grouping.clone(),
            filters: vec![filter("count", Op::Gt, Values::One(number(5)))].into(),
        },
    );
    let mut all_arranged = all.clone();
    all_arranged
        .add_filter(filter("mass", Op::Lt, Values::One(number(500))))
        .unwrap();
    all_arranged.set_sort(Some((at("id"), Direction::Asc)));
    reads_back(&all);
    assert!(reads_back(&all_arranged).contains(r#""of":{"allRows":{"grouping":{"keys""#));

    // `duplicates`: a grouping with no share and its own filter on the
    // count, written as the filter it is.
    let (grouping, repeated) =
        crate::group::duplicates(&["name".into(), "launched".into()], Filters::new(), &file())
            .unwrap();
    let columns = grouping.columns(&file()).unwrap();
    let mut duplicates = Controller::made_of(source(), &columns, Of::Grouping(grouping));
    duplicates.add_filter(repeated).unwrap();
    let written = reads_back(&duplicates);
    assert!(written.contains(r#""share":false"#), "{written}");
    assert!(written.contains(r#""filters":[{"column":"count","op":">","value":1}]"#));
}

#[test]
fn a_pivot_writes_its_column_and_reads_its_values_again() {
    let pivot = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    assert_eq!(
        pivot.columns().len(),
        6,
        "country, count, LEO, GEO, MEO, NULL"
    );
    // As it opened: the fitted widths, the count formats, and the pin are
    // Tycho's, so a pivot weighs what its grouping does, and none of the
    // file's values is in it.
    assert_eq!(
        reads_back(&pivot),
        r#"{"v":1,"source":{"kind":"parquet","name":"gcat.parquet"},"sort":{"column":"count","direction":"desc"},"of":{"grouping":{"keys":[{"column":"country"}],"across":{"column":"orbit"}}}}"#
    );

    // The visitor's own: a spread column widened, one hidden, the count
    // unpinned, a filter and the sort on a spread column, the shade off.
    let mut arranged = pivot.clone();
    let geo = arranged
        .columns()
        .iter()
        .position(|info| info.name == "GEO")
        .unwrap();
    arranged.set_column(geo, Some(180.0), None, false);
    arranged.hide(geo + 1).unwrap();
    arranged.unpin(1).unwrap();
    arranged
        .add_filter(filter("LEO", Op::Gt, Values::One(number(10))))
        .unwrap();
    arranged.set_sort(Some((geo, Direction::Desc)));
    arranged.set_shade(Shade::None);
    let written = reads_back(&arranged);
    assert!(
        written.contains(r#""order":["country"],"pinned":1"#),
        "{written}"
    );
    assert!(written.contains(r#""shade":"none""#), "{written}");

    // Written at a phone and opened at a wide table, it opens as a wide
    // one does: the key's width and the count's pin are each table's own.
    let narrow = pivot_opened(by_country_across_orbit(), &file(), NARROW, &orbits());
    assert_ne!(narrow, pivot);
    let (text, wide) = round_trip(&narrow, WIDE);
    assert!(
        !text.contains("order") && !text.contains("columns"),
        "{text}"
    );
    assert_eq!(wide, pivot);
    assert_eq!(round_trip(&narrow, NARROW).1, narrow);

    // A pivot by a period, its value a sum.
    let by_year = Grouping {
        across: Some(Across::new("launched", Some(Period::Year))),
        ..Grouping::new(
            vec![Key::column("orbit")],
            vec![Summary::Sum("mass".into())],
            Vec::new(),
        )
    };
    let years = ValuesRead {
        values: vec![("2023-01-01".into(), 50), ("2022-01-01".into(), 40)],
        nulls: 0,
        of: 2,
        groups: 3,
    };
    let view = pivot_opened(by_year, &file(), WIDE, &years);
    let written = Written::linked(&view, None);
    assert_eq!(opened(&written, &file(), WIDE, &years).unwrap(), view);
}

#[test]
fn a_pivot_written_before_its_odd_labels_were_quoted_keeps_its_settings() {
    let read = ValuesRead {
        values: vec![("LEO".into(), 500), ("GEO ".into(), 400)],
        nulls: 0,
        of: 2,
        groups: 40,
    };
    let mut pivot = pivot_opened(by_country_across_orbit(), &file(), WIDE, &read);
    let odd = pivot
        .columns()
        .iter()
        .position(|info| info.name == "\"GEO \"")
        .unwrap();
    pivot.set_column(odd, Some(180.0), None, false);
    pivot
        .add_filter(filter("\"GEO \"", Op::Gt, Values::One(number(1))))
        .unwrap();
    pivot.set_sort(Some((odd, Direction::Desc)));
    let now = Written::linked(&pivot, None);
    let text = serde_json::to_string(&now).unwrap();
    let before = text.replace("\\\"GEO \\\"", "GEO ");
    assert_ne!(before, text);
    let before: Written = serde_json::from_str(&before).unwrap();
    assert_eq!(opened(&before, &file(), WIDE, &read).unwrap(), pivot);
}

#[test]
fn a_pivots_settings_are_matched_by_label_after_its_values_are_read() {
    let mut pivot = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    let geo = pivot
        .columns()
        .iter()
        .position(|info| info.name == "GEO")
        .unwrap();
    pivot.set_column(geo, Some(180.0), None, false);
    let widened = Written::linked(&pivot, None);

    // Before its values are read, a setting that names a spread column
    // waits: the view opens with its keys and its count.
    let opening = widened.over(&file()).unwrap();
    assert!(opening.is_pivot());
    let mut view = opening.made(source());
    view.fit_to_table(room(WIDE));
    assert_eq!(opening.settle(&mut view), Ok(()));
    assert_eq!(view.columns().len(), 2);

    // This month's file has other orbits: the width follows its label to
    // where it is now, and is dropped where the label is gone.
    let moved = ValuesRead {
        values: vec![("GEO".into(), 500), ("LEO".into(), 400)],
        nulls: 0,
        of: 2,
        groups: 40,
    };
    let view = opened(&widened, &file(), WIDE, &moved).unwrap();
    assert_eq!(view.columns()[2].name, "GEO");
    assert_eq!(view.width(2), Some(180.0));
    let gone = ValuesRead {
        values: vec![("LEO".into(), 400), ("SSO".into(), 300)],
        nulls: 0,
        of: 2,
        groups: 40,
    };
    let view = opened(&widened, &file(), WIDE, &gone).unwrap();
    assert!(view.columns().iter().all(|info| info.name != "GEO"));
    assert_eq!(
        view,
        pivot_opened(by_country_across_orbit(), &file(), WIDE, &gone)
    );

    // A filter or the sort on a label that's gone chooses or orders the
    // rows: the view isn't opened, and the column is named.
    let mut filtered = pivot.clone();
    filtered
        .add_filter(filter("GEO", Op::Gt, Values::One(number(1))))
        .unwrap();
    let why = opened(&Written::linked(&filtered, None), &file(), WIDE, &gone).unwrap_err();
    assert_eq!(
        why,
        Misfit::Gone {
            column: "GEO".into(),
            by: Use::Filter
        }
    );
    assert_eq!(
        why.to_string(),
        r#"The view filters by "GEO", a column its grouping doesn't have over this file."#
    );
    let mut sorted = pivot.clone();
    sorted.set_sort(Some((geo, Direction::Asc)));
    let why = opened(&Written::linked(&sorted, None), &file(), WIDE, &gone).unwrap_err();
    assert_eq!(
        why.to_string(),
        r#"The view sorts by "GEO", a column its grouping doesn't have over this file."#
    );
}

#[test]
fn a_kept_view_holds_its_id_its_time_and_what_its_name_is() {
    let mut views = Views::new(());
    let id = views
        .add("orbit = LEO", crate::views::Kind::Rows, ALL_ROWS, ())
        .unwrap();
    views.mark_of_values(id);
    let again = views
        .add("orbit = LEO", crate::views::Kind::Rows, ALL_ROWS, ())
        .unwrap();
    views.rename(again, "  Heavy ones  ").unwrap();

    let mut view = plain();
    view.add_filter(filter("orbit", Op::Eq, Values::One(text("LEO"))))
        .unwrap();
    let of_values = &views.get(id).unwrap().name;
    let written = Written::kept(&view, of_values, "k7-2", 1_797_638_400_000);
    assert_eq!(
        written.text(),
        r#"{"v":1,"name":"orbit = LEO","id":"k7-2","at":1797638400000,"of_values":true,"source":{"kind":"parquet","name":"gcat.parquet"},"filters":[{"column":"orbit","op":"=","value":"LEO"}]}"#
    );
    let back = read(&written.text(), From::Kept).unwrap();
    assert_eq!(back, written);
    let name = back.name(From::Kept).unwrap();
    assert_eq!(
        (name.text(), name.renamed(), name.of_values()),
        ("orbit = LEO".into(), false, true)
    );

    let renamed = Written::kept(&view, &views.get(again).unwrap().name, "k7-3", 5);
    let name = read(&renamed.text(), From::Kept)
        .unwrap()
        .name(From::Kept)
        .unwrap();
    assert_eq!(
        (name.text(), name.renamed(), name.of_values()),
        ("Heavy ones".into(), true, false)
    );

    // A link holds the name alone, read as made of the file's values:
    // text from outside, which the plain context leaves out.
    let linked = Written::linked(&view, Some(&views.get(again).unwrap().name));
    assert!(!linked.text().contains("renamed"));
    let name = read(&linked.text(), From::Link)
        .unwrap()
        .name(From::Link)
        .unwrap();
    assert_eq!(
        (name.text(), name.renamed(), name.of_values()),
        ("Heavy ones".into(), false, true)
    );
    // A name met again is numbered by the list, the number in the text.
    assert_eq!(named("by orbit").text(), "by orbit");
    assert_eq!(
        read(&Written::linked(&view, None).text(), From::Link)
            .unwrap()
            .name(From::Link),
        None
    );

    // What only a kept view has refuses a link, and a kept view without
    // its id or its time, or with an id that isn't one, is none.
    for (text, from) in [
        (written.text(), From::Link),
        (linked.text(), From::Kept),
        (written.text().replace(r#""id":"k7-2","#, ""), From::Kept),
        (
            written.text().replace(r#""at":1797638400000,"#, ""),
            From::Kept,
        ),
        (written.text().replace("k7-2", "k7 2"), From::Kept),
        (written.text().replace("k7-2", ""), From::Kept),
        (written.text().replace("k7-2", &"k".repeat(41)), From::Kept),
        (
            linked
                .text()
                .replace(r#""v":1,"#, r#""v":1,"renamed":true,"#),
            From::Link,
        ),
        // Its id alone, and its time alone.
        (
            linked.text().replace(r#""v":1,"#, r#""v":1,"id":"k7-2","#),
            From::Link,
        ),
        (
            linked.text().replace(r#""v":1,"#, r#""v":1,"at":5,"#),
            From::Link,
        ),
        // The tab that changed it last is a kept view's alone, and an id.
        (
            linked.text().replace(r#""v":1,"#, r#""v":1,"by":"t1","#),
            From::Link,
        ),
        (
            written.text().replace(r#""at":"#, r#""by":"t 1","at":"#),
            From::Kept,
        ),
    ] {
        assert_eq!(
            read(&text, from),
            Err(Unread::Unreadable(Why::Stamp)),
            "{text}"
        );
    }
}

#[test]
fn a_kept_view_says_which_tab_changed_it_last() {
    let written = Written {
        by: Some("t1".into()),
        ..Written::kept(&plain(), &named("a"), "k1", 7)
    };
    assert_eq!(
        written.text(),
        r#"{"v":1,"name":"a","id":"k1","at":7,"by":"t1","source":{"kind":"parquet","name":"gcat.parquet"}}"#
    );
    assert_eq!(read(&written.text(), From::Kept), Ok(written));
}

/// A view with a filter on `mass`, sorted by `launched`, `orbit` widened
/// and moved to the front, `active` hidden.
fn checked() -> Written {
    let mut view = plain();
    view.add_filter(filter("mass", Op::Ge, Values::One(number(90))))
        .unwrap();
    view.set_sort(Some((at("launched"), Direction::Desc)));
    view.set_column(at("orbit"), Some(64.0), None, false);
    view.set_order(&[at("orbit")], 0);
    view.hide(at("active")).unwrap();
    Written::linked(&view, None)
}

fn names(view: &Controller) -> Vec<&str> {
    view.order()
        .iter()
        .map(|&index| view.columns()[index].name.as_str())
        .collect()
}

#[test]
fn a_view_opens_over_any_file_with_the_columns_it_needs() {
    let written = checked();
    let open = |file: &[ColumnInfo]| opened(&written, file, WIDE, &orbits());

    // More columns, at the end and in the middle: each lands where its
    // file has it, after the named run.
    let mut more = file();
    more.insert(2, column("operator", "VARCHAR"));
    more.push(column("notes", "VARCHAR"));
    let view = open(&more).unwrap();
    assert_eq!(
        names(&view),
        [
            "orbit", "id", "name", "operator", "country", "mass", "launched", "active", "notes"
        ]
    );
    assert_eq!(view.filters().len(), 1);
    assert_eq!(view.sort(), Some((6, Direction::Desc)));
    assert_eq!(view.width(4), Some(64.0));
    assert!(view.is_hidden(7));

    // Fewer: a column the view never named, and ones it named only for a
    // width, a place, or hiding, are dropped without a word.
    let fewer: Vec<ColumnInfo> = file()
        .into_iter()
        .filter(|info| !["country", "orbit", "active"].contains(&info.name.as_str()))
        .collect();
    let view = open(&fewer).unwrap();
    assert_eq!(names(&view), ["id", "name", "mass", "launched"]);
    assert_eq!(view.shown(), 4);
    assert!((0..4).all(|index| view.width(index).is_none()));
    assert_eq!(view.filters().len(), 1);

    // The same columns in another order: found by name.
    let mut reversed = file();
    reversed.reverse();
    let view = open(&reversed).unwrap();
    assert_eq!(
        names(&view),
        [
            "orbit", "active", "launched", "mass", "country", "name", "id"
        ]
    );
    assert_eq!(view.sort(), Some((1, Direction::Desc)));
    assert!(view.is_hidden(0));

    // A column it filters or sorts by gone: every one named, before
    // anything else is checked, and nothing opened.
    let without = |gone: &[&str]| -> Vec<ColumnInfo> {
        file()
            .into_iter()
            .filter(|info| !gone.contains(&info.name.as_str()))
            .collect()
    };
    let why = open(&without(&["mass"])).unwrap_err();
    assert_eq!(why, Misfit::Missing(vec![("mass".into(), Use::Filter)]));
    assert_eq!(
        format!("{why} {OPEN_AS_ALL_ROWS}"),
        r#"This file doesn't have the column "mass", which the view filters by. It's open as All rows."#
    );
    assert_eq!(
        open(&without(&["launched"])).unwrap_err().to_string(),
        r#"This file doesn't have the column "launched", which the view sorts by."#
    );
    assert_eq!(
        open(&without(&["launched", "mass", "id"]))
            .unwrap_err()
            .to_string(),
        r#"This file doesn't have the columns "mass" and "launched", which the view needs."#
    );

    // A column of another type: the filter no longer applies, so the view
    // is refused whole, never opened without it.
    let mut retyped = file();
    retyped[at("mass")] = column("mass", "VARCHAR");
    let why = open(&retyped).unwrap_err();
    assert!(matches!(&why, Misfit::Filter { column, .. } if column == "mass"));
    assert_eq!(
        why.to_string(),
        r#""mass" is text in this file, so the view's filter on it can't apply."#
    );
    // One whose type changed and still takes the filter opens.
    retyped[at("mass")] = column("mass", "DECIMAL(18,3)");
    assert!(open(&retyped).is_ok());
}

#[test]
fn a_number_format_is_dropped_where_the_column_holds_none() {
    let mut view = plain();
    view.set_column(
        at("mass"),
        Some(90.0),
        Some(Format {
            decimals: Some(1),
            ..Format::default()
        }),
        false,
    );
    let written = Written::linked(&view, None);
    let mut retyped = file();
    retyped[at("mass")] = column("mass", "VARCHAR");
    let opened = opened(&written, &retyped, WIDE, &orbits()).unwrap();
    assert_eq!(opened.format_of(at("mass")), None);
    assert_eq!(opened.width(at("mass")), Some(90.0));
}

#[test]
fn a_column_the_file_has_twice() {
    let mut twice = file();
    twice.push(column("name", "VARCHAR"));
    // Named once, for a setting or a filter, it's the first.
    let mut view = Controller::of_file(source(), &twice);
    view.set_column(1, Some(200.0), None, false);
    view.add_filter(filter("name", Op::Contains, Values::One(text("star"))))
        .unwrap();
    let once = Written::linked(&view, None);
    let back = opened(&once, &twice, WIDE, &orbits()).unwrap();
    assert_eq!(back, view);
    assert_eq!((back.width(1), back.width(7)), (Some(200.0), None));

    // Named twice, each takes one, in the file's order; and both moved.
    view.set_column(7, Some(300.0), None, false);
    view.set_order(&[7, 1], 0);
    let both = Written::linked(&view, None);
    assert!(both.text().contains(r#""order":["name","name"]"#));
    let back = opened(&both, &twice, WIDE, &orbits()).unwrap();
    assert_eq!((back.width(1), back.width(7)), (Some(200.0), Some(300.0)));
    // Two columns of one name can't be told apart by it: the run is the
    // file's own order of them.
    assert_eq!(&back.order()[..2], [1, 7]);

    // Over a file that has it once, the view names it more times than the
    // file has it: refused whole.
    let why = opened(&both, &file(), WIDE, &orbits()).unwrap_err();
    assert_eq!(why, Misfit::Repeated("name".into()));
    assert_eq!(
        why.to_string(),
        r#"The view names "name" more times than this file has it."#
    );
}

#[test]
fn a_pin_is_cut_to_the_columns_the_file_has() {
    // The owner's, 2026-12-19: never moved to another column.
    let mut view = plain();
    view.pin(at("mass")).unwrap();
    view.pin(at("name")).unwrap();
    view.pin(at("orbit")).unwrap();
    let written = Written::linked(&view, None);
    assert_eq!(written.pinned, Some(3));
    let without_mass: Vec<ColumnInfo> = file()
        .into_iter()
        .filter(|info| info.name != "mass")
        .collect();
    let back = opened(&written, &without_mass, WIDE, &orbits()).unwrap();
    assert_eq!(back.pinned(), 2);
    assert_eq!(&names(&back)[..3], ["name", "orbit", "id"]);

    // A run longer than its pin: only the pinned names count.
    let mut moved = plain();
    moved.set_order(&[at("mass"), at("name"), at("orbit")], 1);
    let written = Written::linked(&moved, None);
    let back = opened(&written, &without_mass, WIDE, &orbits()).unwrap();
    assert_eq!(back.pinned(), 0);
    assert_eq!(&names(&back)[..2], ["name", "orbit"]);

    // Every pinned column gone: nothing pinned.
    let mut one = plain();
    one.pin(at("mass")).unwrap();
    let back = opened(&Written::linked(&one, None), &without_mass, WIDE, &orbits()).unwrap();
    assert_eq!(back.pinned(), 0);
    assert_eq!(
        names(&back),
        ["id", "name", "country", "orbit", "launched", "active"]
    );
}

#[test]
fn a_column_dragged_back_lands_where_the_other_file_has_it() {
    // The owner's, 2026-12-19: accepted, nothing said. `id`, dragged from
    // first to fourth, is written as the three it passed.
    let mut view = plain();
    view.set_order(&[at("name"), at("country"), at("orbit")], 0);
    let written = Written::linked(&view, None);
    assert_eq!(written.order, ["name", "country", "orbit"]);
    let mut reversed = file();
    reversed.reverse();
    let back = opened(&written, &reversed, WIDE, &orbits()).unwrap();
    // Over a file ordered the other way it's the last of the rest.
    assert_eq!(
        names(&back),
        [
            "name", "country", "orbit", "active", "launched", "mass", "id"
        ]
    );
}

#[test]
fn a_grouped_view_is_checked_against_the_file_then_its_grouping() {
    let grouping = Grouping::new(
        vec![Key::by("launched", Period::Year)],
        vec![Summary::Sum("mass".into())],
        vec![filter("orbit", Op::Eq, Values::One(text("LEO")))],
    );
    let columns = grouping.columns(&file()).unwrap();
    let mut view = Controller::made_of(source(), &columns, Of::Grouping(grouping));
    view.add_filter(filter(
        "launched (year)",
        Op::Ge,
        Values::One(text("2020-01-01")),
    ))
    .unwrap();
    view.set_sort(Some((0, Direction::Asc)));
    let written = Written::linked(&view, None);
    let open = |file: &[ColumnInfo]| opened(&written, file, WIDE, &orbits());
    assert_eq!(open(&file()).unwrap(), view);

    // Its grouping's columns are the file's: each one missing is named
    // with what it's for, a key, a summary, and a filter it was made
    // with. The view's own filter and sort name no column of the file's.
    let only = |kept: &[&str]| -> Vec<ColumnInfo> {
        file()
            .into_iter()
            .filter(|info| kept.contains(&info.name.as_str()))
            .collect()
    };
    assert_eq!(
        open(&only(&["id"])).unwrap_err(),
        Misfit::Missing(vec![
            ("launched".into(), Use::Key),
            ("mass".into(), Use::Summary),
            ("orbit".into(), Use::Filter),
        ])
    );
    assert_eq!(
        open(&only(&["launched", "orbit"])).unwrap_err().to_string(),
        r#"This file doesn't have the column "mass", which the view summarizes."#
    );

    // A grouping the plan would refuse, in the plan's own sentence.
    let mut texts = file();
    texts[at("mass")] = column("mass", "VARCHAR");
    assert_eq!(
        open(&texts).unwrap_err().to_string(),
        "sum(mass) doesn't apply to a column that holds text."
    );
    let mut numbers = file();
    numbers[at("launched")] = column("launched", "BIGINT");
    assert_eq!(
        open(&numbers).unwrap_err().to_string(),
        r#"Year applies to a date or a time, and "launched" holds a number."#
    );

    // The grouping fits and its table's column is gone: a zoned time's
    // key is named with its zone, so the view's own filter and sort name
    // a column the grouping no longer has. Refused, the column named.
    let mut zoned = file();
    zoned[at("launched")] = column("launched", "TIMESTAMP WITH TIME ZONE");
    let why = open(&zoned).unwrap_err();
    assert_eq!(
        why,
        Misfit::Gone {
            column: "launched (year)".into(),
            by: Use::Filter
        }
    );
    assert_eq!(
        why.to_string(),
        r#"The view filters by "launched (year)", a column its grouping doesn't have over this file."#
    );

    // "Show all rows" of a pivot, which no press makes.
    let all_of_a_pivot = r#"{"v":1,"source":{"kind":"parquet","name":"gcat.parquet"},"of":{"allRows":{"grouping":{"keys":[{"column":"country"}],"across":{"column":"orbit"}}}}}"#;
    assert_eq!(
        read(all_of_a_pivot, From::Link)
            .unwrap()
            .over(&file())
            .unwrap_err()
            .to_string(),
        "A pivot shows a cell's rows, not every group's."
    );
    // And one whose own filters name no column of its grouping's table.
    let stray = r#"{"v":1,"source":{"kind":"parquet","name":"gcat.parquet"},"of":{"allRows":{"grouping":{"keys":[{"column":"country"}]},"filters":[{"column":"sum(mass)","op":">","value":1}]}}}"#;
    assert_eq!(
        read(stray, From::Link).unwrap().over(&file()).unwrap_err(),
        Misfit::Gone {
            column: "sum(mass)".into(),
            by: Use::Filter
        }
    );
}

#[test]
fn a_view_sorted_by_a_nested_column_is_a_misfit() {
    // Kept or linked where the columns were text; nested in this file.
    let mut view = plain();
    view.set_sort(Some((at("orbit"), Direction::Asc)));
    let written = Written::linked(&view, None);
    let over = |data_type: &str| {
        let mut nested = file();
        nested[at("orbit")] = column("orbit", data_type);
        opened(&written, &nested, WIDE, &orbits())
    };
    assert!(over("VARCHAR").is_ok());
    for (data_type, why) in [
        (
            "VARCHAR[]",
            r#"The view sorts by "orbit", which holds lists: there's no order to sort them by."#,
        ),
        (
            "MAP(VARCHAR, INTEGER)",
            r#"The view sorts by "orbit", which holds objects: there's no order to sort them by."#,
        ),
        (
            "JSON",
            r#"The view sorts by "orbit", which is kept as JSON: there's no order to sort it by."#,
        ),
    ] {
        assert_eq!(over(data_type).unwrap_err().to_string(), why);
    }
    // As each is said: a link's file opens as All rows, a kept view stays
    // kept, and All rows opens without what was kept of it.
    let why = over("VARCHAR[]").unwrap_err();
    assert_eq!(link::unfit(&why), format!("{why} It's open as All rows."));
    assert_eq!(
        keep::unfit(&[("by orbit".into(), why.clone())]),
        Some((
            format!("The kept view \"by orbit\" isn't open. {why}"),
            keep::FORGET_IT
        ))
    );
    assert_eq!(
        keep::all_rows_unfit(&why.to_string()),
        format!("All rows opened without what was kept of it. {why}")
    );

    // A grouping's nested key, sorted by; its count sorts as it did.
    let grouping = Grouping::new(vec![Key::column("orbit")], Vec::new(), Vec::new());
    let columns = grouping.columns(&file()).unwrap();
    let mut view = Controller::made_of(source(), &columns, Of::Grouping(grouping));
    let mut nested = file();
    nested[at("orbit")] = column("orbit", "VARCHAR[]");
    for (sorted, fits) in [(0, false), (1, true)] {
        view.set_sort(Some((sorted, Direction::Asc)));
        let opened = opened(&Written::linked(&view, None), &nested, WIDE, &orbits());
        assert_eq!(opened.is_ok(), fits, "{opened:?}");
    }
}

#[test]
fn a_json_lines_files_view_reads_back_as_its_kind() {
    let view = Controller::of_file(
        SourceView {
            kind: SourceKind::Jsonl,
            name: "evals.jsonl".into(),
            rows: 10,
            read: None,
            sheet: None,
        },
        &file(),
    );
    let written = Written::linked(&view, None);
    assert!(
        written
            .text()
            .contains(r#""source":{"kind":"jsonl","name":"evals.jsonl"}"#)
    );
    let back = read(&written.text(), From::Link).unwrap();
    assert_eq!(back.source.kind, SourceKind::Jsonl);
    assert!(back.over(&file()).is_ok());
}

#[test]
fn a_csvs_corrections_ride_in_the_source() {
    let mut corrections = Corrections::default();
    corrections.read_as_text("id");
    corrections.read_as_text("order_id");
    let mut view = Controller::of_file(
        SourceView {
            kind: SourceKind::Csv,
            name: "orders.csv".into(),
            rows: 10,
            read: None,
            sheet: None,
        },
        &file(),
    );
    view.set_read(corrections.clone());
    let written = Written::linked(&view, None);
    assert!(written.text().contains(
        r#""source":{"kind":"csv","name":"orders.csv","read":{"as_text":["id","order_id"]}}"#
    ));
    // Whoever opens the file reads it with them first; the check then
    // names the ones this file has no column for, once.
    let back = read(&written.text(), From::Link).unwrap();
    assert_eq!(back.source.read, Some(corrections));
    let opening = back.over(&file()).unwrap();
    assert_eq!(opening.stray, ["order_id"]);
    assert_eq!(
        stray_said(&opening.stray).unwrap(),
        r#"The view reads "order_id" its own way, and this file has no such column."#
    );
    assert_eq!(stray_said(&[]), None);
    assert_eq!(
        stray_said(&["a".into(), "b".into()]).unwrap(),
        r#"The view reads "a" and "b" their own way, and this file has no such columns."#
    );
    // A correction is a closed form too.
    let verb = written
        .text()
        .replace(r#""as_text""#, r#""delimiter":"pipe","sql""#);
    assert!(matches!(
        read(&verb, From::Link),
        Err(Unread::Unreadable(Why::Form(_)))
    ));
}

/// A view of a workbook says its sheet and how the visitor reads it, and is
/// written at the version that first read one: every other file's stays at
/// the first, so an older build's tab and link reader still read those.
#[test]
fn a_workbooks_view_names_its_sheet_at_the_version_that_reads_it() {
    let corrections = Corrections {
        as_dates: vec!["due".into()],
        header: Some(4),
        ..Corrections::default()
    };
    let source = SourceView {
        kind: SourceKind::Xlsx,
        name: "budget.xlsx".into(),
        rows: 10,
        read: Some(corrections.clone()),
        sheet: Some("March\n2026".into()),
    };
    let view = Controller::of_file(source, &file());
    let written = Written::linked(&view, None);
    assert_eq!(
        written.text(),
        r#"{"v":2,"source":{"kind":"xlsx","name":"budget.xlsx","read":{"as_dates":["due"],"header":4},"sheet":"March\n2026"}}"#
    );
    // The sheet's name is the workbook's own, matched by it: never cleaned.
    let back = read(&written.text(), From::Link).unwrap();
    assert_eq!(back, written);
    assert_eq!(back.over(&file()).unwrap().stray, ["due"]);
    for kind in [
        SourceKind::Sample,
        SourceKind::Parquet,
        SourceKind::Csv,
        SourceKind::Jsonl,
        SourceKind::Url,
    ] {
        assert_eq!(version_of(kind), 1, "{kind:?}");
    }
    assert_eq!(version_of(SourceKind::Xlsx), VERSION);
}

#[test]
fn a_sheet_is_a_workbooks_alone_and_so_are_its_corrections() {
    let of = |v: u32, source: &str| format!(r#"{{"v":{v},"source":{{{source}}}}}"#);
    let sheet = r#""kind":"xlsx","name":"b.xlsx","sheet":"March""#;
    assert!(read(&of(2, sheet), From::Link).is_ok());
    // No build wrote one before the second version.
    assert_eq!(unreadable(&of(1, sheet)), Why::Version);
    for source in [
        r#""kind":"xlsx","name":"b.xlsx""#,
        r#""kind":"xlsx","name":"b.xlsx","sheet":"""#,
        r#""kind":"csv","name":"b.csv","sheet":"March""#,
        r#""kind":"parquet","name":"b.parquet","sheet":"March""#,
    ] {
        assert_eq!(unreadable(&of(2, source)), Why::Sheet, "{source}");
    }
    for (source, read_as) in [
        (sheet, r#""delimiter":"comma""#),
        (sheet, r#""first_row":"data""#),
        (sheet, r#""dates":"day first""#),
        (sheet, r#""numbers":"decimal comma""#),
        (r#""kind":"csv","name":"b.csv""#, r#""as_dates":["due"]"#),
        (r#""kind":"csv","name":"b.csv""#, r#""header":4"#),
        // A column read two ways, one of them as dates.
        (sheet, r#""as_text":["due"],"as_dates":["due"]"#),
    ] {
        let text = of(2, &format!(r#"{source},"read":{{{read_as}}}"#));
        let why = unreadable(&text);
        assert_eq!(why, Why::Corrections, "{text}");
    }
    let text = of(
        2,
        &format!(
            r#"{sheet},"read":{{"as_text":["a"],"as_numbers":["b"],"as_dates":["c"],"header":0}}"#
        ),
    );
    assert!(read(&text, From::Link).is_ok());
}

const HEAD: &str = r#""v":1,"source":{"kind":"parquet","name":"gcat.parquet"}"#;

fn form(rest: &str) -> String {
    format!("{{{HEAD}{rest}}}")
}

#[track_caller]
fn unreadable(text: &str) -> Why {
    match read(text, From::Link) {
        Err(Unread::Unreadable(why)) => why,
        other => panic!("{other:?}: {text}"),
    }
}

#[test]
fn text_that_isnt_a_view_is_unreadable() {
    assert!(read(&form(""), From::Link).is_ok());
    for text in ["", "{", "null", "[]", "view", r#"{"v":1}"#, &form("")[..40]] {
        assert!(matches!(unreadable(text), Why::Form(_) | Why::Version));
    }
    // No version, or one that isn't a number from 1.
    for text in [
        r#"{"source":{"kind":"parquet","name":"gcat.parquet"}}"#,
        &form("").replace(r#""v":1"#, r#""v":0"#),
        &form("").replace(r#""v":1"#, r#""v":"1""#),
        &form("").replace(r#""v":1"#, r#""v":1.5"#),
        &form("").replace(r#""v":1"#, r#""v":-1"#),
    ] {
        assert_eq!(unreadable(text), Why::Version, "{text}");
    }
    assert_eq!(Unread::Unreadable(Why::Version).line(), UNREADABLE);
    assert_eq!(
        UNREADABLE,
        "This link can't be read. It may have been cut short."
    );
}

#[test]
fn a_later_version_is_said_as_one() {
    // Whatever else it holds: a later build's field isn't one "no state
    // has".
    let later = r#"{"v":3,"source":{"kind":"parquet","name":"x"},"computed":[{"sql":"1"}]}"#;
    assert_eq!(read(later, From::Link), Err(Unread::Newer));
    assert_eq!(read(r#"{"v":4000000000}"#, From::Kept), Err(Unread::Newer));
    assert_eq!(Unread::Newer.line(), "This link was made by a newer Tycho.");
}

#[test]
fn one_cap_on_the_text_and_no_count() {
    // A thousand short filters that fit are read.
    let filters: Vec<String> = (0..1_000)
        .map(|n| format!(r#"{{"column":"id","op":"!=","value":{n}}}"#))
        .collect();
    let many = form(&format!(r#","filters":[{}]"#, filters.join(",")));
    assert!(many.len() < VIEW_MOST);
    let read_back = read(&many, From::Link).unwrap();
    assert_eq!(read_back.filters.len(), 1_000);
    assert_eq!(
        read_back
            .over(&file())
            .unwrap()
            .made(source())
            .filters()
            .len(),
        0,
        "made, then settled"
    );
    assert_eq!(
        opened(&read_back, &file(), WIDE, &orbits())
            .unwrap()
            .filters()
            .len(),
        1_000
    );
    // A `not in` of ten thousand values is past it, as any text is.
    let values: Vec<String> = (0..10_000).map(|n| (n + 1_000_000).to_string()).collect();
    let list = form(&format!(
        r#","filters":[{{"column":"id","op":"not in","value":[{}]}}]"#,
        values.join(",")
    ));
    assert!(list.len() > VIEW_MOST);
    assert_eq!(read(&list, From::Link), Err(Unread::TooLarge));
    assert_eq!(
        Unread::TooLarge.line(),
        "This link holds more than a view can."
    );
    // At the cap exactly it's read; a byte past, refused, whatever it is.
    let pad = |len: usize| {
        let text = form("");
        format!("{text}{}", " ".repeat(len - text.len()))
    };
    assert!(read(&pad(VIEW_MOST), From::Link).is_ok());
    assert_eq!(read(&pad(VIEW_MOST + 1), From::Link), Err(Unread::TooLarge));
}

#[test]
fn a_state_holds_no_verb_no_address_and_no_field_it_doesnt_know() {
    for rest in [
        // A verb, anywhere.
        r#","export":{"format":"csv"}"#,
        r#","sql":"select 1""#,
        r#","open":"https://example.com/x.parquet""#,
        r#","steps":[{"export":"csv"}]"#,
        r#","filters":[{"column":"id","op":"=","value":1,"export":true}]"#,
        r#","sort":{"column":"id","direction":"asc","then":"export"}"#,
        r#","of":{"export":{"keys":[{"column":"id"}]}}"#,
        r#","of":{"grouping":{"keys":[{"column":"id","sql":"1"}]}}"#,
        // What today's state has and the written one doesn't.
        r#","columns":[{"name":"id","type":"BIGINT"}]"#,
        // A pivot's values and counts are never a link's.
        r#","of":{"grouping":{"keys":[{"column":"country"}],"across":{"column":"orbit","values":["LEO"]}}}"#,
        r#","of":{"grouping":{"keys":[{"column":"country"}],"across":{"column":"orbit","other":true}}}"#,
        r#","of":{"grouping":{"keys":[{"column":"country"}],"across":{"column":"orbit","of":402}}}"#,
        r#","of":{"grouping":{"keys":[{"column":"country"}],"across":{"column":"orbit","groups":1}}}"#,
        // Closed lists.
        r#","filters":[{"column":"id","op":"like","value":"%"}]"#,
        r#","shade":"heat""#,
        r#","of":{"grouping":{"keys":[{"column":"launched","period":"decade"}]}}"#,
        r#","of":{"grouping":{"keys":[{"column":"id"}],"summaries":["exec(mass)"]}}"#,
        // Deeper than the form.
        r#","filters":[{"column":"id","op":"in","value":[[1,2]]}]"#,
        r#","filters":[{"column":"id","op":"=","value":{"sql":"1"}}]"#,
        r#","columns":[{"name":"mass","format":{"decimals":300}}]"#,
    ] {
        assert!(matches!(unreadable(&form(rest)), Why::Form(_)), "{rest}");
    }
    // The source: a kind and a name, with no field for an address; a
    // name that reads as one is refused, since no file's name holds `/`.
    for source in [
        r#"{"kind":"url","name":"x.parquet","url":"https://example.com/x.parquet"}"#,
        r#"{"kind":"url","name":"x.parquet","address":"https://example.com/x.parquet"}"#,
        r#"{"kind":"url","name":"x.parquet","rows":5}"#,
        r#"{"kind":"s3","name":"x.parquet"}"#,
    ] {
        let text = format!(r#"{{"v":1,"source":{source}}}"#);
        assert!(matches!(unreadable(&text), Why::Form(_)), "{text}");
    }
    for name in [
        "https://example.com/x.parquet",
        "/etc/passwd",
        "a/b",
        "",
        "\u{200B}",
    ] {
        let text = format!(r#"{{"v":1,"source":{{"kind":"url","name":"{name}"}}}}"#);
        assert_eq!(unreadable(&text), Why::SourceName, "{text}");
    }
}

#[test]
fn a_width_a_suffix_decimals_and_a_pin_have_bounds() {
    let width = |width: &str| {
        form(&format!(
            r#","columns":[{{"name":"mass","width":{width}}}]"#
        ))
    };
    for ok in ["1", "40", "88.5", "1200"] {
        assert!(read(&width(ok), From::Link).is_ok(), "{ok}");
    }
    for refused in ["0", "-40", "1200.5", "100000", "1e39", "1e400"] {
        assert!(
            matches!(unreadable(&width(refused)), Why::Width | Why::Form(_)),
            "{refused}"
        );
    }
    assert_eq!(unreadable(&width("1e39")), Why::Width);
    let format = |format: &str| {
        form(&format!(
            r#","columns":[{{"name":"mass","format":{format}}}]"#
        ))
    };
    for ok in [
        r#"{}"#,
        r#"{"decimals":0}"#,
        r#"{"decimals":20,"grouping":true,"always_sign":true,"suffix":"%"}"#,
    ] {
        assert!(read(&format(ok), From::Link).is_ok(), "{ok}");
    }
    for refused in [
        r#"{"decimals":21}"#,
        r#"{"suffix":" t"}"#,
        r#"{"suffix":""}"#,
        r#"{"suffix":"% of every row, as a very long suffix drawn in every cell"}"#,
    ] {
        assert_eq!(unreadable(&format(refused)), Why::Format, "{refused}");
    }
    assert!(read(&form(r#","order":["id","mass"],"pinned":2"#), From::Link).is_ok());
    assert_eq!(
        unreadable(&form(r#","order":["id"],"pinned":2"#)),
        Why::Pinned
    );
    assert_eq!(unreadable(&form(r#","pinned":1"#)), Why::Pinned);
    assert!(matches!(unreadable(&form(r#","pinned":-1"#)), Why::Form(_)));

    // Every column hidden: the table would show none.
    let hidden: Vec<String> = file()
        .iter()
        .map(|info| format!(r#"{{"name":"{}","hidden":true}}"#, info.name))
        .collect();
    let all = read(
        &form(&format!(r#","columns":[{}]"#, hidden.join(","))),
        From::Link,
    )
    .unwrap();
    let why = all.over(&file()).unwrap_err();
    assert_eq!(why, Misfit::AllHidden);
    assert_eq!(why.to_string(), "The view hides every column of this file.");
    // Over a file with a column more, one is left to show.
    let mut more = file();
    more.push(column("notes", "VARCHAR"));
    assert_eq!(opened(&all, &more, WIDE, &orbits()).unwrap().shown(), 1);
}

#[test]
fn names_from_outside_are_cleaned_and_cut_never_refused() {
    // A direction override, a zero-width space, a control, and a tag
    // character are taken out of a view's name and a source's.
    let text = form("")
        .replace(
            "gcat.parquet",
            "gcat\u{202E}tegrap.\u{200B}par\\u0007quet\u{E0041}",
        )
        .replace(
            r#""v":1,"#,
            "\"v\":1,\"name\":\"\u{202E}Drop \\u0000 the\u{200F} file  now\",",
        );
    let read_back = read(&text, From::Link).unwrap();
    assert_eq!(read_back.source.name, "gcattegrap.parquet");
    assert_eq!(read_back.name.as_deref(), Some("Drop the file now"));
    // What an emoji is joined with is among them: the name still reads.
    let family = form("").replace("gcat", "👨\u{200D}👩\u{200D}👧 \u{FE0F}launches");
    assert_eq!(
        read(&family, From::Link).unwrap().source.name,
        "👨👩👧 launches.parquet"
    );
    // A long name is cut: a view's as the list cuts any, a file's with
    // its end kept.
    let long = form("")
        .replace("gcat.parquet", &format!("{}.parquet", "g".repeat(300)))
        .replace(
            r#""v":1,"#,
            &format!(r#""v":1,"name":"{}","#, "n".repeat(300)),
        );
    let read_back = read(&long, From::Link).unwrap();
    assert_eq!(read_back.name.as_ref().unwrap().chars().count(), 40);
    assert_eq!(
        read_back.source.name.chars().count(),
        crate::remote::NAME_CHARS
    );
    assert!(read_back.source.name.ends_with("g.parquet"));
    // A name with no letter or digit left is none: the automatic one.
    for name in ["", "   ", "\u{200B}\u{202E}", "…", "--"] {
        let text = form("").replace(r#""v":1,"#, &format!(r#""v":1,"name":"{name}","#));
        let read_back = read(&text, From::Link).unwrap();
        assert_eq!(read_back.name, None, "{name:?}");
        assert_eq!(read_back.name(From::Link), None);
    }
}

#[test]
fn a_filters_values_are_made_one_against_the_files_column() {
    let text = form(
        r#","filters":[{"column":"launched","op":">=","value":"2024-03-01T00:00:00.000"},{"column":"orbit","op":"in","value":["LEO","GEO","LEO"]}],"of":{"allRows":{"grouping":{"keys":[{"column":"orbit"}],"filters":[{"column":"launched","op":"<","value":"2025-01-01 00:00"}]},"filters":[{"column":"count","op":">","value":3}]}}"#,
    );
    // Two spellings of one time are one value on a column of times.
    let mut stamped = file();
    stamped[at("launched")] = column("launched", "TIMESTAMP");
    let view = opened(&read(&text, From::Link).unwrap(), &stamped, WIDE, &orbits()).unwrap();
    let drawn = view.filters().drawn();
    assert_eq!(
        drawn[0].value,
        Values::One(Value::Text("2024-03-01".into()))
    );
    assert_eq!(
        drawn[1].value,
        Values::Many(vec![text_value("LEO"), text_value("GEO")])
    );
    let Some(Of::AllRows { grouping, .. }) = view.of() else {
        panic!("not every group's rows");
    };
    assert_eq!(
        grouping.filters.drawn()[0].value,
        Values::One(Value::Text("2025-01-01".into()))
    );
    // So the same filter spelled twice is one filter, not two builds.
    let twice = form(
        r#","filters":[{"column":"launched","op":">=","value":"2024-03-01"},{"column":"launched","op":">=","value":"2024-03-01 00:00:00"}]"#,
    );
    let view = opened(
        &read(&twice, From::Link).unwrap(),
        &stamped,
        WIDE,
        &orbits(),
    )
    .unwrap();
    assert_eq!(view.filters().len(), 1);

    // A value its column's type doesn't take, an operator it doesn't, a
    // period it doesn't, and a NUL: each refuses the view whole.
    for (rest, line) in [
        (
            r#","filters":[{"column":"mass","op":">","value":"heavy"}]"#,
            r#""mass" is a number in this file, so the view's filter on it can't apply."#,
        ),
        (
            r#","filters":[{"column":"active","op":"contains","value":"t"}]"#,
            r#""active" is true or false in this file, so the view's filter on it can't apply."#,
        ),
        (
            r#","filters":[{"column":"mass","period":"year","op":"=","value":"2020-01-01"}]"#,
            r#"The view's filter on "mass" can't apply to this file: year applies to a date or a time, and "mass" holds a number."#,
        ),
        (
            r#","filters":[{"column":"name","op":"=","value":"a\u0000b"}]"#,
            r#"The view's filter on "name" can't apply to this file: a value can't hold a NUL character."#,
        ),
        (
            r#","filters":[{"column":"id","op":"between","value":[1]}]"#,
            r#"The view's filter on "id" can't apply to this file: between takes two values."#,
        ),
    ] {
        let why = read(&form(rest), From::Link)
            .unwrap()
            .over(&file())
            .unwrap_err();
        assert_eq!(why.to_string(), line);
    }
}

fn text_value(value: &str) -> Value {
    Value::Text(value.into())
}

#[test]
fn a_states_grouping_is_checked_as_a_typed_one_is() {
    let over = |of: &str| {
        read(&form(&format!(r#","of":{{"grouping":{of}}}"#)), From::Link)
            .unwrap()
            .over(&file())
    };
    // The plan's own sentences, from the function the plan calls.
    for (of, line) in [
        (r#"{"keys":[]}"#, "A grouping needs a column to group by."),
        (
            r#"{"keys":[{"column":"orbit"},{"column":"orbit"}]}"#,
            r#""orbit" is a key twice."#,
        ),
        (
            r#"{"keys":[{"column":"orbit"}],"summaries":["avg(name)"]}"#,
            "avg(name) doesn't apply to a column that holds text.",
        ),
        (
            r#"{"keys":[{"column":"orbit"}],"across":{"column":"orbit"}}"#,
            "orbit groups the rows already: a pivot spreads another column.",
        ),
        (
            r#"{"keys":[{"column":"orbit"}],"summaries":["sum(mass)","avg(mass)"],"across":{"column":"country"}}"#,
            "A pivot takes one value.",
        ),
        (
            r#"{"keys":[{"column":"orbit"}],"across":{"column":"mass","period":"month"}}"#,
            r#"Month applies to a date or a time, and "mass" holds a number."#,
        ),
    ] {
        assert_eq!(over(of).unwrap_err().to_string(), line, "{of}");
    }
    // A summary named twice is taken once, and the same key by two
    // periods is two keys.
    let opening = over(
        r#"{"keys":[{"column":"launched","period":"year"},{"column":"launched","period":"month"}],"summaries":["sum(mass)","count","sum(mass)"]}"#,
    )
    .unwrap();
    let Some(Of::Grouping(grouping)) = &opening.of else {
        panic!("not a grouping");
    };
    assert_eq!(
        grouping.summaries,
        [Summary::Sum("mass".into()), Summary::Count]
    );
    assert_eq!(
        opening
            .columns
            .iter()
            .map(|info| info.name.as_str())
            .collect::<Vec<_>>(),
        [
            "launched (year)",
            "launched (month)",
            "count",
            "share",
            "sum(mass)"
        ]
    );
    // A pivot's counts are Tycho's own read: none is taken from outside,
    // so its admission counts no cell until its values are in.
    let pivot = over(r#"{"keys":[{"column":"country"}],"across":{"column":"orbit"}}"#).unwrap();
    let Some(Of::Grouping(grouping)) = &pivot.of else {
        panic!("not a grouping");
    };
    assert_eq!(grouping.across, Some(Across::new("orbit", None)));
    assert_eq!(grouping.cells(), 0);
    // An empty name is a column the file doesn't have, named as any is.
    assert_eq!(
        over(r#"{"keys":[{"column":""}]}"#).unwrap_err(),
        Misfit::Missing(vec![(String::new(), Use::Key)])
    );
}

#[test]
fn two_spellings_of_a_number_stay_two_filters_as_typed_ones_do() {
    // `Filter::normalize` makes one of a time's spellings and of a list's
    // repeats; `1` and `1.0` differ by how they're written
    // (`filter::Value`'s order), from a link as from two typed lines.
    let twice = form(
        r#","filters":[{"column":"mass","op":"=","value":1},{"column":"mass","op":"=","value":1.0}]"#,
    );
    let view = opened(&read(&twice, From::Link).unwrap(), &file(), WIDE, &orbits()).unwrap();
    assert_eq!(view.filters().len(), 2);
}

#[test]
fn a_setting_on_the_second_of_two_columns_of_one_name_stays_on_it() {
    let mut twice = file();
    twice.push(column("name", "VARCHAR"));
    let mut view = Controller::of_file(source(), &twice);
    view.set_column(7, Some(300.0), None, false);
    view.hide(7).unwrap();
    // The first of the name gets an entry that says nothing, so the
    // second's is the second.
    let written = Written::linked(&view, None);
    assert!(
        written
            .text()
            .contains(r#""columns":[{"name":"name"},{"name":"name","width":300.0,"hidden":true}]"#),
        "{}",
        written.text()
    );
    let back = opened(&written, &twice, WIDE, &orbits()).unwrap();
    assert_eq!(back, view);
    assert_eq!((back.width(1), back.is_hidden(1)), (None, false));
    assert_eq!((back.width(7), back.is_hidden(7)), (Some(300.0), true));
}

#[test]
fn corrections_name_a_column_one_way_once() {
    let with = |read: &str| {
        format!(r#"{{"v":1,"source":{{"kind":"csv","name":"orders.csv","read":{read}}}}}"#)
    };
    assert!(
        read(
            &with(r#"{"as_text":["id"],"as_numbers":["zip"]}"#),
            From::Link
        )
        .is_ok()
    );
    for twice in [
        r#"{"as_text":["mass"],"as_numbers":["mass"]}"#,
        r#"{"as_numbers":["mass","mass"]}"#,
        r#"{"as_text":["id","mass","id"]}"#,
        // A sheet's column read as dates is one reading too.
        r#"{"as_dates":["mass"],"as_numbers":["mass"]}"#,
        r#"{"as_dates":["due","due"]}"#,
        r#"{"as_text":["due"],"as_dates":["due"]}"#,
    ] {
        assert_eq!(unreadable(&with(twice)), Why::Corrections, "{twice}");
    }
}

#[test]
fn what_the_visitor_changes_while_a_pivots_values_are_read_stays() {
    let mut pivot = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    let geo = pivot
        .columns()
        .iter()
        .position(|info| info.name == "GEO")
        .unwrap();
    pivot.set_column(0, Some(300.0), None, false);
    pivot.set_column(geo, Some(180.0), None, false);
    pivot
        .add_filter(filter("count", Op::Gt, Values::One(number(2))))
        .unwrap();
    pivot
        .add_filter(filter("GEO", Op::Gt, Values::One(number(1))))
        .unwrap();
    pivot.set_shade(Shade::None);
    let written = Written::linked(&pivot, None);

    let opening = written.over(&file()).unwrap();
    let mut view = opening.made(source());
    view.fit_to_table(room(WIDE));
    opening.settle(&mut view).unwrap();
    assert_eq!(view.width(0), Some(300.0));
    assert_eq!(view.filters().len(), 1, "the count's; GEO's waits");
    // While the values are read: the key dragged, the shade switched
    // back on, the count's filter taken off, the sort changed.
    view.set_column(0, Some(200.0), None, false);
    view.set_shade(Shade::Size);
    view.remove_filters(|_| false);
    view.set_sort(Some((0, Direction::Asc)));
    let Some(Of::Grouping(grouping)) = &opening.of else {
        panic!("not a grouping");
    };
    spread(&mut view, &mut grouping.clone(), &file(), &orbits());
    opening.settle_spread(&mut view).unwrap();
    // The spread columns take what was written of them, and only they.
    assert_eq!(view.width(geo), Some(180.0));
    assert_eq!(view.width(0), Some(200.0));
    assert_eq!(view.shade(), Shade::Size);
    assert_eq!(view.sort(), Some((0, Direction::Asc)));
    let kept: Vec<&str> = view
        .filters()
        .iter()
        .map(|filter| filter.column.as_str())
        .collect();
    assert_eq!(kept, ["GEO"]);
    // Nothing for a view with no spread columns.
    let mut plain_view = plain();
    assert_eq!(opening.settle_spread(&mut plain_view), Ok(()));
    assert_eq!(plain_view, plain());
}

#[test]
fn a_kept_views_file_keeps_the_name_the_device_gave_it() {
    // A kept file is matched by its name, so what a link's name has taken
    // out (a joiner, a second space, the middle of a long name) stays.
    for name in [
        "👨\u{200D}👩\u{200D}👧 budget.csv".to_owned(),
        "q3  report.csv".to_owned(),
        format!("{}.csv", "q".repeat(150)),
    ] {
        let view = Controller::of_file(
            SourceView {
                kind: SourceKind::Csv,
                name: name.clone(),
                rows: 3,
                read: None,
                sheet: None,
            },
            &file(),
        );
        let kept = Written::kept(&view, &named("by orbit"), "k1", 7);
        assert_eq!(read(&kept.text(), From::Kept).unwrap().source.name, name);
        let linked = Written::linked(&view, None);
        assert_ne!(read(&linked.text(), From::Link).unwrap().source.name, name);
    }
    // Still no name that holds `/`, and none that shows as nothing.
    for name in ["a/b.csv", "", "\u{200B}"] {
        let text =
            format!(r#"{{"v":1,"id":"k1","at":7,"source":{{"kind":"csv","name":"{name}"}}}}"#);
        assert_eq!(
            read(&text, From::Kept),
            Err(Unread::Unreadable(Why::SourceName)),
            "{name:?}"
        );
    }
}

#[test]
fn a_name_with_its_number_in_its_text_keeps_that_number_taken() {
    // A name read back holds its number in its text (`by orbit 2`), as a
    // view the visitor named so does: the list numbers by what is drawn.
    let mut views = Views::new(());
    let kind = crate::views::Kind::Group;
    let first = views.add("by orbit", kind, ALL_ROWS, ()).unwrap();
    let second = views.add("by orbit", kind, ALL_ROWS, ()).unwrap();
    assert_eq!(views.get(second).unwrap().name.text(), "by orbit 2");
    let read_back = Name::written("by orbit 2", false, false).unwrap();
    assert_eq!(read_back.text(), "by orbit 2");
    views.rename(second, "by orbit 2").unwrap();
    let third = views.add("by orbit", kind, ALL_ROWS, ()).unwrap();
    let texts: Vec<String> = [first, second, third]
        .iter()
        .map(|id| views.get(*id).unwrap().name.text())
        .collect();
    assert_eq!(texts, ["by orbit", "by orbit 2", "by orbit 3"]);
}

#[test]
fn a_view_past_the_cap_has_no_link_however_short_it_packs() {
    // A long list of like values packs small and reads back as too large:
    // refused where it's written, in the words for a link.
    let values: Vec<Value> = (0..9_000)
        .map(|n| text(&format!("AAAAAAAA{:04}", n % 10_000)))
        .collect();
    let mut view = plain();
    view.add_filter(filter("name", Op::In, Values::Many(values)))
        .unwrap();
    let written = Written::linked(&view, None);
    assert!(written.text().len() > VIEW_MOST);
    assert!(!written.fits());
    let why = address::link("https://tycho.seiza.io/", None, &written).unwrap_err();
    assert_eq!(why, address::NoLink::TooLarge);
    assert_eq!(
        why.to_string(),
        "This view is too large for a link: it holds more than a view can."
    );
    assert_eq!(read(&written.text(), From::Link), Err(Unread::TooLarge));
    assert!(Written::linked(&plain(), None).fits());
}

#[test]
fn a_pivot_with_its_keys_and_its_count_hidden_reads_back_with_both_hidden() {
    let mut pivot = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    pivot.hide(0).unwrap();
    pivot.hide(1).unwrap();
    let text = reads_back(&pivot);
    assert!(
        text.contains(r#"[{"name":"country","hidden":true},{"name":"count","hidden":true}]"#),
        "{text}"
    );

    // A table shows one column at least: until its values are read, the
    // count.
    let written = Written::linked(&pivot, None);
    let opening = written.over(&file()).unwrap();
    let mut view = opening.made(source());
    view.fit_to_table(room(WIDE));
    opening.settle(&mut view).unwrap();
    assert_eq!((view.is_hidden(0), view.is_hidden(1)), (true, false));
    // A key shown meanwhile is the visitor's: both stay as they left them.
    view.show(0).unwrap();
    let Some(Of::Grouping(grouping)) = &opening.of else {
        panic!("not a grouping");
    };
    spread(&mut view, &mut grouping.clone(), &file(), &orbits());
    opening.settle_spread(&mut view).unwrap();
    assert_eq!((view.is_hidden(0), view.is_hidden(1)), (false, false));

    // Where every value it has now was hidden too, the count stays shown.
    let mut one_left = pivot.clone();
    for (at, info) in pivot.columns().iter().enumerate().skip(2) {
        if info.name != "MEO" {
            one_left.hide(at).unwrap();
        }
    }
    let gone = ValuesRead {
        values: vec![("LEO".into(), 900), ("GEO".into(), 80)],
        nulls: 0,
        of: 2,
        groups: 40,
    };
    let view = opened(&Written::linked(&one_left, None), &file(), WIDE, &gone).unwrap();
    assert_eq!((view.shown(), view.is_hidden(1)), (1, false));
}

#[test]
fn a_pivot_with_nothing_pinned_and_no_sort_reads_back_so() {
    // Its pin taken off moves nothing: a pin of none, and no order.
    let mut pivot = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    pivot.unpin(1).unwrap();
    pivot.unpin(0).unwrap();
    pivot.set_sort(None);
    let text = reads_back(&pivot);
    assert!(text.contains(r#""pinned":0"#), "{text}");
    assert!(!text.contains("order") && !text.contains("sort"), "{text}");

    // Sorted by the visitor while its values are read, it stays sorted.
    let opening = Written::linked(&pivot, None).over(&file()).unwrap();
    let mut view = opening.made(source());
    view.fit_to_table(room(WIDE));
    opening.settle(&mut view).unwrap();
    assert_eq!(view.sort(), None);
    view.set_sort(Some((0, Direction::Asc)));
    let Some(Of::Grouping(grouping)) = &opening.of else {
        panic!("not a grouping");
    };
    spread(&mut view, &mut grouping.clone(), &file(), &orbits());
    opening.settle_spread(&mut view).unwrap();
    assert_eq!(view.sort(), Some((0, Direction::Asc)));
}

#[test]
fn a_kept_pivots_rows_are_told_its_filter_and_sort_on_a_value() {
    use crate::log::{Log, Origin};
    use crate::rows::Rows;

    // Its count filtered and a value of it, sorted by that value.
    let mut pivot = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    let geo = pivot
        .columns()
        .iter()
        .position(|info| info.name == "GEO")
        .unwrap();
    let count = filter("count", Op::Gt, Values::One(number(2)));
    let value = filter("GEO", Op::Gt, Values::One(number(1)));
    pivot.add_filter(count.clone()).unwrap();
    pivot.add_filter(value.clone()).unwrap();
    pivot.set_sort(Some((geo, Direction::Asc)));
    for written in [
        Written::linked(&pivot, None),
        Written::kept(&pivot, &named("a"), "k1", 1),
    ] {
        let opening = written.over(&file()).unwrap();
        let mut view = opening.made(source());
        view.fit_to_table(room(WIDE));
        opening.settle(&mut view).unwrap();
        let mut log = Log::default();
        log.start(ALL_ROWS, view.view(), Origin::Device);
        // Another view's entry is left as it is.
        log.start(ALL_ROWS + 1, view.view(), Origin::Device);
        let mut rows = Rows::of(&view.view());
        assert_eq!(rows.filters.drawn(), std::slice::from_ref(&count));
        let Some(Of::Grouping(grouping)) = &opening.of else {
            panic!("not a grouping");
        };
        spread(&mut view, &mut grouping.clone(), &file(), &orbits());
        let landed = view.view();
        opening.settle_spread(&mut view).unwrap();
        // Told what names a value alone.
        let (filters, sort) = log.spread(ALL_ROWS, &landed, &view.view()).unwrap();
        assert_eq!(filters.drawn(), std::slice::from_ref(&value));
        assert_eq!(sort.as_ref().unwrap().column, "GEO");
        // So the rows, the view, and the opening's entry ask the same.
        rows.take_spread(&filters, sort.as_ref());
        let asked = Rows::of(&view.view());
        assert_eq!(asked, Rows::of(&pivot.view()));
        assert_eq!(rows, asked);
        let entry = |at: usize| Rows::of(log.entries()[at].view.as_ref().unwrap());
        assert_eq!(entry(0), asked);
        assert_eq!(entry(1), Rows::of(&landed));
    }

    // One or the other alone is told too.
    let told = |pivot: &Controller| {
        let opening = Written::linked(pivot, None).over(&file()).unwrap();
        let mut view = opening.made(source());
        view.fit_to_table(room(WIDE));
        opening.settle(&mut view).unwrap();
        let mut log = Log::default();
        log.start(ALL_ROWS, view.view(), Origin::Link);
        let Some(Of::Grouping(grouping)) = &opening.of else {
            panic!("not a grouping");
        };
        spread(&mut view, &mut grouping.clone(), &file(), &orbits());
        let landed = view.view();
        opening.settle_spread(&mut view).unwrap();
        log.spread(ALL_ROWS, &landed, &view.view())
            .map(|(filters, sort)| (filters.len(), sort.is_some()))
    };
    let pivot = || pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    let mut filtered = pivot();
    filtered.add_filter(value).unwrap();
    assert_eq!(told(&filtered), Some((1, false)));
    let mut sorted = pivot();
    sorted.set_sort(Some((geo, Direction::Asc)));
    assert_eq!(told(&sorted), Some((0, true)));
}

#[test]
fn a_kept_views_time_has_a_bound() {
    let written = |at: u64| Written::kept(&plain(), &named("a"), "k1", at).text();
    assert_eq!(AT_MOST, 9_007_199_254_740_992);
    assert!(read(&written(AT_MOST), From::Kept).is_ok());
    assert_eq!(
        read(&written(AT_MOST + 1), From::Kept),
        Err(Unread::Unreadable(Why::Stamp))
    );
}

#[test]
fn going_back_to_a_kept_pivots_opening_gives_the_arrangement_it_was_kept_with() {
    use crate::log::{Log, Origin};

    // `written` opened as a kept pivot is, `meanwhile` done to it while its
    // values are read, each state logged; then each entry gone back to.
    let gone_back = |written: &Written, meanwhile: &dyn Fn(&mut Controller)| {
        let opening = written.over(&file()).unwrap();
        let mut view = opening.made(source());
        view.fit_to_table(room(WIDE));
        opening.settle(&mut view).unwrap();
        let mut log = Log::default();
        log.start(ALL_ROWS, view.view(), Origin::Device);
        meanwhile(&mut view);
        log.start(ALL_ROWS, view.view(), Origin::Device);
        let Some(Of::Grouping(grouping)) = &opening.of else {
            panic!("not a grouping");
        };
        spread(&mut view, &mut grouping.clone(), &file(), &orbits());
        let landed = view.view();
        opening.settle_spread(&mut view).unwrap();
        assert_eq!(log.spread(ALL_ROWS, &landed, &view.view()), None);
        let back = |at: usize| {
            let mut back = view.clone();
            back.restore(log.entries()[at].view.as_ref().unwrap())
                .unwrap();
            back
        };
        (back(0), back(1), view.clone())
    };

    // Its keys and its count hidden: the count too, back at its opening.
    let mut hidden = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    hidden.hide(0).unwrap();
    hidden.hide(1).unwrap();
    let written = Written::linked(&hidden, None);
    let (opening, _, view) = gone_back(&written, &|_| {});
    assert_eq!(view, hidden);
    assert_eq!(opening, hidden);
    // The key shown meanwhile is the visitor's, there and since.
    let (_, shown, view) = gone_back(&written, &|view| view.show(0).unwrap());
    assert_eq!((view.is_hidden(0), view.is_hidden(1)), (false, false));
    assert_eq!((shown.is_hidden(0), shown.is_hidden(1)), (false, false));

    // A spread column dragged to the front and pinned: there still.
    let mut moved = pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    moved.set_order(&[3, 0, 1], 1);
    let written = Written::linked(&moved, None);
    let (opening, _, view) = gone_back(&written, &|_| {});
    assert_eq!(view, moved);
    assert_eq!((opening.order(), opening.pinned()), (moved.order(), 1));
    // Arranged by the visitor meanwhile: the kept order is given over
    // theirs, in the view and in each entry alike.
    let (opening, arranged, view) = gone_back(&written, &|view| view.set_order(&[1, 0], 2));
    for back in [&opening, &arranged, &view] {
        assert_eq!((back.order(), back.pinned()), (moved.order(), 1));
    }
    // A kept order that names no spread column is given as the view opens
    // and not again, so what the visitor arranged since stays.
    let plain_order = Written::linked(
        &pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits()),
        None,
    );
    let (opening, arranged, view) = gone_back(&plain_order, &|view| view.set_order(&[1, 0], 1));
    assert_eq!((&opening.order()[..2], opening.pinned()), (&[0, 1][..], 2));
    for back in [&arranged, &view] {
        assert_eq!((&back.order()[..2], back.pinned()), (&[1, 0][..], 1));
    }
}

/// What a pivot's opening waits for its values with: the filters in any
/// order and the sort, on a value alone, whatever its layout.
#[test]
fn a_pivots_filters_and_sort_on_its_values_are_told_from_its_layout() {
    let pivot = || pivot_opened(by_country_across_orbit(), &file(), WIDE, &orbits());
    let opened = |view: &Controller| Written::linked(view, None).over(&file()).unwrap();
    let none = (Filters::new(), None);
    assert_eq!(opened(&pivot()).on_values(), none);

    let count = filter("count", Op::Gt, Values::One(number(2)));
    let more = filter("GEO", Op::Gt, Values::One(number(1)));
    let less = filter("GEO", Op::Lt, Values::One(number(9)));
    let mut counted = pivot();
    counted.add_filter(count.clone()).unwrap();
    counted.set_sort(Some((0, Direction::Asc)));
    assert_eq!(opened(&counted).on_values(), none);

    let geo = pivot()
        .columns()
        .iter()
        .position(|info| info.name == "GEO")
        .unwrap();
    let on = |filters: [&Filter; 2], width: Option<f32>| {
        let mut view = pivot();
        view.add_filter(count.clone()).unwrap();
        for filter in filters {
            view.add_filter(filter.clone()).unwrap();
        }
        view.set_sort(Some((geo, Direction::Asc)));
        if let Some(width) = width {
            let mut widths = vec![None; view.columns().len()];
            widths[0] = Some(gpui_kit::gpui::px(width));
            let (order, pinned) = (view.order().to_vec(), view.pinned());
            view.take(
                &seiza_tall_table::TallTableEvent::ColumnWidthsChanged(widths),
                &order,
                pinned,
            );
        }
        opened(&view)
    };
    let (one, other) = (on([&more, &less], None), on([&less, &more], Some(333.0)));
    assert_ne!(one, other);
    assert_eq!(one.on_values(), other.on_values());
    let (filters, sort) = one.on_values();
    assert_eq!(filters, Filters::from(vec![more.clone(), less]));
    assert_eq!(sort.unwrap().column, "GEO");
    // Another filter on the value is another view.
    let mut fewer = pivot();
    fewer.add_filter(more).unwrap();
    assert_ne!(opened(&fewer).on_values(), one.on_values());
}
