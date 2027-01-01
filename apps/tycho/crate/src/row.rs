//! One row's values, as the page's Row tab shows them (`docs/DECISIONS.md`,
//! "Scope", 2026-11-20, "The row detail view always shows the active
//! cell's row"): every column, hidden ones included, in the view's order,
//! each value's exact text (a number and a timestamp as the source writes
//! them, never a format's), NULL as none, and text whole up to
//! [`MOST_CHARS`].
//!
//! The values come from the page the table holds when it's loaded
//! (`crate::table::Rows::loaded`), else from a query of that one row
//! (Tycho's rule 3: never the whole result); either way a page is read
//! through [`TallTablePage`], so both are the same here.

use seiza_duckdb::sql::ColumnInfo;
use seiza_tall_table::{CellValue, TallTablePage};
use serde::Serialize;

use crate::view::Controller;

/// The most characters of one value the page is given: the popover's cap.
/// The Row tab shows eight lines of it, with the whole length beside.
pub const MOST_CHARS: usize = 10_000;

/// The most characters of a value a press carries, for its menu's head,
/// which shows a line of it.
pub const PRESS_CHARS: usize = 200;

/// A row, as the page reads it (`web/src/frame/state.ts`, `RowValues`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RowValues {
    /// The rows `row` counts (`Workbench::rows_name`): a call that names
    /// the row again carries it back, refused once the rows changed.
    pub rows: String,
    /// 0-based.
    pub row: u64,
    /// In the view's order.
    pub fields: Vec<Field>,
}

/// One column's value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    /// The column's index in the file.
    pub index: usize,
    pub name: String,
    /// Its name as the page draws it (`Controller::drawn`: `sum (mass)`);
    /// a copy's header line is `name`.
    pub drawn: String,
    /// `number`, `text`, `time`, `boolean`, or `nested`: its badge.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// DuckDB's type name, cut ([`crate::nested::type_shown`]).
    pub data_type: String,
    pub hidden: bool,
    /// Its exact text, cut at [`MOST_CHARS`]; none for NULL.
    pub value: Option<String>,
    /// The whole value's length in characters (0 for NULL); for a value
    /// the page cut (`cut`), the characters held, the whole unknown.
    pub length: usize,
    /// A nested value the page carries cut ([`crate::nested::page_cut`]):
    /// `value` is its first [`MOST_CHARS`] characters, its whole length
    /// unknown (`docs/DECISIONS.md`, "Scope", 2026-12-20, "How the Row tab
    /// tells a value the page cut…"). Its copy holds those; it keeps and
    /// leaves out nothing, and a group keyed by it shows no rows.
    pub cut: bool,
    /// A nested value read whole beside this one, for its tree
    /// ([`crate::nested::whole`]): what is drawn of it is asked for apart.
    /// Set in the Row tab's values alone.
    pub whole: bool,
    /// What its cell draws, where that isn't the value, cut as `value` is:
    /// a period key's period (`2025` for `2025-01-01`), a text key's odd
    /// value in quotes (`"NY "`). Find keeps the value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<String>,
}

/// A value's exact text, cut at `most` characters, and its whole length:
/// none for NULL (or a cell the page doesn't have).
pub fn text(value: Option<CellValue<'_>>, most: usize) -> (Option<String>, usize) {
    match value {
        None | Some(CellValue::Null) => (None, 0),
        Some(value) => {
            let text = value.to_string();
            let length = text.chars().count();
            let cut = match text.char_indices().nth(most) {
                Some((at, _)) => text[..at].to_owned(),
                None => text,
            };
            (Some(cut), length)
        }
    }
}

/// Column `info`'s value as a field holds it: its exact text cut at `most`
/// characters, its length, and whether the page cut it, a value the page
/// cut held at its first [`MOST_CHARS`] characters whatever `most` is (the
/// page's last one is only the cut's mark).
pub fn field_text(
    info: &ColumnInfo,
    value: Option<CellValue<'_>>,
    most: usize,
) -> (Option<String>, usize, bool) {
    let (text, length) = text(value, most);
    if !crate::nested::page_cut(&info.data_type, length) {
        return (text, length, false);
    }
    let most = most.min(MOST_CHARS);
    let text = text.map(|text| match text.char_indices().nth(most) {
        Some((at, _)) => text[..at].to_owned(),
        None => text,
    });
    let held = text.as_deref().map_or(0, |text| text.chars().count());
    (text, held, true)
}

/// Row `row`'s values, from its place `at` in `page`, for `view`'s columns,
/// each cut at `most` characters ([`MOST_CHARS`] for the Row tab, none for a
/// copy).
pub fn read(
    view: &Controller,
    page: &impl TallTablePage,
    at: usize,
    row: u64,
    most: usize,
) -> RowValues {
    RowValues {
        rows: String::new(),
        row,
        fields: view
            .order()
            .iter()
            .map(|&index| {
                let info = &view.columns()[index];
                let whole = page.value(at, index);
                // From the whole value: a cut can end in a space the value
                // doesn't, or lose the one it does.
                let shown = match &whole {
                    Some(CellValue::Text(text)) => view.drawn_as(index, text),
                    _ => None,
                }
                .map(|drawn| match drawn.char_indices().nth(most) {
                    Some((end, _)) => format!("{}…", &drawn[..end]),
                    None => drawn,
                });
                let (value, length, cut) = field_text(info, whole, most);
                Field {
                    index,
                    name: info.name.clone(),
                    drawn: view.drawn(index),
                    kind: crate::table::type_name(info),
                    data_type: crate::nested::type_shown(&info.data_type),
                    hidden: view.is_hidden(index),
                    shown,
                    value,
                    length,
                    cut,
                    whole: false,
                }
            })
            .collect(),
    }
}

/// What the Row tab's copy buttons write: column `column`'s value as it
/// is (NULL as nothing), or with none the row as two lines of
/// tab-separated fields, the columns' names then their values, every
/// column in the view's order, hidden ones included, as the tab shows
/// them. A field is quoted as the table's copy quotes it (a tab, a line
/// break, or a `"` in it: quoted, its quotes doubled), so a spreadsheet
/// reads the two lines as a header and a row. None for a column the row
/// doesn't have.
pub fn copy_text(values: &RowValues, column: Option<usize>) -> Option<String> {
    if let Some(column) = column {
        let field = values.fields.iter().find(|field| field.index == column)?;
        return Some(field.value.clone().unwrap_or_default());
    }
    let line = |fields: &mut dyn Iterator<Item = &str>| {
        let mut line = String::new();
        for (i, field) in fields.enumerate() {
            if i > 0 {
                line.push('\t');
            }
            if field.contains(['\t', '\n', '\r', '"']) {
                line.push('"');
                line.push_str(&field.replace('"', "\"\""));
                line.push('"');
            } else {
                line.push_str(field);
            }
        }
        line
    };
    let names = line(&mut values.fields.iter().map(|field| field.name.as_str()));
    let row = line(
        &mut values
            .fields
            .iter()
            .map(|field| field.value.as_deref().unwrap_or("")),
    );
    Some(format!("{names}\n{row}"))
}

/// Whether a piece of the table's copy (whole rows of its TSV, quoted as
/// `copy_text` quotes) holds a value the page cut ([`crate::nested::page_cut`])
/// in a column `nested` marks, its fields in the copy's order: the copy
/// says so once it's written (`docs/DECISIONS.md`, "Scope", 2026-12-20,
/// "Past the cut…"). Read only for a copy of a nested column.
pub fn copy_holds_cut(piece: &str, nested: &[bool]) -> bool {
    let at_cut = |column: usize, chars: usize| {
        nested.get(column).copied().unwrap_or(false) && chars >= crate::nested::PAGE_CHARS
    };
    let (mut column, mut chars, mut quoted, mut start) = (0, 0, false, true);
    let mut text = piece.chars().peekable();
    while let Some(c) = text.next() {
        if quoted {
            match c {
                '"' if text.peek() == Some(&'"') => {
                    text.next();
                    chars += 1;
                }
                '"' => quoted = false,
                _ => chars += 1,
            }
            continue;
        }
        match c {
            '"' if start => quoted = true,
            '\t' | '\n' => {
                if at_cut(column, chars) {
                    return true;
                }
                column = if c == '\t' { column + 1 } else { 0 };
                chars = 0;
                start = true;
                continue;
            }
            _ => chars += 1,
        }
        start = false;
    }
    at_cut(column, chars)
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::sync::Arc;

    use arrow::array::{ArrayRef, Float64Array, Int64Array, RecordBatch, StringArray};
    use arrow::ipc::writer::StreamWriter;
    use seiza_duckdb::sql::ColumnInfo;
    use seiza_tall_table::{CellValue, TallTablePage};

    use super::{MOST_CHARS, PRESS_CHARS, copy_holds_cut, copy_text, field_text, read, text};
    use crate::group::{Grouping, Key, Summary};
    use crate::view::{Controller, Of, SourceKind, SourceView};

    fn view() -> Controller {
        let file = [
            ColumnInfo::new("id", "BIGINT"),
            ColumnInfo::new("name", "VARCHAR"),
            ColumnInfo::new("mass", "DOUBLE"),
        ];
        Controller::of_file(
            SourceView {
                kind: SourceKind::Parquet,
                name: "launches.parquet".into(),
                rows: 3,
                read: None,
                sheet: None,
            },
            &file,
        )
    }

    /// A loaded page as the table holds one: rows 1024 to 1026.
    struct Loaded;

    impl TallTablePage for Loaded {
        fn value(&self, row: usize, column: usize) -> Option<CellValue<'_>> {
            match (row, column) {
                (_, 0) => Some(CellValue::Text(Cow::Owned((1024 + row).to_string()))),
                (1, 1) => Some(CellValue::Null),
                (_, 1) => Some(CellValue::Text(Cow::Borrowed("Sputnik 1"))),
                _ => Some(CellValue::Float(83.6)),
            }
        }

        fn heap_bytes(&self) -> usize {
            0
        }
    }

    #[test]
    fn a_rows_values_from_a_loaded_page() {
        let mut view = view();
        view.pin(2).unwrap();
        view.hide(1).unwrap();
        let row = read(&view, &Loaded, 1, 1025, MOST_CHARS);
        assert_eq!(row.row, 1025);
        // The view's order, the hidden column kept and marked.
        let names: Vec<_> = row.fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["mass", "id", "name"]);
        assert_eq!(row.fields[0].value.as_deref(), Some("83.6"));
        assert_eq!(row.fields[0].kind, "number");
        assert_eq!(row.fields[1].value.as_deref(), Some("1025"));
        assert!(row.fields[2].hidden);
        assert_eq!(
            (row.fields[2].value.as_deref(), row.fields[2].length),
            (None, 0)
        );
        let json = serde_json::to_string(&row.fields[0]).unwrap();
        assert_eq!(
            json,
            r#"{"index":2,"name":"mass","drawn":"mass","type":"number","dataType":"DOUBLE","hidden":false,"value":"83.6","length":4,"cut":false,"whole":false}"#
        );
    }

    #[test]
    fn a_long_keys_quotes_are_read_from_the_whole_value() {
        let file = [ColumnInfo::new("note", "VARCHAR")];
        let grouping = Grouping::new(vec![Key::column("note")], Vec::new(), Vec::new());
        let columns = grouping.columns(&file).unwrap();
        let grouped = Controller::made_of(
            view().view().source.clone(),
            &columns,
            Of::Grouping(grouping),
        );
        let field = |text: &str| {
            let page = seiza_duckdb::arrow::decode(one_text(text)).unwrap();
            read(&grouped, &page, 0, 0, MOST_CHARS).fields.remove(0)
        };
        let prose = "x".repeat(MOST_CHARS - 1);
        // Its cut ends in a space, the value doesn't: drawn as it is.
        let plain = field(&format!("{prose} and more"));
        assert!(plain.value.unwrap().ends_with(' '));
        assert_eq!(plain.shown, None);
        // The value ends in a space past its cut: drawn in quotes, cut.
        let odd = field(&format!("{prose}xyz "));
        assert!(odd.value.unwrap().ends_with('x'));
        let shown = odd.shown.unwrap();
        assert!(shown.starts_with("\"x") && shown.ends_with("x…"));
        assert_eq!(shown.chars().count(), MOST_CHARS + 1);
        assert_eq!(field("NY ").shown.as_deref(), Some("\"NY \""));
    }

    /// One text, as DuckDB answers with it.
    fn one_text(text: &str) -> Vec<u8> {
        let column: ArrayRef = Arc::new(StringArray::from(vec![text]));
        let batch = RecordBatch::try_from_iter([("note", column)]).unwrap();
        let mut bytes = Vec::new();
        let mut writer = StreamWriter::try_new(&mut bytes, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        bytes
    }

    /// The bytes DuckDB answers one row's query with.
    fn one_row(name: &str) -> Vec<u8> {
        let columns: Vec<ArrayRef> = vec![
            Arc::new(Int64Array::from(vec![7])),
            Arc::new(StringArray::from(vec![name])),
            Arc::new(Float64Array::from(vec![0.1 + 0.2])),
        ];
        let batch =
            RecordBatch::try_from_iter(["id", "name", "mass"].into_iter().zip(columns)).unwrap();
        let mut bytes = Vec::new();
        let mut writer = StreamWriter::try_new(&mut bytes, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        bytes
    }

    #[test]
    fn a_rows_values_read_as_one_row() {
        // An unloaded row is read alone, its answer a page of one row.
        let long = "x".repeat(MOST_CHARS + 5);
        let page = seiza_duckdb::arrow::decode(one_row(&long)).unwrap();
        assert_eq!(page.num_rows(), 1);
        let row = read(&view(), &page, 0, 70_000, MOST_CHARS);
        assert_eq!(row.fields[0].value.as_deref(), Some("7"));
        // Text whole up to the cap, its length whole.
        assert_eq!(
            row.fields[1].value.as_ref().map(String::len),
            Some(MOST_CHARS)
        );
        assert_eq!(row.fields[1].length, MOST_CHARS + 5);
        // A float's exact text, not a rounding.
        assert_eq!(row.fields[2].value.as_deref(), Some("0.30000000000000004"));
    }

    #[test]
    fn a_nested_value_the_page_cut_is_held_at_the_cap_its_length_unknown() {
        let list = ColumnInfo::new("tags", "VARCHAR[]");
        let flat = ColumnInfo::new("note", "VARCHAR");
        let at_cut = "[".to_owned() + &"x".repeat(crate::nested::PAGE_CHARS - 1);
        let value = || Some(CellValue::Text(Cow::Borrowed(at_cut.as_str())));
        // Read whole (a keep, a copy) or for the Row tab: its first 10,000
        // characters, cut, its length those.
        for most in [MOST_CHARS, usize::MAX] {
            let (text, length, cut) = field_text(&list, value(), most);
            assert!(cut);
            assert_eq!(length, MOST_CHARS);
            assert_eq!(text.map(|text| text.chars().count()), Some(MOST_CHARS));
        }
        // A press's line, cut shorter still.
        let (text, _, cut) = field_text(&list, value(), PRESS_CHARS);
        assert!(cut);
        assert_eq!(text.map(|text| text.chars().count()), Some(PRESS_CHARS));
        // Under the cut a nested value is whole; a flat text is never cut.
        let short = "[a, b]";
        let (text, length, cut) = field_text(
            &list,
            Some(CellValue::Text(Cow::Borrowed(short))),
            usize::MAX,
        );
        assert_eq!((text.as_deref(), length, cut), (Some(short), 6, false));
        let (_, length, cut) = field_text(&flat, value(), usize::MAX);
        assert_eq!((length, cut), (crate::nested::PAGE_CHARS, false));
        assert_eq!(
            field_text(&list, Some(CellValue::Null), MOST_CHARS),
            (None, 0, false)
        );
    }

    #[test]
    fn a_copys_piece_is_read_for_a_cut_value_in_a_nested_column() {
        let cut = "x".repeat(crate::nested::PAGE_CHARS);
        let whole = "x".repeat(MOST_CHARS);
        let nested = [false, true];
        // A piece's rows start with their line break, but its first.
        assert!(copy_holds_cut(&format!("a\t{cut}"), &nested));
        assert!(copy_holds_cut(&format!("\na\t[1]\nb\t{cut}"), &nested));
        assert!(!copy_holds_cut(&format!("\na\t{whole}\nb\t"), &nested));
        // A flat column's long text isn't a cut.
        assert!(!copy_holds_cut(&format!("{cut}\t[1]"), &nested));
        // A quoted field counts its doubled quotes as one, and its tabs and
        // line breaks as characters, not fields.
        let quoted = format!("\"{}\"", "\"\"".repeat(crate::nested::PAGE_CHARS - 1));
        assert!(!copy_holds_cut(&format!("a\t{quoted}"), &nested));
        let quoted = format!("\"{}\t\n\"\"\"", "x".repeat(crate::nested::PAGE_CHARS - 3));
        assert!(copy_holds_cut(&format!("a\t{quoted}\nb\t[]"), &nested));
        assert!(!copy_holds_cut(&format!("{quoted}\t[]"), &nested));
        // Past the copy's columns, nothing is nested.
        assert!(!copy_holds_cut(&format!("a\t[]\t{cut}"), &nested));
    }

    #[test]
    fn a_values_text_is_cut_by_characters() {
        let value = Some(CellValue::Text(Cow::Borrowed("日付日付")));
        assert_eq!(text(value.clone(), 2), (Some("日付".into()), 4));
        assert_eq!(text(value, 10), (Some("日付日付".into()), 4));
        assert_eq!(text(Some(CellValue::Null), 10), (None, 0));
        assert_eq!(text(None, 10), (None, 0));
    }

    /// A summary's column is drawn with a space and copied by its name.
    #[test]
    fn a_grouped_rows_copy_names_its_columns_as_they_are_typed() {
        let sum = Summary::Sum("mass".into());
        let grouping = Grouping::new(vec![Key::column("name")], vec![sum], Vec::new());
        let made = grouping.columns(view().columns()).unwrap();
        let source = view().view().source.clone();
        let view = Controller::made_of(source, &made, Of::Grouping(grouping));
        let row = read(&view, &Loaded, 0, 0, usize::MAX);
        let drawn: Vec<_> = row
            .fields
            .iter()
            .map(|field| field.drawn.as_str())
            .collect();
        assert!(drawn.contains(&"sum (mass)"), "{drawn:?}");
        let copied = copy_text(&row, None).unwrap();
        let names: Vec<_> = copied.lines().next().unwrap().split('\t').collect();
        assert!(names.contains(&"sum(mass)"), "{names:?}");
    }

    #[test]
    fn a_copy_is_whole_and_quoted_as_the_tables() {
        let long = "x".repeat(MOST_CHARS + 5);
        let page = seiza_duckdb::arrow::decode(one_row(&long)).unwrap();
        let whole = read(&view(), &page, 0, 70_000, usize::MAX);
        assert_eq!(copy_text(&whole, Some(1)), Some(long));
        let page = seiza_duckdb::arrow::decode(one_row("say \"hi\"\tthere")).unwrap();
        let row = read(&view(), &page, 0, 0, usize::MAX);
        assert_eq!(
            copy_text(&row, None).as_deref(),
            Some("id\tname\tmass\n7\t\"say \"\"hi\"\"\tthere\"\t0.30000000000000004")
        );
        // NULL is nothing; a column the row lacks is no copy.
        let mut view = view();
        view.hide(1).unwrap();
        let row = read(&view, &Loaded, 1, 1025, usize::MAX);
        assert_eq!(copy_text(&row, Some(1)).as_deref(), Some(""));
        assert_eq!(
            copy_text(&row, None).as_deref(),
            Some("id\tname\tmass\n1025\t\t83.6")
        );
        assert_eq!(copy_text(&row, Some(9)), None);
    }
}
