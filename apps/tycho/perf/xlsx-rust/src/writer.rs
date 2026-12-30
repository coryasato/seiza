//! A view's rows as an `.xlsx`, by `rust_xlsxwriter`: they come in as CSV in
//! pieces (DuckDB's own `COPY`, no header, every text quoted, so NULL and an
//! empty text differ), a kind said for each column, and the workbook's bytes
//! go out as they are made. What a cell can't hold is written as text, or
//! cut, and counted, so that it can be said. A bench's code: what it takes
//! beside the library is counted from this file.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use rust_xlsxwriter::{Format, Workbook, Worksheet, XlsxError};

/// A cell's text at its longest, in UTF-16 units: Excel's limit.
const LONGEST: usize = 32_767;
/// The digits Excel shows of a number; a whole one or a decimal past them is text.
const DIGITS: usize = 15;
/// The first day past a sheet's last, 9999-12-31.
const DAYS: f64 = 2_958_466.0;
/// The rows a sheet holds, its header with them, and its columns.
pub const ROWS: u32 = 1_048_576;
pub const COLUMNS: usize = 16_384;

/// What a column's values are, as DuckDB's type says (`xlsx-write.ts`, `kindOf`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Text,
    /// Whole numbers and decimals, whose every digit is the value's.
    Exact,
    /// A double or a float: the number the sheet stores.
    Double,
    Bool,
    Date,
    Stamp,
    Time,
}

impl Kind {
    pub fn read(letter: u8) -> Self {
        match letter {
            b'n' => Self::Exact,
            b'f' => Self::Double,
            b'b' => Self::Bool,
            b'd' => Self::Date,
            b's' => Self::Stamp,
            b'h' => Self::Time,
            _ => Self::Text,
        }
    }
}

/// What a column's cells couldn't hold as they were, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Said {
    /// Written as text: long digits, a date the sheet has no day for, NaN.
    pub as_text: u32,
    /// A text cut at [`LONGEST`].
    pub cut: u32,
    /// A time finer than the millisecond a sheet shows (its number holds the
    /// microsecond).
    pub finer: u32,
    /// An empty text, which reads as a cell with nothing in it.
    pub empty: u32,
    /// A zoned time, written in UTC with its zone gone.
    pub zone: u32,
}

/// Where the library writes: taken after each piece.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("one thread").extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Where the CSV's reading stands between two bytes.
#[derive(Clone, Copy, PartialEq)]
enum At {
    /// At a field's start.
    Start,
    Bare,
    Quoted,
    /// A quote inside a quoted field: its end, or half of a doubled one.
    Quote,
}

pub struct Writer {
    book: Workbook,
    sink: Sink,
    kinds: Vec<Kind>,
    pub said: Vec<Said>,
    formats: [Format; 3],
    at: At,
    field: Vec<u8>,
    /// The field was quoted: an empty one is an empty text and no NULL.
    text: bool,
    row: u32,
    column: usize,
}

impl Writer {
    /// `shared`: texts kept once each in the workbook's own table, as Excel
    /// writes them, where the default is each in its cell. `large`: the sheet's
    /// XML may pass 4 GiB.
    pub fn new(
        sheet: &str,
        names: &[&str],
        kinds: Vec<Kind>,
        shared: bool,
        large: bool,
    ) -> Result<Self, String> {
        if names.len() > COLUMNS {
            return Err(format!(
                "{} columns, and a sheet holds {COLUMNS}",
                names.len()
            ));
        }
        let sink = Sink::default();
        let mut book = Workbook::new();
        // Past 4 GiB of a sheet's XML a zip needs its large form, from the start.
        // Not otherwise: Google Sheets refused a workbook written with it.
        book.use_zip_large_file(large);
        let start = |book: &mut Workbook| -> Result<(), XlsxError> {
            book.save_to_writer_start(sink.clone())?;
            let page = if shared {
                book.add_worksheet_with_low_memory_streaming()?
            } else {
                book.add_worksheet_with_streaming()?
            };
            page.set_name(sheet)?;
            // A date or a time in a column too narrow for it shows as `####`.
            for (column, kind) in kinds.iter().enumerate() {
                let width = match kind {
                    Kind::Date => 11,
                    Kind::Stamp => 23,
                    Kind::Time => 12,
                    _ => continue,
                };
                page.set_column_width(column as u16, width)?;
            }
            for (column, name) in names.iter().enumerate() {
                page.write_string(0, column as u16, cut(name).0)?;
            }
            Ok(())
        };
        start(&mut book).map_err(|error| error.to_string())?;
        let format = |code: &str| Format::new().set_num_format(code);
        Ok(Self {
            book,
            sink,
            said: vec![Said::default(); kinds.len()],
            kinds,
            formats: [
                format("yyyy-mm-dd"),
                format("yyyy-mm-dd hh:mm:ss.000"),
                format("hh:mm:ss.000"),
            ],
            at: At::Start,
            field: Vec::new(),
            text: false,
            row: 1,
            column: 0,
        })
    }

    /// The rows written so far.
    pub fn rows(&self) -> u32 {
        self.row - 1
    }

    /// Takes a piece of the CSV, cut anywhere; answers the workbook's bytes made since the last.
    pub fn push(&mut self, piece: &[u8]) -> Result<Vec<u8>, String> {
        for &byte in piece {
            self.at = match (self.at, byte) {
                (At::Quoted, b'"') => At::Quote,
                (At::Quoted, byte) => {
                    self.field.push(byte);
                    At::Quoted
                }
                (At::Quote, b'"') => {
                    self.field.push(b'"');
                    At::Quoted
                }
                (At::Start, b'"') => {
                    self.text = true;
                    At::Quoted
                }
                (_, b',') => {
                    self.cell()?;
                    self.column += 1;
                    At::Start
                }
                (_, b'\n') => {
                    self.cell()?;
                    self.column = 0;
                    self.row += 1;
                    At::Start
                }
                (_, byte) => {
                    self.field.push(byte);
                    At::Bare
                }
            };
        }
        Ok(std::mem::take(
            &mut *self.sink.0.lock().expect("one thread"),
        ))
    }

    /// The workbook's last bytes. Nothing it made is a workbook without them.
    pub fn finish(&mut self) -> Result<Vec<u8>, String> {
        self.book
            .save_to_writer_finish()
            .map_err(|error| error.to_string())?;
        Ok(std::mem::take(
            &mut *self.sink.0.lock().expect("one thread"),
        ))
    }

    fn cell(&mut self) -> Result<(), String> {
        let quoted = std::mem::take(&mut self.text);
        let bytes = std::mem::take(&mut self.field);
        let done = self
            .write(&bytes, quoted)
            .map_err(|error| error.to_string());
        self.field = bytes;
        self.field.clear();
        done
    }

    fn write(&mut self, bytes: &[u8], quoted: bool) -> Result<(), XlsxError> {
        if bytes.is_empty() && !quoted {
            return Ok(());
        }
        let kind = *self
            .kinds
            .get(self.column)
            .ok_or_else(|| XlsxError::ParameterError("a row longer than the header".to_owned()))?;
        let text = std::str::from_utf8(bytes)
            .map_err(|error| XlsxError::ParameterError(error.to_string()))?;
        let said = &mut self.said[self.column];
        let (row, column) = (self.row, self.column as u16);
        let page: &mut Worksheet = self.book.worksheet_from_index(0)?;
        let number = match kind {
            Kind::Text => None,
            Kind::Bool => {
                page.write_boolean(row, column, text == "true")?;
                return Ok(());
            }
            Kind::Double => text.parse().ok().filter(|n: &f64| n.is_finite()),
            Kind::Exact => (digits(text) <= DIGITS)
                .then(|| text.parse().ok())
                .flatten()
                .filter(|n: &f64| n.is_finite()),
            Kind::Date | Kind::Stamp | Kind::Time => {
                if let Some((serial, finer)) = serial(text, kind) {
                    said.finer += u32::from(finer);
                    said.zone += u32::from(kind == Kind::Stamp && text.ends_with("+00"));
                    let format = match kind {
                        Kind::Date => &self.formats[0],
                        Kind::Stamp => &self.formats[1],
                        _ => &self.formats[2],
                    };
                    page.write_number_with_format(row, column, serial, format)?;
                    return Ok(());
                }
                None
            }
        };
        if let Some(number) = number {
            page.write_number(row, column, number)?;
            return Ok(());
        }
        if text.is_empty() {
            said.empty += 1;
            return Ok(());
        }
        let (kept, was_cut) = cut(text);
        said.cut += u32::from(was_cut);
        said.as_text += u32::from(kind != Kind::Text);
        page.write_string(row, column, kept)?;
        Ok(())
    }
}

/// How many digits a whole number or a decimal says, zeros at its ends left out.
fn digits(text: &str) -> usize {
    let text = text.trim_start_matches('-');
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    };
    let text = text.trim_start_matches(['0', '.']);
    let count = text.bytes().filter(u8::is_ascii_digit).count();
    // A whole number's last zeros are exact in a double whatever their count.
    if text.contains('.') {
        count
    } else {
        text.trim_end_matches('0').len()
    }
}

/// `text` as a cell holds it, and whether it was cut, never inside a pair.
fn cut(text: &str) -> (&str, bool) {
    if text.len() <= LONGEST {
        return (text, false);
    }
    let mut units = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units > LONGEST {
            return (&text[..at], true);
        }
    }
    (text, false)
}

/// A date, a date-time, or a time as DuckDB spells it, as a sheet's serial
/// number, and whether the value was finer than a millisecond; nothing where
/// the sheet has no day for it. Before March 1900 the day differs between
/// programs (Excel counts a 29 February that never was), so those are text too.
fn serial(text: &str, kind: Kind) -> Option<(f64, bool)> {
    let clock = |text: &str| -> Option<(i64, bool)> {
        let (whole, part) = text.split_once('.').unwrap_or((text, ""));
        let mut parts = whole.split(':').map(|part| part.parse::<i64>().ok());
        let seconds = parts.next()?? * 3600 + parts.next()?? * 60 + parts.next()??;
        let nanos: i64 = format!("{part:0<9}").parse().ok()?;
        Some((seconds * 1_000_000 + nanos / 1000, nanos % 1_000_000 != 0))
    };
    if kind == Kind::Time {
        let (micros, finer) = clock(text)?;
        // DuckDB's 24:00:00, which a sheet would show as midnight.
        if micros >= 86_400_000_000 {
            return None;
        }
        return Some((micros as f64 / 86_400_000_000.0, finer));
    }
    // A zoned time is DuckDB-Wasm's in UTC; its zone gone is counted (`Said::zone`).
    let text = text.strip_suffix("+00").unwrap_or(text);
    let (day, rest) = text.split_once(' ').unwrap_or((text, ""));
    let mut parts = day.split('-');
    let (year, month, date) = (parts.next()?, parts.next()?, parts.next()?);
    if year.len() != 4 || parts.next().is_some() {
        return None;
    }
    let (year, month, date): (i64, i64, i64) =
        (year.parse().ok()?, month.parse().ok()?, date.parse().ok()?);
    // Days since 1970 (Howard Hinnant's `days_from_civil`).
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let days =
        era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + date - 1 - 719_468;
    let day = days + 25_569;
    if day < 61 {
        return None;
    }
    let (micros, finer) = if rest.is_empty() {
        (0, false)
    } else {
        clock(rest)?
    };
    let serial = (day * 86_400_000_000 + micros) as f64 / 86_400_000_000.0;
    // The last instants of 9999 round up to a day no sheet has.
    (serial < DAYS).then_some((serial, finer))
}

/// The counts as JSON, a column each, for whoever says them.
pub fn said_json(said: &[Said]) -> String {
    let each = said.iter().map(|s| {
        format!(
            "[{},{},{},{},{}]",
            s.as_text, s.cut, s.finer, s.empty, s.zone
        )
    });
    format!("[{}]", each.collect::<Vec<_>>().join(","))
}

#[cfg(target_family = "wasm")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub struct SheetWriter(super::Writer);

    #[wasm_bindgen]
    impl SheetWriter {
        #[wasm_bindgen(constructor)]
        pub fn new(
            sheet: &str,
            names: Vec<String>,
            kinds: &str,
            shared: bool,
        ) -> Result<SheetWriter, JsError> {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let kinds = kinds.bytes().map(super::Kind::read).collect();
            super::Writer::new(sheet, &names, kinds, shared, false)
                .map(Self)
                .map_err(|error| JsError::new(&error))
        }
        pub fn push(&mut self, piece: &[u8]) -> Result<Vec<u8>, JsError> {
            self.0.push(piece).map_err(|error| JsError::new(&error))
        }
        pub fn finish(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.finish().map_err(|error| JsError::new(&error))
        }
        pub fn said(&self) -> String {
            super::said_json(&self.0.said)
        }
        pub fn rows(&self) -> u32 {
            self.0.rows()
        }
    }
}
