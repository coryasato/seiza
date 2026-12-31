//! The chunked load: a file with no index (a CSV, a JSON Lines file) cut
//! into chunks, each chunk copied into its own DuckDB table as it's read,
//! so the first rows show after one small chunk and the row count grows
//! while the rest loads. What reads a chunk is its format's ([`Reader`]:
//! `crate::csv`'s, `crate::jsonl`'s); the tables, their pages, the sizer,
//! the load's limit, and the loop that sends it all ([`Ingest`]) are one, for
//! both (`docs/DECISIONS.md`, "Files and CSV", 2026-12-20, "The chunked
//! load is named for what it is…").
//!
//! Why not query the file where it lies, as Parquet is: a CSV has no index,
//! so every page read parses from the top. On the 1 GB test file a page at
//! 90% took 5.1 s, and `count(*)` 3.3 s (the ingest experiment,
//! `perf/results/2026-09-30-m6.md`).
//!
//! Why one table per chunk, not one table appended to: appends into one
//! growing table stalled for 200–600 ms every few chunks inside DuckDB (not
//! parsing, not GC, not memory growth), which broke the 500 ms row-count
//! budget, and small appends cost memory (1.2 GB at 4 MiB chunks). Each
//! chunk as `CREATE TABLE … AS` never stalls past ~215 ms. The tables live
//! in an attached in-memory database with compression on: 300 MiB of
//! DuckDB memory for the 1 GB file, against 2.1 GiB without.
//!
//! Chunks are `File` slices (no copy) registered through the bridge's
//! `registerFile`: no new bridge call. Where a chunk ends is its format's
//! ([`Scan`]): a CSV's quoted field can hold a line break, a JSON string
//! can't. The loop is written over a [`Host`] (the web build's engine and
//! `File`, [`Browser`]; a test's fake), so it's natively tested.
//!
//! A compressed file goes through the same loop: its host is [`Zipped`],
//! which inflates forward and holds the bytes from the start of the chunk
//! being made. Where such a file ends is known only once it's met
//! ([`Host::ending`]), and how it ended with it: whole, or cut by its
//! damage ([`Cut`]), the whole records before it kept.
//!
//! A sheet of a workbook goes through it too (`crate::xlsx`): its host hands
//! over the CSV its own reader writes, and its reader types each chunk by what
//! its cells were.

use std::future::Future;
use std::ops::Range;

pub use zipped::{Holder, Zipped};

use crate::gzip::Damage;

use crate::holds::HELD_SQL;

use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::{ColumnInfo, column, count, quote_identifier, same_name};

mod zipped;

/// The attached database the chunk tables live in. In memory, compressed:
/// DuckDB doesn't compress an in-memory database unless asked. Attached
/// once, before the engine is locked down (`engine::lockdown`), so it's
/// there for the first file. The lock refuses an `ATTACH` of a file or a
/// URL, not of `:memory:`.
pub const ATTACH_SQL: &str = "ATTACH IF NOT EXISTS ':memory:' AS tycho_csv (COMPRESS)";

/// Each open's chunk tables go in their own schema, so one statement drops
/// them all.
pub fn schema_sql(open: u64) -> String {
    format!("CREATE SCHEMA IF NOT EXISTS tycho_csv.f{open}")
}

/// Drops an open's chunk tables. A chunk that's still being created when
/// this runs fails (its schema is gone) instead of leaking.
pub fn drop_sql(open: u64) -> String {
    format!("DROP SCHEMA IF EXISTS tycho_csv.f{open} CASCADE")
}

/// Chunk `index` of open `open`: its table.
pub fn table(open: u64, index: u64) -> String {
    format!("tycho_csv.f{open}.c{index}")
}

/// The row number column a chunk table gets when the file has its own
/// `rowid` column, as [`OwnNames::of`] names it when no column of the
/// file's is named so.
pub const NUMBER_COLUMN: &str = "__tycho_row";
/// DuckDB's own row number, which a column of that name hides.
const ROWID: &str = "rowid";

/// The column a sheet's chunk tables hold each row's errors in, as text
/// (`crate::xlsx`), as [`OwnNames::with_errors`] names it.
pub const ERRORS_COLUMN: &str = "__tycho_errors";

/// The names the chunk tables' SQL gives its own columns beside the file's, each one
/// no column of the file's is named, as DuckDB matches names
/// (`seiza_duckdb::sql::same_name`): beside a column named alike, DuckDB
/// renames one of the two (`__TYCHO_ROW_1`) and reads the other by the name.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnNames {
    /// What a chunk table's rows are paged by: DuckDB's `rowid`, their
    /// place in the table. A real column named `rowid` (SQLite and pandas
    /// exports have one) hides it, so such a file's tables number their
    /// rows themselves: `row_number() OVER ()` streams in file order, but
    /// costs ~2.6× natively, so only these files pay it.
    row: String,
    /// A page read across chunks: each row's chunk, and its row there.
    part: String,
    at: String,
    /// A sheet's rows' errors, apart from its columns.
    errors: Option<String>,
}

impl OwnNames {
    pub fn of(columns: &[ColumnInfo]) -> Self {
        let free = |base: &str| free_name(base, columns);
        let row = if columns.iter().any(|column| same_name(&column.name, ROWID)) {
            free(NUMBER_COLUMN)
        } else {
            ROWID.to_owned()
        };
        Self {
            row,
            part: free("tycho_part"),
            at: free("tycho_row"),
            errors: None,
        }
    }

    /// The same for a sheet's tables, which hold its errors beside its
    /// columns.
    pub fn with_errors(columns: &[ColumnInfo]) -> Self {
        Self {
            errors: Some(free_name(ERRORS_COLUMN, columns)),
            ..Self::of(columns)
        }
    }

    /// The name of the errors' column, where the tables have one.
    pub fn errors(&self) -> Option<&str> {
        self.errors.as_deref()
    }

    /// The tables' own columns, which no page shows.
    fn beside(&self) -> impl Iterator<Item = &str> {
        self.number().into_iter().chain(self.errors())
    }

    /// The name of the row number a chunk table is made with, if its
    /// rows are numbered by Tycho (a file with its own `rowid`).
    pub fn number(&self) -> Option<&str> {
        (self.row != ROWID).then_some(self.row.as_str())
    }

    /// Every name the tables' SQL gives a column of its own, DuckDB's
    /// `rowid` among them where rows are paged by it: a column added later
    /// under one would hide it.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        [self.row.as_str(), self.part.as_str(), self.at.as_str()]
            .into_iter()
            .chain(self.errors())
    }
}

/// `base`, or `base_1`, `base_2`, …: the first that no column of
/// `columns` is named, as DuckDB matches names. Each is a plain word of
/// letters, digits, and underscores, written into the SQL unquoted.
fn free_name(base: &str, columns: &[ColumnInfo]) -> String {
    let taken = |name: &str| columns.iter().any(|column| same_name(&column.name, name));
    let mut name = base.to_owned();
    let mut n = 1;
    while taken(&name) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

/// How many bytes the next chunk should hold: aimed at [`Sizer::TARGET_MS`]
/// per chunk, since the row count updates only between chunks (budget: every
/// 500 ms), and a page read waits for the chunk DuckDB is on (it doesn't
/// interleave with a CREATE TABLE). Smoothed, so one slow chunk doesn't
/// halve the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Sizer {
    next: u64,
}

impl Sizer {
    /// The first chunk: small, so first rows show fast; DuckDB's sniffer
    /// reads it whole (its default sample, 20,480 rows, is ~2 MiB here).
    pub const FIRST: u64 = 1 << 20;
    pub const MIN: u64 = 1 << 20;
    /// The best of 4/8/16/32 MiB in the ingest experiment: 16.3 s for 1 GB, the
    /// slowest chunk 215 ms, the least memory.
    pub const MAX: u64 = 8 << 20;
    pub const TARGET_MS: f64 = 200.0;

    pub fn new() -> Self {
        Self { next: Self::FIRST }
    }

    pub fn next(&self) -> u64 {
        self.next
    }

    /// A chunk of `bytes` took `ms`.
    pub fn record(&mut self, bytes: u64, ms: f64) {
        let ideal = bytes as f64 / ms.max(1.0) * Self::TARGET_MS;
        // The geometric mean of where it was and where this chunk says.
        let next = (self.next as f64 * ideal).sqrt();
        self.next = (next as u64).clamp(Self::MIN, Self::MAX);
    }
}

impl Default for Sizer {
    fn default() -> Self {
        Self::new()
    }
}

/// The chunk tables so far, in file order, and how to read a page of rows
/// across them. Rows are numbered across the whole file.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunks {
    /// Each chunk's table, first row, rows, and how many of the late
    /// columns it holds (those found by its chunk and before).
    tables: Vec<(String, u64, u64, usize)>,
    rows: u64,
    /// Columns a later chunk widened, each with the type it holds from
    /// there (text, for a CSV's): earlier chunks still hold the type they
    /// were read with, so every read casts them.
    widened: Vec<(String, String)>,
    /// Widened columns whose earlier tables' values a cast alone would read
    /// otherwise than the file has them, each with how they're read and the
    /// rows before it widened.
    respelled: Vec<(String, Respell, u64)>,
    /// A JSON Lines file's columns found after its first chunk, in order,
    /// each with its type: every table made from then on holds them, the
    /// earlier ones read them as NULL (`crate::jsonl::late`).
    late: Vec<ColumnInfo>,
    /// How many of them a page reads: none while the file loads, every one
    /// once it ends (`docs/DECISIONS.md`, "Scope", 2026-12-20, "A key that
    /// first appears after the first rows becomes a column…").
    shown: usize,
    /// What rows are paged by, and the names a page read gives its own
    /// columns.
    names: OwnNames,
    /// Whether rows are still loading: it can't be filtered or sorted
    /// until they're in (`docs/DECISIONS.md`, "Table and paging", 2026-11-26).
    loading: bool,
    /// DuckDB's memory after the last chunk, in bytes.
    memory: u64,
}

impl Chunks {
    /// No chunks yet, paged as `names` says, loading.
    pub fn new(names: OwnNames) -> Self {
        Self {
            tables: Vec::new(),
            rows: 0,
            widened: Vec::new(),
            respelled: Vec::new(),
            late: Vec::new(),
            shown: 0,
            names,
            loading: true,
            memory: 0,
        }
    }

    /// Whether rows are still loading.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Its rows are all in, or the load stopped: the rows there are, final,
    /// and its late columns read from now on ([`Chunks::show_late`]).
    pub fn finish(&mut self) {
        self.loading = false;
        self.show_late();
    }

    /// DuckDB's memory after the last chunk.
    pub fn memory(&self) -> u64 {
        self.memory
    }

    pub fn set_memory(&mut self, memory: u64) {
        self.memory = memory;
    }

    pub fn rows(&self) -> u64 {
        self.rows
    }

    pub fn len(&self) -> usize {
        self.tables.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// A chunk's table of `rows` rows, made with every late column found
    /// so far.
    pub fn push(&mut self, table: String, rows: u64) {
        self.tables.push((table, self.rows, rows, self.late.len()));
        self.rows += rows;
    }

    /// `column` widened to text from the next chunk on.
    pub fn widen(&mut self, column: &str) {
        self.widen_to(column, "VARCHAR");
    }

    /// `column` widened to `data_type` from the next chunk on: a JSON
    /// Lines file's whole numbers to decimals, a key with no value yet to
    /// the type its first value gives it.
    pub fn widen_to(&mut self, column: &str, data_type: &str) {
        match self.widened.iter_mut().find(|(name, _)| name == column) {
            Some((_, widened)) => *widened = data_type.to_owned(),
            None => self.widened.push((column.to_owned(), data_type.to_owned())),
        }
        if let Some(late) = self.late.iter_mut().find(|late| late.name == column) {
            late.data_type = data_type.to_owned();
        }
    }

    /// A column found after the first chunk, held by the tables made from
    /// the next on; read by a page once [`Chunks::show_late`] says so.
    pub fn add_late(&mut self, column: ColumnInfo) {
        self.late.push(column);
    }

    /// The columns found after the first chunk, with their types now.
    pub fn late(&self) -> &[ColumnInfo] {
        &self.late
    }

    /// Every late column found so far read by a page from now on, last,
    /// empty in the rows before it: once, at the load's end.
    pub fn show_late(&mut self) {
        self.shown = self.late.len();
    }

    /// The query for `rows`, in file order. Within a chunk table, `rowid` (or
    /// [`OwnNames::number`]) is the record's position in the chunk:
    /// `CREATE TABLE … AS` keeps insertion order, and DuckDB-Wasm runs one
    /// thread.
    pub fn page_sql(&self, rows: Range<u64>) -> String {
        let OwnNames { row, part, at, .. } = &self.names;
        let first = self
            .tables
            .partition_point(|(_, start, count, _)| start + count <= rows.start);
        let parts: Vec<(&str, Range<u64>, String)> = self.tables[first..]
            .iter()
            .take_while(|(_, start, ..)| *start < rows.end)
            .map(|(table, start, count, held)| {
                let from = rows.start.max(*start) - start;
                let to = rows.end.min(start + count) - start;
                (table.as_str(), from..to, self.projection(*held, *start))
            })
            .filter(|(_, range, _)| !range.is_empty())
            .collect();
        match parts.as_slice() {
            [] => match self.tables.first() {
                Some((table, .., held)) => {
                    let columns = self.projection(*held, 0);
                    format!("SELECT {columns} FROM {table} LIMIT 0")
                }
                None => crate::view_rows::NO_ROWS.into(),
            },
            [(table, range, columns)] => format!(
                "SELECT {columns} FROM {table} WHERE {row} >= {} AND {row} < {} ORDER BY {row}",
                range.start, range.end
            ),
            parts => {
                let selects: Vec<String> = parts
                    .iter()
                    .enumerate()
                    .map(|(index, (table, range, columns))| {
                        format!(
                            "SELECT {index} AS {part}, {row} AS {at}, {columns} FROM {table} \
                             WHERE {row} >= {} AND {row} < {}",
                            range.start, range.end
                        )
                    })
                    .collect();
                format!(
                    "SELECT * EXCLUDE ({part}, {at}) FROM ({}) ORDER BY {part}, {at}",
                    seiza_duckdb::sql::union_all(&selects)
                )
            }
        }
    }
}

impl Chunks {
    /// The file's columns as every read of a table holding `held` late
    /// columns, its first row the file's `start`, writes them: without the
    /// tables' own (the row number a file with its own `rowid` adds, a
    /// sheet's errors), the widened columns cast to the type they hold now,
    /// the late columns a page doesn't read yet left out, and those it
    /// reads that the table doesn't hold as NULLs of their type, last.
    fn projection(&self, held: usize, start: u64) -> String {
        let shown = &self.late[..self.shown];
        let hidden = &self.late[self.shown.min(held)..held];
        let mut excluded: Vec<String> = self.names.beside().map(str::to_owned).collect();
        excluded.extend(hidden.iter().map(|column| quote_identifier(&column.name)));
        let mut projection = "*".to_owned();
        if !excluded.is_empty() {
            projection.push_str(&format!(" EXCLUDE ({})", excluded.join(", ")));
        }
        let held_late = &self.late[..held.min(self.shown)];
        let read = |name: &str| {
            held_late.iter().any(|column| column.name == name)
                || !self.late.iter().any(|column| column.name == name)
        };
        let casts: Vec<String> = self
            .widened
            .iter()
            .filter(|(column, _)| read(column))
            .map(|(column, data_type)| {
                // The last one: a column with nothing in it yet takes a
                // type first, and may turn to text after.
                let respell = self
                    .respelled
                    .iter()
                    .rfind(|(name, _, until)| name == column && start < *until)
                    .map(|(_, respell, _)| *respell);
                let column = quote_identifier(column);
                let cast = format!("CAST({column} AS {data_type})");
                let read = match (respell, self.names.errors()) {
                    (Some(Respell::Words), _) => crate::jsonl::spelled_sql(&cast),
                    (Some(Respell::Empty), _) => format!("CAST(NULL AS {data_type})"),
                    (Some(Respell::Cells(field)), Some(errors)) => {
                        crate::xlsx::cell_text_sql(&column, field, errors)
                    }
                    (Some(Respell::Cells(_)) | None, _) => cast,
                };
                format!("{read} AS {column}")
            })
            .collect();
        if !casts.is_empty() {
            projection.push_str(&format!(" REPLACE ({})", casts.join(", ")));
        }
        for column in &shown[held.min(self.shown)..] {
            projection.push_str(&format!(
                ", CAST(NULL AS {}) AS {}",
                column.data_type,
                quote_identifier(&column.name)
            ));
        }
        projection
    }

    /// Rows `rows` of the file (every row for `None`), numbered across it
    /// as `crate::view_rows::ROW`: each chunk table that holds some of
    /// them, read by its own row numbers, so a range reads only its chunks.
    pub fn numbered_sql(&self, rows: Option<Range<u64>>) -> String {
        self.ranges_sql(std::slice::from_ref(&rows))
    }

    /// The rows of each of `windows` in one relation, as
    /// [`Chunks::numbered_sql`] writes one range's: a sample's
    /// (`crate::profile::sample_windows`).
    pub fn windows_sql(&self, windows: Vec<Range<u64>>) -> String {
        self.ranges_sql(&windows.into_iter().map(Some).collect::<Vec<_>>())
    }

    fn ranges_sql(&self, ranges: &[Option<Range<u64>>]) -> String {
        use crate::view_rows::ROW;

        let row = &self.names.row;
        let of_table = |rows: &Option<Range<u64>>| {
            let rows = rows.clone();
            self.tables
                .iter()
                .filter_map(move |(table, start, count, held)| {
                    let condition = match &rows {
                        None => String::new(),
                        Some(rows) => {
                            let from = rows.start.max(*start);
                            let to = rows.end.min(start + count);
                            if from >= to {
                                return None;
                            }
                            format!(
                                " WHERE {row} >= {} AND {row} < {}",
                                from - start,
                                to - start
                            )
                        }
                    };
                    Some(format!(
                        "SELECT {start} + {row} AS {ROW}, {} FROM {table}{condition}",
                        self.projection(*held, *start)
                    ))
                })
        };
        let parts: Vec<String> = ranges.iter().flat_map(of_table).collect();
        if parts.is_empty() {
            return match self.tables.first() {
                Some((table, .., held)) => format!(
                    "SELECT 0::BIGINT AS {ROW}, {} FROM {table} LIMIT 0",
                    self.projection(*held, 0)
                ),
                None => format!("SELECT NULL::BIGINT AS {ROW} LIMIT 0"),
            };
        }
        // A balanced union past a few chunks: a chain of 72 ran out of
        // stack in WebKit (`sql::union_all`).
        seiza_duckdb::sql::union_all(&parts)
    }
}

/// Reads a chunk's `CREATE TABLE … AS` answer: the rows the chunk held.
pub fn created_rows(result: &QueryResult) -> Result<u64, String> {
    count(result, column(result, "Count")?)
}

/// How much DuckDB may hold ([`HELD_SQL`]) before a load stops, for the load
/// alone: what views build is held to the peak's line (`crate::peak`), which
/// a file at its limit leaves 870 MiB under. About 4 GB of long prompts, or
/// 5.5 of embeddings (`docs/DECISIONS.md`, "Scope", 2026-12-29, "A file's
/// rows may take 2,048 MiB…"). `perf/jsonl-limits.ts` reads it from here.
pub const LOAD_LIMIT: u64 = 2048 << 20;

/// Whether a load can go on with DuckDB holding `memory` bytes.
pub fn check_held(memory: u64) -> Result<(), String> {
    if memory >= LOAD_LIMIT {
        return Err(format!(
            "the rows so far take {} of DuckDB's memory, Tycho's limit for a file it reads in",
            crate::dataset::format_bytes(memory)
        ));
    }
    Ok(())
}

/// A column a chunk widened: its name, the type it holds from that chunk
/// on, and why, as a CSV's guard says it.
#[derive(Debug, Clone, PartialEq)]
pub struct Widening {
    pub column: String,
    pub data_type: String,
    pub why: crate::read::Why,
    /// How the rows before it are read where a cast alone wouldn't do.
    pub respell: Option<Respell>,
}

/// How a widened column's earlier rows are read, where a cast to the type it
/// holds now would read them otherwise than the file has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Respell {
    /// A JSON Lines file's numbers turned to text, whose NaN and infinities
    /// the file wrote as words (`crate::jsonl::spelled_sql`).
    Words,
    /// A sheet's cells turned to text, `0` the column's field: each as its
    /// cell would be in a column of text, its errors' text among them
    /// (`crate::xlsx::cell_text_sql`).
    Cells(usize),
    /// Nothing but errors: the column held no value before it.
    Empty,
}

/// A chunk that's now a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub table: String,
    pub rows: u64,
    /// How much of the file is read so far, this chunk included, of
    /// [`Host::size`]: a compressed file's, in its compressed bytes.
    pub bytes_read: f64,
    /// No record follows it: the next [`Ingest::next`] says how the file
    /// ended, `None` where it's whole.
    pub last: bool,
    /// The chunk's time, as its reader counts it ([`Created::ms`]).
    pub ms: f64,
    /// Columns this chunk widened.
    pub widened: Vec<Widening>,
    /// Columns this chunk found that the file's columns didn't have (a
    /// JSON Lines file's late keys), each with its type, in order.
    pub late: Vec<ColumnInfo>,
    /// DuckDB's memory once it's in, in bytes.
    pub memory: u64,
}

impl Chunks {
    /// `chunk` in: its late columns, then its widened ones (a first chunk's
    /// are its type from the start: no table before it to cast), then its
    /// table.
    pub fn take(&mut self, chunk: &Chunk) {
        for late in &chunk.late {
            self.add_late(late.clone());
        }
        if !self.tables.is_empty() {
            for widened in &chunk.widened {
                self.widen_to(&widened.column, &widened.data_type);
                if let Some(respell) = widened.respell {
                    let respelled = (widened.column.clone(), respell, self.rows);
                    self.respelled.push(respelled);
                }
            }
        }
        self.push(chunk.table.clone(), chunk.rows);
        self.set_memory(chunk.memory);
    }
}

/// Where a file's bytes end, and how.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ending {
    pub at: f64,
    pub how: Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Whole,
    /// A compressed file read to its end, whose last checksum isn't its
    /// contents': every row is in, and some may be wrong.
    WrongChecksum,
    Cut(Cut),
}

impl Ended {
    pub fn is_cut(self) -> bool {
        matches!(self, Self::Cut(_))
    }

    /// Whether the file ends so however often it's read: it's its own bytes
    /// that end, not what reads them (a sheet's worker the browser ended).
    pub fn repeats(self) -> bool {
        self != Self::Cut(Cut::Sheet(crate::xlsx::Refused::Gone))
    }
}

/// What ended a compressed file's bytes, or a sheet's, before its end: the whole records
/// before it are kept, and one it cuts through never reaches DuckDB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    Damaged(Damage),
    /// More than [`crate::limits::MAX_COPIED_BYTES`], unzipped.
    TooLarge,
    /// A sheet of a workbook, damaged partway or its reader gone.
    Sheet(crate::xlsx::Refused),
}

impl Cut {
    /// The file's note for a load that stopped here, after `rows` rows.
    pub fn stopped(self, rows: u64) -> String {
        let why = match self {
            Self::Damaged(Damage::CutShort) => {
                "the compressed file ends early. It may not have been downloaded whole.".to_owned()
            }
            Self::Damaged(Damage::Broken) => {
                "the compressed file is damaged from there. The rows before it are shown."
                    .to_owned()
            }
            Self::Damaged(Damage::Checksum) => {
                "a checksum partway through the compressed file doesn't match its contents. \
                 Some of these rows may be wrong, and the rest aren't read."
                    .to_owned()
            }
            Self::Damaged(Damage::NotGzip) => {
                "the file goes on with bytes that aren't gzip. Rows may be missing.".to_owned()
            }
            Self::TooLarge => format!(
                "the file unzips to more than {}, the most Tycho loads. The rows before it are shown.",
                crate::limits::max_copied()
            ),
            Self::Sheet(why) => crate::xlsx::stopped_words(why).to_owned(),
        };
        format!("{STOPPED}{}: {why}", crate::dataset::format_count(rows))
    }

    /// The first screen's refusal of `name`, cut before a whole record.
    pub fn refusal(self, name: &str) -> String {
        match self {
            Self::Damaged(Damage::CutShort) => crate::files::cut_short_refusal(name),
            Self::Damaged(Damage::Broken | Damage::Checksum) => {
                format!("{name} is damaged before the end of its first row.")
            }
            Self::Damaged(Damage::NotGzip) => format!(
                "{name} goes on with bytes that aren't gzip before the end of its first row."
            ),
            Self::TooLarge => unending_refusal(name, "a row"),
            Self::Sheet(why) => why.words(name),
        }
    }
}

/// What a load that ended by itself says of its end, where that isn't the
/// whole file as it should be: the notice, and the log's entry, its head and
/// its reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndSaid {
    pub notice: String,
    pub head: String,
    pub reply: String,
}

/// A stop's, its `note` the file's menu's: "Stopped reading after row N:
/// why".
pub fn stop_said(note: String) -> EndSaid {
    let (head, why) = note.split_once(": ").unwrap_or((&note, ""));
    EndSaid {
        head: head.to_owned(),
        reply: crate::recovery::words::capitalized(why),
        notice: note,
    }
}

/// A compressed file's of `rows` rows, read to its end, whose checksum
/// there isn't its contents' ([`Ended::WrongChecksum`]).
pub fn wrong_checksum_said(rows: u64) -> EndSaid {
    let count = crate::dataset::format_count(rows);
    let (read, were, may) = match rows {
        0 => (
            "Read the whole file".to_owned(),
            "It was read whole, and has no rows.".to_owned(),
            "",
        ),
        1 => (
            "Read its 1 row".to_owned(),
            "Its 1 row was read. It may be wrong.".to_owned(),
            " That row may be wrong.",
        ),
        _ => (
            format!("Read all {count} rows"),
            format!("All {count} rows were read. Some of them may be wrong."),
            " Some of these rows may be wrong.",
        ),
    };
    EndSaid {
        notice: format!("{read}, but the file's checksum doesn't match its contents.{may}"),
        head: "The file's checksum doesn't match".into(),
        reply: were,
    }
}

/// Why a load ended before its file did, the rows before it kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Early {
    /// Every record before the file's own cut is in: a read again ends
    /// there too.
    Cut,
    /// Its rows fill the memory they may have.
    Full,
    /// What comes next can't be read, or can't be shown.
    Unread,
}

/// A part of a compressed file the browser had no memory to hand over.
const NOT_HELD: &str = "the browser couldn't hold a part of it";

/// Whether `message`, a load's error, says memory ran out: as DuckDB says
/// it, as the reason of a note ([`STOPPED`], [`LOST`]), or [`NOT_HELD`].
/// DuckDB says it as its own class of error, or inside a commit's, a fatal
/// one, or a checkpoint's that ended its database, and then every
/// statement's over that database ([`ended_database`]). Those quote none of
/// the file's text, which any other may, so no other is looked into.
pub fn out_of_memory(message: &str) -> bool {
    let why = reason(message);
    why.starts_with(NOT_HELD) || why.starts_with(LOST) || duckdb_out_of_memory(why)
}

/// `message`, a load's error, without the note it may be the reason of: a
/// reader words DuckDB's error as a note, [`SHOWN`] at its end, before the
/// load knows whether its rows are left.
fn reason(message: &str) -> &str {
    let why = message
        .strip_prefix(STOPPED)
        .and_then(|note| note.split_once(": "))
        .map_or(message, |(_, why)| why);
    why.strip_suffix(SHOWN).map_or(why, str::trim_end)
}

/// Whether `why` says DuckDB's own memory ran out, not the browser's.
pub(crate) fn duckdb_out_of_memory(why: &str) -> bool {
    const INSIDE: [&str; 2] = ["FATAL Error: ", "TransactionContext Error: "];
    const SAID: [&str; 6] = [
        "could not allocate block",
        // The spill's cap (`crate::peak::SPILL_CAP`).
        "failed to offload data block",
        "failed to pin block",
        "ailed to allocate",
        "Allocation failure",
        "Out of Memory",
    ];
    why.starts_with("Out of Memory Error")
        || ((INSIDE.iter().any(|class| why.starts_with(class)) || ended_database(why))
            && SAID.iter().any(|said| why.contains(said)))
}

/// Whether `why`, DuckDB's error, says a database is gone, and every table
/// in it, the engine still answering: a checkpoint's own that failed, or any
/// statement's over that database since.
pub(crate) fn ended_database(why: &str) -> bool {
    why.starts_with("IO Error: Checkpoint failed for database ")
        && why.contains("The database has been invalidated")
        || why.starts_with("IO Error: Database ")
            && why.contains("has been invalidated because checkpointing failed")
}

/// Why a load whose tables' database ended for want of memory stopped.
const LOST: &str = "DuckDB ran out of memory storing the rows";

/// The note of a load whose tables' database ended with `message`, `rows` of
/// the file read: the note whole, since none of them are left to show.
fn lost_note(rows: u64, message: &str) -> String {
    let why = reason(message);
    let why = if duckdb_out_of_memory(why) {
        LOST
    } else {
        why.lines().next().unwrap_or(why).trim_end_matches('.')
    };
    format!(
        "{STOPPED}{}: {why}, and none of them are kept.",
        crate::dataset::format_count(rows)
    )
}

/// How a stopped load's note starts, the rows it kept after it: a message
/// that starts so is the note whole, any other its reason.
pub const STOPPED: &str = "Stopped reading after row ";

/// How it ends, where the rows it kept are all there is to say.
pub const SHOWN: &str = "The rows before it are shown.";

/// The most a compressed file is unzipped past a chunk's start to find
/// where the chunk ends, all of it held in the tab: twice what DuckDB reads
/// as one JSON object (`docs/DECISIONS.md`, "Files and CSV", 2026-12-22).
pub const MOST_HELD: u64 = 64 << 20;

/// The note of a load whose next record, `what` ("a line"), has no end
/// within [`MOST_HELD`].
fn unending_stopped(what: &str, rows: u64) -> String {
    format!(
        "{STOPPED}{}: {what} after it runs on past {}. {SHOWN}",
        crate::dataset::format_count(rows),
        crate::dataset::format_bytes(MOST_HELD)
    )
}

/// The same of a file's first record: the first screen's refusal.
fn unending_refusal(name: &str, what: &str) -> String {
    format!(
        "{name} starts with {what} that runs on past {}, the most Tycho unzips to find its end.",
        crate::dataset::format_bytes(MOST_HELD)
    )
}

/// What's known of a compressed file as its load goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unzipped {
    /// How much it has unzipped to: the whole of it once it's read.
    pub bytes: f64,
    /// Zeros follow a compressed part of it, which DuckDB's own reader
    /// refuses: the copied SQL says so.
    pub zeros: bool,
}

impl Unzipped {
    /// Its row in the facts of how the file was read, once its load has
    /// ended: whole, or `stopped`.
    pub fn fact(self, stopped: bool) -> crate::read::Fact {
        let size = crate::remote::mb(self.bytes as u64);
        crate::read::Fact {
            label: "Compressed with gzip".into(),
            value: if stopped {
                format!("{size} unzipped before it stopped")
            } else {
                format!("{size} unzipped")
            },
        }
    }
}

/// What a load reads its file through and sends its statements to: the
/// web build's engine and `File` ([`Browser`]), or a test's. Every place in
/// the file is in the bytes its records are written in: a compressed
/// file's, unzipped. What isn't is [`Host::size`] and [`Host::spent`], what
/// the visitor is shown.
pub trait Host {
    /// The file's size on disk, in bytes, which progress counts to.
    fn size(&self) -> f64;
    /// How much of `size` holds the file's bytes up to `at`.
    fn spent(&self, at: f64) -> f64 {
        at
    }
    /// Where the file ends, once that's known: a compressed file's is only
    /// once it's met.
    fn ending(&self) -> Option<Ending> {
        Some(Ending {
            at: self.size(),
            how: Ended::Whole,
        })
    }
    /// The page's clock, in ms.
    fn now(&self) -> f64;
    /// Whether the load was stopped: nothing more is sent.
    fn stopped(&self) -> bool;
    /// The most past a chunk's start its end is looked for.
    fn most(&self) -> f64 {
        f64::INFINITY
    }
    /// Reads on until the file is known to hold a byte past `to`, or to end
    /// by it: then where.
    fn reach(&self, to: f64) -> impl Future<Output = Result<Option<Ending>, EngineError>> {
        let ending = self.ending().filter(|ending| ending.at <= to);
        async move { Ok(ending) }
    }
    /// Bytes `start..end` of the file, [`Host::reach`]ed.
    fn read(&self, start: f64, end: f64) -> impl Future<Output = Result<Vec<u8>, EngineError>>;
    /// Bytes `start..end` registered with DuckDB as `name`.
    fn register(
        &self,
        name: &str,
        start: f64,
        end: f64,
    ) -> impl Future<Output = Result<(), EngineError>>;
    /// DuckDB is done with `name`. A file's slice holds no bytes, so its
    /// name is left registered; an unzipped chunk's are dropped with it.
    fn unregister(&self, _name: &str) -> impl Future<Output = ()> {
        async {}
    }
    /// Nothing before `at` is read again.
    fn let_go(&self, _at: f64) {}
    /// What's known of a compressed file; none of any other.
    fn unzipped(&self) -> Option<Unzipped> {
        None
    }
    /// `sql`'s answer: refused as `Cancelled` once stopped, and cancelled
    /// by the stop while it runs.
    fn query(&self, sql: &str) -> impl Future<Output = Result<QueryResult, EngineError>>;
}

/// Where a chunk ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChunkEnd {
    /// At `at`, where a record does. `last`: no whole record follows, so
    /// `at` is the file's end, or, where the file is cut ([`Cut`]), the end
    /// of its last whole record: the chunk's own start where none is.
    At { at: f64, last: bool },
    /// No record ends within [`Host::most`] of its start; `read`, how far
    /// it was looked for.
    Never { read: f64 },
}

impl ChunkEnd {
    /// Why the file named `name` can't be opened with a first chunk from
    /// `start` to here: it's cut before a whole record, or its first one,
    /// `what`, never ends.
    pub fn refusal<H: Host>(self, host: &H, start: f64, name: &str, what: &str) -> Option<String> {
        match self {
            Self::Never { .. } => Some(unending_refusal(name, what)),
            Self::At { at, .. } if at <= start => match host.ending()?.how {
                Ended::Cut(cut) => Some(cut.refusal(name)),
                Ended::Whole | Ended::WrongChecksum => None,
            },
            Self::At { .. } => None,
        }
    }
}

/// Where a format's chunks end, read from the file: copied out of its
/// reader, so the next chunk's end is found while DuckDB reads this one.
pub trait Scan {
    /// What a record is, where one never ends: "a line".
    const RECORD: &'static str;

    /// The end of the last whole record between `start` (where one
    /// starts) and `target`; past `target` where none ends by it (a record
    /// longer than a chunk); the file's own end at its end.
    fn end<H: Host>(
        &self,
        host: &H,
        start: f64,
        target: f64,
    ) -> impl Future<Output = Result<ChunkEnd, EngineError>>;
}

/// A chunk being made: its table, its registered bytes, its place.
#[derive(Debug, Clone, Copy)]
pub struct Making<'a> {
    pub table: &'a str,
    pub file: &'a str,
    pub index: u64,
    /// The file's rows before it.
    pub rows_before: u64,
    /// What the chunk tables are paged by and name of their own.
    pub own: &'a OwnNames,
}

/// What a reader's [`Reader::create`] made of a chunk.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Created {
    pub rows: u64,
    /// The chunk's time, which the sizer aims at [`Sizer::TARGET_MS`].
    pub ms: f64,
    pub widened: Vec<Widening>,
    pub late: Vec<ColumnInfo>,
}

/// A chunk made, for [`Reader::after`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Made {
    pub index: u64,
    pub start: f64,
    pub end: f64,
    pub rows: u64,
}

/// A format's reading of its chunks: what [`Ingest`] sends for each.
pub trait Reader {
    type Scan: Scan;

    /// What finds where its chunks end.
    fn scan(&self) -> Self::Scan;

    /// Chunk `index` of open `open`: the name its bytes are registered
    /// under. Ours, never the file's (a reader would glob it).
    fn chunk_file(&self, open: u64, index: u64) -> String;

    /// The file's columns as its chunk tables hold them now.
    fn columns(&self) -> Vec<ColumnInfo>;

    /// The names its chunk tables give columns of their own.
    fn own_names(&self) -> OwnNames {
        OwnNames::of(&self.columns())
    }

    /// Copies `chunk` into its table, sent again as a column widens (a
    /// failed `CREATE TABLE` leaves nothing behind). Its error is the
    /// load's, in words.
    fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> impl Future<Output = Result<Created, EngineError>>;

    /// After a chunk is in: a CSV's first chunk of no rows checked, and the
    /// tables checkpointed as often as the format asks ([`checkpoint`]).
    fn after<H: Host>(
        &mut self,
        host: &H,
        made: Made,
    ) -> impl Future<Output = Result<(), EngineError>>;
}

/// Compacts the chunk tables, sent as a load goes: DuckDB compacts them when
/// it chooses, and on long text that was one chunk of 5 s, in either format.
/// How often is the format's ([`Reader::after`]): a JSON Lines file's after
/// every chunk, a CSV's after every few (`docs/DECISIONS.md`, "Files and
/// CSV", 2026-12-20 and 2026-12-25). And once more as the load ends
/// ([`Ingest::settle`]), since a table is uncompressed until a checkpoint.
pub const CHECKPOINT_SQL: &str = "CHECKPOINT tycho_csv";

/// How many times [`checkpoint`] sends it while a write in flight refuses
/// it, as a view's build does (`crate::view_rows::checkpoint`).
pub const CHECKPOINT_TRIES: usize = 3;

/// Sends [`CHECKPOINT_SQL`] through `send` until it's taken, tried again
/// while a write in flight refuses it (another view's `DROP`), at most
/// [`CHECKPOINT_TRIES`] times. Answers why it wasn't taken. Mid-load the
/// load goes on whatever that is: the next chunk's checkpoint writes what
/// this one couldn't, or its query meets the same end.
pub async fn checkpoint<F, A>(mut send: F) -> Result<(), EngineError>
where
    F: FnMut(&'static str) -> A,
    A: Future<Output = Result<(), EngineError>>,
{
    let mut tries = 0;
    loop {
        tries += 1;
        match send(CHECKPOINT_SQL).await {
            Err(EngineError::Engine(message))
                if tries < CHECKPOINT_TRIES && message.contains("other write transactions") => {}
            answer => return answer,
        }
    }
}

/// Whether `error`, a checkpoint's or any statement's of a load, says the
/// chunk tables' database has ended, and every table with it.
fn ended_by(error: &EngineError) -> bool {
    match error {
        EngineError::Stopped(_) => true,
        EngineError::Engine(message) => {
            let why = reason(message);
            why.starts_with("FATAL Error") || ended_database(why)
        }
        EngineError::Cancelled | EngineError::Decode(_) => false,
    }
}

/// Where the first chunk is, found and registered by the format's start.
#[derive(Debug, Clone, PartialEq)]
pub struct First {
    pub start: f64,
    pub end: ChunkEnd,
    /// The name its bytes are registered under.
    pub file: String,
}

/// Copies a file into chunk tables, one chunk per [`Ingest::next`], as
/// `reader` reads each.
pub struct Ingest<H, R> {
    host: H,
    reader: R,
    open: u64,
    /// Where the next chunk starts, and where it ends once found (the
    /// next chunk's end is found while DuckDB reads the current one).
    start: f64,
    end: Option<ChunkEnd>,
    /// The last chunk is made: only how the file ended is left to say.
    over: bool,
    /// Its limit stopped it ([`check_held`]).
    full: bool,
    /// A checkpoint ended its tables' database, the rows with it
    /// ([`Ingest::lose`]): no end the file met is said then.
    lost: bool,
    /// DuckDB's memory, in bytes, as last read.
    held: u64,
    /// The next chunk's name, when it's registered already (chunk 0).
    registered: Option<String>,
    index: u64,
    /// The file's rows so far.
    rows: u64,
    sizer: Sizer,
    /// What the chunk tables are paged by, and a page read's own names.
    names: OwnNames,
}

impl<H: Host, R: Reader> Ingest<H, R> {
    /// The load of open `open` from its `first` chunk on, its tables'
    /// own names given by the reader's columns.
    pub fn new(host: H, reader: R, open: u64, first: First) -> Self {
        let names = reader.own_names();
        Self {
            host,
            reader,
            open,
            start: first.start,
            end: Some(first.end),
            over: false,
            full: false,
            lost: false,
            held: 0,
            registered: Some(first.file),
            index: 0,
            rows: 0,
            sizer: Sizer::new(),
            names,
        }
    }

    pub fn reader(&self) -> &R {
        &self.reader
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    /// The file's columns as its chunk tables hold them now.
    pub fn columns(&self) -> Vec<ColumnInfo> {
        self.reader.columns()
    }

    /// What the chunk tables are paged by, for [`Chunks::new`].
    pub fn own_names(&self) -> OwnNames {
        self.names.clone()
    }

    pub fn size(&self) -> f64 {
        self.host.size()
    }

    /// What's known of a compressed file so far; none of any other.
    pub fn unzipped(&self) -> Option<Unzipped> {
        self.host.unzipped()
    }

    /// What cut the file short, once its end is met.
    pub fn cut(&self) -> Option<Cut> {
        match self.host.ending()?.how {
            Ended::Cut(cut) => Some(cut),
            Ended::Whole | Ended::WrongChecksum => None,
        }
    }

    /// How the file ended, once every record before its end is in: a load
    /// that met it ends there, and so, however often it's read
    /// ([`Ended::repeats`] but for one end). None of one
    /// that stopped before then (at its limit), its end met or not, and
    /// of one whose rows were lost as it ended.
    pub fn met_end(&self) -> Option<Ended> {
        let ending = self.host.ending().filter(|_| self.over && !self.lost)?;
        Some(ending.how)
    }

    /// Why the load ended early, [`Ingest::next`] having answered `error`.
    pub fn early(&self, error: &EngineError) -> Early {
        if self
            .met_end()
            .is_some_and(|met| met.is_cut() && met.repeats())
        {
            Early::Cut
        } else if self.full || out_of_memory(&error.to_string()) {
            Early::Full
        } else {
            Early::Unread
        }
    }

    /// DuckDB's memory as the load last read it: once it ends, its tables
    /// settled, what they hold.
    pub fn held(&self) -> u64 {
        self.held
    }

    /// Makes the next chunk's table. `None` once the whole file is in; a
    /// file cut short ends in why, its rows before it in. Either way, the
    /// tables are settled before it's said ([`Ingest::settle`]), and a
    /// checkpoint that ends their database is why instead. One sent as the
    /// load went, whose answer the reader dropped, is heard at the next
    /// statement over that database.
    pub async fn next(&mut self) -> Option<Result<Chunk, EngineError>> {
        let next = self.advance().await;
        match &next {
            Some(Ok(_)) => {}
            Some(Err(error)) if ended_by(error) => {
                let error = error.clone();
                return Some(Err(self.lose(error)));
            }
            // DuckDB itself is out of memory: a checkpoint that fails for
            // it ends the database, and the rows kept with it.
            Some(Err(error)) if !self.full && duckdb_out_of_memory(reason(&error.to_string())) => {}
            _ => {
                if let Err(error) = self.settle().await {
                    return Some(Err(error));
                }
            }
        }
        next
    }

    /// The load's last checkpoint, however it ended: a format that sends
    /// one only every few chunks leaves its last ones uncompressed. For a
    /// caller that stops asking before [`Ingest::next`] says the end. Fails
    /// only where it ended the database, and the rows kept with it.
    pub async fn settle(&mut self) -> Result<(), EngineError> {
        if self.index == 0 {
            return Ok(());
        }
        match self.compact().await {
            Err(error) if ended_by(&error) => return Err(self.lose(error)),
            _ => {}
        }
        // A reading that fails leaves the last one: over, never under.
        if let Ok(held) = self.memory().await {
            self.held = held;
        }
        Ok(())
    }

    /// `error` ended the tables' database ([`ended_by`]): the load's rows are
    /// gone, and it answers so. A first chunk's is the open's failure, and
    /// the engine's own stop the recovery's, each in its own words.
    fn lose(&mut self, error: EngineError) -> EngineError {
        self.lost = true;
        match error {
            EngineError::Engine(message) if self.index > 0 => {
                EngineError::Engine(lost_note(self.rows, &message))
            }
            error => error,
        }
    }

    async fn compact(&self) -> Result<(), EngineError> {
        checkpoint(|sql| async move { self.host.query(sql).await.map(drop) }).await
    }

    /// The memory DuckDB holds, in bytes.
    async fn memory(&self) -> Result<u64, EngineError> {
        let answer = self.host.query(HELD_SQL).await?;
        let bytes = column(&answer, "bytes").map_err(EngineError::Engine)?;
        count(&answer, bytes).map_err(EngineError::Engine)
    }

    async fn advance(&mut self) -> Option<Result<Chunk, EngineError>> {
        if self.over {
            return self.ended();
        }
        let end = match self.end.take() {
            Some(end) => end,
            None => {
                let target = self.start + self.sizer.next() as f64;
                let scan = self.reader.scan();
                match scan.end(&self.host, self.start, target).await {
                    Ok(end) => end,
                    Err(error) => return Some(Err(error)),
                }
            }
        };
        match end {
            ChunkEnd::At { at, last } if last && at <= self.start && self.index > 0 => {
                self.over = true;
                self.ended()
            }
            ChunkEnd::At { at, last } => Some(self.make_chunk(at, last).await),
            ChunkEnd::Never { .. } => Some(Err(EngineError::Engine(unending_stopped(
                <R::Scan as Scan>::RECORD,
                self.rows,
            )))),
        }
    }

    /// How the file ended, every whole record of it in a table.
    fn ended(&self) -> Option<Result<Chunk, EngineError>> {
        self.cut()
            .map(|cut| Err(EngineError::Engine(cut.stopped(self.rows))))
    }

    async fn make_chunk(&mut self, end: f64, last: bool) -> Result<Chunk, EngineError> {
        let failed = |error: String| EngineError::Engine(error);
        let (start, index) = (self.start, self.index);
        let file = match self.registered.take() {
            Some(file) => file,
            None => {
                let file = self.reader.chunk_file(self.open, index);
                self.host.register(&file, start, end).await?;
                file
            }
        };
        let table = table(self.open, index);
        let made = self.fill(&table, &file, end, last).await;
        // Its table is made, or won't be.
        self.host.unregister(&file).await;
        let (created, next_end) = made?;
        self.host.let_go(end);
        let bytes = (end - start) as u64;
        let mut memory = self.memory().await?;
        // Its last tables may be uncompressed still: what they hold once
        // compressed is what the limit is for.
        if memory >= LOAD_LIMIT {
            if let Err(error) = self.compact().await
                && ended_by(&error)
            {
                return Err(error);
            }
            memory = self.memory().await?;
        }
        self.held = memory;
        if let Err(why) = check_held(memory) {
            self.full = true;
            return Err(failed(why));
        }
        self.sizer.record(bytes, created.ms);
        self.start = end;
        self.end = next_end;
        self.index += 1;
        self.rows += created.rows;
        // Last too where all that follows is a record the file's cut tears.
        self.over = last || matches!(next_end, Some(ChunkEnd::At { at, last: true }) if at <= end);
        let read = match self.host.ending() {
            Some(ending) if self.over => ending.at,
            _ => end,
        };
        Ok(Chunk {
            table,
            rows: created.rows,
            bytes_read: self.host.spent(read),
            last: self.over,
            ms: created.ms,
            widened: created.widened,
            late: created.late,
            memory,
        })
    }

    /// Copies the chunk from its start to `end`, registered as `file`, into
    /// `table`, and finds where the one after it ends (none after the
    /// `last`).
    async fn fill(
        &mut self,
        table: &str,
        file: &str,
        end: f64,
        last: bool,
    ) -> Result<(Created, Option<ChunkEnd>), EngineError> {
        let scan = self.reader.scan();
        let target = end + self.sizer.next() as f64;
        let (host, reader, index) = (&self.host, &mut self.reader, self.index);
        let created = reader.create(
            host,
            Making {
                table,
                file,
                index,
                rows_before: self.rows,
                own: &self.names,
            },
        );
        // While DuckDB reads this chunk, find where the next one ends. Both
        // are awaited, so a failed scan doesn't abandon the query (it's
        // found again, and reported, at the next chunk).
        let scanning = async {
            if last {
                None
            } else {
                scan.end(host, end, target).await.ok()
            }
        };
        let (created, next_end) = futures::future::join(created, scanning).await;
        let created = created?;
        let made = Made {
            index,
            start: self.start,
            end,
            rows: created.rows,
        };
        self.reader.after(&self.host, made).await?;
        Ok((created, next_end))
    }
}

/// How much of the file a scanner reads at a time. Each read is an
/// `await`, so frames draw between them. 256 and 64 KiB didn't change a
/// fling during the load, and slowed it.
pub const WINDOW: f64 = (1 << 20) as f64;

#[cfg(target_family = "wasm")]
pub use web::{Browser, Stop};

#[cfg(target_family = "wasm")]
mod web {
    use std::cell::{Cell, RefCell};
    use std::rc::{Rc, Weak};

    use wasm_bindgen::JsValue;
    use wasm_bindgen_futures::JsFuture;

    use super::*;
    use crate::xlsx::{self, Book};
    use seiza_duckdb::{Engine, FileSource, RequestId};

    /// Stops an ingest: its next query isn't sent, and the one DuckDB is
    /// running for it is cancelled. The task running the ingest drops its
    /// tables once that query has answered (a table being created can't be
    /// dropped under it).
    #[derive(Clone, Default)]
    pub struct Stop {
        stopped: Rc<Cell<bool>>,
        current: Rc<Cell<Option<RequestId>>>,
        /// The worker a sheet is read in, ended with it: the load may be
        /// waiting on its next rows.
        book: Rc<RefCell<Weak<Book>>>,
    }

    impl Stop {
        /// The load reads a sheet of `book`.
        fn reads(&self, book: &Rc<Book>) {
            *self.book.borrow_mut() = Rc::downgrade(book);
        }

        pub fn stop(&self, engine: &Engine) {
            self.stopped.set(true);
            if let Some(book) = self.book.borrow().upgrade() {
                book.end();
            }
            if let Some(request) = self.current.take() {
                engine.cancel(request);
            }
        }

        pub fn stopped(&self) -> bool {
            self.stopped.get()
        }

        fn check(&self) -> Result<(), EngineError> {
            if self.stopped() {
                Err(EngineError::Cancelled)
            } else {
                Ok(())
            }
        }
    }

    /// The web build's host: the visitor's file as it is, unzipped, or a
    /// sheet of it as its reader hands it over.
    #[derive(Clone)]
    pub enum Browser {
        Plain(Direct),
        Zipped(Zipped<Direct>),
        Sheet(xlsx::Rows<Direct, Rc<Book>>),
    }

    impl Browser {
        /// The host of `file`, unzipped where its first two bytes say it's
        /// gzip, whatever its name. A file that can't be read here says so
        /// at the load's own first read.
        pub async fn of(engine: Engine, file: web_sys::File, stop: Stop) -> Self {
            let head = crate::files::read(&file, 0.0, 2.0).await;
            let direct = Direct { engine, file, stop };
            if head.is_ok_and(|head| head == crate::gzip::MAGIC) {
                Self::Zipped(Zipped::new(direct))
            } else {
                Self::Plain(direct)
            }
        }

        /// The host of a sheet of `file`, read by `book`.
        pub fn sheet(engine: Engine, file: web_sys::File, stop: Stop, book: Book) -> Self {
            let book = Rc::new(book);
            stop.reads(&book);
            let direct = Direct { engine, file, stop };
            Self::Sheet(xlsx::Rows::new(direct, book))
        }

        fn direct(&self) -> &Direct {
            match self {
                Self::Plain(direct) => direct,
                Self::Zipped(zipped) => zipped.inner(),
                Self::Sheet(rows) => rows.inner(),
            }
        }
    }

    impl Host for Browser {
        fn size(&self) -> f64 {
            self.direct().size()
        }

        fn spent(&self, at: f64) -> f64 {
            match self {
                Self::Plain(direct) => direct.spent(at),
                Self::Zipped(zipped) => zipped.spent(at),
                Self::Sheet(rows) => rows.spent(at),
            }
        }

        fn ending(&self) -> Option<Ending> {
            match self {
                Self::Plain(direct) => direct.ending(),
                Self::Zipped(zipped) => zipped.ending(),
                Self::Sheet(rows) => rows.ending(),
            }
        }

        fn now(&self) -> f64 {
            self.direct().now()
        }

        fn stopped(&self) -> bool {
            self.direct().stopped()
        }

        fn most(&self) -> f64 {
            match self {
                Self::Plain(direct) => direct.most(),
                Self::Zipped(zipped) => zipped.most(),
                Self::Sheet(rows) => rows.most(),
            }
        }

        async fn reach(&self, to: f64) -> Result<Option<Ending>, EngineError> {
            match self {
                Self::Plain(direct) => direct.reach(to).await,
                Self::Zipped(zipped) => zipped.reach(to).await,
                Self::Sheet(rows) => rows.reach(to).await,
            }
        }

        async fn read(&self, start: f64, end: f64) -> Result<Vec<u8>, EngineError> {
            match self {
                Self::Plain(direct) => direct.read(start, end).await,
                Self::Zipped(zipped) => zipped.read(start, end).await,
                Self::Sheet(rows) => rows.read(start, end).await,
            }
        }

        async fn register(&self, name: &str, start: f64, end: f64) -> Result<(), EngineError> {
            match self {
                Self::Plain(direct) => direct.register(name, start, end).await,
                Self::Zipped(zipped) => zipped.register(name, start, end).await,
                Self::Sheet(rows) => rows.register(name, start, end).await,
            }
        }

        async fn unregister(&self, name: &str) {
            match self {
                Self::Plain(direct) => direct.unregister(name).await,
                Self::Zipped(zipped) => zipped.unregister(name).await,
                Self::Sheet(rows) => rows.unregister(name).await,
            }
        }

        fn let_go(&self, at: f64) {
            match self {
                Self::Plain(direct) => direct.let_go(at),
                Self::Zipped(zipped) => zipped.let_go(at),
                Self::Sheet(rows) => rows.let_go(at),
            }
        }

        fn unzipped(&self) -> Option<Unzipped> {
            match self {
                Self::Plain(direct) => direct.unzipped(),
                Self::Zipped(zipped) => zipped.unzipped(),
                Self::Sheet(rows) => rows.unzipped(),
            }
        }

        fn query(&self, sql: &str) -> impl Future<Output = Result<QueryResult, EngineError>> {
            self.direct().query(sql)
        }
    }

    /// The engine, the visitor's `File`, its bytes as they are on disk, and
    /// the load's [`Stop`].
    #[derive(Clone)]
    pub struct Direct {
        engine: Engine,
        file: web_sys::File,
        stop: Stop,
    }

    impl Holder for Direct {
        type Piece = web_sys::File;

        fn piece(&self, name: &str, bytes: &[u8]) -> Result<web_sys::File, EngineError> {
            // Copied out of the wasm's memory: DuckDB's worker reads it.
            let bytes = js_sys::Uint8Array::from(bytes);
            web_sys::File::new_with_u8_array_sequence(&js_sys::Array::of1(&bytes), name)
                .map_err(|_| EngineError::Engine(NOT_HELD.into()))
        }

        async fn register_piece(
            &self,
            name: &str,
            piece: web_sys::File,
        ) -> Result<(), EngineError> {
            self.engine
                .register_file(name, FileSource::File(piece))
                .await
                .map(drop)
        }

        async fn pause(&self) {
            // Nothing is drawn in a tab that's hidden, and each wait there
            // is a second: its timers are the browser's to hold back, and
            // GPUI wakes a task by one.
            let hidden = web_sys::window()
                .and_then(|window| window.document())
                .is_some_and(|document| document.hidden());
            if !hidden {
                next_task().await;
            }
        }

        /// Sent now, stopped or not. An engine that's gone holds no name.
        fn drop_name(&self, name: &str) -> impl Future<Output = ()> {
            let dropped = self.engine.drop_file(name);
            async move { drop(dropped.await) }
        }
    }

    impl xlsx::Parts for Direct {
        type Part = js_sys::Uint8Array;

        async fn register_parts(
            &self,
            name: &str,
            parts: &[js_sys::Uint8Array],
        ) -> Result<(), EngineError> {
            self.stop.check()?;
            let parts: js_sys::Array = parts.iter().collect();
            let file = web_sys::File::new_with_u8_array_sequence(&parts, name)
                .map_err(|_| EngineError::Engine(NOT_HELD.into()))?;
            self.register_piece(name, file).await
        }

        fn drop_parts(&self, name: &str) -> impl Future<Output = ()> {
            self.drop_name(name)
        }
    }

    impl Host for Direct {
        fn size(&self) -> f64 {
            self.file.size()
        }

        fn now(&self) -> f64 {
            seiza::marks::now()
        }

        fn stopped(&self) -> bool {
            self.stop.stopped()
        }

        async fn read(&self, start: f64, end: f64) -> Result<Vec<u8>, EngineError> {
            self.stop.check()?;
            crate::files::read(&self.file, start, end)
                .await
                .map_err(EngineError::Engine)
        }

        async fn register(&self, name: &str, start: f64, end: f64) -> Result<(), EngineError> {
            self.stop.check()?;
            let slice = slice(&self.file, start, end, name)?;
            self.engine
                .register_file(name, FileSource::File(slice))
                .await
                .map(drop)
        }

        /// Sent now, unless stopped, its id kept until it answers for
        /// [`Stop::stop`] to cancel.
        fn query(&self, sql: &str) -> impl Future<Output = Result<QueryResult, EngineError>> {
            let sent = self.stop.check().map(|()| {
                let (id, result) = self.engine.query(sql);
                self.stop.current.set(Some(id));
                (id, result, self.stop.current.clone())
            });
            async move {
                let (id, result, current) = sent?;
                let result = result.await;
                if current.get() == Some(id) {
                    current.set(None);
                }
                result
            }
        }
    }

    /// Waits for a task of its own, which a frame or an input may come
    /// before: a message, since a timer set by a timer waits 4 ms.
    async fn next_task() {
        let Ok(channel) = web_sys::MessageChannel::new() else {
            return;
        };
        let port = channel.port1();
        let heard = js_sys::Promise::new(&mut |resolve, _| port.set_onmessage(Some(&resolve)));
        if channel.port2().post_message(&JsValue::NULL).is_ok() {
            let _ = JsFuture::from(heard).await;
        }
        port.close();
    }

    /// Bytes `start..end` of `file`, as a `File` named `name`. The browser
    /// keeps a reference to the original's bytes; nothing is copied.
    fn slice(
        file: &web_sys::File,
        start: f64,
        end: f64,
        name: &str,
    ) -> Result<web_sys::File, EngineError> {
        let failed = |_| EngineError::Engine("the browser couldn't slice the file".into());
        let blob = file.slice_with_f64_and_f64(start, end).map_err(failed)?;
        web_sys::File::new_with_blob_sequence(&js_sys::Array::of1(&blob), name).map_err(failed)
    }
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
