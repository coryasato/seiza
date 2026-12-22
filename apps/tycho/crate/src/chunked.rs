//! The chunked load: a file with no index (a CSV, a JSON Lines file) cut
//! into chunks, each chunk copied into its own DuckDB table as it's read,
//! so the first rows show after one small chunk and the row count grows
//! while the rest loads. What reads a chunk is its format's ([`Reader`]:
//! `crate::csv`'s, `crate::jsonl`'s); the tables, their pages, the sizer,
//! the budget, and the loop that sends it all ([`Ingest`]) are one, for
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

use std::future::Future;
use std::ops::Range;

use seiza_duckdb::EngineError;
use seiza_duckdb::arrow::QueryResult;
use seiza_duckdb::sql::{ColumnInfo, column, count, quote_identifier, same_name};

/// The attached database the chunk tables live in. In memory, compressed:
/// DuckDB doesn't compress an in-memory database unless asked. Attached
/// once, before the engine is locked down, which refuses `ATTACH`
/// (`engine::lockdown`).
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
        }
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
        [self.row.as_str(), self.part.as_str(), self.at.as_str()].into_iter()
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
    /// Columns of numbers widened to text whose NaN and infinities the
    /// file wrote as words, each with the rows before it widened: those
    /// tables' values are cast to the words, not to DuckDB's text of them
    /// (`crate::jsonl::spelled_sql`).
    spelled: Vec<(String, u64)>,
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
            spelled: Vec::new(),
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
        let OwnNames { row, part, at } = &self.names;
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
    /// columns, its first row the file's `start`, writes them: without the row number a file with its own
    /// `rowid` adds, the widened columns cast to the type they hold now,
    /// the late columns a page doesn't read yet left out, and those it
    /// reads that the table doesn't hold as NULLs of their type, last.
    fn projection(&self, held: usize, start: u64) -> String {
        let shown = &self.late[..self.shown];
        let hidden = &self.late[self.shown.min(held)..held];
        let mut excluded: Vec<String> =
            self.names.number().map(str::to_owned).into_iter().collect();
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
                let spelled = self
                    .spelled
                    .iter()
                    .any(|(name, until)| name == column && start < *until);
                let column = quote_identifier(column);
                let cast = format!("CAST({column} AS {data_type})");
                let cast = if spelled {
                    crate::jsonl::spelled_sql(&cast)
                } else {
                    cast
                };
                format!("{cast} AS {column}")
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
        use crate::view_rows::ROW;

        let row = &self.names.row;
        let parts: Vec<String> = self
            .tables
            .iter()
            .filter_map(|(table, start, count, held)| {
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
            .collect();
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

/// The memory DuckDB holds, in bytes: asked after each chunk.
pub use seiza_duckdb::sql::MEMORY_SQL;

/// How much memory DuckDB may hold before a load stops: 1.5 GiB.
/// Set under the ~2.1 GiB where DuckDB-Wasm 1.32.0 (memory limit 3.1 GiB)
/// stopped storing rows without saying so (an 8.6 GB CSV lost 57 chunks):
/// each chunk is a file, and an open past 2 GiB of heap read it as empty.
/// The engine now keeps such an open whole or fails it (its `CLAUDE.md`,
/// the gotchas); whether the budget moves is a question of its own
/// (`PLAN.md`, "Open questions"). The asteroid CSV takes 0.28 bytes of
/// memory per byte of file, so 1.5 GiB holds ~5.4 GB of it; a CSV that
/// compresses worse stops sooner.
pub const MEMORY_BUDGET: u64 = 1536 << 20;

/// Above this much DuckDB memory, a chunk of bytes that became no rows is
/// taken as DuckDB dropping them (see [`MEMORY_BUDGET`]). Below it, an empty
/// chunk is a block of comment or blank lines, which a CSV can have.
pub const EMPTY_CHUNK_SUSPECT: u64 = 1 << 30;

/// Whether a load can go on after a chunk of `bytes` became `rows` rows and
/// DuckDB holds `memory` bytes.
pub fn check_chunk(bytes: u64, rows: u64, memory: u64) -> Result<(), String> {
    if rows == 0 && bytes > 4096 && memory >= EMPTY_CHUNK_SUSPECT {
        return Err(format!(
            "DuckDB stored no rows from the last {} it read: it's out of memory",
            crate::dataset::format_bytes(bytes)
        ));
    }
    if memory >= MEMORY_BUDGET {
        return Err(format!(
            "the rows so far take {} of DuckDB's memory, Tycho's limit for a file it reads in (past ~2 GiB, DuckDB-Wasm drops rows without an error)",
            crate::dataset::format_bytes(memory)
        ));
    }
    Ok(())
}

/// A column a chunk widened: its name, the type it holds from that chunk
/// on, and whether a CSV's guard widened it for a value starting with
/// zeros (`crate::read::Misfit::Zeros`).
#[derive(Debug, Clone, PartialEq)]
pub struct Widening {
    pub column: String,
    pub data_type: String,
    pub zeros: bool,
    /// A JSON Lines file's column of numbers widened to text, whose NaN
    /// and infinities the file wrote as words ([`Chunks::spelled`]).
    pub words: bool,
}

/// A chunk that's now a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    pub table: String,
    pub rows: u64,
    /// Bytes of the file read so far, this chunk included.
    pub bytes_read: f64,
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
                if widened.words {
                    self.spelled.push((widened.column.clone(), self.rows));
                }
            }
        }
        self.push(chunk.table.clone(), chunk.rows);
        self.set_memory(chunk.memory);
    }
}

/// What a load reads its file through and sends its statements to: the
/// web build's engine and `File` ([`Browser`]), or a test's.
pub trait Host {
    /// The file's size, in bytes.
    fn size(&self) -> f64;
    /// The page's clock, in ms.
    fn now(&self) -> f64;
    /// Whether the load was stopped: nothing more is sent.
    fn stopped(&self) -> bool;
    /// Bytes `start..end` of the file.
    fn read(&self, start: f64, end: f64) -> impl Future<Output = Result<Vec<u8>, EngineError>>;
    /// Bytes `start..end` registered with DuckDB as `name`.
    fn register(
        &self,
        name: &str,
        start: f64,
        end: f64,
    ) -> impl Future<Output = Result<(), EngineError>>;
    /// `sql`'s answer: refused as `Cancelled` once stopped, and cancelled
    /// by the stop while it runs.
    fn query(&self, sql: &str) -> impl Future<Output = Result<QueryResult, EngineError>>;
}

/// Where a format's chunks end, read from the file: copied out of its
/// reader, so the next chunk's end is found while DuckDB reads this one.
pub trait Scan {
    /// The end of the last whole record between `start` (where one
    /// starts) and `target`; past `target` where none ends by it (a record
    /// longer than a chunk); the file's size at its end.
    fn end<H: Host>(
        &self,
        host: &H,
        start: f64,
        target: f64,
    ) -> impl Future<Output = Result<f64, EngineError>>;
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

    /// Copies `chunk` into its table, sent again as a column widens (a
    /// failed `CREATE TABLE` leaves nothing behind). Its error is the
    /// load's, in words.
    fn create<H: Host>(
        &mut self,
        host: &H,
        chunk: Making<'_>,
    ) -> impl Future<Output = Result<Created, EngineError>>;

    /// After a chunk is in: a CSV's first chunk of no rows checked, a JSON
    /// Lines file's tables checkpointed.
    fn after<H: Host>(
        &mut self,
        host: &H,
        made: Made,
    ) -> impl Future<Output = Result<(), EngineError>>;
}

/// Where the first chunk is, found and registered by the format's start.
#[derive(Debug, Clone, PartialEq)]
pub struct First {
    pub start: f64,
    pub end: f64,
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
    end: Option<f64>,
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
        let names = OwnNames::of(&reader.columns());
        Self {
            host,
            reader,
            open,
            start: first.start,
            end: Some(first.end),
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

    /// Makes the next chunk's table. `None` once the whole file is in.
    pub async fn next(&mut self) -> Option<Result<Chunk, EngineError>> {
        let size = self.host.size();
        if self.start >= size && self.index > 0 {
            return None;
        }
        Some(self.make_chunk(size).await)
    }

    async fn make_chunk(&mut self, size: f64) -> Result<Chunk, EngineError> {
        let failed = |error: String| EngineError::Engine(error);
        let (start, index) = (self.start, self.index);
        let scan = self.reader.scan();
        let end = match self.end.take() {
            Some(end) => end,
            None => {
                scan.end(&self.host, start, start + self.sizer.next() as f64)
                    .await?
            }
        };
        let file = match self.registered.take() {
            Some(file) => file,
            None => {
                let file = self.reader.chunk_file(self.open, index);
                self.host.register(&file, start, end).await?;
                file
            }
        };
        let table = table(self.open, index);
        let next = (end < size).then(|| end + self.sizer.next() as f64);
        let (host, reader) = (&self.host, &mut self.reader);
        let created = reader.create(
            host,
            Making {
                table: &table,
                file: &file,
                index,
                rows_before: self.rows,
                own: &self.names,
            },
        );
        // While DuckDB reads this chunk, find where the next one ends. Both
        // are awaited, so a failed scan doesn't abandon the query (it's
        // found again, and reported, at the next chunk).
        let scanning = async {
            match next {
                Some(target) => scan.end(host, end, target).await.ok(),
                None => None,
            }
        };
        let (created, next_end) = futures::future::join(created, scanning).await;
        self.end = next_end;
        let created = created?;
        self.reader
            .after(
                &self.host,
                Made {
                    index,
                    start,
                    end,
                    rows: created.rows,
                },
            )
            .await?;
        let memory = self.host.query(MEMORY_SQL).await?;
        let memory = count(&memory, column(&memory, "bytes").map_err(failed)?).map_err(failed)?;
        check_chunk((end - start) as u64, created.rows, memory).map_err(failed)?;
        self.sizer.record((end - start) as u64, created.ms);
        self.start = end;
        self.index += 1;
        self.rows += created.rows;
        Ok(Chunk {
            table,
            rows: created.rows,
            bytes_read: end,
            ms: created.ms,
            widened: created.widened,
            late: created.late,
            memory,
        })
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
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use seiza_duckdb::{Engine, FileSource, RequestId};

    /// Stops an ingest: its next query isn't sent, and the one DuckDB is
    /// running for it is cancelled. The task running the ingest drops its
    /// tables once that query has answered (a table being created can't be
    /// dropped under it).
    #[derive(Clone, Default)]
    pub struct Stop {
        stopped: Rc<Cell<bool>>,
        current: Rc<Cell<Option<RequestId>>>,
    }

    impl Stop {
        pub fn stop(&self, engine: &Engine) {
            self.stopped.set(true);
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

    /// The web build's host: the engine, the visitor's `File`, and the
    /// load's [`Stop`].
    #[derive(Clone)]
    pub struct Browser {
        engine: Engine,
        file: web_sys::File,
        stop: Stop,
    }

    impl Browser {
        pub fn new(engine: Engine, file: web_sys::File, stop: Stop) -> Self {
            Self { engine, file, stop }
        }
    }

    impl Host for Browser {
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
