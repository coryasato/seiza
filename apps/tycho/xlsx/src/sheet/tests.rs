use super::*;
use crate::book::Book;
use crate::testing::{END, bytes, sheet_of};

/// What a read handed over: its start, and each piece as its CSV, its rows,
/// its kinds, and the columns found in it.
#[derive(Debug, Default)]
struct Heard {
    header: Option<u32>,
    names: Vec<String>,
    pieces: Vec<(String, u32, Vec<String>, Vec<String>)>,
    shares: Vec<f64>,
    ended: Option<&'static str>,
}

impl Heard {
    fn csv(&self) -> String {
        self.pieces.iter().map(|(csv, ..)| csv.as_str()).collect()
    }
}

fn read(workbook: Vec<u8>, sheet: Option<&str>, piece: usize) -> Heard {
    let mut book = Book::open(workbook).unwrap();
    let sheets = book.sheets();
    let name = sheet.map_or_else(
        || sheets[crate::first(&sheets).unwrap()].name.clone(),
        str::to_owned,
    );
    let mut heard = Heard::default();
    let ended = book.read(&name, piece, |said| match said {
        Said::Start(start) => {
            assert!(heard.names.is_empty(), "one start");
            heard.header = start.header;
            heard.names.clone_from(&start.names);
        }
        Said::Piece(piece) => {
            // A text's own line ends make its line longer than these.
            let lines = piece.csv.split_inclusive('\n').map(str::len);
            let longest = lines.max().unwrap()..=piece.csv.len();
            assert!(longest.contains(&piece.longest));
            heard.shares.push(piece.share);
            heard.pieces.push((
                piece.csv.to_owned(),
                piece.rows,
                piece.kinds.to_vec(),
                piece.found.to_vec(),
            ));
        }
    });
    heard.ended = ended.err();
    heard
}

fn whole(name: &str) -> Heard {
    let heard = read(bytes(name), None, PIECE);
    assert_eq!(heard.ended, None, "{name}");
    heard
}

#[test]
fn a_sheets_columns_kinds_and_rows() {
    let types = whole("types.xlsx");
    assert_eq!(types.header, Some(1));
    assert_eq!(types.names[..3], ["id", "customer", "zip_text"]);
    let (csv, rows, kinds, found) = &types.pieces[0];
    assert_eq!(*rows, 3);
    assert_eq!(kinds.join(" "), "i t t z d s h ni in b in");
    assert!(found.is_empty());
    assert_eq!(
        csv.lines().next().unwrap(),
        r#",1,"Ada Finch","00501",00501,2026-01-05,2026-01-05 13:46:00,08:30:00,0.25,1200,true,900"#
    );
    assert_eq!(types.ended, None);
    assert_eq!(types.pieces.len(), 1);
}

#[test]
fn the_header_of_every_workbook() {
    for (name, header) in [
        ("title.xlsx", Some(4)),
        ("offset.xlsx", Some(4)),
        // Two merged rows: the upper is taken, the one miss of the rule's trial.
        ("merged.xlsx", Some(1)),
        ("no-header.xlsx", None),
        ("text-only.xlsx", Some(1)),
        ("headers.xlsx", Some(1)),
        ("mixed.xlsx", Some(1)),
        ("ghost-rows.xlsx", Some(1)),
        ("ragged.xlsx", Some(1)),
    ] {
        assert_eq!(whole(name).header, header, "{name}");
    }
    assert_eq!(
        whole("headers.xlsx").names,
        [
            "name",
            "name_1",
            "Name_2",
            "column3",
            "2025",
            "2026",
            "2026-01-05"
        ]
    );
    assert_eq!(
        whole("no-header.xlsx").names,
        ["column0", "column1", "column2"]
    );
}

/// Rows with nothing in them are left out, those under them read; a column
/// with neither name nor value isn't one, and one with a value is named by
/// its place.
#[test]
fn blank_rows_and_columns() {
    assert_eq!(whole("blank-row.xlsx").csv().lines().count(), 5);
    assert_eq!(whole("ghost-rows.xlsx").csv().lines().count(), 3);
    assert_eq!(whole("blank-column.xlsx").names, ["id", "name", "amount"]);
    assert_eq!(whole("offset.xlsx").names, ["id", "name"]);
    let ragged = whole("ragged.xlsx");
    assert_eq!(ragged.names, ["id", "name", "column2", "column3"]);
    // A line ends at its row's last value.
    assert_eq!(
        ragged.csv(),
        ",1,\"one\"\n,2,\"two\",\"extra\",9\n,3,\"three\"\n"
    );
}

/// An error's text is in the row's first field, by its column's place, and
/// its own field is empty.
#[test]
fn errors_are_apart() {
    let errors = whole("errors.xlsx");
    let lines: Vec<String> = errors.csv().lines().map(str::to_owned).collect();
    assert_eq!(lines[0], "\"|0=#N/A\",,10");
    assert_eq!(lines[1], "\"|0=#DIV/0!|1=#N/A\",");
    assert_eq!(errors.pieces[0].2, ["et", "ie"]);
}

#[test]
fn an_empty_text_is_apart_from_no_cell() {
    let row = r#"<row r="1"><c r="A1" t="str"><v>a</v></c><c r="B1" t="str"><v>b</v></c></row>
        <row r="2"><c r="A2"><v>1</v></c><c r="B2" t="inlineStr"><is><t></t></is></c></row>
        <row r="3"><c r="A3"><v>2</v></c><c r="B3"/></row>
        <row r="4"><c r="B4" t="inlineStr"><is><t></t></is></c></row>
        <row r="5"><c r="A5"/><c r="B5"/></row>"#;
    let heard = read(sheet_of(row, END), None, PIECE);
    // A row of an empty text alone holds a value; one of no cell doesn't.
    assert_eq!(heard.csv(), ",1,\"\"\n,2\n,,\"\"\n");
}

/// However small the pieces, the same columns and rows; a column whose first
/// value comes after the first piece is one more at the end.
#[test]
fn a_column_found_later_is_last() {
    let first = whole("first-empty.xlsx");
    assert_eq!(first.names, ["id", "number", "date", "text", "flag"]);
    let mut rows = String::from(
        r#"<row r="1"><c r="A1" t="str"><v>id</v></c><c r="C1" t="str"><v>n</v></c></row>"#,
    );
    for y in 2..=200 {
        let extra = if y == 150 {
            format!(r#"<c r="B{y}"><v>7</v></c>"#)
        } else if y == 160 {
            format!(r#"<c r="E{y}" t="b"><v>1</v></c>"#)
        } else {
            String::new()
        };
        // In the row's own order.
        let (b, e) = if y == 160 {
            ("", extra.as_str())
        } else {
            (extra.as_str(), "")
        };
        rows.push_str(&format!(
            r#"<row r="{y}"><c r="A{y}"><v>{y}</v></c>{b}<c r="C{y}"><v>{y}</v></c>{e}</row>"#
        ));
    }
    let heard = read(sheet_of(&rows, END), None, 64);
    assert_eq!(heard.names, ["id", "n"]);
    let found: Vec<&String> = heard.pieces.iter().flat_map(|piece| &piece.3).collect();
    assert_eq!(found, ["column1", "column4"]);
    let last = heard.pieces.last().unwrap();
    assert_eq!(last.2.len(), 4);
    let csv = heard.csv();
    assert!(csv.contains("\n,150,150,7\n"));
    assert!(csv.contains("\n,160,160,,true\n"));
    assert_eq!(csv.lines().count(), 199);
    assert_eq!(heard.pieces.iter().map(|piece| piece.1).sum::<u32>(), 199);
    // The first piece looks at the header's rows ahead whatever its size.
    assert_eq!(heard.pieces[0].1, 69);
}

/// The first piece is as large as it's asked, by a row's weight, and so are
/// those after it.
#[test]
fn a_piece_is_as_large_as_asked() {
    let text = Value::Text("four".into());
    assert_eq!(weight(&vec![(0, text), (1, Value::Number(1.0))]), 16);
    // Each row weighs 9, its names too.
    let mut rows = String::from(r#"<row r="1"><c r="A1" t="str"><v>amount</v></c></row>"#);
    for y in 2..=200 {
        rows.push_str(&format!(r#"<row r="{y}"><c r="A{y}"><v>{y}</v></c></row>"#));
    }
    let pieces = |piece: usize| -> Vec<u32> {
        let heard = read(sheet_of(&rows, END), None, piece);
        heard.pieces.iter().map(|piece| piece.1).collect()
    };
    assert_eq!(pieces(900), [99, 100]);
    // 29 lines of `,71`'s length, then 67 of `,100`'s, are past 450 bytes.
    assert_eq!(pieces(450), [69, 96, 34]);
    assert_eq!(pieces(PIECE), [199]);
}

/// Each piece's kinds are its own.
#[test]
fn a_pieces_kinds_are_its_own() {
    let mixed = read(bytes("mixed.xlsx"), None, 4096);
    let amount: Vec<&str> = mixed
        .pieces
        .iter()
        .map(|piece| piece.2[0].as_str())
        .collect();
    assert_eq!(amount.iter().filter(|kinds| kinds.contains('t')).count(), 1);
    assert!(mixed.pieces.iter().all(|piece| !piece.2[3].contains('t')));
    let share = &mixed.shares;
    assert!(share.windows(2).all(|two| two[0] <= two[1]), "{share:?}");
    assert!(*share.last().unwrap() > 0.99);
}

/// A sheet damaged partway keeps the rows before the damage: a row is known
/// to be whole once the next one starts.
#[test]
fn a_damaged_sheet_ends_where_it_is() {
    let row = |y: u32| format!(r#"<row r="{y}"><c r="A{y}"><v>{y}</v></c></row>"#);
    let good: String = (1..=3).map(row).collect();
    for (what, bad) in [
        ("cut", "<row r=\"4\"><c r=\"A4\"><v>4".to_owned()),
        (
            "a kind no cell has",
            "<row r=\"4\"><c r=\"A4\" t=\"q\"><v>4</v></c></row></sheetData>".to_owned(),
        ),
        ("a row out of its place", format!("{}{}", row(2), row(5))),
        (
            "a cell out of its place",
            r#"<row r="4"><c r="B4"><v>1</v></c><c r="A4"><v>1</v></c></row></sheetData>"#
                .to_owned(),
        ),
    ] {
        let heard = read(sheet_of(&good, &bad), None, PIECE);
        assert_eq!(heard.ended, Some(DAMAGED), "{what}");
        assert!(
            heard.csv().starts_with(",1\n,2\n"),
            "{what}: {:?}",
            heard.csv()
        );
    }
}

/// An error's text can't end its own field or the CSV's.
#[test]
fn an_unknown_error_is_kept_and_cannot_break_the_line() {
    let rows = r#"<row r="1"><c r="A1" t="str"><v>a</v></c></row><row r="2"><c r="A2" t="e"><v>#ODD|"!</v></c></row>"#;
    assert_eq!(
        read(sheet_of(rows, END), None, PIECE).csv(),
        "\"|0=#ODD!\",\n"
    );
}

#[test]
fn a_quote_in_a_text_is_doubled() {
    let rows = r#"<row r="1"><c r="A1" t="str"><v>a</v></c></row><row r="2"><c r="A2" t="str"><v>say "hi", now</v></c></row>"#;
    assert_eq!(
        read(sheet_of(rows, END), None, PIECE).csv(),
        ",\"say \"\"hi\"\", now\"\n"
    );
}

#[test]
fn a_sheet_that_isnt_there_is_said() {
    let mut book = Book::open(bytes("types.xlsx")).unwrap();
    assert_eq!(book.read("March", PIECE, |_| ()), Err(DAMAGED));
}

/// Excel for Japanese, Chinese, and Korean writes a date's format by its
/// number alone, with no code in the file.
#[test]
fn a_date_whose_format_has_no_code_is_a_date() {
    let rows = r#"<row r="1"><c r="A1" t="str"><v>day</v></c><c r="B1" t="str"><v>at</v></c><c r="C1" t="str"><v>n</v></c></row><row r="2"><c r="A2" s="1"><v>46027</v></c><c r="B2" s="2"><v>0.5</v></c><c r="C2" s="0"><v>46027</v></c></row>"#;
    let heard = read(sheet_of(rows, END), None, PIECE);
    assert_eq!(heard.csv(), ",2026-01-05,12:00:00,46027\n");
}

/// One row of values is a row, not the names of an empty table.
#[test]
fn a_sheet_of_one_row_of_values_keeps_it() {
    let rows = r#"<row r="1"><c r="A1" t="str"><v>Totals</v></c></row><row r="2"><c r="A2"><v>120</v></c><c r="B2"><v>340</v></c></row>"#;
    let heard = read(sheet_of(rows, END), None, PIECE);
    assert_eq!(heard.csv(), ",\"Totals\"\n,120,340\n");
}
