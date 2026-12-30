//! A workbook read by `calamine`, each cell as its kind and its value
//! (`data/xlsx-expected.ts` spells them), for the judge that DuckDB's
//! extension is held to; and a sheet written out as CSV in pieces, the way
//! its rows would reach DuckDB. A bench's code, to price the way with: what
//! it takes beside `calamine` is counted from this file.

use std::fmt::Write as _;
use std::io::Cursor;

use crate::json;
use calamine::{DataRef, Reader, SheetType, SheetVisible, Xlsx, XlsxError};

/// What a cell holds, with the kind its format gives it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    Text(String),
    Number(f64),
    /// A number its format shows with zeros in front: as shown.
    Zeros(String),
    Bool(bool),
    Error(String),
    Date(String),
    Stamp(String),
    Time(String),
    Length(String),
    /// A formula with no saved result.
    NoResult,
}

impl Value {
    /// The kind's letter, as `xlsx-expected.ts` spells it.
    pub fn letter(&self) -> char {
        match self {
            Value::Empty => ' ',
            Value::Text(_) => 't',
            Value::Number(_) => 'n',
            Value::Zeros(_) => 'z',
            Value::Bool(_) => 'b',
            Value::Error(_) => 'e',
            Value::Date(_) => 'd',
            Value::Stamp(_) => 's',
            Value::Time(_) => 'h',
            Value::Length(_) => 'l',
            Value::NoResult => 'x',
        }
    }

    pub fn write(&self, out: &mut String) {
        match self {
            Value::Empty | Value::NoResult => {}
            Value::Number(n) => {
                let from = out.len();
                let _ = write!(out, "{n:?}");
                if out[from..].ends_with(".0") {
                    out.truncate(out.len() - 2);
                }
            }
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Text(s)
            | Value::Zeros(s)
            | Value::Error(s)
            | Value::Date(s)
            | Value::Stamp(s)
            | Value::Time(s)
            | Value::Length(s) => out.push_str(s),
        }
    }
}

/// What a number format makes of a number.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    AsNumber,
    /// All zeros and literals (`00000`, `000-00-0000`): digits to fill.
    Zeros(Vec<char>),
    When {
        date: bool,
        time: bool,
        length: bool,
    },
}

/// Reads the first section of a format's code: its letters outside quotes,
/// escapes, and brackets.
fn shown(code: &str) -> Shown {
    let (mut date, mut time, mut month, mut length, mut other) =
        (false, false, false, false, false);
    let mut zeros = Vec::new();
    let mut chars = code.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ';' => break,
            '"' => zeros.extend(chars.by_ref().take_while(|c| *c != '"')),
            '\\' => zeros.extend(chars.next()),
            '_' | '*' => {
                chars.next();
                other = true;
            }
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                let lower = inside.to_ascii_lowercase();
                if !lower.is_empty() && lower.chars().all(|c| matches!(c, 'h' | 'm' | 's')) {
                    length = true;
                }
            }
            'G' | 'g'
                if chars
                    .clone()
                    .take(6)
                    .collect::<String>()
                    .eq_ignore_ascii_case("eneral") =>
            {
                return Shown::AsNumber;
            }
            'y' | 'Y' | 'd' | 'D' => date = true,
            'h' | 'H' | 's' | 'S' => time = true,
            'm' | 'M' => month = true,
            '0' | '-' | ' ' | '(' | ')' | '/' => zeros.push(c),
            _ => other = true,
        }
    }
    if date || time || month || length {
        let date = date || (month && !time && !length);
        return Shown::When { date, time, length };
    }
    if !other && zeros.iter().filter(|c| **c == '0').count() > 1 {
        return Shown::Zeros(zeros);
    }
    Shown::AsNumber
}

/// `n`'s digits in a format of zeros and literals, or nothing where the
/// format shows it whole or it isn't a whole number of digits.
fn padded(n: f64, format: &[char]) -> Option<String> {
    if n < 0.0 || n.fract() != 0.0 || n >= 1e15 {
        return None;
    }
    let mut digits: Vec<char> = format!("{n:.0}").chars().collect();
    let mut out = Vec::new();
    for c in format.iter().rev() {
        out.push(if *c == '0' {
            digits.pop().unwrap_or('0')
        } else {
            *c
        });
    }
    out.extend(digits.iter().rev());
    Some(out.iter().rev().collect())
}

/// The last day a sheet can hold, 9999-12-31, in the 1900 system.
const LAST_DAY: f64 = 2_958_466.0;

/// A serial number as a date, a time, or both. The 1900 system counts a
/// 29 February 1900 that never was, as day 60: kept, since it's what the cell shows.
fn when(serial: f64, date: bool, time: bool, length: bool, is_1904: bool) -> Value {
    let days = if is_1904 { serial + 1462.0 } else { serial };
    if serial < 0.0 || days >= LAST_DAY {
        return Value::Number(serial);
    }
    // To the millisecond, the most a serial number holds.
    let millis = (if length || !date { serial } else { days } * 86_400_000.0).round() as i64;
    let (day, rest) = (millis.div_euclid(86_400_000), millis.rem_euclid(86_400_000));
    let clock = |hours: i64| {
        let mut out = format!(
            "{hours:02}:{:02}:{:02}",
            rest / 60_000 % 60,
            rest / 1000 % 60
        );
        if rest % 1000 != 0 {
            let _ = write!(out, ".{:03}", rest % 1000);
        }
        out
    };
    if length {
        return Value::Length(clock(millis / 3_600_000));
    }
    // Day 1 as well: Numbers keeps a time of day as one on 1900-01-01.
    if time && !date && day <= 1 {
        return Value::Time(clock(rest / 3_600_000));
    }
    // A time's format over a whole date: the cell holds both.
    let day = if is_1904 && !date { day + 1462 } else { day };
    let calendar = match day {
        60 => "1900-02-29".to_owned(),
        day => {
            // Days from 0000-03-01 (Howard Hinnant's `civil_from_days`).
            let z = day + if day < 60 { 1 } else { 0 } - 25_569 + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z.rem_euclid(146_097);
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let month = if mp < 10 { mp + 3 } else { mp - 9 };
            let year = yoe + era * 400 + i64::from(month <= 2);
            format!("{year:04}-{month:02}-{:02}", doy - (153 * mp + 2) / 5 + 1)
        }
    };
    if !time && rest == 0 {
        Value::Date(calendar)
    } else {
        Value::Stamp(format!("{calendar} {}", clock(rest / 3_600_000)))
    }
}

pub struct Book {
    book: Xlsx<Cursor<Vec<u8>>>,
}

impl Book {
    pub fn open(bytes: Vec<u8>) -> Result<Self, String> {
        Xlsx::new(Cursor::new(bytes))
            .map(|book| Self { book })
            .map_err(|error| match error {
                XlsxError::Password => "password".to_owned(),
                error => error.to_string(),
            })
    }

    /// Each sheet's name, with `(hidden)`, `(very hidden)`, or `(a chart)`.
    pub fn sheets(&self) -> Vec<(String, bool)> {
        let sheets = self.book.sheets_metadata().iter();
        sheets
            .map(|sheet| {
                let cells = sheet.typ == SheetType::WorkSheet;
                let said = match (cells, sheet.visible) {
                    (false, _) => " (a chart)",
                    (_, SheetVisible::Hidden) => " (hidden)",
                    (_, SheetVisible::VeryHidden) => " (very hidden)",
                    _ => "",
                };
                (format!("{}{said}", sheet.name), cells)
            })
            .collect()
    }

    pub fn name(&self, at: usize) -> Option<String> {
        self.book
            .sheets_metadata()
            .get(at)
            .map(|sheet| sheet.name.clone())
    }

    pub fn merged(&mut self, sheet: &str) -> Vec<((u32, u32), (u32, u32))> {
        let merged = self
            .book
            .merge_cells_by_sheet_name(sheet)
            .unwrap_or_default();
        merged
            .iter()
            .map(|range| (range.start, range.end))
            .collect()
    }

    /// Every cell of `sheet` in the file's order, `each` told its row, its
    /// column, and its value. `missing` are the formulas with no saved result
    /// (`no_results`), a pass of its own: `calamine` gives a cell's style or
    /// its formula, not both. Without them such a cell reads as empty.
    pub fn cells(
        &mut self,
        sheet: &str,
        missing: Vec<(u32, u32)>,
        mut each: impl FnMut(u32, u32, Value),
    ) -> Result<(), String> {
        let is_1904 = self.book.has_1904_epoch();
        let mut reader = self
            .book
            .worksheet_cells_reader(sheet)
            .map_err(|error| error.to_string())?;
        let formats: Vec<Shown> = reader
            .styles()
            .iter()
            .map(|style| {
                style
                    .number_format
                    .as_ref()
                    .map_or(Shown::AsNumber, |format| shown(&format.format_code))
            })
            .collect();
        let mut missing = missing.into_iter().peekable();
        while let Some((cell, style)) = reader
            .next_cell_with_style_id()
            .map_err(|error| error.to_string())?
        {
            let (row, column) = cell.get_position();
            let format = formats.get(style).unwrap_or(&Shown::AsNumber);
            let number = |n: f64| match format {
                Shown::AsNumber => Value::Number(n),
                Shown::Zeros(zeros) => padded(n, zeros).map_or(Value::Number(n), Value::Zeros),
                Shown::When { date, time, length } => when(n, *date, *time, *length, is_1904),
            };
            let value = match cell.get_value() {
                DataRef::Empty if missing.next_if_eq(&(row, column)).is_some() => Value::NoResult,
                DataRef::Empty => Value::Empty,
                DataRef::Int(n) => number(*n as f64),
                DataRef::Float(n) => number(*n),
                DataRef::DateTime(at) => number(at.as_f64()),
                DataRef::String(text) => Value::Text(text.clone()),
                DataRef::SharedString(text) => Value::Text((*text).to_owned()),
                DataRef::Bool(b) => Value::Bool(*b),
                DataRef::Error(error) => Value::Error(error.to_string()),
                DataRef::DateTimeIso(text) => match text.split_once('T') {
                    None if text.contains(':') => {
                        Value::Time(text.trim_end_matches('Z').to_owned())
                    }
                    None => Value::Date(text.clone()),
                    Some((day, "00:00:00"))
                        if matches!(format, Shown::When { time: false, .. }) =>
                    {
                        Value::Date(day.to_owned())
                    }
                    Some((day, clock)) => {
                        Value::Stamp(format!("{day} {}", clock.trim_end_matches('Z')))
                    }
                },
                DataRef::DurationIso(text) => Value::Length(text.clone()),
            };
            each(row, column, value);
        }
        Ok(())
    }

    /// The cells that hold a formula and no saved result, in the file's order.
    pub fn no_results(&mut self, sheet: &str) -> Result<Vec<(u32, u32)>, String> {
        let mut reader = self
            .book
            .worksheet_cells_reader(sheet)
            .map_err(|error| error.to_string())?;
        let mut found = Vec::new();
        while let Some(cell) = reader
            .next_cell_with_formula_metadata()
            .map_err(|error| error.to_string())?
        {
            if cell.formula.is_some() && matches!(cell.value, DataRef::Empty) {
                found.push(cell.pos);
            }
        }
        Ok(found)
    }

    /// `sheet` as CSV under `header` (none kept above it), in pieces of about
    /// `piece` bytes cut between rows, every field that holds a value quoted
    /// where it must be. `out` takes each with the kinds its columns held, a
    /// table's types; answers how many cells had nothing in them, which are
    /// what `no_results` could tell more of.
    pub fn csv(
        &mut self,
        sheet: &str,
        header: u32,
        width: u32,
        piece: usize,
        mut out: impl FnMut(&str, &[String]),
    ) -> Result<u32, String> {
        let mut kinds = vec![String::new(); width as usize];
        let mut text = String::with_capacity(piece + 4096);
        let mut field = String::new();
        let mut bare = 0;
        let (mut at, mut column) = (header, 0);
        let end_row = |text: &mut String, column: u32| {
            for _ in column.max(1)..width {
                text.push(',');
            }
            text.push('\n');
        };
        self.cells(sheet, Vec::new(), |row, x, value| {
            if row < header || x >= width {
                return;
            }
            if value == Value::Empty {
                bare += 1;
                return;
            }
            while at < row {
                end_row(&mut text, column);
                (at, column) = (at + 1, 0);
                if text.len() >= piece {
                    out(&text, &kinds);
                    text.clear();
                    kinds.iter_mut().for_each(String::clear);
                }
            }
            while column <= x {
                if column > 0 {
                    text.push(',');
                }
                column += 1;
            }
            if row > header && !kinds[x as usize].contains(value.letter()) {
                kinds[x as usize].push(value.letter());
            }
            field.clear();
            value.write(&mut field);
            if matches!(value, Value::Text(_)) || field.contains([',', '"', '\n', '\r']) {
                text.push('"');
                text.push_str(&field.replace('"', "\"\""));
                text.push('"');
            } else {
                text.push_str(&field);
            }
        })?;
        end_row(&mut text, column);
        out(&text, &kinds);
        Ok(bare)
    }
}

/// The whole answer the bench judges: the sheets, one sheet's cells, its merged ranges.
pub fn answer(bytes: Vec<u8>, sheet: Option<&str>) -> Result<String, String> {
    let mut book = Book::open(bytes)?;
    let sheets = book.sheets();
    let first = sheets
        .iter()
        .position(|(_, cells)| *cells)
        .ok_or("no sheet with cells")?;
    let name = match sheet {
        Some(name) => name.to_owned(),
        None => book.name(first).ok_or("no sheet")?,
    };
    let mut rows: Vec<Vec<String>> = Vec::new();
    let missing = book.no_results(&name)?;
    book.cells(&name, missing, |row, column, value| {
        if value == Value::Empty {
            return;
        }
        let (row, column) = (row as usize, column as usize);
        if rows.len() <= row {
            rows.resize(row + 1, Vec::new());
        }
        if rows[row].len() <= column {
            rows[row].resize(column + 1, String::new());
        }
        let mut cell = String::from(value.letter());
        if value != Value::NoResult {
            cell.push(':');
            value.write(&mut cell);
        }
        rows[row][column] = cell;
    })?;
    let list = |items: Vec<String>| format!("[{}]", items.join(","));
    Ok(format!(
        "{{\"sheets\":{},\"rows\":{},\"merged\":{}}}",
        list(sheets.iter().map(|(name, _)| json(name)).collect()),
        list(
            rows.iter()
                .map(|row| list(row.iter().map(|cell| json(cell)).collect()))
                .collect()
        ),
        list(
            book.merged(&name)
                .iter()
                .map(|((r1, c1), (r2, c2))| format!("[{r1},{c1},{r2},{c2}]"))
                .collect()
        ),
    ))
}

#[cfg(target_family = "wasm")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub fn read(bytes: Vec<u8>, sheet: Option<String>) -> Result<String, JsError> {
        super::answer(bytes, sheet.as_deref()).map_err(|error| JsError::new(&error))
    }

    /// A workbook held open, its sheets listed, then one read.
    #[wasm_bindgen]
    pub struct SheetReader(super::Book);

    #[wasm_bindgen]
    impl SheetReader {
        #[wasm_bindgen(constructor)]
        pub fn new(bytes: Vec<u8>) -> Result<SheetReader, JsError> {
            super::Book::open(bytes)
                .map(Self)
                .map_err(|error| JsError::new(&error))
        }
        /// The sheet at `at` as CSV, `out` called with each piece's bytes
        /// and its columns' kinds; answers how many cells had nothing in them.
        pub fn csv(
            &mut self,
            at: usize,
            header: u32,
            width: u32,
            piece: usize,
            out: &js_sys::Function,
        ) -> Result<u32, JsError> {
            let name = self
                .0
                .name(at)
                .ok_or_else(|| JsError::new("no such sheet"))?;
            self.0
                .csv(&name, header, width, piece, |text, kinds| {
                    let _ = out.call2(
                        &JsValue::NULL,
                        &js_sys::Uint8Array::from(text.as_bytes()),
                        &JsValue::from_str(&kinds.join(",")),
                    );
                })
                .map_err(|error| JsError::new(&error))
        }
        /// How many formulas of the sheet have no saved result.
        pub fn missing(&mut self, at: usize) -> Result<usize, JsError> {
            let name = self
                .0
                .name(at)
                .ok_or_else(|| JsError::new("no such sheet"))?;
            self.0
                .no_results(&name)
                .map(|found| found.len())
                .map_err(|error| JsError::new(&error))
        }
    }
}
