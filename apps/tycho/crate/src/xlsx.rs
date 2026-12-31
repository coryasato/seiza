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
        }
    }
}

/// The refusal of any workbook before what reads one was ever fetched, with
/// no network (Excel 5).
const UNFETCHED: &str = "Tycho couldn't fetch what reads XLSX files. It is fetched the first time you open a workbook, and nothing answered. Check your connection, then drop the file again.";

/// Whether `message`, a sheet's failed first read, is the refusal of the
/// workbook `name`, whole: said as one, never after "Couldn't open".
pub fn is_refusal(name: &str, message: &str) -> bool {
    message.starts_with(name) || message == UNFETCHED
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

/// What the module says as a sheet is read.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard<P> {
    /// The row that names its columns, from 1, and their names.
    Start {
        header: Option<u32>,
        names: Vec<String>,
    },
    Piece(Piece<P>),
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
                Some(Heard::Start { .. }) => {}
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
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reading {
    pub sheet: String,
    pub sheets: Vec<Sheet>,
    /// The sheet's row, from 1, that names its columns.
    pub header: Option<u32>,
    pub columns: Vec<Column>,
    /// How many of them its first rows had: the rest arrived after.
    pub first: usize,
}

/// The facts' foot (Excel 10 on the design canvas).
const FACTS_FOOT: &str =
    "Each cell's kind is the workbook's own. Each column's type is in the column list.";

impl Reading {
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
    fn sheet_said(&self) -> String {
        let mut read = self.sheets.iter().filter(|sheet| sheet.cells);
        let of = read.clone().count();
        let place = read.position(|sheet| sheet.name == self.sheet);
        match place {
            Some(at) if of > 1 => format!("{}, {} of {of}", self.sheet, at + 1),
            _ => format!("{}, the only one", self.sheet),
        }
    }

    /// The facts the menu under the file's name shows (Excel 10), the read
    /// having stopped after `stopped` rows where it did.
    pub fn facts(&self, stopped: Option<u64>) -> crate::read::Facts {
        let fact = |label: &str, value: String| crate::read::Fact {
            label: label.into(),
            value,
        };
        let header = match self.header {
            None => "None".to_owned(),
            Some(row) => crate::dataset::format_count(row.into()),
        };
        let mut rows = vec![fact("Sheet", self.sheet_said()), fact("Header row", header)];
        if let Some(read) = stopped {
            let read = crate::dataset::format_count(read);
            rows.push(fact("Read", format!("The first {read} rows · stopped")));
        }
        crate::read::Facts {
            rows,
            foot: FACTS_FOOT.into(),
        }
    }
}

/// A sheet's reading of its chunks.
#[derive(Clone)]
pub struct Reader {
    cuts: Cuts,
    reading: Reading,
}

impl Reader {
    pub fn reading(&self) -> &Reading {
        &self.reading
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
) -> Result<(Reader, First), EngineError>
where
    H::Part: Clone,
{
    let (header, names) = loop {
        match rows.0.source.next().await {
            None => return Err(EngineError::Cancelled),
            Some(Heard::Start { header, names }) => break (header, names),
            Some(Heard::Failed(why)) => {
                return Err(EngineError::Engine(Cut::Sheet(why).refusal(name)));
            }
            Some(Heard::Piece(_) | Heard::Done) => {}
        }
    };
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

    use super::{Heard, Kinds, Listed, Piece, Refused, Sheet};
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
        fn read(this: &JsBook, sheet: &str, heard: &js_sys::Function);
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

    fn heard(said: &JsSaid) -> Heard<Uint8Array> {
        if let Some(names) = said.names() {
            return Heard::Start {
                header: said.header(),
                names: strings(&names),
            };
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

    /// Gives an open up as it's dropped, unless it is kept.
    struct OnDrop(Option<GiveUp>);

    impl OnDrop {
        fn keep(mut self) {
            self.0 = None;
        }
    }

    impl Drop for OnDrop {
        fn drop(&mut self) {
            if let Some(give_up) = &self.0 {
                give_up.now();
            }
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
    }

    impl Book {
        /// Opens `file` in a worker of its own, its module fetched if it
        /// isn't in: its sheets listed, nothing of it read.
        /// Given up as its future is dropped: the worker goes with it.
        pub async fn open(file: &web_sys::File) -> Result<Self, Refused> {
            let giving_up = OnDrop(GiveUp::new());
            let signal = giving_up.0.as_ref().map(GiveUp::signal);
            let opened: Promise = crate::sources::open_workbook(file, signal);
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
            })
        }

        pub fn listed(&self) -> &Listed {
            &self.listed
        }

        /// Starts reading `sheet`, once.
        pub fn read(&self, sheet: &str) {
            self.js.read(sheet, self._heard.as_ref().unchecked_ref());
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

    impl super::Source for Rc<Book> {
        type Part = Uint8Array;

        async fn next(&self) -> Option<Heard<Uint8Array>> {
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

        fn took(&self, bytes: u64) {
            self.js.took(bytes as f64);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod check;
