use super::*;
use crate::testing::{bytes, entries, zipped};

fn refused(name: &str) -> Refused {
    Book::open(bytes(name)).err().unwrap()
}

#[test]
fn what_isnt_a_workbook_says_which() {
    assert_eq!(refused("locked.xlsx"), Refused::Password);
    assert_eq!(refused("old.xls"), Refused::Old);
    assert_eq!(refused("not-a-workbook.xlsx"), Refused::NotOne);
    assert_eq!(refused("a-csv.xlsx"), Refused::NotOne);
    assert_eq!(refused("cut-short.xlsx"), Refused::CutShort);
    let of = |files: &[(&str, &str)]| Book::open(zipped(files)).err().unwrap();
    assert_eq!(of(&[("xl/workbook.bin", "")]), Refused::Other);
    assert_eq!(of(&[("mimetype", ""), ("content.xml", "")]), Refused::Other);
    assert_eq!(of(&[("content.xml", "")]), Refused::NotOne);
    assert_eq!(of(&[("xl/workbook.xml", "<workbook")]), Refused::Damaged);
}

/// Each refusal's word, which the app's own words are found by
/// (`crate/src/xlsx.rs`).
#[test]
fn a_refusals_word() {
    for (refused, word) in [
        (Refused::Password, "password"),
        (Refused::Old, "old"),
        (Refused::Other, "other"),
        (Refused::NotOne, "not-one"),
        (Refused::CutShort, "cut-short"),
        (Refused::TooLarge, "too-large"),
        (Refused::NoCells, "no-cells"),
        (Refused::Damaged, "damaged"),
    ] {
        assert_eq!(refused.word(), word);
    }
}

/// Cut anywhere, it's refused and never read in part.
#[test]
fn a_workbook_cut_anywhere_is_refused() {
    let whole = bytes("types.xlsx");
    for length in (0..whole.len()).step_by(97) {
        let cut = Book::open(whole[..length].to_vec());
        assert!(
            matches!(
                cut,
                Err(Refused::CutShort | Refused::NotOne | Refused::Damaged)
            ),
            "cut at {length}"
        );
    }
}

#[test]
fn the_file_and_its_strings_have_a_most() {
    let whole = bytes("strings.xlsx");
    let strings = entries(&whole)["xl/sharedStrings.xml"].len() as u64;
    let most = whole.len() as u64 + strings;
    assert!(Book::within(whole.clone(), most).is_ok());
    assert_eq!(Book::within(whole, most - 1).err(), Some(Refused::TooLarge));
}

#[test]
fn the_sheets_and_the_one_it_opens_at() {
    let sheets = |name: &str| Book::open(bytes(name)).unwrap().sheets();
    let six = sheets("sheets.xlsx");
    let said: Vec<(&str, bool, bool)> = six
        .iter()
        .map(|sheet| (sheet.name.as_str(), sheet.hidden, sheet.cells))
        .collect();
    assert_eq!(
        said,
        [
            ("Summary", false, true),
            ("Q1 & Q2's", false, true),
            ("売上", false, true),
            ("Lookup", true, true),
            ("Config", true, true),
            ("Notes", false, false),
        ]
    );
    assert_eq!(first(&six), Some(0));
    // A chart is no sheet of cells.
    let chart = sheets("chart-sheet.xlsx");
    assert!(chart[0].chart && !chart[0].cells);
    assert_eq!(first(&chart), Some(1));
    // No visible sheet with cells: the first hidden one that has some.
    let hidden = |cells: bool| Sheet {
        name: String::new(),
        hidden: true,
        chart: false,
        cells,
    };
    let empty = Sheet {
        hidden: false,
        ..hidden(false)
    };
    let list = [empty, hidden(false), hidden(true), hidden(true)];
    assert_eq!(first(&list), Some(2));
    assert_eq!(first(&list[..2]), None);
}

/// A cell with a style and nothing in it isn't one that holds something.
#[test]
fn a_sheet_of_styled_blanks_has_no_cells() {
    let has = |row: &str| {
        let book = crate::testing::sheet_of(row, crate::testing::END);
        Book::open(book).unwrap().sheets()[0].cells
    };
    assert!(!has(
        r#"<row r="1"><c r="A1" s="1"/><c r="B1" s="1"/></row>"#
    ));
    assert!(has(
        r#"<row r="1"><c r="A1" s="1"/><c r="B1"><v>1</v></c></row>"#
    ));
}

/// How much is read is by the part the reader is in, one's end being no
/// other's start.
#[test]
fn how_much_of_a_part_is_read() {
    let mut book = Book::open(bytes("types.xlsx")).unwrap();
    book.parts = vec![20..40, 10..20];
    let share = book.share();
    for (at, said) in [
        (5, 0.0),
        (15, 0.5),
        (20, 1.0),
        (30, 0.5),
        (40, 1.0),
        (45, 0.0),
    ] {
        book.at.set(at);
        assert_eq!(share(), said, "at {at}");
    }
}

/// `calamine` follows the name the workbook gives its main part, whatever it
/// is; a document of another kind isn't a workbook for having one.
#[test]
fn the_main_part_may_have_any_name() {
    let row = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;
    let of = |kind: &str| {
        let book =
            crate::testing::zipped_as("xl/workbook2.xml", Some(kind), row, crate::testing::END);
        Book::open(book).map(|mut book| book.sheets().len()).err()
    };
    for kind in [
        "openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
        "ms-excel.sheet.macroEnabled.main+xml",
    ] {
        assert_eq!(of(kind), None, "{kind}");
    }
    for kind in [
        "openxmlformats-officedocument.wordprocessingml.template.main+xml",
        // A workbook inside a document.
        "openxmlformats-officedocument.spreadsheetml.sheet",
    ] {
        assert_eq!(of(kind), Some(Refused::NotOne), "{kind}");
    }
}
