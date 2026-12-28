//! The SQL a line is written by, and its rows measured with none. What
//! DuckDB answers it, a value of each type at every depth, is
//! `just tycho export-check`.

use super::*;

fn column(sql: &str, label: &str, data_type: &str) -> Column {
    Column {
        sql: sql.into(),
        label: label.into(),
        data_type: data_type.into(),
    }
}

/// The SQL of a value `v` of `data_type`.
fn value(data_type: &str) -> String {
    value_sql("v", &types::read(data_type).unwrap().0, 0)
}

#[test]
fn a_line_is_one_concat_of_its_keys_and_values() {
    let sql = line_sql(&[column("id", "id", "BIGINT"), column("c0", "ok", "BOOLEAN")]);
    assert_eq!(
        sql,
        "concat('{\"id\":', coalesce(CAST(\"id\" AS VARCHAR), 'null'), \
         ',\"ok\":', coalesce(CAST(\"c0\" AS VARCHAR), 'null'), '}')"
    );
    assert!(!sql.contains("||"));
}

#[test]
fn a_header_is_written_as_json_escapes_it() {
    // Two alike but for case are two keys, each its own column's.
    let sql = line_sql(&[
        column("a", "say \"hi\"\\", "BIGINT"),
        column("b", "line\nend's", "BIGINT"),
        column("c0", "LEO/I", "BIGINT"),
        column("c1", "leo/i", "BIGINT"),
    ]);
    for key in [
        r#"'{"say \"hi\"\\":', coalesce(CAST("a""#,
        r#"',"line\nend''s":', coalesce(CAST("b""#,
        r#"',"LEO/I":', coalesce(CAST("c0""#,
        r#"',"leo/i":', coalesce(CAST("c1""#,
    ] {
        assert!(sql.contains(key), "{key} in {sql}");
    }
}

#[test]
fn a_flat_value_is_written_by_its_type() {
    assert_eq!(value("INTEGER"), "coalesce(CAST(v AS VARCHAR), 'null')");
    // `.50` is no JSON number.
    assert!(value("DECIMAL(2,2)").contains("regexp_replace("));
    for data_type in ["FLOAT", "DOUBLE"] {
        let sql = value(data_type);
        assert!(sql.contains("isnan(v) THEN '\"NaN\"'"), "{sql}");
        assert!(sql.contains("v > 0 THEN '\"Infinity\"'"), "{sql}");
        assert!(sql.contains("v < 0 THEN '\"-Infinity\"'"), "{sql}");
        assert!(sql.ends_with("ELSE 'null' END"), "{sql}");
    }
    // Every other is a string of DuckDB's text, an infinite date's too.
    let string = "coalesce(CAST(to_json(CAST(v AS VARCHAR)) AS VARCHAR), 'null')";
    for data_type in ["VARCHAR", "DATE", "TIME", "BLOB", "UUID", "INTERVAL"] {
        assert_eq!(value(data_type), string, "{data_type}");
    }
    assert!(value("TIMESTAMP").contains("replace(CAST(v AS VARCHAR), ' ', 'T')"));
    assert!(!value("TIMESTAMP").contains("'Z'"));
    assert!(value("TIMESTAMP WITH TIME ZONE").contains("'+00', 'Z'"));
    // A `JSON` column's own text, and a string where it isn't JSON.
    let json = value("JSON");
    assert!(json.starts_with("CASE WHEN json_valid("), "{json}");
    assert!(json.contains("chr(10), ' '"), "{json}");
    assert!(json.contains(string), "{json}");
}

/// A `DECIMAL(2,2)`'s text is `.10`, which JSON doesn't read: it gets its
/// zero, a grouping's `min` of one too, and a float doesn't pay for it.
#[test]
fn a_decimals_number_is_written_with_its_zero() {
    let of = |data_type: &str| line_sql(&[column("v", "v", data_type)]);
    assert!(of("DECIMAL(2,2)").contains("regexp_replace("));
    assert!(!of("DOUBLE").contains("regexp_replace("));
    assert_eq!(Measure::of("DOUBLE").bytes(".10"), 4);
    assert_eq!(Measure::of("DECIMAL(2,2)").bytes("-.05"), 5);
}

#[test]
fn a_type_it_cant_read_is_a_string() {
    let odd = "STRUCT(INTEGER, VARCHAR)";
    assert!(types::read(odd).is_none());
    assert_eq!(
        line_sql(&[column("v", "v", odd)]),
        "concat('{\"v\":', coalesce(CAST(to_json(CAST(\"v\" AS VARCHAR)) AS VARCHAR), 'null'), '}')"
    );
}

#[test]
fn a_variant_is_its_own_json_and_a_shape_its_text() {
    let sql = line_sql(&[column("v", "v", "VARIANT")]);
    assert!(
        sql.ends_with("ELSE coalesce(CAST(to_json(\"v\") AS VARCHAR), 'null') END, '}')"),
        "{sql}"
    );
    assert_eq!(Measure::of("VARIANT").bytes("{'a': 1}"), 8);
    let shape = "GEOMETRY('OGC:CRS84')";
    assert_eq!(
        line_sql(&[column("v", "v", shape)]),
        "concat('{\"v\":', coalesce(CAST(to_json(CAST(\"v\" AS VARCHAR)) AS VARCHAR), 'null'), '}')"
    );
    assert_eq!(Measure::of(shape).bytes("POINT (1 2)"), 13);
}

#[test]
fn a_nested_value_is_written_by_its_types_at_every_depth() {
    // Each depth's parameter its own, and a NULL list `null`, not `[]`.
    let sql = value("DOUBLE[][]");
    assert!(sql.starts_with("CASE WHEN v IS NULL THEN 'null' ELSE concat('['"));
    assert!(
        sql.contains("list_transform(v, lambda __tycho_e0:"),
        "{sql}"
    );
    assert!(
        sql.contains("list_transform(__tycho_e0, lambda __tycho_e1:"),
        "{sql}"
    );
    assert!(sql.contains("isnan(__tycho_e1) THEN '\"NaN\"'"), "{sql}");
    let sql = value("STRUCT(\"it's\" DOUBLE, t TIMESTAMP)");
    assert!(
        sql.contains("isnan(struct_extract(v, 'it''s')) THEN '\"NaN\"'"),
        "{sql}"
    );
    assert!(sql.contains("'{\"it''s\":'"), "{sql}");
    let sql = value("MAP(INTEGER, DOUBLE)");
    assert!(sql.contains("map_entries(v)"), "{sql}");
    assert!(
        sql.contains("to_json(CAST(struct_extract(__tycho_e0, 'key') AS VARCHAR))"),
        "{sql}"
    );
    let sql = value("UNION(n INTEGER, s VARCHAR)");
    assert!(sql.contains("WHEN 'n' THEN concat('{\"n\":'"), "{sql}");
    assert!(sql.contains("WHEN 's' THEN concat('{\"s\":'"), "{sql}");
}

#[test]
fn a_sample_counts_the_writers_own_lines() {
    let columns = [column("id", "id", "BIGINT")];
    let sql = sample_sql("FIRST", &columns);
    assert!(sql.contains(&line_sql(&columns)), "{sql}");
    assert!(
        sql.ends_with("FROM (SELECT * FROM (FIRST) LIMIT 2048))"),
        "{sql}"
    );
}

/// A page of text cells.
struct Page(Vec<Vec<Option<String>>>);

impl TallTablePage for Page {
    fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
        Some(match self.0.get(row)?.get(column)? {
            None => CellValue::Null,
            Some(text) => CellValue::Text(text.as_str().into()),
        })
    }

    fn heap_bytes(&self) -> usize {
        0
    }
}

fn page(rows: &[&[Option<&str>]]) -> Page {
    Page(
        rows.iter()
            .map(|row| row.iter().map(|cell| cell.map(str::to_owned)).collect())
            .collect(),
    )
}

#[test]
fn rows_held_are_measured_as_the_lines_they_make() {
    let columns = [
        (0, column("a", "a \"b\"", "VARCHAR")),
        (2, column("x", "x", "DOUBLE")),
        (3, column("j", "j", "JSON")),
    ];
    // The second place is a column hidden: no part of the file.
    let page = page(&[
        &[
            Some("q\"\n"),
            Some("hidden"),
            Some("-inf"),
            Some(r#"{"k":1}"#),
        ],
        &[None, Some("hidden"), Some("1.5"), None],
        &[Some("past"), None, None, None],
    ]);
    let lines = concat!(
        r#"{"a \"b\"":"q\"\n","x":"-Infinity","j":{"k":1}}"#,
        "\n",
        r#"{"a \"b\"":null,"x":1.5,"j":null}"#,
        "\n"
    );
    assert_eq!(
        held(&[(&page, 0..2)], &columns),
        Some(crate::export::Sample {
            rows: 2,
            bytes: lines.len() as u64
        })
    );
}

#[test]
fn a_nested_value_held_is_measured_never_under_its_json() {
    for (data_type, text, json) in [
        ("DOUBLE[]", "[0.5, 1.0, NULL]", "[0.5,1.0,null]"),
        ("VARCHAR[]", "[a, b]", r#"["a","b"]"#),
        (
            "STRUCT(\"role\" VARCHAR, n INTEGER)",
            "{'role': user, 'n': 2}",
            r#"{"role":"user","n":2}"#,
        ),
        (
            "MAP(VARCHAR, VARCHAR)",
            "{k=v, l=w}",
            r#"{"k":"v","l":"w"}"#,
        ),
        ("UNION(n INTEGER, s VARCHAR)", "x", r#"{"s":"x"}"#),
    ] {
        let bytes = Measure::of(data_type).bytes(text);
        let json = json.len() as u64;
        assert!(
            (json..=json + 6).contains(&bytes),
            "{data_type}: {bytes} for {json}"
        );
    }
}

#[test]
fn rows_held_with_a_value_cut_size_nothing() {
    let columns = |data_type| [(0, column("v", "v", data_type))];
    let whole = "x".repeat(crate::nested::PAGE_CHARS - 1);
    let long = "x".repeat(crate::nested::PAGE_CHARS);
    let of = |text: &str| page(&[&[Some("short")], &[Some(text)]]);
    let (fits, past) = (of(&whole), of(&long));
    assert!(held(&[(&fits, 0..2)], &columns("VARCHAR[]")).is_some());
    assert!(cut(&[(&past, 0..2)], &columns("VARCHAR[]")));
    assert!(held(&[(&past, 0..2)], &columns("VARCHAR[]")).is_none());
    // Cut in a row not taken, or long in a column no page cuts.
    assert!(held(&[(&past, 0..1)], &columns("VARCHAR[]")).is_some());
    assert!(held(&[(&past, 0..2)], &columns("VARCHAR")).is_some());
}
