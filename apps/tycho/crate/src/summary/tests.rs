use std::sync::Arc;

use arrow::array::{
    ArrayRef, Date32Array, Decimal128Array, Float64Array, Int64Array, TimestampMicrosecondArray,
};
use arrow::ipc::writer::StreamWriter;
use arrow::record_batch::RecordBatch;
use seiza_duckdb::arrow::{QueryResult, TimeUnit, Value};
use seiza_duckdb::sql::ColumnInfo;
use seiza_tall_table::TallTableSelection;

use super::{Extreme, Figures, Selected, Sum};

fn result(columns: Vec<(&str, ArrayRef)>) -> QueryResult {
    let batch = RecordBatch::try_from_iter(columns).unwrap();
    let mut out = Vec::new();
    let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.finish().unwrap();
    drop(writer);
    seiza_duckdb::arrow::decode(out).unwrap()
}

fn int(value: i64) -> ArrayRef {
    Arc::new(Int64Array::from(vec![Some(value)]))
}

fn float(value: Option<f64>) -> ArrayRef {
    Arc::new(Float64Array::from(vec![value]))
}

fn decimal(value: Option<i128>, precision: u8, scale: i8) -> ArrayRef {
    Arc::new(
        Decimal128Array::from(vec![value])
            .with_precision_and_scale(precision, scale)
            .unwrap(),
    )
}

fn date(days: Option<i32>) -> ArrayRef {
    Arc::new(Date32Array::from(vec![days]))
}

fn zoned(micros: Option<i64>) -> ArrayRef {
    Arc::new(TimestampMicrosecondArray::from(vec![micros]).with_timezone("UTC"))
}

fn column(name: &str, data_type: &str) -> ColumnInfo {
    ColumnInfo::new(name, data_type)
}

fn every(columns: &[ColumnInfo], rows: std::ops::Range<u64>) -> Selected {
    Selected {
        rows,
        columns: (0..columns.len()).collect(),
    }
}

#[test]
fn each_kind_of_column_is_read_for_its_own_figures() {
    let columns = [
        column("id", "BIGINT"),
        column("mass", "DOUBLE"),
        column("launched", "DATE"),
        column("at", "TIMESTAMP WITH TIME ZONE"),
        column("name", "VARCHAR"),
        column("big", "UHUGEINT"),
        column("ok", "BOOLEAN"),
    ];
    let sql = every(&columns, 0..10).sql("ROWS", &columns).unwrap();
    assert_eq!(
        sql,
        "SELECT count(*) AS n, \
         count(\"id\") AS p0, sum(\"id\") AS s0, min(\"id\") AS lo0, max(\"id\") AS hi0, \
         count(\"mass\") AS p1, count(\"mass\") FILTER (isfinite(\"mass\")) AS f1, \
         sum(\"mass\") FILTER (isfinite(\"mass\")) AS s1, min(\"mass\") FILTER (isfinite(\"mass\")) AS lo1, \
         max(\"mass\") FILTER (isfinite(\"mass\")) AS hi1, \
         count(\"launched\") AS p2, count(\"launched\") FILTER (isfinite(\"launched\")) AS f2, \
         min(\"launched\") FILTER (isfinite(\"launched\")) AS lo2, max(\"launched\") FILTER (isfinite(\"launched\")) AS hi2, \
         count(\"at\") AS p3, count(\"at\") FILTER (isfinite(CAST(\"at\" AS TIMESTAMP))) AS f3, \
         min(\"at\") FILTER (isfinite(CAST(\"at\" AS TIMESTAMP))) AS lo3, \
         max(\"at\") FILTER (isfinite(CAST(\"at\" AS TIMESTAMP))) AS hi3, \
         count(\"name\") AS p4, \
         count(\"big\") AS p5, count(\"big\") AS f5, sum(CAST(\"big\" AS DOUBLE)) AS s5, \
         min(CAST(\"big\" AS DOUBLE)) AS lo5, max(CAST(\"big\" AS DOUBLE)) AS hi5, \
         count(\"ok\") AS p6 \
         FROM (ROWS)"
    );
    // A column the view hasn't is refused, not written.
    let wrong = Selected {
        rows: 0..1,
        columns: vec![9],
    };
    assert!(wrong.sql("ROWS", &columns).is_err());
}

#[test]
fn a_nested_column_is_counted_as_text_is() {
    let sql = |data_type: &str| {
        let columns = [column("tags", data_type)];
        every(&columns, 0..5).sql("SELECT * FROM t", &columns)
    };
    for data_type in crate::nested::TYPES {
        assert_eq!(sql(data_type), sql("VARCHAR"), "{data_type}");
    }
}

#[test]
fn a_range_across_columns_sums_its_numbers_and_counts_the_rest() {
    // 10 rows of an integer, a decimal, a double, and a text: the double
    // has 2 nulls and 3 infinite or NaN; the text 4 nulls.
    let columns = [
        column("id", "BIGINT"),
        column("price", "DECIMAL(10,2)"),
        column("mass", "DOUBLE"),
        column("name", "VARCHAR"),
    ];
    let selected = every(&columns, 0..10);
    let answer = result(vec![
        ("n", int(10)),
        ("p0", int(10)),
        ("s0", decimal(Some(55), 38, 0)),
        ("lo0", int(1)),
        ("hi0", int(10)),
        ("p1", int(9)),
        ("s1", decimal(Some(12_345), 38, 2)),
        ("lo1", decimal(Some(-250), 10, 2)),
        ("hi1", decimal(Some(9_900), 10, 2)),
        ("p2", int(8)),
        ("f2", int(5)),
        ("s2", float(Some(0.5))),
        ("lo2", float(Some(-3.0))),
        ("hi2", float(Some(200.0))),
        ("p3", int(6)),
    ]);
    let summary = selected.read(&answer, &columns).unwrap();
    assert_eq!(summary.rows, 10);
    assert_eq!(summary.cells, 40);
    assert_eq!(summary.nulls, 1 + 2 + 4);
    assert_eq!(summary.nonfinite, 3);
    assert_eq!(summary.numbers, 10 + 9 + 5);
    let Figures::Numbers(numbers) = summary.figures else {
        panic!("numbers win");
    };
    // A double among them makes the sum a double.
    assert_eq!(numbers.sum, Sum::Float(55.0 + 123.45 + 0.5));
    assert!((numbers.avg - (55.0 + 123.45 + 0.5) / 24.0).abs() < 1e-12);
    // Each extreme is its own column's value, as it writes it.
    assert_eq!(
        numbers.min,
        Extreme {
            column: 2,
            value: Value::Float(-3.0)
        }
    );
    assert_eq!(
        numbers.max,
        Extreme {
            column: 2,
            value: Value::Float(200.0)
        }
    );
    assert_eq!(numbers.columns, [0, 1, 2]);
}

#[test]
fn a_sum_of_integers_and_decimals_is_exact() {
    let columns = [
        column("a", "BIGINT"),
        column("b", "DECIMAL(38,3)"),
        column("c", "DECIMAL(9,1)"),
    ];
    let selected = every(&columns, 0..3);
    // Past 2^53, where a double would lose the last digits.
    let big: i128 = 9_007_199_254_740_993;
    let answer = |a: i128| {
        result(vec![
            ("n", int(3)),
            ("p0", int(3)),
            ("s0", decimal(Some(a), 38, 0)),
            ("lo0", int(1)),
            ("hi0", int(2)),
            ("p1", int(3)),
            ("s1", decimal(Some(1_001), 38, 3)),
            ("lo1", decimal(Some(-1), 38, 3)),
            ("hi1", decimal(Some(1_000), 38, 3)),
            ("p2", int(3)),
            ("s2", decimal(Some(25), 38, 1)),
            ("lo2", decimal(Some(5), 9, 1)),
            ("hi2", decimal(Some(30), 9, 1)),
        ])
    };
    let summary = selected.read(&answer(big), &columns).unwrap();
    let Figures::Numbers(numbers) = summary.figures else {
        panic!("numbers win");
    };
    // 9007199254740993 + 1.001 + 2.5, at the widest scale.
    assert_eq!(
        numbers.sum,
        Sum::Exact {
            value: big * 1000 + 1_001 + 2_500,
            scale: 3
        }
    );
    assert_eq!(numbers.sum.value().to_string(), "9007199254740996.501");
    // The least is the decimal's -0.001, of its column.
    assert_eq!(numbers.min.column, 1);
    assert_eq!(numbers.min.value.to_string(), "-0.001");
    // Past 38 digits the sum is a double from there.
    let huge = 10i128.pow(37);
    let summary = selected.read(&answer(huge), &columns).unwrap();
    let Figures::Numbers(numbers) = summary.figures else {
        panic!("numbers win");
    };
    assert!(matches!(numbers.sum, Sum::Float(sum) if (sum - 1e37).abs() / 1e37 < 1e-12));
}

#[test]
fn dates_and_times_give_their_earliest_and_latest_with_no_number() {
    let columns = [
        column("launched", "DATE"),
        column("at", "TIMESTAMP WITH TIME ZONE"),
        column("name", "VARCHAR"),
    ];
    let selected = every(&columns, 0..5);
    // 1999-01-01 is day 10,592; the zoned time's latest is 2001-01-01
    // 06:00 UTC, its earliest 1998-12-31 23:00 UTC, before the date's.
    let day = |days: i64| days * 86_400_000_000;
    let answer = result(vec![
        ("n", int(5)),
        ("p0", int(5)),
        ("f0", int(4)),
        ("lo0", date(Some(10_592))),
        ("hi0", date(Some(11_323))),
        ("p1", int(4)),
        ("f1", int(4)),
        ("lo1", zoned(Some(day(10_592) - 3_600_000_000))),
        ("hi1", zoned(Some(day(11_323) + 6 * 3_600_000_000))),
        ("p2", int(5)),
    ]);
    let summary = selected.read(&answer, &columns).unwrap();
    // The date's infinity counted, the zoned time's null too.
    assert_eq!(summary.nonfinite, 1);
    assert_eq!(summary.nulls, 1);
    assert_eq!((summary.numbers, summary.times), (0, 8));
    let Figures::Times { earliest, latest } = summary.figures else {
        panic!("times with no number give their earliest and latest");
    };
    assert_eq!(earliest.column, 1);
    assert_eq!(earliest.value.to_string(), "1998-12-31 23:00:00 UTC");
    assert_eq!(latest.column, 1);
    assert!(matches!(
        latest.value,
        Value::Timestamp {
            unit: TimeUnit::Microsecond,
            utc: true,
            ..
        }
    ));
    // A date wins where it's earlier: compared as timestamps.
    let answer = result(vec![
        ("n", int(5)),
        ("p0", int(5)),
        ("f0", int(5)),
        ("lo0", date(Some(10_000))),
        ("hi0", date(Some(11_323))),
        ("p1", int(5)),
        ("f1", int(5)),
        ("lo1", zoned(Some(day(10_592)))),
        ("hi1", zoned(Some(day(11_000)))),
        ("p2", int(5)),
    ]);
    let summary = selected.read(&answer, &columns).unwrap();
    let Figures::Times { earliest, latest } = summary.figures else {
        panic!("times");
    };
    assert_eq!(
        (earliest.column, latest.column),
        (0, 0),
        "{earliest:?} {latest:?}"
    );
    // Numbers win over times.
    let columns = [column("launched", "DATE"), column("mass", "DOUBLE")];
    let answer = result(vec![
        ("n", int(2)),
        ("p0", int(2)),
        ("f0", int(2)),
        ("lo0", date(Some(1))),
        ("hi0", date(Some(2))),
        ("p1", int(1)),
        ("f1", int(1)),
        ("s1", float(Some(4.0))),
        ("lo1", float(Some(4.0))),
        ("hi1", float(Some(4.0))),
    ]);
    let summary = every(&columns, 0..2).read(&answer, &columns).unwrap();
    assert!(matches!(summary.figures, Figures::Numbers(_)));
    assert_eq!((summary.numbers, summary.times, summary.nulls), (1, 2, 1));
}

#[test]
fn nulls_infinities_and_nan_are_counted_and_left_out() {
    // A double whose every value is NULL, infinite, or NaN: no figure.
    let columns = [column("mass", "DOUBLE"), column("name", "VARCHAR")];
    let answer = result(vec![
        ("n", int(6)),
        ("p0", int(4)),
        ("f0", int(0)),
        ("s0", float(None)),
        ("lo0", float(None)),
        ("hi0", float(None)),
        ("p1", int(6)),
    ]);
    let summary = every(&columns, 0..6).read(&answer, &columns).unwrap();
    assert_eq!(
        (summary.nulls, summary.nonfinite, summary.numbers),
        (2, 4, 0)
    );
    assert_eq!(summary.figures, Figures::Count);
    // Text alone: the count.
    let columns = [column("name", "VARCHAR")];
    let answer = result(vec![("n", int(3)), ("p0", int(2))]);
    let summary = every(&columns, 0..3).read(&answer, &columns).unwrap();
    assert_eq!((summary.cells, summary.nulls), (3, 1));
    assert_eq!(summary.figures, Figures::Count);
    // An answer short of a column's figures is refused, not read as none.
    let columns = [column("mass", "DOUBLE")];
    let short = result(vec![("n", int(3)), ("p0", int(2))]);
    assert!(every(&columns, 0..3).read(&short, &columns).is_err());
}

#[test]
fn a_selection_covers_its_shown_columns_by_index() {
    // Five columns drawn in the order 2, 0, 1, 4, 3; column 1 hidden.
    let order = [2, 0, 1, 4, 3];
    let shown = |index: usize| index != 1;
    let block = TallTableSelection::Cells {
        anchor: (7, 0),
        head: (4, 3),
    };
    // Places 0 to 3 are columns 2, 0, 1, 4: the hidden 1 skipped.
    assert_eq!(
        Selected::of(&block, 100, &order, shown),
        Some(Selected {
            rows: 4..8,
            columns: vec![2, 0, 4],
        })
    );
    // Whole rows: every shown column, in the order drawn.
    let rows = TallTableSelection::Rows {
        anchor: (3, 1),
        head: (5, 1),
    };
    let selected = Selected::of(&rows, 100, &order, shown).unwrap();
    assert_eq!(selected.columns, [2, 0, 4, 3]);
    assert_eq!(selected.cells(), 12);
    // Whole columns: every row in view, those that arrive later too.
    let columns = TallTableSelection::Columns {
        anchor: (0, 3),
        head: (0, 3),
    };
    let selected = Selected::of(&columns, 29_118, &order, shown).unwrap();
    assert_eq!(selected.rows, 0..29_118);
    assert_eq!(selected.columns, [4]);
    assert!(selected.reads());
    assert_eq!(
        Selected::of(&columns, 30_000, &order, shown).unwrap().rows,
        0..30_000
    );
    // One cell is named, and nothing is read.
    let one = TallTableSelection::Cells {
        anchor: (6, 0),
        head: (6, 0),
    };
    let selected = Selected::of(&one, 100, &order, shown).unwrap();
    assert_eq!(selected.cells(), 1);
    assert!(!selected.reads());
    // Only a hidden column, or no row: nothing selected.
    let hidden = TallTableSelection::Cells {
        anchor: (1, 2),
        head: (2, 2),
    };
    assert_eq!(Selected::of(&hidden, 100, &order, shown), None);
    assert_eq!(Selected::of(&block, 0, &order, shown), None);
}

#[test]
fn integers_past_a_doubles_digits_are_compared_exactly() {
    // Two columns whose greatest differ past 2^53, the lesser drawn first:
    // as doubles they'd read as one, and the first would be kept.
    let columns = [column("a", "BIGINT"), column("b", "BIGINT")];
    let answer = result(vec![
        ("n", int(2)),
        ("p0", int(2)),
        ("s0", decimal(Some(1), 38, 0)),
        ("lo0", int(-9_007_199_254_740_993)),
        ("hi0", int(9_007_199_254_740_992)),
        ("p1", int(2)),
        ("s1", decimal(Some(1), 38, 0)),
        ("lo1", int(-9_007_199_254_740_992)),
        ("hi1", int(9_007_199_254_740_993)),
    ]);
    let summary = every(&columns, 0..2).read(&answer, &columns).unwrap();
    let Figures::Numbers(numbers) = summary.figures else {
        panic!("numbers win");
    };
    assert_eq!(
        (numbers.min.column, numbers.min.value),
        (0, Value::Int(-9_007_199_254_740_993))
    );
    assert_eq!(
        (numbers.max.column, numbers.max.value),
        (1, Value::Int(9_007_199_254_740_993))
    );
    // A decimal against an integer, at their common scale.
    let columns = [column("a", "BIGINT"), column("b", "DECIMAL(38,2)")];
    let answer = result(vec![
        ("n", int(1)),
        ("p0", int(1)),
        ("s0", decimal(Some(9_007_199_254_740_993), 38, 0)),
        ("lo0", int(9_007_199_254_740_993)),
        ("hi0", int(9_007_199_254_740_993)),
        ("p1", int(1)),
        ("s1", decimal(Some(900_719_925_474_099_201), 38, 2)),
        ("lo1", decimal(Some(900_719_925_474_099_201), 38, 2)),
        ("hi1", decimal(Some(900_719_925_474_099_201), 38, 2)),
    ]);
    let summary = every(&columns, 0..1).read(&answer, &columns).unwrap();
    let Figures::Numbers(numbers) = summary.figures else {
        panic!("numbers win");
    };
    // 9007199254740992.01 < 9007199254740993.
    assert_eq!((numbers.min.column, numbers.max.column), (1, 0));
}

#[test]
fn an_exact_sum_past_38_digits_is_read_again_in_doubles() {
    let columns = [column("h", "HUGEINT"), column("mass", "DOUBLE")];
    let selected = every(&columns, 0..2);
    let doubles = selected.sql_in_doubles("ROWS", &columns).unwrap();
    // The integer's sum a double's; its least and greatest exact.
    assert!(
        doubles.contains("sum(CAST(\"h\" AS DOUBLE)) AS s0, min(\"h\") AS lo0, max(\"h\") AS hi0")
    );
    assert_eq!(
        doubles.replace("CAST(\"h\" AS DOUBLE)", "\"h\""),
        selected.sql("ROWS", &columns).unwrap()
    );
    // DuckDB's words for it, native and in the browser alike.
    assert!(super::overflowed(
        "Out of Range Error: Overflow in HUGEINT addition: 99999999999999999999999999999999999999 + 99999999999999999999999999999999999999"
    ));
    assert!(!super::overflowed(
        "Binder Error: Referenced column \"h\" not found"
    ));
    // Its answer is read as any: the sum a double.
    let answer = result(vec![
        ("n", int(2)),
        ("p0", int(2)),
        ("s0", float(Some(2e38))),
        ("lo0", decimal(Some(10i128.pow(38) - 1), 38, 0)),
        ("hi0", decimal(Some(10i128.pow(38) - 1), 38, 0)),
        ("p1", int(0)),
        ("f1", int(0)),
        ("s1", float(None)),
        ("lo1", float(None)),
        ("hi1", float(None)),
    ]);
    let summary = selected.read(&answer, &columns).unwrap();
    let Figures::Numbers(numbers) = summary.figures else {
        panic!("numbers win");
    };
    assert_eq!(numbers.sum, Sum::Float(2e38));
    assert_eq!(numbers.max.value.to_string(), "9".repeat(38));
}

#[test]
fn a_negative_scale_is_taken_into_the_value() {
    // 5 at scale -2 is 500, summed as its least and greatest read it.
    let columns = [column("a", "DECIMAL(10,0)"), column("b", "BIGINT")];
    let answer = result(vec![
        ("n", int(1)),
        ("p0", int(1)),
        ("s0", decimal(Some(5), 10, -2)),
        ("lo0", decimal(Some(5), 10, -2)),
        ("hi0", decimal(Some(5), 10, -2)),
        ("p1", int(1)),
        ("s1", decimal(Some(1), 38, 0)),
        ("lo1", int(1)),
        ("hi1", int(1)),
    ]);
    let summary = every(&columns, 0..1).read(&answer, &columns).unwrap();
    let Figures::Numbers(numbers) = summary.figures else {
        panic!("numbers win");
    };
    assert_eq!(
        numbers.sum,
        Sum::Exact {
            value: 501,
            scale: 0
        }
    );
    assert_eq!(numbers.max.column, 0);
}
