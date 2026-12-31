use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array};
use seiza_duckdb::sql::ColumnInfo;

use super::*;
use crate::read::testing::{result, strings};

fn ints(values: &[i64]) -> ArrayRef {
    Arc::new(Int64Array::from(values.to_vec()))
}

fn column(name: &str, data_type: &str, read: Read) -> Column {
    Column {
        name: name.into(),
        data_type: data_type.into(),
        read,
        words: false,
        words_alone: false,
        earlier: Vec::new(),
    }
}

/// `column`, a value of it one of the words.
fn worded(column: Column) -> Column {
    Column {
        words: true,
        ..column
    }
}

/// A column whose first chunk held the words alone.
fn alone(column: Column) -> Column {
    Column {
        words_alone: true,
        ..worded(column)
    }
}

/// After the words alone, a whole number a double would round is a misfit,
/// its digits kept as text; once decimals were seen, it's a decimal.
#[test]
fn a_whole_number_past_a_doubles_after_the_words_alone_is_a_misfit() {
    let held = |values, words, numbers, decimals| Held {
        values,
        words,
        numbers,
        decimals,
        ..Held::default()
    };
    let only = Column::of(&info("x", "VARCHAR"), &held(3, 3, 0, 0));
    assert_eq!(only, alone(column("x", "DOUBLE", Read::Decimal)));
    let among = Column::of(&info("x", "JSON"), &held(3, 1, 2, 1));
    assert_eq!(among, worded(column("x", "DOUBLE", Read::Decimal)));
    let rounds = "WHEN regexp_full_match(CAST(\"x\" AS VARCHAR), '-?[0-9]{16,}') AND \
                  coalesce(abs(TRY_CAST(CAST(\"x\" AS VARCHAR) AS HUGEINT)) > 9007199254740992, true) \
                  THEN error('tycho-json value 0') WHEN json_type(\"x\") IN";
    assert!(
        only.guard(0).unwrap().contains(rounds),
        "{:?}",
        only.guard(0)
    );
    assert!(!among.guard(0).unwrap().contains("HUGEINT"));
    // A key with no value till a later chunk brings the words alone.
    let mut columns = [column("x", "JSON", Read::Pending)];
    widen(&mut columns, Misfit::Pending(0), Some(&only), 10).unwrap();
    assert!(columns[0].words && columns[0].words_alone);
}

fn info(name: &str, data_type: &str) -> ColumnInfo {
    ColumnInfo::new(name, data_type)
}

#[test]
fn the_first_chunk_is_sniffed_whole_and_its_keys_read_beside_it() {
    assert_eq!(
        sniff_sql("tycho/file-3-0.jsonl"),
        "DESCRIBE SELECT * FROM read_json('tycho/file-3-0.jsonl', format = 'newline_delimited', \
         records = true, map_inference_threshold = -1, sample_size = -1)"
    );
    assert_eq!(chunk_file(3, 0), "tycho/file-3-0.jsonl");
    let answer = result(vec![
        ("column_name", strings(&[Some("id"), Some("meta")])),
        (
            "column_type",
            strings(&[Some("BIGINT"), Some("STRUCT(lang VARCHAR)")]),
        ),
        ("null", strings(&[Some("YES"), Some("YES")])),
    ]);
    assert_eq!(
        sniffed(&answer).unwrap(),
        vec![info("id", "BIGINT"), info("meta", "STRUCT(lang VARCHAR)")]
    );
    assert_eq!(
        keys_sql("tycho/it's.jsonl"),
        "SELECT key, min(line) AS line FROM (SELECT row_number() OVER () - 1 AS line, \
         unnest(json_keys(json)) AS key FROM read_ndjson_objects('tycho/it''s.jsonl')) \
         GROUP BY key ORDER BY line, key"
    );
    let answer = result(vec![
        ("key", strings(&[Some("a"), Some("late")])),
        ("line", ints(&[0, 5])),
    ]);
    assert_eq!(
        keys(&answer).unwrap(),
        vec![
            Key {
                name: "a".into(),
                row: 0
            },
            Key {
                name: "late".into(),
                row: 5
            }
        ]
    );
}

#[test]
fn keys_duckdb_cant_name_apart_refuse_the_open_by_name() {
    assert_eq!(unnamable(["id", "name", "Score"]), None);
    // DuckDB sniffs `Name`, `name_1`, `NAME_2`, and reads the last two as
    // NULL once the columns are fixed.
    let case = unnamable(["id", "Name", "name", "x", "NAME"]).unwrap();
    assert_eq!(
        case,
        Unnamable::Case(vec!["Name".into(), "name".into(), "NAME".into()])
    );
    assert_eq!(
        case.refusal("people.jsonl"),
        "people.jsonl has keys that differ only by their case: \"Name\", \"name\", \"NAME\". Tycho can't show them all."
    );
    // Only ASCII case, as DuckDB folds names.
    assert_eq!(unnamable(["É", "é"]), None);
    assert_eq!(unnamable(["a", ""]), Some(Unnamable::Empty));
    assert_eq!(
        Unnamable::Empty.refusal("a.jsonl"),
        "a.jsonl has a key that is empty. Tycho can't show it as a column."
    );
    // A NUL is said as an escape, never written into the line.
    let nul = unnamable(["a\0b"]).unwrap();
    assert_eq!(
        nul.refusal("a.jsonl"),
        "a.jsonl has a key holding a NUL character, \"a\\u0000b\". Tycho can't show it as a column."
    );
}

#[test]
fn each_sniffed_type_is_read_as_it_is_stored() {
    let of = |data_type: &str, holds: bool, times: bool| {
        let held = Held {
            values: u64::from(holds),
            times: u64::from(times),
            ..Held::default()
        };
        let column = Column::of(&info("c", data_type), &held);
        (column.data_type, column.read)
    };
    let pair = |data_type: &str, read| (data_type.to_owned(), read);
    // Guarded: DuckDB's fixed read changes these with no error.
    assert_eq!(of("BIGINT", true, false), pair("BIGINT", Read::Integer));
    assert_eq!(of("UBIGINT", true, false), pair("BIGINT", Read::Integer));
    assert_eq!(of("INTEGER", true, false), pair("BIGINT", Read::Integer));
    assert_eq!(of("DOUBLE", true, false), pair("DOUBLE", Read::Decimal));
    assert_eq!(of("BOOLEAN", true, false), pair("BOOLEAN", Read::Boolean));
    // Held to their type by DuckDB.
    for data_type in ["VARCHAR", "UUID"] {
        assert_eq!(of(data_type, true, false), pair(data_type, Read::Typed));
    }
    // Read as text and cast: a fixed read drops a later value's offset, a
    // date's time, a time of day's offset.
    assert_eq!(of("TIMESTAMP", true, false), pair("TIMESTAMP", Read::Time));
    assert_eq!(
        of("TIMESTAMP WITH TIME ZONE", true, false),
        pair("TIMESTAMP", Read::Time)
    );
    assert_eq!(of("DATE", true, false), pair("DATE", Read::Date));
    assert_eq!(of("TIME", true, false), pair("TIME", Read::Clock));
    // A nested key kept as the file's own JSON, whatever DuckDB typed it.
    for data_type in [
        "STRUCT(a BIGINT, b STRUCT(c VARCHAR))",
        "STRUCT(\"role\" VARCHAR, content VARCHAR)[]",
        "DOUBLE[]",
        "JSON[]",
        "MAP(VARCHAR, JSON)",
        "BIGINT[][]",
    ] {
        assert_eq!(
            of(data_type, true, false),
            pair("JSON", Read::Typed),
            "{data_type}"
        );
    }
    // `JSON` with a value is a key of mixed kinds, kept as it is; with
    // none, a key typed when one comes.
    assert_eq!(of("JSON", true, false), pair("JSON", Read::Mixed));
    assert_eq!(of("JSON", false, false), pair("JSON", Read::Pending));
    assert_eq!(of("\"NULL\"", false, false), pair("JSON", Read::Pending));
    // Text whose every value is an ISO time.
    assert_eq!(of("VARCHAR", true, true), pair("TIMESTAMP", Read::Time));
}

#[test]
fn decimals_with_the_words_or_the_words_alone_are_numbers() {
    let of = |data_type: &str, values, words, numbers, decimals, times| {
        let held = Held {
            values,
            times,
            words,
            numbers,
            decimals,
            ..Held::default()
        };
        let column = Column::of(&info("c", data_type), &held);
        assert_eq!(column.words, words > 0, "{data_type}");
        (column.data_type, column.read)
    };
    let number = ("DOUBLE".to_owned(), Read::Decimal);
    // Decimals beside them; a whole number among the decimals too.
    assert_eq!(of("JSON", 5, 2, 3, 1, 0), number);
    // The words alone, before a date or a time is looked for: the
    // infinities are sniffed as a `DATE`, and each casts to a time.
    assert_eq!(of("DATE", 3, 3, 0, 0, 0), number);
    assert_eq!(of("VARCHAR", 3, 3, 0, 0, 3), number);
    // Whole numbers beside them keep their digits, as `JSON`; so does any
    // column with other text or another kind.
    let mixed = ("JSON".to_owned(), Read::Mixed);
    assert_eq!(of("JSON", 5, 2, 3, 0, 0), mixed);
    assert_eq!(of("JSON", 6, 2, 3, 1, 0), mixed);
    // No word: as before.
    assert_eq!(of("JSON", 3, 0, 3, 3, 0), mixed);
    assert_eq!(of("JSON", 0, 0, 0, 0, 0), ("JSON".into(), Read::Pending));
    // Dates and times with an infinite one, and text with a word.
    assert_eq!(of("DATE", 3, 1, 0, 0, 0), ("DATE".into(), Read::Date));
    assert_eq!(
        of("VARCHAR", 3, 1, 0, 0, 3),
        ("TIMESTAMP".into(), Read::Time)
    );
    // Dates beside `inf`, each of which casts to a time, are text.
    let days = Held {
        values: 3,
        times: 3,
        days: 3,
        ..Held::default()
    };
    assert_eq!(Column::of(&info("c", "VARCHAR"), &days).read, Read::Typed);
    assert_eq!(
        of("VARCHAR", 3, 1, 0, 0, 1),
        ("VARCHAR".into(), Read::Typed)
    );
}

#[test]
fn a_chunks_words_are_noted_in_every_column_of_decimals_that_holds_one() {
    let mut columns = vec![
        column("loss", "DOUBLE", Read::Decimal),
        column("norm", "DOUBLE", Read::Decimal),
        column("rate", "DOUBLE", Read::Decimal),
        column("step", "BIGINT", Read::Integer),
    ];
    let chunk = [
        worded(column("norm", "JSON", Read::Mixed)),
        column("rate", "DOUBLE", Read::Decimal),
        worded(column("step", "JSON", Read::Mixed)),
    ];
    note_words(&mut columns, 0, &chunk);
    let words: Vec<bool> = columns.iter().map(|column| column.words).collect();
    assert_eq!(words, [true, true, false, false]);
    // Noted, not widened; a later text widens it, its words kept as the
    // file wrote them.
    assert_eq!(widen(&mut columns, Misfit::Word(0), None, 40), None);
    widen(&mut columns, Misfit::Value(0), None, 40).unwrap();
    assert_eq!(
        earlier_text(&columns[0], "\"loss\"", "r", 0).unwrap(),
        "CASE WHEN r < 40 THEN CASE CAST(TRY_CAST(\"loss\" AS DOUBLE) AS VARCHAR) \
         WHEN 'nan' THEN 'NaN' WHEN 'inf' THEN 'Infinity' WHEN '-inf' THEN '-Infinity' \
         ELSE CAST(TRY_CAST(\"loss\" AS DOUBLE) AS VARCHAR) END ELSE \"loss\" END"
    );
    // A key with no value yet, its first one a word.
    let mut pending = vec![column("gone", "JSON", Read::Pending)];
    let sniffed = worded(column("gone", "DOUBLE", Read::Decimal));
    widen(&mut pending, Misfit::Pending(0), Some(&sniffed), 40).unwrap();
    assert_eq!(pending, [sniffed]);
}

#[test]
fn a_chunks_text_and_json_columns_are_read_once_more_for_their_values() {
    let sniffed = [
        info("id", "BIGINT"),
        info("at", "VARCHAR"),
        info("error", "JSON"),
        info("name", "VARCHAR"),
        info("mixed", "JSON"),
        info("day", "DATE"),
        info("loss", "JSON"),
    ];
    assert_eq!(
        typing_sql("f.jsonl", &sniffed).unwrap(),
        "SELECT count(\"at\") AS v0, count(*) FILTER (\"at\" IN ('NaN', 'Infinity', '-Infinity')) AS w0, \
         count(CAST(TRY_CAST(\"at\" AS TIMESTAMPTZ) AS TIMESTAMP)) AS t0, \
         count(*) FILTER (regexp_full_match(trim(\"at\"), '[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}|-?(?i:infinity)|-?(?i:inf)')) AS d0, \
         count(\"error\") AS v1, count(*) FILTER (CAST(\"error\" AS VARCHAR) IN ('\"NaN\"', '\"Infinity\"', '\"-Infinity\"')) AS w1, \
         count(*) FILTER (json_type(\"error\") IN ('UBIGINT', 'BIGINT', 'DOUBLE')) AS n1, \
         count(*) FILTER (json_type(\"error\") = 'DOUBLE' AND NOT regexp_full_match(CAST(\"error\" AS VARCHAR), '-?[0-9]+')) AS d1, \
         count(\"name\") AS v2, count(*) FILTER (\"name\" IN ('NaN', 'Infinity', '-Infinity')) AS w2, \
         count(CAST(TRY_CAST(\"name\" AS TIMESTAMPTZ) AS TIMESTAMP)) AS t2, \
         count(*) FILTER (regexp_full_match(trim(\"name\"), '[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}|-?(?i:infinity)|-?(?i:inf)')) AS d2, \
         count(\"mixed\") AS v3, count(*) FILTER (CAST(\"mixed\" AS VARCHAR) IN ('\"NaN\"', '\"Infinity\"', '\"-Infinity\"')) AS w3, \
         count(*) FILTER (json_type(\"mixed\") IN ('UBIGINT', 'BIGINT', 'DOUBLE')) AS n3, \
         count(*) FILTER (json_type(\"mixed\") = 'DOUBLE' AND NOT regexp_full_match(CAST(\"mixed\" AS VARCHAR), '-?[0-9]+')) AS d3, \
         count(\"day\") AS v4, count(*) FILTER (\"day\" IN ('NaN', 'Infinity', '-Infinity')) AS w4, \
         count(\"loss\") AS v5, count(*) FILTER (CAST(\"loss\" AS VARCHAR) IN ('\"NaN\"', '\"Infinity\"', '\"-Infinity\"')) AS w5, \
         count(*) FILTER (json_type(\"loss\") IN ('UBIGINT', 'BIGINT', 'DOUBLE')) AS n5, \
         count(*) FILTER (json_type(\"loss\") = 'DOUBLE' AND NOT regexp_full_match(CAST(\"loss\" AS VARCHAR), '-?[0-9]+')) AS d5 \
         FROM read_json('f.jsonl', format = 'newline_delimited', records = true, \
         columns = {'at': 'VARCHAR', 'error': 'JSON', 'name': 'VARCHAR', 'mixed': 'JSON', \
         'day': 'VARCHAR', 'loss': 'JSON'})"
    );
    assert_eq!(typing_sql("f.jsonl", &[info("id", "BIGINT")]), None);
    let answer = result(vec![
        ("v0", ints(&[3])),
        ("w0", ints(&[0])),
        ("t0", ints(&[3])),
        ("d0", ints(&[1])),
        ("v1", ints(&[0])),
        ("w1", ints(&[0])),
        ("n1", ints(&[0])),
        ("d1", ints(&[0])),
        ("v2", ints(&[3])),
        ("w2", ints(&[0])),
        ("t2", ints(&[1])),
        ("d2", ints(&[0])),
        ("v3", ints(&[2])),
        ("w3", ints(&[0])),
        ("n3", ints(&[1])),
        ("d3", ints(&[0])),
        ("v4", ints(&[3])),
        ("w4", ints(&[1])),
        ("v5", ints(&[3])),
        ("w5", ints(&[2])),
        ("n5", ints(&[1])),
        ("d5", ints(&[1])),
    ]);
    let columns = typed(&sniffed, Some(&answer)).unwrap();
    let reads: Vec<(&str, &str, Read)> = columns
        .iter()
        .map(|column| (column.name.as_str(), column.data_type.as_str(), column.read))
        .collect();
    assert_eq!(
        reads,
        vec![
            ("id", "BIGINT", Read::Integer),
            ("at", "TIMESTAMP", Read::Time),
            ("error", "JSON", Read::Pending),
            ("name", "VARCHAR", Read::Typed),
            ("mixed", "JSON", Read::Mixed),
            ("day", "DATE", Read::Date),
            ("loss", "DOUBLE", Read::Decimal),
        ]
    );
    assert_eq!(
        infos(&columns)[1],
        info("at", "TIMESTAMP"),
        "a page reads the stored type"
    );
    assert!(typed(&sniffed, None).is_err());
    assert_eq!(
        typed(&[info("id", "BIGINT")], None).unwrap(),
        vec![column("id", "BIGINT", Read::Integer)]
    );
}

#[test]
fn every_chunk_is_read_with_its_columns_fixed_and_guarded() {
    let columns = [
        column("id", "BIGINT", Read::Integer),
        column("score", "DOUBLE", Read::Decimal),
        column("ok", "BOOLEAN", Read::Boolean),
        column("at", "TIMESTAMP", Read::Time),
        column("error", "JSON", Read::Pending),
        column("name", "VARCHAR", Read::Typed),
        column("meta", "JSON", Read::Typed),
        column("day", "DATE", Read::Date),
        column("clock", "TIME", Read::Clock),
        worded(column("loss", "DOUBLE", Read::Decimal)),
    ];
    assert_eq!(
        create_sql("tycho_csv.f3.c1", "tycho/file-3-1.jsonl", &columns, None),
        "CREATE TABLE tycho_csv.f3.c1 AS SELECT * REPLACE (\
         CASE WHEN \"id\" IS NULL THEN NULL WHEN json_type(\"id\") IN ('UBIGINT', 'BIGINT') \
         THEN coalesce(TRY_CAST(\"id\" AS BIGINT), error('tycho-json value 0')) \
         WHEN json_type(\"id\") = 'DOUBLE' THEN error('tycho-json decimal 0') \
         ELSE error('tycho-json value 0') END AS \"id\", \
         CASE WHEN \"score\" IS NULL THEN NULL WHEN json_type(\"score\") IN ('UBIGINT', 'BIGINT', 'DOUBLE') \
         THEN CAST(\"score\" AS DOUBLE) WHEN CAST(\"score\" AS VARCHAR) IN ('\"NaN\"', '\"Infinity\"', '\"-Infinity\"') \
         THEN error('tycho-json word 1') ELSE error('tycho-json value 1') END AS \"score\", \
         CASE WHEN \"ok\" IS NULL THEN NULL WHEN json_type(\"ok\") = 'BOOLEAN' \
         THEN CAST(\"ok\" AS BOOLEAN) ELSE error('tycho-json value 2') END AS \"ok\", \
         CASE WHEN \"at\" IS NULL THEN NULL ELSE coalesce(CAST(TRY_CAST(\"at\" AS TIMESTAMPTZ) AS TIMESTAMP), \
         error('tycho-json value 3')) END AS \"at\", \
         CASE WHEN \"error\" IS NULL THEN CAST(NULL AS JSON) ELSE error('tycho-json pending 4') END AS \"error\", \
         CASE WHEN \"day\" IS NULL THEN NULL ELSE coalesce(CASE WHEN regexp_full_match(trim(\"day\"), \
         '[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}|-?(?i:infinity)') THEN TRY_CAST(\"day\" AS DATE) END, error('tycho-json value 7')) END AS \"day\", \
         CASE WHEN \"clock\" IS NULL THEN NULL ELSE coalesce(CASE WHEN regexp_full_match(trim(\"clock\"), \
         '[0-9]{1,2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?') THEN TRY_CAST(\"clock\" AS TIME) END, error('tycho-json value 8')) END AS \"clock\", \
         CASE WHEN \"loss\" IS NULL THEN NULL WHEN json_type(\"loss\") IN ('UBIGINT', 'BIGINT', 'DOUBLE') \
         THEN CAST(\"loss\" AS DOUBLE) WHEN CAST(\"loss\" AS VARCHAR) IN ('\"NaN\"', '\"Infinity\"', '\"-Infinity\"') \
         THEN CAST(\"loss\" AS DOUBLE) ELSE error('tycho-json value 9') END AS \"loss\") \
         FROM read_json('tycho/file-3-1.jsonl', format = 'newline_delimited', records = true, \
         columns = {'id': 'JSON', 'score': 'JSON', 'ok': 'JSON', 'at': 'VARCHAR', 'error': 'JSON', \
         'name': 'VARCHAR', 'meta': 'JSON', 'day': 'VARCHAR', 'clock': 'VARCHAR', 'loss': 'JSON'})"
    );
    // A file with its own `rowid` numbers its rows as a CSV's does, and a
    // file of nothing guarded reads `*`.
    assert_eq!(
        create_sql(
            "t",
            "f",
            &[column("rowid", "VARCHAR", Read::Typed)],
            Some("__tycho_row")
        ),
        "CREATE TABLE t AS SELECT row_number() OVER () - 1 AS __tycho_row, * \
         FROM read_json('f', format = 'newline_delimited', records = true, columns = {'rowid': 'VARCHAR'})"
    );
    // A key's own quote, in its name and in its `columns` entry.
    assert!(
        create_sql("t", "f", &[column("it's \"n\"", "BIGINT", Read::Integer)], None)
            .contains("AS \"it's \"\"n\"\"\") FROM read_json('f', format = 'newline_delimited', records = true, columns = {'it''s \"n\"': 'JSON'})")
    );
}

#[test]
fn the_copied_sql_reads_the_file_as_the_load_ended_with_it() {
    let columns = [
        column("id", "BIGINT", Read::Integer),
        column("score", "DOUBLE", Read::Decimal),
        column("ok", "BOOLEAN", Read::Boolean),
        column("at", "TIMESTAMP", Read::Time),
        column("error", "JSON", Read::Pending),
        column("name", "VARCHAR", Read::Typed),
        column("meta", "JSON", Read::Typed),
        column("day", "DATE", Read::Date),
        column("clock", "TIME", Read::Clock),
        column("kinds", "JSON", Read::Mixed),
    ];
    assert_eq!(
        copied_sql("evals.jsonl", &columns, ""),
        "(SELECT * REPLACE (CAST(\"id\" AS BIGINT) AS \"id\", CAST(\"score\" AS DOUBLE) AS \"score\", \
         CAST(\"ok\" AS BOOLEAN) AS \"ok\", CAST(TRY_CAST(\"at\" AS TIMESTAMPTZ) AS TIMESTAMP) AS \"at\", \
         CAST(\"day\" AS DATE) AS \"day\", CAST(\"clock\" AS TIME) AS \"clock\") \
         FROM read_json('evals.jsonl', format = 'newline_delimited', records = true, \
         columns = {'id': 'JSON', 'score': 'JSON', 'ok': 'JSON', 'at': 'VARCHAR', 'error': 'JSON', \
         'name': 'VARCHAR', 'meta': 'JSON', 'day': 'VARCHAR', 'clock': 'VARCHAR', 'kinds': 'JSON'}))"
    );
    // Nothing cast: `*`, and the file's own quote in its name.
    assert_eq!(
        copied_sql("it's.jsonl", &[column("name", "VARCHAR", Read::Typed)], ""),
        "(SELECT * FROM read_json('it''s.jsonl', format = 'newline_delimited', records = true, \
         columns = {'name': 'VARCHAR'}))"
    );
}

#[test]
fn rows_before_a_widening_to_text_read_as_their_tables_stored_them() {
    // `at`: times until row 100, text after;
    // `n`: whole numbers until 50, decimals until 200, text after.
    let mut columns = vec![
        column("at", "TIMESTAMP", Read::Time),
        column("n", "BIGINT", Read::Integer),
        column("day", "DATE", Read::Date),
        column("error", "JSON", Read::Pending),
    ];
    widen(&mut columns, Misfit::Value(0), None, 100).unwrap();
    widen(&mut columns, Misfit::Decimal(1), None, 50).unwrap();
    widen(&mut columns, Misfit::Value(1), None, 200).unwrap();
    // A key with no value yet keeps no earlier read.
    let sniffed = column("error", "VARCHAR", Read::Typed);
    widen(&mut columns, Misfit::Pending(3), Some(&sniffed), 300).unwrap();
    assert_eq!(
        columns[1].earlier,
        [
            Earlier {
                read: Read::Integer,
                data_type: "BIGINT".into(),
                words: false,
                until: 50
            },
            Earlier {
                read: Read::Decimal,
                data_type: "DOUBLE".into(),
                words: false,
                until: 200
            }
        ]
    );
    assert!(columns[2].earlier.is_empty() && columns[3].earlier.is_empty());
    assert_eq!(
        earlier_text(&columns[0], "\"at\"", "r", 0).unwrap(),
        "CASE WHEN r < 100 THEN CAST(CAST(TRY_CAST(\"at\" AS TIMESTAMPTZ) AS TIMESTAMP) AS VARCHAR) ELSE \"at\" END"
    );
    // Each earlier read in its own rows, those past `from` alone.
    assert_eq!(
        earlier_text(&columns[1], "\"n\"", "r", 0).unwrap(),
        "CASE WHEN r < 50 THEN CAST(TRY_CAST(\"n\" AS BIGINT) AS VARCHAR) \
         WHEN r < 200 THEN CAST(TRY_CAST(\"n\" AS DOUBLE) AS VARCHAR) ELSE \"n\" END"
    );
    assert_eq!(
        earlier_text(&columns[1], "\"n\"", "r", 120).unwrap(),
        "CASE WHEN r < 200 THEN CAST(TRY_CAST(\"n\" AS DOUBLE) AS VARCHAR) ELSE \"n\" END"
    );
    assert_eq!(earlier_text(&columns[1], "\"n\"", "r", 200), None);
    // A chunk read again from row 150 reads `n`'s rows before 200 as
    // decimals; one past every widening reads the file's text.
    let create = create_sql_at("t", "f", &columns, None, 150);
    assert!(
        create.contains("CASE WHEN (150 + row_number() OVER () - 1) < 200 THEN CAST(TRY_CAST(\"n\" AS DOUBLE) AS VARCHAR) ELSE \"n\" END AS \"n\""),
        "{create}"
    );
    assert!(!create.contains("\"at\" AS TIMESTAMPTZ"), "{create}");
    assert!(!create_sql_at("t", "f", &columns, None, 300).contains("row_number"));
    // The copied SQL, over the whole file.
    let copied = copied_sql("evals.jsonl", &columns, "");
    assert!(
        copied.contains("CASE WHEN (row_number() OVER () - 1) < 100 THEN CAST(CAST(TRY_CAST(\"at\" AS TIMESTAMPTZ) AS TIMESTAMP) AS VARCHAR) ELSE \"at\" END AS \"at\""),
        "{copied}"
    );
}

#[test]
fn a_guards_misfit_is_read_from_its_first_line_alone() {
    assert_eq!(
        misfit("Invalid Input Error: tycho-json decimal 3"),
        Some(Misfit::Decimal(3))
    );
    assert_eq!(misfit("tycho-json value 12"), Some(Misfit::Value(12)));
    assert_eq!(
        misfit("Invalid Input Error: tycho-json pending 0\nmore"),
        Some(Misfit::Pending(0))
    );
    // DuckDB's own error, quoting a value that holds the guard's words.
    assert_eq!(
        misfit(
            "Invalid Input Error: JSON transform error in file \"f\", in line 2: Failed to cast value to numerical: \"tycho-json value 1\""
        ),
        None
    );
    assert_eq!(misfit("Invalid Input Error: tycho-json other 1"), None);
}

#[test]
fn a_misfit_widens_its_column_from_its_chunk() {
    let mut columns = vec![
        column("n", "BIGINT", Read::Integer),
        column("ok", "BOOLEAN", Read::Boolean),
        column("error", "JSON", Read::Pending),
        column("note", "VARCHAR", Read::Typed),
    ];
    // A decimal among whole numbers: to decimals, guarded as decimals.
    assert_eq!(
        widen(&mut columns, Misfit::Decimal(0), None, 40),
        Some(Widened {
            column: "n".into(),
            data_type: "DOUBLE".into(),
            rows: 40
        })
    );
    assert_eq!(columns[0].read, Read::Decimal);
    // Then text in it: to text, read as DuckDB reads text.
    assert_eq!(
        widen(&mut columns, Misfit::Value(0), None, 40)
            .unwrap()
            .data_type,
        "VARCHAR"
    );
    assert_eq!(columns[0].read, Read::Typed);
    assert_eq!(widen(&mut columns, Misfit::Value(0), None, 40), None);
    assert_eq!(widen(&mut columns, Misfit::Value(3), None, 40), None);
    // A key with no value takes the type its chunk's sniff gives it.
    assert_eq!(widen(&mut columns, Misfit::Pending(2), None, 40), None);
    let still = column("error", "JSON", Read::Pending);
    assert_eq!(
        widen(&mut columns, Misfit::Pending(2), Some(&still), 40),
        None
    );
    let text = column("error", "VARCHAR", Read::Typed);
    assert_eq!(
        widen(&mut columns, Misfit::Pending(2), Some(&text), 40),
        Some(Widened {
            column: "error".into(),
            data_type: "VARCHAR".into(),
            rows: 40
        })
    );
    let whole = column("n", "BIGINT", Read::Integer);
    let mut pending = vec![column("retries", "JSON", Read::Pending)];
    widen(&mut pending, Misfit::Pending(0), Some(&whole), 40).unwrap();
    assert_eq!(pending[0], column("retries", "BIGINT", Read::Integer));
    assert_eq!(widen(&mut columns, Misfit::Value(9), None, 40), None);
}

#[test]
fn whole_numbers_widen_to_decimals_and_anything_else_to_text() {
    assert_eq!(widened_type("BIGINT", "DOUBLE"), Some("DOUBLE"));
    assert_eq!(widened_type("BIGINT", "VARCHAR"), Some("VARCHAR"));
    assert_eq!(widened_type("DOUBLE", "BIGINT"), None);
    assert_eq!(widened_type("DOUBLE", "BOOLEAN"), Some("VARCHAR"));
    // A decimal among anything but whole numbers: text.
    assert_eq!(widened_type("BOOLEAN", "DOUBLE"), Some("VARCHAR"));
    assert_eq!(widened_type("DATE", "VARCHAR"), Some("VARCHAR"));
    assert_eq!(widened_type("TIMESTAMP", "DATE"), None);
    assert_eq!(widened_type("DATE", "TIMESTAMP"), Some("VARCHAR"));
    assert_eq!(widened_type("UUID", "UUID"), None);
    assert_eq!(widened_type("VARCHAR", "BIGINT"), None);
    assert_eq!(widened_type("JSON", "BIGINT"), None);
}

#[test]
fn a_misfit_duckdb_names_no_column_of_is_found_by_the_chunks_sniff() {
    let columns = [
        column("id", "BIGINT", Read::Integer),
        column("key", "UUID", Read::Typed),
        column("uuid", "UUID", Read::Typed),
        column("at", "TIMESTAMP", Read::Time),
        column("meta", "JSON", Read::Typed),
        column("name", "VARCHAR", Read::Typed),
        column("gone", "UUID", Read::Typed),
        column("mixed", "JSON", Read::Mixed),
        column("day", "DATE", Read::Date),
    ];
    let chunk = [
        // Read as JSON or text, which take anything: its guard names it.
        column("id", "VARCHAR", Read::Typed),
        column("key", "VARCHAR", Read::Typed),
        // A key the chunk holds no value of fits.
        column("uuid", "JSON", Read::Pending),
        column("at", "VARCHAR", Read::Typed),
        column("day", "VARCHAR", Read::Typed),
        column("meta", "BIGINT", Read::Integer),
        column("name", "BIGINT", Read::Integer),
        column("mixed", "BIGINT", Read::Integer),
    ];
    assert_eq!(by_sniff(&columns, &chunk), vec![(1, "VARCHAR")]);
    let mut columns = columns.to_vec();
    assert_eq!(
        widen_to(&mut columns, 1, "VARCHAR", 40),
        Some(Widened {
            column: "key".into(),
            data_type: "VARCHAR".into(),
            rows: 40
        })
    );
    assert_eq!(columns[1].read, Read::Typed);
    assert_eq!(by_sniff(&columns, &chunk), vec![]);
}

#[test]
fn duckdbs_refusals_in_words() {
    // Each message as native DuckDB writes it, 1.4.5 and 2.0.1 alike.
    let records = "Binder Error: json_read expected records, but got non-record JSON instead.\n Try setting records='auto' or records='false'.\n\nLINE 1: …";
    assert_eq!(refused(records), Refused::NotLines);
    let pretty = "Invalid Input Error: Malformed JSON in file \"pretty.json\", at byte 2 in line 2: unexpected end of data. Try auto-detecting the JSON format";
    assert_eq!(refused(pretty), Refused::FirstLineCut);
    // A typo on the first line is a line that isn't JSON.
    let typo = "Invalid Input Error: Malformed JSON in file \"typo.jsonl\", at byte 6 in line 2: invalid literal. ";
    assert_eq!(refused(typo), Refused::NotJson { line: Some(1) });
    // A mark the load didn't start past.
    let mark = "Invalid Input Error: Malformed JSON in file \"bom.jsonl\", at byte 1 in line 2: byte order mark (BOM) is not supported.";
    assert_eq!(refused(mark), Refused::NotJson { line: Some(1) });
    // DuckDB's words read only where it writes them: a value it quotes, or
    // an object it quotes whole, can hold any words.
    let quoted = "Invalid Input Error: JSON transform error in file \"f\", in line 1: invalid date field format: \"Malformed JSON in line 1\", expected format is (YYYY-MM-DD)";
    assert_eq!(refused(quoted), Refused::Misfit);
    let object = "Invalid Input Error: JSON transform error in file \"f\", in line 1: Object {\"d\":\"invalid UTF-8 expected records\",\"d\":1} has duplicate key \"d\"";
    assert_eq!(refused(object), Refused::Repeated("d".into()));
    // Cut before the key's closing quote, it names no key.
    let cut = "Invalid Input Error: JSON transform error in file \"f\", in line 1: Object {\"d\":1,\"d\":2} has duplicate key \"d";
    assert_eq!(refused(cut), Refused::Misfit);
    let bad = "Invalid Input Error: Malformed JSON in file \"bad.jsonl\", at byte 1 in line 4: invalid literal. ";
    assert_eq!(refused(bad), Refused::NotJson { line: Some(3) });
    let latin = "Invalid Input Error: Malformed JSON in file \"latin.jsonl\", at byte 8 in line 2: invalid UTF-8 encoding in string. ";
    assert_eq!(refused(latin), Refused::NotUtf8);
    assert_eq!(
        refused("Invalid Input Error: UTF-16 encoding is not supported."),
        Refused::NotUtf8
    );
    let repeated = "Invalid Input Error: JSON transform error in file \"dup.jsonl\", in line 1: Object {\"a\":1,\"a\":2} has duplicate key \"a\"\nTry setting 'auto_detect' to true";
    assert_eq!(refused(repeated), Refused::Repeated("a".into()));
    let misfit = "Invalid Input Error: JSON transform error in file \"v.jsonl\", in line 1: Unable to cast '5' to DATE\n If this error occurred during read_json, line/object number information is approximate";
    assert_eq!(refused(misfit), Refused::Misfit);
    let long = "Invalid Input Error: \"maximum_object_size\" of 16777216 bytes exceeded while reading file \"big.jsonl\" (>33554428 bytes).\n Try increasing \"maximum_object_size\".";
    assert_eq!(refused(long), Refused::TooLong);
    assert_eq!(
        refused("Out of Memory Error: could not allocate block."),
        Refused::Other("Out of Memory Error: could not allocate block".into())
    );

    // The first screen's lines (JSONL 4 on the design canvas).
    assert_eq!(
        Refused::FirstLineCut.refusal("settings.json", true),
        "settings.json isn't JSONL. Its first line isn't one whole object. Tycho reads JSONL: one object on each line."
    );
    assert_eq!(
        Refused::NotLines.refusal("rows.jsonl", true),
        "rows.jsonl isn't JSONL. Some of its lines aren't objects. Tycho reads JSONL: one object on each line."
    );
    // "Expected records" over a first line that is one array.
    assert_eq!(
        Refused::NotLines.refusal("rows.jsonl", false),
        "rows.jsonl isn't JSONL. Its first line isn't one whole object. Tycho reads JSONL: one object on each line."
    );
    assert_eq!(
        Refused::FirstLineCut.stopped(9),
        "Stopped reading after row 9: a line after it isn't JSON. The rows before it are shown."
    );
    assert_eq!(
        Refused::NotJson { line: Some(3) }.refusal("rows.jsonl", true),
        "rows.jsonl isn't JSONL. Its line 3 isn't JSON. Tycho reads JSONL: one object on each line."
    );
    assert_eq!(
        Refused::NotUtf8.refusal("rows.jsonl", true),
        "rows.jsonl isn't UTF-8 text. Save it as UTF-8, then drop that file here."
    );
    assert_eq!(
        Refused::Repeated("a\"b".into()).refusal("rows.jsonl", true),
        "rows.jsonl has a line that holds the key \"a\"\"b\" twice. Tycho reads a key once in each line."
    );
    assert_eq!(
        Refused::TooLong.refusal("rows.jsonl", true),
        "rows.jsonl has a line longer than 32 MiB, the most DuckDB reads as one object."
    );

    // Past the first chunk, the read stops there, the rows before it kept.
    assert_eq!(
        Refused::NotJson { line: Some(3) }.stopped(48_000),
        "Stopped reading after row 48,000: a line after it isn't JSON. The rows before it are shown."
    );
    assert_eq!(
        Refused::NotUtf8.stopped(10),
        "Stopped reading after row 10: the file isn't UTF-8 from there. Save it as UTF-8, then drop that file here."
    );
    assert_eq!(
        Refused::TooLong.stopped(10),
        "Stopped reading after row 10: a line after it is longer than 32 MiB, the most DuckDB reads as one object. The rows before it are shown."
    );
}

#[test]
fn a_key_the_columns_dont_have_is_a_late_column_or_stops_the_read() {
    let columns = [
        column("id", "BIGINT", Read::Integer),
        column("Name", "VARCHAR", Read::Typed),
    ];
    let key = |name: &str, row| Key {
        name: name.into(),
        row,
    };
    let own = OwnNames::of(&infos(&columns));
    // The late ones, by the row each first appears in.
    assert_eq!(
        late(
            &columns,
            &[
                key("id", 0),
                key("Name", 0),
                key("tool_calls", 9),
                key("error", 4)
            ],
            &own
        ),
        Ok(vec![key("error", 4), key("tool_calls", 9)])
    );
    assert_eq!(late(&columns, &[key("id", 0)], &own), Ok(vec![]));
    // A key that differs from a column only by case.
    assert_eq!(
        late(&columns, &[key("name", 2)], &own),
        Err(LateStop::Case {
            key: "name".into(),
            column: "Name".into()
        })
    );
    assert_eq!(
        late(&columns, &[key("name", 2)], &own)
            .unwrap_err()
            .stopped(1_000),
        "Stopped reading after row 1,000: a line after it has the key \"name\", which differs from the column \"Name\" only by its case. Tycho can't show both. The rows before it are shown."
    );
    // Two late keys that differ only by case, and an empty one.
    assert_eq!(
        late(&columns, &[key("Error", 1), key("error", 2)], &own),
        Err(LateStop::Unnamable(Unnamable::Case(vec![
            "Error".into(),
            "error".into()
        ])))
    );
    assert_eq!(
        late(&columns, &[key("", 1)], &own),
        Err(LateStop::Unnamable(Unnamable::Empty))
    );
    // DuckDB's `rowid`, by which these tables are paged, and the names a
    // page read gives its own columns.
    for taken in ["rowid", "ROWID", "tycho_part", "tycho_row"] {
        assert_eq!(
            late(&columns, &[key(taken, 3)], &own),
            Err(LateStop::Own(taken.into())),
            "{taken}"
        );
    }
    assert_eq!(
        LateStop::Own("rowid".into()).stopped(5),
        "Stopped reading after row 5: a line after it has the key \"rowid\", a name Tycho gave a column of its own. The rows before it are shown."
    );
    // A file with its own `rowid` is numbered by Tycho: a late `rowid`
    // can't arrive (it's a column), and the number's name is taken.
    let numbered = [column("rowid", "BIGINT", Read::Integer)];
    let own = OwnNames::of(&infos(&numbered));
    assert_eq!(
        late(&numbered, &[key("__tycho_row", 1)], &own),
        Err(LateStop::Own("__tycho_row".into()))
    );
}

#[test]
fn a_chunk_ends_at_the_last_line_end_before_its_aim() {
    assert_eq!(last_line_end(b"{\"a\":1}\n{\"a\":2}\n{\"a\""), Some(16));
    assert_eq!(last_line_end(b"{\"a\":1}\r\n{\"a\""), Some(9));
    assert_eq!(last_line_end(b"{\"a\":1}\n\n\n"), Some(10));
    assert_eq!(last_line_end(b"{\"a\":\"no line end\""), None);
    assert_eq!(first_line_end(b"xx\"}\n{\"a\":2}\n"), Some(5));
    assert_eq!(first_line_end(b"still the same line"), None);
    // The first chunk starts past UTF-8's mark, which DuckDB's JSON reader
    // refuses.
    assert_eq!(first_chunk_start(b"\xEF\xBB\xBF{\"a\":1}"), 3);
    assert_eq!(first_chunk_start(b"{\"a\":1}"), 0);
}

#[test]
fn the_reading_says_what_was_nested_timed_late_and_widened() {
    let mut reading = Reading::new(vec![
        column("id", "VARCHAR", Read::Typed),
        column("messages", "JSON", Read::Typed),
        column("usage", "JSON", Read::Typed),
        column("created_at", "TIMESTAMP", Read::Time),
        column("latency_ms", "BIGINT", Read::Integer),
        column("label", "JSON", Read::Mixed),
        column("retries", "JSON", Read::Pending),
        worded(column("loss", "DOUBLE", Read::Decimal)),
        worded(column("note", "VARCHAR", Read::Typed)),
    ]);
    let facts = |reading: &Reading, stopped| {
        let facts = reading.facts(stopped);
        assert_eq!(
            facts.foot,
            "Each key's type is the file's own. Nothing here is corrected."
        );
        facts
            .rows
            .into_iter()
            .map(|fact| (fact.label, fact.value))
            .collect::<Vec<_>>()
    };
    let pair = |label: &str, value: &str| (label.to_owned(), value.to_owned());
    // JSONL 5, its first state (a pending column, never typed, says
    // nothing).
    assert_eq!(
        facts(&reading, None),
        vec![
            pair("Read as", "JSONL, one object on each line"),
            pair("Nested, kept as JSON", "messages, usage"),
            pair("Mixed kinds, kept as JSON", "label"),
            pair("Times, read from ISO text", "created_at"),
            pair("Numbers, NaN and Infinity read from text", "loss"),
        ]
    );
    assert_eq!(reading.late_said(), None);
    // Two keys first held by row 48,201 (the chunk's sixth row, from
    // 48,195), read as the chunk's sniff types them.
    let key = |name: &str, row| Key {
        name: name.into(),
        row,
    };
    reading.add_late(
        48_195,
        &[key("tool_calls", 5), key("error", 5)],
        vec![
            column("tool_calls", "JSON", Read::Typed),
            column("error", "VARCHAR", Read::Typed),
        ],
    );
    assert_eq!(reading.columns.len(), 11);
    assert_eq!(
        reading.late,
        vec![
            Late {
                column: "tool_calls".into(),
                row: 48_200
            },
            Late {
                column: "error".into(),
                row: 48_200
            }
        ]
    );
    assert_eq!(
        reading.first_appears("error").as_deref(),
        Some("First appears at row 48,201; empty before.")
    );
    assert_eq!(reading.first_appears("id"), None);
    // What the table gains at the load's end.
    assert_eq!(
        reading.late_columns(),
        vec![info("tool_calls", "JSON"), info("error", "VARCHAR")]
    );
    // JSONL 6: the notice and the log entry.
    assert_eq!(
        reading.late_said().unwrap(),
        (
            "2 keys appeared after the first lines and were added as columns: tool_calls, error.".to_owned(),
            "2 columns added: tool_calls, error".to_owned(),
            "Keys that first appear after the first lines, at row 48,201. They are the last columns, empty in the rows before.".to_owned()
        )
    );
    // Whole numbers widened to decimals at row 812,400, and the time back
    // to text: the time no longer said as read from ISO text.
    let mut columns = reading.columns.clone();
    reading
        .widened
        .push(widen(&mut columns, Misfit::Decimal(4), None, 812_399).unwrap());
    reading
        .widened
        .push(widen(&mut columns, Misfit::Value(3), None, 900_000).unwrap());
    reading.columns = columns;
    assert_eq!(
        facts(&reading, Some(786_226)),
        vec![
            pair("Read as", "JSONL, one object on each line"),
            pair("Nested, kept as JSON", "messages, usage, tool_calls"),
            pair("Mixed kinds, kept as JSON", "label"),
            pair("Numbers, NaN and Infinity read from text", "loss"),
            pair("First appear at row 48,201", "tool_calls, error"),
            pair("Decimals from row 812,400 on", "latency_ms"),
            pair("Text from row 900,001 on", "created_at"),
            pair("Read", "The first 786,226 rows · stopped"),
        ]
    );
    // One key, and more than three.
    let mut one = Reading::default();
    one.add_late(
        0,
        &[key("error", 9)],
        vec![column("error", "VARCHAR", Read::Typed)],
    );
    assert_eq!(
        one.late_said().unwrap(),
        (
            "1 key appeared after the first lines and was added as a column: error.".to_owned(),
            "1 column added: error".to_owned(),
            "A key that first appears after the first lines, at row 10. It is the last column, empty in the rows before.".to_owned()
        )
    );
    let mut five = Reading::default();
    let names = ["a", "b", "c", "d", "e"];
    let keys: Vec<Key> = names
        .iter()
        .enumerate()
        .map(|(at, name)| key(name, at as u64))
        .collect();
    five.add_late(
        100,
        &keys,
        names
            .iter()
            .map(|name| column(name, "BIGINT", Read::Integer))
            .collect(),
    );
    let (notice, head, reply) = five.late_said().unwrap();
    assert_eq!(
        notice,
        "5 keys appeared after the first lines and were added as columns: a, b, c, and 2 more."
    );
    assert_eq!(head, "5 columns added: a, b, c, and 2 more");
    assert_eq!(
        reply,
        "Keys that first appear after the first lines, the first at row 101. They are the last columns, empty in the rows before."
    );
}

/// Exactly three late keys are all named, with no count of more.
#[test]
fn three_late_keys_are_each_named() {
    let mut three = Reading::default();
    let names = ["a", "b", "c"];
    let keys: Vec<Key> = names
        .iter()
        .map(|name| Key {
            name: (*name).into(),
            row: 0,
        })
        .collect();
    let typed = names
        .iter()
        .map(|name| column(name, "BIGINT", Read::Integer))
        .collect();
    three.add_late(100, &keys, typed);
    let (notice, head, _) = three.late_said().unwrap();
    assert_eq!(
        notice,
        "3 keys appeared after the first lines and were added as columns: a, b, c."
    );
    assert_eq!(head, "3 columns added: a, b, c");
}

/// Widened columns are said together only where both the row and the type
/// they widened to are the same, and a time typed late is said once, by
/// its row, not among the times read from the first lines on.
#[test]
fn widened_columns_are_said_by_their_row_and_their_type() {
    let mut reading = Reading::new(vec![
        column("n", "DOUBLE", Read::Decimal),
        column("note", "VARCHAR", Read::Typed),
        column("code", "VARCHAR", Read::Typed),
        column("created_at", "TIMESTAMP", Read::Time),
        column("seen_at", "TIMESTAMP", Read::Time),
    ]);
    for (name, data_type, rows) in [
        ("seen_at", "TIMESTAMP", 10),
        ("n", "DOUBLE", 10),
        ("note", "VARCHAR", 10),
        ("code", "VARCHAR", 20),
    ] {
        reading.widened.push(Widened {
            column: name.into(),
            data_type: data_type.into(),
            rows,
        });
    }
    let facts: Vec<(String, String)> = reading
        .facts(None)
        .rows
        .into_iter()
        .map(|fact| (fact.label, fact.value))
        .collect();
    let pair = |label: &str, value: &str| (label.to_owned(), value.to_owned());
    assert_eq!(
        facts,
        [
            pair("Read as", "JSONL, one object on each line"),
            pair("Times, read from ISO text", "created_at"),
            pair("Decimals from row 11 on", "n"),
            pair("Read as timestamp from row 11 on", "seen_at"),
            pair("Text from row 11 on", "note"),
            pair("Text from row 21 on", "code"),
        ]
    );
}

/// A key's first line is a row from 0: one below it is no answer of DuckDB's.
#[test]
fn a_keys_line_below_zero_is_refused() {
    let answer = |line: i64| {
        result(vec![
            ("key", strings(&[Some("a")])),
            ("line", ints(&[line])),
        ])
    };
    assert_eq!(
        keys(&answer(0)),
        Ok(vec![Key {
            name: "a".into(),
            row: 0
        }])
    );
    assert_eq!(
        keys(&answer(-1)),
        Err("expected a row, got Some(Int(-1))".to_owned())
    );
}

// --- The reading through the chunked load, on a host of the tests' own ---

mod loaded {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use seiza_duckdb::EngineError;
    use seiza_duckdb::arrow::QueryResult;

    use super::super::*;
    use super::column;
    use crate::chunked::testing::{Fake, created, ints, memory, nothing, now};
    use crate::chunked::{
        CHECKPOINT_SQL, ChunkEnd, Chunks, Early, Ingest, LOAD_LIMIT, OwnNames, Scan, Sizer,
    };
    use crate::holds::HELD_SQL;
    use crate::read::testing::{result, strings};

    type Answer = Result<QueryResult, EngineError>;

    /// What the fake DuckDB answers, by the statement: each sniff, each
    /// chunk's keys, and each `CREATE` from its queue (a `CREATE` past it
    /// makes 1,000 rows); `empty` the typing reads' columns that hold no
    /// value, by their place among the asked.
    #[derive(Default)]
    struct Script {
        sniffs: VecDeque<Answer>,
        keys: VecDeque<Answer>,
        creates: VecDeque<Answer>,
        checkpoints: VecDeque<Answer>,
        empty: Vec<usize>,
        /// Those whose every value is one of the words.
        words: Vec<usize>,
        memory: i64,
    }

    fn sniff(columns: &[(&str, &str)]) -> Answer {
        let names: Vec<Option<&str>> = columns.iter().map(|(name, _)| Some(*name)).collect();
        let types: Vec<Option<&str>> = columns.iter().map(|(_, ty)| Some(*ty)).collect();
        Ok(result(vec![
            ("column_name", strings(&names)),
            ("column_type", strings(&types)),
        ]))
    }

    fn keys_at(keys: &[(&str, i64)]) -> Answer {
        let names: Vec<Option<&str>> = keys.iter().map(|(name, _)| Some(*name)).collect();
        let lines: Vec<i64> = keys.iter().map(|(_, line)| *line).collect();
        Ok(result(vec![
            ("key", strings(&names)),
            ("line", ints(&lines)),
        ]))
    }

    fn refused(message: &str) -> Answer {
        Err(EngineError::Engine(message.into()))
    }

    /// The typing read's answer: every count it asks (`v<n>`, `w<n>`, …), a
    /// value in each but those `empty` says, a word of it where `words` does,
    /// and no ISO time and no number.
    fn typing(sql: &str, empty: &[usize], words: &[usize]) -> Answer {
        let names: Vec<String> = sql
            .split(" AS ")
            .skip(1)
            .map(|rest| rest.split([',', ' ']).next().unwrap().to_owned())
            .filter(|name| name.starts_with(['v', 'w', 't', 'n', 'd']))
            .collect();
        let columns = names
            .iter()
            .map(|name| {
                let at: usize = name[1..].parse().unwrap();
                let held = match &name[..1] {
                    "v" => !empty.contains(&at),
                    "w" => words.contains(&at),
                    _ => false,
                };
                (name.as_str(), ints(&[i64::from(held)]))
            })
            .collect();
        Ok(result(columns))
    }

    fn fake(bytes: Vec<u8>, script: Script) -> (Fake, Rc<RefCell<Script>>) {
        let script = Rc::new(RefCell::new(script));
        let held = script.clone();
        let answers = Box::new(move |sql: &str| {
            let mut script = held.borrow_mut();
            let next = |queue: &mut VecDeque<Answer>, or: Answer| queue.pop_front().unwrap_or(or);
            if sql.starts_with("DESCRIBE") {
                next(&mut script.sniffs, refused("no sniff left"))
            } else if sql.starts_with("SELECT key") {
                next(&mut script.keys, keys_at(&[]))
            } else if sql.starts_with("SELECT count(") {
                typing(sql, &script.empty, &script.words)
            } else if sql.starts_with("CREATE TABLE") {
                next(&mut script.creates, Ok(created(1_000)))
            } else if sql.starts_with("CHECKPOINT") {
                next(&mut script.checkpoints, Ok(nothing()))
            } else if sql == HELD_SQL {
                Ok(memory(script.memory))
            } else {
                Ok(nothing())
            }
        });
        (Fake::new(bytes, answers), script)
    }

    /// A file of `lines` lines of about 100 bytes, after UTF-8's mark.
    fn file(lines: usize) -> Vec<u8> {
        let mut bytes = b"\xEF\xBB\xBF".to_vec();
        for n in 0..lines {
            bytes.extend(format!("{{\"id\":{n},\"name\":\"{}\"}}\n", "x".repeat(80)).bytes());
        }
        bytes
    }

    fn first(script: Script) -> Script {
        let mut script = script;
        script
            .sniffs
            .push_front(sniff(&[("id", "BIGINT"), ("name", "VARCHAR")]));
        script.keys.push_front(keys_at(&[("id", 0), ("name", 0)]));
        script.memory = 64 << 20;
        script
    }

    #[test]
    fn a_json_lines_file_loads_chunk_by_chunk_past_its_mark_each_checkpointed() {
        let (host, _) = fake(file(30_000), first(Script::default()));
        let size = host.bytes.len() as f64;
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        // Past UTF-8's mark, which DuckDB's JSON reader refuses (the copied
        // SQL says so); to a line's end near the first chunk's size.
        assert_eq!(first.start, 3.0);
        assert!(reader.marked());
        let ChunkEnd::At { at, last: false } = first.end else {
            panic!("{:?}", first.end);
        };
        assert!(at <= 3.0 + Sizer::FIRST as f64 && at > 3.0 + Sizer::FIRST as f64 - 200.0);
        assert_eq!(host.bytes[at as usize - 1], b'\n');
        assert_eq!(
            reader.reading().columns,
            [
                column("id", "BIGINT", Read::Integer),
                column("name", "VARCHAR", Read::Typed)
            ]
        );
        assert_eq!(
            host.sent_starting("CREATE SCHEMA"),
            ["CREATE SCHEMA IF NOT EXISTS tycho_csv.f1"]
        );
        let mut ingest = Ingest::new(&host, reader, 1, first);
        let mut chunks = Vec::new();
        while let Some(chunk) = now(ingest.next()) {
            chunks.push(chunk.unwrap());
        }
        assert!(chunks.len() >= 3, "{}", chunks.len());
        // A chunk's time is its statements', 10 ms each on this host: the
        // first chunk's `CREATE`, and past it the keys' read before it.
        assert_eq!((chunks[0].ms, chunks[1].ms), (10.0, 20.0));
        let registered = host.registered.borrow().clone();
        assert_eq!(
            registered.len(),
            chunks.len(),
            "the first chunk is registered once"
        );
        for (index, (name, start, end)) in registered.iter().enumerate() {
            assert_eq!(*name, chunk_file(1, index as u64));
            assert_eq!(chunks[index].table, crate::chunked::table(1, index as u64));
            assert_eq!(chunks[index].bytes_read, *end);
            if index > 0 {
                assert_eq!(*start, registered[index - 1].2);
            }
            // Every chunk ends at a line's end.
            assert_eq!(host.bytes[*end as usize - 1], b'\n');
        }
        assert_eq!(registered.last().unwrap().2, size);
        // Each chunk's `CREATE`, then its checkpoint, then DuckDB's memory;
        // the keys of every line read past the first chunk.
        let sent = host.sent.borrow().clone();
        let creates: Vec<usize> = (0..sent.len())
            .filter(|at| sent[*at].starts_with("CREATE TABLE"))
            .collect();
        assert_eq!(creates.len(), chunks.len());
        for at in creates {
            assert_eq!(sent[at + 1], CHECKPOINT_SQL);
            assert_eq!(sent[at + 2], HELD_SQL);
        }
        assert_eq!(host.sent_starting("SELECT key").len(), chunks.len());
        assert!(
            chunks
                .iter()
                .all(|chunk| chunk.late.is_empty() && chunk.widened.is_empty())
        );
    }

    #[test]
    fn a_first_chunk_duckdb_refuses_is_the_first_screens_refusal() {
        let run = |head: &[u8], script: Script| {
            let mut bytes = head.to_vec();
            bytes.extend(b"\n{\"a\":1}\n");
            let (host, _) = fake(bytes, script);
            now(start(&host, 1, "evals.jsonl")).unwrap_err().to_string()
        };
        let lines = |answer: Answer| Script {
            sniffs: VecDeque::from([answer]),
            ..Script::default()
        };
        assert_eq!(
            run(
                b"{\"a\":1}",
                lines(refused(
                    "Invalid Input Error: json_read expected records, but got non-record JSON instead."
                ))
            ),
            "evals.jsonl isn't JSONL. Some of its lines aren't objects. Tycho reads JSONL: one object on each line."
        );
        // A first line of `[`: the first line isn't one whole object.
        assert_eq!(
            run(
                b"[1, 2]",
                lines(refused(
                    "Invalid Input Error: json_read expected records, but got non-record JSON instead."
                ))
            ),
            "evals.jsonl isn't JSONL. Its first line isn't one whole object. Tycho reads JSONL: one object on each line."
        );
        // Keys DuckDB can't name apart, by name.
        let twins = Script {
            sniffs: VecDeque::from([sniff(&[("Name", "VARCHAR"), ("name_1", "VARCHAR")])]),
            keys: VecDeque::from([keys_at(&[("Name", 0), ("name", 0)])]),
            ..Script::default()
        };
        assert_eq!(
            run(b"{\"Name\":\"a\",\"name\":\"b\"}", twins),
            "evals.jsonl has keys that differ only by their case: \"Name\", \"name\". Tycho can't show both."
        );
    }

    #[test]
    fn an_empty_key_is_named_where_the_sniff_takes_its_lines_for_no_records() {
        let run = |sniffed: &str, keys: &[(&str, i64)]| {
            let script = Script {
                sniffs: VecDeque::from([refused(sniffed)]),
                keys: VecDeque::from([keys_at(keys)]),
                ..Script::default()
            };
            let (host, _) = fake(b"{\"a\":1,\"\":2}\n".to_vec(), script);
            now(start(&host, 1, "evals.jsonl")).unwrap_err().to_string()
        };
        let no_records =
            "Binder Error: json_read expected records, but got non-record JSON instead.";
        assert_eq!(
            run(no_records, &[("a", 0), ("", 0)]),
            "evals.jsonl has a key that is empty. Tycho can't show it as a column."
        );
        // No empty key, and another refusal beside one: DuckDB's own.
        assert_eq!(
            run(no_records, &[("a", 0)]),
            "evals.jsonl isn't JSONL. Some of its lines aren't objects. Tycho reads JSONL: one object on each line."
        );
        let long = run(
            "Invalid Input Error: \"maximum_object_size\" of 16777216 bytes exceeded while reading file \"f\" (>33554428 bytes).",
            &[("a", 0), ("", 0)],
        );
        assert!(long.contains(LONGEST_LINE), "{long}");
    }

    #[test]
    fn a_file_with_no_mark_starts_at_its_first_byte_and_says_none() {
        let (host, _) = fake(
            b"{\"id\":1,\"name\":\"a\"}\n".to_vec(),
            first(Script::default()),
        );
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        assert_eq!(first.start, 0.0);
        assert!(!reader.marked());
    }

    /// A load past its first chunk, of `script`'s answers after the first.
    fn loaded(script: Script) -> (Fake, Rc<RefCell<Script>>) {
        fake(file(30_000), first(script))
    }

    #[test]
    fn a_late_key_is_typed_by_its_chunks_sniff_and_a_decimal_widens_its_column() {
        let (host, _) = loaded(Script {
            keys: VecDeque::from([keys_at(&[("id", 0), ("name", 0), ("error", 4)])]),
            sniffs: VecDeque::from([sniff(&[
                ("id", "BIGINT"),
                ("name", "VARCHAR"),
                ("error", "BOOLEAN"),
            ])]),
            creates: VecDeque::from([
                Ok(created(9_000)),
                refused("Invalid Input Error: tycho-json decimal 0"),
            ]),
            ..Script::default()
        });
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        assert_eq!(now(ingest.next()).unwrap().unwrap().rows, 9_000);
        let chunk = now(ingest.next()).unwrap().unwrap();
        assert_eq!(chunk.late, [ColumnInfo::new("error", "BOOLEAN")]);
        assert_eq!(
            chunk.widened,
            [crate::chunked::Widening {
                column: "id".into(),
                data_type: "DOUBLE".into(),
                why: crate::read::Why::Value,
                respell: None
            }]
        );
        let reading = ingest.reader().reading();
        assert_eq!(
            reading.late,
            [Late {
                column: "error".into(),
                row: 9_004
            }]
        );
        assert_eq!(
            reading.widened,
            [Widened {
                column: "id".into(),
                data_type: "DOUBLE".into(),
                rows: 9_000
            }]
        );
        // Sent again with the late key read, and the widened column read
        // as decimals.
        let creates = host.sent_starting("CREATE TABLE tycho_csv.f1.c1");
        assert_eq!(creates.len(), 2);
        assert!(creates[0].contains("'error': 'JSON'") && creates[0].contains("'id': 'JSON'"));
        assert!(
            creates[1].contains("THEN CAST(\"id\" AS DOUBLE)"),
            "{}",
            creates[1]
        );
        assert_eq!(
            ingest.columns(),
            [
                ColumnInfo::new("id", "DOUBLE"),
                ColumnInfo::new("name", "VARCHAR"),
                ColumnInfo::new("error", "BOOLEAN")
            ]
        );
    }

    #[test]
    fn a_misfit_duckdb_names_no_column_of_and_a_key_with_no_value_are_typed_by_the_chunk() {
        // `uid` sniffed as a UUID holds a value that isn't one; `error`, empty
        // through the first chunk, holds text in the second.
        let mut script = Script {
            sniffs: VecDeque::from([
                sniff(&[("uid", "UUID"), ("error", "JSON")]),
                sniff(&[("uid", "VARCHAR"), ("error", "VARCHAR")]),
            ]),
            keys: VecDeque::from([
                keys_at(&[("uid", 0), ("error", 0)]),
                keys_at(&[("uid", 0), ("error", 2)]),
            ]),
            creates: VecDeque::from([
                Ok(created(9_000)),
                refused(
                    "Invalid Input Error: JSON transform error in file \"tycho/file-1-1.jsonl\", in line 3: Could not convert string 'abc' to UUID",
                ),
                refused("Invalid Input Error: tycho-json pending 1"),
            ]),
            memory: 64 << 20,
            ..Script::default()
        };
        // The first chunk's typing read: `error` holds nothing.
        script.empty = vec![0];
        let (host, held) = fake(file(30_000), script);
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        assert_eq!(
            reader.reading().columns,
            [
                column("uid", "UUID", Read::Typed),
                column("error", "JSON", Read::Pending)
            ]
        );
        held.borrow_mut().empty.clear();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        now(ingest.next()).unwrap().unwrap();
        let chunk = now(ingest.next()).unwrap().unwrap();
        let widened: Vec<(&str, &str)> = chunk
            .widened
            .iter()
            .map(|widened| (widened.column.as_str(), widened.data_type.as_str()))
            .collect();
        assert_eq!(widened, [("uid", "VARCHAR"), ("error", "VARCHAR")]);
        // The chunk sniffed once for both.
        assert_eq!(host.sent_starting("DESCRIBE").len(), 2);
        // `uid`'s rows before are kept as UUIDs, as their tables hold them;
        // `error` had no value before.
        let mut uid = column("uid", "VARCHAR", Read::Typed);
        uid.earlier.push(Earlier {
            read: Read::Typed,
            data_type: "UUID".into(),
            words: false,
            until: 9_000,
        });
        assert_eq!(
            ingest.reader().reading().columns,
            [uid, column("error", "VARCHAR", Read::Typed)]
        );
    }

    /// A key with no value in the first chunk takes its own type from the
    /// chunk that holds one, not another column's.
    #[test]
    fn a_key_with_no_value_is_typed_as_its_own_column_of_the_chunks_sniff() {
        let mut script = Script {
            sniffs: VecDeque::from([
                sniff(&[("id", "BIGINT"), ("error", "JSON")]),
                sniff(&[("id", "BIGINT"), ("error", "BOOLEAN")]),
            ]),
            keys: VecDeque::from([keys_at(&[("id", 0), ("error", 0)])]),
            creates: VecDeque::from([
                Ok(created(9_000)),
                refused("Invalid Input Error: tycho-json pending 1"),
            ]),
            memory: 64 << 20,
            ..Script::default()
        };
        script.empty = vec![0];
        let (host, held) = fake(file(30_000), script);
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        assert_eq!(
            reader.reading().columns[1],
            column("error", "JSON", Read::Pending)
        );
        held.borrow_mut().empty.clear();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        now(ingest.next()).unwrap().unwrap();
        let chunk = now(ingest.next()).unwrap().unwrap();
        let widened: Vec<(&str, &str)> = chunk
            .widened
            .iter()
            .map(|widened| (widened.column.as_str(), widened.data_type.as_str()))
            .collect();
        assert_eq!(widened, [("error", "BOOLEAN")]);
        assert_eq!(
            ingest.columns(),
            [
                ColumnInfo::new("id", "BIGINT"),
                ColumnInfo::new("error", "BOOLEAN")
            ]
        );
    }

    /// A refusal that is no misfit stops the read as it is, though the chunk
    /// was sniffed for its late key and the sniff types a column otherwise.
    #[test]
    fn a_refusal_that_is_no_misfit_widens_nothing_by_a_late_keys_sniff() {
        let script = Script {
            sniffs: VecDeque::from([
                sniff(&[("uid", "UUID"), ("name", "VARCHAR")]),
                sniff(&[
                    ("uid", "VARCHAR"),
                    ("name", "VARCHAR"),
                    ("error", "BOOLEAN"),
                ]),
            ]),
            keys: VecDeque::from([
                keys_at(&[("uid", 0), ("name", 0)]),
                keys_at(&[("uid", 0), ("name", 0), ("error", 4)]),
            ]),
            creates: VecDeque::from([
                Ok(created(9_000)),
                refused(
                    "Invalid Input Error: Malformed JSON in file \"tycho/file-1-1.jsonl\", at byte 1 in line 4: invalid literal.",
                ),
            ]),
            memory: 64 << 20,
            ..Script::default()
        };
        let (host, _) = fake(file(30_000), script);
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        now(ingest.next()).unwrap().unwrap();
        assert_eq!(
            now(ingest.next()).unwrap().unwrap_err().to_string(),
            "Stopped reading after row 9,000: a line after it isn't JSON. The rows before it are shown."
        );
        assert_eq!(host.sent_starting("CREATE TABLE tycho_csv.f1.c1").len(), 1);
    }

    #[test]
    fn a_later_chunks_first_word_is_noted_and_the_chunk_read_again() {
        let mut script = Script {
            creates: VecDeque::from([
                Ok(created(9_000)),
                refused("Invalid Input Error: tycho-json word 0"),
                Ok(created(9_000)),
                refused("Invalid Input Error: tycho-json value 1"),
            ]),
            words: vec![0, 1],
            memory: 64 << 20,
            ..Script::default()
        };
        let both = [("loss", "DOUBLE"), ("norm", "DOUBLE")];
        script.sniffs.push_back(sniff(&both));
        script
            .sniffs
            .push_back(sniff(&[("loss", "VARCHAR"), ("norm", "JSON")]));
        script.keys.push_back(keys_at(&[("loss", 0), ("norm", 0)]));
        let (host, _) = fake(file(60_000), script);
        let (reader, first) = now(start(&host, 1, "runs.jsonl")).unwrap();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        let mut chunks = Chunks::new(OwnNames::of(&ingest.columns()));
        let mut take = |ingest: &mut Ingest<_, _>| {
            let chunk = now(ingest.next()).unwrap().unwrap();
            chunks.take(&chunk);
            (chunk.widened, chunks.page_sql(0..1))
        };
        take(&mut ingest);
        // Both columns noted from one sniff: no type changes.
        let (widened, _) = take(&mut ingest);
        assert!(widened.is_empty());
        assert_eq!(host.sent_starting("DESCRIBE").len(), 2);
        assert!(
            ingest
                .reader()
                .reading()
                .columns
                .iter()
                .all(|c| c.words && c.read == Read::Decimal)
        );
        // Then text: the rows before it read with the words as written.
        let (widened, page) = take(&mut ingest);
        assert_eq!(widened.len(), 1);
        assert!(
            widened[0].respell == Some(crate::chunked::Respell::Words)
                && widened[0].data_type == "VARCHAR"
        );
        assert!(
            page.contains(&format!(
                "REPLACE ({} AS \"norm\")",
                spelled_sql("CAST(\"norm\" AS VARCHAR)")
            )),
            "{page}"
        );
        // The table made as text is read as it is.
        assert_eq!(
            chunks.page_sql(18_000..18_001),
            "SELECT * REPLACE (CAST(\"norm\" AS VARCHAR) AS \"norm\") FROM tycho_csv.f1.c2 \
             WHERE rowid >= 0 AND rowid < 1 ORDER BY rowid"
        );
    }

    #[test]
    fn past_the_first_chunk_a_refusal_or_a_late_key_stops_the_read_in_words() {
        let run = |script: Script| {
            let (host, _) = loaded(script);
            let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
            let mut ingest = Ingest::new(&host, reader, 1, first);
            now(ingest.next()).unwrap().unwrap();
            now(ingest.next()).unwrap().unwrap_err().to_string()
        };
        assert_eq!(
            run(Script {
                creates: VecDeque::from([
                    Ok(created(9_000)),
                    refused(
                        "Invalid Input Error: Malformed JSON in file \"tycho/file-1-1.jsonl\", at byte 1 in line 4: invalid literal."
                    ),
                ]),
                ..Script::default()
            }),
            "Stopped reading after row 9,000: a line after it isn't JSON. The rows before it are shown."
        );
        assert_eq!(
            run(Script {
                creates: VecDeque::from([Ok(created(9_000))]),
                keys: VecDeque::from([keys_at(&[("id", 0), ("Name", 7)])]),
                ..Script::default()
            }),
            "Stopped reading after row 9,000: a line after it has the key \"Name\", which differs from the column \"name\" only by its case. Tycho can't show both. The rows before it are shown."
        );
        // A chunk that stops the read leaves no late key and no widening in
        // the reading: no table holds them.
        let (host, _) = loaded(Script {
            creates: VecDeque::from([
                Ok(created(9_000)),
                refused("Invalid Input Error: tycho-json decimal 0"),
                refused(
                    "Invalid Input Error: Malformed JSON in file \"tycho/file-1-1.jsonl\", at byte 1 in line 4: invalid literal.",
                ),
            ]),
            keys: VecDeque::from([keys_at(&[("id", 0), ("name", 0), ("site", 2)])]),
            sniffs: VecDeque::from([sniff(&[
                ("id", "BIGINT"),
                ("name", "VARCHAR"),
                ("site", "VARCHAR"),
            ])]),
            ..Script::default()
        });
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        let before = reader.reading().clone();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        now(ingest.next()).unwrap().unwrap();
        let error = now(ingest.next()).unwrap().unwrap_err();
        assert_eq!(ingest.early(&error), Early::Unread);
        assert_eq!(ingest.reader().reading(), &before);
        assert_eq!(ingest.reader().reading().late_said(), None);
        // DuckDB's memory at the load's limit stops it, in the load's words.
        let (host, held) = loaded(Script::default());
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        held.borrow_mut().memory = LOAD_LIMIT as i64;
        let full = now(ingest.next()).unwrap().unwrap_err();
        assert_eq!(ingest.early(&full), Early::Full);
        let full = full.to_string();
        assert!(full.contains("limit for a file it reads in"), "{full}");
        // DuckDB's own words for it, the reader's note around them.
        for class in [
            "Out of Memory Error: ",
            "TransactionContext Error: Failed to commit: ",
        ] {
            let (host, _) = loaded(Script {
                creates: VecDeque::from([
                    Ok(created(1_000)),
                    refused(&format!(
                        "{class}could not allocate block of size 256.0 KiB"
                    )),
                ]),
                ..Script::default()
            });
            let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
            let mut ingest = Ingest::new(&host, reader, 1, first);
            now(ingest.next()).unwrap().unwrap();
            let error = now(ingest.next()).unwrap().unwrap_err();
            assert!(
                error.to_string().starts_with(crate::chunked::STOPPED),
                "{error}"
            );
            assert_eq!(ingest.early(&error), Early::Full);
        }
    }

    /// The reader words DuckDB's error as a stop's note, its rows shown,
    /// before the load knows that none are left: the note says only that.
    #[test]
    fn a_database_ended_mid_load_leaves_no_rows_said_to_be_shown() {
        const ENDED: &str = "IO Error: Database \"tycho_csv\" has been invalidated because checkpointing failed. It is an in-memory database, so its data cannot be recovered. Original error: ";
        for (said, why) in [
            (
                format!("{ENDED}could not allocate block of size 256.0 KiB (511.7 MiB/512.0 MiB used)\nDatabase is launched in in-memory mode."),
                "DuckDB ran out of memory storing the rows",
            ),
            (
                "FATAL Error: Failed: database has been invalidated because of a previous fatal error.\nmore".into(),
                "FATAL Error: Failed: database has been invalidated because of a previous fatal error",
            ),
        ] {
            let (host, _) = loaded(Script {
                creates: VecDeque::from([Ok(created(1_000)), refused(&said)]),
                ..Script::default()
            });
            let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
            let mut ingest = Ingest::new(&host, reader, 1, first);
            now(ingest.next()).unwrap().unwrap();
            let error = now(ingest.next()).unwrap().unwrap_err();
            let note = format!(
                "Stopped reading after row 1,000: {why}, and none of them are kept."
            );
            assert_eq!(error.to_string(), note);
            assert_eq!(stopped_note(1_000, &note), note);
        }
    }

    #[test]
    fn a_checkpoint_refused_leaves_the_load_going_and_a_stop_ends_it() {
        let refused_checkpoint = || {
            refused(
                "TransactionContext Error: Cannot CHECKPOINT: there are other write transactions active",
            )
        };
        let (host, _) = loaded(Script {
            checkpoints: VecDeque::from([
                refused_checkpoint(),
                refused_checkpoint(),
                refused_checkpoint(),
            ]),
            ..Script::default()
        });
        let (reader, first) = now(start(&host, 1, "evals.jsonl")).unwrap();
        let mut ingest = Ingest::new(&host, reader, 1, first);
        assert!(now(ingest.next()).unwrap().is_ok());
        assert_eq!(host.sent_starting("CHECKPOINT").len(), 3);
        host.stopped.set(true);
        assert!(matches!(
            now(ingest.next()),
            Some(Err(EngineError::Cancelled))
        ));
    }

    #[test]
    fn a_chunk_ends_at_a_line_end_a_long_line_whole_and_the_last_line_at_the_files_end() {
        let (host, _) = fake(
            b"aaaa\nbbbbbbbbbbbbbbbbbbbb\ncc".to_vec(),
            Script::default(),
        );
        let at = |at: f64, last: bool| Ok(ChunkEnd::At { at, last });
        // The last line end before the aim.
        assert_eq!(now(LineScan.end(&host, 0.0, 8.0)), at(5.0, false));
        // None between the start and the aim: the line is followed forward.
        assert_eq!(now(LineScan.end(&host, 5.0, 10.0)), at(26.0, false));
        // A last line with no end, and an aim past the file: its size.
        assert_eq!(now(LineScan.end(&host, 26.0, 27.0)), at(28.0, true));
        assert_eq!(now(LineScan.end(&host, 0.0, 99.0)), at(28.0, true));
    }

    /// How a first load ended: `id` widened to decimals at row 9,001, and
    /// `error` first at row 9,005.
    fn ended() -> Reading {
        let mut reading = Reading::new(vec![
            column("id", "DOUBLE", Read::Decimal),
            column("name", "VARCHAR", Read::Typed),
        ]);
        let error = Key {
            name: "error".into(),
            row: 4,
        };
        let typed = vec![column("error", "BOOLEAN", Read::Boolean)];
        reading.add_late(9_000, &[error], typed);
        reading.widened.push(Widened {
            column: "id".into(),
            data_type: "DOUBLE".into(),
            rows: 9_000,
        });
        reading
    }

    #[test]
    fn a_read_again_fixes_the_columns_its_load_ended_with_so_nothing_arrives_late_twice() {
        // No sniff in the script: one asked fails the read. The first
        // chunk's keys, then the second's, which hold `error`.
        let (host, _) = fake(
            file(30_000),
            Script {
                keys: VecDeque::from([
                    keys_at(&[("id", 0), ("name", 0)]),
                    keys_at(&[("id", 0), ("name", 0)]),
                    keys_at(&[("id", 0), ("name", 0), ("error", 4)]),
                ]),
                memory: 64 << 20,
                ..Script::default()
            },
        );
        let (reader, first) = now(start_again(&host, 2, "evals.jsonl", ended())).unwrap();
        assert!(host.sent_starting("DESCRIBE").is_empty());
        assert_eq!(*reader.reading(), ended(), "its facts are the load's");
        assert_eq!(
            host.sent_starting("CREATE SCHEMA"),
            ["CREATE SCHEMA IF NOT EXISTS tycho_csv.f2"]
        );
        let mut ingest = Ingest::new(&host, reader, 2, first);
        let mut chunks = Vec::new();
        while let Some(chunk) = now(ingest.next()) {
            chunks.push(chunk.unwrap());
        }
        assert!(chunks.len() >= 3, "{}", chunks.len());
        assert!(
            chunks
                .iter()
                .all(|chunk| chunk.late.is_empty() && chunk.widened.is_empty())
        );
        // The first chunk reads `error` and `id` as decimals already.
        let first = &host.sent_starting("CREATE TABLE tycho_csv.f2.c0")[0];
        assert!(first.contains("'error': 'JSON'"), "{first}");
        assert!(first.contains("THEN CAST(\"id\" AS DOUBLE)"), "{first}");
        assert!(host.sent_starting("DESCRIBE").is_empty());
        assert_eq!(
            ingest.columns(),
            [
                ColumnInfo::new("id", "DOUBLE"),
                ColumnInfo::new("name", "VARCHAR"),
                ColumnInfo::new("error", "BOOLEAN")
            ]
        );
        assert_eq!(*ingest.reader().reading(), ended());
    }

    #[test]
    fn a_read_again_whose_first_chunk_holds_a_key_its_columns_dont_is_the_file_changed() {
        let (host, _) = fake(
            file(30_000),
            Script {
                keys: VecDeque::from([keys_at(&[("id", 0), ("name", 0), ("label", 2)])]),
                ..Script::default()
            },
        );
        let started = now(start_again(&host, 2, "evals.jsonl", ended()));
        assert!(matches!(started, Err(Unread::Changed)), "{started:?}");
        assert!(host.sent_starting("CREATE").is_empty());
        // A first chunk holding fewer keys (a late one not yet) fits.
        let (host, _) = fake(
            file(30_000),
            Script {
                keys: VecDeque::from([keys_at(&[("id", 0)])]),
                ..Script::default()
            },
        );
        assert!(now(start_again(&host, 2, "evals.jsonl", ended())).is_ok());
    }
}

#[test]
fn a_first_chunks_failure_is_a_refusal_or_why_it_couldnt_open() {
    let name = "eval.jsonl";
    let refusal = Refused::NotLines.refusal(name, true);
    assert_eq!(
        first_failed(name, &refusal),
        FirstFailed::Refused(refusal.clone())
    );
    let unnamable = Unnamable::Case(vec!["Name".into(), "name".into()]).refusal(name);
    assert!(matches!(
        first_failed(name, &unnamable),
        FirstFailed::Refused(_)
    ));
    // DuckDB's own words, after "Couldn't open eval.jsonl: ".
    let other = Refused::Other("Out of Memory Error".into()).refusal(name, true);
    assert_eq!(
        first_failed(name, &other),
        FirstFailed::Failed("Out of Memory Error".into())
    );
    // The host's, as it gives them.
    assert_eq!(
        first_failed(name, "the browser couldn't slice the file"),
        FirstFailed::Failed("the browser couldn't slice the file".into())
    );
}

#[test]
fn a_stopped_reads_note_is_the_readers_words_or_the_loads_reason_in_them() {
    let refused = Refused::NotJson { line: Some(3) }.stopped(48_200);
    assert_eq!(stopped_note(48_200, &refused), refused);
    assert_eq!(
        stopped_note(
            786_226,
            "the rows so far take 2.0 GiB of DuckDB's memory, Tycho's limit for a file it reads in"
        ),
        "Stopped reading after row 786,226: the rows so far take 2.0 GiB of DuckDB's memory, Tycho's limit for a file it reads in. The rows before it are shown."
    );
}

#[test]
fn a_widened_columns_entry_says_what_it_holds_now_and_why() {
    assert_eq!(
        widened_said("latency_ms", "BIGINT", "DOUBLE", 812_400),
        (
            "\"latency_ms\" is shown as decimals".into(),
            "A value after row 812,400 isn't a whole number.".into()
        )
    );
    assert_eq!(
        widened_said("created_at", "TIMESTAMP", "VARCHAR", 1_000),
        (
            "\"created_at\" is shown as text".into(),
            "A value after row 1,000 isn't a time.".into()
        )
    );
    assert_eq!(
        widened_said("error", "JSON", "VARCHAR", 48_200),
        (
            "\"error\" is read as text".into(),
            "The first lines hold no value of it. Its first value is after row 48,200.".into()
        )
    );
    // A type with no words of its own is said by its name.
    assert_eq!(
        widened_said("uid", "UUID", "VARCHAR", 10),
        (
            "\"uid\" is shown as text".into(),
            "A value after row 10 isn't a uuid.".into()
        )
    );
    assert_eq!(
        widened_said("uid", "JSON", "UUID", 10),
        (
            "\"uid\" is read as uuid".into(),
            "The first lines hold no value of it. Its first value is after row 10.".into()
        )
    );
}
