//! A sheet read in pieces of CSV, each with what its columns held, so its
//! rows are tables of DuckDB's as they come (`crate/src/xlsx.rs` reads them).
//!
//! - **The first piece is read whole before a line of it is written:** which
//!   row names the columns (`crate::header`), and which columns there are, one
//!   with a name or a value, take rows ahead. A column whose first value
//!   comes later is one more field at the end from then on.
//! - **A line is the row's errors, then a field a column,** ending at its
//!   last one with a value: the reader fills in the rest. A text is quoted, so
//!   an empty one is apart from no cell; an error's text is in the first
//!   field alone (`|3=#N/A`, by the column's place), since whether it's seen
//!   is its column's, which no single row knows.
//! - **A row with nothing in it is left out,** whether the sheet has it or
//!   not. A row out of its place ends the sheet there: no program writes
//!   one, and where its cells belong isn't known.
//! - **How it is read is the visitor's where they said** ([`How`]): the row
//!   that names the columns, or none, and a column as text, numbers, or
//!   dates. A column read as numbers or as dates has no other cell written:
//!   a stray is left out here, and counted as what it is.
//! - **What the whole sheet comes to is said at its end** ([`Totals`]), and
//!   only of a sheet read to its end: each column's cells by kind with the
//!   first few of each, the blank rows left out, and what a pass of the
//!   sheet's XML finds that no cell says ([`crate::scan`]).

use calamine::XlsxCellReader;

use crate::book::{Book, Bytes};
use crate::cells::{Shown, Value, shown, value};
use crate::header::{self, Names, Row};
use crate::scan;

/// How much CSV a piece holds before it is handed over, at a row's end.
pub const PIECE: usize = 1 << 20;

/// The fewest rows the first piece looks at, where the sheet has them: those
/// the header's rule asks ([`header::find`]).
const AHEAD: usize = header::LOOKED as usize + header::UNDER;

/// Which row names the columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Header {
    /// By the rule ([`header::find`]).
    #[default]
    Found,
    /// The sheet's row of this number, from 1.
    Row(u32),
    /// None: every row is data.
    None,
}

/// What a column's cells are read as, whatever each is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum As {
    Text,
    Numbers,
    Dates,
}

/// How a sheet is read where the visitor said.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct How {
    pub header: Header,
    /// Columns by their names, as [`Start::names`] gave them.
    pub columns: Vec<(String, As)>,
}

/// What the sheet is before its rows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Start {
    /// The sheet's row, from 1, that names the columns; none has none.
    pub header: Option<u32>,
    /// The columns, in the sheet's order.
    pub names: Vec<String>,
    /// How many rows above the header hold something, which aren't shown.
    pub above: u32,
    /// The first of them, as its first cells read.
    pub first_above: String,
    /// The sheet's first rows that hold something, each with its number
    /// from 1 and its first cells' text: what a row would name the columns.
    pub heads: Vec<(u32, String)>,
}

/// The first cells of a kind a column holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub kind: char,
    pub text: String,
    /// The sheet's own address of it: `F8`.
    pub cell: String,
}

/// What a column's cells came to, whatever they were read as.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColumnTotals {
    /// How many cells of each kind (`Value::letter`).
    pub kinds: Vec<(char, u32)>,
    /// The first [`SAMPLES`] of each kind.
    pub samples: Vec<Sample>,
    /// Merged blocks that start in it.
    pub merged: u32,
    /// Formulas saved with no result.
    pub uncomputed: u32,
}

/// What a sheet read to its end came to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Totals {
    /// The sheet's number, from 1, of its last row with a value.
    pub last: u32,
    /// Rows with nothing in them between rows that hold something, left
    /// out.
    pub blank: u32,
    /// By field, as the pieces' kinds are.
    pub columns: Vec<ColumnTotals>,
    /// Whether the sheet's XML was read for what follows.
    pub scanned: bool,
    /// Rows hidden in the workbook that hold a value, shown.
    pub hidden_rows: u32,
    /// The names of the columns hidden in the workbook, shown.
    pub hidden_columns: Vec<String>,
}

/// How many cells of each kind a column keeps as its samples.
pub const SAMPLES: usize = 3;
/// The most characters of a cell a sample, a head, or a line above keeps.
const KEPT: usize = 40;
/// How many of a row's cells its head has.
const HEAD: usize = 4;

/// Some of the sheet's rows, as CSV.
#[derive(Debug, PartialEq)]
pub struct Piece<'a> {
    pub csv: &'a str,
    pub rows: u32,
    /// The kinds each column held (`Value::letter`), one that held nothing
    /// empty: a column more than before is one found in this piece.
    pub kinds: &'a [String],
    /// The names of the columns found in this piece, last.
    pub found: &'a [String],
    /// Its longest line, in bytes.
    pub longest: usize,
    /// How much of the sheet is read, 0 to 1.
    pub share: f64,
}

/// What [`Book::read`] hands over.
#[derive(Debug, PartialEq)]
pub enum Said<'a> {
    Start(&'a Start),
    Piece(Piece<'a>),
    /// The sheet is read to its end: what it came to.
    End(&'a Totals),
}

/// The sheet's cells as rows, each with its number from 0; a row with
/// nothing in it is none.
struct Rows<'a> {
    cells: XlsxCellReader<'a, Bytes>,
    formats: Vec<Shown>,
    is_1904: bool,
    /// The next row's first cell, read already.
    next: Option<(u32, u32, Value)>,
    /// The last row handed over.
    last: Option<u32>,
    /// The sheet's last cell is read: `calamine` asked again reads on, past
    /// the cells, to an error.
    over: bool,
}

/// Why a sheet's read ends before its end, for the app's words.
pub const DAMAGED: &str = "damaged";
/// The row asked to name the columns holds nothing, or is past the last.
pub const NO_HEADER: &str = "no-header";

/// `value`'s text, cut.
fn kept(value: &Value) -> String {
    let mut text = String::new();
    value.write(&mut text);
    match text.char_indices().nth(KEPT) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

/// A row's first cells, as the editor says what a row holds.
fn head(row: &Row) -> String {
    let mut filled = row.iter().filter(|(_, value)| value.filled());
    let mut said: Vec<String> = filled
        .by_ref()
        .take(HEAD)
        .map(|(_, value)| kept(value))
        .collect();
    if filled.next().is_some()
        && let Some(last) = said.last_mut()
    {
        last.push('…');
    }
    said.join(", ")
}

impl Rows<'_> {
    /// The next cell with a value.
    fn cell(&mut self) -> Result<Option<(u32, u32, Value)>, &'static str> {
        while !self.over {
            let Some((cell, style)) = self.cells.next_cell_with_style_id().map_err(|_| DAMAGED)?
            else {
                self.over = true;
                break;
            };
            let format = self.formats.get(style).unwrap_or(&Shown::Unsaid);
            let value = value(cell.get_value(), format, self.is_1904);
            if value != Value::Empty {
                let (row, column) = cell.get_position();
                return Ok(Some((row, column, value)));
            }
        }
        Ok(None)
    }

    fn row(&mut self) -> Result<Option<(u32, Row)>, &'static str> {
        let Some((number, column, value)) = (match self.next.take() {
            Some(cell) => Some(cell),
            None => self.cell()?,
        }) else {
            return Ok(None);
        };
        if self.last.is_some_and(|last| number <= last) {
            return Err(DAMAGED);
        }
        self.last = Some(number);
        let mut row = vec![(column, value)];
        while let Some((of, column, value)) = self.cell()? {
            if of != number {
                self.next = Some((of, column, value));
                break;
            }
            if row.last().is_some_and(|(last, _)| column <= *last) {
                return Err(DAMAGED);
            }
            row.push((column, value));
        }
        Ok(Some((number, row)))
    }
}

/// The CSV being written.
struct Writer {
    names: Names,
    /// Each sheet column's field, by its place in the sheet.
    fields: Vec<Option<usize>>,
    kinds: Vec<String>,
    csv: String,
    rows: u32,
    longest: usize,
    found: Vec<String>,
    /// A row's fields and errors, kept from one to the next for their room.
    line: Vec<Option<(usize, usize)>>,
    text: String,
    errors: String,
    /// What the visitor reads a column as, by its name, and by its field.
    asked: Vec<(String, As)>,
    read_as: Vec<Option<As>>,
    totals: Vec<ColumnTotals>,
}

/// What `value` is in a column read as `read`: itself, another value, or
/// nothing where it is a stray.
fn read_as(value: &Value, read: As) -> Option<std::borrow::Cow<'_, Value>> {
    use std::borrow::Cow::{Borrowed, Owned};
    match (read, value) {
        (_, Value::Error(_)) => Some(Borrowed(value)),
        (As::Text, Value::Text(_)) => Some(Borrowed(value)),
        (As::Text, value) => {
            let mut text = String::new();
            value.write(&mut text);
            Some(Owned(Value::Text(text)))
        }
        (As::Numbers, Value::Number(_)) => Some(Borrowed(value)),
        // Digits its format shows with zeros in front are a number's: the
        // number the cell holds, whatever the format puts among its digits.
        (As::Numbers, Value::Zeros(_, n)) => Some(Owned(Value::Number(*n))),
        (As::Dates, Value::Date(_) | Value::Stamp(_)) => Some(Borrowed(value)),
        (As::Numbers | As::Dates, _) => None,
    }
}

impl Writer {
    /// Gives column `column`, named by `header`, the next field.
    fn add(&mut self, column: u32, header: Option<&Value>) -> String {
        let at = column as usize;
        if self.fields.len() <= at {
            self.fields.resize(at + 1, None);
        }
        self.fields[at] = Some(self.kinds.len());
        self.kinds.push(String::new());
        self.totals.push(ColumnTotals::default());
        let name = self.names.give(column, header);
        let asked = self.asked.iter().find(|(asked, _)| *asked == name);
        self.read_as.push(asked.map(|(_, read)| *read));
        name
    }

    /// Counts `value`, the cell of row `number` (from 0) in column `column`,
    /// as what it is.
    fn count(&mut self, field: usize, number: u32, column: u32, value: &Value) {
        let letter = value.letter();
        let totals = &mut self.totals[field];
        let at = match totals.kinds.iter().position(|(kind, _)| *kind == letter) {
            Some(at) => at,
            None => {
                totals.kinds.push((letter, 0));
                totals.kinds.len() - 1
            }
        };
        totals.kinds[at].1 += 1;
        if totals.kinds[at].1 as usize <= SAMPLES {
            totals.samples.push(Sample {
                kind: letter,
                text: kept(value),
                cell: format!("{}{}", scan::letters(column), number + 1),
            });
        }
    }

    fn write(&mut self, number: u32, row: &Row) {
        use std::fmt::Write as _;

        self.text.clear();
        self.errors.clear();
        self.line.clear();
        for (column, value) in row {
            let field = match self.fields.get(*column as usize).copied().flatten() {
                Some(field) => field,
                None => {
                    let name = self.add(*column, None);
                    self.found.push(name);
                    self.kinds.len() - 1
                }
            };
            self.count(field, number, *column, value);
            let value = match self.read_as[field] {
                None => std::borrow::Cow::Borrowed(value),
                Some(read) => match read_as(value, read) {
                    Some(value) => value,
                    None => continue,
                },
            };
            let value = &*value;
            let letter = value.letter();
            if !self.kinds[field].contains(letter) {
                self.kinds[field].push(letter);
            }
            if let Value::Error(error) = value {
                let _ = write!(self.errors, "|{field}=");
                let kept = |c: &char| !c.is_control() && !matches!(c, '|' | '"');
                self.errors.extend(error.chars().filter(kept).take(64));
                continue;
            }
            let from = self.text.len();
            if let Value::Text(text) = value {
                self.text.push('"');
                for c in text.chars() {
                    if c == '"' {
                        self.text.push('"');
                    }
                    self.text.push(c);
                }
                self.text.push('"');
            } else {
                value.write(&mut self.text);
            }
            if self.line.len() <= field {
                self.line.resize(field + 1, None);
            }
            self.line[field] = Some((from, self.text.len()));
        }
        let start = self.csv.len();
        if !self.errors.is_empty() {
            let _ = write!(self.csv, "\"{}\"", self.errors);
        }
        for field in &self.line {
            self.csv.push(',');
            if let Some((from, to)) = field {
                self.csv.push_str(&self.text[*from..*to]);
            }
        }
        // A row of errors alone.
        if self.line.is_empty() {
            self.csv.push(',');
        }
        self.csv.push('\n');
        self.rows += 1;
        self.longest = self.longest.max(self.csv.len() - start);
    }

    /// Hands what's written over, and starts again.
    fn hand(&mut self, share: f64, out: &mut impl FnMut(Said<'_>)) {
        if self.rows == 0 {
            return;
        }
        out(Said::Piece(Piece {
            csv: &self.csv,
            rows: self.rows,
            kinds: &self.kinds,
            found: &self.found,
            longest: self.longest,
            share,
        }));
        self.csv.clear();
        self.rows = 0;
        self.longest = 0;
        self.found.clear();
        self.kinds.iter_mut().for_each(String::clear);
    }
}

/// About how much CSV `row` takes.
fn weight(row: &Row) -> usize {
    let of = |value: &Value| match value {
        Value::Text(text) => text.len() + 2,
        _ => 8,
    };
    row.iter().map(|(_, value)| of(value) + 1).sum()
}

impl Book {
    /// Reads the sheet `name` as its cells say ([`Book::read_as`]).
    pub fn read(
        &mut self,
        name: &str,
        piece: usize,
        out: impl FnMut(Said<'_>),
    ) -> Result<(), &'static str> {
        self.read_as(name, piece, &How::default(), out)
    }

    /// Reads the sheet `name` in pieces of about `piece` bytes, `out` handed
    /// what it is, then each, then what it came to. An error is why it ends
    /// there ([`DAMAGED`]), the rows before it handed over, or why it isn't
    /// read at all ([`NO_HEADER`]).
    pub fn read_as(
        &mut self,
        name: &str,
        piece: usize,
        how: &How,
        mut out: impl FnMut(Said<'_>),
    ) -> Result<(), &'static str> {
        let share = self.share();
        let bytes = self.bytes.clone();
        let is_1904 = self.book.has_1904_epoch();
        let cells = self
            .book
            .worksheet_cells_reader(name)
            .map_err(|_| DAMAGED)?;
        let formats = cells
            .styles()
            .iter()
            .map(|style| {
                let code = style
                    .number_format
                    .as_ref()
                    .map(|format| &format.format_code);
                // What `calamine` says of a format it has no code for, too.
                code.filter(|code| !code.eq_ignore_ascii_case("General"))
                    .map_or(Shown::Unsaid, |code| shown(code))
            })
            .collect();
        let mut rows = Rows {
            cells,
            formats,
            is_1904,
            next: None,
            last: None,
            over: false,
        };

        // The first piece, before a line of it is written.
        let mut first: Vec<(u32, Row)> = Vec::new();
        let mut held = 0;
        let mut ended = None;
        let mut start = Start::default();
        // A row asked to name the columns: those above it are read past, a
        // title's or not, and never held.
        let asked = match how.header {
            Header::Row(0) => return Err(NO_HEADER),
            Header::Row(row) => Some(row - 1),
            Header::Found | Header::None => None,
        };
        let above = |start: &mut Start, row: &Row| {
            if start.above == 0 {
                start.first_above = head(row);
            }
            start.above += 1;
        };
        while ended.is_none() && (held < piece || first.len() < AHEAD) {
            match rows.row() {
                Ok(Some((number, row))) => {
                    if start.heads.len() < AHEAD && row.iter().any(|(_, value)| value.filled()) {
                        start.heads.push((number + 1, head(&row)));
                    }
                    if asked.is_some_and(|asked| number < asked) {
                        above(&mut start, &row);
                        continue;
                    }
                    held += weight(&row);
                    first.push((number, row));
                }
                Ok(None) => ended = Some(Ok(())),
                Err(why) => ended = Some(Err(why)),
            }
        }
        let header = match how.header {
            Header::Found => header::find(&first),
            Header::None => None,
            Header::Row(_) => {
                let names = first.first().filter(|(number, row)| {
                    Some(*number) == asked && row.iter().any(|(_, value)| value.filled())
                });
                if names.is_none() {
                    return Err(ended.and_then(Result::err).unwrap_or(NO_HEADER));
                }
                Some(0)
            }
        };
        let (number, names) = match header {
            // The rows above it are a title's, and aren't the table's.
            Some(at) => {
                let mut passed = first.drain(..=at);
                let named = passed.next_back().unwrap_or_default();
                for (_, row) in passed {
                    above(&mut start, &row);
                }
                (Some(named.0 + 1), named.1)
            }
            None => (None, Row::new()),
        };
        let mut columns: Vec<u32> = names
            .iter()
            .filter(|(_, value)| value.filled())
            .chain(first.iter().flat_map(|(_, row)| row))
            .map(|(column, _)| *column)
            .collect();
        columns.sort_unstable();
        columns.dedup();
        let mut writer = Writer {
            names: Names::default(),
            fields: Vec::new(),
            kinds: Vec::new(),
            csv: String::with_capacity(piece + (piece >> 3)),
            rows: 0,
            longest: 0,
            found: Vec::new(),
            line: Vec::new(),
            text: String::new(),
            errors: String::new(),
            asked: how.columns.clone(),
            read_as: Vec::new(),
            totals: Vec::new(),
        };
        start.names = columns
            .iter()
            .map(|column| {
                let named = names.iter().find(|(at, _)| at == column);
                writer.add(*column, named.map(|(_, value)| value))
            })
            .collect();
        start.header = number;
        out(Said::Start(&start));
        // The last row written, from 0, and the rows left out since the
        // header's, or the first.
        let mut last = number.map(|header| header - 1);
        let mut blank = 0;
        let mut write = |writer: &mut Writer, number: u32, row: &Row| {
            if let Some(last) = last {
                blank += number - last - 1;
            }
            last = Some(number);
            writer.write(number, row);
        };
        for (number, row) in &first {
            write(&mut writer, *number, row);
        }
        drop(first);
        writer.hand(share(), &mut out);

        let ended = match ended {
            Some(ended) => ended,
            None => loop {
                match rows.row() {
                    Ok(Some((number, row))) => {
                        write(&mut writer, number, &row);
                        if writer.csv.len() >= piece {
                            writer.hand(share(), &mut out);
                        }
                    }
                    Ok(None) => break Ok(()),
                    Err(why) => break Err(why),
                }
            },
        };
        writer.hand(share(), &mut out);
        ended?;
        drop(rows);
        let mut totals = Totals {
            last: last.map_or(0, |last| last + 1),
            blank,
            columns: std::mem::take(&mut writer.totals),
            ..Totals::default()
        };
        if let Some(found) = scan::scan(bytes.as_ref(), name) {
            writer.scanned(&found, number.unwrap_or(0), &start.names, &mut totals);
        }
        out(Said::End(&totals));
        Ok(())
    }
}

impl Writer {
    /// What the sheet's XML says of its rows under row `header` (from 1; 0
    /// with none) and of its columns, `names` those the sheet started with,
    /// into `totals`.
    fn scanned(&self, found: &scan::Found, header: u32, names: &[String], totals: &mut Totals) {
        let field = |column: u32| self.fields.get(column as usize).copied().flatten();
        totals.scanned = true;
        totals.hidden_rows = found
            .hidden_rows
            .iter()
            .filter(|row| **row > header)
            .count() as u32;
        // A column found after the start has no name here: it is said by
        // the app, which has them all.
        totals.hidden_columns = (0..self.fields.len() as u32)
            .filter(|column| {
                found
                    .hidden_columns
                    .iter()
                    .any(|(first, last)| (first..=last).contains(&column))
            })
            .filter_map(field)
            .filter_map(|field| names.get(field).cloned())
            .collect();
        for (cells, merged) in [(&found.merged, true), (&found.uncomputed, false)] {
            for (row, column) in cells {
                let Some(column) = field(*column).filter(|_| *row > header) else {
                    continue;
                };
                let Some(totals) = totals.columns.get_mut(column) else {
                    continue;
                };
                if merged {
                    totals.merged += 1;
                } else {
                    totals.uncomputed += 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
