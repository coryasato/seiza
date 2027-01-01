use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array};

use super::*;
use crate::export::{Copy, Said, Saved};
use crate::read::testing::result;

fn column_of(name: &str, data_type: &str) -> Column {
    Column {
        sql: name.into(),
        label: name.into(),
        data_type: data_type.into(),
    }
}

fn written(column: &str, values: u64, words: &[&'static str]) -> Written {
    Written {
        column: column.into(),
        values,
        words: words.to_vec(),
    }
}

#[test]
fn only_columns_that_can_hold_a_float_are_counted() {
    let none = [
        "BIGINT",
        "DECIMAL(9,2)",
        "VARCHAR",
        "DATE",
        "TIMESTAMP",
        "JSON",
        "BIGINT[]",
        "STRUCT(a VARCHAR, b DATE)",
        // A map's key is text in JSON.
        "MAP(DOUBLE, VARCHAR)",
        // A type this doesn't read is written as DuckDB's text.
        "STRUCT(DOUBLE, DOUBLE)",
    ];
    let columns: Vec<Column> = none.iter().map(|name| column_of(name, name)).collect();
    assert_eq!(count_sql("w", &columns), None);
    assert!(!Texts::holding(&columns));
    for data_type in [
        "FLOAT",
        "DOUBLE",
        "FLOAT[768]",
        "STRUCT(a VARCHAR, b DOUBLE[])[]",
        "MAP(VARCHAR, FLOAT)",
        "UNION(n BIGINT, x DOUBLE)",
        "VARIANT",
        "STRUCT(v VARIANT)[]",
    ] {
        let columns = [column_of("id", "BIGINT"), column_of("x", data_type)];
        assert!(count_sql("w", &columns).is_some(), "{data_type}");
        assert!(Texts::holding(&columns), "{data_type}");
    }
}

#[test]
fn the_count_reads_the_views_rows_once_a_count_a_word() {
    let mut pivot = column_of("c0", "DOUBLE");
    pivot.label = "LEO/I".into();
    assert_eq!(
        count_sql("SELECT * FROM view.v1", &[column_of("id", "BIGINT"), pivot]).unwrap(),
        "SELECT count(*) FILTER (isnan(\"c0\")) AS n0_0, \
         count(*) FILTER ((isinf(\"c0\") AND \"c0\" > 0)) AS n0_1, \
         count(*) FILTER ((isinf(\"c0\") AND \"c0\" < 0)) AS n0_2 FROM (SELECT * FROM view.v1)"
    );
    let nested = count_sql("w", &[column_of("v", "FLOAT[]")]).unwrap();
    assert!(
        nested.starts_with(
            "SELECT coalesce(sum(coalesce(len(list_filter(\"v\", lambda __tycho_e0: \
             isnan(__tycho_e0))), 0)), 0)::BIGINT AS n0_0, "
        ),
        "{nested}"
    );
    // Each list's item under a name of its own.
    let deep = count_sql("w", &[column_of("v", "FLOAT[][]")]).unwrap();
    assert!(
        deep.contains(
            "list_transform(\"v\", lambda __tycho_e0: coalesce(len(list_filter(__tycho_e0, \
             lambda __tycho_e1: isnan(__tycho_e1))), 0))"
        ),
        "{deep}"
    );
    // A variant's words are looked for between the strings of its JSON.
    let variant = count_sql("w", &[column_of("v", "VARIANT")]).unwrap();
    assert!(
        variant.contains(
            "regexp_extract_all(CAST(to_json(\"v\") AS VARCHAR), '\"(?:[^\"\\\\]|\\\\.)*\"|[^\"]+')"
        ) && variant.contains(
            "CASE WHEN starts_with(__tycho_part, '\"') THEN 0 \
             ELSE len(regexp_extract_all(__tycho_part, 'NaN')) END"
        ),
        "{variant}"
    );
}

#[test]
fn a_counts_answer_names_the_columns_that_have_some_by_their_headers() {
    let mut pivot = column_of("c0", "DOUBLE");
    pivot.label = "LEO/I".into();
    let columns = [
        pivot,
        column_of("id", "BIGINT"),
        column_of("loss", "FLOAT"),
        column_of("clean", "DOUBLE"),
    ];
    let one = |n: i64| Arc::new(Int64Array::from(vec![n])) as ArrayRef;
    let answer = result(vec![
        ("n0_0", one(1_200)),
        ("n0_1", one(0)),
        ("n0_2", one(4)),
        ("n1_0", one(0)),
        ("n1_1", one(1)),
        ("n1_2", one(0)),
        ("n2_0", one(0)),
        ("n2_1", one(0)),
        ("n2_2", one(0)),
    ]);
    let texts = Texts::read(&answer, &columns).unwrap();
    assert_eq!(
        texts,
        Texts::Counted(vec![
            written("LEO/I", 1_204, &["NaN", "-Infinity"]),
            written("loss", 1, &["Infinity"]),
        ])
    );
    assert_eq!(
        texts.lines(),
        [
            "\"LEO/I\": 1,204 values written as text (NaN, -Infinity)",
            "\"loss\": 1 value written as text (Infinity)",
        ]
    );
    assert_eq!(
        texts.notice().unwrap(),
        "\"LEO/I\" and 1 more column have values written as text."
    );
    assert!(Texts::read(&result(vec![("n0_0", one(1))]), &columns).is_err());
}

#[test]
fn the_first_ten_columns_are_named_then_how_many_more() {
    let many = |count: usize| {
        Texts::Counted(
            (0..count)
                .map(|at| written(&format!("c{at}"), 2, &["NaN"]))
                .collect(),
        )
    };
    assert_eq!(many(10).lines().len(), 10);
    assert_eq!(many(11).lines()[10], "and 1 more column");
    let lines = many(1_210).lines();
    assert_eq!(
        (lines.len(), lines[10].as_str()),
        (11, "and 1,200 more columns")
    );
    // None found: nothing is said.
    assert!(many(0).lines().is_empty() && many(0).notice().is_none());
    assert!(Texts::None.lines().is_empty() && Texts::None.notice().is_none());
}

#[test]
fn a_saved_file_says_them_in_the_entry_the_notice_and_the_live_region() {
    let one = Texts::Counted(vec![written("apogee_km", 45, &["Infinity"])]);
    let saved = Said::Saved {
        name: "gcat-all-rows.jsonl".into(),
        to: Saved::Picked("gcat-all-rows.jsonl".into()),
        bytes: 22_000_000,
        copy: Copy::None,
        texts: one.clone(),
        emptied: Vec::new(),
    };
    // Export 16: the reply as it was, the line its own, the notice both.
    let line = "\"apogee_km\": 45 values written as text (Infinity)";
    assert_eq!(saved.words(), "Saved \"gcat-all-rows.jsonl\" · 22 MB");
    assert_eq!(saved.lines(), [line]);
    let notice = format!("Saved \"gcat-all-rows.jsonl\" · 22 MB. {line}.");
    assert_eq!(saved.notice().as_deref(), Some(notice.as_str()));
    assert_eq!(saved.news(), saved.notice());
    // Export 18, a download; its lines stay once its copy is gone.
    let sent = |copy, texts| Said::Sent {
        name: "runs.jsonl".into(),
        bytes: 410_000_000,
        copy,
        texts,
        emptied: Vec::new(),
    };
    assert_eq!(
        sent(Copy::Kept, Texts::Uncounted).notice().unwrap(),
        "Sent \"runs.jsonl\" to your downloads · 410 MB. \
         Any NaN or infinity was written as text. They weren't counted."
    );
    assert_eq!(sent(Copy::Gone, one).lines(), [line]);
    assert_eq!(
        sent(Copy::Kept, Texts::None).notice(),
        Some(sent(Copy::Kept, Texts::None).words())
    );
    assert!(Said::Stopped.lines().is_empty());
}

#[test]
fn a_value_that_can_hold_no_float_counts_none() {
    let nan = &WORDS[0];
    let of = |data_type: &str| held_sql("v", &types::read(data_type).unwrap().0, nan, 0);
    // A list, a map, a struct, and a union of none: 0, never a walk of them.
    for data_type in [
        "BIGINT[]",
        "MAP(VARCHAR, BIGINT)",
        "STRUCT(a BIGINT)",
        "UNION(n BIGINT, s VARCHAR)",
        "VARCHAR",
    ] {
        assert_eq!(of(data_type), "0", "{data_type}");
    }
    // A map's values are counted as a list's are, its keys never.
    assert_eq!(
        of("MAP(VARCHAR, DOUBLE)"),
        "coalesce(len(list_filter(map_values(v), lambda __tycho_e0: isnan(__tycho_e0))), 0)"
    );
    assert_eq!(
        of("MAP(VARCHAR, DOUBLE[])"),
        "coalesce(list_sum(list_transform(map_values(v), lambda __tycho_e0: \
         coalesce(len(list_filter(__tycho_e0, lambda __tycho_e1: isnan(__tycho_e1))), 0))), 0)"
    );
    // A struct's fields that can hold one, added.
    assert_eq!(
        of("STRUCT(a DOUBLE, b VARCHAR, c DOUBLE)"),
        "(CASE WHEN isnan(struct_extract(v, 'a')) THEN 1 ELSE 0 END + \
         CASE WHEN isnan(struct_extract(v, 'c')) THEN 1 ELSE 0 END)"
    );
}
