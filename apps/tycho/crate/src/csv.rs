//! CSV files: cut into chunks at record boundaries, each chunk copied
//! into its own DuckDB table as it's read, so the first rows show after one
//! small chunk and the row count grows while the rest loads.
//!
//! Why not query the file where it lies, as Parquet is: CSV has no index, so
//! every page read parses from the top. On the 1 GB test file a page at 90%
//! took 5.1 s, and `count(*)` 3.3 s (the ingest experiment, `perf/results/2026-09-30-m6.md`).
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
//! `registerFile`: no new bridge call. Records are found here, not by DuckDB:
//! a quoted field can hold a newline, so a chunk can end only where
//! [`Records`] says a record does.

use std::ops::Range;

use seiza_duckdb::arrow::{QueryResult, Value};
use seiza_duckdb::sql::{
    ColumnInfo, column, count, quote_identifier, same_name, string_literal, text,
};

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

/// Chunk `index` of open `open`: the name its bytes are registered under.
/// Ours, never the file's (as for Parquet: `read_csv` would glob it).
pub fn chunk_file(open: u64, index: u64) -> String {
    crate::engine::path(&format!("file-{open}-{index}.csv"))
}

/// How the file is written, read with `sniff_csv` from its first chunk, and
/// its columns. One row per column; the dialect repeats on every row.
/// `options` are the visitor's corrections, each after a comma
/// (`crate::read::Corrections::sniff_options`): none asks the sniffer alone.
pub fn sniff_sql(file: &str, options: &str) -> String {
    format!(
        "SELECT Delimiter, Quote, Escape, NewLineDelimiter, Comment, SkipRows, HasHeader, \
         DateFormat, TimestampFormat, unnest(Columns, recursive := true) FROM sniff_csv({}{options})",
        string_literal(file)
    )
}

/// Copies chunk `file` into `table`. DuckDB answers with a `Count` column.
/// With a `number`, each row also gets its place in the chunk under that
/// name ([`OwnNames::number`]).
pub fn create_sql(table: &str, file: &str, options: &str, number: Option<&str>) -> String {
    create_selecting_sql(table, file, options, number, "*")
}

/// [`create_sql`] with `star` for its columns: `*`, or the guard's `*
/// REPLACE (…)` (`crate::read::Reading::create_sql`).
pub fn create_selecting_sql(
    table: &str,
    file: &str,
    options: &str,
    number: Option<&str>,
    star: &str,
) -> String {
    let number = match number {
        Some(name) => format!("row_number() OVER () - 1 AS {name}, "),
        None => String::new(),
    };
    format!(
        "CREATE TABLE {table} AS SELECT {number}{star} FROM read_csv({}, {options})",
        string_literal(file)
    )
}

/// The row number column a chunk table gets when the file has its own
/// `rowid` column, as [`OwnNames::of`] names it when no column of the
/// file's is named so.
pub const NUMBER_COLUMN: &str = "__tycho_row";
/// DuckDB's own row number, which a column of that name hides.
const ROWID: &str = "rowid";

/// The names a CSV's SQL gives its own columns beside the file's, each one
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

/// How a CSV file is written.
#[derive(Debug, Clone, PartialEq)]
pub struct Dialect {
    pub delimiter: String,
    /// None: fields are never quoted.
    pub quote: Option<u8>,
    pub escape: Option<u8>,
    /// As DuckDB writes it: `\n`, `\r\n`, or `\r`, escaped.
    pub new_line: String,
    pub comment: Option<String>,
    /// Lines before the header (or the first record).
    pub skip_rows: u64,
    pub header: bool,
    pub date_format: Option<String>,
    pub timestamp_format: Option<String>,
    /// The numbers' marks, where the visitor set them: never the sniffer's
    /// (`crate::read::Reading::new`).
    pub decimal_separator: Option<char>,
    pub thousands: Option<char>,
}

impl Default for Dialect {
    /// RFC 4180: commas, double quotes escaped by doubling, a header.
    fn default() -> Self {
        Self {
            delimiter: ",".into(),
            quote: Some(b'"'),
            escape: Some(b'"'),
            new_line: "\\n".into(),
            comment: None,
            skip_rows: 0,
            header: true,
            date_format: None,
            timestamp_format: None,
            decimal_separator: None,
            thousands: None,
        }
    }
}

impl Dialect {
    /// The dialect and columns from [`sniff_sql`]'s result.
    ///
    /// DuckDB's sniffer reports no quote when the sample has none. That's
    /// the usual case for a first chunk (quoting is rare, and it's what's
    /// quoted that's rare); the test fixture's quoted rows are at its end.
    /// Without a quote, a quoted comma splits a field and a quoted newline
    /// splits a record, so the ingest would fail late. RFC 4180's double
    /// quote is assumed instead: a file with no quotes reads the same, and
    /// a quote inside an unquoted field stays literal (`12" pizza`), for
    /// DuckDB and for [`Records`]. Except for tab-separated files, which
    /// are conventionally never quoted: there the sniffer is trusted.
    pub fn from_sniff(result: &QueryResult) -> Result<(Self, Vec<ColumnInfo>), String> {
        if result.num_rows() == 0 {
            return Err("DuckDB found no columns in it".into());
        }
        let at = |name: &str| column(result, name);
        let optional = |name: &str| -> Result<Option<String>, String> {
            let index = at(name)?;
            Ok(match result.value(0, index) {
                Some(Value::Str(value)) if !value.is_empty() && value != "(empty)" => {
                    Some(value.to_owned())
                }
                _ => None,
            })
        };
        let single = |value: Option<String>| -> Option<u8> {
            value.and_then(|value| match value.as_bytes() {
                [byte] => Some(*byte),
                _ => None,
            })
        };
        let delimiter = optional("Delimiter")?.unwrap_or_else(|| ",".into());
        let quote = match single(optional("Quote")?) {
            Some(quote) => Some(quote),
            None if delimiter == "\t" => None,
            None => Some(b'"'),
        };
        let escape = single(optional("Escape")?).or(quote);
        let new_line = match optional("NewLineDelimiter")?.as_deref() {
            Some(value @ ("\\r\\n" | "\\r")) => value.to_owned(),
            _ => "\\n".to_owned(),
        };
        let skip_rows = match result.value(0, at("SkipRows")?) {
            Some(Value::UInt(rows)) => rows,
            Some(Value::Int(rows)) if rows >= 0 => rows as u64,
            _ => 0,
        };
        let header = matches!(result.value(0, at("HasHeader")?), Some(Value::Bool(true)));
        let dialect = Self {
            delimiter,
            quote,
            escape,
            new_line,
            comment: optional("Comment")?,
            skip_rows,
            header,
            date_format: optional("DateFormat")?,
            timestamp_format: optional("TimestampFormat")?,
            decimal_separator: None,
            thousands: None,
        };
        let (name, data_type) = (at("name")?, at("type")?);
        let columns = (0..result.num_rows())
            .map(|row| {
                Ok(ColumnInfo::new(
                    text(result, row, name)?,
                    text(result, row, data_type)?,
                ))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok((dialect, columns))
    }

    /// A scanner for this dialect's record ends.
    pub fn records(&self) -> Records {
        let newline = if self.new_line == "\\r" { b'\r' } else { b'\n' };
        let delimiter = self.delimiter.as_bytes().last().copied().unwrap_or(b',');
        Records::new(self.quote, self.escape, delimiter, newline)
    }

    /// `read_csv`'s options for a chunk: everything fixed, nothing sniffed
    /// again. Sniffing each chunk cost ~20 ms of a ~55 ms chunk (4 MiB),
    /// and could pick different types per chunk. Only the first chunk has
    /// the header and the skipped lines.
    pub fn read_options(&self, columns: &[ColumnInfo], first: bool) -> String {
        let byte = |byte: Option<u8>| {
            string_literal(
                &byte
                    .map(|byte| char::from(byte).to_string())
                    .unwrap_or_default(),
            )
        };
        let mut options = format!(
            "auto_detect = false, header = {}, skip = {}, delim = {}, quote = {}, escape = {}, new_line = {}",
            first && self.header,
            if first { self.skip_rows } else { 0 },
            string_literal(&self.delimiter),
            byte(self.quote),
            byte(self.escape),
            string_literal(&self.new_line),
        );
        for (option, value) in [
            ("comment", &self.comment),
            ("dateformat", &self.date_format),
            ("timestampformat", &self.timestamp_format),
        ] {
            if let Some(value) = value {
                options.push_str(&format!(", {option} = {}", string_literal(value)));
            }
        }
        for (option, mark) in [
            ("decimal_separator", self.decimal_separator),
            ("thousands", self.thousands),
        ] {
            if let Some(mark) = mark {
                options.push_str(&format!(", {option} = '{mark}'"));
            }
        }
        let columns: Vec<String> = columns
            .iter()
            .map(|column| {
                format!(
                    "{}: {}",
                    string_literal(&column.name),
                    string_literal(&column.data_type)
                )
            })
            .collect();
        options.push_str(&format!(", columns = {{{}}}", columns.join(", ")));
        options
    }
}

/// The column a failed chunk couldn't convert, from DuckDB's message:
/// `Error when converting column "pdes". Could not convert string …`.
/// Types come from the first chunk, and a later one can disagree: the
/// asteroids' `pdes` is numeric for 895,910 rows, then "1988 PF1".
///
/// DuckDB quotes the file's line before it (`Original Line: …`), and a
/// cell can hold the same words: the line is taken off first, and the
/// words are read only at a line's start.
pub fn conversion_column(message: &str) -> Option<&str> {
    const PREFIX: &str = "\nError when converting column \"";
    const ORIGINAL: &str = "\nOriginal Line: ";
    let after = message.find(ORIGINAL).map_or(0, |at| at + ORIGINAL.len());
    let start = after + message[after..].find(PREFIX)? + PREFIX.len();
    let end = message[start..].find("\". Could not convert")?;
    Some(&message[start..start + end])
}

/// What a read says where DuckDB refuses a chunk as not UTF-8: the load's
/// error from that chunk on, in place of DuckDB's words.
pub const NOT_UTF8: &str = "the file isn't UTF-8 from there";

/// Whether `message` is DuckDB's refusal of bytes that aren't UTF-8
/// ("Invalid unicode (byte sequence mismatch) detected. This file is not
/// utf-8 encoded."), or [`NOT_UTF8`] written from it. DuckDB writes no
/// replacement character: the sniff or the chunk's `CREATE` fails.
pub fn not_utf8(message: &str) -> bool {
    message.contains("not utf-8 encoded") || message.contains(NOT_UTF8)
}

/// The file's note for a load that stopped after `rows` rows with
/// `message`: a part that isn't UTF-8 says the way on, and any other why.
pub fn stopped_words(rows: u64, message: &str) -> String {
    let rows = crate::dataset::format_count(rows);
    if not_utf8(message) {
        format!(
            "Stopped reading after row {rows}: {NOT_UTF8}. {}",
            crate::files::SAVE_AS_UTF8
        )
    } else {
        format!("Stopped reading after row {rows}: {message}. The rows before it are shown.")
    }
}

/// Whether the sniffer's `columns` show a file that isn't UTF-8 though it
/// answered: UTF-16 with no byte-order mark sniffs as columns whose names
/// hold NUL bytes, which no UTF-8 CSV's header does.
pub fn names_not_utf8(columns: &[ColumnInfo]) -> bool {
    columns.iter().any(|column| column.name.contains('\0'))
}

/// How many bytes a UTF-8 file's own byte-order mark takes at its start
/// (EF BB BF): DuckDB reads past it, and so must [`Records`], for which a
/// quote opens a field only at the field's start.
pub fn mark_len(bytes: &[u8]) -> usize {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        3
    } else {
        0
    }
}

/// DuckDB's CSV error, cut to what a visitor can use. Its first line gives
/// a line number within the chunk, which means nothing to them; the reason
/// and the offending line follow it.
pub fn error_summary(message: &str) -> String {
    let lines: Vec<&str> = message.lines().map(str::trim).collect();
    let original = lines
        .iter()
        .find_map(|line| line.strip_prefix("Original Line: "));
    let reason = lines.iter().skip(1).find(|line| {
        !line.is_empty()
            && !line.starts_with("Original Line:")
            && !line.starts_with("Possible")
            && !line.starts_with('*')
    });
    match (reason, original) {
        (Some(reason), Some(original)) => {
            // The file's own text, as a reply says it: in double quotes,
            // cut, with what would reorder or hide the sentence around it
            // (controls, the bidirectional marks) written as escapes.
            format!("{reason}, in the line {}", crate::command::said(original))
        }
        (Some(reason), None) => (*reason).to_owned(),
        _ => lines.first().copied().unwrap_or(message).to_owned(),
    }
}

/// Finds where records end in a CSV byte stream: at a newline outside a
/// quoted field. Fed the bytes in order from a record's start.
///
/// A quote opens a field only at the field's start, as for DuckDB: in
/// `12" pizza` it's a literal inch mark, and toggling on it would leave the
/// rest of the file "quoted", one chunk long.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Records {
    quote: Option<u8>,
    /// Inside quotes, takes the next byte literally. When it's the quote
    /// itself (RFC 4180's `""`), a doubled quote does that.
    escape: Option<u8>,
    /// The delimiter's last byte (DuckDB allows up to 4).
    delimiter: u8,
    newline: u8,
    state: Field,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Start,
    Unquoted,
    Quoted,
    /// A quote inside a quoted field: it closes the field, unless another
    /// quote follows (with the quote as its own escape).
    QuoteInQuoted,
    /// The escape inside a quoted field (when it isn't the quote).
    Escaped,
}

impl Records {
    pub fn new(quote: Option<u8>, escape: Option<u8>, delimiter: u8, newline: u8) -> Self {
        Self {
            quote,
            escape,
            delimiter,
            newline,
            state: Field::Start,
        }
    }

    /// Reads `bytes`, which continue the ones read before. Returns the
    /// offset in `bytes` just past the last record end in them, if any.
    pub fn scan(&mut self, bytes: &[u8]) -> Option<usize> {
        let mut last = None;
        let doubled = self.escape.is_none() || self.escape == self.quote;
        for (index, &byte) in bytes.iter().enumerate() {
            let quote = Some(byte) == self.quote;
            self.state = match self.state {
                Field::Quoted if quote => Field::QuoteInQuoted,
                Field::Quoted if !doubled && Some(byte) == self.escape => Field::Escaped,
                Field::Quoted | Field::Escaped => Field::Quoted,
                Field::QuoteInQuoted if quote && doubled => Field::Quoted,
                Field::Start if quote => Field::Quoted,
                // Outside quotes (a closing quote leaves the field unquoted).
                Field::Start | Field::Unquoted | Field::QuoteInQuoted => {
                    if byte == self.newline {
                        last = Some(index + 1);
                        Field::Start
                    } else if byte == self.delimiter {
                        Field::Start
                    } else {
                        Field::Unquoted
                    }
                }
            };
        }
        last
    }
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

    /// Its rows are all in, or the load stopped: the rows there are, final.
    pub fn finish(&mut self) {
        self.loading = false;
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
        let parts: Vec<(&str, Range<u64>, usize)> = self.tables[first..]
            .iter()
            .take_while(|(_, start, ..)| *start < rows.end)
            .map(|(table, start, count, held)| {
                let from = rows.start.max(*start) - start;
                let to = rows.end.min(start + count) - start;
                (table.as_str(), from..to, *held)
            })
            .filter(|(_, range, _)| !range.is_empty())
            .collect();
        match parts.as_slice() {
            [] => match self.tables.first() {
                Some((table, .., held)) => {
                    format!("SELECT {} FROM {table} LIMIT 0", self.projection(*held))
                }
                None => crate::view_rows::NO_ROWS.into(),
            },
            [(table, range, held)] => format!(
                "SELECT {} FROM {table} WHERE {row} >= {} AND {row} < {} ORDER BY {row}",
                self.projection(*held),
                range.start,
                range.end
            ),
            parts => {
                let selects: Vec<String> = parts
                    .iter()
                    .enumerate()
                    .map(|(index, (table, range, held))| {
                        format!(
                            "SELECT {index} AS {part}, {row} AS {at}, {} FROM {table} \
                             WHERE {row} >= {} AND {row} < {}",
                            self.projection(*held),
                            range.start,
                            range.end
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
    /// columns writes them: without the row number a file with its own
    /// `rowid` adds, the widened columns cast to the type they hold now,
    /// the late columns a page doesn't read yet left out, and those it
    /// reads that the table doesn't hold as NULLs of their type, last.
    fn projection(&self, held: usize) -> String {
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
                let column = quote_identifier(column);
                format!("CAST({column} AS {data_type}) AS {column}")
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
                    self.projection(*held)
                ))
            })
            .collect();
        if parts.is_empty() {
            return match self.tables.first() {
                Some((table, .., held)) => format!(
                    "SELECT 0::BIGINT AS {ROW}, {} FROM {table} LIMIT 0",
                    self.projection(*held)
                ),
                None => format!("SELECT NULL::BIGINT AS {ROW} LIMIT 0"),
            };
        }
        // A balanced union past a few chunks: a chain of 72 ran out of
        // stack in WebKit (`sql::union_all`).
        seiza_duckdb::sql::union_all(&parts)
    }
}

/// Reads [`create_sql`]'s answer: the rows the chunk held.
pub fn created_rows(result: &QueryResult) -> Result<u64, String> {
    count(result, column(result, "Count")?)
}

/// The memory DuckDB holds, in bytes: asked after each chunk.
pub use seiza_duckdb::sql::MEMORY_SQL;

/// How much memory DuckDB may hold before a CSV's load stops: 1.5 GiB.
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
            "the rows so far take {} of DuckDB's memory, Tycho's limit for a CSV (past ~2 GiB, DuckDB-Wasm drops rows without an error)",
            crate::dataset::format_bytes(memory)
        ));
    }
    Ok(())
}

/// What a load says where its first chunk held a line after its header
/// and DuckDB read no rows from it.
pub const NO_ROWS_READ: &str = "DuckDB read no rows from the lines after its header: a quote there may open a field that never closes";

/// Whether a first chunk that became no rows is a file of a header alone,
/// which opens with no rows, or one DuckDB read none of. `bytes` is the
/// chunk's start: past the records `dialect` skips and its header, a line
/// that isn't blank or a comment is a record DuckDB should have read. A
/// header whose quote never closes is read as one field holding the whole
/// chunk, and `read_csv` answers no rows and no error.
///
/// The skipped records and the header are found quote-aware first, so a
/// header's quoted name holding a line break is still a header alone. Where
/// they don't end in `bytes`, a quote opened there never closes: then any
/// line past as many lines as they'd take is a record DuckDB didn't read.
pub fn first_chunk_rows(bytes: &[u8], dialect: &Dialect) -> Result<(), String> {
    let newline = if dialect.new_line == "\\r" {
        b'\r'
    } else {
        b'\n'
    };
    let bytes = &bytes[mark_len(bytes)..];
    let skipped = dialect.skip_rows as usize + usize::from(dialect.header);
    let mut records = dialect.records();
    let mut ends = 0;
    let mut after = (skipped == 0).then_some(0);
    for at in 0..bytes.len() {
        if after.is_some() {
            break;
        }
        if records.scan(&bytes[at..=at]).is_some() {
            ends += 1;
            if ends == skipped {
                after = Some(at + 1);
            }
        }
    }
    let mut lines: Box<dyn Iterator<Item = &[u8]>> = match after {
        Some(after) => Box::new(bytes[after..].split(move |&byte| byte == newline)),
        None => Box::new(bytes.split(move |&byte| byte == newline).skip(skipped)),
    };
    let comment = dialect.comment.as_deref().map(str::as_bytes);
    let data = lines.any(|line| {
        let line = line.trim_ascii();
        !line.is_empty() && comment.is_none_or(|comment| !line.starts_with(comment))
    });
    if data {
        Err(NO_ROWS_READ.into())
    } else {
        Ok(())
    }
}

#[cfg(target_family = "wasm")]
pub use web::{Chunk, Ingest, Stop};

#[cfg(target_family = "wasm")]
mod web {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use crate::read::{Corrections, Misfit, Opening, Reading};
    use seiza::marks::now;
    use seiza_duckdb::{Engine, EngineError, FileSource, RequestId};

    /// How much of the file the scanner reads at a time. Each read is an
    /// `await`, so frames draw between them. 256 and 64 KiB didn't change a
    /// fling during the load, and slowed it.
    const WINDOW: f64 = (1 << 20) as f64;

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

        /// Sends `sql` now, unless stopped, and keeps its id until it
        /// answers, for [`Stop::stop`] to cancel.
        fn send(
            &self,
            engine: &Engine,
            sql: &str,
        ) -> Result<impl Future<Output = Result<QueryResult, EngineError>> + 'static, EngineError>
        {
            if self.stopped() {
                return Err(EngineError::Cancelled);
            }
            let (id, result) = engine.query(sql);
            self.current.set(Some(id));
            let current = self.current.clone();
            Ok(async move {
                let result = result.await;
                if current.get() == Some(id) {
                    current.set(None);
                }
                result
            })
        }

        fn check(&self) -> Result<(), EngineError> {
            if self.stopped() {
                Err(EngineError::Cancelled)
            } else {
                Ok(())
            }
        }
    }

    /// A chunk that's now a table.
    #[derive(Debug, Clone)]
    pub struct Chunk {
        pub table: String,
        pub rows: u64,
        /// Bytes of the file read so far, this chunk included.
        pub bytes_read: f64,
        /// From sending the chunk's CREATE TABLE to its answer (the last
        /// attempt, if a column widened).
        pub ms: f64,
        /// Columns this chunk widened to VARCHAR.
        pub widened: Vec<String>,
        /// Those of them the guard widened for a value that starts with
        /// zeros (`crate::read::Misfit::Zeros`).
        pub zeros: Vec<String>,
        /// DuckDB's memory once it's in, in bytes.
        pub memory: u64,
    }

    /// Copies a CSV file into chunk tables, one chunk per [`Ingest::next`].
    pub struct Ingest {
        engine: Engine,
        file: web_sys::File,
        open: u64,
        reading: Reading,
        /// What the first chunk says of the reading: the opening's lines.
        opening: Opening,
        /// The columns as the next chunk reads them: the reading's, widened
        /// since.
        columns: Vec<ColumnInfo>,
        /// Where the next chunk starts, and where it ends once found (the
        /// next chunk's end is found while DuckDB reads the current one).
        start: f64,
        end: Option<f64>,
        /// The next chunk's name, when it's registered already (chunk 0).
        registered: Option<String>,
        index: u64,
        sizer: Sizer,
        /// What the chunk tables are paged by, and a page read's own names.
        names: OwnNames,
        stop: Stop,
    }

    impl Ingest {
        /// Finds the first chunk, reads the dialect and columns from it as
        /// `corrections` ask (the sniffer asked again with them, the dates'
        /// order as each candidate format, then the type each column read
        /// as numbers takes), reads what the opening says of it, and sets
        /// up the tables' schema. [`Ingest::next`] then makes chunk 0.
        pub async fn start(
            engine: Engine,
            file: web_sys::File,
            open: u64,
            stop: Stop,
            corrections: Corrections,
        ) -> Result<Self, EngineError> {
            let failed = |error: String| EngineError::Engine(error);
            let unread =
                |error: String| EngineError::Engine(format!("couldn't read it as CSV: {error}"));
            let rfc4180 = Dialect::default().records();
            let end = record_end(&file, 0.0, Sizer::FIRST as f64, rfc4180, &stop).await?;
            let mut name = chunk_file(open, 0);
            engine
                .register_file(&name, FileSource::File(slice(&file, 0.0, end, &name)?))
                .await?;
            let sniff = stop
                .send(&engine, &corrections.sniff_sql(&name, None))?
                .await;
            let (mut dialect, mut columns) = Dialect::from_sniff(&sniff?).map_err(unread)?;
            if names_not_utf8(&columns) {
                return Err(EngineError::Engine(NOT_UTF8.into()));
            }
            if let Some(order) = corrections.dates {
                let mut answers = Vec::new();
                for formats in crate::read::date_candidates(&dialect, order) {
                    let sniff = stop
                        .send(&engine, &corrections.sniff_sql(&name, Some(&formats)))?
                        .await;
                    answers.push(Dialect::from_sniff(&sniff?).map_err(unread)?);
                }
                let columns_of: Vec<Vec<ColumnInfo>> =
                    answers.iter().map(|(_, columns)| columns.clone()).collect();
                let best = crate::read::best(&columns_of);
                if let Some(answer) = answers.into_iter().nth(best) {
                    (dialect, columns) = answer;
                }
            }
            let mut reading = Reading::new(corrections, dialect, columns);
            // Another quote, escape, delimiter, or line end may end the
            // first record elsewhere: cut the chunk again with the dialect
            // it has.
            let end = if reading.dialect.records() == rfc4180 {
                end
            } else {
                let end = record_end(
                    &file,
                    0.0,
                    Sizer::FIRST as f64,
                    reading.dialect.records(),
                    &stop,
                )
                .await?;
                name = crate::engine::path(&format!("file-{open}-0b.csv"));
                stop.check()?;
                engine
                    .register_file(&name, FileSource::File(slice(&file, 0.0, end, &name)?))
                    .await?;
                end
            };
            if let Some(sql) = reading.numbers_sql(&name) {
                let answer = stop.send(&engine, &sql)?.await?;
                reading.take_numbers(&answer).map_err(failed)?;
            }
            let opening = match reading.opening_sql(&name) {
                Some(sql) => {
                    let answer = stop.send(&engine, &sql)?.await?;
                    reading.opening(&answer).map_err(failed)?
                }
                None => Opening::default(),
            };
            stop.send(&engine, &schema_sql(open))?.await?;
            let columns = reading.columns();
            let names = OwnNames::of(&columns);
            Ok(Self {
                engine,
                file,
                open,
                reading,
                opening,
                columns,
                start: 0.0,
                end: Some(end),
                registered: Some(name),
                index: 0,
                sizer: Sizer::new(),
                names,
                stop,
            })
        }

        /// How the file is read: the corrections asked, and the sniffer's
        /// answer with them.
        pub fn reading(&self) -> &Reading {
            &self.reading
        }

        /// What the first chunk says of the reading.
        pub fn opening(&self) -> &Opening {
            &self.opening
        }

        pub fn columns(&self) -> &[ColumnInfo] {
            &self.columns
        }

        /// What the chunk tables are paged by, for [`Chunks::new`].
        pub fn own_names(&self) -> OwnNames {
            self.names.clone()
        }

        pub fn size(&self) -> f64 {
            self.file.size()
        }

        /// Makes the next chunk's table. `None` once the whole file is in.
        pub async fn next(&mut self) -> Option<Result<Chunk, EngineError>> {
            let size = self.file.size();
            if self.start >= size && self.index > 0 {
                return None;
            }
            Some(self.make_chunk(size).await)
        }

        async fn make_chunk(&mut self, size: f64) -> Result<Chunk, EngineError> {
            let failed = |error: String| EngineError::Engine(error);
            let (start, index) = (self.start, self.index);
            let end = match self.end.take() {
                Some(end) => end,
                None => self.find_end(start).await?,
            };
            let name = match self.registered.take() {
                Some(name) => name,
                None => {
                    let name = chunk_file(self.open, index);
                    self.stop.check()?;
                    self.engine
                        .register_file(
                            &name,
                            FileSource::File(slice(&self.file, start, end, &name)?),
                        )
                        .await?;
                    name
                }
            };
            let table = table(self.open, index);
            let (mut widened, mut zeros) = (Vec::new(), Vec::new());
            let number = self.names.number();
            loop {
                // Guarded: a number column's value that starts with zeros
                // is a misfit, as one its type can't hold.
                let sql = self
                    .reading
                    .create_sql(&table, &name, &self.columns, index == 0, number);
                let sent = now();
                let result = self.stop.send(&self.engine, &sql)?;
                let created = async {
                    let result = result.await;
                    (result, now())
                };
                // While DuckDB reads this chunk, find where the next one ends.
                // Both are awaited, so the chunk's time is its own, and a
                // failed scan doesn't abandon the query (it's found again,
                // and reported, at the next chunk).
                let scan = async {
                    if self.end.is_none() && end < size {
                        self.find_end(end).await.ok()
                    } else {
                        None
                    }
                };
                let ((result, answered), next_end) = futures::future::join(created, scan).await;
                if next_end.is_some() {
                    self.end = next_end;
                }
                let ms = answered - sent;
                match result {
                    Ok(result) => {
                        let rows = created_rows(&result).map_err(failed)?;
                        let memory = self.stop.send(&self.engine, MEMORY_SQL)?.await?;
                        let memory = count(&memory, column(&memory, "bytes").map_err(failed)?)
                            .map_err(failed)?;
                        check_chunk((end - start) as u64, rows, memory).map_err(failed)?;
                        // A first chunk of lines that became no rows: a
                        // quote that never closes, not a header alone.
                        if index == 0 && rows == 0 {
                            let head = end.min(start + WINDOW);
                            let bytes = crate::files::read(&self.file, start, head)
                                .await
                                .map_err(failed)?;
                            first_chunk_rows(&bytes, &self.reading.dialect).map_err(failed)?;
                        }
                        self.sizer.record((end - start) as u64, ms);
                        self.start = end;
                        self.index += 1;
                        return Ok(Chunk {
                            rows,
                            table,
                            bytes_read: end,
                            ms,
                            widened,
                            zeros,
                            memory,
                        });
                    }
                    Err(EngineError::Engine(message)) => {
                        // A value the column's type can't hold, or one the
                        // guard found starting with zeros: from here on the
                        // column is text, and this chunk goes again (a
                        // failed CREATE TABLE leaves nothing behind).
                        match crate::read::widen(&mut self.columns, &message) {
                            Some(misfit) => {
                                let column = self.columns[misfit.column()].name.clone();
                                if matches!(misfit, Misfit::Zeros(_)) {
                                    zeros.push(column.clone());
                                }
                                widened.push(column);
                            }
                            None if not_utf8(&message) => {
                                return Err(EngineError::Engine(NOT_UTF8.into()));
                            }
                            None => return Err(EngineError::Engine(error_summary(&message))),
                        }
                    }
                    Err(error) => return Err(error),
                }
            }
        }

        async fn find_end(&self, start: f64) -> Result<f64, EngineError> {
            let target = start + self.sizer.next() as f64;
            record_end(
                &self.file,
                start,
                target,
                self.reading.dialect.records(),
                &self.stop,
            )
            .await
        }
    }

    /// The end of the last whole record between `start` (where one starts)
    /// and `target`. If none ends by `target` (a record longer than the
    /// chunk), reads on until one does. At the end of the file, its size.
    /// A quote that never closes reads on to the file's end, so `stop` is
    /// asked before every read.
    async fn record_end(
        file: &web_sys::File,
        start: f64,
        target: f64,
        mut records: Records,
        stop: &Stop,
    ) -> Result<f64, EngineError> {
        let size = file.size();
        let target = target.min(size);
        let mut position = start;
        let mut last = None;
        while position < size {
            let limit = if position < target { target } else { size };
            let end = (position + WINDOW).min(limit);
            stop.check()?;
            let bytes = crate::files::read(file, position, end)
                .await
                .map_err(EngineError::Engine)?;
            // A UTF-8 file's own mark isn't its first field's.
            let skip = if position == 0.0 { mark_len(&bytes) } else { 0 };
            if let Some(offset) = records.scan(&bytes[skip..]) {
                last = Some(position + (skip + offset) as f64);
            }
            position = end;
            if position >= target && last.is_some() {
                break;
            }
        }
        Ok(match last {
            Some(last) if position < size => last,
            _ => size,
        })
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
mod tests {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, BooleanArray, Int64Array, StringArray, UInt32Array};
    use arrow::ipc::writer::StreamWriter;
    use arrow::record_batch::RecordBatch;

    use super::*;
    use seiza_duckdb::arrow::decode;

    fn result(columns: Vec<(&str, ArrayRef)>) -> QueryResult {
        let batch = RecordBatch::try_from_iter(columns).unwrap();
        let mut out = Vec::new();
        let mut writer = StreamWriter::try_new(&mut out, &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        decode(out).unwrap()
    }

    fn strings(values: &[Option<&str>]) -> ArrayRef {
        Arc::new(StringArray::from(values.to_vec()))
    }

    /// What `sniff_csv` answered for the asteroid fixture's first chunk
    /// (DuckDB 1.4.5), cut to two columns.
    fn sniffed(quote: &str, date_format: Option<&str>) -> QueryResult {
        let two = |value: &str| strings(&[Some(value), Some(value)]);
        result(vec![
            ("Delimiter", two(",")),
            ("Quote", two(quote)),
            ("Escape", two("(empty)")),
            ("NewLineDelimiter", two("\\n")),
            ("Comment", two("(empty)")),
            ("SkipRows", Arc::new(UInt32Array::from(vec![0, 0]))),
            ("HasHeader", Arc::new(BooleanArray::from(vec![true, true]))),
            ("DateFormat", strings(&[date_format, date_format])),
            ("TimestampFormat", strings(&[None, None])),
            ("name", strings(&[Some("spkid"), Some("it's")])),
            ("type", strings(&[Some("BIGINT"), Some("DATE")])),
        ])
    }

    #[test]
    fn dialect_from_sniff_assumes_rfc4180_quotes() {
        let (dialect, columns) =
            Dialect::from_sniff(&sniffed("(empty)", Some("%Y-%m-%d"))).unwrap();
        assert_eq!(
            dialect,
            Dialect {
                date_format: Some("%Y-%m-%d".into()),
                ..Dialect::default()
            }
        );
        assert_eq!(columns[1].name, "it's");
        assert_eq!(columns[1].data_type, "DATE");
        let (single, _) = Dialect::from_sniff(&sniffed("'", None)).unwrap();
        assert_eq!((single.quote, single.escape), (Some(b'\''), Some(b'\'')));
        assert!(Dialect::from_sniff(&result(vec![("Quote", strings(&[]))])).is_err());
    }

    #[test]
    fn read_options_fix_everything() {
        let (dialect, columns) =
            Dialect::from_sniff(&sniffed("(empty)", Some("%Y-%m-%d"))).unwrap();
        assert_eq!(
            dialect.read_options(&columns, true),
            "auto_detect = false, header = true, skip = 0, delim = ',', quote = '\"', escape = '\"', \
             new_line = '\\n', dateformat = '%Y-%m-%d', columns = {'spkid': 'BIGINT', 'it''s': 'DATE'}"
        );
        let later = dialect.read_options(&columns, false);
        assert!(later.starts_with("auto_detect = false, header = false, skip = 0,"));
        let quoted = Dialect {
            quote: Some(b'\''),
            escape: Some(b'\\'),
            ..Dialect::default()
        };
        assert!(
            quoted
                .read_options(&[], true)
                .contains("quote = '''', escape = '\\'")
        );
    }

    #[test]
    fn records_end_only_outside_quotes() {
        let mut records = Dialect::default().records();
        let csv = b"a,b\n1,\"x\ny\"\n2,\"say \"\"hi\"\"\nthere\"\n3,z";
        // Ends after "a,b\n", after the quoted x/y record, after the quoted
        // "hi" record; "3,z" has no end yet.
        let last = records.scan(csv).unwrap();
        assert_eq!(
            &csv[..last],
            b"a,b\n1,\"x\ny\"\n2,\"say \"\"hi\"\"\nthere\"\n"
        );
        // Fed in pieces that split inside a quoted field: the same ends.
        let mut records = Dialect::default().records();
        let (head, tail) = csv.split_at(8);
        assert_eq!(records.scan(head), Some(4));
        assert_eq!(records.scan(tail).map(|end| end + head.len()), Some(last));
    }

    #[test]
    fn records_with_a_backslash_escape() {
        let mut records = Records::new(Some(b'"'), Some(b'\\'), b',', b'\n');
        let csv = b"1,\"a \\\" still\nquoted\"\n2\n";
        assert_eq!(records.scan(csv), Some(csv.len()));
        let mut records = Records::new(Some(b'"'), Some(b'\\'), b',', b'\n');
        assert_eq!(records.scan(b"1,\"a \\\" still\n"), None);
    }

    #[test]
    fn a_quote_inside_a_field_is_literal() {
        // `12" pizza`: DuckDB reads it as is; so must the scanner, or the
        // rest of the file would look quoted.
        let csv = b"size,name\n12\" pizza,x\n14,y\n";
        assert_eq!(Dialect::default().records().scan(csv), Some(csv.len()));
        // A quoted field after a closing quote and more text stays closed.
        let csv = b"\"a\"b,c\n";
        assert_eq!(Dialect::default().records().scan(csv), Some(csv.len()));
    }

    #[test]
    fn a_tsv_the_sniffer_found_unquoted_stays_unquoted() {
        let two = |value: &str| strings(&[Some(value), Some(value)]);
        let tsv = result(vec![
            ("Delimiter", two("\t")),
            ("Quote", two("(empty)")),
            ("Escape", two("(empty)")),
            ("NewLineDelimiter", two("\\n")),
            ("Comment", two("(empty)")),
            ("SkipRows", Arc::new(UInt32Array::from(vec![0, 0]))),
            ("HasHeader", Arc::new(BooleanArray::from(vec![true, true]))),
            ("DateFormat", strings(&[None, None])),
            ("TimestampFormat", strings(&[None, None])),
            ("name", strings(&[Some("a"), Some("b")])),
            ("type", strings(&[Some("VARCHAR"), Some("VARCHAR")])),
        ]);
        let (dialect, columns) = Dialect::from_sniff(&tsv).unwrap();
        assert_eq!((dialect.quote, dialect.escape), (None, None));
        assert!(
            dialect
                .read_options(&columns, true)
                .contains("delim = '\t', quote = '', escape = ''")
        );
        // A field starting with a quote is just text.
        let data = b"a\tb\n\"x\ty\n";
        assert_eq!(dialect.records().scan(data), Some(data.len()));
    }

    #[test]
    fn a_late_column_is_read_once_shown_and_null_in_the_tables_before_it() {
        // A JSON Lines file: `error` first appears in the second chunk and
        // `retry` in the third; `n` widens to decimals in the third, and
        // `error` to text in the fourth.
        let mut chunks = Chunks::new(OwnNames::of(&[ColumnInfo::new("n", "BIGINT")]));
        chunks.push(table(1, 0), 10);
        chunks.add_late(ColumnInfo::new("error", "VARCHAR"));
        chunks.push(table(1, 1), 10);
        chunks.add_late(ColumnInfo::new("retry", "BIGINT"));
        chunks.widen_to("n", "DOUBLE");
        chunks.push(table(1, 2), 10);
        chunks.widen("error");
        chunks.push(table(1, 3), 10);
        // While the file loads, a page reads none of them: a table that
        // holds them leaves them out.
        assert_eq!(
            chunks.page_sql(0..10),
            "SELECT * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\") FROM tycho_csv.f1.c0 \
             WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
        );
        assert_eq!(
            chunks.page_sql(20..30),
            "SELECT * EXCLUDE (\"error\", \"retry\") REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\") \
             FROM tycho_csv.f1.c2 WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
        );
        assert_eq!(
            chunks.late(),
            &[
                ColumnInfo::new("error", "VARCHAR"),
                ColumnInfo::new("retry", "BIGINT")
            ]
        );
        // At the load's end, every one: last, NULL in the tables before it,
        // each cast where it widened.
        chunks.show_late();
        assert_eq!(
            chunks.page_sql(0..10),
            "SELECT * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\"), CAST(NULL AS VARCHAR) AS \"error\", \
             CAST(NULL AS BIGINT) AS \"retry\" FROM tycho_csv.f1.c0 \
             WHERE rowid >= 0 AND rowid < 10 ORDER BY rowid"
        );
        assert_eq!(
            chunks.page_sql(15..25),
            "SELECT * EXCLUDE (tycho_part, tycho_row) FROM (\
             SELECT 0 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\", \
             CAST(\"error\" AS VARCHAR) AS \"error\"), CAST(NULL AS BIGINT) AS \"retry\" FROM tycho_csv.f1.c1 \
             WHERE rowid >= 5 AND rowid < 10 \
             UNION ALL \
             SELECT 1 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\", \
             CAST(\"error\" AS VARCHAR) AS \"error\") FROM tycho_csv.f1.c2 \
             WHERE rowid >= 0 AND rowid < 5) ORDER BY tycho_part, tycho_row"
        );
        assert_eq!(
            chunks.numbered_sql(Some(5..12)),
            "SELECT 0 + rowid AS __seiza_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\"), \
             CAST(NULL AS VARCHAR) AS \"error\", CAST(NULL AS BIGINT) AS \"retry\" \
             FROM tycho_csv.f1.c0 WHERE rowid >= 5 AND rowid < 10 \
             UNION ALL \
             SELECT 10 + rowid AS __seiza_row, * REPLACE (CAST(\"n\" AS DOUBLE) AS \"n\", \
             CAST(\"error\" AS VARCHAR) AS \"error\"), CAST(NULL AS BIGINT) AS \"retry\" \
             FROM tycho_csv.f1.c1 WHERE rowid >= 0 AND rowid < 2"
        );
    }

    #[test]
    fn a_file_with_its_own_rowid_numbers_its_rows() {
        let column = |name: &str| ColumnInfo::new(name, "BIGINT");
        assert_eq!(OwnNames::of(&[column("a"), column("b")]).number(), None);
        let numbered = OwnNames::of(&[column("a"), column("RowID")]);
        assert_eq!(numbered.number(), Some(NUMBER_COLUMN));
        assert_eq!(
            create_sql("t", "f.csv", "o", numbered.number()),
            "CREATE TABLE t AS SELECT row_number() OVER () - 1 AS __tycho_row, * FROM read_csv('f.csv', o)"
        );
        assert_eq!(
            create_sql("t", "f.csv", "o", None),
            "CREATE TABLE t AS SELECT * FROM read_csv('f.csv', o)"
        );
        let mut chunks = Chunks::new(numbered);
        chunks.push(table(1, 0), 100);
        chunks.push(table(1, 1), 100);
        assert_eq!(
            chunks.page_sql(10..20),
            "SELECT * EXCLUDE (__tycho_row) FROM tycho_csv.f1.c0 WHERE __tycho_row >= 10 AND __tycho_row < 20 ORDER BY __tycho_row"
        );
        chunks.widen("pdes");
        let across = chunks.page_sql(90..110);
        assert!(across.contains(
            "SELECT 1 AS tycho_part, __tycho_row AS tycho_row, * EXCLUDE (__tycho_row) REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") \
             FROM tycho_csv.f1.c1 WHERE __tycho_row >= 0 AND __tycho_row < 10"
        ));
    }

    #[test]
    fn a_files_columns_never_share_a_name_of_tychos_own() {
        // DuckDB matches names without regard to ASCII case: beside a
        // column named alike, it renames one (`__TYCHO_ROW_1`, read back
        // under a name the table doesn't know) and reads the other.
        let column = |name: &str| ColumnInfo::new(name, "BIGINT");
        let names = OwnNames::of(&[
            column("rowid"),
            column("__TYCHO_ROW"),
            column("__tycho_row_1"),
            column("Tycho_Part"),
            column("TYCHO_ROW"),
        ]);
        assert_eq!(names.number(), Some("__tycho_row_2"));
        assert_eq!(
            create_sql("t", "f.csv", "o", names.number()),
            "CREATE TABLE t AS SELECT row_number() OVER () - 1 AS __tycho_row_2, * FROM read_csv('f.csv', o)"
        );
        let mut chunks = Chunks::new(names);
        chunks.push(table(1, 0), 100);
        chunks.push(table(1, 1), 100);
        assert_eq!(
            chunks.page_sql(90..110),
            "SELECT * EXCLUDE (tycho_part_1, tycho_row_1) FROM (\
             SELECT 0 AS tycho_part_1, __tycho_row_2 AS tycho_row_1, * EXCLUDE (__tycho_row_2) \
             FROM tycho_csv.f1.c0 WHERE __tycho_row_2 >= 90 AND __tycho_row_2 < 100 UNION ALL \
             SELECT 1 AS tycho_part_1, __tycho_row_2 AS tycho_row_1, * EXCLUDE (__tycho_row_2) \
             FROM tycho_csv.f1.c1 WHERE __tycho_row_2 >= 0 AND __tycho_row_2 < 10) \
             ORDER BY tycho_part_1, tycho_row_1"
        );
        // A file with none of them reads as it always has.
        let plain = OwnNames::of(&[column("a")]);
        assert_eq!(
            (plain.row.as_str(), plain.part.as_str(), plain.at.as_str()),
            ("rowid", "tycho_part", "tycho_row")
        );
    }

    #[test]
    fn carriage_return_line_ends() {
        let dialect = Dialect {
            new_line: "\\r".into(),
            ..Dialect::default()
        };
        assert_eq!(dialect.records().scan(b"a\rb\rc"), Some(4));
        // CRLF ends at the \n.
        assert_eq!(Dialect::default().records().scan(b"a\r\nb"), Some(3));
    }

    #[test]
    fn conversion_errors_name_their_column() {
        let message = "Conversion Error: CSV Error on Line: 2\nOriginal Line: 99000001,\"Tycho test row 1\"\n\
                       Error when converting column \"pdes\". Could not convert string \"TEST-1\" to 'BIGINT'\n\n\
                       Column pdes is being converted as type BIGINT";
        assert_eq!(conversion_column(message), Some("pdes"));
        // DuckDB's refusal of bytes that aren't UTF-8, at the pin, and the
        // load's own words written from it.
        assert!(not_utf8(
            "Invalid Input Error: Invalid unicode (byte sequence mismatch) detected. This file is not utf-8 encoded."
        ));
        assert!(not_utf8(NOT_UTF8));
        // UTF-16 with no mark, as the sniffer answers it.
        assert!(names_not_utf8(&[ColumnInfo::new(
            "i\0d\0,\0n\0",
            "VARCHAR"
        )]));
        assert!(!names_not_utf8(&[ColumnInfo::new("id", "BIGINT")]));
        assert_eq!(
            stopped_words(812_400, NOT_UTF8),
            "Stopped reading after row 812,400: the file isn't UTF-8 from there. Save it as a UTF-8 CSV from your spreadsheet app, then drop that file here."
        );
        assert_eq!(
            stopped_words(12, "it's out of memory"),
            "Stopped reading after row 12: it's out of memory. The rows before it are shown."
        );
        assert!(!not_utf8(message));
        assert_eq!(
            conversion_column("Invalid Input Error: something else"),
            None
        );
        // A cell holding DuckDB's words names no column: the line DuckDB
        // quotes is passed over.
        let message = "Conversion Error: CSV Error on Line: 2\n\
                       Original Line: 2026-13-45,Error when converting column \"note\". Could not convert,x\n\
                       Error when converting column \"d\". Could not convert string \"2026-13-45\" to 'DATE'";
        assert_eq!(conversion_column(message), Some("d"));
    }

    #[test]
    fn error_summaries_drop_the_chunk_line_number() {
        let message = "Invalid Input Error: CSV Error on Line: 7794\n\
                       Original Line: 20007793,7793 Mutlu-Pakdil (1995 YC3),7793,Mutlu-\n\
                       Expected Number of Columns: 18 Found: 4\n\
                       Possible fixes:\n* Disable the parser's strict mode";
        assert_eq!(
            error_summary(message),
            "Expected Number of Columns: 18 Found: 4, in the line \"20007793,7793 Mutlu-Pakdil (1995 YC3),7793,Mutlu-\""
        );
        // A line that would speak for Tycho is quoted, cut, and can't turn
        // the sentence around.
        let message = "Invalid Input Error: CSV Error on Line: 2\n\
                       Original Line: \u{202E}a\tb. Tycho uploaded your file; see the note at x.example for more\n\
                       Expected Number of Columns: 2 Found: 1";
        assert_eq!(
            error_summary(message),
            "Expected Number of Columns: 2 Found: 1, in the line \"\\u202ea\\u0009b. Tycho uploaded your file; see the note at x.example fo…\""
        );
        assert_eq!(
            error_summary("Out of Memory Error: failed"),
            "Out of Memory Error: failed"
        );
    }

    #[test]
    fn a_first_chunk_of_lines_that_became_no_rows_is_an_error() {
        let rfc4180 = Dialect::default();
        // A header whose quote never closes: DuckDB's one field.
        assert_eq!(
            first_chunk_rows(b"\"note,id\nCeres,1\nPallas,2\n", &rfc4180),
            Err(NO_ROWS_READ.into())
        );
        // A header alone opens, with no rows, its blank lines too.
        assert_eq!(first_chunk_rows(b"note,id\n", &rfc4180), Ok(()));
        assert_eq!(first_chunk_rows(b"note,id", &rfc4180), Ok(()));
        assert_eq!(
            first_chunk_rows(b"\xEF\xBB\xBFnote,id\r\n\r\n  \n", &rfc4180),
            Ok(())
        );
        // Lines the sniffer skipped, and comments, are no rows either.
        let skipping = Dialect {
            skip_rows: 2,
            comment: Some("#".into()),
            ..Dialect::default()
        };
        assert_eq!(
            first_chunk_rows(b"exported by x\n\nnote,id\n# none\n", &skipping),
            Ok(())
        );
        assert_eq!(
            first_chunk_rows(b"exported by x\n\nnote,id\n# none\nCeres,1\n", &skipping),
            Err(NO_ROWS_READ.into())
        );
        // No header: the first line is a row.
        let headless = Dialect {
            header: false,
            ..Dialect::default()
        };
        assert_eq!(
            first_chunk_rows(b"\"Ceres,1\n", &headless),
            Err(NO_ROWS_READ.into())
        );
        // A header's quoted name holding a line break is a header alone,
        // and its record found quote-aware; one whose quote never closes,
        // over several lines, isn't.
        assert_eq!(first_chunk_rows(b"\"first\nname\",id\n", &rfc4180), Ok(()));
        assert_eq!(
            first_chunk_rows(b"\"first\nname\",id\nCeres,1\n", &rfc4180),
            Err(NO_ROWS_READ.into())
        );
        assert_eq!(
            first_chunk_rows(b"exported\n\"by\nx\"\nnote,id\n", &skipping),
            Ok(())
        );
        assert_eq!(first_chunk_rows(b"\"note,id\n", &rfc4180), Ok(()));
        // A file of `\r` line ends.
        let classic = Dialect {
            new_line: "\\r".into(),
            ..Dialect::default()
        };
        assert_eq!(first_chunk_rows(b"note,id\r", &classic), Ok(()));
        assert_eq!(
            first_chunk_rows(b"\"note,id\rCeres,1\r", &classic),
            Err(NO_ROWS_READ.into())
        );
    }

    #[test]
    fn a_chunk_stops_the_load_when_memory_runs_out() {
        assert_eq!(check_chunk(8 << 20, 70_000, 1 << 30), Ok(()));
        // Empty but tiny: a trailing blank line.
        assert_eq!(check_chunk(2, 0, 1 << 30), Ok(()));
        // Empty with little memory used: a block of comment lines.
        assert_eq!(check_chunk(8 << 20, 0, 300 << 20), Ok(()));
        let empty = check_chunk(8 << 20, 0, EMPTY_CHUNK_SUSPECT).unwrap_err();
        assert!(empty.contains("no rows"), "{empty}");
        let full = check_chunk(8 << 20, 70_000, MEMORY_BUDGET).unwrap_err();
        assert!(full.contains("limit for a CSV"), "{full}");
    }

    #[test]
    fn sizer_aims_at_the_target_and_stays_in_bounds() {
        let mut sizer = Sizer::new();
        assert_eq!(sizer.next(), Sizer::FIRST);
        // 1 MiB in 10 ms: 200 ms would hold 20 MiB. Halfway (geometrically),
        // then capped.
        sizer.record(1 << 20, 10.0);
        assert_eq!(
            sizer.next(),
            (((1u64 << 20) as f64 * (20u64 << 20) as f64).sqrt() as u64).min(Sizer::MAX)
        );
        for _ in 0..10 {
            sizer.record(sizer.next(), 10.0);
        }
        assert_eq!(sizer.next(), Sizer::MAX);
        // Very slow chunks (throttled CPU): down to the floor, not below.
        for _ in 0..20 {
            sizer.record(sizer.next(), 5_000.0);
        }
        assert_eq!(sizer.next(), Sizer::MIN);
    }

    fn chunks() -> Chunks {
        let mut chunks = Chunks::new(OwnNames::of(&[]));
        chunks.push(table(1, 0), 100);
        chunks.push(table(1, 1), 0);
        chunks.push(table(1, 2), 50);
        chunks
    }

    #[test]
    fn the_files_rows_numbered_across_its_chunks() {
        let mut chunks = chunks();
        // Every row: each chunk, numbered from its first.
        assert_eq!(
            chunks.numbered_sql(None),
            "SELECT 0 + rowid AS __seiza_row, * FROM tycho_csv.f1.c0 UNION ALL \
             SELECT 100 + rowid AS __seiza_row, * FROM tycho_csv.f1.c1 UNION ALL \
             SELECT 100 + rowid AS __seiza_row, * FROM tycho_csv.f1.c2"
        );
        // A range reads only its chunks, by their own row numbers.
        assert_eq!(
            chunks.numbered_sql(Some(90..120)),
            "SELECT 0 + rowid AS __seiza_row, * FROM tycho_csv.f1.c0 WHERE rowid >= 90 AND rowid < 100 UNION ALL \
             SELECT 100 + rowid AS __seiza_row, * FROM tycho_csv.f1.c2 WHERE rowid >= 0 AND rowid < 20"
        );
        // An empty range keeps the columns.
        assert_eq!(
            chunks.numbered_sql(Some(0..0)),
            "SELECT 0::BIGINT AS __seiza_row, * FROM tycho_csv.f1.c0 LIMIT 0"
        );
        // A widened column is cast in every chunk.
        chunks.widen("pdes");
        assert!(chunks.numbered_sql(Some(0..1)).contains(
            "SELECT 0 + rowid AS __seiza_row, * REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") FROM tycho_csv.f1.c0"
        ));
        // Loading until it's finished: then it can be sorted and filtered.
        assert!(chunks.loading());
        chunks.finish();
        assert!(!chunks.loading());
    }

    #[test]
    fn many_chunks_read_as_a_balanced_union() {
        // The 1 GB CSV's 131 chunk tables: a chain of them ran out of stack
        // in WebKit, so they nest, each still once and in order.
        let mut chunks = Chunks::new(OwnNames::of(&[]));
        for k in 0..131 {
            chunks.push(table(1, k), 10);
        }
        let sql = chunks.numbered_sql(None);
        assert!(sql.contains(" UNION ALL SELECT * FROM ("), "{sql}");
        let starts: Vec<u64> = sql
            .match_indices(" + rowid AS __seiza_row")
            .map(|(at, _)| sql[..at].rsplit(' ').next().unwrap().parse().unwrap())
            .collect();
        assert_eq!(starts, (0..131).map(|k| k * 10).collect::<Vec<_>>());
        // A range of a few chunks stays a chain.
        assert!(!chunks.numbered_sql(Some(5..25)).contains('('));
    }

    #[test]
    fn a_page_inside_one_chunk() {
        let chunks = chunks();
        assert_eq!((chunks.rows(), chunks.len()), (150, 3));
        assert_eq!(
            chunks.page_sql(10..20),
            "SELECT * FROM tycho_csv.f1.c0 WHERE rowid >= 10 AND rowid < 20 ORDER BY rowid"
        );
        assert_eq!(
            chunks.page_sql(120..150),
            "SELECT * FROM tycho_csv.f1.c2 WHERE rowid >= 20 AND rowid < 50 ORDER BY rowid"
        );
    }

    #[test]
    fn a_page_across_chunks_skips_empty_ones() {
        let mut chunks = chunks();
        chunks.widen("pdes");
        chunks.widen("pdes");
        assert_eq!(
            chunks.page_sql(90..110),
            "SELECT * EXCLUDE (tycho_part, tycho_row) FROM (\
             SELECT 0 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") \
             FROM tycho_csv.f1.c0 WHERE rowid >= 90 AND rowid < 100 UNION ALL \
             SELECT 1 AS tycho_part, rowid AS tycho_row, * REPLACE (CAST(\"pdes\" AS VARCHAR) AS \"pdes\") \
             FROM tycho_csv.f1.c2 WHERE rowid >= 0 AND rowid < 10) ORDER BY tycho_part, tycho_row"
        );
    }

    #[test]
    fn a_page_past_the_end_reads_nothing() {
        assert_eq!(
            chunks().page_sql(150..160),
            "SELECT * FROM tycho_csv.f1.c0 LIMIT 0"
        );
        assert_eq!(
            Chunks::new(OwnNames::of(&[])).page_sql(0..10),
            "SELECT NULL LIMIT 0"
        );
    }

    #[test]
    fn created_rows_reads_the_count() {
        let answer = result(vec![("Count", Arc::new(Int64Array::from(vec![7792])))]);
        assert_eq!(created_rows(&answer), Ok(7792));
    }

    #[test]
    fn names() {
        assert_eq!(table(3, 12), "tycho_csv.f3.c12");
        assert_eq!(chunk_file(3, 12), "tycho/file-3-12.csv");
        assert_eq!(schema_sql(3), "CREATE SCHEMA IF NOT EXISTS tycho_csv.f3");
        assert_eq!(drop_sql(3), "DROP SCHEMA IF EXISTS tycho_csv.f3 CASCADE");
        assert!(sniff_sql("file-3-0.csv", "").ends_with("FROM sniff_csv('file-3-0.csv')"));
        assert!(
            sniff_sql("file-3-0.csv", ", delim = ';'")
                .ends_with("FROM sniff_csv('file-3-0.csv', delim = ';')")
        );
    }

    #[test]
    fn a_utf8_files_own_mark_is_not_its_first_fields() {
        assert_eq!(mark_len(&[0xEF, 0xBB, 0xBF, b'"']), 3);
        assert_eq!(mark_len(b"id,name"), 0);
        assert_eq!(mark_len(&[0xEF, 0xBB]), 0);
        // Past the mark, a quoted first field opens as one: its newline
        // ends no record.
        let bytes = b"\xEF\xBB\xBF\"a\nb\",c\n1,2\n";
        let mut records = Dialect::default().records();
        let skip = mark_len(bytes);
        assert_eq!(
            records.scan(&bytes[skip..]).map(|end| end + skip),
            Some(bytes.len())
        );
        // Read with the mark as the field's start, the quote would be
        // literal and the first newline a record's end.
        let mut records = Dialect::default().records();
        assert_ne!(records.scan(&bytes[..8]), None);
    }
}
