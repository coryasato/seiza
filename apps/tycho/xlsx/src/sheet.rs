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

use calamine::XlsxCellReader;

use crate::book::{Book, Bytes};
use crate::cells::{Shown, Value, shown, value};
use crate::header::{self, Names, Row};

/// How much CSV a piece holds before it is handed over, at a row's end.
pub const PIECE: usize = 1 << 20;

/// The fewest rows the first piece looks at, where the sheet has them: those
/// the header's rule asks ([`header::find`]).
const AHEAD: usize = header::LOOKED as usize + header::UNDER;

/// What the sheet is before its rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    /// The sheet's row, from 1, that names the columns; none has none.
    pub header: Option<u32>,
    /// The columns, in the sheet's order.
    pub names: Vec<String>,
}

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
        self.names.give(column, header)
    }

    fn write(&mut self, row: &Row) {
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
    /// Reads the sheet `name` in pieces of about `piece` bytes, `out` handed
    /// what it is, then each. An error is why it ends there ([`DAMAGED`]), the
    /// rows before it handed over.
    pub fn read(
        &mut self,
        name: &str,
        piece: usize,
        mut out: impl FnMut(Said<'_>),
    ) -> Result<(), &'static str> {
        let share = self.share();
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
        while ended.is_none() && (held < piece || first.len() < AHEAD) {
            match rows.row() {
                Ok(Some((number, row))) => {
                    held += weight(&row);
                    first.push((number, row));
                }
                Ok(None) => ended = Some(Ok(())),
                Err(why) => ended = Some(Err(why)),
            }
        }
        let header = header::find(&first);
        let (number, names) = match header {
            // The rows above it are a title's, and aren't the table's.
            Some(at) => {
                let (number, row) = first.drain(..=at).next_back().unwrap_or_default();
                (Some(number + 1), row)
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
        };
        let names = columns
            .iter()
            .map(|column| {
                let named = names.iter().find(|(at, _)| at == column);
                writer.add(*column, named.map(|(_, value)| value))
            })
            .collect();
        out(Said::Start(&Start {
            header: number,
            names,
        }));
        for (_, row) in &first {
            writer.write(row);
        }
        drop(first);
        writer.hand(share(), &mut out);

        let ended = match ended {
            Some(ended) => ended,
            None => loop {
                match rows.row() {
                    Ok(Some((_, row))) => {
                        writer.write(&row);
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
        ended
    }
}

#[cfg(test)]
mod tests;
