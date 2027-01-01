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
    start: Start,
    totals: Option<Totals>,
}

impl Heard {
    fn csv(&self) -> String {
        self.pieces.iter().map(|(csv, ..)| csv.as_str()).collect()
    }
}

fn read(workbook: Vec<u8>, sheet: Option<&str>, piece: usize) -> Heard {
    read_as(workbook, sheet, piece, &How::default())
}

fn read_as(workbook: Vec<u8>, sheet: Option<&str>, piece: usize, how: &How) -> Heard {
    let mut book = Book::open(workbook).unwrap();
    let sheets = book.sheets();
    let name = sheet.map_or_else(
        || sheets[crate::first(&sheets).unwrap()].name.clone(),
        str::to_owned,
    );
    let mut heard = Heard::default();
    let ended = book.read_as(&name, piece, how, |said| match said {
        Said::Start(start) => {
            assert!(heard.names.is_empty(), "one start");
            heard.header = start.header;
            heard.names.clone_from(&start.names);
            heard.start = start.clone();
        }
        Said::End(totals) => {
            assert!(heard.totals.is_none(), "one end");
            heard.totals = Some(totals.clone());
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

fn totals(name: &str) -> (Start, Totals) {
    let heard = whole(name);
    (heard.start, heard.totals.expect("read to its end"))
}

fn kinds(totals: &Totals, names: &[String], column: &str) -> Vec<(char, u32)> {
    let field = names.iter().position(|name| name == column).unwrap();
    let mut kinds = totals.columns[field].kinds.clone();
    kinds.sort_unstable();
    kinds
}

fn samples(totals: &Totals, names: &[String], column: &str, kind: char) -> Vec<(String, String)> {
    let field = names.iter().position(|name| name == column).unwrap();
    let all = totals.columns[field].samples.iter();
    all.filter(|sample| sample.kind == kind)
        .map(|sample| (sample.text.clone(), sample.cell.clone()))
        .collect()
}

#[test]
fn the_rows_above_the_header_are_counted_and_the_first_quoted() {
    let (start, totals) = totals("title.xlsx");
    assert_eq!(start.header, Some(4));
    assert_eq!(start.above, 2);
    assert_eq!(start.first_above, "Regional sales report");
    let heads: Vec<(u32, &str)> = start.heads.iter().map(|(n, t)| (*n, &**t)).collect();
    assert_eq!(
        heads[..4],
        [
            (1, "Regional sales report"),
            (2, "Generated, 2026-12-01"),
            (4, "region, account, amount"),
            (5, "North, Ada Finch, 120.5"),
        ]
    );
    assert_eq!((totals.last, totals.blank), (8, 0));
    // A plain sheet has none above, and nothing to say of them.
    let (start, _) = self::totals("types.xlsx");
    assert_eq!((start.above, &*start.first_above), (0, ""));
    // A row's head is its first four cells, said to go on.
    assert_eq!(
        start.heads[0],
        (1, "id, customer, zip_text, zip_number…".into())
    );
}

#[test]
fn blank_rows_inside_the_sheet_are_counted() {
    let (_, totals) = totals("blank-row.xlsx");
    assert_eq!((totals.last, totals.blank), (10, 4));
    // Those above the header aren't the table's.
    let (_, totals) = self::totals("offset.xlsx");
    assert_eq!((totals.last, totals.blank), (6, 0));
    // With no header, none before the first row.
    let heard = read(
        sheet_of(
            r#"<row r="3"><c r="A3"><v>1</v></c></row><row r="6"><c r="A6"><v>2</v></c></row>"#,
            END,
        ),
        None,
        PIECE,
    );
    let totals = heard.totals.unwrap();
    assert_eq!((heard.header, totals.last, totals.blank), (None, 6, 2));
}

#[test]
fn each_columns_cells_are_counted_by_kind_with_the_first_of_each() {
    let (start, totals) = totals("mixed.xlsx");
    let names = &start.names;
    assert_eq!(
        kinds(&totals, names, "amount"),
        [('i', 500), ('n', 1499), ('t', 1)]
    );
    assert_eq!(
        samples(&totals, names, "amount", 't'),
        [("n/a".into(), "A1501".into())]
    );
    assert_eq!(kinds(&totals, names, "due"), [('d', 1999), ('t', 1)]);
    assert_eq!(
        samples(&totals, names, "due", 't'),
        [("TBD".into(), "B1502".into())]
    );
    assert_eq!(samples(&totals, names, "due", 'd').len(), SAMPLES);
    let (start, totals) = self::totals("errors.xlsx");
    assert_eq!(kinds(&totals, &start.names, "amount"), [('e', 1), ('i', 6)]);
    assert_eq!(
        samples(&totals, &start.names, "amount", 'e'),
        [("#N/A".into(), "B3".into())]
    );
    assert_eq!(
        samples(&totals, &start.names, "errors", 'e'),
        [
            ("#N/A".into(), "A2".into()),
            ("#DIV/0!".into(), "A3".into()),
            ("#VALUE!".into(), "A4".into())
        ]
    );
    let (start, totals) = self::totals("types.xlsx");
    assert_eq!(
        samples(&totals, &start.names, "zip_number", 'z')[0],
        ("00501".into(), "D2".into())
    );
}

#[test]
fn what_the_workbook_hides_merges_and_saved_with_no_result() {
    let (_, totals) = totals("hidden.xlsx");
    assert!(totals.scanned);
    assert_eq!(totals.hidden_rows, 2);
    assert_eq!(totals.hidden_columns, ["cost"]);
    let (start, totals) = self::totals("merged.xlsx");
    let merged: Vec<(&str, u32)> = start
        .names
        .iter()
        .zip(&totals.columns)
        .map(|(name, column)| (&**name, column.merged))
        .collect();
    // The blocks in and above the header's row aren't the table's.
    assert_eq!(merged[0], ("region", 1));
    assert!(merged[1..].iter().all(|(_, merged)| *merged == 0));
    let (start, totals) = self::totals("no-result.xlsx");
    let none: Vec<(&str, u32)> = start
        .names
        .iter()
        .zip(&totals.columns)
        .map(|(name, column)| (&**name, column.uncomputed))
        .collect();
    assert_eq!(
        none,
        [("a", 0), ("b", 0), ("sum", 5), ("zero", 0), ("some", 1)]
    );
    // A hidden column with no header, its first value past the first piece, is
    // named as it was when it was found.
    let mut rows = String::from(
        r#"<cols><col min="2" max="2" hidden="1"/></cols><sheetData><row r="1"><c r="A1" t="str"><v>id</v></c></row>"#,
    );
    for y in 2..=200 {
        let late = if y > 150 {
            format!(r#"<c r="B{y}"><v>{y}</v></c>"#)
        } else {
            String::new()
        };
        rows.push_str(&format!(
            r#"<row r="{y}"><c r="A{y}"><v>{y}</v></c>{late}</row>"#
        ));
    }
    let late = read(crate::testing::sheet_with(&rows, END), None, 64);
    assert_eq!(late.names, ["id"]);
    assert_eq!(late.totals.unwrap().hidden_columns, ["column1"]);
    let (_, plain) = self::totals("types.xlsx");
    assert!(plain.scanned);
    assert_eq!((plain.hidden_rows, plain.hidden_columns.len()), (0, 0));
}

#[test]
fn a_sheet_that_ends_early_says_nothing_of_its_whole() {
    let heard = read(
        sheet_of(
            r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="1"><c r="A1"><v>2</v></c></row>"#,
            END,
        ),
        None,
        PIECE,
    );
    assert_eq!(heard.ended, Some(DAMAGED));
    assert_eq!(heard.totals, None);
}

fn header(header: Header) -> How {
    How {
        header,
        columns: Vec::new(),
    }
}

#[test]
fn the_row_asked_names_the_columns() {
    let heard = read_as(bytes("title.xlsx"), None, PIECE, &header(Header::Row(5)));
    assert_eq!(heard.ended, None);
    assert_eq!(heard.header, Some(5));
    assert_eq!(heard.names, ["North", "Ada Finch", "120.5"]);
    assert_eq!(heard.start.above, 3);
    assert_eq!(heard.start.first_above, "Regional sales report");
    assert_eq!(heard.start.heads.len(), 7);
    assert_eq!(heard.pieces[0].1, 3);
    assert_eq!(
        heard.csv(),
        ",\"South\",\"Bo Marsh\",80\n,\"West\",\"Cy Vale\",42.25\n,\"Total\",,242.75\n"
    );
    // The row the rule finds, asked for, reads the same.
    let asked = read_as(bytes("title.xlsx"), None, PIECE, &header(Header::Row(4)));
    let found = whole("title.xlsx");
    assert_eq!(
        (asked.csv(), asked.names, asked.start),
        (found.csv(), found.names, found.start)
    );
}

#[test]
fn a_row_with_nothing_in_it_or_past_the_last_names_none() {
    for row in [3, 9, 0, 1_048_577] {
        let heard = read_as(bytes("title.xlsx"), None, PIECE, &header(Header::Row(row)));
        assert_eq!(heard.ended, Some(NO_HEADER), "row {row}");
        assert!(
            heard.names.is_empty() && heard.pieces.is_empty(),
            "row {row}"
        );
    }
    // A row of empty texts alone holds nothing.
    let empty = sheet_of(
        r#"<row r="1"><c r="A1" t="str"><v></v></c></row><row r="2"><c r="A2"><v>1</v></c></row>"#,
        END,
    );
    assert_eq!(
        read_as(empty, None, PIECE, &header(Header::Row(1))).ended,
        Some(NO_HEADER)
    );
}

/// A header far down: the rows above it are passed, never held, and the
/// first of them still said.
#[test]
fn a_header_row_past_the_first_piece_is_reached() {
    let mut rows = String::new();
    for y in 1..=400 {
        rows.push_str(&format!(r#"<row r="{y}"><c r="A{y}" t="str"><v>line {y}</v></c><c r="B{y}"><v>{y}</v></c></row>"#));
    }
    let heard = read_as(sheet_of(&rows, END), None, 64, &header(Header::Row(300)));
    assert_eq!(heard.ended, None);
    assert_eq!(heard.names, ["line 300", "300"]);
    assert_eq!(
        (heard.start.above, &*heard.start.first_above),
        (299, "line 1, 1")
    );
    assert_eq!(heard.start.heads.len(), AHEAD);
    assert_eq!(heard.pieces.iter().map(|piece| piece.1).sum::<u32>(), 100);
    assert_eq!(heard.totals.unwrap().last, 400);
}

#[test]
fn with_no_header_every_row_is_data() {
    let heard = read_as(bytes("title.xlsx"), None, PIECE, &header(Header::None));
    assert_eq!(heard.header, None);
    assert_eq!(heard.names, ["column0", "column1", "column2"]);
    assert_eq!(heard.start.above, 0);
    assert_eq!(heard.pieces[0].1, 7);
    // The blank row under the title is inside the table now.
    assert_eq!(heard.totals.unwrap().blank, 1);
}

fn column(name: &str, read: As) -> How {
    How {
        header: Header::Found,
        columns: vec![(name.into(), read)],
    }
}

#[test]
fn a_column_read_as_numbers_or_dates_leaves_its_strays_out() {
    let field = |heard: &Heard, name: &str| heard.names.iter().position(|n| n == name).unwrap();
    let kinds_written = |heard: &Heard, name: &str| {
        let at = field(heard, name);
        let mut all: Vec<char> = heard
            .pieces
            .iter()
            .flat_map(|piece| piece.2[at].chars())
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    };
    let line = |heard: &Heard, row: usize| heard.csv().lines().nth(row - 2).unwrap().to_owned();
    let found = whole("mixed.xlsx");
    assert!(line(&found, 1501).starts_with(",\"n/a\","));
    let numbers = read_as(
        bytes("mixed.xlsx"),
        None,
        PIECE,
        &column("amount", As::Numbers),
    );
    assert_eq!(kinds_written(&numbers, "amount"), ['i', 'n']);
    assert!(
        line(&numbers, 1501).starts_with(",,"),
        "{}",
        line(&numbers, 1501)
    );
    assert_eq!(line(&numbers, 1500), line(&found, 1500));
    // Counted as what it is, read as whatever.
    let totals = numbers.totals.as_ref().unwrap();
    assert_eq!(
        kinds(totals, &numbers.names, "amount"),
        [('i', 500), ('n', 1499), ('t', 1)]
    );
    let dates = read_as(bytes("mixed.xlsx"), None, PIECE, &column("due", As::Dates));
    assert_eq!(kinds_written(&dates, "due"), ['d']);
    assert!(!line(&dates, 1502).contains("TBD"));
    // A date-time is a date's kin, and a number is no date.
    let seen = read_as(bytes("mixed.xlsx"), None, PIECE, &column("seen", As::Dates));
    assert_eq!(kinds_written(&seen, "seen"), ['d', 's']);
    let none = read_as(
        bytes("mixed.xlsx"),
        None,
        PIECE,
        &column("amount", As::Dates),
    );
    assert_eq!(kinds_written(&none, "amount"), []);
    // An error stays the row's own, empty in its column.
    let errors = read_as(
        bytes("errors.xlsx"),
        None,
        PIECE,
        &column("amount", As::Numbers),
    );
    assert_eq!(errors.csv(), whole("errors.xlsx").csv());
}

#[test]
fn a_column_read_as_text_keeps_every_value_as_written() {
    let text = read_as(bytes("types.xlsx"), None, PIECE, &column("id", As::Text));
    assert_eq!(text.pieces[0].2[0], "t");
    assert!(text.csv().starts_with(",\"1\",\"Ada Finch\""));
    // Digits shown with zeros are a number read as numbers.
    let zip = read_as(
        bytes("types.xlsx"),
        None,
        PIECE,
        &column("zip_number", As::Numbers),
    );
    assert_eq!(zip.pieces[0].2[3], "i");
    assert!(zip.csv().starts_with(",1,\"Ada Finch\",\"00501\",501,"));
    // One whose format puts marks among its digits is the number it holds,
    // never read back from what is shown.
    let shown = sheet_of(
        r#"<row r="1"><c r="A1" t="str"><v>ssn</v></c></row><row r="2"><c r="A2" s="3"><v>12345678</v></c></row>"#,
        END,
    );
    let found = read(shown.clone(), None, PIECE);
    assert_eq!(found.csv(), ",012-34-5678\n");
    let ssn = read_as(shown, None, PIECE, &column("ssn", As::Numbers));
    assert_eq!(
        (ssn.csv(), &*ssn.pieces[0].2[0]),
        (",12345678\n".to_owned(), "i")
    );
    // An error in it is put back by the app, from the row's own.
    let errors = read_as(
        bytes("errors.xlsx"),
        None,
        PIECE,
        &column("amount", As::Text),
    );
    assert!(
        errors.csv().contains("\"|0=#DIV/0!|1=#N/A\",\n"),
        "{}",
        errors.csv()
    );
    let at = errors.pieces[0].2[1].clone();
    assert!(
        at.contains('t') && at.contains('e') && !at.contains('i'),
        "{at}"
    );
    // A name no column has changes nothing.
    let other = read_as(
        bytes("types.xlsx"),
        None,
        PIECE,
        &column("nothing", As::Text),
    );
    assert_eq!(other.csv(), whole("types.xlsx").csv());
}

/// A column found after the first rows is read as asked too.
#[test]
fn a_late_column_is_read_as_asked_by_its_name() {
    let late = read_as(
        bytes("turns.xlsx"),
        None,
        256,
        &column("column10", As::Text),
    );
    let found: Vec<&String> = late.pieces.iter().flat_map(|piece| &piece.3).collect();
    assert_eq!(found, ["column10"]);
    assert!(late.csv().contains(",\"7\"\n"), "its value as text");
}

/// A hidden row that names the columns isn't one of the table's rows.
#[test]
fn a_hidden_header_row_is_not_a_hidden_row_shown() {
    let rows = r#"<row r="1" hidden="1"><c r="A1" t="str"><v>id</v></c></row><row r="2"><c r="A2"><v>1</v></c></row><row r="3" hidden="1"><c r="A3"><v>2</v></c></row>"#;
    let heard = read(sheet_of(rows, END), None, PIECE);
    assert_eq!(heard.header, Some(1));
    assert_eq!(heard.totals.unwrap().hidden_rows, 1);
}
