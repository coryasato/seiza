//! Batches written by arrow-rs, and the cells they come to as the sheet's XML
//! holds them, never as a reader of workbooks would say them.

use std::sync::Arc;

use ::arrow::array::*;
use ::arrow::datatypes::{DataType, TimeUnit as Unit};
use ::arrow::ipc::writer::StreamWriter;
use ::arrow::record_batch::RecordBatch;

use super::*;
use crate::testing::entries;

fn stream(columns: Vec<ArrayRef>) -> Vec<u8> {
    let named = columns
        .into_iter()
        .enumerate()
        .map(|(at, column)| (format!("c{at}"), column));
    let batch = RecordBatch::try_from_iter(named).unwrap();
    let mut out = Vec::new();
    let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
    writer.write(&batch).unwrap();
    writer.finish().unwrap();
    drop(writer);
    out
}

fn kinds(letters: &str) -> Vec<Kind> {
    letters.bytes().map(Kind::read).collect()
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// The sheet of a workbook of `columns`, and what its cells couldn't hold.
fn written(letters: &str, columns: Vec<ArrayRef>) -> (String, Vec<Held>) {
    let head: Vec<String> = (0..columns.len()).map(|at| format!("h{at}")).collect();
    let mut writer = Writer::new(&head, kinds(letters), false).unwrap();
    let mut book = writer.batch(&stream(columns), &[]).unwrap();
    book.extend(writer.finish().unwrap());
    let sheet = entries(&book).remove("xl/worksheets/sheet1.xml").unwrap();
    assert_eq!(sheet_bytes(&book), Some(sheet.len() as u64));
    (String::from_utf8(sheet).unwrap(), writer.held().to_vec())
}

/// Column A's cells under the header, a kind and a text each, a number by its
/// value; an empty text for a row with none, one past the last left out.
fn cells(sheet: &str) -> Vec<String> {
    let mut cells = Vec::new();
    for cell in sheet.split("<c r=\"A").skip(2) {
        let cell = &cell[..cell.find("</c>").unwrap()];
        let (head, body) = cell.split_once('>').unwrap();
        let row: usize = head.split_once('"').unwrap().0.parse().unwrap();
        let kind = head
            .split_once(" t=\"")
            .map_or("n", |(_, rest)| rest.split_once('"').unwrap().0);
        let text: String = body
            .split('<')
            .filter_map(|part| part.split_once('>'))
            .map(|(_, text)| text)
            .collect();
        cells.resize(row - 2, String::new());
        cells.push(match kind {
            "n" => format!("n:{}", text.parse::<f64>().unwrap()),
            "inlineStr" => format!("t:{text}"),
            kind => format!("{kind}:{text}"),
        });
    }
    cells
}

/// One column written: its cells, and what they couldn't hold.
fn column(letter: &str, values: ArrayRef) -> (Vec<String>, Held) {
    let (sheet, held) = written(letter, vec![values]);
    (cells(&sheet), held[0])
}

#[test]
fn a_number_past_fifteen_digits_is_its_text_and_that_cell_alone() {
    let (cells, held) = column(
        "n",
        Arc::new(Int64Array::from(vec![
            Some(-42),
            Some(999_999_999_999_999),
            Some(1_000_000_000_000_001),
            Some(9_007_199_254_740_993),
            Some(1_200_000_000_000_000_000),
            None,
            Some(i64::MIN),
            // Its last zero is none of its digits, and the rest are too many.
            Some(10_000_000_000_000_010),
        ])),
    );
    assert_eq!(
        cells,
        [
            "n:-42",
            "n:999999999999999",
            "t:1000000000000001",
            "t:9007199254740993",
            "n:1200000000000000000",
            "",
            "t:-9223372036854775808",
            "t:10000000000000010",
        ]
    );
    assert_eq!(
        held,
        Held {
            digits: 4,
            ..Held::default()
        }
    );
    let (cells, held) = column("n", Arc::new(UInt64Array::from(vec![7, u64::MAX])));
    assert_eq!(cells, ["n:7", "t:18446744073709551615"]);
    assert_eq!(held.digits, 1);
}

#[test]
fn a_decimal_is_the_double_nearest_it() {
    let decimals = |values: Vec<i128>, scale| {
        Arc::new(
            Decimal128Array::from(values)
                .with_precision_and_scale(38, scale)
                .unwrap(),
        )
    };
    let (cells, held) = column(
        "n",
        decimals(
            vec![110, -5, 123_456_789_012_345, 100_000_000_000_000_000],
            2,
        ),
    );
    assert_eq!(
        cells,
        [
            "n:1.1",
            "n:-0.05",
            "n:1234567890123.45",
            "n:1000000000000000"
        ]
    );
    assert_eq!(held, Held::default());
    let (cells, held) = column("n", decimals(vec![1_234_567_890_123_456_789], 9));
    assert_eq!(cells, ["t:1234567890.123456789"]);
    assert_eq!(held.digits, 1);
    // Fifteen digits and eight zeros, which no double is: divided as one it
    // would be 171054924364741020000.
    let (cells, _) = column("n", decimals(vec![17_105_492_436_474_100_000_000], 2));
    assert_eq!(cells, ["n:171054924364741000000"]);
    // Past the powers a double holds.
    let (cells, _) = column("n", decimals(vec![25], 30));
    assert_eq!(
        cells[0].trim_start_matches("n:").parse::<f64>(),
        Ok(2.5e-29)
    );
}

#[test]
fn a_whole_number_of_more_bits_comes_as_its_digits() {
    let long = format!("1{}", "0".repeat(400));
    let (cells, held) = column(
        "n",
        Arc::new(StringArray::from(vec![
            "-17",
            "100000000000000000000",
            "12345678901234567890",
            &long,
        ])),
    );
    assert_eq!(cells[0], "n:-17");
    assert_eq!(cells[1].trim_start_matches("n:").parse::<f64>(), Ok(1e20));
    assert_eq!(cells[2], "t:12345678901234567890");
    assert_eq!(cells[3], format!("t:{long}"));
    assert_eq!(held.digits, 2);
}

#[test]
fn a_float_is_its_shortest_digits_and_what_is_no_number_its_word() {
    let (cells, held) = column(
        "f",
        Arc::new(Float64Array::from(vec![
            0.1 + 0.2,
            1e300,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ])),
    );
    assert_eq!(cells[0], "n:0.30000000000000004");
    assert_eq!(cells[1].trim_start_matches("n:").parse::<f64>(), Ok(1e300));
    assert_eq!(cells[2..], ["t:nan", "t:inf", "t:-inf", "t:-inf"]);
    assert_eq!(
        held,
        Held {
            nan: 1,
            infinity: 1,
            negative: 2,
            ..Held::default()
        }
    );
    let (cells, held) = column(
        "f",
        Arc::new(Float32Array::from(vec![0.1, f32::NAN, f32::INFINITY])),
    );
    assert_eq!(cells, ["n:0.1", "t:nan", "t:inf"]);
    assert_eq!((held.nan, held.infinity), (1, 1));
}

#[test]
fn a_day_a_sheet_has_is_its_number_and_any_other_its_text() {
    // 1970-01-01 is a sheet's day 25,569.
    let day = |sheets: i32| sheets - 25_569;
    let (cells, held) = column(
        "d",
        Arc::new(Date32Array::from(vec![
            day(61),
            day(60),
            day(2_958_465),
            day(2_958_466),
            i32::MAX,
            -i32::MAX,
            // The first day DuckDB has.
            -i32::MAX + 1,
        ])),
    );
    assert!(cells[6].starts_with("t:"), "{}", cells[6]);
    assert_eq!(
        cells[..6],
        [
            "n:61",
            "t:1900-02-28",
            "n:2958465",
            "t:10000-01-01",
            "t:infinity",
            "t:-infinity",
        ]
    );
    assert_eq!((held.early, held.late), (2, 3));
    let first = Date32Array::from(vec![-i32::MAX + 1]);
    assert_eq!(column("d", Arc::new(first)).1.early, 1);
}

#[test]
fn a_time_finer_than_a_millisecond_or_zoned_is_written_and_counted() {
    // 2026-01-05 is a sheet's day 46,027.
    let day = (46_027 - 25_569) * 86_400_000_000;
    let noon = 43_200_000_000;
    let (cells, held) = column(
        "s",
        Arc::new(TimestampMicrosecondArray::from(vec![
            day + noon,
            day + noon + 123_000,
            day + noon + 1,
            i64::MAX,
            -i64::MAX,
            (2_958_466 - 25_569) * 86_400_000_000 - 1,
        ])),
    );
    assert_eq!(cells[0], "n:46027.5");
    assert!(cells[2].starts_with("n:46027.5000"), "{}", cells[2]);
    assert_eq!(
        cells[3..],
        ["t:infinity", "t:-infinity", "t:9999-12-31 23:59:59.999999",]
    );
    assert_eq!(
        held,
        Held {
            finer: 1,
            late: 3,
            ..Held::default()
        }
    );
    let zoned = TimestampMicrosecondArray::from(vec![day, -62_000_000_000_000_000]);
    let (cells, held) = column("s", Arc::new(zoned.with_timezone("UTC")));
    assert_eq!(cells[0], "n:46027");
    assert!(cells[1].ends_with("+00"), "{}", cells[1]);
    assert_eq!((held.zone, held.early), (1, 1));
    for (unit, finer) in [
        (Unit::Second, 0),
        (Unit::Millisecond, 0),
        (Unit::Nanosecond, 1),
    ] {
        let noon: ArrayRef = match unit {
            Unit::Second => Arc::new(TimestampSecondArray::from(vec![(day + noon) / 1_000_000])),
            Unit::Millisecond => {
                Arc::new(TimestampMillisecondArray::from(vec![(day + noon) / 1_000]))
            }
            _ => Arc::new(TimestampNanosecondArray::from(vec![
                (day + noon) * 1_000 + 1,
            ])),
        };
        assert_eq!(noon.data_type(), &DataType::Timestamp(unit, None));
        let (cells, held) = column("s", noon);
        assert_eq!(cells, ["n:46027.5"], "{unit:?}");
        assert_eq!(held.finer, finer, "{unit:?}");
    }
}

#[test]
fn a_stamp_in_nanoseconds_is_finer_only_past_its_millisecond() {
    let noon = (46_027 - 25_569) * 86_400_000_000_000 + 43_200_000_000_000;
    let stamps = |past: i64| Arc::new(TimestampNanosecondArray::from(vec![noon + past]));
    for (past, finer) in [(0, 0), (789_000_000, 0), (789_001_000, 1), (1, 1)] {
        assert_eq!(column("s", stamps(past)).1.finer, finer, "{past}");
    }
}

#[test]
fn a_day_a_stamp_and_a_time_are_each_shown_as_what_they_are() {
    let day = 20_458;
    let (sheet, _) = written(
        "dsh",
        vec![
            Arc::new(Date32Array::from(vec![day])),
            Arc::new(TimestampSecondArray::from(vec![i64::from(day) * 86_400])),
            Arc::new(Time64MicrosecondArray::from(vec![0])),
        ],
    );
    for cell in [
        "<c r=\"A2\" s=\"1\">",
        "<c r=\"B2\" s=\"2\">",
        "<c r=\"C2\" s=\"3\">",
    ] {
        assert!(sheet.contains(cell), "{cell} in {sheet}");
    }
    // Each column as wide as its kind is written.
    let width = |column: u8| {
        let (_, rest) = sheet.split_once(&format!("<col min=\"{column}\"")).unwrap();
        let (_, rest) = rest.split_once("width=\"").unwrap();
        let (width, _) = rest.split_once('"').unwrap();
        width.parse::<f64>().unwrap()
    };
    assert!(width(2) > width(3) && width(3) > width(1), "{sheet}");
}

#[test]
fn midnight_at_a_days_end_is_its_text() {
    let (cells, held) = column(
        "h",
        Arc::new(Time64MicrosecondArray::from(vec![
            0,
            21_600_000_000,
            21_600_000_001,
            86_400_000_000,
        ])),
    );
    assert_eq!(cells[..2], ["n:0", "n:0.25"]);
    assert_eq!(cells[3], "t:24:00:00");
    assert_eq!((held.midnight, held.finer), (1, 1));
}

#[test]
fn a_text_is_cut_by_its_units_and_an_empty_one_counted() {
    let fits = "x".repeat(LONGEST);
    let over = format!("{fits}x");
    let pairs = "👍".repeat(20_000);
    let (cells, held) = column(
        "t",
        Arc::new(StringArray::from(vec![
            Some("=1+1"),
            Some("007"),
            Some(""),
            None,
            Some(&fits),
            Some(&over),
            Some(&pairs),
        ])),
    );
    assert_eq!(cells[..4], ["t:=1+1", "t:007", "", ""]);
    assert_eq!(cells[4], format!("t:{fits}"));
    assert_eq!(cells[5], format!("t:{fits}"));
    // Two units each, and never half of one.
    assert_eq!(cells[6], format!("t:{}", "👍".repeat(LONGEST / 2)));
    assert_eq!(
        held,
        Held {
            cut: 2,
            empty: 1,
            ..Held::default()
        }
    );
}

#[test]
fn a_sheet_keeps_each_columns_kind_and_its_header() {
    let (sheet, held) = written(
        "btd",
        vec![
            Arc::new(BooleanArray::from(vec![Some(true), Some(false)])),
            Arc::new(StringArray::from(vec!["a", ""])),
            Arc::new(Date32Array::from(vec![Some(0), None])),
        ],
    );
    assert_eq!(cells(&sheet), ["b:1", "b:0"]);
    for head in ["h0", "h1", "h2"] {
        assert!(sheet.contains(&format!(">{head}<")), "{head}");
    }
    // A date's format, and its column wide enough to show it.
    assert!(
        sheet.contains("<c r=\"C2\" s=\"1\"><v>25569.0</v></c>"),
        "{sheet}"
    );
    assert!(sheet.contains("<col min=\"3\" max=\"3\""), "{sheet}");
    assert_eq!(held.iter().map(|held| held.empty).sum::<u32>(), 1);
}

#[test]
fn a_sheet_over_its_columns_or_of_other_columns_is_refused() {
    let many = vec![String::new(); COLUMNS + 1];
    assert!(Writer::new(&many, vec![Kind::Other; COLUMNS + 1], false).is_err());
    let mut writer = Writer::new(&names(&["a"]), kinds("t"), false).unwrap();
    let two: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(vec!["x"])),
        Arc::new(StringArray::from(vec!["y"])),
    ];
    assert!(writer.batch(&stream(two), &[]).is_err());
    let one: ArrayRef = Arc::new(StringArray::from(vec!["x"]));
    let one = stream(vec![one]);
    writer.batch(&one, &[]).unwrap();
    assert_eq!(writer.rows(), 1);
    writer.row = ROWS;
    writer.batch(&one, &[]).unwrap();
    assert_eq!(writer.rows(), ROWS);
    assert!(writer.batch(&one, &[]).is_err());
}

#[test]
fn what_cells_couldnt_hold_is_listed_as_the_app_reads_it() {
    let held = Held {
        cut: 1,
        digits: 2,
        early: 3,
        late: 4,
        nan: 5,
        infinity: 6,
        negative: 7,
        midnight: 8,
        finer: 9,
        zone: 10,
        empty: 11,
    };
    assert_eq!(held.list(), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
}
