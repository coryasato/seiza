//! A view's rows as a new workbook of one sheet: DuckDB's batches in, as
//! Arrow, with no CSV between (`docs/DECISIONS.md`, "Scope", 2026-12-31, "A
//! saved workbook's rows reach the module in DuckDB's own batches"), and the
//! workbook's bytes out as they are made, so neither is ever held whole.
//!
//! **A cell holds its value or says so.** What it can't hold as it is goes in
//! as its text, that cell alone, or cut, and is counted by what it was
//! ([`Held`]), a column each. `data/xlsx-values.ts` has the values by hand.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use rust_xlsxwriter::{Format, Workbook, XlsxError};

use crate::arrow::{self, TimeUnit, Value};

/// A cell's text at its longest, in UTF-16 units.
pub const LONGEST: usize = 32_767;
/// The rows a sheet holds under its header, and its columns.
pub const ROWS: u32 = 1_048_575;
pub const COLUMNS: usize = 16_384;
/// A number of more digits than a program shows is its text: 15.
const DIGITS: u128 = 1_000_000_000_000_000;
/// The days between a sheet's first and 1970's.
const EPOCH: i64 = 25_569;
/// 1 March 1900: before it programs differ, since Excel counts a 29 February
/// that never was.
const FIRST: i64 = 61;
/// The day past a sheet's last, 9999-12-31.
const PAST: i64 = 2_958_466;
const DAY: i64 = 86_400_000_000;

/// The powers of ten a double holds exactly.
const TENS: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
    1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

/// What a column's values are, as its type says (`crate/src/export/xlsx.rs`,
/// `kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A whole number or a decimal, each digit the value's.
    Exact,
    Date,
    Stamp,
    Time,
    /// Any other: its values say what they are.
    Other,
}

impl Kind {
    pub fn read(letter: u8) -> Self {
        match letter {
            b'n' => Self::Exact,
            b'd' => Self::Date,
            b's' => Self::Stamp,
            b'h' => Self::Time,
            _ => Self::Other,
        }
    }
}

/// What a column's cells couldn't hold as it was, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Texts cut at [`LONGEST`].
    pub cut: u32,
    /// As text: numbers of more than 15 digits.
    pub digits: u32,
    /// As text: days before March 1900, and ones past 9999 or infinite.
    pub early: u32,
    pub late: u32,
    /// As text: NaN and the infinities.
    pub nan: u32,
    pub infinity: u32,
    pub negative: u32,
    /// As text: the time 24:00, which a cell shows as midnight.
    pub midnight: u32,
    /// Finer than the millisecond a program shows.
    pub finer: u32,
    /// Written in UTC, the zone gone.
    pub zone: u32,
    /// Empty texts, which a cell can't tell from nothing.
    pub empty: u32,
}

impl Held {
    /// In the order the app reads them (`crate/src/export/xlsx.rs`, `Cells`).
    pub fn list(self) -> [u32; 11] {
        [
            self.cut,
            self.digits,
            self.early,
            self.late,
            self.nan,
            self.infinity,
            self.negative,
            self.midnight,
            self.finer,
            self.zone,
            self.empty,
        ]
    }
}

/// Where the library writes: taken after each batch.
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

/// A batch's value as a cell takes it.
#[derive(Debug, PartialEq)]
enum Cell<'a> {
    Number(f64),
    Bool(bool),
    Serial(f64),
    Text(&'a str),
    /// The value's own text, for want of a cell of its kind.
    Worded,
}

pub struct Writer {
    book: Workbook,
    sink: Sink,
    kinds: Vec<Kind>,
    held: Vec<Held>,
    /// A date's, a date-time's, and a time's.
    formats: [Format; 3],
    row: u32,
}

impl Writer {
    /// `large`: the sheet's XML may pass 4 GiB, which a zip must say from its
    /// start; not otherwise, since Google Sheets refuses a workbook that does.
    pub fn new(names: &[String], kinds: Vec<Kind>, large: bool) -> Result<Self, String> {
        if names.len() > COLUMNS {
            return Err(format!(
                "a sheet holds {COLUMNS} columns, not {}",
                names.len()
            ));
        }
        let sink = Sink::default();
        let mut book = Workbook::new();
        book.use_zip_large_file(large);
        let start = |book: &mut Workbook| -> Result<(), XlsxError> {
            book.save_to_writer_start(sink.clone())?;
            let page = book.add_worksheet_with_streaming()?;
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
            held: vec![Held::default(); kinds.len()],
            kinds,
            formats: [
                format("yyyy-mm-dd"),
                format("yyyy-mm-dd hh:mm:ss.000"),
                format("hh:mm:ss.000"),
            ],
            row: 1,
        })
    }

    /// The rows written so far.
    pub fn rows(&self) -> u32 {
        self.row - 1
    }

    pub fn held(&self) -> &[Held] {
        &self.held
    }

    fn made(&mut self) -> Vec<u8> {
        std::mem::take(&mut *self.sink.0.lock().expect("one thread"))
    }

    /// Writes a record batch, `schema` the message its stream starts with;
    /// answers the workbook's bytes made since the last.
    pub fn batch(&mut self, schema: &[u8], batch: &[u8]) -> Result<Vec<u8>, String> {
        let read = arrow::decode([schema, batch].concat()).map_err(|error| error.to_string())?;
        for batch in &read.batches {
            if batch.columns.len() != self.kinds.len() {
                return Err("the rows' columns aren't the sheet's".to_owned());
            }
            for row in 0..batch.num_rows {
                if self.row > ROWS {
                    return Err(format!("a sheet holds {ROWS} rows under its header"));
                }
                for (at, column) in batch.columns.iter().enumerate() {
                    self.write(at, column.value(row))
                        .map_err(|error| error.to_string())?;
                }
                self.row += 1;
            }
        }
        Ok(self.made())
    }

    /// The workbook's last bytes: what came before is no workbook without them.
    pub fn finish(&mut self) -> Result<Vec<u8>, String> {
        self.book
            .save_to_writer_finish()
            .map_err(|error| error.to_string())?;
        Ok(self.made())
    }

    fn write(&mut self, at: usize, value: Value<'_>) -> Result<(), XlsxError> {
        if value == Value::Null {
            return Ok(());
        }
        let kind = self.kinds[at];
        let held = &mut self.held[at];
        let cell = cell(kind, value, held);
        let (row, column) = (self.row, at as u16);
        let page = self.book.worksheet_from_index(0)?;
        match cell {
            Cell::Number(number) => page.write_number(row, column, number)?,
            Cell::Bool(value) => page.write_boolean(row, column, value)?,
            Cell::Serial(serial) => {
                let format = match kind {
                    Kind::Date => &self.formats[0],
                    Kind::Stamp => &self.formats[1],
                    _ => &self.formats[2],
                };
                page.write_number_with_format(row, column, serial, format)?
            }
            Cell::Text("") => {
                held.empty += 1;
                return Ok(());
            }
            Cell::Text(text) => {
                let (text, short) = cut(text);
                held.cut += u32::from(short);
                page.write_string(row, column, text)?
            }
            Cell::Worded => page.write_string(row, column, worded(value))?,
        };
        Ok(())
    }
}

/// What `value`, of a column of `kind`, is in a cell, counted in `held`
/// where a cell can't hold it as it is.
fn cell<'a>(kind: Kind, value: Value<'a>, held: &mut Held) -> Cell<'a> {
    match value {
        Value::Bool(value) => Cell::Bool(value),
        Value::Int(number) => exact(number.unsigned_abs().into(), number as f64, held),
        Value::UInt(number) => exact(number.into(), number as f64, held),
        Value::Decimal { value, scale } => decimal(value, scale, held),
        Value::Float(number) => double(number, held),
        // Its shortest digits, as the table shows it: 0.1, not
        // 0.10000000149011612.
        Value::Float32(number) => double(
            number.to_string().parse().unwrap_or(f64::from(number)),
            held,
        ),
        Value::Date(day) => serial(day, 0, held),
        Value::Timestamp { value, unit, utc } => {
            let (day, within) = match unit {
                // Infinite: no day of a sheet's.
                _ if value.unsigned_abs() >= i64::MAX.unsigned_abs() => (i64::MAX, 0),
                unit => {
                    let whole = 86_400 * per_second(unit);
                    (value.div_euclid(whole), value.rem_euclid(whole))
                }
            };
            let (within, finer) = micros(within, unit);
            let cell = serial(day, within, held);
            if matches!(cell, Cell::Serial(_)) {
                held.finer += u32::from(finer);
                held.zone += u32::from(utc);
            }
            cell
        }
        Value::Time { value, unit } => {
            let (within, finer) = micros(value, unit);
            if within >= DAY {
                held.midnight += 1;
                return Cell::Worded;
            }
            held.finer += u32::from(finer);
            Cell::Serial(within as f64 / DAY as f64)
        }
        Value::Str(text) if kind == Kind::Exact => long(text, held),
        Value::Str(text) => Cell::Text(text),
        Value::Null | Value::Bytes(_) | Value::Interval { .. } | Value::Unsupported(_) => {
            Cell::Worded
        }
    }
}

/// Whether the digits of a whole number are a double's, its last zeros aside,
/// which are exact whatever their count.
fn short(mut digits: u128) -> bool {
    while digits >= DIGITS && digits.is_multiple_of(10) {
        digits /= 10;
    }
    digits < DIGITS
}

fn exact<'a>(digits: u128, number: f64, held: &mut Held) -> Cell<'a> {
    if short(digits) {
        return Cell::Number(number);
    }
    held.digits += 1;
    Cell::Worded
}

fn decimal<'a>(value: i128, scale: i8, held: &mut Held) -> Cell<'a> {
    if !short(value.unsigned_abs()) {
        held.digits += 1;
        return Cell::Worded;
    }
    // Two doubles that are exact, divided once: the one nearest the value.
    if value.unsigned_abs() < DIGITS
        && let Some(power) = usize::try_from(scale).ok().and_then(|at| TENS.get(at))
    {
        return Cell::Number(value as f64 / power);
    }
    format!("{value}e{}", -i32::from(scale))
        .parse()
        .map_or(Cell::Worded, Cell::Number)
}

fn double<'a>(number: f64, held: &mut Held) -> Cell<'a> {
    let count = if number.is_finite() {
        return Cell::Number(number);
    } else if number.is_nan() {
        &mut held.nan
    } else if number == f64::INFINITY {
        &mut held.infinity
    } else {
        &mut held.negative
    };
    *count += 1;
    Cell::Worded
}

/// A whole number of more bits than Arrow has, which comes as its digits.
fn long<'a>(text: &'a str, held: &mut Held) -> Cell<'a> {
    let digits = text.trim_start_matches('-').trim_end_matches('0');
    if digits.len() <= 15
        && let Some(number) = text.parse().ok().filter(|number: &f64| number.is_finite())
    {
        return Cell::Number(number);
    }
    held.digits += 1;
    Cell::Text(text)
}

fn per_second(unit: TimeUnit) -> i64 {
    match unit {
        TimeUnit::Second => 1,
        TimeUnit::Millisecond => 1_000,
        TimeUnit::Microsecond => 1_000_000,
        TimeUnit::Nanosecond => 1_000_000_000,
    }
}

/// A time within a day in microseconds, and whether it was finer than a
/// millisecond.
fn micros(within: i64, unit: TimeUnit) -> (i64, bool) {
    match unit {
        TimeUnit::Second => (within * 1_000_000, false),
        TimeUnit::Millisecond => (within * 1_000, false),
        TimeUnit::Microsecond => (within, within % 1_000 != 0),
        TimeUnit::Nanosecond => (within / 1_000, within % 1_000_000 != 0),
    }
}

/// `day` since 1970 and the microseconds into it as a sheet's serial number.
fn serial<'a>(day: i64, within: i64, held: &mut Held) -> Cell<'a> {
    let day = day.saturating_add(EPOCH);
    if day < FIRST {
        // An infinity below is no day at all, and said with the ones past.
        let count = if day < -i64::from(i32::MAX) + EPOCH + 1 {
            &mut held.late
        } else {
            &mut held.early
        };
        *count += 1;
        return Cell::Worded;
    }
    if day < PAST {
        let serial = (day * DAY + within) as f64 / DAY as f64;
        // The last instants of 9999 round up to a day no sheet has.
        if serial < PAST as f64 {
            return Cell::Serial(serial);
        }
    }
    held.late += 1;
    Cell::Worded
}

/// `value` as DuckDB's text, which a CSV of the view holds: the reader's own
/// but for a NaN's and a zoned time's.
fn worded(value: Value<'_>) -> String {
    match value {
        Value::Float(number) if number.is_nan() => "nan".to_owned(),
        Value::Float32(number) if number.is_nan() => "nan".to_owned(),
        Value::Timestamp { utc: true, .. } => {
            let text = value.to_string();
            match text.strip_suffix(" UTC") {
                Some(text) => format!("{text}+00"),
                None => text,
            }
        }
        value => value.to_string(),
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

/// The sheet's XML in a whole workbook's bytes, for how large one of more
/// rows would be: its zip's form goes by it ([`Writer::new`]).
pub fn sheet_bytes(workbook: &[u8]) -> Option<u64> {
    let mut zip = zip::ZipArchive::new(io::Cursor::new(workbook)).ok()?;
    let sheet = zip.by_name("xl/worksheets/sheet1.xml").ok()?;
    Some(sheet.size())
}

#[cfg(test)]
mod tests;
