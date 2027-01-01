//! The rows' SQL, a sheet's limits, a size from first rows, and the words of
//! what cells couldn't hold, as Excel 13 to 15 on the design canvas have them.

use super::*;
use crate::export::machine::Estimates;
use crate::export::{Format, Shape, Storage, item, smallest_other};

fn column(name: &str, data_type: &str) -> Column {
    Column {
        sql: name.into(),
        label: name.into(),
        data_type: data_type.into(),
    }
}

#[test]
fn a_column_goes_as_its_kind_or_as_duckdbs_text() {
    for (data_type, letter) in [
        ("TINYINT", 'n'),
        ("UBIGINT", 'n'),
        ("HUGEINT", 'n'),
        ("UHUGEINT", 'n'),
        ("BIGNUM", 'n'),
        ("DECIMAL(18,2)", 'n'),
        ("FLOAT", 'f'),
        ("DOUBLE", 'f'),
        ("BOOLEAN", 'b'),
        ("DATE", 'd'),
        ("TIMESTAMP", 's'),
        ("TIMESTAMP_NS", 's'),
        ("TIMESTAMP WITH TIME ZONE", 's'),
        ("TIME", 'h'),
        ("TIME WITH TIME ZONE", 't'),
        ("INTERVAL", 't'),
        ("VARCHAR", 't'),
        ("UUID", 't'),
        // A list of dates is no date, nor one of decimals a number.
        ("DATE[]", 't'),
        ("DECIMAL(9,2)[]", 't'),
        ("STRUCT(a DATE)", 't'),
        ("ENUM('DATE')", 't'),
    ] {
        assert_eq!(kind(data_type), letter, "{data_type}");
    }
    let columns = [
        column("n", "BIGINT"),
        column("long \"one\"", "HUGEINT"),
        column("t", "VARCHAR"),
        column("list", "DATE[]"),
        column("day", "DATE"),
    ];
    assert_eq!(kinds(&columns), "nnttd");
    assert_eq!(
        rows_sql("SELECT * FROM v", &columns),
        "SELECT \"n\", CAST(\"long \"\"one\"\"\" AS VARCHAR), \"t\", CAST(\"list\" AS VARCHAR), \
         \"day\" FROM (SELECT * FROM v)"
    );
}

#[test]
fn a_sheet_holds_its_last_row_and_column_and_no_more() {
    assert_eq!(fits(Some(ROWS), COLUMNS), Room::Fits);
    assert_eq!(fits(None, 1), Room::Fits);
    assert_eq!(fits(Some(ROWS + 1), 1), Room::OverRows { rows: ROWS + 1 });
    let over = fits(Some(3), COLUMNS + 1);
    assert_eq!(
        over.refusal().unwrap(),
        "16,385 columns, more than the 16,384 a sheet holds"
    );
}

#[test]
fn a_size_is_the_first_rows_scaled_past_what_every_workbook_has() {
    let sized = Sized {
        rows: 100,
        bytes: 7_000,
        empty: 5_000,
        sheet: 30_000,
        handed: 12_301,
    };
    assert_eq!(sized.estimate(100), Estimate::Bytes(7_000));
    assert_eq!(sized.estimate(1_000), Estimate::Bytes(25_000));
    assert_eq!(sized.sheet_of(1_000), 300_000);
    assert_eq!(sized.handed_a_row(), 124);
    let none = Sized {
        rows: 0,
        handed: 0,
        ..sized
    };
    assert_eq!(none.handed_a_row(), 0);
    assert_eq!(none.estimate(0), Estimate::Bytes(5_000));
    assert!(!large(5 << 29) && large((5 << 29) + 1));
    assert_eq!(
        [0, 1, 36, 97, 98, 1_000, COLUMNS].map(sample_rows),
        [2_048, 2_048, 2_048, 2_048, 2_040, 200, 12]
    );
}

/// The module's list of two columns, and what each is said to hold.
fn held(first: [u32; 11], second: [u32; 11]) -> Vec<Cells> {
    let columns = [column("note", "VARCHAR"), column("tracking_id", "BIGINT")];
    read(&[first, second].concat(), &columns).unwrap()
}

#[test]
fn a_line_a_column_says_what_its_cells_couldnt_hold() {
    let of = |at: usize, count: u32| {
        let mut counts = [0; 11];
        counts[at] = count;
        held([0; 11], counts)[0].said()
    };
    for (at, count, said) in [
        (
            0,
            2,
            "2 texts cut to 32,767 characters, the most a cell holds",
        ),
        (
            1,
            1_996,
            "1,996 numbers of more than 15 digits written as text",
        ),
        (2, 3, "3 dates before March 1900 written as text"),
        (3, 1, "1 date past 9999 or infinite written as text"),
        (4, 1, "1 value written as text (nan)"),
        (5, 51, "51 values written as text (inf)"),
        (6, 2, "2 values written as text (-inf)"),
        (7, 1, "1 time of 24:00 written as text"),
        (8, 5, "5 times finer than the millisecond a sheet shows"),
        (9, 300, "300 times written in UTC, without a zone"),
        (
            10,
            4,
            "4 empty texts left as nothing, which a cell can't tell apart",
        ),
    ] {
        assert_eq!(of(at, count), format!("\"tracking_id\": {said}"));
    }
    let several = held([0, 0, 0, 0, 1, 2, 3, 0, 0, 0, 0], [0; 11]);
    assert_eq!(
        several[0].said(),
        "\"note\": 6 values written as text (nan, inf, -inf)"
    );
    let two = held([0, 0, 1, 0, 0, 0, 0, 0, 0, 7, 0], [0; 11]);
    assert_eq!(
        two[0].said(),
        "\"note\": 1 date before March 1900 written as text; 7 times written in UTC, without a zone"
    );
}

#[test]
fn cut_texts_are_said_first_then_values_as_text_then_the_rest() {
    let mut zone = [0; 11];
    zone[9] = 1;
    let mut digits = [0; 11];
    digits[1] = 1;
    let mut cut = [0; 11];
    cut[0] = 1;
    let names = ["a", "b", "c", "d"];
    let columns = names.map(|name| column(name, "VARCHAR"));
    let said = read(&[zone, digits, [0; 11], cut].concat(), &columns).unwrap();
    let order: Vec<&str> = said.iter().map(|cells| &*cells.column).collect();
    assert_eq!(order, ["d", "b", "a"]);
    // Another workbook's counts are no answer.
    assert_eq!(read(&[0; 11], &columns), None);
}

#[test]
fn the_notice_says_the_loss_first_and_sends_the_rest_to_the_log() {
    let cells = |name: &str, cut, digits, zone| Cells {
        column: name.into(),
        cut,
        digits,
        zone,
        ..Cells::default()
    };
    let note = cells("note", 2, 0, 0);
    let id = cells("tracking_id", 0, 1_996, 0);
    let founded = cells("founded", 0, 3, 0);
    let zone = cells("at", 0, 0, 9);
    let said = |cells: &[&Cells]| {
        let cells: Vec<Cells> = cells.iter().map(|cells| (*cells).clone()).collect();
        notice(&cells)
    };
    // Excel 15's.
    assert_eq!(
        said(&[&note, &id, &founded]).unwrap(),
        "2 texts in \"note\" were cut to the 32,767 characters a cell holds, and 2 columns have \
         values written as text: the log has them."
    );
    assert_eq!(
        said(&[&note, &id]).unwrap(),
        "2 texts in \"note\" were cut to the 32,767 characters a cell holds, and \"tracking_id\" \
         has values written as text: the log has them."
    );
    let more = cells("memo", 1, 0, 0);
    assert_eq!(
        said(&[&note, &more]).unwrap(),
        "3 texts in 2 columns were cut to the 32,767 characters a cell holds."
    );
    assert_eq!(
        said(&[&more]).unwrap(),
        "1 text in \"memo\" was cut to the 32,767 characters a cell holds."
    );
    assert_eq!(
        said(&[&id]).unwrap(),
        "\"tracking_id\": 1,996 numbers of more than 15 digits written as text."
    );
    assert_eq!(
        said(&[&id, &zone]).unwrap(),
        "\"tracking_id\" has values written as text."
    );
    assert_eq!(
        said(&[&id, &founded]).unwrap(),
        "\"tracking_id\" and 1 more column have values written as text."
    );
    assert_eq!(said(&[&zone]), None);
    // Each way a value is text, beside a column of a time in UTC, which isn't.
    let mut utc = [0; 11];
    utc[9] = 1;
    for at in 1..=7 {
        let mut counts = [0; 11];
        counts[at] = 1;
        let of = held(utc, counts);
        assert_eq!(
            notice(&of).unwrap(),
            "\"tracking_id\" has values written as text.",
            "{at}"
        );
    }
    // And all of them together.
    let all = held(utc, [0, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0]);
    assert_eq!(
        notice(&all).unwrap(),
        "\"tracking_id\" has values written as text."
    );
}

const ROOM: Storage = Storage::Room {
    free: 1 << 40,
    kept: 0,
};

#[test]
fn shares_line_says_a_plain_new_workbook() {
    let shape = Shape {
        shown: 3,
        total: 3,
        ..Shape::default()
    };
    let of = |estimate, shape| {
        item(
            "x.xlsx".into(),
            Format::Xlsx,
            Some(1_364),
            estimate,
            Some(Room::Fits),
            shape,
            None,
        )
    };
    assert_eq!(
        of(Some(Estimate::Bytes(110_000)), shape).line,
        "1,364 rows · about 110 kB · A plain new workbook: values on one sheet"
    );
    // Fetched, and its first rows being written.
    assert_eq!(
        of(None, shape).facts[3],
        "Its size is being estimated · a plain new workbook: values on one sheet"
    );
    // What writes one isn't in yet.
    let later = Shape {
        unsized_xlsx: true,
        ..shape
    };
    let item = of(None, later);
    assert_eq!(
        item.line,
        "1,364 rows · its size is measured when you export · A plain new workbook: values on one \
         sheet"
    );
    assert!(item.refusal.is_none() && item.refused.is_none());
}

#[test]
fn more_rows_than_a_sheet_holds_is_said_before_the_press_with_the_format_that_fits() {
    let estimates = Estimates {
        csv: Some(Estimate::Bytes(1_900_000_000)),
        parquet: Some(Estimate::Bytes(620_000_000)),
        jsonl: Some(Estimate::Bytes(2_200_000_000)),
        ..Estimates::default()
    };
    let rows = Some(4_705_186);
    let switch = smallest_other(Format::Xlsx, rows, 6, estimates, ROOM);
    let item = item(
        "x.xlsx".into(),
        Format::Xlsx,
        rows,
        None,
        Some(fits(rows, 6)),
        Shape::default(),
        switch,
    );
    assert_eq!(
        item.refused.as_deref(),
        Some("4,705,186 rows, more than the 1,048,575 a sheet holds")
    );
    // No size is being read of it, nor will be.
    assert_eq!(item.facts[3], "A plain new workbook: values on one sheet");
    let refusal = item.refusal.unwrap();
    assert_eq!(
        refusal.line,
        "4,705,186 rows, more than the 1,048,575 a sheet holds. See the ways around it."
    );
    assert_eq!(refusal.title, "Too many rows for a sheet");
    assert_eq!(
        refusal.body,
        "An XLSX file is saved as one sheet, and this view has 4,705,186 rows, more than the \
         1,048,575 a sheet holds. Filter the view, or switch to Parquet (about 620 MB). To take \
         all of it, copy the view as SQL and run it in your own tool."
    );
    // And it's never offered for another's refusal itself.
    let small = Estimates {
        xlsx: Some(Estimate::Bytes(1)),
        ..estimates
    };
    assert_eq!(
        smallest_other(Format::Csv, rows, 6, small, ROOM).map(|(format, _)| format),
        Some(Format::Parquet)
    );
    assert_eq!(
        smallest_other(Format::Csv, Some(9), 6, small, ROOM).map(|(format, _)| format),
        Some(Format::Xlsx)
    );
    assert_eq!(
        smallest_other(Format::Csv, Some(9), COLUMNS + 1, small, ROOM).map(|(format, _)| format),
        Some(Format::Parquet)
    );
}
