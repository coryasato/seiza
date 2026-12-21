use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use arrow::array::{ArrayRef, Int64Array};
use seiza_duckdb::EngineError;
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
    }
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
        "people.jsonl has keys that differ only by their case: \"Name\", \"name\", \"NAME\". Tycho can't show both."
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
        let column = Column::of(&info("c", data_type), holds, times);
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
    // Text whose every value is an ISO time.
    assert_eq!(of("VARCHAR", true, true), pair("TIMESTAMP", Read::Time));
}

#[test]
fn a_chunks_text_and_json_columns_are_read_once_more_for_their_values() {
    let sniffed = [
        info("id", "BIGINT"),
        info("at", "VARCHAR"),
        info("error", "JSON"),
        info("name", "VARCHAR"),
        info("mixed", "JSON"),
    ];
    assert_eq!(
        typing_sql("f.jsonl", &sniffed).unwrap(),
        "SELECT count(\"at\") AS v0, count(CAST(TRY_CAST(\"at\" AS TIMESTAMPTZ) AS TIMESTAMP)) AS t0, \
         count(\"error\") AS v1, \
         count(\"name\") AS v2, count(CAST(TRY_CAST(\"name\" AS TIMESTAMPTZ) AS TIMESTAMP)) AS t2, \
         count(\"mixed\") AS v3 \
         FROM read_json('f.jsonl', format = 'newline_delimited', records = true, \
         columns = {'at': 'VARCHAR', 'error': 'JSON', 'name': 'VARCHAR', 'mixed': 'JSON'})"
    );
    assert_eq!(typing_sql("f.jsonl", &[info("id", "BIGINT")]), None);
    let answer = result(vec![
        ("v0", ints(&[3])),
        ("t0", ints(&[3])),
        ("v1", ints(&[0])),
        ("v2", ints(&[3])),
        ("t2", ints(&[1])),
        ("v3", ints(&[2])),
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
    ];
    assert_eq!(
        create_sql("tycho_csv.f3.c1", "tycho/file-3-1.jsonl", &columns, None),
        "CREATE TABLE tycho_csv.f3.c1 AS SELECT * REPLACE (\
         CASE WHEN \"id\" IS NULL THEN NULL WHEN json_type(\"id\") IN ('UBIGINT', 'BIGINT') \
         THEN coalesce(TRY_CAST(\"id\" AS BIGINT), error('tycho-json value 0')) \
         WHEN json_type(\"id\") = 'DOUBLE' THEN error('tycho-json decimal 0') \
         ELSE error('tycho-json value 0') END AS \"id\", \
         CASE WHEN \"score\" IS NULL THEN NULL WHEN json_type(\"score\") IN ('UBIGINT', 'BIGINT', 'DOUBLE') \
         THEN CAST(\"score\" AS DOUBLE) ELSE error('tycho-json value 1') END AS \"score\", \
         CASE WHEN \"ok\" IS NULL THEN NULL WHEN json_type(\"ok\") = 'BOOLEAN' \
         THEN CAST(\"ok\" AS BOOLEAN) ELSE error('tycho-json value 2') END AS \"ok\", \
         CASE WHEN \"at\" IS NULL THEN NULL ELSE coalesce(CAST(TRY_CAST(\"at\" AS TIMESTAMPTZ) AS TIMESTAMP), \
         error('tycho-json value 3')) END AS \"at\", \
         CASE WHEN \"error\" IS NULL THEN CAST(NULL AS JSON) ELSE error('tycho-json pending 4') END AS \"error\", \
         CASE WHEN \"day\" IS NULL THEN NULL ELSE coalesce(CASE WHEN regexp_full_match(trim(\"day\"), \
         '[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}') THEN TRY_CAST(\"day\" AS DATE) END, error('tycho-json value 7')) END AS \"day\", \
         CASE WHEN \"clock\" IS NULL THEN NULL ELSE coalesce(CASE WHEN regexp_full_match(trim(\"clock\"), \
         '[0-9]{1,2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?') THEN TRY_CAST(\"clock\" AS TIME) END, error('tycho-json value 8')) END AS \"clock\") \
         FROM read_json('tycho/file-3-1.jsonl', format = 'newline_delimited', records = true, \
         columns = {'id': 'JSON', 'score': 'JSON', 'ok': 'JSON', 'at': 'VARCHAR', 'error': 'JSON', \
         'name': 'VARCHAR', 'meta': 'JSON', 'day': 'VARCHAR', 'clock': 'VARCHAR'})"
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
    // Each message as native DuckDB 1.4.5 writes it.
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
        "settings.json isn't JSON Lines. Its first line isn't one whole object. Tycho reads JSON Lines: one object on each line."
    );
    assert_eq!(
        Refused::NotLines.refusal("rows.jsonl", true),
        "rows.jsonl isn't JSON Lines. Some of its lines aren't objects. Tycho reads JSON Lines: one object on each line."
    );
    // "Expected records" over a first line that is one array.
    assert_eq!(
        Refused::NotLines.refusal("rows.jsonl", false),
        "rows.jsonl isn't JSON Lines. Its first line isn't one whole object. Tycho reads JSON Lines: one object on each line."
    );
    assert_eq!(
        Refused::FirstLineCut.stopped(9),
        "Stopped reading after row 9: a line after it isn't JSON. The rows before it are shown."
    );
    assert_eq!(
        Refused::NotJson { line: Some(3) }.refusal("rows.jsonl", true),
        "rows.jsonl isn't JSON Lines. Its line 3 isn't JSON. Tycho reads JSON Lines: one object on each line."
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

/// Polls `future` once: each answer here is ready at once.
fn now<F: Future>(future: F) -> F::Output {
    let mut context = Context::from_waker(Waker::noop());
    match pin!(future).poll(&mut context) {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("not ready"),
    }
}

#[test]
fn a_checkpoint_refused_is_tried_again_and_the_load_goes_on_if_it_stays_refused() {
    const REFUSED: &str =
        "TransactionContext Error: Cannot CHECKPOINT: there are other write transactions active";
    let run = |answers: Vec<Result<(), EngineError>>| {
        let mut answers = answers.into_iter();
        let mut sent = Vec::new();
        let taken = now(checkpoint(|sql| {
            sent.push(sql);
            std::future::ready(answers.next().unwrap())
        }));
        (taken, sent.len())
    };
    assert_eq!(run(vec![Ok(())]), (true, 1));
    assert_eq!(
        run(vec![Err(EngineError::Engine(REFUSED.into())), Ok(())]),
        (true, 2)
    );
    // Refused every time: given up after three, and the load goes on.
    assert_eq!(
        run(vec![
            Err(EngineError::Engine(REFUSED.into())),
            Err(EngineError::Engine(REFUSED.into())),
            Err(EngineError::Engine(REFUSED.into())),
        ]),
        (false, CHECKPOINT_TRIES)
    );
    // Any other answer is the last.
    assert_eq!(run(vec![Err(EngineError::Cancelled)]), (false, 1));
    assert_eq!(
        run(vec![Err(EngineError::Engine("Out of Memory Error".into()))]),
        (false, 1)
    );
    assert_eq!(CHECKPOINT_SQL, "CHECKPOINT tycho_csv");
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
            pair("Read as", "JSON Lines, one object on each line"),
            pair("Nested, kept as JSON", "messages, usage"),
            pair("Mixed kinds, kept as JSON", "label"),
            pair("Times, read from ISO text", "created_at"),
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
    assert_eq!(reading.columns.len(), 9);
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
            pair("Read as", "JSON Lines, one object on each line"),
            pair("Nested, kept as JSON", "messages, usage, tool_calls"),
            pair("Mixed kinds, kept as JSON", "label"),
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
