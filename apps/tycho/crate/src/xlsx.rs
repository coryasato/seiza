//! A sheet of an `.xlsx` as tables of DuckDB's: the app's half of Tycho's
//! reader of workbooks. The other is a wasm module of its own
//! (`apps/tycho/xlsx/`), fetched only for a workbook and run in a worker of
//! its own (`web/src/xlsx/`), which says why a file isn't opened, lists its
//! sheets, and hands one over as CSV, a piece at a time, each with the kinds
//! its columns held. This half is a host and a reader of the chunked load
//! (`crate::chunked`): a sheet's rows show as its first piece lands, its
//! types follow what its cells are, and its load is stopped, limited, and
//! read again as a CSV's is. Why each choice: `docs/DECISIONS.md`, "Scope",
//! 2026-12-30, from "What Excel files' two ways are judged by…" on.
//!
//! - **Nothing is sniffed or guessed:** a cell says its own kind. A column's
//!   type is what all its cells so far share ([`Kinds::data_type`]), known
//!   before each chunk is made, so no chunk is ever sent twice.
//! - **A column that turns to text reads its earlier rows as their cells
//!   would be** ([`cell_text_sql`]): the module writes a value as DuckDB's
//!   own text of it, but for a whole number's `.0` and a midnight's time,
//!   which are taken off the earlier tables' text here.
//! - **An error is empty in a column of another kind, its text in one of
//!   text.** Which a column will be isn't known as its rows are read, so
//!   each table holds its rows' errors apart ([`crate::chunked::ERRORS_COLUMN`]).
//! - **The pieces out at once are bounded** ([`Source::took`]): the module
//!   waits for DuckDB, and a sheet's rows never pile up in the tab.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::rc::Rc;

use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::{ColumnInfo, quote_identifier, string_literal};

use crate::chunked::{
    ChunkEnd, Created, Cut, Ended, Ending, First, Host, Made, Making, OwnNames, Respell, Scan,
    Widening, checkpoint, schema_sql,
};
use serde::Serialize;

use crate::read::{ColumnRead, Corrections, Said};

#[cfg(target_family = "wasm")]
pub use web::Book;

/// Why a workbook isn't opened, known before its sheets are
/// (`apps/tycho/xlsx/src/book.rs`, `Refused`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Password,
    /// An `.xls`, by what it holds.
    Old,
    /// An `.xlsb` or an `.ods`.
    Other,
    NotOne,
    CutShort,
    TooLarge,
    NoCells,
    Damaged,
    /// What reads a workbook isn't here, and couldn't be fetched.
    Unfetched,
    /// Its worker ended under it.
    Gone,
    /// The row asked to name the columns holds nothing, or is past the
    /// sheet's last: said by [`no_header`], never as a workbook's refusal.
    NoHeader,
}

impl Refused {
    /// From the module's word for it, or the page's.
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "password" => Self::Password,
            "old" => Self::Old,
            "other" => Self::Other,
            "not-one" => Self::NotOne,
            "cut-short" => Self::CutShort,
            "too-large" => Self::TooLarge,
            "no-cells" => Self::NoCells,
            "damaged" => Self::Damaged,
            "unfetched" => Self::Unfetched,
            "gone" => Self::Gone,
            "no-header" => Self::NoHeader,
            _ => return None,
        })
    }

    /// The refusal of the file named `name` (Excel 3 to 5 on the design
    /// canvas).
    pub fn words(self, name: &str) -> String {
        match self {
            Self::Password => format!(
                "{name} is protected by a password. Save a copy without the password from your spreadsheet app, then drop that copy here."
            ),
            Self::Old | Self::Other => other_workbook(name),
            Self::NotOne => not_a_workbook(name),
            Self::CutShort => {
                format!("{name} ends early. It may not have been downloaded whole.")
            }
            Self::TooLarge => too_large(name),
            Self::NoCells => format!("{name} has no sheet with a cell to read."),
            Self::Damaged => format!("{name} is damaged, and can't be read as a workbook. {SAVE}"),
            Self::Unfetched => UNFETCHED.into(),
            Self::Gone => format!(
                "{name} couldn't be read: the browser ended what reads it, most likely for want of memory."
            ),
            Self::NoHeader => format!("{name} has no such row to name its columns."),
        }
    }
}

/// The refusal of a header row that names nothing: row `asked` of `sheet` in
/// the workbook `name` is empty, or past its last.
pub fn no_header(name: &str, sheet: &str, asked: Option<u32>) -> String {
    let row = crate::dataset::format_count(asked.unwrap_or_default().into());
    format!(
        "{name}: row {row} of the sheet {} holds nothing, so it can't name the columns.",
        crate::command::said(sheet)
    )
}

/// The refusal of any workbook before what reads one was ever fetched, with
/// no network (Excel 5).
pub const UNFETCHED: &str = "Tycho couldn't fetch what reads XLSX files. It is fetched the first time you open a workbook, and nothing answered. Check your connection, then drop the file again.";

/// Whether `message`, a sheet's failed first read, is the refusal of the
/// workbook `name`, whole: said as one, never after "Couldn't open".
pub fn is_refusal(name: &str, message: &str) -> bool {
    message.starts_with(name) || message == UNFETCHED
}

/// What a sheet's read says where it ends at once: the module's word, or
/// the page's.
#[cfg(test)]
pub(crate) fn heard_of<P>(
    said: tycho_xlsx::Said<'_>,
    part: impl FnOnce(&tycho_xlsx::Piece<'_>) -> P,
) -> Heard<P> {
    match said {
        tycho_xlsx::Said::Start(start) => Heard::Start(Start {
            header: start.header,
            names: start.names.clone(),
            above: start.above,
            first_above: start.first_above.clone(),
            heads: start.heads.clone(),
        }),
        tycho_xlsx::Said::Piece(piece) => Heard::Piece(Piece {
            part: part(&piece),
            bytes: piece.csv.len() as u64,
            kinds: piece.kinds.iter().map(|kinds| Kinds::of(kinds)).collect(),
            found: piece.found.to_vec(),
            longest: piece.longest as u64,
            share: piece.share,
        }),
        tycho_xlsx::Said::End(totals) => Heard::Totals(Box::new(Totals {
            last: totals.last,
            blank: totals.blank,
            columns: totals
                .columns
                .iter()
                .map(|column| ColumnTotals {
                    kinds: column.kinds.clone(),
                    samples: column
                        .samples
                        .iter()
                        .map(|sample| Sample {
                            kind: sample.kind,
                            text: sample.text.clone(),
                            cell: sample.cell.clone(),
                        })
                        .collect(),
                    merged: column.merged,
                    uncomputed: column.uncomputed,
                })
                .collect(),
            scanned: totals.scanned,
            hidden_rows: totals.hidden_rows,
            hidden_columns: totals.hidden_columns.clone(),
        })),
    }
}

/// How the module is asked to read a sheet as `read` says
/// (`apps/tycho/xlsx/src/lib.rs`, `Workbook.read`): the header's row, 0 for
/// none, less for the one found; and each column read otherwise with its word.
pub fn asked(read: &Corrections) -> (i32, Vec<(&str, &'static str)>) {
    let header = read.header.map_or(-1, |row| row as i32);
    let columns = [
        (&read.as_text, "text"),
        (&read.as_numbers, "numbers"),
        (&read.as_dates, "dates"),
    ];
    let columns = columns
        .into_iter()
        .flat_map(|(names, word)| names.iter().map(move |name| (&**name, word)))
        .collect();
    (header, columns)
}

/// The line over the file shown while the workbook `name` is looked into,
/// `open` the file that stays.
pub fn listing(name: &str, open: &str) -> String {
    format!("Opening {name}: {open} stays open until its sheets are read.")
}

/// The way on for a workbook Tycho doesn't read as it is.
const SAVE: &str = "Save it as .xlsx from your spreadsheet app, then drop that file here.";

/// The refusal of another kind of workbook, by its name or by what it holds.
pub fn other_workbook(name: &str) -> String {
    format!("{name} is a kind of workbook Tycho doesn't read. {SAVE}")
}

/// The refusal of a file named as a workbook that is none.
pub fn not_a_workbook(name: &str) -> String {
    format!("{name} is named as a workbook and isn't one. {SAVE}")
}

/// The most a workbook's file and its shared strings come to
/// (`apps/tycho/xlsx/src/book.rs`, `MOST`): a file past it alone is refused
/// before anything reads it.
pub const MOST_BYTES: u64 = 1 << 30;

/// The refusal of a workbook past [`MOST_BYTES`].
pub fn too_large(name: &str) -> String {
    format!(
        "{name} is too large: Tycho reads a workbook whose file and text come to {} at most. Save the sheet as a UTF-8 CSV from your spreadsheet app, then drop that file here.",
        crate::remote::mb(MOST_BYTES)
    )
}

/// A sheet, as the workbook lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    pub hidden: bool,
    /// A chart, or another sheet with no cells to read.
    pub chart: bool,
    /// It has a cell with something in it.
    pub cells: bool,
}

/// A workbook's sheets, in its order, and the one it opens at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listed {
    pub sheets: Vec<Sheet>,
    pub first: usize,
}

/// The kinds of the cells a column holds, each a letter the module gives it
/// (`apps/tycho/xlsx/src/cells.rs`, `Value::letter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Kinds(u16);

/// The letters: a whole number, any other, digits shown with zeros, text, yes
/// or no, an error, a date, a date and time, a time of day, a length of time.
const LETTERS: &str = "inztbedshl";
/// The error's place among them, which types no column.
const ERROR: u16 = 1 << 5;

impl Kinds {
    /// One this build doesn't know is text, which holds anything.
    pub fn of(letters: &str) -> Self {
        let bit = |letter| 1 << LETTERS.find(letter).unwrap_or(3);
        Self(letters.chars().fold(0, |kinds, letter| kinds | bit(letter)))
    }

    #[must_use]
    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn errors(self) -> bool {
        self.0 & ERROR != 0
    }

    /// The type of a column whose cells are these; none for one with no
    /// value yet, errors or not. Two kinds no one type holds are text.
    pub fn data_type(self) -> Option<&'static str> {
        let of = |letters: &str| Self::of(letters).0;
        let within = |letters: &str| self.0 & !ERROR & !of(letters) == 0;
        Some(match () {
            () if self.0 & !ERROR == 0 => return None,
            () if within("i") => "BIGINT",
            () if within("in") => "DOUBLE",
            () if within("d") => "DATE",
            () if within("ds") => "TIMESTAMP",
            () if within("h") => "TIME",
            () if within("l") => "INTERVAL",
            () if within("b") => "BOOLEAN",
            () => "VARCHAR",
        })
    }
}

/// `column` (quoted), as an earlier table of field `field` holds it, as its
/// cells read in a column of text: DuckDB's text of the value without a whole
/// number's `.0` or a midnight's time, as the module writes one, and for a
/// cell that held an error, its text from the column `errors`.
pub fn cell_text_sql(column: &str, field: usize, errors: &str) -> String {
    format!(
        "coalesce(regexp_replace(CAST({column} AS VARCHAR), '\\.0$| 00:00:00$', ''), {})",
        error_sql(field, errors)
    )
}

/// What the log's entry says of `column` widened from `was` to `to` by a
/// chunk after `rows` rows: its words and its reply. A column is `VARCHAR`
/// and then another type only where it had no value yet.
pub fn widened_said(column: &str, was: &str, to: &str, rows: u64) -> (String, String) {
    let place = crate::dataset::format_count(rows);
    let named = || crate::command::said(column);
    match (was, to) {
        ("VARCHAR", _) => (
            format!("{} is read as {}", named(), crate::jsonl::values_said(to)),
            format!("The first rows hold no value of it. Its first value is after row {place}."),
        ),
        ("DATE", "TIMESTAMP") => (
            format!("{} is shown as dates and times", named()),
            format!("A date after row {place} has a time of day."),
        ),
        _ => crate::jsonl::widened_said(column, was, to, rows),
    }
}

/// The error field `field` holds in a row, NULL where it holds none: the
/// module writes a row's as `|3=#N/A|7=#REF!`.
fn error_sql(field: usize, errors: &str) -> String {
    format!("nullif(regexp_extract({errors}, '\\|{field}=([^|]*)', 1), '')")
}

/// The longest line DuckDB reads unless told of a longer one: 2.0.1's own
/// `max_line_size`.
const LINE_MOST: u64 = 2_000_000;

/// A piece of a sheet the module handed over.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece<P> {
    pub part: P,
    pub bytes: u64,
    /// What each column held, those found in it last.
    pub kinds: Vec<Kinds>,
    /// The names of the columns found in it.
    pub found: Vec<String>,
    /// Its longest line, in bytes.
    pub longest: u64,
    /// How much of the sheet is read, 0 to 1.
    pub share: f64,
}

/// What a sheet is before its rows (`apps/tycho/xlsx/src/sheet.rs`, `Start`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Start {
    /// The row that names its columns, from 1.
    pub header: Option<u32>,
    pub names: Vec<String>,
    /// How many rows above it hold something, which aren't shown, and the
    /// first of them as its first cells read.
    pub above: u32,
    pub first_above: String,
    /// The sheet's first rows that hold something, each with its number
    /// and its first cells' text.
    pub heads: Vec<(u32, String)>,
}

/// One of the first cells of a kind a column holds, with the sheet's own
/// address of it (`F8`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub kind: char,
    pub text: String,
    pub cell: String,
}

/// What a column's cells came to, whatever they were read as.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColumnTotals {
    /// How many cells of each kind (a letter of [`LETTERS`]).
    pub kinds: Vec<(char, u32)>,
    pub samples: Vec<Sample>,
    /// Merged blocks that start in it.
    pub merged: u32,
    /// Formulas saved with no result.
    pub uncomputed: u32,
}

/// What a sheet read to its end came to (`apps/tycho/xlsx/src/sheet.rs`,
/// `Totals`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Totals {
    /// The sheet's number of its last row with a value.
    pub last: u32,
    /// Rows with nothing in them inside the table, left out.
    pub blank: u32,
    /// By field, as [`Reading::columns`] are.
    pub columns: Vec<ColumnTotals>,
    /// Whether the sheet's XML was read for what follows.
    pub scanned: bool,
    pub hidden_rows: u32,
    pub hidden_columns: Vec<String>,
}

/// What the module says as a sheet is read.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard<P> {
    Start(Start),
    Piece(Piece<P>),
    /// What the sheet came to, said only of one read to its end, before
    /// [`Heard::Done`].
    Totals(Box<Totals>),
    /// Every row of it is handed over.
    Done,
    /// It ends here, the rows before it handed over: damaged, or its worker
    /// gone.
    Failed(Refused),
}

/// Where a sheet's pieces come from: the module's worker, or a test's.
pub trait Source {
    type Part;

    /// The next thing said; none once the load is stopped.
    fn next(&self) -> impl Future<Output = Option<Heard<Self::Part>>>;
    /// `bytes` of what was handed over are DuckDB's now, so as many more may
    /// come.
    fn took(&self, bytes: u64);
}

/// A host whose engine takes a file made of a source's parts.
pub trait Parts: Host {
    type Part;

    fn register_parts(
        &self,
        name: &str,
        parts: &[Self::Part],
    ) -> impl Future<Output = Result<(), EngineError>>;
    /// Drops `name`, and the bytes under it: sent as it's called.
    fn drop_parts(&self, name: &str) -> impl Future<Output = ()>;
}

/// A sheet's rows as the chunked load reads any file: a [`Host`] whose bytes
/// are the CSV the module writes, cut only where one of its pieces ends.
pub struct Rows<H: Parts, S>(Rc<Shared<H, S>>);

struct Shared<H: Parts, S> {
    inner: H,
    source: S,
    state: RefCell<State<H::Part>>,
    cuts: Cuts,
}

impl<H: Parts, S> Clone for Rows<H, S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// A load given up mid-chunk (its task dropped) drops no name itself.
impl<H: Parts, S> Drop for Shared<H, S> {
    fn drop(&mut self) {
        for name in std::mem::take(&mut self.state.get_mut().names) {
            drop(self.inner.drop_parts(&name));
        }
    }
}

struct State<P> {
    /// The pieces in hand, each with where its bytes start.
    held: VecDeque<(u64, Piece<P>)>,
    /// How much was handed over.
    length: u64,
    /// The share of the sheet read as each piece still wanted ended.
    shares: VecDeque<(u64, f64)>,
    ending: Option<Ending>,
    /// Every name registered and not yet dropped.
    names: Vec<String>,
}

/// Where the pieces end, and what is in each chunk registered of them: what
/// the reader and its scan read of the host.
#[derive(Clone, Default)]
struct Cuts(Rc<RefCell<Known>>);

#[derive(Default)]
struct Known {
    ends: VecDeque<u64>,
    chunks: HashMap<String, Chunk>,
    /// What the sheet came to, once it's read to its end.
    totals: Option<Totals>,
}

/// What a chunk's pieces held.
#[derive(Debug, Clone, Default, PartialEq)]
struct Chunk {
    kinds: Vec<Kinds>,
    found: Vec<String>,
    longest: u64,
}

impl<H: Parts, S: Source<Part = H::Part>> Rows<H, S>
where
    H::Part: Clone,
{
    pub fn new(inner: H, source: S) -> Self {
        Self(Rc::new(Shared {
            inner,
            source,
            state: RefCell::new(State {
                held: VecDeque::new(),
                length: 0,
                shares: VecDeque::new(),
                ending: None,
                names: Vec::new(),
            }),
            cuts: Cuts::default(),
        }))
    }
}

impl<H: Parts, S> Rows<H, S> {
    /// The host of the workbook itself.
    pub fn inner(&self) -> &H {
        &self.0.inner
    }

    fn check(&self) -> Result<(), EngineError> {
        if self.0.inner.stopped() {
            Err(EngineError::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl<H: Parts, S: Source<Part = H::Part>> Host for Rows<H, S>
where
    H::Part: Clone,
{
    fn size(&self) -> f64 {
        self.0.inner.size()
    }

    /// Its share of the sheet, of the workbook's size: what a visitor sees of
    /// the file.
    fn spent(&self, at: f64) -> f64 {
        let state = self.0.state.borrow();
        let share = match state.ending {
            Some(Ending {
                at: end,
                how: Ended::Whole,
            }) if at >= end => 1.0,
            _ => state
                .shares
                .iter()
                .find(|(end, _)| *end as f64 >= at)
                .map_or(0.0, |(_, share)| *share),
        };
        (self.size() * share).floor()
    }

    fn ending(&self) -> Option<Ending> {
        self.0.state.borrow().ending
    }

    fn now(&self) -> f64 {
        self.0.inner.now()
    }

    fn stopped(&self) -> bool {
        self.0.inner.stopped()
    }

    async fn reach(&self, to: f64) -> Result<Option<Ending>, EngineError> {
        loop {
            self.check()?;
            {
                let state = self.0.state.borrow();
                if state.ending.is_some() || state.length as f64 > to {
                    return Ok(state.ending.filter(|ending| ending.at <= to));
                }
            }
            let heard = self.0.source.next().await;
            let mut state = self.0.state.borrow_mut();
            match heard {
                None => return Err(EngineError::Cancelled),
                // Read by the start, before any of this.
                Some(Heard::Start(_)) => {}
                Some(Heard::Totals(totals)) => {
                    self.0.cuts.0.borrow_mut().totals = Some(*totals);
                }
                Some(Heard::Piece(piece)) => {
                    let from = state.length;
                    state.length += piece.bytes;
                    let end = state.length;
                    state.shares.push_back((end, piece.share));
                    self.0.cuts.0.borrow_mut().ends.push_back(end);
                    state.held.push_back((from, piece));
                }
                Some(said @ (Heard::Done | Heard::Failed(_))) => {
                    state.ending = Some(Ending {
                        at: state.length as f64,
                        how: match said {
                            Heard::Failed(why) => Ended::Cut(Cut::Sheet(why)),
                            _ => Ended::Whole,
                        },
                    });
                }
            }
        }
    }

    /// Nothing reads a sheet's CSV but DuckDB.
    async fn read(&self, _start: f64, _end: f64) -> Result<Vec<u8>, EngineError> {
        Err(EngineError::Engine("a sheet is read by its pieces".into()))
    }

    async fn register(&self, name: &str, start: f64, end: f64) -> Result<(), EngineError> {
        let mut chunk = Chunk::default();
        let parts: Vec<H::Part> = {
            let mut state = self.0.state.borrow_mut();
            state.names.push(name.to_owned());
            let within = |from: u64| from as f64 >= start && (from as f64) < end;
            state
                .held
                .iter()
                .filter(|(from, _)| within(*from))
                .map(|(_, piece)| {
                    chunk.kinds.resize(piece.kinds.len(), Kinds::default());
                    for (all, own) in chunk.kinds.iter_mut().zip(&piece.kinds) {
                        *all = all.with(*own);
                    }
                    chunk.found.extend_from_slice(&piece.found);
                    chunk.longest = chunk.longest.max(piece.longest);
                    piece.part.clone()
                })
                .collect()
        };
        self.0
            .cuts
            .0
            .borrow_mut()
            .chunks
            .insert(name.to_owned(), chunk);
        let registered = self.0.inner.register_parts(name, &parts).await;
        if registered.is_err() {
            self.unregister(name).await;
        }
        registered
    }

    async fn unregister(&self, name: &str) {
        self.0
            .state
            .borrow_mut()
            .names
            .retain(|registered| registered != name);
        self.0.cuts.0.borrow_mut().chunks.remove(name);
        self.0.inner.drop_parts(name).await;
    }

    fn let_go(&self, at: f64) {
        let mut state = self.0.state.borrow_mut();
        let mut gone = 0;
        while let Some((from, piece)) = state.held.front()
            && ((from + piece.bytes) as f64) <= at
        {
            gone += piece.bytes;
            state.held.pop_front();
        }
        state.shares.retain(|(end, _)| *end as f64 >= at);
        let mut known = self.0.cuts.0.borrow_mut();
        known.ends.retain(|end| *end as f64 > at);
        self.0.source.took(gone);
    }

    fn query(&self, sql: &str) -> impl Future<Output = Result<QueryResult, EngineError>> {
        self.0.inner.query(sql)
    }
}

/// Why a sheet's read ended before its end, as the load says it after
/// "Stopped reading after row 1,204: " (`crate::chunked::Cut`).
pub fn stopped_words(why: Refused) -> &'static str {
    match why {
        Refused::Gone => {
            "the browser ended what reads the sheet, most likely for want of memory. The rows before it are shown."
        }
        _ => "the sheet is damaged from there. The rows before it are shown.",
    }
}

/// Where a sheet's chunks end: at the last piece's end by the size aimed
/// at, or the first one's past it.
#[derive(Clone)]
pub struct PieceScan(Cuts);

impl Scan for PieceScan {
    const RECORD: &'static str = "a row";

    async fn end<H: Host>(
        &self,
        host: &H,
        start: f64,
        target: f64,
    ) -> Result<ChunkEnd, EngineError> {
        if let Some(ending) = host.reach(target.max(start)).await? {
            return Ok(ChunkEnd::At {
                at: ending.at,
                last: true,
            });
        }
        let known = self.0.0.borrow();
        let ends = || known.ends.iter().map(|end| *end as f64);
        let at = ends()
            .rfind(|end| *end > start && *end <= target)
            .or_else(|| ends().find(|end| *end > start));
        // The host reached past the target, so a piece ends there.
        at.map(|at| ChunkEnd::At { at, last: false })
            .ok_or_else(|| EngineError::Engine("a piece of the sheet was lost".into()))
    }
}

/// A column of the sheet as its chunks have held it so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub kinds: Kinds,
}

impl Column {
    /// The type its tables hold it as now. One with no value yet is text, as
    /// a CSV's is.
    pub fn data_type(&self) -> &'static str {
        self.kinds.data_type().unwrap_or("VARCHAR")
    }

    fn info(&self) -> ColumnInfo {
        ColumnInfo::new(self.name.clone(), self.data_type())
    }
}

/// How a sheet was read, for the file's facts and a read again: which it is
/// among its workbook's, its header's row, and its columns.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reading {
    pub sheet: String,
    pub sheets: Vec<Sheet>,
    /// The sheet's row, from 1, that names its columns.
    pub header: Option<u32>,
    pub columns: Vec<Column>,
    /// How many of them its first rows had: the rest arrived after.
    pub first: usize,
    /// The workbook's name.
    pub file: String,
    /// What the visitor said of how it's read: the header's row, and
    /// columns as text, numbers, or dates.
    pub read: Corrections,
    /// The rows above the header that hold something, and the first of them.
    pub above: u32,
    pub first_above: String,
    /// The sheet's first rows, each with its number and its first cells.
    pub heads: Vec<(u32, String)>,
    /// What it came to; none until it's read to its end, and of one that
    /// wasn't.
    pub totals: Option<Totals>,
}

/// The press that opens a sheet's editor.
pub const READ_DIFFERENTLY: &str = "Read it differently…";

/// The facts' foot (Excel 10 on the design canvas).
const FACTS_FOOT: &str =
    "Each cell's kind is the workbook's own. Each column's type is in the column list.";

impl Reading {
    /// Every column, with its type now.
    pub fn infos(&self) -> Vec<ColumnInfo> {
        self.columns.iter().map(Column::info).collect()
    }

    /// The columns that arrived after the first rows, with their types now.
    pub fn late_columns(&self) -> Vec<ColumnInfo> {
        self.columns[self.first..]
            .iter()
            .map(Column::info)
            .collect()
    }

    /// What the load's end says of them: the notice's line, the log entry's
    /// words, and its reply. None where none arrived.
    pub fn late_said(&self) -> Option<(String, String, String)> {
        let late = &self.columns[self.first..];
        let names = |most: usize| {
            let names: Vec<&str> = late.iter().take(most).map(|late| &*late.name).collect();
            let more = late.len().saturating_sub(most);
            match more {
                0 => names.join(", "),
                more => format!(
                    "{}, and {} more",
                    names.join(", "),
                    crate::dataset::format_count(more as u64)
                ),
            }
        };
        let (columns, have, are) = match late.len() {
            0 => return None,
            1 => ("1 column".to_owned(), "has", "It is the last column"),
            count => (
                format!("{} columns", crate::dataset::format_count(count as u64)),
                "have",
                "They are the last columns",
            ),
        };
        let names = names(3);
        Some((
            format!(
                "{columns} with no name {have} a value after the first rows, and {}: {names}.",
                if late.len() == 1 {
                    "was added"
                } else {
                    "were added"
                }
            ),
            format!("{columns} added: {names}"),
            format!(
                "The header names no such column, and the first rows hold no value of it. {are}, empty in the rows before."
            ),
        ))
    }

    /// "Orders, 1 of 4": its place among the sheets with cells.
    pub fn sheet_said(&self) -> String {
        let mut read = self.sheets.iter().filter(|sheet| sheet.cells);
        let of = read.clone().count();
        let place = read.position(|sheet| sheet.name == self.sheet);
        match place {
            Some(at) if of > 1 => format!("{}, {} of {of}", self.sheet, at + 1),
            _ => format!("{}, the only one", self.sheet),
        }
    }

    /// What the log's entry says as the sheet opens, before its rows and
    /// columns: "Opened the sheet Orders, 1 of 4".
    pub fn opened_said(&self) -> String {
        let mut read = self.sheets.iter().filter(|sheet| sheet.cells);
        let of = read.clone().count();
        let place = read.position(|sheet| sheet.name == self.sheet);
        let sheet = crate::command::said(&self.sheet);
        match place {
            Some(at) if of > 1 => format!("Opened the sheet {sheet}, {} of {of}", at + 1),
            _ => format!("Opened the sheet {sheet}"),
        }
    }

    /// Each column with what it came to and what the visitor reads it as;
    /// none until the sheet is read to its end.
    fn told(&self) -> impl Iterator<Item = (&Column, &ColumnTotals, Option<ColumnRead>)> {
        let totals = self.totals.iter().flat_map(|totals| &totals.columns);
        self.columns
            .iter()
            .zip(totals)
            .map(|(column, totals)| (column, totals, self.read.column(&column.name)))
    }

    /// The rows above the header, in words: "3 rows above it aren't shown,
    /// the first "Regional sales report"."; none where there are none.
    fn above_said(&self) -> Option<String> {
        let first = crate::command::said(&self.first_above);
        match self.above {
            0 => None,
            1 => Some(format!("1 row above it isn't shown: {first}.")),
            above => Some(format!(
                "{} rows above it aren't shown, the first {first}.",
                count(above)
            )),
        }
    }

    /// The line on the header's row where rows above it are passed over
    /// (Excel 6), or where no row names the columns.
    fn header_said(&self) -> Option<String> {
        match (self.header, self.above_said()) {
            (Some(row), Some(above)) => Some(format!(
                "Columns are named from the sheet's row {}. {above}",
                count(row)
            )),
            (Some(_), None) => None,
            (None, _) if self.read.header == Some(0) => None,
            (None, _) => Some(
                "No row names the columns, so every row is shown as data, its columns column0 on."
                    .into(),
            ),
        }
    }

    /// The columns whose formulas were all saved with no result, each with
    /// how many: a column that looks empty and isn't meant to be.
    fn unsaved(&self) -> Vec<(&str, u32)> {
        self.told()
            .filter(|(_, totals, _)| totals.uncomputed > 0 && totals.filled() == 0)
            .map(|(column, totals, _)| (&*column.name, totals.uncomputed))
            .collect()
    }

    /// Everything the reading decided that isn't as the workbook shows it,
    /// a line each, as the opening's entry has them (Excel 6 and 8): what is
    /// known as it opens (the header's row, the file's name, a hidden sheet),
    /// and once the sheet is read to its end, what its whole comes to.
    pub fn said(&self) -> Vec<Said> {
        let line = |column: &str, text: String| Said {
            column: column.to_owned(),
            text,
            button: "",
            action: "",
        };
        let mut said = Vec::new();
        for (column, formulas) in self.unsaved() {
            said.push(line(column, unsaved_said(formulas)));
        }
        if let Some(header) = self.header_said() {
            said.push(Said {
                column: String::new(),
                text: header,
                button: READ_DIFFERENTLY,
                action: "header",
            });
        }
        for (column, totals, read) in self.told() {
            let name = &*column.name;
            let text = column.data_type() == "VARCHAR" && read.is_none();
            if let (true, Some((mostly, strays))) = (text, totals.mostly()) {
                let quoted = quoted(totals.others(mostly.kinds()), strays, true);
                let isnt = mostly.isnt(strays);
                let (button, action) = mostly.press();
                said.push(Said {
                    column: name.to_owned(),
                    text: format!(
                        "is text: {} of its {} cells {isnt} ({quoted}).",
                        count64(strays),
                        count64(totals.filled())
                    ),
                    button,
                    action,
                });
            }
            if let (true, Some(zeros)) = (text, totals.first("z").next()) {
                said.push(line(
                    name,
                    format!(
                        "is text: its numbers are shown with zeros in front ({}).",
                        crate::command::said_bare(&zeros.text)
                    ),
                ));
            }
            let errors = totals.count("e");
            if errors > 0 && column.data_type() != "VARCHAR" {
                let hold = if errors == 1 {
                    "cell holds"
                } else {
                    "cells hold"
                };
                said.push(line(
                    name,
                    format!(
                        ": {} {hold} an error ({}), read as empty.",
                        count64(errors),
                        totals.errors_said()
                    ),
                ));
            }
            match totals.merged {
                0 => {}
                1 => said.push(line(
                    name,
                    "has 1 merged block: only its first cell holds its value.".into(),
                )),
                merged => said.push(line(
                    name,
                    format!(
                        "has {} merged blocks: only the first cell of each holds its value.",
                        count(merged)
                    ),
                )),
            }
            if totals.uncomputed > 0 && totals.filled() > 0 {
                let were = if totals.uncomputed == 1 {
                    "formula was"
                } else {
                    "formulas were"
                };
                said.push(line(
                    name,
                    format!(
                        ": {} {were} saved with no result, read as empty.",
                        count(totals.uncomputed)
                    ),
                ));
            }
        }
        if let Some(totals) = &self.totals {
            let mut rows = Vec::new();
            match totals.blank {
                0 => {}
                1 => rows.push("1 blank row is left out.".to_owned()),
                blank => rows.push(format!("{} blank rows are left out.", count(blank))),
            }
            match totals.hidden_rows {
                0 => {}
                1 => rows.push("1 row hidden in the workbook is shown.".to_owned()),
                hidden => rows.push(format!(
                    "{} rows hidden in the workbook are shown.",
                    count(hidden)
                )),
            }
            if !rows.is_empty() {
                said.push(line("", rows.join(" ")));
            }
            match &totals.hidden_columns[..] {
                [] => {}
                [one] => said.push(line(one, "is hidden in the workbook, and shown.".into())),
                several => said.push(line(
                    "",
                    format!(
                        "{} columns hidden in the workbook are shown: {}.",
                        count(several.len() as u32),
                        names(several)
                    ),
                )),
            }
        }
        if !named_as_one(&self.file) {
            said.push(line(
                "",
                format!(
                    "{} holds a workbook, whatever its name says, and is read as XLSX.",
                    crate::command::said(&self.file)
                ),
            ));
        }
        let shown = self.sheets.iter().find(|sheet| sheet.name == self.sheet);
        let others = |sheet: &&Sheet| sheet.cells && !sheet.hidden;
        if shown.is_some_and(|sheet| sheet.hidden) && !self.sheets.iter().any(|s| others(&s)) {
            said.push(line(
                "",
                "This sheet is hidden in the workbook: no other has a cell to read.".into(),
            ));
        }
        said
    }

    /// The one thing the notice says of the reading, what looks like a
    /// mistake (`docs/DECISIONS.md`, "Scope", 2026-12-30, "How XLSX looks…"):
    /// a column whose formulas were saved with no result, else the rows
    /// passed over above the header, which has the editor's press.
    pub fn notice(&self) -> Option<Noticed> {
        if let Some((column, formulas)) = self.unsaved().first() {
            return Some(Noticed::Unsaved(format!(
                "{} {}",
                crate::command::said(column),
                unsaved_said(*formulas)
            )));
        }
        self.above_said()?;
        self.header_said().map(Noticed::Above)
    }

    /// What a column read as `read` leaves empty: how many cells, and the
    /// first of them quoted; none until the sheet is read to its end, or
    /// for a column it hasn't.
    pub fn emptied(&self, column: &str, read: ColumnRead) -> Option<(u64, String)> {
        let (_, totals, _) = self.told().find(|(told, ..)| told.name == column)?;
        Some(totals.emptied(read))
    }

    /// What an export says of the file's `columns` it holds, a line each
    /// that the reading emptied cells of (`docs/DECISIONS.md`, "Scope",
    /// 2026-12-30, "A column of mixed cells is text…"): "due: 1 cell of the
    /// file was read as empty ("TBD")". The file's count, never the view's:
    /// an emptied cell can't be told from an empty one once it's filtered.
    /// Of a sheet read in part nothing was counted, and that is said.
    pub fn emptied_lines<'a>(&self, columns: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut lines = Vec::new();
        for name in columns {
            let Some(at) = self.columns.iter().position(|column| column.name == *name) else {
                continue;
            };
            let column = &self.columns[at];
            let read = self.read.column(name);
            let emptying = read.filter(|read| *read != ColumnRead::Text);
            let shown = crate::command::said(name);
            let Some(totals) = self.totals.as_ref().and_then(|of| of.columns.get(at)) else {
                // A column of another kind than text shows its errors empty.
                if emptying.is_some() || column.data_type() != "VARCHAR" && column.kinds.errors() {
                    lines.push(format!(
                        "{shown}: some cells of the file were read as empty, not counted: the sheet was read in part"
                    ));
                }
                continue;
            };
            let strays = emptying.map_or(0, |read| totals.filled() - totals.count(read.kept()));
            let errors = match column.data_type() {
                "VARCHAR" => 0,
                _ => totals.count("e"),
            };
            let mut held = Vec::new();
            if let Some(read) = emptying.filter(|_| strays > 0) {
                held.push(quoted(totals.strays(read), strays, false));
            }
            if errors > 0 {
                held.push(totals.errors_said());
            }
            let held = held.join("; ");
            match strays + errors {
                0 => {}
                1 => lines.push(format!(
                    "{shown}: 1 cell of the file was read as empty ({held})"
                )),
                cells => lines.push(format!(
                    "{shown}: {} cells of the file were read as empty ({held})",
                    count64(cells)
                )),
            }
        }
        lines
    }

    /// What a read again says of each column read as numbers or as dates
    /// since `before`, a line each (Excel 15's entry): "due as dates: 1 cell
    /// isn't one ("TBD") and is empty".
    pub fn emptied_said(&self, before: &Corrections) -> Vec<String> {
        let asked = [
            (ColumnRead::Numbers, &self.read.as_numbers, "numbers"),
            (ColumnRead::Dates, &self.read.as_dates, "dates"),
        ];
        let mut said = Vec::new();
        for (read, names, word) in asked {
            for name in names
                .iter()
                .filter(|name| before.column(name) != Some(read))
            {
                let Some((strays, quoted)) = self.emptied(name, read) else {
                    continue;
                };
                let shown = crate::command::said(name);
                said.push(match strays {
                    0 => format!("{shown} as {word}: every cell is one."),
                    1 => format!("{shown} as {word}: 1 cell isn't one ({quoted}) and is empty."),
                    strays => format!(
                        "{shown} as {word}: {} cells aren't ({quoted}) and are empty.",
                        count64(strays)
                    ),
                });
            }
        }
        said
    }

    /// How many cells of each column are numbers, and how many dates, by the
    /// columns' places; none until the sheet is read to its end. Asked each
    /// render, of up to 16,384 columns, so never a column by its name.
    pub fn held(&self) -> Option<Vec<(u64, u64)>> {
        let totals = self.totals.as_ref()?;
        let count = |at: &ColumnTotals, read: ColumnRead| at.count(read.kept());
        (0..self.columns.len())
            .map(|at| {
                let at = totals.columns.get(at)?;
                Some((count(at, ColumnRead::Numbers), count(at, ColumnRead::Dates)))
            })
            .collect()
    }

    /// The facts the menu under the file's name shows (Excel 10), the read
    /// having stopped after `stopped` rows where it did: the sheet and the
    /// header's row always, then a row for each thing the sheet has.
    pub fn facts(&self, stopped: Option<u64>) -> crate::read::Facts {
        let fact = |label: &str, value: String| crate::read::Fact {
            label: label.into(),
            value,
        };
        let by_you = if self.read.header.is_some() {
            " · by you"
        } else {
            ""
        };
        let above = match self.above {
            0 => String::new(),
            1 => " · 1 row above it not shown".to_owned(),
            above => format!(" · {} rows above it not shown", count(above)),
        };
        let header = match self.header {
            None => format!("None{by_you}"),
            Some(row) => format!("{}{above}{by_you}", count(row)),
        };
        let mut rows = vec![fact("Sheet", self.sheet_said()), fact("Header row", header)];
        for (label, read, names) in [
            ("Read as text by you", ColumnRead::Text, &self.read.as_text),
            (
                "Read as numbers by you",
                ColumnRead::Numbers,
                &self.read.as_numbers,
            ),
            (
                "Read as dates by you",
                ColumnRead::Dates,
                &self.read.as_dates,
            ),
        ] {
            let each: Vec<String> = names
                .iter()
                .map(|name| match self.emptied(name, read) {
                    Some((1, quoted)) => format!("{name} · 1 cell empty ({quoted})"),
                    Some((strays @ 2.., quoted)) => {
                        format!("{name} · {} cells empty ({quoted})", count64(strays))
                    }
                    _ => name.clone(),
                })
                .collect();
            if !each.is_empty() {
                rows.push(fact(label, each.join(", ")));
            }
        }
        let mut zeros = Vec::new();
        let mut mixed = Vec::new();
        let mut errors = Vec::new();
        let mut merged = Vec::new();
        let mut unsaved = Vec::new();
        for (column, totals, read) in self.told() {
            let name = &column.name;
            let text = column.data_type() == "VARCHAR" && read.is_none();
            if text && totals.count("z") > 0 {
                zeros.push(name.clone());
            }
            if text && totals.mostly().is_some() {
                mixed.push(name.clone());
            }
            let held = totals.count("e");
            if held > 0 && column.data_type() != "VARCHAR" {
                errors.push(format!("{name}: {}", count64(held)));
            }
            match totals.merged {
                0 => {}
                1 => merged.push(format!("{name}: 1 block")),
                blocks => merged.push(format!("{name}: {} blocks", count(blocks))),
            }
            match totals.uncomputed {
                0 => {}
                1 => unsaved.push(format!("{name}: 1 formula")),
                formulas => unsaved.push(format!("{name}: {} formulas", count(formulas))),
            }
        }
        let mut hidden = Vec::new();
        let mut blank = 0;
        if let Some(totals) = &self.totals {
            match totals.hidden_rows {
                0 => {}
                1 => hidden.push("1 row".to_owned()),
                rows => hidden.push(format!("{} rows", count(rows))),
            }
            hidden.extend(totals.hidden_columns.iter().cloned());
            blank = totals.blank;
        }
        for (label, values) in [
            ("Text, shown with zeros in front", zeros),
            ("Text, not all of one kind", mixed),
            ("Errors, read as empty", errors),
            ("Merged, first cell only", merged),
            ("No saved result, read as empty", unsaved),
            ("Hidden in the workbook, shown", hidden),
        ] {
            if !values.is_empty() {
                rows.push(fact(label, values.join(", ")));
            }
        }
        if blank > 0 {
            rows.push(fact("Blank rows left out", count(blank)));
        }
        if let Some(read) = stopped {
            let read = crate::dataset::format_count(read);
            rows.push(fact("Read", format!("The first {read} rows · stopped")));
        }
        crate::read::Facts {
            rows,
            foot: FACTS_FOOT.into(),
        }
    }

    /// What "Read it differently…" draws for the sheet (Excel 11, 12, and
    /// 19), with `views` open over it and its first read having taken
    /// `ms`.
    pub fn editor(&self, views: usize, ms: Option<u32>) -> Editor {
        let about = match ms {
            // Most sheets open in well under a second, which a whole
            // number of them would call 1.
            Some(ms @ ..950) => format!(", about 0.{} s", ((ms + 50) / 100).max(1)),
            Some(ms) => format!(", {}", crate::recovery::words::about(ms)),
            None => String::new(),
        };
        let stay = match views {
            0 | 1 => String::new(),
            views => format!(" Your {views} views stay."),
        };
        let close = match views {
            0 | 1 => String::new(),
            views => format!(" This sheet's {views} views close; other sheets keep theirs."),
        };
        let heads = self.heads.iter().map(|(row, text)| Head {
            row: *row,
            text: format!(
                "Row {} holds: {}",
                count(*row),
                crate::command::said_bare(text)
            ),
        });
        // Whether a row with no head is known to hold nothing: one before
        // the last of them, or past the sheet's last.
        let listed = self.heads.last().map_or(0, |(row, _)| *row);
        // Each column's totals by its place: this is built each render.
        let mut totals = self.totals.iter().flat_map(|totals| &totals.columns);
        let columns = self.columns.iter().map(|column| {
            let totals = totals.next();
            let hint = |read: ColumnRead| {
                let (strays, quoted) = totals?.emptied(read);
                let held = totals?.count(read.kept());
                let name = crate::command::said(&column.name);
                let (a, plural) = match read {
                    ColumnRead::Dates => ("a date", "dates"),
                    _ => ("a number", "numbers"),
                };
                let cells = count64(strays + held);
                Some(match (held, strays) {
                    (0, _) => format!("{name} holds no {plural}."),
                    (_, 0) => format!("Every cell of {name} is {a}."),
                    (_, 1) => format!(
                        "1 of the {cells} cells of {name} isn't {a} and will be empty: {quoted}."
                    ),
                    (_, strays) => format!(
                        "{} of the {cells} cells of {name} aren't {plural} and will be empty: {quoted}.",
                        count64(strays)
                    ),
                })
            };
            EditorColumn {
                name: column.name.clone(),
                kind: "text",
                numbers_hint: hint(ColumnRead::Numbers).unwrap_or_default(),
                dates_hint: hint(ColumnRead::Dates).unwrap_or_default(),
            }
        });
        Editor {
            title: format!("Read the sheet {} with", crate::command::said(&self.sheet)),
            header: self.header.unwrap_or(0),
            header_label: "Header row, by the sheet's row number".into(),
            heads: heads.collect(),
            listed,
            last: self.totals.as_ref().map(|totals| totals.last),
            head_empty: "That row holds nothing, so it can't name the columns.".into(),
            head_far: "What that row holds is read when you press Read again.".into(),
            no_header: "Every row is shown as data, its columns column0 on.".into(),
            as_text: self.read.as_text.clone(),
            as_numbers: self.read.as_numbers.clone(),
            as_dates: self.read.as_dates.clone(),
            columns: columns.collect(),
            text_hint: "Text keeps every value as written, an error (#N/A) too.".into(),
            loading_hint: match self.totals {
                Some(_) => String::new(),
                None => {
                    "How many cells that empties is known once the sheet is read to its end.".into()
                }
            },
            anew_columns: "After the new header row is read".into(),
            cost: format!("Reads the sheet again{about}.{stay}"),
            anew: format!("Reads the sheet anew{about}.{close}"),
        }
    }
}

/// A row of the sheet's first, as the editor says what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Head {
    pub row: u32,
    pub text: String,
}

/// A column in the sheet's editor, with what reading it as numbers or as
/// dates would empty; no hint until the sheet is read to its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorColumn {
    pub name: String,
    /// Its badge, filled in by the holder as a CSV's is
    /// (`crate::read::EditorColumn::kind`).
    pub kind: &'static str,
    pub numbers_hint: String,
    pub dates_hint: String,
}

/// What "Read it differently…" draws for a sheet (Excel 11, 12, and 19):
/// how it is read now, and every word. The page sends its fields back,
/// changed, to `crate::command::sheet_editor_line`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Editor {
    /// "Read the sheet Orders with".
    pub title: String,
    /// The row that names the columns now; 0 where none does.
    pub header: u32,
    pub header_label: String,
    /// What each of the sheet's first rows holds.
    pub heads: Vec<Head>,
    /// The last row [`Editor::heads`] reaches: one before it with no head
    /// holds nothing.
    pub listed: u32,
    /// The sheet's last row with a value, once it's read to its end.
    pub last: Option<u32>,
    pub head_empty: String,
    pub head_far: String,
    /// Under the field while "No header row" is checked.
    pub no_header: String,
    pub as_text: Vec<String>,
    pub as_numbers: Vec<String>,
    pub as_dates: Vec<String>,
    pub columns: Vec<EditorColumn>,
    pub text_hint: String,
    /// Under the numbers' and the dates' fields while the sheet still
    /// loads: their counts aren't known.
    pub loading_hint: String,
    /// In the columns' fields' place while another header row is typed.
    pub anew_columns: String,
    /// The foot: what reading again costs, and with another header row,
    /// what opening the sheet anew closes.
    pub cost: String,
    pub anew: String,
}

/// A sheet's editor's fields, as the page sends them back
/// (`crate::command::sheet_editor_line`): the header's row, 0 for none, and
/// the columns read as text, numbers, or dates.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub header: u32,
    #[serde(default)]
    pub as_text: Vec<String>,
    #[serde(default)]
    pub as_numbers: Vec<String>,
    #[serde(default)]
    pub as_dates: Vec<String>,
}

/// What the notice says of a sheet's reading ([`Reading::notice`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Noticed {
    /// A column of formulas saved with no result.
    Unsaved(String),
    /// Rows above the header, passed over: "Read it differently…" is its
    /// press.
    Above(String),
}

/// What a column of text mostly holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mostly {
    Numbers,
    Dates,
    Times,
    Lengths,
    YesOrNo,
}

impl Mostly {
    /// The kinds of cell it is ([`LETTERS`]).
    fn kinds(self) -> &'static str {
        match self {
            Self::Numbers => "in",
            Self::Dates => "ds",
            Self::Times => "h",
            Self::Lengths => "l",
            Self::YesOrNo => "b",
        }
    }

    /// What a cell that isn't one "isn't", and what several "aren't".
    fn isnt(self, strays: u64) -> &'static str {
        match (self, strays == 1) {
            (Self::Numbers, true) => "isn't a number",
            (Self::Numbers, false) => "aren't numbers",
            (Self::Dates, true) => "isn't a date",
            (Self::Dates, false) => "aren't dates",
            (Self::Times, true) => "isn't a time",
            (Self::Times, false) => "aren't times",
            (Self::Lengths, true) => "isn't a length of time",
            (Self::Lengths, false) => "aren't lengths of time",
            (Self::YesOrNo, true) => "isn't true or false",
            (Self::YesOrNo, false) => "aren't true or false",
        }
    }

    /// The press that reads the column as what it mostly is, and what it
    /// opens the editor with: a column takes two such readings.
    fn press(self) -> (&'static str, &'static str) {
        match self {
            Self::Numbers => ("Read it as numbers…", "numbers"),
            Self::Dates => ("Read it as dates…", "as-dates"),
            Self::Times | Self::Lengths | Self::YesOrNo => ("", ""),
        }
    }
}

impl ColumnRead {
    /// The kinds of cell a column read so keeps ([`LETTERS`]): every one for
    /// text; a number shown with zeros is a number's.
    fn kept(self) -> &'static str {
        match self {
            Self::Text => "inztbdshl",
            Self::Numbers => "inz",
            Self::Dates => "ds",
        }
    }
}

impl ColumnTotals {
    /// How many cells of the kinds `letters`.
    fn count(&self, letters: &str) -> u64 {
        let of = self
            .kinds
            .iter()
            .filter(|(kind, _)| letters.contains(*kind));
        of.map(|(_, cells)| u64::from(*cells)).sum()
    }

    /// How many cells hold a value: all but the errors.
    fn filled(&self) -> u64 {
        self.count("inztbdshl")
    }

    /// The first cells of the kinds `letters`.
    fn first(&self, letters: &'static str) -> impl Iterator<Item = &Sample> {
        let of = move |sample: &&Sample| letters.contains(sample.kind);
        self.samples.iter().filter(of)
    }

    /// What a column read as `read` leaves empty ([`Reading::emptied`]).
    fn emptied(&self, read: ColumnRead) -> (u64, String) {
        let strays = self.filled() - self.count(read.kept());
        (strays, quoted(self.strays(read), strays, false))
    }

    /// The first cells a column read as `read` would leave empty.
    fn strays(&self, read: ColumnRead) -> Vec<&Sample> {
        self.others(read.kept())
    }

    /// The first cells with a value of any kind but `kinds`.
    fn others(&self, kinds: &str) -> Vec<&Sample> {
        let other = |sample: &&Sample| sample.kind != 'e' && !kinds.contains(sample.kind);
        self.samples.iter().filter(other).collect()
    }

    /// What most of its cells are, where the rest aren't, and how many
    /// those are: one kind in more than half (numbers, dates, times,
    /// lengths of time, or true and false), with no number shown with zeros
    /// (which is text for its own reason).
    fn mostly(&self) -> Option<(Mostly, u64)> {
        let filled = self.filled();
        if self.count("z") > 0 {
            return None;
        }
        [
            Mostly::Dates,
            Mostly::Numbers,
            Mostly::Times,
            Mostly::Lengths,
            Mostly::YesOrNo,
        ]
        .into_iter()
        .map(|mostly| (mostly, self.count(mostly.kinds())))
        .find(|(_, held)| held * 2 > filled && *held < filled)
        .map(|(mostly, held)| (mostly, filled - held))
    }

    /// Its errors, each once: "#N/A, #DIV/0!".
    fn errors_said(&self) -> String {
        let mut each: Vec<String> = Vec::new();
        for sample in self.first("e") {
            let text = crate::command::said_bare(&sample.text);
            if !each.contains(&text) {
                each.push(text);
            }
        }
        each.join(", ")
    }
}

/// `samples`, the first of `strays` cells, quoted, each with its address
/// where `cell` (""TBD", cell F8"; several apart by `;`), and how many more
/// there are.
fn quoted(mut samples: Vec<&Sample>, strays: u64, cell: bool) -> String {
    // A few, of whatever kinds: each kind has its own first ones.
    samples.truncate(QUOTED);
    let mut each: Vec<String> = Vec::new();
    for sample in &samples {
        let text = crate::command::said(&sample.text);
        let text = if cell {
            format!("{text}, cell {}", sample.cell)
        } else {
            text
        };
        if !each.contains(&text) {
            each.push(text);
        }
    }
    let more = strays.saturating_sub(samples.len() as u64);
    let mut said = each.join(if cell { "; " } else { ", " });
    if more > 0 {
        said.push_str(&format!(", and {} more", count64(more)));
    }
    said
}

/// How many strays are quoted.
const QUOTED: usize = 3;

/// What is said of a column whose `formulas` formulas were all saved with
/// no result, after its name (Excel 8).
fn unsaved_said(formulas: u32) -> String {
    let its = match formulas {
        1 => "its 1 formula was".to_owned(),
        formulas => format!("its {} formulas were", count(formulas)),
    };
    format!(
        "is empty: {its} saved with no result. Open the workbook in a spreadsheet app, save it, then drop it here again."
    )
}

/// Whether `name` is a workbook's own (`.xlsx`, `.xlsm`), whatever its case.
fn named_as_one(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".xlsx") || name.ends_with(".xlsm")
}

fn count(n: u32) -> String {
    crate::dataset::format_count(n.into())
}

fn count64(n: u64) -> String {
    crate::dataset::format_count(n)
}

/// `names`, a few of them and how many more.
fn names(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(3).map(String::as_str).collect();
    match names.len().saturating_sub(3) {
        0 => shown.join(", "),
        more => format!("{}, and {} more", shown.join(", "), count(more as u32)),
    }
}

/// A sheet's reading of its chunks.
#[derive(Clone)]
pub struct Reader {
    cuts: Cuts,
    reading: Reading,
}

impl Reader {
    /// How the sheet is read so far, with what it came to once that's
    /// known.
    pub fn reading(&self) -> Reading {
        let mut reading = self.reading.clone();
        reading.totals.clone_from(&self.cuts.0.borrow().totals);
        reading
    }
}

/// Chunk `index` of open `open`: the name its bytes are registered under.
pub fn chunk_file(open: u64, index: u64) -> String {
    crate::engine::path(&format!("file-{open}-{index}.sheet"))
}

/// Hears the start of the sheet `rows` hands over, one of `sheets` of the
/// workbook `name`, takes its first piece for the first chunk, and sets up the
/// tables' schema. The load's first `next` then makes chunk 0.
pub async fn start<H: Parts, S: Source<Part = H::Part>>(
    rows: &Rows<H, S>,
    open: u64,
    name: &str,
    sheet: &str,
    sheets: Vec<Sheet>,
    read: &Corrections,
) -> Result<(Reader, First), EngineError>
where
    H::Part: Clone,
{
    let start = loop {
        match rows.0.source.next().await {
            None => return Err(EngineError::Cancelled),
            Some(Heard::Start(start)) => break start,
            Some(Heard::Failed(Refused::NoHeader)) => {
                return Err(EngineError::Engine(no_header(name, sheet, read.header)));
            }
            Some(Heard::Failed(why)) => {
                return Err(EngineError::Engine(Cut::Sheet(why).refusal(name)));
            }
            Some(Heard::Piece(_) | Heard::Done | Heard::Totals(_)) => {}
        }
    };
    let Start {
        header,
        names,
        above,
        first_above,
        heads,
    } = start;
    let columns: Vec<Column> = names
        .into_iter()
        .map(|name| Column {
            name,
            kinds: Kinds::default(),
        })
        .collect();
    let reader = Reader {
        cuts: rows.0.cuts.clone(),
        reading: Reading {
            sheet: sheet.to_owned(),
            sheets,
            header,
            first: columns.len(),
            columns,
            file: name.to_owned(),
            read: read.clone(),
            above,
            first_above,
            heads,
            totals: None,
        },
    };
    // The first piece alone, the first rows: a sheet with none under its
    // header opens with none.
    let end = PieceScan(rows.0.cuts.clone()).end(rows, 0.0, 1.0).await?;
    let at = match (end.refusal(rows, 0.0, name, PieceScan::RECORD), end) {
        (None, ChunkEnd::At { at, .. }) => at,
        (refusal, _) => return Err(EngineError::Engine(refusal.unwrap_or_default())),
    };
    let file = chunk_file(open, 0);
    rows.register(&file, 0.0, at).await?;
    if let Err(error) = rows.query(&schema_sql(open)).await {
        rows.unregister(&file).await;
        return Err(error);
    }
    Ok((
        reader,
        First {
            start: 0.0,
            end,
            file,
        },
    ))
}

/// A chunk copied into `table` from `file`, `columns` as they are from here
/// on, `held` what this chunk's cells were: each column read as its type,
/// which every cell of the chunk fits, an error's text put back in one of
/// text. The row's own errors are kept beside them.
fn create_sql(chunk: &Making<'_>, columns: &[Column], held: &Chunk, errors: &str) -> String {
    let typed: Vec<String> = std::iter::once((errors, "VARCHAR"))
        .chain(
            columns
                .iter()
                .map(|column| (&*column.name, column.data_type())),
        )
        .map(|(name, data_type)| format!("{}: '{data_type}'", string_literal(name)))
        .collect();
    let put_back: Vec<String> = columns
        .iter()
        .enumerate()
        .filter(|(field, column)| {
            column.data_type() == "VARCHAR" && held.kinds.get(*field).is_some_and(|k| k.errors())
        })
        .map(|(field, column)| {
            let name = quote_identifier(&column.name);
            format!("coalesce({name}, {}) AS {name}", error_sql(field, errors))
        })
        .collect();
    let star = match put_back.is_empty() {
        true => "*".to_owned(),
        false => format!("* REPLACE ({})", put_back.join(", ")),
    };
    let number = match chunk.own.number() {
        Some(name) => format!("row_number() OVER () - 1 AS {name}, "),
        None => String::new(),
    };
    // A line ends at its last value, and a text may hold a line's end: one
    // thread reads both.
    let longest = match held.longest {
        longest if longest > LINE_MOST => format!(", max_line_size = {longest}"),
        _ => String::new(),
    };
    format!(
        "CREATE TABLE {} AS SELECT {number}{star} FROM read_csv({}, header = false, auto_detect = false, \
         delim = ',', quote = '\"', escape = '\"', new_line = '\\n', null_padding = true, \
         parallel = false, allow_quoted_nulls = false{longest}, columns = {{{}}})",
        chunk.table,
        string_literal(chunk.file),
        typed.join(", ")
    )
}

impl crate::chunked::Reader for Reader {
    type Scan = PieceScan;

    fn scan(&self) -> PieceScan {
        PieceScan(self.cuts.clone())
    }

    fn chunk_file(&self, open: u64, index: u64) -> String {
        chunk_file(open, index)
    }

    fn columns(&self) -> Vec<ColumnInfo> {
        self.reading.columns.iter().map(Column::info).collect()
    }

    fn own_names(&self) -> OwnNames {
        OwnNames::with_errors(&self.columns())
    }

    /// Typed by what the chunk's cells were, with what was read before: a
    /// type that can't hold them all gives way first, so it's sent once.
    async fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> Result<Created, EngineError> {
        let held = {
            let known = self.cuts.0.borrow();
            known.chunks.get(chunk.file).cloned().unwrap_or_default()
        };
        let mut columns = self.reading.columns.clone();
        let before = columns.len();
        columns.extend(held.found.iter().map(|name| Column {
            name: name.clone(),
            kinds: Kinds::default(),
        }));
        let mut widened = Vec::new();
        for (field, (column, own)) in columns.iter_mut().zip(&held.kinds).enumerate() {
            let was = column.kinds;
            column.kinds = was.with(*own);
            let now = column.data_type();
            let changed = was.data_type() != column.kinds.data_type();
            if chunk.index == 0 || field >= before || !changed {
                continue;
            }
            let respell = match (was.data_type(), now) {
                // Its rows so far are empty, or errors, which are text.
                (None, "VARCHAR") => continue,
                (None, _) => Some(Respell::Empty),
                (Some(_), "VARCHAR") => Some(Respell::Cells(field)),
                (Some(_), _) => None,
            };
            widened.push(Widening {
                column: column.name.clone(),
                data_type: now.to_owned(),
                why: crate::read::Why::Value,
                respell,
            });
        }
        let errors = chunk.own.errors().unwrap_or(crate::chunked::ERRORS_COLUMN);
        let sql = create_sql(&chunk, &columns, &held, errors);
        let began = host.now();
        let answer = host.query(&sql).await.map_err(|error| match error {
            // Its first line is why; the rest quotes the sheet's cells.
            EngineError::Engine(message) => {
                EngineError::Engine(message.lines().next().unwrap_or_default().to_owned())
            }
            error => error,
        })?;
        let rows = crate::chunked::created_rows(&answer).map_err(EngineError::Engine)?;
        let ms = host.now() - began;
        let late = columns[before..].iter().map(Column::info).collect();
        self.reading.columns = columns;
        Ok(Created {
            rows,
            ms,
            widened,
            late,
        })
    }

    /// A checkpoint as often as a CSV's, whose answer never ends the load.
    async fn after<H: Host>(&mut self, host: &H, made: Made) -> Result<(), EngineError> {
        if (made.index + 1).is_multiple_of(crate::csv::CHECKPOINT_EVERY) {
            let _ = checkpoint(|sql| async move { host.query(sql).await.map(drop) }).await;
        }
        Ok(())
    }
}

#[cfg(target_family = "wasm")]
mod web {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use futures::StreamExt as _;
    use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
    use js_sys::{Array, Promise, Uint8Array};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;

    use super::{ColumnTotals, Heard, Kinds, Listed, Piece, Refused, Sample, Sheet, Start, Totals};
    use crate::sources::GiveUp;

    #[wasm_bindgen]
    extern "C" {
        /// A workbook open in the module's worker (`web/src/xlsx/book.ts`).
        type JsBook;

        #[wasm_bindgen(method, getter)]
        fn sheets(this: &JsBook) -> Array;
        #[wasm_bindgen(method, getter)]
        fn first(this: &JsBook) -> u32;
        #[wasm_bindgen(method)]
        fn read(this: &JsBook, sheet: &str, how: &JsValue, heard: &js_sys::Function);
        #[wasm_bindgen(method)]
        fn more(this: &JsBook);
        #[wasm_bindgen(method)]
        fn took(this: &JsBook, bytes: f64);
        #[wasm_bindgen(method)]
        fn end(this: &JsBook);

        type JsSheet;

        #[wasm_bindgen(method, getter)]
        fn name(this: &JsSheet) -> String;
        #[wasm_bindgen(method, getter)]
        fn hidden(this: &JsSheet) -> bool;
        #[wasm_bindgen(method, getter)]
        fn chart(this: &JsSheet) -> bool;
        #[wasm_bindgen(method, getter)]
        fn cells(this: &JsSheet) -> bool;

        /// What the module says (`apps/tycho/xlsx/src/lib.rs`), or the
        /// page of its worker: one of a start, a piece, and an end.
        type JsSaid;

        #[wasm_bindgen(method, getter)]
        fn names(this: &JsSaid) -> Option<Array>;
        #[wasm_bindgen(method, getter)]
        fn header(this: &JsSaid) -> Option<u32>;
        #[wasm_bindgen(method, getter)]
        fn above(this: &JsSaid) -> u32;
        #[wasm_bindgen(method, getter, js_name = firstAbove)]
        fn first_above(this: &JsSaid) -> String;
        #[wasm_bindgen(method, getter)]
        fn heads(this: &JsSaid) -> Array;
        /// What a sheet read to its end came to.
        #[wasm_bindgen(method, getter)]
        fn end(this: &JsSaid) -> Option<JsTotals>;

        type JsTotals;

        #[wasm_bindgen(method, getter)]
        fn last(this: &JsTotals) -> u32;
        #[wasm_bindgen(method, getter)]
        fn blank(this: &JsTotals) -> u32;
        #[wasm_bindgen(method, getter)]
        fn columns(this: &JsTotals) -> Array;
        #[wasm_bindgen(method, getter)]
        fn scanned(this: &JsTotals) -> bool;
        #[wasm_bindgen(method, getter, js_name = hiddenRows)]
        fn hidden_rows(this: &JsTotals) -> u32;
        #[wasm_bindgen(method, getter, js_name = hiddenColumns)]
        fn hidden_columns(this: &JsTotals) -> Array;

        type JsColumn;

        #[wasm_bindgen(method, getter)]
        fn kinds(this: &JsColumn) -> Array;
        #[wasm_bindgen(method, getter)]
        fn samples(this: &JsColumn) -> Array;
        #[wasm_bindgen(method, getter)]
        fn merged(this: &JsColumn) -> u32;
        #[wasm_bindgen(method, getter)]
        fn uncomputed(this: &JsColumn) -> u32;
        #[wasm_bindgen(method, getter)]
        fn csv(this: &JsSaid) -> Option<Uint8Array>;
        #[wasm_bindgen(method, getter)]
        fn kinds(this: &JsSaid) -> Array;
        #[wasm_bindgen(method, getter)]
        fn found(this: &JsSaid) -> Array;
        #[wasm_bindgen(method, getter)]
        fn longest(this: &JsSaid) -> f64;
        #[wasm_bindgen(method, getter)]
        fn share(this: &JsSaid) -> f64;
        /// Why it ended before the sheet did, where it did.
        #[wasm_bindgen(method, getter)]
        fn failed(this: &JsSaid) -> Option<String>;
    }

    fn strings(array: &Array) -> Vec<String> {
        array.iter().filter_map(|text| text.as_string()).collect()
    }

    /// The first character of a text the module wrote; a space for none.
    fn letter(text: &JsValue) -> char {
        text.as_string()
            .and_then(|text| text.chars().next())
            .unwrap_or(' ')
    }

    fn totals(end: &JsTotals) -> Totals {
        let text = |value: JsValue| value.as_string().unwrap_or_default();
        let (listed, hidden) = (end.columns(), end.hidden_columns());
        let columns = listed.iter().map(|column| {
            let column: JsColumn = column.unchecked_into();
            let (held, first) = (column.kinds(), column.samples());
            let kinds = held.iter().map(|kind| {
                let kind: Array = kind.unchecked_into();
                let count = kind.get(1).as_f64().unwrap_or_default() as u32;
                (letter(&kind.get(0)), count)
            });
            let samples = first.iter().map(|sample| {
                let sample: Array = sample.unchecked_into();
                Sample {
                    kind: letter(&sample.get(0)),
                    text: text(sample.get(1)),
                    cell: text(sample.get(2)),
                }
            });
            ColumnTotals {
                kinds: kinds.collect(),
                samples: samples.collect(),
                merged: column.merged(),
                uncomputed: column.uncomputed(),
            }
        });
        Totals {
            last: end.last(),
            blank: end.blank(),
            columns: columns.collect(),
            scanned: end.scanned(),
            hidden_rows: end.hidden_rows(),
            hidden_columns: strings(&hidden),
        }
    }

    fn heard(said: &JsSaid) -> Heard<Uint8Array> {
        if let Some(names) = said.names() {
            let listed = said.heads();
            let heads = listed.iter().map(|head| {
                let head: Array = head.unchecked_into();
                let row = head.get(0).as_f64().unwrap_or_default() as u32;
                (row, head.get(1).as_string().unwrap_or_default())
            });
            return Heard::Start(Start {
                header: said.header(),
                names: strings(&names),
                above: said.above(),
                first_above: said.first_above(),
                heads: heads.collect(),
            });
        }
        if let Some(end) = said.end() {
            return Heard::Totals(Box::new(totals(&end)));
        }
        if let Some(part) = said.csv() {
            return Heard::Piece(Piece {
                bytes: part.length().into(),
                part,
                kinds: strings(&said.kinds())
                    .iter()
                    .map(|k| Kinds::of(k))
                    .collect(),
                found: strings(&said.found()),
                longest: said.longest() as u64,
                share: said.share(),
            });
        }
        match said.failed() {
            Some(word) => Heard::Failed(Refused::parse(&word).unwrap_or(Refused::Damaged)),
            None => Heard::Done,
        }
    }

    /// A workbook open in the module's worker, which ends with it: its
    /// sheets, and the one being read.
    pub struct Book {
        js: JsBook,
        listed: Listed,
        /// What the worker says goes in here, until it's ended.
        into: Rc<RefCell<Option<UnboundedSender<Heard<Uint8Array>>>>>,
        out: RefCell<UnboundedReceiver<Heard<Uint8Array>>>,
        /// Kept for as long as the worker may call it.
        _heard: Closure<dyn Fn(JsSaid)>,
        ended: Cell<bool>,
        /// A sheet's read was started, and what it said first, where that
        /// was waited for ([`Book::started`]).
        reading: Cell<bool>,
        first: RefCell<std::collections::VecDeque<Heard<Uint8Array>>>,
    }

    impl Book {
        /// Opens `file` in a worker of its own, its module fetched if it
        /// isn't in: its sheets listed, nothing of it read.
        /// Given up as its future is dropped: the worker goes with it.
        pub async fn open(file: &web_sys::File) -> Result<Self, Refused> {
            let giving_up = GiveUp::on_drop();
            let opened: Promise = crate::sources::open_workbook(file, giving_up.signal());
            let answer = JsFuture::from(opened).await;
            giving_up.keep();
            let js: JsBook = match answer {
                Ok(book) => book.unchecked_into(),
                // The page rejects with the module's word, or its own.
                Err(error) => {
                    let word = error
                        .dyn_ref::<js_sys::Error>()
                        .map(|error| String::from(error.message()))
                        .unwrap_or_default();
                    return Err(Refused::parse(&word).unwrap_or(Refused::Unfetched));
                }
            };
            let sheets = js.sheets();
            let sheets = sheets.iter().map(|sheet| {
                let sheet: JsSheet = sheet.unchecked_into();
                Sheet {
                    name: sheet.name(),
                    hidden: sheet.hidden(),
                    chart: sheet.chart(),
                    cells: sheet.cells(),
                }
            });
            let listed = Listed {
                sheets: sheets.collect(),
                first: js.first() as usize,
            };
            let (into, out) = unbounded();
            let into = Rc::new(RefCell::new(Some(into)));
            let to = into.clone();
            let _heard = Closure::<dyn Fn(JsSaid)>::new(move |said: JsSaid| {
                if let Some(into) = to.borrow().as_ref() {
                    let _ = into.unbounded_send(heard(&said));
                }
            });
            Ok(Self {
                js,
                listed,
                into,
                out: RefCell::new(out),
                _heard,
                ended: Cell::new(false),
                reading: Cell::new(false),
                first: RefCell::default(),
            })
        }

        pub fn listed(&self) -> &Listed {
            &self.listed
        }

        /// Whether a sheet's read was started.
        pub fn is_reading(&self) -> bool {
            self.reading.get()
        }

        /// Waits until the sheet being read has rows to show, or is read to
        /// its end; or says why it has none: a header's row that names
        /// nothing, a sheet damaged before its first row (its start is said
        /// before its damage is met), its worker gone. What it said is still
        /// the load's to hear.
        pub async fn started(&self) -> Result<(), Refused> {
            loop {
                let heard = self.hear_next().await;
                let told = match &heard {
                    Some(Heard::Start(_)) => None,
                    Some(Heard::Failed(why)) => Some(Err(*why)),
                    Some(Heard::Piece(_) | Heard::Totals(_) | Heard::Done) => Some(Ok(())),
                    None => Some(Err(Refused::Gone)),
                };
                self.first.borrow_mut().extend(heard);
                if let Some(told) = told {
                    return told;
                }
            }
        }

        /// Starts reading `sheet` as `read` says, once.
        pub fn read(&self, sheet: &str, read: &crate::read::Corrections) {
            self.reading.set(true);
            let (header, columns) = super::asked(read);
            let columns: Array = columns
                .into_iter()
                .map(|(name, word)| Array::of2(&name.into(), &word.into()))
                .collect();
            let how = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&how, &"header".into(), &header.into());
            let _ = js_sys::Reflect::set(&how, &"columns".into(), &columns);
            self.js
                .read(sheet, &how, self._heard.as_ref().unchecked_ref());
        }

        /// Ends its worker, and any wait on it.
        pub fn end(&self) {
            if !self.ended.replace(true) {
                self.js.end();
                self.into.borrow_mut().take();
            }
        }
    }

    impl Drop for Book {
        fn drop(&mut self) {
            self.end();
        }
    }

    impl Book {
        /// The next thing the worker said; none once it's ended.
        async fn hear(&self) -> Option<Heard<Uint8Array>> {
            if let Some(first) = self.first.borrow_mut().pop_front() {
                return Some(first);
            }
            self.hear_next().await
        }

        /// The same, past what [`Book::started`] heard ahead of the load.
        async fn hear_next(&self) -> Option<Heard<Uint8Array>> {
            // One load reads it, and never twice at once.
            std::future::poll_fn(|cx| {
                let mut out = self.out.borrow_mut();
                let next = out.poll_next_unpin(cx);
                if next.is_pending() {
                    // Waited for: whatever is out already, one more.
                    self.js.more();
                }
                next
            })
            .await
        }
    }

    impl super::Source for Rc<Book> {
        type Part = Uint8Array;

        async fn next(&self) -> Option<Heard<Uint8Array>> {
            self.hear().await
        }

        fn took(&self, bytes: u64) {
            self.js.took(bytes as f64);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod check;
