//! What `data/summary-check.ts` runs on native DuckDB (`just tycho
//! summary-check`): the summary's SQL and its read, over each kind of
//! range and source, in three passes, since a filter's range is written
//! from its bounds' answer and the read is of the answers DuckDB gives.
//!
//! 1. `print_summary_setup`: the tables the cases read (a CSV's chunk
//!    tables, a filter's index, a sort's copy, a grouping's table, a table
//!    of odd values, a table whose exact sums pass 38 digits), each as the crate or the engine writes it, then each
//!    case: the view it reads (named for the script's queries by hand), its
//!    rows and columns, and a filter's bounds' SQL.
//! 2. `print_summary_sql` (`TYCHO_SUMMARY_BOUNDS`, the bounds' answers):
//!    each case's query, over its range as the engine's view reads it,
//!    and the same in doubles, which the script sends where the first
//!    fails as `summary::overflowed` reads DuckDB's words.
//! 3. `print_summary_figures` (`TYCHO_SUMMARY_ANSWERS`, each query's one
//!    row, each value as text in its DuckDB type): each case's summary as
//!    the crate reads it.
//!
//! Each prints a JSON line a case, then `{"cases": n}`.

use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use crate::view_rows::{NoEngine, ROW, RangeRows, RowSource, ViewRows};
use arrow::array::{
    ArrayRef, BooleanArray, Date32Array, Decimal128Array, Float64Array, Int64Array, StringArray,
    TimestampMicrosecondArray,
};
use arrow::ipc::writer::StreamWriter;
use arrow::record_batch::RecordBatch;
use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{ColumnInfo, quote_identifier, string_literal};
use seiza_tall_table::TallTableSelection;
use serde_json::json;

use super::{Figures, Selected, Sum, instant};
use crate::chunked::{Chunks, OwnNames};
use crate::filter::{self, Filter, Filters, Op, Values};
use crate::group::{self, Grouping, Key};
use crate::profile::Scan;
use crate::table::{self, Parquet, Source};

/// GCAT's rows.
const ROWS: u64 = 71_431;

/// GCAT's columns, as the file has them.
fn gcat() -> Vec<ColumnInfo> {
    [
        ("jcat", "VARCHAR"),
        ("satcat_no", "INTEGER"),
        ("cospar", "VARCHAR"),
        ("launch_tag", "VARCHAR"),
        ("name", "VARCHAR"),
        ("object_type", "VARCHAR"),
        ("object_detail", "VARCHAR"),
        ("crewed", "BOOLEAN"),
        ("megaconstellation", "BOOLEAN"),
        ("purpose", "VARCHAR"),
        ("sector", "VARCHAR"),
        ("launch_date", "DATE"),
        ("launch_time", "TIMESTAMP"),
        ("launch_time_precision", "VARCHAR"),
        ("vehicle", "VARCHAR"),
        ("launch_site", "VARCHAR"),
        ("launch_agency", "VARCHAR"),
        ("owner", "VARCHAR"),
        ("country", "VARCHAR"),
        ("manufacturer", "VARCHAR"),
        ("status", "VARCHAR"),
        ("end_date", "DATE"),
        ("end_date_precision", "VARCHAR"),
        ("end_date_uncertain", "BOOLEAN"),
        ("days_in_orbit", "INTEGER"),
        ("orbit", "VARCHAR"),
        ("orbit_class", "VARCHAR"),
        ("perigee_km", "DOUBLE"),
        ("apogee_km", "DOUBLE"),
        ("inclination_deg", "DOUBLE"),
        ("mass_kg", "DOUBLE"),
        ("mass_estimated", "BOOLEAN"),
        ("span_m", "DOUBLE"),
        ("bus", "VARCHAR"),
        ("shape", "VARCHAR"),
        ("alt_names", "VARCHAR"),
    ]
    .into_iter()
    .map(|(name, data_type)| ColumnInfo::new(name, data_type))
    .collect()
}

/// The table of odd values: each kind's nulls, infinities, NaN, and sums
/// past a double's 2^53, in a table read by `rowid`. Its rows by column.
const ODD: &str = "summary_odd";
fn odd() -> Vec<(ColumnInfo, Vec<&'static str>)> {
    let column = |name: &str, data_type: &str, values: Vec<&'static str>| {
        (ColumnInfo::new(name, data_type), values)
    };
    vec![
        column(
            "i",
            "BIGINT",
            vec![
                "9007199254740993",
                "9007199254740993",
                "-5",
                "NULL",
                "1",
                "2",
                "3",
                "NULL",
            ],
        ),
        column(
            "d",
            "DECIMAL(18,3)",
            vec![
                "1.001",
                "2.500",
                "NULL",
                "-0.001",
                "0",
                "999999999999.999",
                "7",
                "8.125",
            ],
        ),
        column(
            "h",
            "HUGEINT",
            vec![
                "1000000000000000000000000000001",
                "-3",
                "NULL",
                "2",
                "2",
                "1000000000000000000000000000001",
                "0",
                "5",
            ],
        ),
        column(
            "x",
            "DOUBLE",
            vec![
                "1.5",
                "'NaN'",
                "'Infinity'",
                "'-Infinity'",
                "NULL",
                "0.1",
                "0.2",
                "-7.25",
            ],
        ),
        column(
            "f",
            "FLOAT",
            vec!["0.5", "NULL", "'NaN'", "1.25", "-2", "3", "4", "5"],
        ),
        column(
            "dt",
            "DATE",
            vec![
                "'1999-01-01'",
                "'infinity'",
                "NULL",
                "'-infinity'",
                "'2020-02-29'",
                "'1957-10-04'",
                "'2001-01-01'",
                "NULL",
            ],
        ),
        column(
            "z",
            "TIMESTAMPTZ",
            vec![
                "'2001-01-01 06:00:00+00'",
                "NULL",
                "'1957-10-03 23:00:00+00'",
                "'infinity'",
                "'1999-12-31 23:59:59.5+00'",
                "NULL",
                "'2010-06-01 12:00:00+00'",
                "'2001-01-01 00:00:00+00'",
            ],
        ),
        column(
            "ns",
            "TIMESTAMP_NS",
            vec![
                "NULL",
                "'1970-01-01 00:00:00.000000001'",
                "'infinity'",
                "'2030-05-05 05:05:05.123456789'",
                "NULL",
                "'1960-01-01 00:00:00'",
                "'2000-01-01 00:00:00'",
                "'-infinity'",
            ],
        ),
        column(
            "t",
            "VARCHAR",
            vec!["'a'", "NULL", "'b'", "''", "'c'", "NULL", "'d'", "'e'"],
        ),
        column(
            "b",
            "BOOLEAN",
            vec![
                "true", "false", "NULL", "true", "true", "false", "NULL", "true",
            ],
        ),
    ]
}

/// A table whose integers' and decimals' exact sums pass 38 digits: its
/// query is read again in doubles. Its rows by column.
const HUGE: &str = "summary_huge";
fn huge() -> Vec<(ColumnInfo, Vec<&'static str>)> {
    let column = |name: &str, data_type: &str, values: Vec<&'static str>| {
        (ColumnInfo::new(name, data_type), values)
    };
    vec![
        column(
            "h",
            "HUGEINT",
            vec![
                "99999999999999999999999999999999999999",
                "99999999999999999999999999999999999999",
                "-5",
            ],
        ),
        column(
            "d",
            "DECIMAL(38,2)",
            vec![
                "999999999999999999999999999999999999.99",
                "0.01",
                "999999999999999999999999999999999999.99",
            ],
        ),
        column("i", "BIGINT", vec!["9007199254740993", "1", "NULL"]),
    ]
}

/// The `CREATE` of a table named `name` holding `columns`' rows.
fn create_table(name: &str, columns: &[(ColumnInfo, Vec<&'static str>)]) -> String {
    let selects: Vec<String> = (0..columns[0].1.len())
        .map(|row| {
            let values: Vec<String> = columns
                .iter()
                .map(|(column, values)| {
                    format!(
                        "CAST({} AS {}) AS {}",
                        values[row],
                        column.data_type,
                        quote_identifier(&column.name)
                    )
                })
                .collect();
            format!("SELECT {}", values.join(", "))
        })
        .collect();
    format!(
        "CREATE TABLE {name} AS {}",
        selects.join(" UNION ALL BY NAME ")
    )
}

/// One case: the view the script's query by hand reads (its name there),
/// the range's rows as the engine's view reads them, and what's selected.
struct Case {
    name: String,
    view: &'static str,
    rows: RangeRows,
    selected: Selected,
    columns: Vec<ColumnInfo>,
}

/// Every place, in its own order, every column shown.
fn places(columns: &[ColumnInfo]) -> Vec<usize> {
    (0..columns.len()).collect()
}

fn named(columns: &[ColumnInfo], names: &[&str]) -> Vec<usize> {
    names
        .iter()
        .map(|name| {
            columns
                .iter()
                .position(|column| column.name == *name)
                .unwrap_or_else(|| panic!("no column {name}"))
        })
        .collect()
}

/// The tables the cases read, then the cases.
fn cases(file: &str) -> (Vec<String>, Vec<Case>) {
    let columns = gcat();
    let names: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
    let mut setup = vec![table::VIEW_ATTACH_SQL.to_owned()];
    let parquet = Source::Parquet(Parquet::new(file, ROWS, None, false, None));

    // A CSV's chunk tables: the file in three, by its rows' order.
    let mut chunks = Chunks::new(OwnNames::of(&[]));
    for (at, rows) in [(0u64, 0..30_000u64), (1, 30_000..60_000), (2, 60_000..ROWS)] {
        let table = format!("summary_csv_c{at}");
        setup.push(format!(
            "CREATE TABLE {table} AS SELECT * EXCLUDE (file_row_number) FROM read_parquet({}, file_row_number = true) \
             WHERE file_row_number >= {} AND file_row_number < {} ORDER BY file_row_number",
            string_literal(file),
            rows.start,
            rows.end
        ));
        chunks.push(table, rows.end - rows.start);
    }
    chunks.finish();
    let csv = Source::Chunks(chunks);

    // A filter's index, as the engine writes it, over each source.
    let payloads = Filters::from(vec![Filter {
        column: "object_type".into(),
        period: None,
        op: Op::Eq,
        value: Values::One(filter::Value::Text("Payload".into())),
    }]);
    let where_sql = filter::where_sql(&payloads, &columns).unwrap().unwrap();
    let index = |source: &Source, view: crate::views::ViewId| {
        let job = ViewRows::new(
            NoEngine,
            source.clone(),
            names.clone(),
            table::view_settings(0, view),
        )
        .filter_job(where_sql.clone())
        .unwrap();
        let create = job.create_sql().unwrap();
        let table = create
            .strip_prefix("CREATE TABLE ")
            .and_then(|rest| rest.split(' ').next())
            .unwrap()
            .to_owned();
        (create, table)
    };
    let (create, parquet_index) = index(&parquet, 1);
    setup.push(create);
    let (create, csv_index) = index(&csv, 2);
    setup.push(create);
    // "Show all rows"' index, over each source: every row of the days of
    // more than 20, NULL's among them.
    let days = Grouping::new(vec![Key::column("end_date")], Vec::new(), Vec::new());
    let many = Filters::from(vec![Filter {
        column: "count".into(),
        period: None,
        op: Op::Gt,
        value: Values::One(filter::Value::Number(20.into())),
    }]);
    let mut all_rows = |source: &Source, view: crate::views::ViewId| {
        let from = Scan::relation(&source.numbered_sql(None), ROWS);
        let condition = days.all_rows_sql(from, &columns, &many).unwrap();
        let rows = ViewRows::new(
            NoEngine,
            source.clone(),
            names.clone(),
            table::view_settings(0, view),
        );
        let create = rows.filter_job(condition).unwrap().create_sql().unwrap();
        let table = create
            .strip_prefix("CREATE TABLE ")
            .and_then(|rest| rest.split(' ').next())
            .unwrap()
            .to_owned();
        setup.push(create);
        table
    };
    let parquet_days = all_rows(&parquet, 3);
    let csv_days = all_rows(&csv, 4);
    let numbered = |source: &Source| -> Rc<dyn Fn(Option<Range<u64>>) -> String> {
        let source = source.clone();
        Rc::new(move |rows| source.numbered_sql(rows))
    };

    // A sort's copy, as the engine writes it: by mass_kg, NULLs last.
    let sorted = "tycho_view.summary_sorted";
    setup.push(format!(
        "CREATE TABLE {sorted} AS SELECT * FROM ({}) ORDER BY {} ASC NULLS LAST, {ROW}",
        parquet.numbered_sql(None),
        quote_identifier("mass_kg")
    ));

    // A grouping's table, as the workbench stores it.
    let grouping = Grouping::new(
        vec![Key::column("owner")],
        vec![
            group::Summary::Sum("mass_kg".into()),
            group::Summary::Min("launch_date".into()),
        ],
        Vec::new(),
    );
    let from = format!("SELECT * FROM read_parquet({})", string_literal(file));
    let grouped = "tycho_view.summary_grouped";
    setup.push(format!(
        "CREATE TABLE {grouped} AS {}",
        grouping.sql(Scan::relation(&from, ROWS), &columns).unwrap()
    ));
    let grouped_columns = grouping.columns(&columns).unwrap();
    let groups = 1_985;

    // The odd values' table.
    let odd = odd();
    let odd_columns: Vec<ColumnInfo> = odd.iter().map(|(column, _)| column.clone()).collect();
    let odd_rows = odd[0].1.len();
    setup.push(create_table(ODD, &odd));
    let huge = huge();
    let huge_columns: Vec<ColumnInfo> = huge.iter().map(|(column, _)| column.clone()).collect();
    let huge_rows = huge[0].1.len() as u64;
    setup.push(create_table(HUGE, &huge));

    let mut cases = Vec::new();
    let mut case = |name: &str,
                    view: &'static str,
                    rows: RangeRows,
                    selected: Selected,
                    columns: &[ColumnInfo]| {
        cases.push(Case {
            name: name.to_owned(),
            view,
            rows,
            selected,
            columns: columns.to_vec(),
        });
    };
    let every = |rows: Range<u64>| Selected {
        rows,
        columns: places(&columns),
    };
    let some = |rows: Range<u64>, names: &[&str]| Selected {
        rows,
        columns: named(&columns, names),
    };
    let few = ["inclination_deg", "mass_kg", "launch_date"];
    let source = |rows: Range<u64>| RangeRows::Ready(parquet.numbered_sql(Some(rows)));
    let from_csv = |rows: Range<u64>| match &csv {
        Source::Chunks(chunks) => RangeRows::Ready(chunks.numbered_sql(Some(rows))),
        _ => unreachable!(),
    };
    let filtered = |index: &str, source: &Source, rows: Range<u64>| {
        RangeRows::filtered(index, &where_sql, numbered(source), rows)
    };

    // As `ViewRows::range_rows` reads a condition that reads the file again.
    let sliced = |index: &str, source: &Source, rows: Range<u64>| {
        let keeps = crate::view_rows::slice_keeps_sql(index, &rows);
        RangeRows::filtered(index, &keeps, numbered(source), rows)
    };

    // The file by number.
    case(
        "file, a few cells",
        "file",
        source(30_000..30_008),
        some(30_000..30_008, &few),
        &columns,
    );
    case(
        "file, a whole number column",
        "file",
        source(0..ROWS),
        some(0..ROWS, &["mass_kg"]),
        &columns,
    );
    case(
        "file, a whole text column",
        "file",
        source(0..ROWS),
        some(0..ROWS, &["owner"]),
        &columns,
    );
    case(
        "file, an integer column",
        "file",
        source(0..ROWS),
        some(0..ROWS, &["days_in_orbit"]),
        &columns,
    );
    case(
        "file, dates and times, no number",
        "file",
        source(0..ROWS),
        some(0..ROWS, &["launch_date", "launch_time", "end_date"]),
        &columns,
    );
    case(
        "file, rows of every column",
        "file",
        source(12_345..22_345),
        every(12_345..22_345),
        &columns,
    );
    case(
        "file, every cell",
        "file",
        source(0..ROWS),
        every(0..ROWS),
        &columns,
    );
    // A block from launch_date to days_in_orbit, with three of its columns
    // hidden, through the selection's own reading.
    let hidden = named(&columns, &["vehicle", "owner", "end_date_uncertain"]);
    let block = TallTableSelection::Cells {
        anchor: (40_000, named(&columns, &["days_in_orbit"])[0]),
        head: (20_000, named(&columns, &["launch_date"])[0]),
    };
    let skipped = Selected::of(&block, ROWS, &places(&columns), |index| {
        !hidden.contains(&index)
    })
    .unwrap();
    case(
        "file, across unlike columns, three hidden",
        "file",
        source(skipped.rows.clone()),
        skipped,
        &columns,
    );

    // A CSV's chunk tables, each by its own row numbers.
    case(
        "csv, a whole number column",
        "file",
        from_csv(0..ROWS),
        some(0..ROWS, &["mass_kg"]),
        &columns,
    );
    case(
        "csv, rows across its chunks, every column",
        "file",
        from_csv(25_000..65_000),
        every(25_000..65_000),
        &columns,
    );
    case(
        "csv, a few cells in one chunk",
        "file",
        from_csv(61_000..61_003),
        some(61_000..61_003, &few),
        &columns,
    );

    // A filter's: its index's slice bounds, then its `CASE` again.
    let payload_rows = 29_118;
    case(
        "filtered, a few cells",
        "payloads",
        filtered(&parquet_index, &parquet, 1_000..1_008),
        some(1_000..1_008, &few),
        &columns,
    );
    case(
        "filtered, a whole number column",
        "payloads",
        filtered(&parquet_index, &parquet, 0..payload_rows),
        some(0..payload_rows, &["mass_kg"]),
        &columns,
    );
    case(
        "filtered, rows of every column",
        "payloads",
        filtered(&parquet_index, &parquet, 5_000..25_000),
        every(5_000..25_000),
        &columns,
    );
    case(
        "filtered, rows past its last",
        "payloads",
        filtered(&parquet_index, &parquet, payload_rows - 3..payload_rows + 5),
        some(payload_rows - 3..payload_rows, &few),
        &columns,
    );
    case(
        "filtered csv, rows across its chunks",
        "payloads",
        filtered(&csv_index, &csv, 10_000..28_000),
        every(10_000..28_000),
        &columns,
    );

    // "Show all rows"': its index's slice bounds, then the rows the slice
    // numbers.
    let days_rows = 36_506;
    case(
        "all rows, a few cells",
        "days",
        sliced(&parquet_days, &parquet, 1_000..1_008),
        some(1_000..1_008, &few),
        &columns,
    );
    case(
        "all rows, every cell",
        "days",
        sliced(&parquet_days, &parquet, 0..days_rows),
        every(0..days_rows),
        &columns,
    );
    case(
        "all rows, rows past its last",
        "days",
        sliced(&parquet_days, &parquet, days_rows - 3..days_rows + 5),
        some(days_rows - 3..days_rows, &few),
        &columns,
    );
    case(
        "all rows of a csv, across its chunks",
        "days",
        sliced(&csv_days, &csv, 10_000..30_000),
        every(10_000..30_000),
        &columns,
    );

    // A sort's copy by `rowid`.
    case(
        "sorted, its first rows",
        "by mass",
        RangeRows::table(sorted, 0..100),
        some(0..100, &["inclination_deg", "mass_kg", "launch_date"]),
        &columns,
    );
    case(
        "sorted, its last rows (mass_kg's NULLs)",
        "by mass",
        RangeRows::table(sorted, 39_000..39_500),
        some(39_000..39_500, &["mass_kg", "apogee_km", "end_date"]),
        &columns,
    );

    // A grouping's table by `rowid`.
    let all_groups = Selected {
        rows: 0..groups,
        columns: places(&grouped_columns),
    };
    case(
        "grouped, every cell",
        "grouped",
        RangeRows::table(grouped, 0..groups),
        all_groups,
        &grouped_columns,
    );
    case(
        "grouped, its count column",
        "grouped",
        RangeRows::table(grouped, 0..groups),
        Selected {
            rows: 0..groups,
            columns: vec![1],
        },
        &grouped_columns,
    );

    // The odd values.
    let odd_named = |names: &[&str]| Selected {
        rows: 0..odd_rows as u64,
        columns: named(&odd_columns, names),
    };
    let odd_range = || RangeRows::table(ODD, 0..odd_rows as u64);
    case(
        "odd, every cell",
        "odd",
        odd_range(),
        odd_named(&["i", "d", "h", "x", "f", "dt", "z", "t", "b"]),
        &odd_columns,
    );
    case(
        "odd, integers and decimals, exactly",
        "odd",
        odd_range(),
        odd_named(&["i", "d", "h"]),
        &odd_columns,
    );
    case(
        "odd, a double's infinities and NaN",
        "odd",
        odd_range(),
        odd_named(&["x", "f"]),
        &odd_columns,
    );
    case(
        "odd, dates, zoned times, and nanoseconds",
        "odd",
        odd_range(),
        odd_named(&["dt", "z", "ns", "t"]),
        &odd_columns,
    );
    case(
        "odd, text and booleans",
        "odd",
        odd_range(),
        odd_named(&["t", "b"]),
        &odd_columns,
    );

    // Rows 1 to 3, where the double holds only NaN and infinities: the
    // integers' sum stays exact.
    case(
        "odd, an integer beside a double with no finite value",
        "odd",
        RangeRows::table(ODD, 1..4),
        Selected {
            rows: 1..4,
            columns: named(&odd_columns, &["i", "x"]),
        },
        &odd_columns,
    );

    // Sums past 38 digits: read again in doubles.
    let huge_named = |names: &[&str]| Selected {
        rows: 0..huge_rows,
        columns: named(&huge_columns, names),
    };
    case(
        "huge, a sum past 38 digits",
        "huge",
        RangeRows::table(HUGE, 0..huge_rows),
        huge_named(&["h", "i"]),
        &huge_columns,
    );
    case(
        "huge, a decimal's sum past 38 digits",
        "huge",
        RangeRows::table(HUGE, 0..huge_rows),
        huge_named(&["d"]),
        &huge_columns,
    );
    case(
        "huge, its integer alone, exactly",
        "huge",
        RangeRows::table(HUGE, 0..huge_rows),
        huge_named(&["i"]),
        &huge_columns,
    );

    (setup, cases)
}

fn file() -> String {
    std::env::var("TYCHO_GROUP_FILE").unwrap()
}

fn read_json(var: &str) -> serde_json::Value {
    let path = std::env::var(var).unwrap();
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A one-row result of each value's text in its DuckDB type, as the
/// script hands it back.
fn answer(fields: &[(String, String)], values: &[Option<String>]) -> QueryResult {
    let columns: Vec<(&str, ArrayRef)> = fields
        .iter()
        .zip(values)
        .map(|((name, data_type), value)| {
            let text = value.as_deref();
            let array: ArrayRef = match data_type.as_str() {
                "BIGINT" | "INTEGER" | "SMALLINT" | "TINYINT" | "UINTEGER" | "USMALLINT"
                | "UTINYINT" => Arc::new(Int64Array::from(vec![
                    text.map(|text| text.parse().unwrap()),
                ])),
                "DOUBLE" | "FLOAT" => Arc::new(Float64Array::from(vec![
                    text.map(|text| text.parse().unwrap()),
                ])),
                "BOOLEAN" => Arc::new(BooleanArray::from(vec![text.map(|text| text == "true")])),
                "DATE" => Arc::new(Date32Array::from(vec![
                    text.map(|text| text.parse().unwrap()),
                ])),
                "TIMESTAMP" | "TIMESTAMP_S" | "TIMESTAMP_MS" | "TIMESTAMP_NS" => {
                    Arc::new(TimestampMicrosecondArray::from(vec![
                        text.map(|text| text.parse().unwrap()),
                    ]))
                }
                "TIMESTAMP WITH TIME ZONE" => Arc::new(
                    TimestampMicrosecondArray::from(vec![text.map(|text| text.parse().unwrap())])
                        .with_timezone("UTC"),
                ),
                "VARCHAR" => Arc::new(StringArray::from(vec![text])),
                // DuckDB gives a 128-bit integer to Arrow as a decimal.
                "HUGEINT" | "UBIGINT" => Arc::new(
                    Decimal128Array::from(vec![text.map(|text| text.parse::<i128>().unwrap())])
                        .with_precision_and_scale(38, 0)
                        .unwrap(),
                ),
                decimal if decimal.starts_with("DECIMAL(") => {
                    let (precision, scale) = decimal
                        .trim_start_matches("DECIMAL(")
                        .trim_end_matches(')')
                        .split_once(',')
                        .unwrap();
                    let scale: i8 = scale.trim().parse().unwrap();
                    let unscaled = text.map(|text| {
                        let (whole, part) = text.split_once('.').unwrap_or((text, ""));
                        let part = format!("{part:0<width$}", width = scale as usize);
                        format!("{whole}{part}").parse::<i128>().unwrap()
                    });
                    Arc::new(
                        Decimal128Array::from(vec![unscaled])
                            .with_precision_and_scale(precision.trim().parse().unwrap(), scale)
                            .unwrap(),
                    )
                }
                other => panic!("the check reads no {other} yet: write it here"),
            };
            (name.as_str(), array)
        })
        .collect();
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let mut out = Vec::new();
    let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.finish().unwrap();
    drop(writer);
    seiza_duckdb::arrow::decode(out).unwrap()
}

/// A figure's value as the check compares it: a number's text, a time's
/// microseconds since the epoch (a date its midnight, a zoned time its
/// UTC time).
fn figure(value: Value<'_>) -> serde_json::Value {
    match instant(value) {
        Some(nanos) => json!({ "micros": (nanos / 1_000).to_string(), "text": value.to_string() }),
        None => json!({ "text": value.to_string() }),
    }
}

#[test]
#[ignore]
fn print_summary_setup() {
    let (setup, cases) = cases(&file());
    println!("{}", json!({ "setup": setup }));
    for case in &cases {
        let columns: Vec<serde_json::Value> = case
            .selected
            .columns
            .iter()
            .map(|&index| {
                let column = &case.columns[index];
                json!({ "name": column.name, "type": column.data_type })
            })
            .collect();
        let bounds = match &case.rows {
            RangeRows::Filtered(range) => Some(range.slice_sql().to_owned()),
            RangeRows::Ready(_) => None,
        };
        println!(
            "{}",
            json!({
                "case": case.name,
                "view": case.view,
                "rows": [case.selected.rows.start, case.selected.rows.end],
                "columns": columns,
                "cells": case.selected.cells(),
                "bounds": bounds,
            })
        );
    }
    println!("{}", json!({ "cases": cases.len() }));
}

#[test]
#[ignore]
fn print_summary_sql() {
    let (_, cases) = cases(&file());
    let bounds = read_json("TYCHO_SUMMARY_BOUNDS");
    for case in &cases {
        let relation = match &case.rows {
            RangeRows::Ready(sql) => sql.clone(),
            RangeRows::Filtered(range) => {
                let read = &bounds[&case.name];
                let at = |key: &str| read[key].as_str().map(|text| text.parse::<i64>().unwrap());
                let answer = answer(
                    &[
                        ("lo".into(), "BIGINT".into()),
                        ("hi".into(), "BIGINT".into()),
                    ],
                    &[
                        at("lo").map(|n| n.to_string()),
                        at("hi").map(|n| n.to_string()),
                    ],
                );
                range.rows_sql(&answer)
            }
        };
        println!(
            "{}",
            json!({
                "case": case.name,
                "sql": case.selected.sql(&relation, &case.columns).unwrap(),
                "in_doubles": case.selected.sql_in_doubles(&relation, &case.columns).unwrap(),
            })
        );
    }
    println!("{}", json!({ "cases": cases.len() }));
}

#[test]
#[ignore]
fn print_summary_figures() {
    let (_, cases) = cases(&file());
    let answers = read_json("TYCHO_SUMMARY_ANSWERS");
    for case in &cases {
        let given = &answers[&case.name];
        let fields: Vec<(String, String)> = given["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| {
                (
                    field["name"].as_str().unwrap().to_owned(),
                    field["type"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        let values: Vec<Option<String>> = given["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect();
        let summary = case
            .selected
            .read(&answer(&fields, &values), &case.columns)
            .unwrap();
        let name = |index: usize| case.columns[index].name.clone();
        let figures = match &summary.figures {
            Figures::Numbers(numbers) => json!({
                "kind": "numbers",
                "sum": numbers.sum.value().to_string(),
                "exact": matches!(numbers.sum, Sum::Exact { .. }),
                "avg": numbers.avg,
                "min": figure(numbers.min.value),
                "min_column": name(numbers.min.column),
                "max": figure(numbers.max.value),
                "max_column": name(numbers.max.column),
            }),
            Figures::Times { earliest, latest } => json!({
                "kind": "times",
                "earliest": figure(earliest.value),
                "earliest_column": name(earliest.column),
                "latest": figure(latest.value),
                "latest_column": name(latest.column),
            }),
            Figures::Count => json!({ "kind": "count" }),
        };
        let mut line: BTreeMap<&str, serde_json::Value> = BTreeMap::new();
        line.insert("case", json!(case.name));
        line.insert("rows", json!(summary.rows));
        line.insert("cells", json!(summary.cells));
        line.insert("nulls", json!(summary.nulls));
        line.insert("nonfinite", json!(summary.nonfinite));
        line.insert("numbers", json!(summary.numbers));
        line.insert("times", json!(summary.times));
        line.insert("figures", figures);
        println!("{}", serde_json::to_string(&line).unwrap());
    }
    println!("{}", json!({ "cases": cases.len() }));
}
